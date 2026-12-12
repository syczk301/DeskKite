"""Bind decoded output to the connection that started its video thread."""
def install(replace):
    # The video worker outlives its socket during reconnect. Carry the original
    # viewer id with the Session clone instead of reading the newest global id.
    replace("ui_session_interface.rs", b"    pub ui_handler: T,",
        b"    pub preview_owner: Option<uuid::Uuid>,\n    pub ui_handler: T,")
    replace("flutter.rs", b"        password: preset_password,",
        b"        preview_owner: Some(*session_id),\n        password: preset_password,")
    anchor=b"    let is_view_camera = session.is_view_camera();\n\n    std::thread::spawn(move || {"
    replace("client.rs",anchor,anchor+b"\n        crate::preview::VIDEO_OWNER.with(|s|s.set(session.preview_owner));")
