from pathlib import Path
import hashlib,re,shutil,time
root=Path(__file__).resolve().parents[1]
dest=root/'.tools/engine/src'
def patch(name,old,new):
    file=dest/name
    b=file.read_bytes()
    if new in b: return
    if name == "server/connection.rs" and b"dk_files.close()" in new:
        # Later permission/curtain hooks split file cleanup blocks and reindent
        # the assignment. Compare without those insertions only on a re-run.
        previous = b
        for statement in (
            b"conn.dk_curtain.close();",
            b"if !enabled { conn.dk_curtain.close(); }",
            b"self.dk_curtain.close();",
        ):
            marker = rb"(?m)^([ ]*)#\[cfg\(windows\)\]\n\1" + re.escape(statement) + rb"\n"
            previous = re.sub(marker, b"", previous)
        previous = previous.replace(b"                self.preview_report_pause();\n", b"")
        if new.strip() in previous: return
    assert b.count(old)==1,name
    backup=root/'.tools/backups'/str(time.time_ns())
    saved = backup / file.resolve().relative_to(dest.parent.resolve())
    saved.parent.mkdir(parents=True)
    shutil.copy2(file, saved)
    assert file.read_bytes() == b == saved.read_bytes()
    file.write_bytes(b.replace(old,new))
from codec_build import use_current_manifest
use_current_manifest(dest.parent, root / '.tools/backups')

patch('server.rs',b'crate::platform::try_kill_broker();',b'{ /* Preview must never stop another installation broker. */ }')
patch('server.rs',b'scrap::hwcodec::start_check_process();',b'{ /* Native preview does not use the Flutter probe subprocess. */ }')
patch('server.rs',b'std::thread::spawn(stop_main_window_process).join().ok();',b'log::warn!("Preview IPC occupied, leaving existing applications alone");')
patch('client.rs',b'self.account_desktop = login_method == "deskkite-account";',b'self.account_desktop = login_method == "deskkite-account" || self.watch_only_session;')
src=(root/'engine/preview.rs').read_bytes()+b'\n'+(root/'engine/file_channel.rs').read_bytes()+b'\n'+(root/'engine/curtain.rs').read_bytes()+b'\n'+(root/'engine/terminal_client.rs').read_bytes()+b'\n'+(root/'engine/terminal_host.rs').read_bytes()
src+=b'\n#[cfg(target_os="macos")] pub(crate) mod vt_output {\n'+b'mod queue {\n'+(root/'engine/surface_queue.rs').read_bytes()+b'\n}\n'+(root/'engine/vt_output.rs').read_bytes()+b'\n}\n'
src+=b'\n#[cfg(all(windows,feature="vram"))] pub(crate) mod windows_output {\n'+(root/'engine/windows_output.rs').read_bytes()+b'\n}\n'
from lan_route import mac_probe_symbol
src += f"""
#[cfg(target_os="macos")]
#[export_name="{mac_probe_symbol()}"]
pub extern "C" fn preview_lan_address() -> u32 {{
    crate::preview_lan::advertised().map_or(0, |net| u32::from(net.addr))
}}
""".encode()
if (dest/'preview.rs').read_bytes()!=src:
    patch('preview.rs',(dest/'preview.rs').read_bytes(),src)

patch('rendezvous_mediator.rs',b'crate::hbbs_http::sync::start();',b'/* Preview uses only the certificate-pinned account directory. */')
p=(dest/'flutter.rs').read_bytes()
marker=b'let on_rgba_func = match &*TEXTURE_RGBA_RENDERER_PLUGIN {'
if marker in p:
    start=p.index(marker)
    end=p.index(b'#[cfg(feature = "vram")]',start)
    patch('flutter.rs',p[start:end],b'let on_rgba_func = None; // GPUI consumes the decoded frame directly.\n        ')

# A transparent proxy can ACK a local TCP SYN and then reset before the secure handshake.
# Reuse the standard relay handshake once on transport loss, never skip identity checks.
patch('client.rs',b'Err(e) if typ == "WebRTC" && !relay_server.is_empty() => {',
    b'Err(e) if !relay_server.is_empty() && (typ == "WebRTC" || (direct && (e.to_string().contains("Reset by the peer") || e.to_string().contains("deadline has elapsed")))) => {')
patch('client.rs',b'log::warn!("WebRTC secure handshake failed ({}), falling back to relay", e);',b'log::warn!("Direct secure handshake failed ({}), falling back to relay", e);')

# GPUI uploads BGRA on both desktop platforms. Let libyuv write it directly.
patch("client.rs",b'if cfg!(feature = "flutter") && (cfg!(windows) || cfg!(target_os = "linux")) {\n                ImageFormat::ABGR',
      b'if cfg!(feature = "flutter") && cfg!(target_os = "linux") {\n                ImageFormat::ABGR')

