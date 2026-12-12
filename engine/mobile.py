"""Apply the Preview controller overlay to a disposable copy of the isolated desktop engine."""
from pathlib import Path
import shutil,time
base=Path(__file__).resolve().parents[1]
root=base/'.tools/mobile/src'
assert root.is_dir() and root.resolve() != (base/'.tools/engine/src').resolve()
def replace(name,old,new):
    f=root/name
    b=f.read_bytes()
    if new in b:return
    assert b.count(old)==1,name
    dst=base/'.tools/backups'/str(time.time_ns())/f.name
    dst.parent.mkdir(parents=True)
    shutil.copy2(f,dst)
    assert b==dst.read_bytes()==f.read_bytes()
    f.write_bytes(b.replace(old,new))
for name,after in [('lib.rs','mod deskkite_auth;'),('client.rs','    if peer.is_secured() && password_preset.is_empty() {')]:
    guard=b'#[cfg(any(target_os = "macos", target_os = "windows"))]\n'+after.encode()
    replace(name,guard,guard.replace(b'"windows"',b'"windows", target_os = "android"'))
replace('flutter.rs',b'        self.on_rgba_soft_render(display, rgba);\n    }',
    b'        crate::preview::frame(display, rgba);\n    }')
if b'&& cfg!(target_os = "linux") {\n                ImageFormat::ABGR' in (root/'client.rs').read_bytes():
    replace('client.rs', b'&& cfg!(target_os = "linux") {\n                ImageFormat::ABGR',
        b'&& (cfg!(windows) || cfg!(target_os = "linux") || cfg!(target_os = "android")) {\n                ImageFormat::ABGR')
replace('client.rs',b'(cfg!(windows) || cfg!(target_os = "linux")) {\n                ImageFormat::ABGR',
    b'(cfg!(windows) || cfg!(target_os = "linux") || cfg!(target_os = "android")) {\n                ImageFormat::ABGR')
src=(base/'engine/preview.rs').read_bytes()+b'\n'+(base/'engine/file_channel.rs').read_bytes()+b'\n'+(base/'engine/curtain.rs').read_bytes()+b'\n'+(base/'engine/terminal_client.rs').read_bytes()
src=src[:src.index(b'        "host"')]+src[src.index(b'        "connect"'):]
src=src[:src.index(b'    if which==2')]+src[src.index(b'    if which==1'):]
src+=b'\n'+(base/'engine/android.rs').read_bytes()+b'\nmod mobile_capture_jni {\n'+(base/'engine/mobile_frame_jni.rs').read_bytes()+b'\n}\n'
src+=b'\npub(crate) mod mobile_inbox {\n'+(base/'engine/mobile_inbox.rs').read_bytes()+b'\n}\n'
src+=b'\npub(crate) mod mobile_touch {\n'+(base/'engine/mobile_touch.rs').read_bytes()+b'\n}\n'
replace('preview.rs',(root/'preview.rs').read_bytes(),src)

replace('../build.rs',b'    build_windows();',b'    if std::env::var("CARGO_CFG_TARGET_OS").as_deref()==Ok("windows") { build_windows(); }')

codec='../libs/scrap/src/common/codec.rs'
mc='../libs/scrap/src/common/mediacodec.rs'
replace(mc,(root/mc).read_bytes(),(base/'engine/surface.rs').read_bytes())
for name in ['h264','h265']:
    replace(codec,(name+'_media_codec: MediaCodecDecoder,').encode(),(name+'_media_codec: Option<MediaCodecDecoder>,').encode())
replace(codec,b'            return decoder.decode(&h264.data, rgb);\n        }\n        return Ok(false);',
    b'            ret |= decoder.decode(&h264.data, rgb)?;\n        }\n        Ok(ret)')
replace('client.rs',b'                let res = self.decoder.handle_video_frame(',
    b'                scrap::mediacodec::SCREEN.with(|v|v.set(self._display));\n                let res = self.decoder.handle_video_frame(')

