use base::message_proto::{key_event, ControlKey, KeyEvent, KeyboardMode};
use hbb_common::config::LocalConfig;

fn target(slot: &str, default: &str, right: bool) -> ControlKey {
    let value = LocalConfig::get_option(&format!("deskkite-win-key-{slot}"));
    resolve_target(&value, default, right)
}

fn resolve_target(value: &str, default: &str, right: bool) -> ControlKey {
    let deletion = default == "delete" || default == "backspace";
    let valid = if deletion { matches!(value, "delete" | "backspace") }
        else { matches!(value, "ctrl" | "alt" | "win") };
    let value = if valid { value } else { default };
    match (value, right) {
        ("ctrl", false) => ControlKey::Control,
        ("ctrl", true) => ControlKey::RControl,
        ("alt", false) => ControlKey::Alt,
        ("alt", true) => ControlKey::RAlt,
        ("win", false) => ControlKey::Meta,
        ("win", true) => ControlKey::RWin,
        ("backspace", _) => ControlKey::Backspace,
        ("delete", _) => ControlKey::Delete,
        _ => match default {
            "ctrl" => if right { ControlKey::RControl } else { ControlKey::Control },
            "alt" => if right { ControlKey::RAlt } else { ControlKey::Alt },
            "win" => if right { ControlKey::RWin } else { ControlKey::Meta },
            "delete" => ControlKey::Delete,
            _ => ControlKey::Backspace,
        },
    }
}

pub fn map_control(key: ControlKey) -> ControlKey {
    match key {
        ControlKey::Meta | ControlKey::RWin => target("command", "ctrl", key == ControlKey::RWin),
        ControlKey::Alt | ControlKey::RAlt => target("option", "alt", key == ControlKey::RAlt),
        ControlKey::Control | ControlKey::RControl => target("control", "win", key == ControlKey::RControl),
        ControlKey::Backspace => target("delete", "backspace", false),
        ControlKey::Delete => target("forward-delete", "delete", false),
        _ => key,
    }
}

pub fn map_event(msg: &mut KeyEvent) {
    if let Some(key_event::Union::ControlKey(key)) = msg.union {
        msg.set_control_key(map_control(key.enum_value_or_default()));
    }
    for key in &mut msg.modifiers {
        *key = map_control(key.enum_value_or_default()).into();
    }
    // Only Map packets contain scan codes; Translate packets contain Unicode.
    if msg.mode.enum_value_or_default() != KeyboardMode::Map { return; }
    use rdev::Key;
    let source = match rdev::win_key_from_scancode(msg.chr()) {
        Key::MetaLeft => ControlKey::Meta, Key::MetaRight => ControlKey::RWin,
        Key::ControlLeft => ControlKey::Control, Key::ControlRight => ControlKey::RControl,
        Key::Alt => ControlKey::Alt, Key::AltGr => ControlKey::RAlt,
        Key::Backspace => ControlKey::Backspace, Key::Delete => ControlKey::Delete,
        _ => return,
    };
    let key = match map_control(source) {
        ControlKey::Meta => Key::MetaLeft, ControlKey::RWin => Key::MetaRight,
        ControlKey::Control => Key::ControlLeft, ControlKey::RControl => Key::ControlRight,
        ControlKey::Alt => Key::Alt, ControlKey::RAlt => Key::AltGr,
        ControlKey::Backspace => Key::Backspace, ControlKey::Delete => Key::Delete,
        _ => return,
    };
    if let Some(code) = rdev::win_scancode_from_key(key) { msg.set_chr(code); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_custom_targets_preserve_side_and_key_family() {
        assert_eq!(resolve_target("", "ctrl", false), ControlKey::Control);
        assert_eq!(resolve_target("", "alt", false), ControlKey::Alt);
        assert_eq!(resolve_target("", "win", false), ControlKey::Meta);
        assert_eq!(resolve_target("", "backspace", false), ControlKey::Backspace);
        assert_eq!(resolve_target("", "delete", false), ControlKey::Delete);
        assert_eq!(resolve_target("alt", "ctrl", true), ControlKey::RAlt);
        assert_eq!(resolve_target("ctrl", "win", true), ControlKey::RControl);
        assert_eq!(resolve_target("delete", "backspace", false), ControlKey::Delete);
        assert_eq!(resolve_target("delete", "ctrl", false), ControlKey::Control);
    }
    #[test]
    fn translated_text_is_not_interpreted_as_scan_codes() {
        let mut event = KeyEvent::new();
        event.mode = KeyboardMode::Translate.into();
        event.set_chr(0x38);
        event.down = false;
        map_event(&mut event);
        assert_eq!(event.chr(), 0x38);
        assert!(!event.down);
    }
}

pub fn is_menu_modifier(key: rdev::Key) -> bool {
    use rdev::Key;
    let key = match key {
        Key::MetaLeft | Key::MetaRight => ControlKey::Meta,
        Key::ControlLeft | Key::ControlRight => ControlKey::Control,
        Key::Alt | Key::AltGr => ControlKey::Alt,
        _ => return false,
    };
    matches!(map_control(key), ControlKey::Meta | ControlKey::Alt)
}

pub fn control_source_scan_code() -> Option<u32> {
    for (source, key) in [(ControlKey::Meta, rdev::Key::MetaLeft),
        (ControlKey::Alt, rdev::Key::Alt), (ControlKey::Control, rdev::Key::ControlLeft)] {
        if map_control(source) == ControlKey::Control {
            return rdev::win_scancode_from_key(key);
        }
    }
    None
}