# Only our pinned Preview endpoint opts into peer-to-peer negotiation by default.
# Explicit local choices (including N) and relay policies still take priority.
patch('common.rs',b'            if !is_public(&Config::get_rendezvous_server()) {\n                return "N".to_owned();',
 b'            if Config::get_option("custom-rendezvous-server") == "121.40.53.169" && (key == keys::OPTION_ENABLE_WEBRTC || key == keys::OPTION_ENABLE_UDP_PUNCH) && Config::get_option("disable-udp") != "Y" { return "Y".to_owned(); }\n            if !is_public(&Config::get_rendezvous_server()) {\n                return "N".to_owned();')

# Native Windows capture can use D3D11 + NVENC without a Flutter texture plugin.
p=(dest/'flutter.rs').read_bytes()
if b'let on_texture_func = match &*TEXTURE_GPU_RENDERER_PLUGIN' in p:
    a=p.index(b'let on_texture_func = match &*TEXTURE_GPU_RENDERER_PLUGIN')
    patch('flutter.rs',p[a:p.index(b'\n\n        Self {',a)],b'let on_texture_func = None; // GPUI native renderer')
p=(dest/'flutter.rs').read_bytes()
marker=b'#[cfg(feature = "vram")]\npub fn get_adapter_luid() -> Option<i64> {'
if marker in p and b"windows_output::adapter()" not in p:
    a=p.index(marker)
    patch('flutter.rs',p[a:p.index(b'\n}',a)+2],marker+b'\n    None // GPUI takes BGRA output from the D3D11VA decoder.\n}')

# Use monotonic per-process counts. A two-pass ABI read must not consume any samples.
def instrument(name, anchor, expr, after=False):
    hook='#[cfg(any(windows,target_os="macos"))] '+expr
    patch(name,anchor.encode(),((anchor+'\n'+hook) if after else (hook+'\n'+anchor)).encode())
video='server/video_service.rs'
instrument(video,'let res = match c.frame(spf) {','let dk_begin=std::time::Instant::now();')
instrument(video,'repeat_encode_counter = 0;\n                if frame.valid() {','crate::preview::pipeline::CAP.add(dk_begin.elapsed());',True)
instrument(video,'let frame = frame.to(encoder.yuvfmt(), &mut yuv, &mut mid_data)?;', 'let dk_conv=std::time::Instant::now();')
instrument(video,'static_refresh.capture_backend = capture_backend;', 'crate::preview::pipeline::CONVERT.add(dk_conv.elapsed());')
instrument(video,'match encoder.encode_to_message(frame, ms) {','let dk_enc=std::time::Instant::now();')
instrument(video,'*encoder_warmed_up = true;','crate::preview::pipeline::ENCODE.add(dk_enc.elapsed());')
instrument(video,'Err(ref e) if e.kind() == WouldBlock => {','crate::preview::pipeline::EMPTY.add(dk_begin.elapsed());',True)
instrument(video,'DISPLAY_CONN_IDS.lock().unwrap().remove(&display_idx);\n\n        #[cfg(windows)]','crate::preview::pipeline::WAIT.add(wait_begin.elapsed());')
anchor='if let Err(err) = conn.stream.send(&value as &Message).await {\n                        conn.on_close(&err.to_string(), false).await;\n                        break;\n                    }\n                },\n                Some((instant, value)) = rx.recv() => {'
hook='#[cfg(any(windows,target_os="macos"))] '
patch('server/connection.rs',anchor.encode(),(hook+'let dk_send=std::time::Instant::now();\n                    '+anchor.replace('\n                },', '\n                    '+hook+'crate::preview::pipeline::SEND.add(dk_send.elapsed());\n                },')).encode())

# A higher preset must re-open the guarded startup ramp at 60/90/120 too.
# Keep the measured congestion, previous-cap and outstanding-stall checks intact.
patch("server/video_qos.rs",b"if fps > 120\n                && user.fps_cap() > previous_cap",
      b"if fps > FPS\n                && user.fps_cap() > previous_cap")
patch("server/video_qos.rs", b"    fn highest_fps(&self) -> u32 {",
      b"    pub(crate) fn preview_cap(&self) -> u32 { self.highest_fps() }\n    fn highest_fps(&self) -> u32 {")

from view_filter import install
install(patch)

from video_owner import install as bind_video_owner
bind_video_owner(patch)

# The GPUI viewer supplies its mapped modifiers on each mouse event. Merging
# the physical Win key here would add it back after mapping it to Mac Control.
mouse_session = "ui_session_interface.rs"
patch(mouse_session,
      b"if !command && crate::platform::windows::get_win_key_state() {",
      b"if self.preview_owner.is_none() && !command && crate::platform::windows::get_win_key_state() {")
