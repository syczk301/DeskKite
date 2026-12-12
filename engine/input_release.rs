// Track only explicitly held legacy modifiers, never typed characters or text.
use base::message_proto::{key_event, ControlKey, KeyEvent, KeyboardMode};
use std::sync::Mutex;

#[derive(Default)]
struct Held(Vec<(i32, ControlKey)>);

impl Held {
    // Return true only when the shared OS key needs a physical edge.
    fn edge(&mut self, owner: i32, key: ControlKey, down: bool) -> bool {
        if down {
            if self.0.contains(&(owner, key)) { return false; }
            let first = !self.0.iter().any(|&(_, held)| held == key);
            self.0.push((owner, key));
            first
        } else {
            let Some(index) = self.0.iter().position(|&entry| entry == (owner, key)) else {
                return false;
            };
            self.0.remove(index);
            !self.0.iter().any(|&(_, held)| held == key)
        }
    }

    fn release(&mut self, owner: i32, mut lift: impl FnMut(ControlKey)) {
        while let Some(index) = self.0.iter().rposition(|&(id, _)| id == owner) {
            let key = self.0[index].1;
            if self.edge(owner, key, false) { lift(key); }
        }
    }
}

static HELD: Mutex<Held> = Mutex::new(Held(Vec::new()));

pub(super) fn key(owner: i32, msg: &KeyEvent) {
    if msg.mode.enum_value_or(KeyboardMode::Legacy) == KeyboardMode::Legacy {
        if let Some(key_event::Union::ControlKey(raw)) = &msg.union {
            use ControlKey::*;
            if let Ok(key @ (Control | RControl | Shift | RShift | Alt | RAlt | Meta | RWin)) = raw.enum_value() {
                let mut held = HELD.lock().unwrap();
                if held.edge(owner, key, msg.down) { super::handle_key(msg); }
                return;
            }
        }
    }
    super::handle_key(msg);
}

pub(super) fn release(owner: i32) {
    super::dk_release_pointer(owner);
    HELD.lock().unwrap().release(owner, |key| {
        let mut up = KeyEvent::new();
        up.mode = KeyboardMode::Legacy.into();
        up.set_control_key(key);
        super::handle_key(&up);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revocation_drains_modifiers_in_reverse_order_and_can_regrant() {
        use ControlKey::*;
        let mut held = Held::default();
        assert!(held.edge(1, Control, true));
        assert!(!held.edge(1, Control, true));
        assert!(held.edge(1, RShift, true));
        let mut ups = Vec::new();
        held.release(1, |key| ups.push(key));
        held.release(1, |_| panic!("double release"));
        assert_eq!(ups, [RShift, Control]);
        assert!(!held.edge(1, Control, false));
        assert!(held.edge(1, Control, true));
        assert!(held.edge(1, Control, false));
    }

    #[test]
    fn revoking_one_connection_preserves_other_owners() {
        use ControlKey::*;
        let mut held = Held::default();
        assert!(held.edge(1, Alt, true));
        assert!(!held.edge(2, Alt, true));
        assert!(held.edge(2, RAlt, true));
        held.release(1, |_| panic!("other session still holds Alt"));
        assert!(!held.edge(1, Alt, false));
        let mut ups = Vec::new();
        held.release(2, |key| ups.push(key));
        assert_eq!(ups, [RAlt, Alt]);
    }
}
