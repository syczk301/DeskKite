// A single authorized remote-desktop session can hold a short-lived privacy
// screen. Only the host's session poll may renew its heartbeat.
use serde_json::Value;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(super) use native::Host;

const CONFIRM: Duration = Duration::from_secs(15);
const LIMIT: Duration = Duration::from_secs(600);
const STALE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Owner(i64, String);

fn owner(peers: &[Value]) -> Option<Owner> {
    let [p] = peers else { return None };
    let id = p["id"].as_i64()?;
    let peer = p["peer_id"].as_str()?.trim();
    (id > 0
        && !peer.is_empty()
        && p["authorized"] == true
        && p["disconnected"] == false
        && p["preview_input_paused"] == false
        && p["keyboard"] == true
        && p["is_file_transfer"] == false
        && p["is_view_camera"] == false
        && p["is_terminal"] == false
        && p["port_forward"] == "")
        .then(|| Owner(id, peer.to_owned()))
}

#[derive(PartialEq, Debug)]
enum Action {
    Wait,
    Show,
    Stop,
}

struct Lease {
    last: Instant,
    expires: Instant,
    visible: bool,
}

impl Lease {
    fn new(now: Instant) -> Self {
        Self {
            last: now,
            expires: now + CONFIRM,
            visible: false,
        }
    }
    fn poll(&mut self, now: Instant, heartbeat: Option<Instant>, key: bool, remote: bool) -> Action {
        if now >= self.expires || now.duration_since(self.last) >= STALE {
            return Action::Stop;
        }
        if let Some(t) = heartbeat {
            self.last = self.last.max(t.min(now));
        }
        // On a remote start the local hotkey always means stop, even during setup.
        if key && (self.visible || remote) {
            return Action::Stop;
        }
        if self.visible || !(key || (remote && heartbeat.is_some())) {
            return Action::Wait;
        }
        self.visible = true;
        self.expires = now + LIMIT;
        Action::Show
    }
}

#[cfg(test)]
fn controller() -> Value {
    serde_json::json!({"id":74,"peer_id":"a","authorized":true,"disconnected":false,
        "preview_input_paused":false,"keyboard":true,"is_file_transfer":false,
        "is_view_camera":false,"is_terminal":false,"port_forward":""})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_authorized_desktop_controller_can_hold_the_curtain() {
        let p = controller();
        let one = |p: &Value| owner(std::slice::from_ref(p));
        assert_eq!(one(&p), Some(Owner(74, "a".into())));
        assert!(owner(&[]).is_none());
        assert!(owner(&[p.clone(), p.clone()]).is_none());
        for k in p.as_object().unwrap().keys() {
            let mut q = p.clone();
            q[k] = Value::Null;
            assert!(one(&q).is_none(), "{k}");
            if let Some(b) = p[k].as_bool() {
                q[k] = Value::Bool(!b);
                assert!(one(&q).is_none(), "{k}");
            }
        }
        let mut q = p.clone();
        q["peer_id"] = "b".into();
        assert_ne!(one(&p), one(&q));
        q["peer_id"] = "a".into();
        q["id"] = 75.into();
        assert_ne!(one(&p), one(&q));
    }

    #[test]
    fn verified_remote_start_requires_live_host_and_local_key_always_stops() {
        let t = Instant::now();
        let mut lease = Lease::new(t);
        assert_eq!(lease.poll(t, None, false, true), Action::Wait);
        assert_eq!(lease.poll(t, Some(t), false, true), Action::Show);
        assert_eq!(lease.poll(t, Some(t), false, true), Action::Wait);
        assert_eq!(lease.poll(t, Some(t), true, true), Action::Stop);
        let mut lease = Lease::new(t);
        assert_eq!(lease.poll(t, Some(t), true, true), Action::Stop);
        assert_eq!(lease.poll(t+STALE, Some(t+STALE), false, true), Action::Stop);
    }

    #[test]
    fn local_start_needs_hotkey_and_hotkey_can_restore() {
        let t = Instant::now();
        let mut lease = Lease::new(t);
        for i in 0..15 {
            let at = t + Duration::from_secs(i);
            assert_eq!(lease.poll(at, Some(at), false, false), Action::Wait);
        }
        assert_eq!(lease.poll(t + CONFIRM, None, true, false), Action::Stop);
        let mut lease = Lease::new(t);
        assert_eq!(lease.poll(t, None, true, false), Action::Show);
        assert_eq!(lease.poll(t, None, true, false), Action::Stop);
    }

    #[test]
    fn no_renewal_after_a_stall_or_at_the_hard_limit() {
        let t = Instant::now();
        let mut lease = Lease::new(t);
        assert_eq!(lease.poll(t, None, true, false), Action::Show);
        assert_eq!(lease.poll(t + STALE, Some(t + STALE), false, false), Action::Stop);
        let mut lease = Lease::new(t);
        assert_eq!(lease.poll(t, None, true, false), Action::Show);
        for i in 1..600 {
            let at = t + Duration::from_secs(i);
            assert_eq!(lease.poll(at, Some(at), false, false), Action::Wait);
        }
        assert_eq!(lease.poll(t + LIMIT, Some(t + LIMIT), false, false), Action::Stop);
    }
}
