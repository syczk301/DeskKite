"""Separate the idle watchdog from file, delay and diagnostic timers."""
from pathlib import Path


def install(patch):
    source = Path(__file__).with_suffix(".rs").read_bytes()
    patch("lib.rs", b"mod keyboard;", b"pub(crate) mod preview_idle {\n" + source + b"\n}\nmod keyboard;")

    client = "client/io_loop.rs"
    host = "server/connection.rs"
    patch(client, b"let mut last_recv_time = Instant::now();",
          b"let mut last_recv_time = crate::preview_idle::ReceiveDeadline::new(SEC30);")
    patch(client, b"last_recv_time = Instant::now();", b"last_recv_time.received();")
    patch(client, b'''                        _ = self.timer.tick() => {
                            if last_recv_time.elapsed() >= SEC30 {
                                self.handler.msgbox("error", "Connection Error", "Timeout", "");
                                break;
                            }''', b'''                        _ = last_recv_time.wait() => {
                            self.handler.msgbox("error", "Connection Error", "Timeout", "");
                            break;
                        }
                        _ = self.timer.tick() => {''')
    patch(client, b"                let trust = crate::trusted_devices::client::Session::new(",
          b'''                crate::preview_idle::bound_desktop_write(
                    &mut peer, self.handler.is_default(), kcp.is_some(),
                );
                let trust = crate::trusted_devices::client::Session::new(''')
    # Do not resume a partially written desktop message on a stalled link.
    patch(client, b'''                allow_err!(peer.send(&msg).await);
            }
            Data::SendFiles''', b'''                if let Err(err) = peer.send(&msg).await {
                    if self.handler.is_default() {
                        self.handler.on_establish_connection_error(err.to_string());
                        return false;
                    }
                    log::warn!("Could not send message: {}", err);
                }
            }
            Data::SendFiles''')

    # The general handler logs echo errors and continues. After a partial
    # encrypted write the next frame cannot safely resume the same stream.
    # Keep the existing delay and bitrate report before replying.
    marker = b"                    if self.handler.is_terminal() && !t.from_client {"
    patch(client, marker, b"""                    if self.handler.is_default() && !t.from_client
                        && matches!(&*peer, Stream::Tcp(_) | Stream::WebSocket(_))
                    {
                        self.handler.update_quality_status(QualityStatus {
                            delay: Some(t.last_delay as _),
                            target_bitrate: Some(t.target_bitrate as _),
                            ..Default::default()
                        });
                        let mut reply = Message::new();
                        reply.set_test_delay(t);
                        if let Err(err) = peer.send(&reply).await {
                            self.handler.on_establish_connection_error(err.to_string());
                            return false;
                        }
                        return true;
                    }
""" + marker)
    # A server ping also uses an inline send. Stop rather than writing a
    # second message behind an incomplete ping on the authenticated stream.
    patch(host, b"                        conn.send(msg_out.into()).await;",
          b"""                        if conn.is_authed_remote_conn()
                            && matches!(&conn.stream, hbb_common::Stream::Tcp(_) | hbb_common::Stream::WebSocket(_))
                        {
                            if let Err(err) = conn.stream.send(&msg_out).await {
                                conn.on_close(&err.to_string(), true).await;
                                break;
                            }
                        } else {
                            conn.send(msg_out.into()).await;
                        }""")

    # Keep the separate port-forward idle policy and login deadline unchanged.
    patch(host, b'''        let mut last_recv_time = Instant::now();
        let started = Instant::now();''', b'''        let mut last_recv_time = crate::preview_idle::ReceiveDeadline::new(SEC30);
        let started = Instant::now();''')
    patch(host, b'''                                last_recv_time = Instant::now();
                                conn.session_last_recv_time''', b'''                                last_recv_time.received();
                                conn.session_last_recv_time''')
    patch(host, b'''                _ = test_delay_timer.tick() => {
                    if last_recv_time.elapsed() >= SEC30 {
                        conn.on_close("Timeout", true).await;
                        break;
                    }''', b'''                _ = last_recv_time.wait() => {
                    conn.on_close("Timeout", true).await;
                    break;
                }
                _ = test_delay_timer.tick() => {''')
