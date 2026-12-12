// One explicitly approved, non-persistent terminal per viewer. Never put
// terminal output into the coalescing desktop statistics queue.
pub(crate) mod terminal_client {
    use super::*;
    use std::time::{Duration, Instant};

    const MAX_PACKETS: usize = 512;
    const MAX_TOTAL: usize = 2 * 1024 * 1024;
    const MAX_BASE64: usize = 87384; // 64 KiB of decoded output
                                     // TestDelay probes are exchanged every second, including on an idle PTY.
    pub(crate) const LIVE_TIMEOUT: Duration = Duration::from_secs(12);
    const TIMEOUT: Duration = Duration::from_secs(30);

    #[derive(PartialEq, Eq, Clone, Copy, Debug)]
    enum State {
        Connecting,
        Waiting,
        Approved,
        Opening,
        Live,
        Ended,
    }
    struct Channel {
        owner: Uuid,
        peer: String,
        number: i32,
        state: State,
        deadline: Instant,
        packets: VecDeque<Vec<u8>>,
        bytes: usize,
    }
    static CHANNEL: Mutex<Option<Channel>> = Mutex::new(None);

    impl Channel {
        fn new(owner: Uuid, peer: &str, number: i32) -> Self {
            Self {
                owner,
                peer: peer.to_owned(),
                number,
                state: State::Connecting,
                deadline: Instant::now() + TIMEOUT,
                packets: VecDeque::new(),
                bytes: 0,
            }
        }
        fn finish(&mut self, reason: &str) {
            if self.state == State::Ended {
                return;
            }
            self.state = State::Ended;
            self.packets.clear();
            let final_event = json!({"name":"terminal_end","terminal_id":self.number,
                "reason":reason})
            .to_string()
            .into_bytes();
            self.bytes = final_event.len();
            self.packets.push_back(final_event);
        }
        fn check_timeout(&mut self) {
            if Instant::now() >= self.deadline {
                self.finish(if self.state == State::Live {
                    "interrupted"
                } else {
                    "expired"
                })
            }
        }
        fn push(&mut self, packet: Value) {
            let data = packet.to_string().into_bytes();
            if self.packets.len() >= MAX_PACKETS || self.bytes + data.len() > MAX_TOTAL {
                self.finish("overflow");
                return;
            }
            self.bytes += data.len();
            self.packets.push_back(data);
        }
        fn next(&mut self, cap: usize) -> Result<Vec<u8>, usize> {
            self.check_timeout();
            let Some(front) = self.packets.front() else {
                return Err(0);
            };
            if cap < front.len() {
                return Err(front.len());
            }
            self.bytes -= front.len();
            Ok(self.packets.pop_front().unwrap())
        }
        fn receive(&mut self, value: &Value) {
            self.check_timeout();
            if self.state == State::Ended {
                return;
            }
            match value["name"].as_str() {
                Some("connection_ready") => {
                    if self.state != State::Connecting
                        || !(value["secure"] == true || value["secure"] == "true")
                    {
                        self.finish("insecure")
                    } else {
                        self.state = State::Waiting
                    }
                }
                // For a terminal connection the upstream client emits PeerInfo
                // only after login acceptance and its terminal capability check.
                Some("peer_info") if self.state == State::Waiting => {
                    self.state = State::Approved;
                    self.push(json!({"name":"terminal_grant","terminal_id":self.number}));
                }
                Some("msgbox") => match value["type"].as_str() {
                    Some("connecting" | "wait-remote-accept-nook" | "wait-accept")
                        if matches!(self.state, State::Connecting | State::Waiting) =>
                    {
                        ()
                    }
                    _ => self.finish(if self.state == State::Waiting {
                        "denied"
                    } else {
                        "interrupted"
                    }),
                },
                Some("terminal_response") if value["terminal_id"] == self.number => {
                    let kind = value["type"].as_str().unwrap_or_default();
                    match (self.state, kind) {
                        (State::Opening, "opened")
                            if value["success"] == true
                                && value["replay_terminal_output"] == false
                                && value.get("persistent_sessions").is_none() =>
                        {
                            self.state = State::Live;
                            self.deadline = Instant::now() + LIVE_TIMEOUT;
                            self.push(json!({"name":"terminal_response","type":"opened",
                                "terminal_id":self.number,"success":true}));
                        }
                        (State::Live, "data") => {
                            let Some(data) =
                                value["data"].as_str().filter(|d| d.len() <= MAX_BASE64)
                            else {
                                self.finish("invalid");
                                return;
                            };
                            self.push(json!({"name":"terminal_response","type":"data",
                                "terminal_id":self.number,"data":data}));
                        }
                        (_, "closed") => self.finish("closed"),
                        _ => self.finish("invalid"),
                    }
                }
                _ => (),
            }
        }
    }