# Only our pinned Preview endpoint opts into peer-to-peer negotiation by default.
# Explicit local choices (including N) and relay policies still take priority.
replace('common.rs',b'            if !is_public(&Config::get_rendezvous_server()) {\n                return "N".to_owned();',
 b'            if Config::get_option("custom-rendezvous-server") == "121.40.53.169" && (key == keys::OPTION_ENABLE_WEBRTC || key == keys::OPTION_ENABLE_UDP_PUNCH) && Config::get_option("disable-udp") != "Y" { return "Y".to_owned(); }\n            if !is_public(&Config::get_rendezvous_server()) {\n                return "N".to_owned();')

from view_filter import install
install(replace)

from video_owner import install as bind_video_owner
bind_video_owner(replace)

from file_channel import install as install_files
install_files(replace,False)
from curtain import install as install_curtain
install_curtain(replace,False)

# Feed Android captures through the same Capturer used by the server video encoder.
android='../libs/scrap/src/common/android.rs'
capture=root/android
payload=(base/'engine/mobile_capture.rs').read_bytes()
sidecar=capture.with_name('preview_capture.rs')
if not sidecar.exists():
    with sidecar.open('xb') as f: f.write(payload)
else:
    replace('../libs/scrap/src/common/preview_capture.rs',sidecar.read_bytes(),payload)
# Generate from the pinned capture backend, including its trait implementation.
# A Display and its Capturer share the generation selected during enumeration.
import hashlib
original=(base/'.tools/engine/libs/scrap/src/common/android.rs').read_bytes()
assert hashlib.sha256(original).hexdigest()=='445e298e7afc06b6e85df999a134a9ddf3d7f5768bbff98528e145cb0ca7b771'
code=original.decode()
def change(old,new):
    global code
    assert code.count(old)==1,old
    code=code.replace(old,new)
change('use crate::android::ffi::*;', 'pub mod preview_capture { include!("preview_capture.rs"); }')
change('use serde_json::Value;\nuse std::collections::HashMap;\n','')
change('    saved_raw_data: Vec<u8>,','')
change('            saved_raw_data: Vec::new(),','')
change('if get_video_raw(&mut self.rgba, &mut self.saved_raw_data).is_some() {',
       'if preview_capture::take(self.display.owner,(self.width(),self.height()),&mut self.rgba) {')
# A replaced reader never produces another frame for the old capturer. Returning
# WouldBlock here would leave the encoder waiting indefinitely for that reader.
change('return Err(io::ErrorKind::WouldBlock.into());', """let unchanged = preview_capture::layout() == Some((self.display.owner, (self.width(), self.height())));
            let kind = if unchanged { io::ErrorKind::WouldBlock } else { io::ErrorKind::ConnectionReset };
            return Err(kind.into());""")
change('pub struct Display {', 'pub struct Display {\n    owner: i64,')
start=code.index('        if size.0 == 0')
stop=code.index('            default: true,',start)
code=code[:start]+'''        let (owner,(width,height))=preview_capture::layout().ok_or(io::ErrorKind::NotConnected)?;
        *size=(width as u16,height as u16,1);
        Ok(Display {
            owner,
'''+code[stop:]
code=code[:code.index('    let res = call_main_service_get_by_name("screen_size")')]+'''    let (_, (w,h))=preview_capture::layout()?;
    Some((w as u16,h as u16,1))
}
pub fn is_start() -> Option<bool> { Some(preview_capture::layout().is_some()) }
'''
current=capture.read_bytes()
if current!=code.encode():
    assert current==original or hashlib.sha256(current).hexdigest() in {'51a0e5a34d9ed85611ac15aa209c891d48069816cbd7117535285f21d0d8b2f2','61d4c849993577fc521c62568b8c6b8b0de534d14694f3d6bf4902d9c60d11b4'}, "Unexpected capture backend"
    replace(android,current,code.encode())

from mobile_host import install as install_mobile_host
# Upgrade previously generated video-only hosts as well as clean source trees.
connection='server/connection.rs'
old_guard=b'{ return false; } // Android host currently grants video only.'
new_guard=b'if enable_prefix_option != keys::OPTION_ENABLE_AUDIO || !crate::preview::playback_enabled() { return false; }'
if old_guard in (root/connection).read_bytes():
    replace(connection,old_guard,new_guard)
    replace(connection,b'        o.disable_audio=option_message::BoolOption::Yes.into();',
            b'        o.disable_audio=lr.option.as_ref().map(|opts| opts.disable_audio).unwrap_or_default();')
