"""Common desktop and Android watch-only policy for the isolated engine."""
def install(patch):
    patch("client/io_loop.rs", b"fn viewer_message_allowed(data: &Data) -> bool {", b"""
// Only accept one canonical video preference. A mixed message might also
// change remote permissions, the clipboard or privacy settings.
fn viewer_video_preference(msg: &Message) -> bool {
    let option = msg.misc().option();
    let mut clean = OptionMessage::default();
    let quality = option.custom_image_quality;
    if matches!(option.custom_fps, 30 | 60 | 90 | 120 | 160) {
        clean.custom_fps = option.custom_fps;
    } else if quality & 255 == 0 && (1..=10000).contains(&(quality >> 8)) {
        clean.custom_image_quality = quality;
    } else {
        return false;
    }
    let mut misc = Misc::new();
    misc.set_option(clean);
    let mut expected = Message::new();
    expected.set_misc(misc);
    msg == &expected
}

fn viewer_message_allowed(data: &Data) -> bool {
    if let Data::Message(msg) = data {
        if viewer_video_preference(msg) { return true; }
    }""")
    patch("client/io_loop.rs", b"    fn viewer_rejects_input_and_elevation_but_allows_video_feedback() {", b"""    fn viewer_allows_only_canonical_video_preferences() {
        let allowed = |fps, quality, audio| {
            let mut opt = OptionMessage::default();
            opt.custom_fps = fps;
            opt.custom_image_quality = quality;
            if audio { opt.disable_audio = option_message::BoolOption::Yes.into(); }
            let mut misc = Misc::new();
            misc.set_option(opt);
            let mut msg = Message::new();
            msg.set_misc(misc);
            viewer_message_allowed(&Data::Message(msg))
        };
        for fps in [30, 60, 90, 120, 160] { assert!(allowed(fps, 0, false)); }
        for q in [1, 80, 10000] { assert!(allowed(0, q << 8, false)); }
        for fps in [-1, 0, 1, 161] { assert!(!allowed(fps, 0, false)); }
        for q in [-256, 1, 257, 10001 << 8] { assert!(!allowed(0, q, false)); }
        assert!(!allowed(120, 256, false));
        assert!(!allowed(120, 0, true));
        assert!(!allowed(0, 256, true));
    }
    #[test]
    fn viewer_rejects_input_and_elevation_but_allows_video_feedback() {""")

    # Preview uses explicit text exchange. Do not start native clipboard listeners,
    # send an initial snapshot, or allow peer preferences to override consent.
    patch("client.rs", b'if view_only || self.get_toggle_option("disable-clipboard") {',
          b'if matches!(self.conn_type, ConnType::DEFAULT_CONN) || view_only || self.get_toggle_option("disable-clipboard") {')
    patch("client.rs", b'if !view_only && self.get_toggle_option(keys::OPTION_ENABLE_FILE_COPY_PASTE) {',
          b'if self.conn_type != ConnType::DEFAULT_CONN && !view_only && self.get_toggle_option(keys::OPTION_ENABLE_FILE_COPY_PASTE) {')
    patch("client/io_loop.rs", b"if self.handler.is_default() {\n                            // Startup notifications",
          b"if self.handler.preview_owner.is_none() && self.handler.is_default() {\n                            // Startup notifications")
    for variant,items in [("Clipboard(cb)", "std::slice::from_ref(&cb)"), ("MultiClipboards(_mcb)", "&_mcb.clipboards")]:
        marker = ("Some(message::Union::"+variant+") => {\n                    let clipboard_allowed = {").encode()
        patch("client/io_loop.rs", marker, ("""Some(message::Union::"""+variant+""") if self.handler.preview_owner.is_some() => {
                    if self.is_connected && *self.handler.server_keyboard_enabled.read().unwrap()
                        && *self.handler.server_clipboard_enabled.read().unwrap() {
                        crate::preview::receive_text(self.handler.preview_owner.unwrap(), """+items+""");
                    }
                }
                """).encode()+marker)
    patch("ui_session_interface.rs", b'#[cfg(not(target_os = "ios"))]\n    pub fn is_text_clipboard_required(&self) -> bool {\n        *self.server_clipboard_enabled.read().unwrap()\n            && *self.server_keyboard_enabled.read().unwrap()\n            && !self.lc.read().unwrap().disable_clipboard.v',
        b'#[cfg(not(target_os = "ios"))]\n    pub fn is_text_clipboard_required(&self) -> bool {\n        self.preview_owner.is_none() && *self.server_clipboard_enabled.read().unwrap()\n            && *self.server_keyboard_enabled.read().unwrap()\n            && !self.lc.read().unwrap().disable_clipboard.v')