    pub(crate) fn heartbeat(owner: Option<Uuid>) {
        let mut guard = CHANNEL.lock().unwrap();
        if let Some(ch) = guard.as_mut().filter(|ch| Some(ch.owner) == owner) {
            ch.check_timeout();
            if ch.state == State::Live {
                ch.deadline = Instant::now() + LIVE_TIMEOUT;
            }
        }
    }
    pub(crate) fn current(owner: Option<Uuid>) -> bool {
        let mut channel = CHANNEL.lock().unwrap();
        let Some(ch) = channel.as_mut().filter(|ch| Some(ch.owner) == owner) else {
            return false;
        };
        ch.check_timeout();
        ch.state != State::Ended
    }
    pub fn consume(id: Uuid, event: &Value) -> bool {
        let mut guard = CHANNEL.lock().unwrap();
        let Some(ch) = guard.as_mut().filter(|ch| ch.owner == id) else {
            return false;
        };
        ch.receive(event);
        true
    }
    pub fn take(cap: usize) -> Result<Vec<u8>, usize> {
        CHANNEL.lock().unwrap().as_mut().ok_or(0usize)?.next(cap)
    }

    fn listed(peer: &str) -> bool {
        peer.len() == 10
            && peer.bytes().all(|c| c.is_ascii_digit())
            && peer != Config::get_id()
            && LOGIN
                .lock()
                .unwrap()
                .as_ref()
                .filter(|v| {
                    v["terminal_identity_version"].as_u64() == Some(1)
                        && v["token"].as_str().map(str::len) == Some(43)
                })
                .and_then(|v| v["devices"].as_array())
                .is_some_and(|peers| {
                    peers.iter().any(|d| {
                        let Some(caps) = d["caps"].as_array() else {
                            return false;
                        };
                        d["id"] == peer
                            && d["online"] == true
                            && matches!(d["os"].as_str(), Some("macos" | "windows"))
                            && caps.iter().any(|c| c == "host")
                            && caps.iter().any(|c| c == "terminal")
                            && !caps.iter().any(|c| c == "view_only")
                    })
                })
    }
    pub fn start(peer: &str, v: &Value) -> i32 {
        let Some(number) = v["terminal_id"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0)
        else {
            return -1;
        };
        if !listed(peer) {
            return -6;
        }
        if SID.lock().unwrap().is_some() || CHANNEL.lock().unwrap().is_some() {
            return -3;
        }
        let id = Uuid::new_v4();
        let Ok(s) = flutter::session_add(
            &id,
            peer,
            false,
            false,
            false,
            false,
            true,
            "",
            false,
            String::new(),
            false,
            None,
            "request-approval",
        ) else {
            return -4;
        };
        let session = (*s).clone();
        if !session.is_terminal() || !session.lc.read().unwrap().skips_saved_password() {
            ffi::session_close(id);
            return -6;
        }
        session.lc.write().unwrap().preview_terminal_owner = Some(id);
        *CHANNEL.lock().unwrap() = Some(Channel::new(id, peer, number));
        *SID.lock().unwrap() = Some((id, true));
        std::thread::spawn(move || {
            let round = session.connection_round_state.lock().unwrap().new_round();
            io_loop(session, round);
            if let Some(ch) = CHANNEL.lock().unwrap().as_mut().filter(|ch| ch.owner == id) {
                ch.finish("interrupted")
            }
        });
        0
    }
    pub fn revoke_unlisted(changed: bool) {
        let peer = CHANNEL.lock().unwrap().as_ref().map(|ch| ch.peer.clone());
        if changed || peer.is_some_and(|p| !listed(&p)) {
            if let Some(ch) = CHANNEL.lock().unwrap().as_mut() {
                ch.finish("denied");
            }
        }
    }
    pub fn dispatch(id: Uuid, op: &str, v: &Value) -> Option<i32> {
        let mut guard = CHANNEL.lock().unwrap();
        let Some(ch) = guard.as_mut().filter(|ch| ch.owner == id) else {
            return op.starts_with("terminal_").then_some(-6);
        };
        ch.check_timeout();
        let number = ch.number;
        if op == "close" || (op == "terminal_stop" && v["terminal_id"] == number) {
            let opened = ch.state == State::Live;
            ch.finish("closed");
            drop(guard);
            SID.lock().unwrap().take();
            CHANNEL.lock().unwrap().take();
            if opened {
                ffi::session_close_terminal(id, number);
            }
            return None; // Caller serializes session commands including auth changes and close.
        }
        if v["terminal_id"] != number || ch.state == State::Ended {
            return Some(-6);
        }
        match op {
            "terminal_open" if ch.state == State::Approved => {
                ch.state = State::Opening;
                drop(guard);
                ffi::session_open_terminal(id, number, 24, 80);
            }
            "terminal_input" if ch.state == State::Live => {
                let Some(text) = v["text"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 4096)
                else {
                    return Some(-1);
                };
                drop(guard);
                ffi::session_send_terminal_input(id, number, text.to_owned());
            }
            "terminal_resize" if ch.state == State::Live => {
                let Some(rows) = v["rows"].as_u64().filter(|n| (2..=100).contains(n)) else {
                    return Some(-1);
                };
                let Some(cols) = v["cols"].as_u64().filter(|n| (8..=240).contains(n)) else {
                    return Some(-1);
                };
                drop(guard);
                ffi::session_resize_terminal(id, number, rows as u32, cols as u32);
            }
            _ => return Some(-6),
        }
        Some(0)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn actual_codec_event_sink_and_abi_reject_stale_commands_and_oversize_output() {
            use crate::ui_session_interface::InvokeUiSession;
            use base::message_proto::{TerminalData, TerminalOpened, TerminalResponse};
            let _test = PREVIEW_TEST_LOCK.lock().unwrap();
            let id = Uuid::new_v4();
            let handler = flutter::FlutterHandler::default();
            handler.preview_test_sink(id);
            *SID.lock().unwrap() = Some((id, true));
            *CHANNEL.lock().unwrap() = Some(Channel::new(id, "0000000001", 7));
            let read = || unsafe {
                let n = dk_read(5, std::ptr::null_mut(), usize::MAX);
                assert!(n > 0 && n < 90000);
                let mut bytes = vec![0u8; n];
                assert_eq!(dk_read(5, bytes.as_mut_ptr(), n - 1), n);
                assert_eq!(dk_read(5, bytes.as_mut_ptr(), n), n);
                serde_json::from_slice::<Value>(&bytes).unwrap()
            };
            let send = |op: &str, num: i32| {
                let data = json!({"op":op,"terminal_id":num}).to_string();
                unsafe { dk_send(data.as_ptr(), data.len()) }
            };
            assert!(current(Some(id)));
            assert!(!current(Some(Uuid::new_v4())));
            assert_eq!(send("terminal_stop", 8), -6);
            assert_eq!(send("terminal_input", 7), -6);
            assert_eq!(send("terminal_open", 7), -6);
            assert_eq!(send("display", 7), -6);
            assert_eq!(send("password", 7), -6);
            event(
                &Uuid::new_v4(),
                r#"{"name":"connection_ready","secure":false}"#,
            );
            handler.set_connection_type(true, true, "TCP", "", "");
            handler.push_event("peer_info", &[("platform", "Windows")], &[]);
            assert_eq!(read()["name"], "terminal_grant");
            // Keep all test data local. No call to a real terminal service.
            {
                let mut guard = CHANNEL.lock().unwrap();
                let ch = guard.as_mut().unwrap();
                assert_eq!(ch.state, State::Approved);
                ch.state = State::Opening;
            }
            let mut response = TerminalResponse::new();
            response.set_opened(TerminalOpened {
                terminal_id: 7,
                success: true,
                ..Default::default()
            });
            handler.handle_terminal_response(response);
            assert_eq!(read()["type"], "opened");
            let output = |bytes: &[u8]| {
                let mut response = TerminalResponse::new();
                response.set_data(TerminalData {
                    terminal_id: 7,
                    compressed: true,
                    data: hbb_common::compress::compress(bytes).into(),
                    ..Default::default()
                });
                handler.handle_terminal_response(response);
            };
            for packet in [b"A", b"B", b"C"] {
                output(packet);
            }
            for part in ["QQ==", "Qg==", "Qw=="] {
                assert_eq!(read()["data"], part);
            }
            output(&vec![0; 65536]);
            assert_eq!(read()["data"].as_str().unwrap().len(), MAX_BASE64);
            output(&vec![0; 65537]);
            assert_eq!(read()["reason"], "invalid");
            assert!(!current(Some(id)));
            assert_eq!(send("terminal_input", 7), -6);
            assert_eq!(send("terminal_stop", 7), 0);
            assert_eq!(send("terminal_stop", 7), -5);
            handler.push_event("peer_info", &[("platform", "Windows")], &[]);
            assert_eq!(take(0), Err(0));
            assert!(!current(Some(id)));
            assert!(EVENT.lock().unwrap().is_empty());
        }
        fn waiting() -> Channel {
            let mut ch = Channel::new(Uuid::new_v4(), "0000000001", 7);
            ch.receive(&json!({"name":"connection_ready","secure":"true"}));
            ch.receive(&json!({"name":"msgbox","type":"wait-remote-accept-nook"}));
            assert_eq!(ch.state, State::Waiting);
            ch
        }
        fn read(ch: &mut Channel) -> Value {
            let need = ch.next(0).unwrap_err();
            assert!(need > 0);
            assert_eq!(ch.next(need - 1), Err(need));
            serde_json::from_slice(&ch.next(need).unwrap()).unwrap()
        }
        fn opening() -> Channel {
            let mut ch = waiting();
            ch.receive(&json!({"name":"peer_info"}));
            assert_eq!(read(&mut ch)["name"], "terminal_grant");
            ch.state = State::Opening;
            ch
        }
        fn opened(replay: bool) -> Value {
            json!({"name":"terminal_response","terminal_id":7,"type":"opened","success":true,"replay_terminal_output":replay})
        }
        fn live() -> Channel {
            let mut ch = opening();
            ch.receive(&opened(false));
            assert_eq!(read(&mut ch)["type"], "opened");
            ch
        }
        fn packet(data: &str) -> Value {
            json!({"name":"terminal_response","terminal_id":7,"type":"data","data":data})
        }
        #[test]
        fn heartbeat_cannot_revive_a_stale_or_expired_channel() {
            let _guard = PREVIEW_TEST_LOCK.lock().unwrap();
            let mut ch = live();
            let id = ch.owner;
            ch.receive(&packet("YQ=="));
            let deadline = Instant::now() + Duration::from_secs(1);
            ch.deadline = deadline;
            *CHANNEL.lock().unwrap() = Some(ch);
            heartbeat(Some(Uuid::new_v4()));
            assert_eq!(CHANNEL.lock().unwrap().as_ref().unwrap().deadline, deadline);
            heartbeat(Some(id));
            let mut guard = CHANNEL.lock().unwrap();
            let ch = guard.as_mut().unwrap();
            assert!(ch.deadline > deadline);
            ch.deadline = Instant::now();
            drop(guard);
            heartbeat(Some(id));
            assert!(!current(Some(id)));
            let mut ch = CHANNEL.lock().unwrap().take().unwrap();
            assert_eq!(read(&mut ch)["reason"], "interrupted");
            assert_eq!(ch.next(0), Err(0));
        }

        #[test]
        fn preserves_split_output_and_ignores_unrelated_events() {
            let mut ch = live();
            let parts = ["5A==", "uA==", "rQ==", "DQo="];
            for part in parts {
                ch.receive(&packet(part));
                ch.receive(&json!({"name":"clipboard","text":"unused"}));
                ch.receive(&json!({"name":"terminal_response","terminal_id":8,"type":"closed"}));
            }
            for part in parts {
                assert_eq!(read(&mut ch), packet(part));
            }
            assert_eq!(ch.bytes, 0);
            assert_eq!(ch.next(1), Err(0));
        }
        #[test]
        fn insecure_denied_expired_wrong_order_and_replay_end_once() {
            let mut ch = Channel::new(Uuid::new_v4(), "0000000001", 7);
            ch.receive(&json!({"name":"peer_info"}));
            assert_eq!(ch.state, State::Connecting);
            ch.receive(&json!({"name":"connection_ready","secure":false}));
            assert_eq!(read(&mut ch)["reason"], "insecure");
            let mut ch = waiting();
            ch.receive(&json!({"name":"msgbox","type":"error"}));
            ch.receive(&json!({"name":"peer_info"}));
            assert_eq!(read(&mut ch)["reason"], "denied");
            assert_eq!(ch.next(0), Err(0));
            let mut ch = opening();
            ch.deadline = Instant::now();
            ch.receive(&opened(false));
            assert_eq!(read(&mut ch)["reason"], "expired");
            let mut ch = waiting();
            ch.receive(&opened(false));
            assert_eq!(read(&mut ch)["reason"], "invalid");
            let mut ch = opening();
            ch.receive(&opened(true));
            assert_eq!(read(&mut ch)["reason"], "invalid");
        }
        #[test]
        fn closed_or_over_limit_purges_unread_bytes() {
            for (size, count, reason) in [
                (4, 1, "closed"),
                (4, MAX_PACKETS + 1, "overflow"),
                (MAX_BASE64, 26, "overflow"),
                (MAX_BASE64 + 1, 1, "invalid"),
            ] {
                let mut ch = live();
                let data = packet(&"A".repeat(size));
                for _ in 0..count {
                    ch.receive(&data);
                }
                ch.receive(&json!({"name":"terminal_response","terminal_id":7,"type":"closed"}));
                ch.receive(&data);
                assert_eq!(read(&mut ch)["reason"], reason);
                assert_eq!(ch.bytes, 0);
                assert_eq!(ch.next(0), Err(0));
            }
        }
    }
}