patch(mouse_session,
      b"let (alt, ctrl, shift, command) =\n            keyboard::client::get_modifiers_state(alt, ctrl, shift, command);",
      b"""let (alt, ctrl, shift, command) =
            if cfg!(any(windows, target_os = "macos")) && self.preview_owner.is_some() {
                (alt, ctrl, shift, command)
            } else {
                keyboard::client::get_modifiers_state(alt, ctrl, shift, command)
            };""")
# GPUI tracks its own button up. A mapped Cmd+drag must stay down until
# the real release or the viewer's focus/connection cleanup.
patch(mouse_session,
      b'if cfg!(target_os = "macos") {\n            let buttons = mask >> 3;',
      b'if cfg!(target_os = "macos") && self.preview_owner.is_none() {\n            let buttons = mask >> 3;')


# The peer can vanish in the middle of a drag. Track only successfully
# injected buttons, serialized with Enigo, and drain after the input queue.
connection = 'server/connection.rs'
patch(connection,b'Self::handle_input(_rx_input, tx_cloned)',b'Self::handle_input(_rx_input, tx_cloned, id)')
patch(connection,b'fn handle_input(receiver: std_mpsc::Receiver<MessageInput>, tx: Sender) {',
      b'fn handle_input(receiver: std_mpsc::Receiver<MessageInput>, tx: Sender, dk_conn: i32) {')
input_service = 'server/input_service.rs'
patch(input_service,b'pub fn handle_mouse_simulation_(evt: &MouseEvent, conn: i32) {',b'''
lazy_static::lazy_static! {
    static ref DK_HELD: Mutex<HashMap<i32,i32>> = Default::default();
}

pub(super) fn dk_release_pointer(conn: i32) {
    // Match handle_mouse's execution queue. Mac may still have queued presses.
    #[cfg(target_os="macos")]
    QUEUE.exec_async(move || dk_drain_pointer(conn));
    #[cfg(not(target_os="macos"))]
    dk_drain_pointer(conn);
}

fn dk_drain_pointer(conn: i32) {
    let mut en = ENIGO.lock().unwrap();
    let mut owners = DK_HELD.lock().unwrap();
    for (bit,button) in [
        (MOUSE_BUTTON_LEFT,MouseButton::Left),
        (MOUSE_BUTTON_RIGHT,MouseButton::Right),
        (MOUSE_BUTTON_WHEEL,MouseButton::Middle),
        (MOUSE_BUTTON_BACK,MouseButton::Back),
        (MOUSE_BUTTON_FORWARD,MouseButton::Forward),
    ] {
        if owners.get(&bit)==Some(&conn) {
            en.mouse_up(button);
            owners.remove(&bit);
        }
    }
}

pub fn handle_mouse_simulation_(evt: &MouseEvent, conn: i32) {''')
for button in ('Left','Right','Middle','Back','Forward'):
    down=f'en.mouse_down(MouseButton::{button})'
    up=f'en.mouse_up(MouseButton::{button});'
    patch(input_service, f'allow_err!({down});'.encode(), f'''match {down} {{
                    Ok(_) => {{ DK_HELD.lock().unwrap().insert(buttons,conn); }}
                    Err(err) => log::warn!("Preview mouse press failed: {{}}",err),
                }}'''.encode())
    patch(input_service, up.encode(), f'''if DK_HELD.lock().unwrap().get(&buttons)==Some(&conn) {{
                    {up}
                    DK_HELD.lock().unwrap().remove(&buttons);
                }}'''.encode())

from file_channel import install as install_files
install_files(patch,True)

from input_release import install as install_input_release
install_input_release(patch)

patch("../libs/enigo/src/win/win_impl.rs", b"""fn to_absolute(v: i32, origin: i32, extent: i32) -> Option<i32> {
    if extent <= 0 {
        return None;
    }
    let abs = (v as i64 - origin as i64) * 65535 / extent as i64;
    Some(abs.clamp(0, 65535) as i32)
}""",
      (root / "engine/windows_pointer.rs").read_bytes().rstrip())
from display_wake import install as install_display_wake
install_display_wake(patch)
from session_pause import install as install_session_pause
install_session_pause(patch)
from curtain import install as install_curtain
install_curtain(patch,True)
from terminal_policy import install as install_terminal_policy
install_terminal_policy(patch)
from terminal_identity import install as install_terminal_identity
install_terminal_identity(patch)
from terminal_cleanup import install as install_terminal_cleanup
install_terminal_cleanup(patch)

