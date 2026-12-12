"""Wire the desktop host's per-connection pause into its existing local CM channel."""
from pathlib import Path


def install(patch):
    conn = "server/connection.rs"
    cm = "ui_cm_interface.rs"
    def add(file, before, after):
        patch(file, before.encode(), after.encode())

    # These messages use the existing local connection-manager IPC only.
    add("ipc.rs", "    SystemInfo(Option<String>),", """    #[cfg(any(target_os="macos",windows))]
    PreviewPauseInput { paused: bool, clicked_at: i64 },
    PreviewInputStatus(Option<bool>),
    SystemInfo(Option<String>),""")
    add(conn, "    disable_keyboard: bool,", "    preview_input_paused: bool,\n    disable_keyboard: bool,")
    add(conn, "            disable_keyboard: false,", "            preview_input_paused: false,\n            disable_keyboard: false,")
    add(conn, "        self.keyboard && !self.disable_keyboard", "        self.keyboard && !self.disable_keyboard && !self.preview_input_paused")
    add(conn, "async fn send_permission(&mut self, permission: Permission, enabled: bool) {", """async fn send_permission(&mut self, permission: Permission, enabled: bool) {
        let enabled = enabled && (permission != Permission::Keyboard || !self.preview_input_paused);""")
    marker = "                        ipc::Data::SwitchPermission{name, enabled} => {"
    add(conn, marker, """                        #[cfg(any(target_os="macos",windows))]
                        ipc::Data::PreviewPauseInput { paused: enabled, clicked_at } => {
                            let remote_cm = hbb_common::config::option2bool(keys::OPTION_ALLOW_REMOTE_CM_MODIFICATION,
                                &crate::common::get_local_option(keys::OPTION_ALLOW_REMOTE_CM_MODIFICATION));
                            let last_remote_action = CLICK_TIME.load(Ordering::SeqCst).max(MOUSE_MOVE_TIME.load(Ordering::SeqCst));
                            if preview_local_click_allowed(clicked_at, get_time(), last_remote_action, remote_cm)
                                && conn.preview_pause_available() && conn.preview_input_paused != enabled {
                                if enabled {
                                    let _ = conn.tx_input.send(MessageInput::ReleaseHeld);
                                    conn.dk_files.close();
                                }
                                conn.preview_input_paused = enabled;
                                conn.send_permission(Permission::Keyboard, conn.peer_keyboard_enabled()).await;
                                if let Some(s) = conn.server.upgrade() {
                                    s.write().unwrap().subscribe(super::clipboard_service::NAME,
                                        conn.inner.clone(), conn.can_sub_clipboard_service());
                                    s.write().unwrap().subscribe(NAME_CURSOR, conn.inner.clone(),
                                        conn.show_remote_cursor || conn.peer_keyboard_enabled());
                                }
                            }
                            conn.preview_report_pause();
                        }
""" + marker)
    marker = "    fn try_start_cm(&mut self, peer_id: String, name: String, authorized: bool) {"
    add(conn, marker, """    fn preview_pause_available(&self) -> bool {
        self.authorized && self.is_authed_remote_conn() && self.keyboard && !self.disable_keyboard
            && Self::permission(keys::OPTION_ENABLE_KEYBOARD, &self.control_permissions)
            && hbb_common::config::option2bool(keys::OPTION_ENABLE_PERM_CHANGE_IN_ACCEPT_WINDOW,
                &crate::get_builtin_option(keys::OPTION_ENABLE_PERM_CHANGE_IN_ACCEPT_WINDOW))
    }

    fn preview_report_pause(&mut self) {
        let state = self.preview_pause_available().then_some(self.preview_input_paused);
        self.send_to_cm(ipc::Data::PreviewInputStatus(state));
    }

""" + marker)
    add(conn, "            from_switch: self.from_switch,\n        });", "            from_switch: self.from_switch,\n        });\n        self.preview_report_pause();")
    add(conn, "conn.send_permission(Permission::Keyboard, enabled).await;", "conn.send_permission(Permission::Keyboard, enabled).await;\n                                conn.preview_report_pause();")
    add(conn, "self.disable_keyboard = q == BoolOption::Yes;", "self.disable_keyboard = q == BoolOption::Yes;\n                self.preview_report_pause();")

    add(cm, "    pub keyboard: bool,", "    pub keyboard: bool,\n    pub preview_input_paused: Option<bool>,")
    add(cm, "            name: name.clone(),\n            avatar,", "            name: name.clone(),\n            preview_input_paused: None,\n            avatar,")
    # Click-to-accept goes through Authorize after the first CM Login.
    add(conn, "        self.session_last_recv_time = SESSIONS", "        self.preview_report_pause();\n        self.session_last_recv_time = SESSIONS")
    marker = "                                Data::SwitchPermission { name, enabled } => {"
    add(cm, marker, """                                Data::PreviewInputStatus(state) => {
                                    if let Some(client) = CLIENTS.write().unwrap().get_mut(&self.conn_id) {
                                        client.preview_input_paused = state;
                                    }
                                }
""" + marker)
    marker = "pub static CLICK_TIME: AtomicI64 = AtomicI64::new(0);"
    add(conn, marker, marker + """
#[cfg(any(target_os="macos",windows))]
fn preview_local_click_allowed(clicked_at: i64, now: i64, last_remote: i64, remote_cm: bool) -> bool {
    clicked_at > 0 && (0..=2000).contains(&now.saturating_sub(clicked_at))
        && (remote_cm || clicked_at.saturating_sub(last_remote) > 120)
}

#[cfg(all(test, any(target_os="macos",windows)))]
#[test]
fn preview_pause_checks_click_time_before_ipc_delay() {
    assert!(!preview_local_click_allowed(1000, 1600, 980, false));
    assert!(!preview_local_click_allowed(1000, 1600, 1050, false));
    assert!(preview_local_click_allowed(1000, 1600, 879, false));
    assert!(!preview_local_click_allowed(1000, 1600, 880, false));
    assert!(preview_local_click_allowed(1000, 1600, 980, true));
    assert!(!preview_local_click_allowed(1000, 999, 0, true));
    assert!(!preview_local_click_allowed(1000, 3001, 0, true));
}
""")
    marker = '#[inline]\n#[cfg(target_os = "android")]\npub fn switch_permission_all'
    add(cm, marker, '''#[cfg(any(target_os="macos", windows))]
pub fn preview_pause_input(id: i32, peer_id: &str, paused: bool) -> bool {
    let clients = CLIENTS.read().unwrap();
    let Some(c) = clients.get(&id) else {return false;};
    if !c.authorized || c.disconnected || c.peer_id != peer_id || c.preview_input_paused != Some(!paused) {
        return false;
    }
    c.tx.send(Data::PreviewPauseInput { paused, clicked_at: hbb_common::get_time() }).is_ok()
}

''' + marker)

    marker = "pub fn get_clients_length() -> usize {"
    test = Path(__file__).with_name("session_pause_test.rs").read_text()
    add(cm, "#[inline]\n" + marker, test + "\n#[inline]\n" + marker)
