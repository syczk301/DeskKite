"""Constrain the explicit desktop-to-Android file session on both sides of the client I/O loop."""
def install(patch):
    def client(old,new):patch('client.rs',old.encode(),new.encode())
    def io(old,new):patch('client/io_loop.rs',old.encode(),new.encode())
    client('    watch_only_session: bool,', '    watch_only_session: bool,\n    inbox_session: bool,')
    client('self.watch_only_session = login_method == "deskkite-watch";','''self.inbox_session = login_method == "deskkite-inbox";
        self.watch_only_session = self.inbox_session || login_method == "deskkite-watch";''')
    client('            username: pure_id,','            deskkite_receive_files: self.inbox_session,\n            username: pure_id,')
    client('    // last password\n    let mut password =', '''    if lc.read().unwrap().inbox_session {
        interface.msgbox("error","Connection Error","Same-account file authorization failed","");
        return false;
    }
    // last password
    let mut password =''')
    io('        if self.handler.lc.read().unwrap().watch_only_session && !viewer_message_allowed(&data) {','''        if self.handler.lc.read().unwrap().inbox_session {
            let allow = match &data {
                Data::Close => true,
                Data::Message(msg) if self.is_connected => matches!(msg.union.as_ref(),
                    Some(message::Union::Misc(m)) if matches!(m.union.as_ref(),
                        Some(misc::Union::DeskkiteFile(p)) if crate::preview::files::sender_packet(p))),
                _ => false,
            };
            if !allow {return true;}
        } else if self.handler.lc.read().unwrap().watch_only_session && !viewer_message_allowed(&data) {''')
    io('            match msg_in.union {','''            if self.handler.lc.read().unwrap().inbox_session {
                match msg_in.union.as_ref() {
                    Some(message::Union::Hash(_)) if !self.is_connected && peer.is_secured() => {}
                    Some(message::Union::LoginResponse(_)) if !self.is_connected && peer.is_secured() => {}
                    Some(message::Union::TestDelay(_)) => {}
                    Some(message::Union::Misc(m)) if matches!(m.union.as_ref(),
                        Some(misc::Union::CloseReason(_)) | Some(misc::Union::DeskkiteFile(_))) => {}
                    _ => return true,
                }
            }
            match msg_in.union {''')
    io('                        let peer_version = pi.version.clone();','''                        if self.handler.lc.read().unwrap().inbox_session {
                            let accepts = pi.platform == "Android" && serde_json::from_str::<serde_json::Value>(&pi.platform_additions)
                                .ok().is_some_and(|p|p["deskkite_receive_files"].as_u64() == Some(1));
                            if !peer.is_secured() || !accepts {
                                self.handler.on_error("Peer did not accept the file session");
                                return false;
                            }
                            let Some(id) = self.handler.preview_owner else { return false; };
                            if !crate::preview::files::confirm_outbox(id) { return false; }
                            self.is_connected = true;
                            crate::preview::event(&id, r#"{"name":"inbox_ready"}"#);
                            return true;
                        }
                        let peer_version = pi.version.clone();''')
