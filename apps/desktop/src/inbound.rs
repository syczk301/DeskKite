use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const ACK_TIMEOUT: Duration = Duration::from_secs(2);
#[derive(Default)]
pub(super) struct PauseRequests(HashMap<i64, Request>);

struct Request {
    peer: String,
    paused: bool,
    // None means that a retry is available. Only the host can confirm the change.
    deadline: Option<Instant>,
}

impl PauseRequests {
    pub fn sent(&mut self, id: i64, peer: &str, paused: bool, queued: bool, now: Instant) {
        self.0.insert(id, Request {
            peer: peer.to_owned(),
            paused,
            deadline: queued.then_some(now + ACK_TIMEOUT),
        });
    }

    pub fn feedback(&self, id: i64) -> Option<(&'static str, bool)> {
        self.0.get(&id).map(|r| match r.deadline {
            Some(_) => ("等待被控端确认…", true),
            None => ("未生效，请在本机重试", false),
        })
    }

    pub fn reconcile(&mut self, peers: &[Value], now: Instant) -> bool {
        let mut changed = false;
        self.0.retain(|id, request| {
            let state = peers.iter().find(|v| v["id"].as_i64() == Some(*id)
                && v["peer_id"].as_str() == Some(&request.peer))
                .and_then(|v| v["preview_input_paused"].as_bool());
            if state.is_none() || state == Some(request.paused) {
                changed = true;
                return false;
            }
            if request.deadline.is_some_and(|t| now >= t) {
                request.deadline = None;
                changed = true;
            }
            true
        });
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn independent_peers_wait_for_host_and_can_retry_after_timeout() {
        let now = Instant::now();
        let mut requests = PauseRequests::default();
        let mut peers = vec![json!({"id":1,"peer_id":"a","preview_input_paused":false}),
                             json!({"id":2,"peer_id":"b","preview_input_paused":false})];
        for (id, peer) in [(1, "a"), (2, "b")] {
            requests.sent(id, peer, true, true, now);
        }
        peers[0]["preview_input_paused"] = true.into();
        assert!(requests.reconcile(&peers, now));
        assert!(requests.feedback(1).is_none());
        assert!(requests.feedback(2).unwrap().1);
        assert!(requests.reconcile(&peers, now + ACK_TIMEOUT));
        assert!(!requests.feedback(2).unwrap().1);
        peers[1]["peer_id"] = "another".into();
        assert!(requests.reconcile(&peers, now + ACK_TIMEOUT));
        assert!(requests.feedback(2).is_none());
    }
}