# The GPUI viewer sends base characters for Option shortcuts and Shift+letters.
# macOS must apply those modifiers to a real key, instead of a Unicode text event.
# Already-translated text and non-ASCII input retain the original text path.
patch(input_service, b"process_chr(&mut en, chr, down, has_hotkey_modifiers(evt))",
      b"""let layout_chord = has_hotkey_modifiers(evt);
            #[cfg(target_os = "macos")]
            let layout_chord = layout_chord || {
                let base = char::from_u32(chr).is_some_and(|c|
                    c.is_ascii_lowercase() || c.is_ascii_digit() || r"`-=[]\\;',./".contains(c));
                base && evt.modifiers.iter().any(|key| matches!(key.enum_value(),
                    Ok(ControlKey::Alt | ControlKey::RAlt | ControlKey::Shift | ControlKey::RShift)))
            };
            process_chr(&mut en, chr, down, layout_chord)""")

from display_fps import install as install_display_fps
install_display_fps(patch, root)

from high_fps_encode import install as install_fast_encode
install_fast_encode(patch)

from vt_decode import install as install_vt_decode
install_vt_decode(patch, dest)

from lan_route import install as install_lan_route
install_lan_route(patch)

from relay_policy import install as install_relay_policy
install_relay_policy(patch)

from session_traffic import install as install_session_traffic
install_session_traffic(patch)

from receive_deadline import install as install_receive_deadline
install_receive_deadline(patch)

from windows_gpu_wait import install as install_windows_gpu_wait
install_windows_gpu_wait(patch)

# Preserve the decoder's VRAM choice only while the viewer can consume textures.
# After an adapter change or a failed import, reset on the next frame through
# the regular decoder path so its existing keyframe recovery still applies.
if b"None // GPUI takes BGRA" in (dest/"flutter.rs").read_bytes():
    patch("flutter.rs",b"None // GPUI takes BGRA output from the D3D11VA decoder.",
          b'#[cfg(windows)] { return crate::preview::windows_output::adapter(); }\n    #[cfg(not(windows))] { None }')
patch("client.rs", b"pub struct VideoHandler {", b'pub struct VideoHandler {\n    #[cfg(all(windows,feature="vram"))] preview_adapter: Option<i64>,')
patch("client.rs", b"            decoder: Decoder::new(format, luid),",
      b'            #[cfg(all(windows,feature="vram"))] preview_adapter: luid,\n            decoder: Decoder::new(format, luid),')
patch("client.rs", b"        if format != self.decoder.format() {",
      b'        let changed = format != self.decoder.format();\n        #[cfg(all(windows,feature="vram"))] let changed = changed || self.preview_adapter != Self::get_adapter_luid();\n        if changed {')
patch("client.rs", b"        self.decoder = Decoder::new(format, luid);",
      b'        #[cfg(all(windows,feature="vram"))] { self.preview_adapter = luid; }\n        self.decoder = Decoder::new(format, luid);')
patch("client/io_loop.rs", b"                    handler.on_texture(display, _texture);",
      b'                    { #[cfg(windows)] crate::preview::windows_output::publish(display, _texture);\n                      #[cfg(not(windows))] handler.on_texture(display, _texture); }')
win="../libs/vendor/hwcodec/cpp/common/platform/win/win.cpp"
anchor=b"#define NUMVERTICES 6"
patch(win,anchor,(root/"engine/windows_snapshot.cpp").read_bytes()+b"\n"+anchor)

# The legacy allow-d3d-render switch defaults to opt-in for the Flutter plugin.
# Native rendering is available only after a GPUI window supplies a real device.
codec="../libs/scrap/src/common/codec.rs"
anchor=b"#[cfg(windows)]\npub fn allow_d3d_render() -> bool {"
patch(codec,anchor,b"""#[cfg(windows)]
static PREVIEW_VIDEO_DEVICE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(windows)]
pub fn set_preview_video_device(active: bool) {
    PREVIEW_VIDEO_DEVICE.store(active, std::sync::atomic::Ordering::Release);
}
"""+anchor)
anchor=b"use base::config::keys::OPTION_ALLOW_D3D_RENDER as OPTION;\n    option2bool(OPTION, &hbb_common::config::LocalConfig::get_option(OPTION))"
patch(codec,anchor,b"""use base::config::keys::{OPTION_ALLOW_D3D_RENDER as OPTION, OPTION_TEXTURE_RENDER};
    let preference = hbb_common::config::LocalConfig::get_option(OPTION);
    if preference.is_empty() && PREVIEW_VIDEO_DEVICE.load(std::sync::atomic::Ordering::Acquire) {
        return hbb_common::config::LocalConfig::get_option(OPTION_TEXTURE_RENDER) != "N";
    }
    option2bool(OPTION, &preference)""")