from mobile_files import install as install_mobile_files
if b"fn preview_grant_open(" not in (root/connection).read_bytes():
    install_mobile_host(replace)
    install_mobile_files(replace)

# The ticket authenticates lr.my_id. Enforce the phone's projection scope
# before authorizing a viewer, independently of the separate file inbox.
replace(connection, b'        self.require_2fa=crate::auth_2fa::get_2fa(None);', b'''        if !self.preview_inbox && !crate::preview::viewer_allowed(&lr.my_id) {
            self.send_login_error("This device was not selected for screen sharing").await;
            return false;
        }
        self.require_2fa=crate::auth_2fa::get_2fa(None);''')

# Only the locally selected, authenticated projection viewer may request input.
# Keep the standard keyboard permission policy and explicit watch-only option.
replace(connection, new_guard, b'''if enable_prefix_option == keys::OPTION_ENABLE_KEYBOARD {
            if !crate::preview::mobile_touch::enabled() { return false; }
        } else if enable_prefix_option != keys::OPTION_ENABLE_AUDIO || !crate::preview::playback_enabled() { return false; }''')
replace(connection,b'        o.disable_keyboard=option_message::BoolOption::Yes.into();', b'''        o.disable_keyboard=if !self.preview_inbox && crate::preview::mobile_touch::enabled() {
            lr.option.as_ref().map(|o| o.disable_keyboard).unwrap_or_default()
        } else { option_message::BoolOption::Yes.into() };''')
marker=b'        self.preview_view_verified=true;'
replace(connection,marker,b'''        if !self.preview_inbox && self.keyboard
            && !lr.option.as_ref().is_some_and(|o| o.disable_keyboard.enum_value() == Ok(option_message::BoolOption::Yes))
            && crate::preview::mobile_touch::enabled() && !crate::preview::mobile_touch::join(self.inner.id()) {
            self.send_login_error("Phone control is already in use").await;
            return false;
        }
'''+marker)
# A failed final login (including a 2FA challenge) must release its route as well.
marker=b'        if self.preview_inbox {\n            self.preview_inbox_link.close();'
replace(connection,marker,b'        crate::preview::mobile_touch::leave(self.inner.id());\n        #[cfg(target_os="android")]\n'+marker)
marker=b'                Some(message::Union::TestDelay(_)) => {},'
replace(connection,marker,b'''                Some(message::Union::MouseEvent(m)) if self.authorized && self.preview_view_verified &&
                    !self.preview_inbox && self.keyboard && !self.disable_keyboard => {
                    crate::preview::mobile_touch::mouse(self.inner.id(),m.mask,m.x,m.y);
                    return true;
                }
                Some(message::Union::KeyEvent(k)) if self.authorized && self.preview_view_verified &&
                    !self.preview_inbox && self.keyboard && !self.disable_keyboard => {
                    crate::preview::mobile_touch::key(self.inner.id(), &k);
                    return true;
                }
'''+marker)

audio='server/audio_service.rs' 
# The capture worker supplies exactly one complete stereo Opus packet per read.
replace(audio,b'if input_size > BATCH_SIZE && input_size % BATCH_SIZE == 0',
        b'if input_size >= BATCH_SIZE && input_size % BATCH_SIZE == 0')
replace(audio,b'let mut android_data = vec![];', b'let mut playback = crate::preview::subscribe_playback();')
data=(root/audio).read_bytes()
marker=b'            if scrap::android::ffi::get_audio_raw'
if marker in data:
    start=data.index(marker)
    end=data.index(b'\n        }\n        Ok(())',start)
    old_block=data[start:end]
    assert hashlib.sha256(old_block).hexdigest()=='4b512fed2bac37e20bdd73e5e71b555537e195d867c8cc6721280c1c599b163a'
    replace(audio,old_block,b'''            if let Ok(Ok(samples)) = tokio::time::timeout(
                std::time::Duration::from_millis(100), playback.recv()
            ).await {
                if crate::preview::playback_enabled() { send_f32(&samples, &mut encoder, &sp); }
            }''')


from session_traffic import install as install_session_traffic
install_session_traffic(replace)
