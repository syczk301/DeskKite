"""Add the Android receive-only wire session to the isolated engine after its viewing overlay."""
def install(patch):
    name = 'server/connection.rs'
    def edit(old, new):
        patch(name, old.encode(), new.encode())
    edit('    preview_view_verified: bool,', '''    preview_view_verified: bool,
    #[cfg(target_os="android")]
    preview_inbox: bool,
    #[cfg(target_os="android")]
    preview_inbox_link: crate::preview::files::Link,''')
    edit('            preview_view_verified: false,', '''            preview_view_verified: false,
            #[cfg(target_os="android")]
            preview_inbox: false,
            #[cfg(target_os="android")]
            preview_inbox_link: Default::default(),''')
    edit('if !self.preview_view_verified || !crate::preview::mobile_host_open() { return false; }',
         'if !self.preview_view_verified || !self.preview_grant_open() { return false; }')
    edit('    async fn preview_view_login(', '''    fn preview_grant_open(&self) -> bool {
        if self.preview_inbox { crate::preview::inbox_open() } else { crate::preview::mobile_host_open() }
    }

    #[cfg(target_os="android")]
    async fn preview_view_login(''')
    edit('        if !self.stream.is_secured() || lr.union.is_some()', '''        self.preview_inbox = lr.deskkite_receive_files;
        if !self.preview_grant_open() || !self.stream.is_secured() || lr.union.is_some()''')
    edit('if !ok || !crate::preview::mobile_host_open() {', 'if !ok || !self.preview_grant_open() {')
    edit('        crate::preview::viewer_joined(self.inner.id(), &self.lr.my_id, self.preview_view_close.clone());', '''        if self.preview_inbox {
            if !crate::preview::mobile_inbox::claim(self.inner.id(), &self.lr.my_id) { return false; }
            self.preview_inbox_link.verified = true;
        } else { crate::preview::viewer_joined(self.inner.id(), &self.lr.my_id, self.preview_view_close.clone()); }''')
    edit('        if self.authorized { crate::preview::viewer_left(self.inner.id()); }', '''        if self.preview_inbox {
            self.preview_inbox_link.close();
            crate::preview::mobile_inbox::release(self.inner.id());
        } else if self.authorized { crate::preview::viewer_left(self.inner.id()); }''')
    # At this point normal account authentication, trust checks, and audit have all completed.
    edit('        self.post_conn_audit(audit);\n        #[allow(unused_mut)]', '''        self.post_conn_audit(audit);
        #[cfg(target_os="android")]
        if self.preview_inbox {
            self.stream.set_max_packet_length(192 * 1024);
            let mut response = LoginResponse::new();
            response.set_peer_info(PeerInfo {
                platform: "Android".into(), version: VERSION.to_string(),
                platform_additions: r#"{"deskkite_receive_files":1}"#.into(), ..Default::default()
            });
            if !self.enroll_trusted_device(&mut response).await { return false; }
            let mut msg = Message::new();
            msg.set_login_response(response);
            self.send(msg).await;
            return true;
        }
        #[allow(unused_mut)]''')
    edit('            if !crate::preview::mobile_host_open() {return false;}','''            if !crate::preview::mobile_host_open() && !crate::preview::inbox_open() {return false;}
            if self.authorized && !self.preview_grant_open() {return false;}''')
    edit('                Some(message::Union::TestDelay(_)) => {},','''                Some(message::Union::Misc(m)) if self.authorized && self.preview_inbox => {
                    match m.union.as_ref() {
                        Some(misc::Union::DeskkiteFile(bytes)) => {
                            let id = self.inner.id();
                            if self.stream.is_secured() && crate::preview::mobile_inbox::permits(id, bytes, true) {
                                let mut reply = self.inner.clone();
                                self.preview_inbox_link.incoming(id, bytes, move |m| reply.send(m.into()));
                            }
                            return true;
                        }
                        Some(misc::Union::CloseReason(_)) => {}
                        _ => return true,
                    }
                }
                Some(message::Union::TestDelay(_)) => {},''')
