//! Session addresses and an explicitly unreliable, authenticated diagnostic channel.
use super::{DetachedDataChannel, WebRTCStream, WEBRTC_RT};
use bytes::Bytes;
use std::{
    collections::VecDeque,
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::time::{timeout, timeout_at, Instant};
use webrtc::data_channel::data_channel_init::RTCDataChannelInit;

const LABEL: &str = "deskkite.loss.v1";
const WINDOW: usize = 40;
const TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct LossProbe {
    started: AtomicBool,
    // 0 means no measurement. Other values encode tenths of a percent plus one.
    result: AtomicUsize,
}

fn endpoint_ip(side: &str) -> Option<String> {
    // Pinned webrtc-rs exposes the selected pair by Display only.
    let mut tokens = side.split_whitespace();
    let typ = tokens.nth(2)?;
    if typ == "relay" {
        return None;
    }
    let endpoint = tokens.next()?;
    let (addr, port) = endpoint.rsplit_once(':')?;
    port.parse::<u16>().ok()?;
    let ip = addr
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .ok()?
        .to_canonical();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

impl WebRTCStream {
    pub async fn route_ips(&self) -> (Option<String>, Option<String>) {
        let dtls = self.pc.sctp().transport();
        let ice = dtls.ice_transport();
        let Some(pair) = ice.get_selected_candidate_pair().await else {
            return (None, None);
        };
        let description = pair.to_string();
        description
            .split_once(" <-> ")
            .map(|(a, b)| (endpoint_ip(a), endpoint_ip(b)))
            .unwrap_or_default()
    }

    /// Called only after admission of a remote desktop session, before advertising the capability.
    pub fn enable_loss_echo(&self) {
        if self.loss_probe.started.swap(true, Ordering::AcqRel) {
            return;
        }
        let bound = Arc::new(AtomicBool::new(false));
        self.pc.on_data_channel(Box::new(move |dc| {
            if dc.label() != LABEL
                || dc.ordered()
                || dc.max_retransmits() != Some(0)
                || dc.max_packet_lifetime().is_some()
                || bound.swap(true, Ordering::AcqRel)
            {
                Self::close_unbound_channel(dc);
            } else {
                let weak = Arc::downgrade(&dc);
                dc.on_open(Box::new(move || {
                    Box::pin(async move {
                        if let Some(dc) = weak.upgrade() {
                            if let Ok(channel) = dc.detach().await {
                                tokio::spawn(echo(channel));
                            }
                        }
                    })
                }));
            }
            Box::pin(async {})
        }));
    }

    pub fn start_loss_probe(&self) {
        let Some(rt) = WEBRTC_RT.as_ref() else { return };
        if self.loss_probe.started.swap(true, Ordering::AcqRel) {
            return;
        }
        let pc = self.pc.clone();
        let probe = self.loss_probe.clone();
        rt.spawn(async move {
            let init = RTCDataChannelInit {
                ordered: Some(false),
                max_retransmits: Some(0),
                ..Default::default()
            };
            let Ok(dc) = pc.create_data_channel(LABEL, Some(init)).await else {
                return;
            };
            let weak = Arc::downgrade(&dc);
            dc.on_open(Box::new(move || {
                Box::pin(async move {
                    if let Some(dc) = weak.upgrade() {
                        if let Ok(channel) = dc.detach().await {
                            tokio::spawn(sample(channel, probe));
                        }
                    }
                })
            }));
        });
    }

    pub fn probe_loss_tenths(&self) -> Option<usize> {
        self.loss_probe
            .result
            .load(Ordering::Relaxed)
            .checked_sub(1)
    }
}

async fn echo(dc: Arc<DetachedDataChannel>) {
    let mut buf = [0u8; 8];
    while let Ok(8) = dc.read(&mut buf).await {
        if !matches!(
            timeout(TIMEOUT, dc.write(&Bytes::copy_from_slice(&buf))).await,
            Ok(Ok(8))
        ) {
            break;
        }
        // Bound echo traffic even if a peer ignores the four-per-second cadence.
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = dc.close().await;
}

async fn sample(dc: Arc<DetachedDataChannel>, probe: Arc<LossProbe>) {
    let mut window = VecDeque::with_capacity(WINDOW);
    let mut sequence = 0u64;
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut buf = [0u8; 8];
    'channel: loop {
        tick.tick().await;
        sequence = sequence.wrapping_add(1);
        let token = sequence.to_be_bytes();
        if !matches!(
            timeout(TIMEOUT, dc.write(&Bytes::copy_from_slice(&token))).await,
            Ok(Ok(8))
        ) {
            break;
        }
        let end = Instant::now() + TIMEOUT;
        let got_reply = loop {
            match timeout_at(end, dc.read(&mut buf)).await {
                Ok(Ok(8)) if buf == token => break true,
                Ok(Ok(8)) => continue,
                Err(_) => break false,
                _ => break 'channel,
            }
        };
        // The first echo confirms that the other end has bound the probe channel.
        if !got_reply && window.is_empty() {
            continue;
        }
        if window.len() == WINDOW {
            window.pop_front();
        }
        window.push_back(got_reply);
        if window.len() >= 4 {
            let missed = window.iter().filter(|got| !**got).count();
            probe.result.store(
                1 + (missed * 1000 + window.len() / 2) / window.len(),
                Ordering::Relaxed,
            );
        }
    }
    probe.result.store(0, Ordering::Relaxed);
    let _ = dc.close().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_endpoints_exclude_relay_servers_and_preserve_v6() {
        assert_eq!(
            endpoint_ip("(local) udp host 192.0.2.20:5555").as_deref(),
            Some("192.0.2.20")
        );
        assert_eq!(
            endpoint_ip("(remote) udp srflx 2001:db8::7:5555 related 10.0.0.3:9").as_deref(),
            Some("2001:db8::7")
        );
        assert_eq!(endpoint_ip("(remote) udp relay 192.0.2.9:5000"), None);
        assert_eq!(endpoint_ip("(local) udp host 0.0.0.0:0"), None);
    }
}
