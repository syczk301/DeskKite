"""Restrict Preview to isolated, non-persistent terminal channels."""
def install(patch):
    def change(name, old, new):
        patch(name, old.encode(), new.encode())

    # A desktop login cannot exchange terminal messages. Check the stream at
    # both boundaries, before decoding, forwarding, or changing any preferences.
    change("client/io_loop.rs", """                    use base::message_proto::terminal_response::Union;
                    if let Some(Union::Opened(opened)) = &response.union {
                        if opened.success && !opened.service_id.is_empty() {
                            let mut lc = self.handler.lc.write().unwrap();
                            let key = lc.get_key_terminal_service_id().to_owned();
                            lc.set_option(key, opened.service_id.clone());
                        }
                    }
                    self.handler.handle_terminal_response(response);""", """                    if crate::preview::terminal_channel(self.handler.is_terminal(),
                        self.is_connected, peer.is_secured(), self.peer_info.support_terminal)
                    {
                        self.handler.handle_terminal_response(response);
                    }""")
    change("server/connection.rs", """                    allow_err!(self.handle_terminal_action(action).await);""",
           """                    if crate::preview::terminal_channel(self.terminal, self.authorized,
                        self.stream.is_secured(), Self::permission(keys::OPTION_ENABLE_TERMINAL, &self.control_permissions))
                    {
                        #[cfg(any(target_os="macos",windows))]
                        if !self.dk_terminal.packet(&action){return false}
                        allow_err!(self.handle_terminal_action(action).await);
                    }""")
    change("server/connection.rs",
           """                    if !Self::permission(keys::OPTION_ENABLE_TERMINAL, &self.control_permissions) {""",
           """                    if !self.stream.is_secured() || !terminal.service_id.is_empty()
                        || self.options_in_login.as_ref().is_some_and(|o| o.terminal_persistent.enum_value() == Ok(BoolOption::Yes))
                        || !Self::permission(keys::OPTION_ENABLE_TERMINAL, &self.control_permissions) {""")
    change("client.rs", """        let is_terminal_admin = conn_type == ConnType::TERMINAL
            && std::env::var("IS_TERMINAL_ADMIN").map_or(false, |v| v == "Y");
        self.is_terminal_admin = is_terminal_admin;""",
           """        // Preview never requests an administrator terminal.
        self.is_terminal_admin = false;""")
    change("client.rs", """            if self.get_toggle_option(keys::OPTION_TERMINAL_PERSISTENT) {
                msg.terminal_persistent = BoolOption::Yes.into();
                return Some(msg);
            } else {
                return None;
            }""", """            // Preview does not resume terminals across connections.
            return None;""")
    change("client.rs", """                let mut terminal = Terminal::new();
                terminal.service_id = self.get_option(self.get_key_terminal_service_id());
                lr.set_terminal(terminal);""", """                lr.set_terminal(Terminal::new());""")

    # A previous desktop login can never grant this request. Refuse password
    # and OS-login fallback. The host must handle each request interactively.
    change("server/connection.rs", "            } else if self.is_recent_session(false) {",
        "            } else if !self.terminal && self.is_recent_session(false) {")
    change("server/connection.rs", "                    self.terminal = true;", """
                    if !lr.password.is_empty() || !lr.os_login.username.is_empty()
                        || !lr.os_login.password.is_empty() {
                        return false;
                    }
                    self.terminal = true;""")
    change("client/io_loop.rs", "        if let Ok(msg_in) = Message::parse_from_bytes(&data) {", """        if let Ok(msg_in) = Message::parse_from_bytes(&data) {
            if self.handler.is_terminal() {
                if !peer.is_secured() || !crate::preview::terminal_client::current(self.handler.preview_owner) {
                    return false;
                }
                match msg_in.union.as_ref() {
                    Some(message::Union::Hash(_) | message::Union::LoginResponse(_)) if !self.is_connected => {}
                    Some(message::Union::TestDelay(_)) => {}
                    Some(message::Union::TerminalResponse(_)) if self.is_connected => {}
                    Some(message::Union::Misc(m)) if matches!(m.union.as_ref(),
                        Some(misc::Union::CloseReason(_))) => {}
                    _ => return true,
                }
            }""")

    change("../libs/hbb_common/src/compress.rs", "fn decompress_with_limit(data:",
        "pub fn decompress_with_limit(data:")
    change("flutter.rs", """                let output_data = if data.compressed {
                    hbb_common::compress::decompress(&data.data)
                } else {
                    data.data.to_vec()
                };""", """                let output_data = if data.data.len() > 65536 {
                    None
                } else if data.compressed {
                    hbb_common::compress::decompress_with_limit(&data.data, 65536).ok()
                } else {
                    Some(data.data.to_vec())
                };
                let Some(output_data) = output_data else {
                    self.push_event_("terminal_response", &[("type", json!("error")),
                        ("terminal_id", json!(data.terminal_id))], &[], &[]);
                    return;
                };""")
    change("client/io_loop.rs", "        if self.handler.lc.read().unwrap().inbox_session {\n            let allow = match &data {",
        """        if self.handler.is_terminal() {
            match &data {
                Data::Close => {}
                Data::Message(msg) if self.is_connected && peer.is_secured()
                    && crate::preview::terminal_client::current(self.handler.preview_owner)
                    && matches!(msg.union.as_ref(), Some(message::Union::TerminalAction(_))) => {}
                _ => return true,
            }
        }
        if self.handler.lc.read().unwrap().inbox_session {
            let allow = match &data {""")

    change("client/io_loop.rs", "        match Client::start(", """        if self.handler.is_terminal() && !crate::preview::terminal_client::current(self.handler.preview_owner) {
            return;
        }
        match Client::start(""")
    # The fixture attaches only an event sink. No client registration, IPC,
    # desktop session, socket or shell is needed for the ABI round trip.
    change("flutter.rs", "    /// Push an event to all the event queues.",
        """    #[cfg(test)]
    pub(crate) fn preview_test_sink(&self, id: SessionID) {
        self.session_handlers.write().unwrap().insert(id, Default::default());
    }
    /// Push an event to all the event queues.""")

    # A terminal is interactive. Do not inherit the two-minute file-transfer
    # send deadline, or wait for network activity after a local cancellation.
    change("server/connection.rs", """                if self.file_transfer.is_some()
                    || self.terminal
                    || matches!(self.lr.union, Some(login_request::Union::PortForward(_)))""",
           """                if self.terminal {
                    4000
                } else if self.file_transfer.is_some()
                    || matches!(self.lr.union, Some(login_request::Union::PortForward(_)))""")
    change("server/connection.rs", """        if let Some(s) = self.terminal_generic_service.as_ref() {
            s.join();
        }""", """        if let Some(s) = self.terminal_generic_service.take() {
            #[cfg(not(any(target_os="android",target_os="ios")))]
            terminal_service::preview_disconnect(&self.terminal_service_id);
            s.join();
        }""")
    change("server/connection.rs", '                error.message = format!("Failed to handle action: {}", err);',
           """                terminal_service::preview_disconnect(&self.terminal_service_id);
                error.message = format!("Failed to handle action: {}", err);""")
    change("client/io_loop.rs", "                let is_secured = peer.is_secured();",
           """                if self.handler.is_terminal() {
                    peer.set_send_timeout(4000);
                }
                let is_secured = peer.is_secured();""")
    change("client/io_loop.rs", "                        _ = status_timer.tick() => {",
           """                        _ = status_timer.tick() => {
                            if self.handler.is_terminal()
                                && !crate::preview::terminal_client::current(self.handler.preview_owner) {
                                break;
                            }""")

    # Only an inbound probe or a reply to our outstanding probe proves liveness.
    # Typing, queued output and status polling never extend a lost connection.
    change("server/connection.rs", "                    self.last_test_delay = None;",
           """                    #[cfg(any(target_os="macos",windows))]
                    if self.terminal { self.dk_terminal.heartbeat(); }
                    self.last_test_delay = None;""")
    change("client/io_loop.rs", "                    self.handler.handle_test_delay(t, peer).await;",
           """                    if self.handler.is_terminal() && !t.from_client {
                        crate::preview::terminal_client::heartbeat(self.handler.preview_owner);
                    }
                    self.handler.handle_test_delay(t, peer).await;""")
    change("server/connection.rs", "                    let latency = instant.elapsed().as_millis() as i64;",
           """                    #[cfg(any(target_os="macos",windows))]
                    if conn.terminal && !conn.dk_terminal.permitted()
                        && matches!(value.union.as_ref(), Some(message::Union::TerminalResponse(_))) {
                        conn.on_close("Terminal consent ended", true).await;
                        break;
                    }
                    let latency = instant.elapsed().as_millis() as i64;""")
