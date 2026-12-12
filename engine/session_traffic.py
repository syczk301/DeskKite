"""Install the shared connection byte and per-display frame counters."""
from pathlib import Path

def install(patch):
    path = 'client/io_loop.rs'
    patch(path, b'let mut fps_instant = Instant::now();',
          b'let mut session_received_bytes = 0u64;\n                let mut fps_instant = Instant::now();')
    count = b'self.data_count.fetch_add(bytes.len(), Ordering::Relaxed);'
    patch(path, count, b'session_received_bytes = session_received_bytes.saturating_add(bytes.len() as u64);\n                                        ' + count)
    start = b'let route_diagnostics = if let Stream::WebRTC(s) = &peer {'
    previous = b'let mut route = serde_json::json!({"received_bytes": session_received_bytes});\n                            if let Stream::WebRTC(s) = &peer {'
    io = Path(__file__).resolve().parent.parent / '.tools/engine/src' / path
    patch(path, previous if previous in io.read_bytes() else start,
          b'''let mut route = serde_json::json!({"received_bytes": session_received_bytes});
                            if self.is_connected && is_secured && self.handler.is_default()
                                && !self.handler.lc.read().unwrap().inbox_session
                                && !matches!(&peer, Stream::WebRTC(_))
                            {
                                if let Some(probe) = self.dk_probe.begin(Instant::now()) {
                                    // Use the existing ordered send queue. Do not stall media
                                    // handling on a socket write just to collect diagnostics.
                                    if self.sender.send(Data::Message(probe)).is_err() { break; }
                                }
                                route["timeout_tenths"] = serde_json::json!(self.dk_probe.tenths());
                            }
                            if let Stream::WebRTC(s) = &peer {''')
    patch(path, b'pub struct Remote<T: InvokeUiSession> {',
          Path(__file__).with_name("route_probe.rs").read_bytes() +
          b'\npub struct Remote<T: InvokeUiSession> {\n    dk_probe: RouteProbe,')
    patch(path, b'            is_connected: false,',
          b'            dk_probe: RouteProbe::default(),\n            is_connected: false,')
    patch(path, b'                Some(message::Union::TestDelay(t)) => {',
          b'''                Some(message::Union::TestDelay(t)) => {
                    if t.from_client {
                        self.dk_probe.reply(&t, Instant::now());
                        return true;
                    }''')
    patch(path, b'''Some(serde_json::json!({"local": local, "remote": remote,
                                    "loss_tenths": s.probe_loss_tenths()}).to_string())
                            } else { None };''', b'''route["local"] = serde_json::json!(local);
                                route["remote"] = serde_json::json!(remote);
                                route["loss_tenths"] = serde_json::json!(s.probe_loss_tenths());
                            }
                            let route_diagnostics = Some(route.to_string());''')
    # An increment between the former read and clear belonged to neither interval.
    patch(path, b"struct VideoThread {",
          Path(__file__).with_name("decoded_frames.rs").read_bytes() + b"\nstruct VideoThread {")
    patch(path, b"frame_count: Arc<RwLock<usize>>,", b"frame_count: Arc<DecodedFrames>,")
    patch(path, b"let frame_count = Arc::new(RwLock::new(0));",
          b"let frame_count = Arc::new(DecodedFrames::default());")
    patch(path, b"*frame_count.write().unwrap() += 1;", b"frame_count.record();")
    patch(path, b"""(k.clone(), (*v.frame_count.read().unwrap() as i32) * 1000 / elapsed as i32)
                            }).collect::<HashMap<usize, i32>>();
                            self.video_threads.iter().for_each(|(_, v)| {
                                *v.frame_count.write().unwrap() = 0;
                            });""", b"""(*k, v.frame_count.take_fps(elapsed))
                            }).collect::<HashMap<usize, i32>>();""")

    # A watch-only session never accepts arbitrary user-originated TestDelay
    # messages. Only consume an exact, outstanding request from this round.
    ui = b'    async fn handle_msg_from_ui(&mut self, data: Data, peer: &mut Stream) -> bool {'
    patch(path, ui, ui + b'''
        if let Data::Message(msg) = &data {
            if matches!(msg.union.as_ref(), Some(message::Union::TestDelay(t)) if t.from_client) {
                if self.is_connected && peer.is_secured() && self.handler.is_default()
                    && !self.handler.lc.read().unwrap().inbox_session
                    && self.dk_probe.release(msg, Instant::now())
                {
                    if let Err(err) = peer.send(msg).await {
                        self.handler.on_establish_connection_error(err.to_string());
                        return false;
                    }
                    return true;
                }
                return true;
            }
        }''')
    anchor = b'    async fn arrives(far: &mut Stream) -> bool {'
    patch(path, anchor, b'''    #[tokio::test]
    async fn preview_route_roundtrip_including_watch_only() {
        use hbb_common::sodiumoxide::crypto::secretbox;
        let (mut remote, mut peer, mut far) = remote_and_peer().await;
        let key = secretbox::gen_key();
        peer.set_key(key.clone());
        far.set_key(key);
        remote.handler.lc.write().unwrap().watch_only_session = true;
        let test = remote.dk_probe.begin(Instant::now()).unwrap();
        assert!(remote.handle_msg_from_ui(Data::Message(test.clone()), &mut peer).await);
        assert!(!arrives(&mut far).await);
        remote.is_connected = true;
        assert!(remote.handle_msg_from_ui(clipboard(), &mut peer).await);
        let mut mixed = test.clone();
        mixed.mut_test_delay().target_bitrate = 30000;
        assert!(remote.handle_msg_from_ui(Data::Message(mixed), &mut peer).await);
        assert!(!arrives(&mut far).await);
        for i in 0..4 {
            if i == 2 { remote.handler.lc.write().unwrap().watch_only_session = false; }
            let msg = if i == 0 { test.clone() } else { remote.dk_probe.begin(Instant::now()).unwrap() };
            assert!(remote.handle_msg_from_ui(Data::Message(msg.clone()), &mut peer).await);
            let raw = far.next_timeout(2000).await.unwrap().unwrap();
            let actual = Message::parse_from_bytes(&raw).unwrap();
            assert_eq!(actual, msg);
            far.send(&actual).await.unwrap();
            let reply = peer.next_timeout(2000).await.unwrap().unwrap();
            assert!(remote.handle_msg_from_peer(&reply, &mut peer).await);
            assert!(remote.dk_probe.pending.is_none());
        }
        assert_eq!(remote.dk_probe.tenths(), Some(0));
        assert!(remote.handle_msg_from_ui(Data::Message(test), &mut peer).await);
        assert!(!arrives(&mut far).await);
    }

''' + anchor)
