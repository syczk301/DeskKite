"""Private Preview extension. Does not grant directory access or enable legacy file login."""
def install(patch,host):
    marker=b'    bytes deskkite_wallpaper = 42; // sealed 1200x480 JPEG thumbnail'
    patch('../libs/base/protos/message.proto', marker, marker+b'\n    bytes deskkite_file = 43; // one bounded DeskKite file record')
    login = b'  bool trusted_device_v2_supported = 19;'
    patch('../libs/base/protos/message.proto', login, login+b'\n  bool deskkite_receive_files = 44; // independent, explicitly opened Android inbox')
    marker=b'                    Some(misc::Union::DeskkiteOutputMute(state @ 2..=4)) => {'
    patch('client/io_loop.rs',marker,b'''                    Some(misc::Union::DeskkiteFile(bytes)) => {
                        if let Some(owner) = self.handler.preview_owner {
                            if self.is_connected { crate::preview::files::from_host(owner,&bytes); }
                        }
                    }
'''+marker)
    from inbox_client import install as install_inbox_client
    install_inbox_client(patch)
    if not host:return
    def add(a,b):
        patch('server/connection.rs',a.encode(),b.encode())
    add('    wallpaper: wallpaper::Preview,','    wallpaper: wallpaper::Preview,\n    dk_files: crate::preview::files::Link,')
    add('            wallpaper: Default::default(),','            wallpaper: Default::default(),\n            dk_files: Default::default(),')
    marker='                if !account_verified && !self.validate_password(allow_logon_screen_password) {'
    add(marker,'                self.dk_files.verified = account_verified;\n'+marker)
    for key in ['file','keyboard']:
        line='                                conn.'+key+' = enabled;'
        add(line,line+'\n                                if !enabled {conn.dk_files.close();}')
    marker='                self.disable_keyboard = q == BoolOption::Yes;'
    add(marker,marker+'\n                if self.disable_keyboard {self.dk_files.close();}')
    marker='    async fn on_close(&mut self, reason: &str, lock: bool) {'
    add(marker,marker+'\n        self.dk_files.close();')
    marker='                    Some(misc::Union::ChatMessage(c)) => {'
    add(marker,'''                    Some(misc::Union::DeskkiteFile(bytes)) => {
                        if self.is_authed_remote_conn() && self.stream.is_secured() && self.file && self.peer_keyboard_enabled() {
                            let mut out=self.inner.clone();
                            self.dk_files.incoming(self.inner.id(),&bytes,move |m|out.send(m.into()));
                        }
                    }
'''+marker)
