// The transport moves bounded opaque records. No peer-supplied path goes to the filesystem.
pub(crate) mod files {
    use super::*;
    use base::message_proto::{Message, Misc};
    use std::collections::BTreeMap;
    type Reply = Box<dyn FnMut(Message) + Send>;
    static LINKS: Mutex<BTreeMap<i32, Reply>> = Mutex::new(BTreeMap::new());
    static INBOX: Mutex<VecDeque<Vec<u8>>> = Mutex::new(VecDeque::new());
    const MAX: usize = 131101;
    fn valid(b: &[u8]) -> bool {
        if !(21..=MAX).contains(&b.len()) || &b[..4] != b"DKF1" || b[5..21] == [0; 16] {
            return false;
        }
        match b[4] {
            0 => b.len()==21 && b[5..]==[1;16],
            1 => (30..=269).contains(&b.len()),
            2 => b.len() == 29,
            3 => b.len() > 29,
            4 | 5 => b.len() == 53,
            6 => b.len() == 21,
            // Retried receive acknowledgements wrap the original ACK, so
            // engines that predate recovery discard the whole record.
            7 => b.len() == 50 && &b[21..26] == b"DKF1\x02" && b[26..42] == b[5..21],
            _ => false,
        }
    }
    #[test]
    fn recovery_is_a_bound_receiver_record_only() {
        let mut packet = b"DKF1\x07".to_vec();
        packet.extend_from_slice(&[2; 16]);
        packet.extend_from_slice(b"DKF1\x02");
        packet.extend_from_slice(&[2; 16]);
        packet.extend_from_slice(&131072u64.to_be_bytes());
        assert!(valid(&packet));
        assert!(!sender_packet(&packet));
        for n in 0..50 { assert!(!valid(&packet[..n])); }
        for i in [5, 21, 25, 26, 41] {
            let mut bad = packet.clone();
            bad[i] ^= 1;
            assert!(!valid(&bad));
        }
        packet.push(0);
        assert!(!valid(&packet));
    }
    fn wrap(bytes: Vec<u8>) -> Message {
        let mut m = Misc::new();
        m.set_deskkite_file(bytes.into());
        let mut out = Message::new();
        out.set_misc(m);
        out
    }
    fn push(route: i32, b: &[u8]) {
        let mut q = INBOX.lock().unwrap();
        if q.len() >= 16 || q.iter().filter(|v| v[..4] == route.to_be_bytes()).count() >= 4 {
            return;
        }
        let mut row = Vec::with_capacity(4 + b.len());
        row.extend_from_slice(&route.to_be_bytes());
        row.extend_from_slice(b);
        q.push_back(row);
    }
    pub fn clear(route: i32) {
        INBOX
            .lock()
            .unwrap()
            .retain(|row| row[..4] != route.to_be_bytes());
    }
    pub fn take(cap: usize) -> Result<Vec<u8>, usize> {
        let mut q = INBOX.lock().unwrap();
        let n = q.front().map_or(0, Vec::len);
        if n == 0 || n > cap {
            return Err(n);
        }
        Ok(q.pop_front().unwrap())
    }
    static OUTBOX: Mutex<Option<(Uuid, bool)>> = Mutex::new(None);
    pub fn select_outbox(id: Option<Uuid>) {
        *OUTBOX.lock().unwrap() = id.map(|id|(id,false));
    }
    pub fn confirm_outbox(id: Uuid) -> bool {
        let mut current = OUTBOX.lock().unwrap();
        if *current != Some((id,false)) { return false; }
        *current = Some((id,true));
        true
    }
    pub fn sender_packet(data: &[u8]) -> bool {
        valid(data) && matches!(data[4], 0 | 1 | 3 | 4 | 6)
    }
    fn allowed(id: Uuid) -> bool {
        if !CLIP.lock().unwrap().secure || !cover_allowed(&id) {
            return false;
        }
        let Some(s) = flutter::sessions::get_session_by_session_id(&id) else {
            return false;
        };
        let yes = *s.server_file_transfer_enabled.read().unwrap()
            && *s.server_keyboard_enabled.read().unwrap();
        yes
    }
    pub fn from_host(id: Uuid, b: &[u8]) {
        if !valid(b) {
            return;
        }
        let sid = SID.lock().unwrap();
        if *sid == Some((id, true)) && *OUTBOX.lock().unwrap() == Some((id,true))
            && matches!(b[4], 0 | 2 | 5 | 6 | 7) {
            push(0, b)
        } else if *sid == Some((id, false)) && allowed(id) {
            push(0, b)
        }
    }
    pub fn dispatch(v: &Value) -> bool {
        let Some(route) = v["route"].as_i64().and_then(|n| i32::try_from(n).ok()) else {
            return false;
        };
        let Some(text) = v["text"].as_str().filter(|s| s.len() <= 174804) else {
            return false;
        };
        let Ok(data) = crate::decode64(text) else {
            return false;
        };
        if !valid(&data) {
            return false;
        }
        if route > 0 {
            let mut map = LINKS.lock().unwrap();
            if LOGIN.lock().unwrap().is_none() {
                return false;
            }
            let Some(reply) = map.get_mut(&route) else {
                return false;
            };
            reply(wrap(data));
            return true;
        }
        let sid = SID.lock().unwrap();
        let Some((id, watch)) = *sid else {
            return false;
        };
        let authorized = if watch {
            *OUTBOX.lock().unwrap() == Some((id,true)) && sender_packet(&data)
        } else { allowed(id) };
        if route != 0 || !authorized {
            return false;
        }
        let Some(s) = flutter::sessions::get_session_by_session_id(&id) else {
            return false;
        };
        let ok = s
            .sender
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|tx| tx.send(crate::client::Data::Message(wrap(data))).is_ok());
        ok
    }
    #[derive(Default)]
    pub struct Link {
        pub verified: bool,
        route: Option<i32>,
    }
    impl Link {
        pub fn incoming(
            &mut self,
            id: i32,
            data: &[u8],
            reply: impl FnMut(Message) + Send + 'static,
        ) {
            if !self.verified || id <= 0 || !valid(data) || LOGIN.lock().unwrap().is_none() {
                return;
            }
            if self.route.is_none() {
                if !matches!(data[4],0|1) {
                    return;
                }
                self.route = Some(id);
                LINKS.lock().unwrap().insert(id, Box::new(reply));
            }
            if self.route == Some(id) {
                if data[4]==0 {
                    if let Some(reply)=LINKS.lock().unwrap().get_mut(&id){reply(wrap(data.to_vec()));}
                }
                push(id, data)
            }
        }
        pub fn close(&mut self) {
            if let Some(id) = self.route.take() {
                LINKS.lock().unwrap().remove(&id);
                clear(id);
            }
        }
    }
    impl Drop for Link {
        fn drop(&mut self) {
            self.close()
        }
    }
}
