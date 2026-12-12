"""Scoped host confirmation for the Preview Windows curtain."""
def install(patch,host):
    marker=b'    bytes deskkite_file = 43; // one bounded DeskKite file record'
    patch('../libs/base/protos/message.proto',marker,marker+b'\n    uint64 deskkite_curtain = 45; // request id and direction-checked status')
    marker=b'                    Some(misc::Union::DeskkiteFile(bytes)) => {'
    patch('client/io_loop.rs',marker,b'''                    Some(misc::Union::DeskkiteCurtain(raw)) => {
                        if let Some(id) = self.handler.preview_owner {
                            if self.is_connected { crate::preview::curtain::from_host(id,raw); }
                        }
                    }
'''+marker)
    if not host:return
    def add(a,b):patch('server/connection.rs',a.encode(),b.encode())
    for before,after in [
        ('    dk_files: crate::preview::files::Link,','    dk_curtain: crate::preview::curtain::host::Link,'),
        ('            dk_files: Default::default(),','            dk_curtain: Default::default(),'),
        ('                                    conn.dk_files.close();','                                    conn.dk_curtain.close();'),
        ('                conn.keyboard = enabled;', '                                if !enabled { conn.dk_curtain.close(); }'),
        ('                if self.disable_keyboard {self.dk_files.close();}', '                if self.disable_keyboard { self.dk_curtain.close(); }'),
        ('    async fn on_close(&mut self, reason: &str, lock: bool) {','        self.dk_curtain.close();'),
        ('            platform_additions.insert("deskkite_wallpaper_preview".into(), json!(1));',
         '            if self.dk_files.verified && self.peer_keyboard_enabled() {platform_additions.insert("deskkite_curtain".into(), json!(1));}'),
    ]:
        indent=after[:len(after)-len(after.lstrip())]
        add(before,before+'\n'+indent+'#[cfg(windows)]\n'+after)
    marker='                    Some(misc::Union::DeskkiteFile(bytes)) => {'
    add(marker,'''                    #[cfg(windows)]
                    Some(misc::Union::DeskkiteCurtain(raw)) => {
                        if self.dk_files.verified && self.is_authed_remote_conn() && self.stream.is_secured()
                            && self.preview_pause_available() && self.peer_keyboard_enabled() {
                            let mut out=self.inner.clone();
                            self.dk_curtain.incoming(self.inner.id(),&self.lr.my_id,raw,move |m|out.send(m.into()));
                        }
                    }
'''+marker)
    marker='            match msg.union {\n                #[allow(unused_mut)]\n                Some(message::Union::MouseEvent(mut me)) => {'
    add(marker,'''            #[cfg(windows)]
            if matches!(&msg.union,Some(message::Union::MouseEvent(_) | message::Union::PointerDeviceEvent(_)
                | message::Union::KeyEvent(_) | message::Union::OsLogin(_)))
                && crate::preview::curtain::host::remote_event() {
                let _ = self.tx_input.send(MessageInput::ReleaseHeld);
                return true;
            }
'''+marker)
