// The account service attests the peer identity. Only the local host window
// may decide on a request. All state is process-local and expires fail-closed.
#[cfg(any(target_os = "macos", windows))]
pub(crate) mod terminal_host {
    use super::*;
    use base::message_proto::{terminal_action::Union, TerminalAction};
    use std::time::{Duration, Instant};

    const INVITE: Duration = Duration::from_secs(120);
    const DECIDE: Duration = Duration::from_secs(25);
    const HEARTBEAT: Duration = Duration::from_secs(4);

    #[cfg(target_os = "macos")]
    fn local_console() -> bool {
        use core_foundation::{
            base::{CFType, TCFType},
            boolean::CFBoolean,
            dictionary::{CFDictionary, CFDictionaryRef},
            number::CFNumber,
            string::CFString,
        };
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
            fn geteuid() -> u32;
        }
        unsafe {
            let uid = geteuid();
            let ptr = CGSessionCopyCurrentDictionary();
            if uid == 0 || ptr.is_null() {
                return false;
            }
            let session = CFDictionary::<CFString, CFType>::wrap_under_create_rule(ptr);
            let flag = |name: &str| {
                session
                    .find(&CFString::new(name))
                    .and_then(|v| v.downcast::<CFBoolean>())
                    .map(bool::from)
            };
            flag("kCGSSessionOnConsoleKey") == Some(true)
                && flag("kCGSessionLoginDoneKey") == Some(true)
                && !session.contains_key(&CFString::new("CGSSessionScreenIsLocked"))
                && session
                    .find(&CFString::new("kCGSSessionUserIDKey"))
                    .and_then(|v| v.downcast::<CFNumber>())
                    .and_then(|n| n.to_i64())
                    == Some(uid as i64)
        }
    }

    #[cfg(windows)]
    fn local_console() -> bool {
        crate::platform::preview_terminal_console()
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
                .is_some_and(|a| a.iter().any(|d| d["id"] == peer && d["online"] == true))
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Stage {
        Armed,
        Pending,
        Approved,
        Live(i32),
    }
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    struct Invitation {
        cancelled: Arc<AtomicBool>,
        key: Uuid,
        phase: Stage,
        expires: Instant,
        last_ui: Instant,
        route: i32,
        peer: String,
    }
    impl Drop for Invitation {
        fn drop(&mut self) {
            // Stop already-queued input even if the network thread is blocked in send.
            self.cancelled.store(true, Ordering::Release);
        }
    }
    pub(crate) fn cancellation(number: i32) -> Option<Arc<AtomicBool>> {
        let mut s = STATE.lock().unwrap();
        s.expire(Instant::now());
        s.invitation
            .as_ref()
            .filter(|i| i.phase == Stage::Live(number))
            .map(|i| i.cancelled.clone())
    }
    #[derive(Default)]
    struct Registry {
        invitation: Option<Invitation>,
        connections: usize,
    }
    static STATE: Mutex<Registry> = Mutex::new(Registry {
        invitation: None,
        connections: 0,
    });

    impl Registry {
        fn expire(&mut self, now: Instant) {
            if self.invitation.as_ref().is_some_and(|i| {
                now.saturating_duration_since(i.last_ui) >= HEARTBEAT
                    || i.cancelled.load(Ordering::Acquire)
                    || now >= i.expires
            }) {
                self.invitation = None;
            }
        }
        fn arm(&mut self, now: Instant) -> bool {
            self.expire(now);
            if self.connections != 0 || self.invitation.is_some() {
                return false;
            }
            self.invitation = Some(Invitation {
                cancelled: Arc::new(AtomicBool::new(false)),
                key: Uuid::new_v4(),
                phase: Stage::Armed,
                expires: now + INVITE,
                last_ui: now,
                route: 0,
                peer: String::new(),
            });
            true
        }
        fn request(&mut self, route: i32, peer: &str, now: Instant) -> Option<Uuid> {
            self.expire(now);
            if self.connections != 1 || route <= 0 {
                return None;
            }
            let i = self
                .invitation
                .as_mut()
                .filter(|i| i.phase == Stage::Armed)?;
            i.phase = Stage::Pending;
            i.key = Uuid::new_v4();
            i.route = route;
            i.peer = peer.to_owned();
            i.expires = now + DECIDE;
            Some(i.key)
        }
        fn decide(&mut self, key: Uuid, route: i32, peer: &str, allow: bool, now: Instant) -> bool {
            self.expire(now);
            let Some(i) = self
                .invitation
                .as_mut()
                .filter(|i| i.key == key && i.route == route && i.peer == peer)
            else {
                return false;
            };
            if !allow {
                self.invitation = None;
                return true;
            }
            if self.connections != 1 || i.phase != Stage::Pending {
                return false;
            }
            i.phase = Stage::Approved;
            true
        }
        fn active(&mut self, key: Uuid, now: Instant) -> Option<&mut Invitation> {
            self.expire(now);
            self.invitation
                .as_mut()
                .filter(|i| i.key == key && self.connections == 1)
        }
        fn packet(&mut self, key: Uuid, a: &TerminalAction, now: Instant) -> bool {
            let Some(i) = self.active(key, now) else {
                return false;
            };
            let valid_size = |r, c| (2..=100).contains(&r) && (8..=240).contains(&c);
            match (i.phase, a.union.as_ref()) {
                (Stage::Approved, Some(Union::Open(o)))
                    if o.terminal_id > 0 && valid_size(o.rows, o.cols) =>
                {
                    i.phase = Stage::Live(o.terminal_id);
                    i.expires = now + terminal_client::LIVE_TIMEOUT;
                    true
                }
                (Stage::Live(n), Some(Union::Data(d))) => {
                    d.terminal_id == n && !d.compressed && (1..=4096).contains(&d.data.len())
                }
                (Stage::Live(n), Some(Union::Resize(r))) => {
                    r.terminal_id == n && valid_size(r.rows, r.cols)
                }
                (Stage::Live(n), Some(Union::Close(c))) if c.terminal_id == n => {
                    self.invitation = None;
                    true
                }
                _ => false,
            }
        }
    }

    pub(crate) struct Lease {
        route: i32,
        key: Option<Uuid>,
    }
    impl Lease {
        pub(crate) fn enter(route: i32) -> Option<Self> {
            let mut s = STATE.lock().unwrap();
            s.expire(Instant::now());
            if s.invitation
                .as_ref()
                .is_some_and(|i| i.phase != Stage::Armed || s.connections != 0)
            {
                return None;
            }
            s.connections += 1;
            Some(Self { route, key: None })
        }
        pub(crate) fn accepts(&self, terminal: bool) -> bool {
            let mut s = STATE.lock().unwrap();
            s.expire(Instant::now());
            match s.invitation.as_ref() {
                Some(i) => {
                    terminal && i.phase == Stage::Armed && self.key.is_none() && s.connections == 1
                }
                None => !terminal && self.key.is_none(),
            }
        }
        pub(crate) fn pending(&mut self, peer: &str) -> bool {
            if !listed(peer) || !local_console() {
                return false;
            }
            self.key = STATE
                .lock()
                .unwrap()
                .request(self.route, peer, Instant::now());
            self.key.is_some()
        }
        fn valid(&self, approved: bool) -> bool {
            let Some(key) = self.key else { return false };
            let mut s = STATE.lock().unwrap();
            s.active(key, Instant::now())
                .is_some_and(|i| !approved || matches!(i.phase, Stage::Approved | Stage::Live(_)))
        }
        pub(crate) fn heartbeat(&self) {
            let Some(key) = self.key else { return };
            let mut state = STATE.lock().unwrap();
            let now = Instant::now();
            if let Some(i) = state.active(key, now) {
                if matches!(i.phase, Stage::Live(_)) {
                    i.expires = now + terminal_client::LIVE_TIMEOUT;
                }
            }
        }
        pub(crate) fn permitted(&self) -> bool {
            self.valid(true)
        }
        pub(crate) fn present(&self) -> bool {
            self.valid(false) && local_console()
        }
        pub(crate) fn packet(&self, action: &TerminalAction) -> bool {
            let Some(key) = self.key else { return false };
            // A lock or console change can happen between UI heartbeats.
            // Check again at dispatch, before the action reaches the service.
            let local = local_console();
            let mut state = STATE.lock().unwrap();
            if !local {
                if state.invitation.as_ref().is_some_and(|i| i.key == key) {
                    state.invitation = None;
                }
                return false;
            }
            state.packet(key, action, Instant::now())
        }
    }
    impl Drop for Lease {
        fn drop(&mut self) {
            let mut s = STATE.lock().unwrap();
            s.connections = s.connections.saturating_sub(1);
            if s.invitation
                .as_ref()
                .is_some_and(|i| Some(i.key) == self.key)
            {
                s.invitation = None
            }
        }
    }
    pub fn busy() -> bool {
        STATE.lock().unwrap().invitation.is_some()
    }
    pub fn revoke() {
        STATE.lock().unwrap().invitation = None
    }
    fn directory_ready() -> bool {
        LOGIN.lock().unwrap().as_ref().is_some_and(|login| {
            login["terminal_identity_version"].as_u64() == Some(1)
                && login["token"].as_str().map(str::len) == Some(43)
        })
    }
    pub fn account_updated(changed: bool) {
        let mut state = STATE.lock().unwrap();
        if changed
            || !directory_ready()
            || state
                .invitation
                .as_ref()
                .is_some_and(|i| !i.peer.is_empty() && !listed(&i.peer))
        {
            state.invitation = None;
        }
    }
    pub fn arm() -> bool {
        if !HOST.is_completed()
            || SID.lock().unwrap().is_some()
            || !local_console()
            || !directory_ready()
        {
            return false;
        }
        STATE.lock().unwrap().arm(Instant::now())
    }
    pub fn status() -> Vec<u8> {
        if !busy() {
            return b"{}".to_vec();
        }
        let local = local_console();
        let mut s = STATE.lock().unwrap();
        let now = Instant::now();
        s.expire(now);
        let Some(i) = s.invitation.as_mut() else {
            return b"{}".to_vec();
        };
        if !local || !i.peer.is_empty() && !listed(&i.peer) {
            s.invitation = None;
            return b"{}".to_vec();
        }
        i.last_ui = now;
        let state = match i.phase {
            Stage::Armed => "armed",
            Stage::Pending => "pending",
            Stage::Approved => "approved",
            Stage::Live(_) => "live",
        };
        json!({"state":state,"id":i.route,"peer":i.peer,"key":i.key.to_string(),
            "seconds":i.expires.saturating_duration_since(now).as_millis().div_ceil(1000) as u64})
        .to_string()
        .into_bytes()
    }
    pub fn answer(v: &Value) -> bool {
        let Some(route) = v["id"].as_i64().and_then(|n| i32::try_from(n).ok()) else {
            return false;
        };
        let Some(key) = v["key"].as_str().and_then(|s| Uuid::parse_str(s).ok()) else {
            return false;
        };
        let (Some(peer), Some(allow)) = (v["peer"].as_str(), v["allow"].as_bool()) else {
            return false;
        };
        if allow {
            if !local_console() || !listed(peer) || SID.lock().unwrap().is_some() {
                return false;
            }
            let Ok(rows) = serde_json::from_str::<Vec<Value>>(&ffi::cm_get_clients_state()) else {
                return false;
            };
            let mut active = rows.iter().filter(|r| r["disconnected"] != true);
            if !active.next().is_some_and(|r| {
                r["id"] == route
                    && r["peer_id"] == peer
                    && r["is_terminal"] == true
                    && r["authorized"] == false
                    && r["from_switch"] != true
            }) || active.next().is_some()
            {
                return false;
            }
        }
        if !STATE
            .lock()
            .unwrap()
            .decide(key, route, peer, allow, Instant::now())
        {
            return false;
        }
        if route > 0 {
            ffi::cm_login_res(route, allow)
        }
        true
    }
    #[cfg(test)]
    pub(crate) fn fixture_live() -> Lease {
        assert!(STATE.lock().unwrap().arm(Instant::now()));
        let mut lease = Lease::enter(12).unwrap();
        let now = Instant::now();
        let mut state = STATE.lock().unwrap();
        let key = state.request(12, "fixture", now).unwrap();
        lease.key = Some(key);
        assert!(state.decide(key, 12, "fixture", true, now));
        let mut open = TerminalAction::new();
        open.set_open(base::message_proto::OpenTerminal {
            terminal_id: 7,
            rows: 24,
            cols: 80,
            ..Default::default()
        });
        assert!(state.packet(key, &open, now));
        lease
    }
    #[cfg(test)]
    pub(crate) fn fixture_ui_tick() {
        let mut state = STATE.lock().unwrap();
        let now = Instant::now();
        state.expire(now);
        if let Some(i) = state.invitation.as_mut() {
            i.last_ui = now;
        }
    }
    #[test]
    fn late_heartbeat_cannot_restore_revoked_input() {
        let _guard = PREVIEW_TEST_LOCK.lock().unwrap();
        let lease = fixture_live();
        let flag = cancellation(7).unwrap();
        let initial = STATE.lock().unwrap().invitation.as_ref().unwrap().expires;
        lease.heartbeat();
        assert!(STATE.lock().unwrap().invitation.as_ref().unwrap().expires >= initial);
        STATE.lock().unwrap().invitation.as_mut().unwrap().expires = Instant::now();
        lease.heartbeat();
        assert!(!lease.permitted());
        assert!(flag.load(Ordering::Acquire));
    }
    #[test]
    fn pending_writes_lose_authority_with_the_lease() {
        let _test = PREVIEW_TEST_LOCK.lock().unwrap();
        for end in 0..3 {
            let lease = fixture_live();
            let now = Instant::now();
            assert!(cancellation(8).is_none());
            let flag = cancellation(7).unwrap();
            assert!(!flag.load(Ordering::Acquire));
            match end {
                0 => revoke(),
                1 => STATE.lock().unwrap().expire(now + HEARTBEAT),
                _ => drop(lease),
            }
            assert!(flag.load(Ordering::Acquire));
            assert!(cancellation(7).is_none());
        }
    }
    #[test]
    fn admission_is_off_with_no_invitation_and_tracks_connection_lifetime() {
        let _test = PREVIEW_TEST_LOCK.lock().unwrap();
        assert!(!busy());
        let first = Lease::enter(10).unwrap();
        assert!(!first.accepts(true));
        assert!(first.accepts(false));
        assert!(!STATE.lock().unwrap().arm(Instant::now()));
        drop(first);
        assert!(STATE.lock().unwrap().arm(Instant::now()));
        let second = Lease::enter(11).unwrap();
        assert!(second.accepts(true));
        assert!(!second.accepts(false));
        assert!(Lease::enter(12).is_none());
        revoke();
        assert!(!second.accepts(true));
        drop(second);
        assert!(!busy());
        assert_eq!(STATE.lock().unwrap().connections, 0);
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use base::message_proto::{CloseTerminal, OpenTerminal, ResizeTerminal, TerminalData};
        const PEER: &str = "1234567890";
        fn pending(now: Instant) -> (Registry, Uuid) {
            let mut s = Registry::default();
            assert!(s.arm(now));
            s.connections = 1;
            let key = s.request(10, PEER, now).unwrap();
            (s, key)
        }
        fn open() -> TerminalAction {
            let mut a = TerminalAction::new();
            a.set_open(OpenTerminal {
                terminal_id: 7,
                rows: 24,
                cols: 80,
                ..Default::default()
            });
            a
        }
        #[test]
        fn local_decision_required_for_each_request() {
            let now = Instant::now();
            let (mut s, key) = pending(now);
            assert!(!s.arm(now));
            assert!(!s.packet(key, &open(), now));
            assert!(!s.decide(Uuid::new_v4(), 10, PEER, true, now));
            assert!(!s.decide(key, 11, PEER, true, now));
            assert!(!s.decide(key, 10, "1234567891", true, now));
            s.connections = 2;
            assert!(!s.decide(key, 10, PEER, true, now));
            s.connections = 1;
            assert!(s.decide(key, 10, PEER, false, now));
            assert!(!s.decide(key, 10, PEER, true, now));
            assert!(!s.packet(key, &open(), now));
            s.connections = 0;
            assert!(s.arm(now));
            s.connections = 1;
            let next = s.request(10, PEER, now).unwrap();
            assert_ne!(next, key);
            assert!(!s.decide(key, 10, PEER, true, now));
            assert!(s.decide(next, 10, PEER, true, now));
            assert!(!s.packet(key, &open(), now));
        }
        #[test]
        fn missing_host_and_timeout_fail_closed() {
            let t = Instant::now();
            let (mut s, k) = pending(t);
            assert!(!s.decide(k, 10, PEER, true, t + HEARTBEAT));
            let (mut s, k) = pending(t);
            s.invitation.as_mut().unwrap().last_ui = t + DECIDE;
            assert!(!s.decide(k, 10, PEER, true, t + DECIDE));
            let mut s = Registry::default();
            s.connections = 1;
            assert!(!s.arm(t));
            s.connections = 0;
            assert!(s.arm(t));
            s.invitation.as_mut().unwrap().last_ui = t + INVITE;
            s.connections = 1;
            assert!(s.request(10, PEER, t + INVITE).is_none());
            let (mut s, k) = pending(t);
            assert!(s.decide(k, 10, PEER, true, t));
            assert!(s.packet(k, &open(), t));
            assert!(s.active(k, t + HEARTBEAT).is_none());
        }
        #[test]
        fn one_bounded_terminal_per_consent() {
            let now = Instant::now();
            let (mut s, key) = pending(now);
            assert!(s.decide(key, 10, PEER, true, now));
            assert!(!s.decide(key, 10, PEER, true, now));
            let mut msg = TerminalAction::new();
            msg.set_resize(ResizeTerminal {
                terminal_id: 7,
                rows: 30,
                cols: 90,
                ..Default::default()
            });
            assert!(!s.packet(key, &msg, now));
            assert!(s.packet(key, &open(), now));
            assert!(!s.packet(key, &open(), now));
            assert!(s.packet(key, &msg, now));
            for (n, size, compressed, expected) in [
                (8, 1, false, false),
                (7, 0, false, false),
                (7, 4097, false, false),
                (7, 1, true, false),
                (7, 1, false, true),
            ] {
                msg.set_data(TerminalData {
                    terminal_id: n,
                    data: vec![65u8; size].into(),
                    compressed,
                    ..Default::default()
                });
                assert_eq!(s.packet(key, &msg, now), expected);
            }
            msg.set_close(CloseTerminal {
                terminal_id: 7,
                ..Default::default()
            });
            assert!(s.packet(key, &msg, now));
            assert!(s.active(key, now).is_none());
            assert!(!s.packet(key, &open(), now));
        }
    }
}
