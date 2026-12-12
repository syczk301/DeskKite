use gpui::{Keystroke, Modifiers};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyboardPeer {
    Android,
    Windows,
    Other,
}

impl KeyboardPeer {
    pub(crate) fn from_platform(name: &str) -> Self {
        if name.eq_ignore_ascii_case("android") {
            Self::Android
        } else if name.eq_ignore_ascii_case("windows") {
            Self::Windows
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldKey {
    pub(crate) local: String,
    pub(crate) text: String,
    pub(crate) modifiers: Modifiers,
    pub(crate) commit_text: bool,
}

impl HeldKey {
    pub(crate) fn from_stroke(
        k: &Keystroke, mapped: &str, modifiers: Modifiers, peer: KeyboardPeer, caps: bool,
    ) -> Self {
        let printable = |s: &str| s.chars().count() == 1 && !s.chars().any(char::is_control);
        let use_layout = peer != KeyboardPeer::Other && printable(mapped)
            && !modifiers.control && !modifiers.alt && !modifiers.platform;
        let mut text = mapped.to_owned();
        if use_layout {
            // GPUI exposes the layout glyph separately from the shortcut name
            // and translates it without the Caps Lock flag on both platforms.
            if let Some(glyph) = k.key_char.as_deref().filter(|s| printable(s)) {
                text = glyph.to_owned();
            } else if modifiers.shift {
                text.make_ascii_uppercase();
            }
            if caps && text.len() == 1 && text.as_bytes()[0].is_ascii_alphabetic() {
                if text.as_bytes()[0].is_ascii_uppercase() { text.make_ascii_lowercase(); }
                else { text.make_ascii_uppercase(); }
            }
        }
        Self { local: k.key.clone(), text, modifiers, commit_text: peer == KeyboardPeer::Android && use_layout }
    }

    pub(crate) fn message(&self, down: bool) -> Option<Value> {
        if self.commit_text {
            // A text commit has no matching release on the Android IME.
            return down.then(|| json!({"op":"text", "text":self.text}));
        }
        let m = self.modifiers;
        Some(json!({"op":"key","text":self.text,"down":down,"alt":m.alt,
            "ctrl":m.control,"shift":m.shift,"cmd":m.platform}))
    }
}
