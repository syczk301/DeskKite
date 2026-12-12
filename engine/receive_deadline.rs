use hbb_common::{
    tokio::time::{self, Duration, Instant, Sleep},
    Stream,
};
use std::pin::Pin;

// Keep one timer per connection. A busy video stream only updates a timestamp,
// without allocating or rescheduling a timer on every frame.
pub(crate) struct ReceiveDeadline {
    last: Instant,
    limit: Duration,
    alarm: Pin<Box<Sleep>>,
}

impl ReceiveDeadline {
    pub(crate) fn new(limit: Duration) -> Self {
        let last = Instant::now();
        Self {
            last,
            limit,
            alarm: Box::pin(time::sleep_until(last + limit)),
        }
    }

    pub(crate) fn received(&mut self) {
        self.last = Instant::now();
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.last.elapsed()
    }

    // Each pass through select! can drop this future. The alarm itself stays
    // with the connection, and only received data extends the deadline.
    pub(crate) async fn wait(&mut self) {
        loop {
            self.alarm.as_mut().await;
            let due = self.last + self.limit;
            if Instant::now() >= due {
                return;
            }
            self.alarm.as_mut().reset(due);
        }
    }
}

// An inline write can otherwise prevent select! from observing the alarm.
// Match the host video send timeout. Do not alter KCP, WebRTC, terminals,
// or dedicated file transfer connections.
pub(crate) fn bound_desktop_write(peer: &mut Stream, desktop: bool, kcp: bool) {
    if desktop && !kcp && matches!(peer, Stream::Tcp(_) | Stream::WebSocket(_)) {
        peer.set_send_timeout(12_000);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbb_common::{
        sodiumoxide::crypto::secretbox,
        tcp::{FramedStream, KxTranscript},
        tokio::{
            self,
            io::duplex,
            net::{TcpListener, TcpStream},
        },
    };

    #[tokio::test(start_paused = true)]
    async fn last_frame_reschedules_even_if_select_is_cancelled() {
        let mut viewer = ReceiveDeadline::new(Duration::from_secs(30));
        let mut host = ReceiveDeadline::new(Duration::from_secs(30));
        let t = Instant::now();
        for _ in 0..29 {
            assert!(time::timeout(Duration::from_secs(1), viewer.wait())
                .await
                .is_err());
        }
        // Just before the periodic timer would fire, a frame arrives.
        viewer.received();
        let last = Instant::now();
        host.wait().await;
        assert!(t.elapsed() >= Duration::from_secs(30));
        assert!(viewer.elapsed() < Duration::from_secs(2));
        // No traffic in this direction since that frame. The other direction
        // and unrelated callbacks must not extend this deadline.
        for _ in 0..14 {
            host.received();
            assert!(time::timeout(Duration::from_secs(1), viewer.wait())
                .await
                .is_err());
        }
        viewer.wait().await;
        assert!(last.elapsed() >= Duration::from_secs(30));
        assert!(last.elapsed() < Duration::from_millis(30_050));
        assert!(host.elapsed() < Duration::from_secs(17));
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_desktop_write_and_other_transport_limits() {
        for (desktop, kcp, expected) in [(true, false, 12), (false, false, 4), (true, true, 4)] {
            let (a, _blocked) = duplex(1);
            let mut peer = Stream::Tcp(FramedStream::from(a, "127.0.0.1:1".parse().unwrap()));
            if expected == 4 {
                peer.set_send_timeout(4000);
            }
            bound_desktop_write(&mut peer, desktop, kcp);
            let t = Instant::now();
            let result = time::timeout(Duration::from_secs(14), peer.send_raw(vec![7; 4096])).await;
            let err = result.unwrap().unwrap_err();
            assert!(err.is::<time::error::Elapsed>());
            assert!(t.elapsed() >= Duration::from_secs(expected));
            assert!(t.elapsed() < Duration::from_millis(expected * 1000 + 50));
        }
    }

    async fn leg() -> (Stream, Stream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (near, far) = tokio::join!(TcpStream::connect(addr), listener.accept());
        let (far, peer) = far.unwrap();
        (
            Stream::Tcp(FramedStream::from(near.unwrap(), addr)),
            Stream::Tcp(FramedStream::from(far, peer)),
        )
    }

    async fn forward(
        from: &mut Stream,
        ingress: &mut Stream,
        egress: &mut Stream,
        to: &mut Stream,
        payload: &[u8],
    ) -> Vec<u8> {
        from.send_raw(payload.to_vec()).await.unwrap();
        let wire = ingress.next().await.unwrap().unwrap();
        assert!(!wire.windows(payload.len()).any(|part| part == payload));
        egress.send_bytes(wire.clone().freeze()).await.unwrap();
        assert_eq!(&to.next().await.unwrap().unwrap()[..], payload);
        wire.to_vec()
    }

    #[tokio::test]
    async fn encrypted_loopback_relay_disconnect_and_fresh_pair() {
        time::timeout(Duration::from_secs(8), async {
            let mut previous = None;
            for round in 0..2 {
                let (mut viewer, mut left) = leg().await;
                let (mut host, mut right) = leg().await;
                let transcript = KxTranscript {
                    initiator_pk: &[1; 32],
                    responder_pk: &[2; 32],
                    advertised: 1,
                    picked: 1,
                };
                let key = secretbox::gen_key();
                viewer
                    .set_negotiated_key(key.clone(), true, &transcript)
                    .unwrap();
                host.set_negotiated_key(key, false, &transcript).unwrap();
                bound_desktop_write(&mut viewer, true, false);
                let wire = forward(
                    &mut viewer,
                    &mut left,
                    &mut right,
                    &mut host,
                    b"viewer to host",
                )
                .await;
                assert_ne!(previous.as_ref(), Some(&wire));
                previous = Some(wire);
                forward(
                    &mut host,
                    &mut right,
                    &mut left,
                    &mut viewer,
                    b"host to viewer",
                )
                .await;
                if round == 0 {
                    // Relay stops forwarding but retains both sockets. Local
                    // writes still succeed and must not mask the outage.
                    let mut v = ReceiveDeadline::new(Duration::from_millis(250));
                    let mut h = ReceiveDeadline::new(Duration::from_millis(250));
                    viewer.send_raw(b"unanswered".to_vec()).await.unwrap();
                    host.send_raw(b"unanswered".to_vec()).await.unwrap();
                    tokio::select! {
                        _ = async { tokio::join!(v.wait(), h.wait()); } => {},
                        _ = viewer.next() => panic!("unexpected viewer payload"),
                        _ = host.next() => panic!("unexpected host payload"),
                    }
                    drop((viewer, host));
                    for relay in [&mut left, &mut right] {
                        assert!(relay.next().await.unwrap().is_ok());
                        assert!(relay.next().await.is_none());
                    }
                } else {
                    // A closed relay reports EOF immediately on both legs.
                    drop((left, right));
                    assert!(viewer.next().await.is_none());
                    assert!(host.next().await.is_none());
                }
            }
        })
        .await
        .unwrap();
    }
}
