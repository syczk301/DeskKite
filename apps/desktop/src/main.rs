#![cfg_attr(windows, windows_subsystem = "windows")]
mod background;
#[cfg(windows)]
mod tray;
mod bridge;
mod clip_sync;
mod cover_cache;
mod files;
mod inbound;
mod curtain_viewer;
#[cfg(any(windows, test))]
mod privacy;
mod desktop_update;
mod startup;
use desktop_update::InstallerStatus;
mod frame_cache;
#[cfg(windows)]
mod windows_frame_timer;
mod viewer_video;
mod video_image;
use video_image::VideoImage;
mod input;
mod symbols;
mod workspace;
mod device_menu;
mod preferences;
mod sign_in;
mod toolbar;
mod session_window;
use symbols::icon;
use workspace::{caption, heading, row, column, action_link, muted_button, line, dot, display_name};
mod link_stats;
mod terminal_panel;
mod terminal_consent;
use bridge::Bridge;
use dk_core::{Identity, Peer};
use gpui::{prelude::*, *};
use input::TextInput;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
// Keep the existing 2.x Keychain item across display name changes.
const VAULT: &str = "dev.deskkite.preview.session.v1";
// GPUI 0.2.2 propagates CredReadW/CredDeleteW errors on Windows.
// Only ERROR_NOT_FOUND means the vault entry is already absent.
#[cfg(windows)]
fn missing_vault_entry<T: Default>(result: gpui::Result<T>) -> gpui::Result<T> {
    match result {
        Err(error) if error.downcast_ref::<windows_result::Error>()
            .is_some_and(|e| e.code() == windows_result::HRESULT::from_win32(1168)) => Ok(T::default()),
        other => other,
    }
}

#[cfg(windows)]
#[::core::prelude::v1::test]
fn windows_vault_absence_is_not_a_login_failure() {
    let failure = |code| windows_result::Error::from_hresult(windows_result::HRESULT::from_win32(code));
    assert_eq!(missing_vault_entry::<Option<String>>(Err(failure(1168).into())).unwrap(), None);
    assert!(missing_vault_entry::<()>(Err(failure(1168).into())).is_ok());
    for code in [5, 1312, 87] {
        assert!(missing_vault_entry::<Option<String>>(Err(failure(code).into())).is_err());
        assert!(missing_vault_entry::<()>(Err(failure(code).into())).is_err());
    }
    assert_eq!(missing_vault_entry(Ok(Some(7))).unwrap(), Some(7));
}

// Multi-character names must match the engine KEY_MAP. Never send GPUI names as text.
fn remote_key(key: &str) -> Option<&str> {
    Some(match key {
        "enter" | "return" => "VK_RETURN",
        "backspace" => "VK_BACK",
        "delete" => "VK_DELETE",
        "escape" => "VK_ESCAPE",
        "space" => " ",
        "tab" => "VK_TAB",
        "left" => "VK_LEFT",
        "right" => "VK_RIGHT",
        "up" => "VK_UP",
        "down" => "VK_DOWN",
        "home" => "VK_HOME",
        "end" => "VK_END",
        "pageup" => "VK_PRIOR",
        "pagedown" => "VK_NEXT",
        "insert" => "VK_INSERT",
        "f1" => "VK_F1", "f2" => "VK_F2", "f3" => "VK_F3", "f4" => "VK_F4",
        "f5" => "VK_F5", "f6" => "VK_F6", "f7" => "VK_F7", "f8" => "VK_F8",
        "f9" => "VK_F9", "f10" => "VK_F10", "f11" => "VK_F11", "f12" => "VK_F12",
        s if s.chars().count()==1 => s,
        _ => return None,
    })
}

#[::core::prelude::v1::test]
fn translates_navigation_keys() {
    assert_eq!(remote_key("enter"),Some("VK_RETURN"));
    assert_eq!(remote_key("left"),Some("VK_LEFT"));
    assert_eq!(remote_key("7"),Some("7"));
    assert_eq!(remote_key("unknown"),None);
}
// Primary, Alt, secondary, backward delete and forward delete.
// The first three destinations are in the remote platform's shortcut order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Shortcuts([u8; 5]);

impl Default for Shortcuts {
    fn default() -> Self { Self([0,1,2,0,1]) }
}
impl Shortcuts {
    fn read(bytes: &[u8]) -> Self {
        match serde_json::from_slice::<[u8;5]>(bytes) {
            Ok(a) if a[..3].iter().all(|&v|v<3) && a[3..].iter().all(|&v|v<2) => Self(a),
            _ => Self::default(),
        }
    }
    fn for_peer(local_mac: bool, platform: &str) -> bool {
        if local_mac { platform.eq_ignore_ascii_case("windows") }
        else { platform.eq_ignore_ascii_case("mac os") || platform.eq_ignore_ascii_case("macos") }
    }
    fn modifiers(&self, local_mac: bool, mut m: Modifiers) -> Modifiers {
        let local = if local_mac { [m.platform,m.alt,m.control] } else { [m.control,m.alt,m.platform] };
        let mut remote = [false;3];
        for (pressed, dest) in local.into_iter().zip(self.0) { remote[dest as usize] |= pressed; }
        m.control = remote[if local_mac {0} else {2}];
        m.platform = remote[if local_mac {2} else {0}];
        m.alt = remote[1];
        m
    }
    fn translate<'a>(&self, local_mac: bool, key: &'a str, m: Modifiers) -> (&'a str, Modifiers) {
        let m = self.modifiers(local_mac, m);
        let deletes = ["VK_BACK","VK_DELETE"];
        let name=match key {
            "VK_BACK" => deletes[self.0[3] as usize],
            "VK_DELETE" => deletes[self.0[4] as usize],
            _ => key,
        };
        (name,m)
    }
}

// session_send_mouse reads a string map and treats presence as pressed.
fn mouse_message(mut data: Value, modifiers: Modifiers) -> Value {
    for (field, pressed) in [
        ("alt", modifiers.alt),
        ("ctrl", modifiers.control),
        ("shift", modifiers.shift),
        ("command", modifiers.platform),
    ] {
        if pressed {
            data[field] = json!("1");
        }
    }
    json!({"op": "mouse", "data": data})
}

#[::core::prelude::v1::test]
fn mouse_modifiers_match_engine_and_shortcut_mapping() {
    let data = json!({"type":"down", "buttons":"left"});
    let plain = mouse_message(data.clone(), Modifiers::default());
    assert_eq!(plain["data"], data);
    let local = Modifiers { platform: true, shift: true, ..Default::default() };
    let remote = Shortcuts::default().modifiers(true, local);
    let click = mouse_message(data, remote);
    assert_eq!(click["data"], json!({"type":"down","buttons":"left","ctrl":"1","shift":"1"}));
    let custom = Shortcuts::read(b"[1,2,0,0,1]");
    let click = mouse_message(json!({"type":"up"}), custom.modifiers(true, local));
    assert_eq!(click["data"], json!({"type":"up","alt":"1","shift":"1"}));
}

#[::core::prelude::v1::test]
fn cross_platform_shortcuts_are_scoped() {
    assert!(Shortcuts::for_peer(true,"Windows"));
    assert!(Shortcuts::for_peer(false,"Mac OS"));
    assert!(Shortcuts::for_peer(false,"macOS"));
    assert!(!Shortcuts::for_peer(true,"Mac OS"));
    assert!(!Shortcuts::for_peer(false,"windows"));
    for platform in ["", "Android", "Linux"] {
        for mac in [true,false] {assert!(!Shortcuts::for_peer(mac,platform));}
    }
}
#[::core::prelude::v1::test]
fn shortcut_chords_roundtrip() {
    let map=Shortcuts::default();
    for bits in 0..16 {
        let m=Modifiers{control:bits&1!=0,alt:bits&2!=0,platform:bits&4!=0,shift:bits&8!=0,..Default::default()};
        let (key,win)=map.translate(true,"a",m);
        assert_eq!((win.control,win.alt,win.platform,win.shift),(m.platform,m.alt,m.control,m.shift));
        assert_eq!(map.translate(false,key,win),("a",m));
    }
}
#[::core::prelude::v1::test]
fn custom_delete_and_duplicate_destinations() {
    let map=Shortcuts::read(b"[1,1,0,1,0]");
    let m=Modifiers{alt:true,platform:true,..Default::default()};
    let (k,n)=map.translate(true,"VK_BACK",m);
    assert_eq!(k,"VK_DELETE");
    assert!(n.alt && !n.platform && !n.control);
    assert_eq!(map.translate(false,"VK_DELETE",m).0,"VK_BACK");
    for b in ["", "[3,0,1,0,1]","[1,1,0,2,0]","[1,2]","null"] {
        assert_eq!(Shortcuts::read(b.as_bytes()),Shortcuts::default());
    }
}

fn valid_token(bytes: &[u8]) -> bool {
    bytes.len() == 43 && bytes.iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
const BLUE: u32 = 0x2167ed;
// Video layout and pointer mapping share this origin.
const VIDEO_BACKGROUND: u32 = 0x0c1017;

#[derive(Clone, Copy)]
struct Palette {
    paper: u32,
    side: u32,
    ink: u32,
    muted: u32,
    line: u32,
    accent: u32,
    warning: u32,
}

impl Palette {
    fn resolve(theme: usize, system: WindowAppearance) -> Self {
        let dark = theme == 2 || (theme == 0
            && matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark));
        if dark {
            Self { paper: 0x181b20, side: 0x20242a, ink: 0xf2f5f9, muted: 0x9ba8bc,
                line: 0x343941, accent: 0x91b8ff, warning: 0xffb89d }
        } else {
            Self { paper: 0xffffff, side: 0xf5f7fa, ink: 0x1c2738, muted: 0x586980,
                line: 0xe5e9ef, accent: 0x245ec2, warning: 0xa74419 }
        }
    }
}
fn wallpaper(encoded: &str) -> Option<(Arc<RenderImage>,Vec<u8>)> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if encoded.is_empty() || encoded.len() > 349_528 { return None; }
    let data = STANDARD.decode(encoded).ok()?;
    Some((decode_wallpaper(&data)?,data))
}

fn decode_wallpaper(data:&[u8])->Option<Arc<RenderImage>> {
    if data.is_empty() || data.len() > 256 * 1024 { return None; }
    let reader = image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Jpeg);
    if reader.into_dimensions().ok()? != (1200, 480) { return None; }
    let mut pixels = image::load_from_memory_with_format(data, image::ImageFormat::Jpeg).ok()?.into_rgba8();
    for px in pixels.pixels_mut() { px.0.swap(0, 2); }
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

#[::core::prelude::v1::test]
fn wallpaper_requires_bounded_jpeg() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    for invalid in ["?", "YWJj", &"A".repeat(349_529)] {assert!(wallpaper(invalid).is_none());}
    for (w,h) in [(20,10),(1200,480)] {
        let mut data=Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut data).encode_image(&image::RgbImage::new(w,h)).unwrap();
        assert_eq!(wallpaper(&STANDARD.encode(data)).is_some(), w==1200);
    }
}

fn picture(data: &[u8]) -> Arc<RenderImage> {
    let mut p = image::load_from_memory(data).unwrap().into_rgba8();
    for px in p.pixels_mut() {
        px.0.swap(0, 2)
    }
    Arc::new(RenderImage::new([image::Frame::new(p)]))
}
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Overview,
    Assist,
    Account,
    Settings,
    Keyboard,
    Viewer,
}
mod keyboard_stroke;
use keyboard_stroke::{HeldKey, KeyboardPeer};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Press {
    Key(HeldKey),
    Button(&'static str),
}
impl Press {
    fn same_input(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Key(a), Self::Key(b)) => a.local == b.local,
            _ => self == other,
        }
    }

    fn release(&self) -> Option<Value> {
        match self {
            Self::Key(key) => key.message(false),
            Self::Button(button) => Some(json!({"op":"mouse","data":{"type":"up","buttons":button}})),
        }
    }
}

// Windows applies the modifiers in a mouse packet only for the button-down
// event. Keep explicit key transitions for a mapped Mac drag until drop.
#[derive(Default)]
struct DragModifiers([bool; 4]);

impl DragModifiers {
    fn update(&mut self, modifiers: Modifiers, mut send: impl FnMut(Value) -> bool) {
        let next = [modifiers.control, modifiers.alt, modifiers.shift, modifiers.platform];
        for (i, key) in ["VK_CONTROL", "VK_MENU", "VK_SHIFT", "Meta"].iter().enumerate() {
            if next[i] == self.0[i] { continue; }
            let mut held = self.0;
            held[i] = next[i];
            if send(json!({"op": "key", "text": key, "down": next[i],
                "ctrl": held[0], "alt": held[1], "shift": held[2], "cmd": held[3]})) {
                self.0 = held;
            }
        }
    }
}

#[::core::prelude::v1::test]
fn drag_modifiers_follow_edges_and_retry_failed_events() {
    let mut state = DragModifiers::default();
    let ctrl = Modifiers { control: true, ..Default::default() };
    state.update(ctrl, |_| false);
    assert_eq!(state.0, [false; 4]);
    let mut events = Vec::new();
    let mut send = |v: Value| { events.push(v); true };
    state.update(ctrl, &mut send);
    state.update(ctrl, &mut send);
    state.update(Modifiers { shift: true, ..ctrl }, &mut send);
    state.update(ctrl, &mut send);
    state.update(Modifiers::default(), &mut send);
    assert_eq!(events.len(), 4);
    assert_eq!(events[1]["text"], "VK_SHIFT");
    assert_eq!(events[1]["ctrl"], true);
    assert_eq!(events[2]["down"], false);
    assert_eq!(events[2]["ctrl"], true);
    assert_eq!(events[3]["text"], "VK_CONTROL");
    assert_eq!(events[3]["down"], false);
    assert_eq!(state.0, [false; 4]);
}

#[derive(Default)]
struct HeldInputs(Vec<Press>);
impl HeldInputs {
    // Track only downs actually accepted by the transport. A repeat after focus loss
    // must not begin a new press, and a late up must not reach a different viewer.
    fn dispatch(&mut self, press: Press, down: bool, repeat: bool, send: impl FnOnce(&Press) -> bool) {
        let index = self.0.iter().position(|p| p.same_input(&press));
        match (down, index) {
            (true, None) if !repeat => { if send(&press) { self.0.push(press); } }
            (true, Some(i)) if matches!(press, Press::Key(_)) => { send(&self.0[i]); }
            (false, Some(i)) => { if send(&self.0[i]) { self.0.remove(i); } }
            _ => {}
        }
    }
    fn key_event(&mut self, key: HeldKey, down: bool, repeat: bool, command_chord: bool, mut emit: impl FnMut(Value) -> bool) {
        let press = Press::Key(key);
        let send = |press: &Press, down| match press {
            Press::Key(key) => key.message(down),
            Press::Button(_) => unreachable!(),
        };
        self.dispatch(press.clone(), down, repeat, |held| send(held, down).is_none_or(&mut emit));
        if command_chord && down && !repeat {
            self.dispatch(press, false, false, |held| held.release().is_none_or(&mut emit));
        }
    }
    fn clear(&mut self, mut send: impl FnMut(Value)) {
        while let Some(press) = self.0.pop() { if let Some(msg) = press.release() { send(msg); } }
    }
}

#[::core::prelude::v1::test]
fn windows_text_and_shortcuts_release_the_original_stroke() {
    let make = |shift, control, caps, windows, letter: &str| {
        let mods = Modifiers { shift, control, ..Default::default() };
        let k = Keystroke { modifiers: mods, key: "a".into(), key_char: Some(letter.into()) };
        HeldKey::from_stroke(&k, "a", mods, if windows { KeyboardPeer::Windows } else { KeyboardPeer::Other }, caps)
    };
    let upper = make(true, false, false, true, "A");
    assert_eq!(upper.text, "A");
    assert_eq!(make(false, false, true, true, "a").text, "A");
    assert_eq!(make(true, false, true, true, "A").text, "a");
    assert_eq!(make(true, true, false, true, "A").text, "a");
    assert_eq!(make(true, false, false, false, "A").text, "a");
    let mut held = HeldInputs::default();
    let mut messages = Vec::new();
    held.key_event(upper.clone(), true, false, false, |m| { messages.push(m); true });
    held.key_event(make(false,false,false,true,"a"), false, false, false, |m| { messages.push(m); true });
    assert_eq!(messages, [upper.message(true).unwrap(), upper.message(false).unwrap()]);
    assert!(held.0.is_empty());
}

#[::core::prelude::v1::test]
fn android_typing_tracks_repeats_and_never_commits_on_release() {
    let mods = Modifiers { shift: true, ..Default::default() };
    let stroke = Keystroke { modifiers: mods, key: "1".into(), key_char: Some("!".into()) };
    let peer = KeyboardPeer::from_platform("Android");
    let key = HeldKey::from_stroke(&stroke, "1", mods, peer, false);
    let mut held = HeldInputs::default();
    let mut packets = Vec::new();
    for (down, repeat) in [(true, false), (true, true), (false, false), (false, false)] {
        held.key_event(key.clone(), down, repeat, false, |m| { packets.push(m); true });
    }
    assert_eq!(packets, vec![json!({"op":"text","text":"!"}); 2]);
    held.key_event(key.clone(), true, false, false, |_| true);
    held.clear(|_| panic!("releasing a text commit sent an extra packet"));
    held.key_event(key, true, true, false, |_| panic!("orphan repeat"));

    let ctrl = Modifiers { control: true, ..Default::default() };
    let command = HeldKey::from_stroke(&stroke, "a", ctrl, peer, false);
    assert_eq!(command.message(true).unwrap()["op"], "key");
    assert_eq!(command.message(false).unwrap()["ctrl"], true);
    let edit = HeldKey::from_stroke(&stroke, "VK_DELETE", mods, peer, false);
    assert_eq!(edit.message(true).unwrap()["text"], "VK_DELETE");
}

#[::core::prelude::v1::test]
fn releases_mouse_and_keys_once_in_reverse_order() {
    let mut held = HeldInputs::default();
    let key = || Press::Key(HeldKey { commit_text: false, local: "f8".into(), text: "VK_F8".into(), modifiers: Default::default() });
    held.dispatch(key(), true, false, |_| true);
    held.dispatch(key(), true, true, |_| true);
    held.dispatch(Press::Button("left"), true, false, |_| true);
    held.dispatch(Press::Button("left"), true, false, |_| panic!("duplicate down"));
    let mut messages = vec![];
    held.clear(|v| messages.push(v));
    assert_eq!(messages, vec![json!({"op":"mouse","data":{"type":"up","buttons":"left"}}),
                              key().release().unwrap()]);
    held.clear(|_| panic!("duplicate cleanup"));
    held.dispatch(key(), true, true, |_| panic!("orphan repeat"));
    held.dispatch(key(), false, false, |_| panic!("stale up"));
    held.dispatch(Press::Button("left"), false, false, |_| panic!("stale mouse up"));
}

#[::core::prelude::v1::test]
fn only_successful_down_needs_release() {
    let mut held = HeldInputs::default();
    let mid = || Press::Button("wheel");
    held.dispatch(mid(), true, false, |_| false);
    held.clear(|_| panic!("failed down"));
    held.dispatch(mid(), true, false, |_| true);
    held.dispatch(mid(), false, false, |_| false);
    assert_eq!(held.0.len(), 1);
    held.dispatch(mid(), false, false, |_| true);
    assert!(held.0.is_empty());
}

fn text_command(allowed: bool, text: &str) -> Result<Value, &'static str> {
    if !allowed { return Err("当前会话无法发送文字"); }
    if text.is_empty() { return Err("请先输入文字"); }
    if text.len() > 4096 { return Err("最多 4096 字节，请分段输入"); }
    if text.chars().any(char::is_control) { return Err("请移除不可见控制字符"); }
    Ok(json!({"op":"text","text":text}))
}

#[::core::prelude::v1::test]
fn draft_policy() {
    let text = "  风筝，远程 42！🪁 ";
    assert_eq!(text_command(true,text).unwrap(), json!({"op":"text","text":text}));
    assert!(text_command(false,text).is_err());
    assert!(text_command(true,&"🌙".repeat(1024)).is_ok());
    assert!(text_command(true,&"🌙".repeat(1025)).is_err());
    for v in ["", "a\0b", "a\nb", "a\tb"] { assert!(text_command(true,v).is_err()); }
}

// GPUI reports precise trackpad motion in pixels. Windows has already multiplied
// each physical notch by the local scroll preference. The host applies its own
// preference, so undo the local scaling before transmitting wheel notches.
#[cfg(windows)]
fn wheel_unit(horizontal: bool) -> f32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, out: *mut u32, flags: u32) -> i32;
    }
    let mut n = 0;
    let action = if horizontal { 0x006c } else { 0x0068 };
    if unsafe { SystemParametersInfoW(action, 0, &mut n, 0) } == 0 { return 3.; }
    n.max(1) as f32
}

fn wheel_units(delta: ScrollDelta) -> (f32, f32) {
    match delta {
        ScrollDelta::Pixels(p) => (f32::from(p.x) / 32., f32::from(p.y) / 32.),
        ScrollDelta::Lines(p) => {
            #[cfg(windows)]
            { (if p.x == 0. { 0. } else { p.x / wheel_unit(true) },
               if p.y == 0. { 0. } else { p.y / wheel_unit(false) }) }
            #[cfg(not(windows))]
            { (p.x, p.y) }
        }
    }
}

#[derive(Default)]
struct Wheel {
    remainder: (f32, f32),
    previous: Option<(Instant, bool, (i32, i32))>,
}
impl Wheel {
    fn push(&mut self, delta: ScrollDelta, phase: TouchPhase, at: (i32, i32), now: Instant) -> (i32, i32) {
        let (dx, dy) = wheel_units(delta);
        if !dx.is_finite() || !dy.is_finite() {
            *self = Self::default();
            return (0, 0);
        }
        if matches!(phase, TouchPhase::Started) || self.previous.is_some_and(|(time, precise, pos)| {
            now.saturating_duration_since(time) > Duration::from_millis(240)
                || precise != delta.precise() || pos.0.abs_diff(at.0) > 24 || pos.1.abs_diff(at.1) > 24
        }) {
            self.remainder = (0., 0.);
        }
        fn axis(r: &mut f32, step: f32) -> i32 {
            if *r * step < 0. { *r = 0.; }
            let total = *r + step;
            *r = total.fract();
            (total as i32).clamp(-12, 12)
        }
        let ticks = (axis(&mut self.remainder.0, dx), axis(&mut self.remainder.1, dy));
        self.previous = Some((now, delta.precise(), at));
        if matches!(phase, TouchPhase::Ended) { *self = Self::default(); }
        ticks
    }
}

#[::core::prelude::v1::test]
fn trackpad_preserves_distance_and_direction() {
    let mut wheel = Wheel::default();
    let mut step = |x, y| wheel.push(ScrollDelta::Pixels(point(px(x), px(y))), TouchPhase::Moved, (4,9), Instant::now());
    for _ in 0..7 { assert_eq!(step(0.,4.), (0,0)); }
    assert_eq!(step(0.,4.), (0,1));
    assert_eq!(step(68.,-80.), (2,-2));
    assert_eq!(step(-32.,32.), (-1,1));
    assert_eq!(step(0.,12000.), (0,12));
    assert_eq!(step(0.,1.), (0,0));
    assert_eq!(step(f32::NAN,40.), (0,0));
}

#[::core::prelude::v1::test]
fn wheel_does_not_carry_motion_across_gestures_or_targets() {
    let mut wheel = Wheel::default();
    let now = Instant::now();
    let d = ScrollDelta::Pixels(point(px(0.),px(20.)));
    for (ms, x, phase) in [(0,0,TouchPhase::Moved),(1,0,TouchPhase::Started),
        (2,80,TouchPhase::Moved),(350,80,TouchPhase::Ended),(351,80,TouchPhase::Moved)] {
        assert_eq!(wheel.push(d,phase,(x,4),now+Duration::from_millis(ms)),(0,0));
    }
}

fn remote_point(pos: Point<Pixels>, sz: Size<Pixels>, dims: (u32,u32), display: &Value) -> Option<(i32,i32)> {
    let (x,y) = dk_core::coords(pos.x.into(), pos.y.into(),
        sz.width.into(), sz.height.into(), dims.0, dims.1)?;
    let axis = |pixel: i32, frame: u32, size: &str, origin: &str| -> Option<i32> {
        let length = match display.get(size) {
            None => i64::from(frame),
            Some(value) => i64::from(i32::try_from(value.as_i64()?).ok()?),
        };
        if length <= 0 { return None; }
        let last = i64::from(frame) - 1;
        let local = if last == 0 { 0 } else {
            (i64::from(pixel) * (length - 1) + last / 2) / last
        };
        let offset = i32::try_from(display[origin].as_i64()?).ok()?;
        offset.checked_add(i32::try_from(local).ok()?)
    };
    Some((axis(x, dims.0, "width", "x")?, axis(y, dims.1, "height", "y")?))
}

#[::core::prelude::v1::test]
fn pointer_respects_margins_and_secondary_monitor_origin() {
    let display = json!({"x":-1920,"y":-30});
    let at = |x,y| remote_point(point(px(x),px(y)),size(px(960.),px(600.)),(1920,1080),&display);
    assert_eq!(at(480.,300.),Some((-960,510)));
    assert_eq!(at(480.,15.),None);
    assert_eq!(at(480.,575.),None);
    assert_eq!(at(960.,300.),None);
    assert_eq!(at(0.,30.),Some((-1920,-30)));
    // The picture is 960x540 but the host accepts 1920x1080 screen coordinates.
    let display = json!({"x":-1920,"y":6,"width":1920,"height":1080,"scaled_width":960});
    let scaled = |x,y| remote_point(point(px(x),px(y)),size(px(960.),px(540.)),(960,540),&display);
    assert_eq!(scaled(0.,0.),Some((-1920,6)));
    assert_eq!(scaled(480.,270.),Some((-959,547)));
    assert_eq!(scaled(959.,539.),Some((-1,1085)));
    assert_eq!(scaled(960.,539.),None);
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ViewerStage {
    Connecting,
    Authenticating,
    FirstFrame,
}

impl ViewerStage {
    fn pending(self) -> &'static str {
        match self {
            Self::Connecting => "正在建立加密连接…",
            Self::Authenticating => "连接已建立，正在验证远端设备…",
            Self::FirstFrame => "已连接，正在等待第一帧…",
        }
    }

    fn timeout(self) -> &'static str {
        match self {
            Self::Connecting => "连接超时，未收到远端响应",
            Self::Authenticating => "连接已建立，但远端验证超时",
            Self::FirstFrame => "已连接，但未收到远端画面。请确认对方仍在共享后重试。",
        }
    }
}

struct FrameWait {
    stage: ViewerStage,
    since: Instant,
}

impl FrameWait {
    fn new(stage: ViewerStage, now: Instant) -> Self { Self { stage, since: now } }

    fn advance(&mut self, stage: ViewerStage, now: Instant) -> bool {
        if stage <= self.stage { return false; }
        self.stage = stage;
        self.since = now;
        true
    }

    fn expired(&self, now: Instant) -> Option<&'static str> {
        (now.duration_since(self.since) >= Duration::from_secs(35)).then(|| self.stage.timeout())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewerRoute { Automatic, RelayOnce }

impl ViewerRoute {
    fn request(self, id: &str, view: bool, cover: bool) -> Value {
        json!({"op":"connect","text":id,"view":view,"cover":cover && !view,
               "relay_once":self == Self::RelayOnce})
    }
}

#[::core::prelude::v1::test]
fn retry_route_is_per_request_and_preserves_view_mode() {
    let relay = ViewerRoute::RelayOnce.request("123456", true, true);
    assert_eq!(relay, json!({"op":"connect","text":"123456","view":true,"cover":false,"relay_once":true}));
    let next = ViewerRoute::Automatic.request("123456", false, true);
    assert_eq!(next["relay_once"], false);
    assert_eq!(next["cover"], true);
}

struct DirectoryRefresh {
    due: Instant,
    last_completed: Option<Instant>,
    retry_delay: Duration,
    published_host: Option<HostAvailability>,
}

impl DirectoryRefresh {
    const HEARTBEAT: Duration = Duration::from_secs(30);
    const FIRST_RETRY: Duration = Duration::from_secs(2);

    fn new(now: Instant) -> Self {
        Self { due: now, last_completed: None, retry_delay: Self::FIRST_RETRY, published_host: None }
    }

    fn completed(&mut self, now: Instant, retry: bool) {
        let delay = if retry {
            let delay = self.retry_delay;
            self.retry_delay = (delay * 2).min(Self::HEARTBEAT);
            delay
        } else {
            self.retry_delay = Self::FIRST_RETRY;
            Self::HEARTBEAT
        };
        self.last_completed = Some(now);
        self.due = now + delay;
    }

    // A sync can already be in flight when authenticated hosting starts or macOS
    // changes a grant. Only acknowledge the state actually sent.
    fn finished_sync(&mut self, now: Instant, sent: HostAvailability, current: HostAvailability, ok: bool) {
        self.completed(now, !ok);
        if ok { self.published_host = Some(sent); }
        if sent != current { self.due = now; }
    }

    fn receiving_status(&self, current: HostAvailability, stale: bool) -> &'static str {
        if matches!(current, HostAvailability::Closed | HostAvailability::NeedsScreen) {
            current.label()
        } else if stale {
            "接收状态同步失败，正在重试"
        } else if self.published_host != Some(current) {
            "正在同步接收状态…"
        } else {
            current.label()
        }
    }

    fn activated(&mut self, now: Instant) {
        if self.last_completed.is_some_and(|last| now.duration_since(last) >= Duration::from_secs(5)) {
            self.due = now;
        }
    }
}

struct Desk {
    preferences: preferences::Section,
    loading_credentials: bool,
    copied_id: Option<String>,
    copy_revision: u64,
    sign_out_prompt: bool,
    removal: Option<device_menu::Removal>,
    device_popup: Option<device_menu::Popup>,
    rename: Option<device_menu::Removal>,
    rename_error: bool,
    direct_panel: bool,
    wheel: Wheel,
    temporary_session: bool,
    // Retain the unverified session only for directory retry or explicit logout.
    // It must never reach the remote engine until sync has succeeded.
    pending_login: Option<String>,
    exchange: TextExchange,
    files: files::Tray,
    editor: bool,
    ime_field: Option<Entity<TextInput>>,
    draft_error: &'static str,
    held: HeldInputs,
    drag_modifiers: DragModifiers,
    root: PathBuf,
    id: Identity,
    local_name: String,
    engine: Option<Bridge>,
    #[cfg(all(windows, feature="windows-bgra"))]
    video_device: bridge::VideoDevice,
    page: Page,
    fields: Vec<Entity<TextInput>>,
    last: String,
    peers: Vec<Peer>,
    directory_stale: bool,
    auth: Value,
    notice: String,
    checking_update: bool,
    update_download: InstallerStatus,
    update_result: Option<Result<dk_core::updates::PreviewUpdate, String>>,
    busy: bool,
    register: bool,
    host: bool,
    #[cfg(target_os="macos")]
    permissions: Option<(bool, bool)>,
    #[cfg(target_os="macos")]
    requested: [bool; 2],
    directory_refresh: DirectoryRefresh,
    view: bool,
    remote_input: bool,
    focus: FocusHandle,
    frame: Option<Arc<VideoImage>>,
    // Paint-only while waiting for the next monitor. Never a source of input
    // coordinates or a reason to stop polling the decoder for a first frame.
    switch_frame: Option<Arc<VideoImage>>,
    frame_demand: bridge::FrameDemand,
    frame_cache: frame_cache::FrameCache,
    dims: (u32, u32),
    cover: Arc<RenderImage>,
    covers: std::collections::VecDeque<(String, Arc<RenderImage>)>,
    cover_due: Option<Instant>,
    cover_cache: Option<cover_cache::Cache>,
    logo: Arc<RenderImage>,
    target: String,
    ask: bool,
    confirm: bool,
    #[cfg(target_os="macos")]
    mac_menus: Option<background::mac::Menus>,
    remote_window: Option<AnyWindowHandle>,
    in_background: bool,
    exit_prompt: bool,
    theme: usize,
    shortcuts: Shortcuts,
    cross_platform: bool,
    keyboard_peer: KeyboardPeer,
    displays: Vec<Value>,
    index: usize,
    selected_display: Option<usize>,
    retry_display: Option<(Vec<Value>, usize)>,
    switching: Option<Instant>,
    interrupted: bool,
    interrupted_file_note: Option<&'static str>,
    directory_target: bool,
    android_inbox: Option<InboxPhase>,
    return_page: Page,
    retry_pending: Option<ViewerRoute>,
    frame_wait: Option<FrameWait>,
    stats: link_stats::LinkStats,
    menu: bool,
    fullscreen_from_session: bool,
    fullscreen_requested: Option<Instant>,
    bitrate_request: Option<(u32, (u32, u32))>,
    fps: u32,
    #[cfg(windows)]
    frame_timer: windows_frame_timer::FrameTimer,
    incoming: Vec<Value>,
    pause_requests: inbound::PauseRequests,
    #[cfg(windows)]
    curtain: privacy::Host,
    remote_curtain: curtain_viewer::Viewer,
    curtain_default: bool,
    curtain_pending: bool,
    curtain_save_error: bool,
    signal_center: std::rc::Rc<std::cell::Cell<Pixels>>,
    terminal: Option<terminal_panel::Panel>,
    terminal_invite: Option<terminal_consent::Invitation>,
    poll: Instant,
}
#[derive(Default)]
struct TextExchange {
    auto: Option<clip_sync::AutoClip>,
    open: bool,
    enabled: bool,
    incoming: Option<String>,
    note: &'static str,
}
fn valid_clip(s:&str)->bool { !s.is_empty() && s.len()<=65536 && !s.contains('\0') }
impl TextExchange {
    fn received(&mut self, raw:Option<&str>) {
        if !self.enabled {return}
        self.incoming=raw.filter(|s|valid_clip(s)).map(str::to_owned);
        self.note=if self.incoming.is_some() {"已收到远端文字，点击下方按钮复制"} else {"远端内容为空、过长或不是纯文字"};
    }
}
#[::core::prelude::v1::test]
fn exchange_is_opt_in_and_bounded() {
    let mut state=TextExchange::default();
    state.received(Some("private"));
    assert!(state.incoming.is_none());
    state.enabled=true;
    for text in ["中文\nsecond line","😀",&"x".repeat(65536)]{
        state.received(Some(text));assert_eq!(state.incoming.as_deref(),Some(text));
    }
    for text in ["", "x\0y", &"x".repeat(65537)]{
        state.received(Some(text));assert!(state.incoming.is_none());
    }
}
fn action_area(
    label: &str,
    cb: impl Fn(&mut Desk, &mut Window, &mut Context<Desk>) + 'static,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    div()
        .id(SharedString::from(label.to_string()))
        .flex().items_center().cursor_pointer()
        .on_click(cx.listener(move |s, _: &ClickEvent, w, c| {
            cb(s, w, c);
            c.notify()
        }))
}
fn button(
    label: &str,
    active: bool,
    cb: impl Fn(&mut Desk, &mut Window, &mut Context<Desk>) + 'static,
    cx: &Context<Desk>,
) -> Stateful<Div> {
    let destructive = matches!(label, "确认退出" | "确认断开" | "确认删除");
    action_area(label,cb,cx)
        .justify_center()
        .h(px(36.))
        .px_4()
        .rounded_lg()
        .cursor_pointer()
        .text_size(px(14.))
        .bg(if active { rgb(BLUE) } else { rgba(0x7385a016) })
        .when(active, |v| v.text_color(white()))
        .hover(move |s| {
            s.bg(if destructive {
                rgb(0xa62b33)
            } else if active {
                rgb(0x1a57d3)
            } else {
                rgba(0x6688aa30)
            })
        })
        .whitespace_nowrap()
        .child(row().gap(px(6.)).when_some(symbols::for_action(label),|r,name| {
            r.child(icon(name,16.,if active {0xffffff} else {0x6387bd}))
        }).child(label.to_owned()))
}
// A muted action has neither a pointer cursor nor a click listener. Revalidate
// in connect as well, since the directory can change between render and click.
fn connect_button(view: bool, enabled: bool, c: &Context<Desk>) -> Stateful<Div> {
    let label = if view { "观看模式" } else { "远程控制" };
    if enabled {
        return button(label, !view, move |s,w,c| s.connect(view,w,c), c);
    }
    div().id(label).flex().items_center().justify_center().h(px(36.)).px_4()
        .rounded_lg().text_size(px(14.)).bg(rgba(0x8090a018))
        .text_color(rgb(0x8693a6)).gap(px(6.)).child(icon(if view{"eye"}else{"cursor"},16.,0x8693a6)).child(label)
}
fn overview_peers(rows: &Value, local: &str) -> Vec<Peer> {
    let mut peers: Vec<Peer> = serde_json::from_value(rows.clone()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    peers.retain(|peer| !peer.id.trim().is_empty() && peer.id != local && seen.insert(peer.id.clone()));
    peers
}

fn duplicate_names(peers: &[Peer]) -> std::collections::HashSet<&str> {
    let mut seen = std::collections::HashSet::new();
    peers.iter().map(|peer| peer.name.trim()).filter(|name| !seen.insert(*name)).collect()
}

fn online_label(online: bool, stale: bool) -> &'static str {
    match (online, stale) {
        (true, false) => "在线",
        (false, false) => "离线",
        (true, true) => "上次在线",
        (false, true) => "上次离线",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostAvailability {
    Closed,
    NeedsScreen,
    WatchOnly,
    Control,
}

impl HostAvailability {
    fn from_grants(host: bool, screen: bool, input: bool) -> Self {
        match (host, screen, input) {
            (false, _, _) => Self::Closed,
            (true, false, _) => Self::NeedsScreen,
            (true, true, false) => Self::WatchOnly,
            (true, true, true) => Self::Control,
        }
    }

    fn caps(self) -> &'static str {
        // control and view describe this device as a client. host and view_only
        // describe incoming sessions, including the Android screen-sharing mode.
        match self {
            Self::Closed | Self::NeedsScreen => "control,view",
            Self::WatchOnly => "control,view,host,view_only",
            Self::Control => "control,view,host",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Closed => "暂不可被控",
            Self::NeedsScreen => "等待录屏授权",
            Self::WatchOnly => "允许观看 · 键鼠尚未授权",
            Self::Control => "本机可被控制",
        }
    }
}

#[::core::prelude::v1::test]
fn directory_reflects_host_grants() {
    use HostAvailability::*;
    for (host, screen, input, expected, discoverable, watch) in [
        (false, true, true, Closed, false, false),
        (true, false, true, NeedsScreen, false, false),
        (true, false, false, NeedsScreen, false, false),
        (true, true, false, WatchOnly, true, true),
        (true, true, true, Control, true, false),
    ] {
        let state = HostAvailability::from_grants(host, screen, input);
        assert_eq!(state, expected);
        let peer: Peer = serde_json::from_value(json!({"id":"123456","name":"Mac",
            "os":"macos","online":true,"version":"2","caps":state.caps().split(',').collect::<Vec<_>>()})).unwrap();
        assert_eq!(unavailable(&peer).is_none(), discoverable);
        assert_eq!(view_only(&peer), watch);
    }
}

#[derive(Clone, Copy)]
enum InboxPhase {
    Connecting(Instant),
    Ready,
}

fn accepts_files(peer: &Peer) -> bool {
    peer.online && peer.os == "android" && peer.caps.iter().any(|cap| cap == "receive_files")
}

fn view_only(peer: &Peer) -> bool {
    peer.caps.iter().any(|cap| cap == "view_only")
}
fn unavailable(d: &Peer) -> Option<&'static str> {
    if !d.online {
        Some("设备离线，请稍后重试")
    } else if d.os == "android" && !d.caps.iter().any(|cap| cap == "host") {
        Some("请先在手机上开启屏幕共享")
    } else if !d.version.is_empty() && !d.caps.iter().any(|cap| cap == "host") {
        Some("对方暂时无法被控，请检查登录状态与系统权限")
    } else {
        None
    }
}
fn retry_blocker(peers: &[Peer], target: &str) -> Option<&'static str> {
    match peers.iter().find(|d| d.id == target) {
        Some(d) => unavailable(d),
        None => Some("设备已退出当前账号，请在远端登录后重试"),
    }
}

// Keep the origin of the connection separate from its authentication method.
// A typed ID can belong to the account without changing the selected home device.
fn resolve_target<'a>(origin: Page, manual: &'a str, selected: &'a str, local: &str, peers: &[Peer])
    -> Result<(&'a str, bool), &'static str>
{
    let id = match origin {
        Page::Assist => manual.trim(),
        Page::Home => selected,
        _ => return Err("请先选择设备"),
    };
    if id.is_empty() { return Err("请输入远端设备 ID"); }
    if !(4..=32).contains(&id.len()) || id == local ||
        !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-')) {
        return Err("请输入其他设备的有效 ID");
    }
    let peer = peers.iter().find(|p| p.id == id);
    if origin == Page::Home && peer.is_none() { return Err("设备不在当前账号中，请刷新设备"); }
    if let Some(reason) = peer.and_then(unavailable) { return Err(reason); }
    Ok((id, peer.is_some()))
}

fn clear_selection(root: &std::path::Path) -> std::io::Result<()> {
    match std::fs::remove_file(root.join("last")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl Desk {
    fn request_exit(&mut self, w: &mut Window, c: &mut Context<Self>) -> bool {
        if self.exit_prompt { return false; }
        let state = exit_warning(self.page == Page::Viewer || self.terminal.as_ref().is_some_and(|p|p.model.active()), !self.incoming.is_empty() || self.terminal_invite.is_some(),
            self.files.running(), self.files.committing());
        let Some(detail) = state else { return true; };
        self.release_inputs();
        self.stop_auto("正在确认退出，已停止交换");
        self.exit_prompt = true;
        let committing = self.files.committing();
        let mut buttons = vec![PromptButton::cancel(if committing { "知道了" } else { "取消" })];
        if !committing { buttons.push(PromptButton::ok("退出")); }
        let answer = w.prompt(PromptLevel::Warning,
            if committing { "文件正在保存" } else { "退出 DeskKite？" },
            Some(detail), &buttons, c);
        let weak = c.weak_entity();
        w.spawn(c, async move |cx| {
            let confirmed = answer.await == Ok(1) && !committing;
            let _ = cx.update(|w, cx| {
                let _ = weak.update(cx, |s, c| {
                    s.exit_prompt = false;
                    c.notify();
                    if !confirmed { return; }
                    // A transfer may have started or entered its final commit under the prompt.
                    if exit_warning(s.page == Page::Viewer || s.terminal.as_ref().is_some_and(|p|p.model.active()), !s.incoming.is_empty() || s.terminal_invite.is_some(),
                        s.files.running(), s.files.committing()).is_some_and(|now| now != detail) {
                        if s.request_exit(w, c) { w.remove_window(); }
                        return;
                    }
                    s.terminal.take();
                    s.files.cancel_on_exit(s.engine);
                    if s.page == Page::Viewer { s.leave_viewer(c); }
                    for peer in &s.incoming {
                        if let Some(id) = peer["id"].as_i64() {
                            s.send(json!({"op":"disconnect_peer","id":id}));
                        }
                    }
                    w.remove_window();
                });
            });
        }).detach();
        false
    }
    fn inbound(&self, p: Palette, c: &Context<Self>) -> Div {
        let mut banner = column().flex_none().w_full().min_w_0().rounded_lg().border_1()
            .border_color(rgb(p.line)).bg(rgb(p.paper)).text_color(rgb(p.ink)).text_size(px(13.));
        if self.host {
            let mut sessions = div().id("inbound-sessions").max_h(px(152.)).overflow_y_scroll()
                .flex().flex_col().w_full();
            for (index,v) in self.incoming.iter().enumerate() {
                let Some(id) = v["id"].as_i64() else { continue; };
                let peer_id = v["peer_id"].as_str().unwrap_or("");
                let name = [self.peers.iter().find(|p| p.id == peer_id).map(|p| p.name.as_str()),
                    v["name"].as_str(), Some(peer_id)].into_iter().flatten().map(str::trim)
                    .find(|s| !matches!(*s, "" | "..." | "…")).unwrap_or("远端设备");
                let paused = v["preview_input_paused"] == true;
                let status = if paused {"远程键鼠已暂停"} else if v["keyboard"] == true {"正在控制本机"}
                    else if v["keyboard"] == false {"正在查看本机"} else {"已连接到本机"};
                if index>0 {sessions=sessions.child(line(p));}
                let mut session = column().flex_none().w_full().min_w_0().px_4().py_3();
                let identity = row().w_full().min_w_0().gap_3()
                    .child(row().flex_none().size(px(36.)).rounded_lg().justify_center()
                        .bg(rgba(0x4279ef18)).child(icon("monitor",20.,p.accent)))
                    .child(column().flex_1().min_w_0()
                        .child(div().w_full().truncate().font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.)).line_height(px(20.)).child(name.to_owned()))
                        .child(row().gap_2().child(dot(if paused {0xe9a335}else{0x14b889}))
                            .child(caption(status,p).text_size(px(12.)))));
                let mut actions = row().flex_none().gap_2();
                let feedback = self.pause_requests.feedback(id);
                if let (Some(paused), Some(peer)) = (v["preview_input_paused"].as_bool(), v["peer_id"].as_str()) {
                    let label = if paused { "恢复键鼠" } else { "暂停键鼠" };
                    if feedback.is_some_and(|(_, waiting)| waiting) {
                        actions = actions.child(div().h(px(28.)).px_2().flex().items_center()
                            .text_size(px(12.)).opacity(0.6).child(label));
                    } else {
                        let peer = peer.to_owned();
                        actions = actions.child(button(label, paused, move |s, _, _| {
                            let queued = s.send(json!({"op":"pause_input","id":id,"peer":peer,"paused":!paused}));
                            s.pause_requests.sent(id, &peer, !paused, queued, Instant::now());
                        }, c).id(SharedString::from(format!("pause-input-{id}")))
                            .h(px(32.)).flex_none().px_3().text_size(px(13.)));
                    }
                }
                let red = if p.paper==0xffffff {0xba3339}else{0xff979c};
                actions = actions.child(action_area("断开", move |s, _, _| {
                    s.send(json!({"op":"disconnect_peer","id":id}));
                }, c).id(SharedString::from(format!("close-peer-{id}"))).h(px(32.)).flex_none().px_3()
                    .rounded_lg().gap_1().bg(rgba(0xe7535316)).text_color(rgb(red))
                    .hover(|s|s.bg(rgba(0xe753532b))).child(icon("disconnect",15.,red)).child("断开"));
                session = session.child(identity.child(actions));
                if let Some((message, _)) = feedback {
                    session = session.child(div().mt_1().text_size(px(11.)).child(message));
                }
                sessions = sessions.child(session);
            }
            if !self.incoming.is_empty() { banner = banner.child(sessions); }
            #[cfg(windows)]
            if self.curtain.available(&self.incoming) {
                let active = self.curtain.label()=="退出本机防窥";
                let label = match self.curtain.label() {
                    "退出本机防窥"=>"关闭隐私屏", "取消防窥"=>"取消开启", _=>"开启隐私屏"
                };
                let mut strip = row().w_full().gap_2().px_4().py_2()
                    .child(icon("shield",16.,if active {p.accent}else{p.muted}))
                    .child(if active {"隐私屏已开启"} else {"本机隐私屏"});
                if active {
                    strip=strip.child(caption("按以下组合键退出",p).text_size(px(12.)));
                    for key in ["Ctrl","Alt","Shift","P"] {
                        strip=strip.child(div().px_1().rounded_md().border_1().border_color(rgb(p.line))
                            .bg(rgb(p.side)).text_size(px(12.)).child(key));
                    }
                }
                banner = banner.child(line(p)).child(strip.child(div().flex_1())
                    .child(button(label, false, |s, _, c| {
                        s.curtain.local_toggle(&s.incoming, |v|s.engine.is_some_and(|b|b.send(v)));
                        c.notify();
                    }, c).flex_none().h(px(30.)).px_3().text_size(px(13.))));
                if let Some(note) = self.curtain.note().filter(|_|!active) {
                    banner = banner.child(caption(note,p).px_4().pb_2().text_size(px(12.)));
                }
            }
            if self.page!=Page::Viewer {
                if let Some(route)=self.files.ready_host(){
                    if !self.incoming.is_empty() {banner=banner.child(line(p));}
                    banner=banner.child(row().px_4().py_2().justify_between()
                        .child(caption(self.receiving_status(),p))
                        .child(button(&format!("文件传输 #{route}"),self.files.running(),move |s,_,_|s.show_files(route),c)
                            .h(px(30.)).text_size(px(13.))));
                }
            }
        }
        banner
    }

    fn new(cx: &mut Context<Self>, root: PathBuf, id: Identity) -> Self {
        let engine = Bridge::open().filter(|b| b.send(json!({"op":"init","text":id.id})));
        #[cfg(all(target_os="macos", feature="metal-video"))]
        if let Some(b) = engine { b.enable_surfaces(); }
        if let Some(bridge)=engine { std::thread::spawn(move||{bridge.detect();}); }
        let device_id = id.id.clone();
        let saved = cx.read_credentials(VAULT);
        cx.spawn(async move |weak, c| {
            let stored = saved.await;
            #[cfg(windows)]
            let stored = missing_vault_entry(stored);
            let _ = weak.update(c, |s, c| {
                s.busy = false;
                s.loading_credentials = false;
                s.notice.clear();
                match stored {
                    Ok(Some((owner, bytes))) if owner == device_id && valid_token(&bytes) => {
                        s.resume(String::from_utf8(bytes).unwrap(), c);
                    }
                    Ok(None) => {
                        // Optional local integration run. A short-lived session is passed
                        // through a pipe and verified by the server, never via argv or logs.
                        #[cfg(debug_assertions)]
                        if std::env::args().nth(1).as_deref()==Some("--session-stdin") {
                            use std::io::Read;
                            let mut b=[0u8;43];
                            if std::io::stdin().read_exact(&mut b).is_ok() && valid_token(&b) {
                                s.temporary_session = true;
                                s.last.clear();
                                s.resume(String::from_utf8(b.to_vec()).unwrap(),c)
                            }
                        }
                    }
                    _ => s.notice = "无法恢复登录，请重新登录".into(),
                }
                c.notify();
            });
        }).detach();
        let last = std::fs::read_to_string(root.join("last")).unwrap_or_default();
        let theme = std::fs::read_to_string(root.join("theme"))
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0usize)
            % 3;
        let fields: Vec<_> = [
            ("请输入账号", false),
            ("请输入密码", true),
            ("请输入邀请码", true),
            ("输入远端设备 ID", false),
            ("远控密码", true),
            ("输入要发到远端的文字", false),
            ("输入设备名称", false),
        ]
        .into_iter()
        .map(|(t, b)| input::field(t, b, cx))
        .collect();
        cx.observe(&fields[6], |s, _, c| {
            if s.rename_error { s.rename_error=false; c.notify(); }
        }).detach();
        fields[1].update(cx, |f, _| f.reserve_eye = true);
        fields[5].update(cx, |f, _| f.draft = true);
        for field in &fields[..3] {
            cx.observe(field, |s,_,c| {
                if s.auth.is_null() { c.notify(); }
            }).detach();
        }
        cx.observe(&fields[3], |s, _, c| {
            if s.page == Page::Assist { c.notify(); }
        }).detach();
        cx.observe(&fields[5], |s, _, c| {
            if s.editor { s.draft_error = ""; c.notify(); }
        }).detach();
        cx.spawn(async move |weak, cx| {
            loop {
                let Ok(rate) = weak.update(cx, |s, c| s.tick(c)) else {
                    break;
                };
                Timer::after(Duration::from_millis(rate)).await;
            }
        })
        .detach();
        Self {
            preferences: Default::default(),
            loading_credentials: true,
            copied_id: None,
            copy_revision: 0,
            sign_out_prompt: false,
            removal: None,
            device_popup: None,
            rename: None,
            rename_error: false,
            direct_panel: false,
            shortcuts: Shortcuts::read(&std::fs::read(root.join("shortcuts.json")).unwrap_or_default()),
            cross_platform: false,
            keyboard_peer: KeyboardPeer::Other,
            root,
            id,
            local_name: dk_core::computer_name(),
            engine,
            #[cfg(all(windows, feature="windows-bgra"))]
            video_device: Default::default(),
            page: Page::Home,
            fields,
            last,
            theme,
            peers: vec![],
            directory_stale: false,
            auth: Value::Null,
            notice: "正在恢复登录…".into(),
            checking_update: false,
            update_download: InstallerStatus::Idle,
            update_result: None,
            busy: true,
            register: false,
            host: false,
            #[cfg(target_os="macos")]
            permissions: None,
            #[cfg(target_os="macos")]
            requested: [false; 2],
            directory_refresh: DirectoryRefresh::new(Instant::now()),
            view: false,
            remote_input: true,
            focus: cx.focus_handle(),
            frame: None,
            switch_frame: None,
            frame_demand: Default::default(),
            frame_cache: Default::default(),
            dims: (0, 0),
            covers: Default::default(),
            cover_due: None,
            cover_cache: None,
            cover: picture(include_bytes!("breeze.png")),
            logo: picture(include_bytes!("../../../design/icon.png")),
            target: String::new(),
            ask: false,
            confirm: false,
            #[cfg(target_os="macos")]
            mac_menus: None,
            remote_window: None,
            in_background: false,
            exit_prompt: false,
            displays: vec![],
            index: 0,
            selected_display: None,
            retry_display: None,
            switching: None,
            interrupted: false,
            interrupted_file_note: None,
            directory_target: false,
            android_inbox: None,
            return_page: Page::Home,
            held: HeldInputs::default(),
            drag_modifiers: DragModifiers::default(),
            wheel: Wheel::default(),
            retry_pending: None,
            frame_wait: None,
            stats: link_stats::LinkStats::default(),
            menu: false,
            fullscreen_from_session: false,
            fullscreen_requested: None,
            temporary_session: false,
            pending_login: None,
            exchange: TextExchange::default(),
            files: files::Tray::default(),
            editor: false,
            ime_field: None,
            draft_error: "",
            bitrate_request: None,
            fps: 0,
            #[cfg(windows)]
            frame_timer: Default::default(),
            incoming: vec![],
            pause_requests: Default::default(),
            #[cfg(windows)]
            curtain: Default::default(),
            remote_curtain: Default::default(),
            curtain_default: false,
            curtain_pending: false,
            curtain_save_error: false,
            signal_center: Default::default(),
            terminal: None,
            terminal_invite: None,
            poll: Instant::now(),
        }
    }
    fn field(&self, i: usize, c: &App) -> String {
        self.fields[i].read(c).content.to_string()
    }
    fn send(&self, v: Value) -> bool {
        self.engine.as_ref().is_some_and(|e| e.send(v))
    }
    fn resume(&mut self, token:String, cx:&mut Context<Self>) {
        self.pending_login = Some(token);
        self.account("sync", cx)
    }
    fn check_preview_update(&mut self, cx: &mut Context<Self>) {
        if self.checking_update || self.update_download.busy() { return; }
        self.update_download = InstallerStatus::Idle;
        self.checking_update = true;
        self.update_result = None;
        cx.notify();
        let task = cx.background_executor().spawn(async { dk_core::updates::check() });
        cx.spawn(async move |weak, c| {
            let result = task.await;
            let _ = weak.update(c, |s, c| {
                s.checking_update = false;
                s.update_result = Some(result);
                c.notify();
            });
        }).detach();
    }

    fn host_availability(&self) -> HostAvailability {
        #[cfg(target_os = "macos")]
        let (screen, input) = self.permissions.unwrap_or_default();
        #[cfg(not(target_os = "macos"))]
        let (screen, input) = (true, true);
        if !screen && !self.auth.is_null() {return HostAvailability::NeedsScreen;}
        HostAvailability::from_grants(self.host, screen, input)
    }

    fn receiving_status(&self) -> &'static str {
        if self.auth.is_null(){return "未登录";}
        self.directory_refresh.receiving_status(self.host_availability(), self.directory_stale)
    }

    #[cfg(target_os = "macos")]
    fn refresh_permissions(&mut self) {
        let old = self.host_availability();
        self.permissions = Some(host_permissions());
        if !self.auth.is_null() && (old != self.host_availability() || !self.host && self.permissions.is_some_and(|v|v.0)) {
            self.directory_refresh.due = Instant::now();
        }
    }

    fn open_settings(&mut self) {
        self.preferences = preferences::Section::Receive;
        self.page = Page::Settings;
        self.notice.clear();
        #[cfg(target_os = "macos")]
        self.refresh_permissions();
    }

    // Only successful server replies may reach this point. Sending credentials to
    // the engine precedes HOST, and the directory is only updated after success.
    fn start_authenticated_host(&mut self,engine_authenticated:bool,sent:HostAvailability) {
        #[cfg(target_os="macos")]
        {self.permissions=Some(host_permissions());}
        let screen_ready=self.host_availability()!=HostAvailability::NeedsScreen;
        if !self.host && screen_ready && engine_authenticated && !self.directory_stale
            && !self.temporary_session && self.pending_login.is_none()
            && self.auth["device"]==self.id.device
            && self.auth["token"].as_str().is_some_and(|s|valid_token(s.as_bytes())) {
            self.host=self.send(json!({"op":"host"}));
        }
        if self.host_availability().caps()!=sent.caps(){
            self.directory_refresh.due=Instant::now();
        }
    }

    fn account(&mut self, op: &'static str, cx: &mut Context<Self>) {
        if self.busy || (self.pending_login.is_some() && !matches!(op,"sync"|"logout")) {
            return;
        }
        let removal = if op == "remove" {
            let Some(item) = self.confirmed_removal() else {
                self.removal = None;
                self.notice = "设备状态已变化，请刷新后重新确认".into();
                return;
            };
            Some(item)
        } else { None };
        let rename = if op == "rename" {
            let Some(item) = self.rename.clone().filter(|shown|
                self.auth["rename_version"] == 1 && self.removal_for(&shown.id).as_ref()==Some(shown)) else {
                self.rename=None;
                self.notice="设备状态已变化，请刷新后重试".into();
                return;
            };
            let label=self.field(6,cx).trim().to_string();
            if label.chars().count()>32 || label.chars().any(char::is_control) {
                self.rename_error=true;
                return;
            }
            Some((item,label))
        } else { None };
        let op = if removal.is_some() || rename.is_some() { "sync" } else { op };
        #[cfg(target_os = "macos")]
        if !self.auth.is_null() && op == "sync" {
            self.permissions = Some(host_permissions());
        }
        let sent_host = self.host_availability();
        let mut req = json!({"op":op,"id":self.id.id,"device":self.id.device,"token":self.auth["token"],"caps":sent_host.caps()});
        req["manage"] = json!("remove-v1");
        if let Some(item) = &removal {
            req["op"] = json!("remove");
            req["remove_peer"] = json!(item.id);
            req["remove_tag"] = json!(item.tag);
        }
        if let Some((item,label)) = &rename {
            req["op"]=json!("rename");
            req["rename_peer"]=json!(item.id);
            req["rename_tag"]=json!(item.tag);
            req["rename_label"]=json!(label);
            self.rename=None;
            self.notice.clear();
        }
        let advertised_terminal=self.advertise_terminal();
        if advertised_terminal { req["caps"]=json!("control,view,host,terminal"); }
        if let Some(t) = self.pending_login.as_ref() { req["token"] = json!(t); }
        if matches!(op, "register" | "login") {
            req["user"] = json!(self.field(0, cx));
            req["password"] = json!(self.field(1, cx));
            req["invite"] = if op=="register" { json!(self.field(2, cx)) } else { json!("") };
            for i in [1, 2] {
                self.fields[i].update(cx, |f, c| {
                    f.reset();
                    c.notify()
                })
            }
        }
        let temporary = self.temporary_session;
        self.busy = true;
        if self.page != Page::Viewer && (op != "sync" || self.directory_stale || self.pending_login.is_some()) {
            self.notice.clear();
        }
        let task = cx
            .background_executor()
            .spawn(async move {
                let name = dk_core::computer_name();
                req["name"] = json!(&name);
                (name, dk_core::call(&req))
            });
        cx.spawn(async move |weak, c| {
            let (name, result) = task.await;
            let expired = result.as_ref().err().is_some_and(|e|e.contains("登录已失效"));
            let save = matches!(op,"login"|"register") && result.is_ok();
            let forget = op=="logout" || expired;
            let vault_ok = if save {
                let t = result.as_ref().unwrap()["token"].as_str().unwrap_or_default();
                let Ok(task) = weak.update(c, |s,c| c.write_credentials(VAULT,&s.id.id,t.as_bytes())) else {return};
                task.await.is_ok()
            } else if forget && !temporary {
                let Ok(task) = weak.update(c, |_,c| c.delete_credentials(VAULT)) else {return};
                let deleted = task.await;
                #[cfg(windows)]
                let deleted = missing_vault_entry(deleted);
                deleted.is_ok()
            } else {true};
            let _ = weak.update(c, |s, c| {
                s.local_name = name;
                let restoring = s.pending_login.is_some();
                if result.is_ok() || forget { s.pending_login = None; }
                if save || forget { s.temporary_session = false; }
                s.busy = false;
                let now = Instant::now();
                if op == "sync" && !forget {
                    let current = s.host_availability();
                    s.directory_refresh.finished_sync(now, sent_host, current, result.is_ok());
                } else {
                    s.directory_refresh.completed(now, false);
                    if forget { s.directory_refresh.published_host = None; }
                }
                if s.advertise_terminal()!=advertised_terminal { s.directory_refresh.due=Instant::now(); }
                match result {
                    Ok(mut v) if op != "logout" => {
                        s.peers = overview_peers(&v["devices"], &s.id.id);
                        #[cfg(target_os="macos")]
                        if s.remote_window.is_some() {s.sync_mac_menus();}
                        s.directory_stale = false;
                        s.covers.retain(|(id,pic)| {
                            let keep=op=="sync" && s.peers.iter().any(|p|p.id==*id);
                            if !keep { c.drop_image(pic.clone(),None); }
                            keep
                        });
                        if (save || restoring) && !temporary {
                            s.cover_cache = None;
                            if vault_ok {
                                s.cover_cache = cover_cache::Cache::start(&s.root,v["token"].as_str().unwrap_or_default());
                            } else {
                                cover_cache::clear(&s.root);
                            }
                        }
                        if let Some(cache)=&s.cover_cache {
                            cache.retain(s.peers.iter().map(|p|p.id.clone()));
                            if let Some(peer)=dk_core::select(&s.peers,&s.last) {
                                s.restore_cover(&peer.id);
                            }
                        }
                        v["op"] = json!("auth");
                        // The engine needs the directory, not the proofs used by this UI.
                        let tags = v.as_object_mut().and_then(|r| r.remove("device_removals"));
                        let engine_authenticated=s.send(v.clone());
                        if let Some(tags) = tags { v["device_removals"] = tags; }
                        if let Some(alias)=v["self_alias"].as_str() { s.local_name=alias.to_owned(); }
                        s.auth = v;
                        if rename.is_some() { s.notice.clear(); }
                        if let Some(item) = &removal {
                            s.removed(item, c);
                        } else if s.removal.is_some() && s.confirmed_removal().is_none() {
                            s.removal = None;
                            s.notice = "设备状态已变化，请重新选择设备".into();
                        }
                        s.start_authenticated_host(engine_authenticated,sent_host);
                        if save || restoring { s.sign_out_prompt=false; s.register=false; }
                        if !vault_ok { s.notice = "系统凭据存储不可用，本次登录仅在当前运行期间有效".into(); }
                        if op == "sync" && s.page == Page::Viewer && s.interrupted
                            && let Some(route) = s.retry_pending.take() {
                            if let Some(reason) = retry_blocker(&s.peers, &s.target) {
                                s.notice = reason.into();
                            } else {
                                s.start_viewer(s.target.clone(), s.view, route);
                            }
                        }
                        if op != "sync" || (restoring && s.page == Page::Account) {
                            s.page = Page::Home;
                        }
                    }
                    other => {
                        s.removal = None;
                        if let Err(e) = other {
                            if op == "sync" { s.directory_stale = !s.auth.is_null() && !forget; }
                            if s.page != Page::Viewer || s.retry_pending.is_some() || forget {
                                s.notice = if op=="logout" {
                                    "本机已退出，未能确认服务器已注销本次登录".into()
                                } else { e };
                            }
                            s.retry_pending = None;
                        }
                        if forget {
                            if !vault_ok {
                                s.notice = "凭据清理失败，请检查系统凭据管理器后再离开本机".into();
                            }
                            if s.page == Page::Viewer {
                                let reason = std::mem::take(&mut s.notice);
                                s.leave_viewer(c);
                                s.notice = reason;
                            }
                            s.files.logout();
                            s.cover_cache = None;
                            if !temporary {cover_cache::clear(&s.root);}
                            s.auth = Value::Null;
                            for (_,pic) in s.covers.drain(..) { c.drop_image(pic,None); }
                            s.peers.clear();
                            s.directory_stale = false;
                            s.last.clear();
                            s.target.clear();
                            s.retry_pending = None;
                            s.directory_target = false;
                            s.return_page = Page::Home;
                            s.register = false;
                            s.sign_out_prompt=false;
                            s.copied_id=None;
                            for field in &s.fields { field.update(c, |f, cx| { f.reset(); cx.notify(); }); }
                            if !temporary && clear_selection(&s.root).is_err() {
                                s.notice.push_str(" 无法清理上次选择的设备");
                            }
                            s.send(json!({"op":"auth"}));
                            if s.host {
                                // The native listener is scoped to this process.
                                // End all incoming access on sign-out or expiry.
                                for peer in &s.incoming {
                                    if let Some(id)=peer["id"].as_i64(){
                                        s.send(json!({"op":"disconnect_peer","id":id}));
                                    }
                                }
                                c.quit();
                                return;
                            }
                            s.page = Page::Account;
                        }
                    }
                }
                c.notify()
            });
        })
        .detach();
    }
    fn stop_auto(&mut self, note:&'static str) {
        if self.exchange.auto.is_none() {return}
        self.send(json!({"op":"clip_enable","enabled":false}));
        self.exchange=TextExchange{open:self.exchange.open,note,..Default::default()};
    }
    fn sync_clipboard(&mut self,c:&mut Context<Self>) {
        if self.exchange.auto.is_none(){return}
        if self.view || self.ask || self.confirm || self.interrupted || self.auth.is_null()
            || !self.peers.iter().any(|p|p.id==self.target) {
            self.stop_auto("会话状态已变化，已停止交换");
            c.notify();return
        }
        let auto=self.exchange.auto.as_mut().unwrap();
        if let Some(text)=self.exchange.incoming.take(){
            // Never overwrite a newer, unobserved local copy.
            if auto.may_replace(clip_sync::generation()){
                c.write_to_clipboard(ClipboardItem::new_string(text));
                if !auto.wrote(clip_sync::generation()){
                    self.stop_auto("无法确认系统剪贴板写入，已停止交换");
                } else {self.exchange.note="远端文字已同步到本机";}
                c.notify();return
            }
        }
        if !auto.due(){return}
        let Some(seq)=clip_sync::generation() else{
            self.stop_auto("系统剪贴板暂不可用，已停止交换"); c.notify();return
        };
        if !auto.changed(seq) || !clip_sync::can_read(){return}
        let Some(v)=c.read_from_clipboard().and_then(|item|item.text()).filter(|v|valid_clip(v)) else{return};
        if clip_sync::generation()!=Some(seq){return}
        if self.send(json!({"op":"clip_send","text":v})){
            self.exchange.note="新文字已提交发送";
        } else {self.stop_auto("远端不可用，已停止交换");}
        c.notify();
    }
    fn restore_cover(&self,id:&str) {
        if let Some(cache)=&self.cover_cache {
            if !self.covers.iter().any(|(key,_)|key==id) {cache.read(id);}
        }
    }
    fn put_cover(&mut self,id:String,image:Arc<RenderImage>,c:&mut Context<Self>) {
        if let Some(pos)=self.covers.iter().position(|(key,_)|key==&id) {
            if let Some((_,old))=self.covers.remove(pos) {c.drop_image(old,None);}
        }
        self.covers.push_front((id,image));
        if self.covers.len()>8 {
            if let Some((_,old))=self.covers.pop_back(){c.drop_image(old,None);}
        }
        c.notify();
    }
    fn receive_cover(&mut self,encoded:&str,c:&mut Context<Self>) {
        if self.cover_due.is_none() || self.view || !self.directory_target || self.return_page!=Page::Home
            || !self.peers.iter().any(|p|p.id==self.target) {return}
        if let Some((image,bytes))=wallpaper(encoded) {
            if let Some(cache)=&self.cover_cache {cache.save(&self.target,bytes);}
            self.put_cover(self.target.clone(),image,c);
        }
    }
    fn viewer_progress(&mut self, stage: ViewerStage) {
        let now = Instant::now();
        if self.frame_wait.as_mut().is_some_and(|wait| wait.advance(stage, now)) {
            self.notice = stage.pending().into();
        } else if self.frame_wait.is_none() && self.frame.is_none() && stage == ViewerStage::FirstFrame {
            self.frame_wait = Some(FrameWait::new(stage, now));
            self.notice = stage.pending().into();
        }
    }

    fn request_bitrate(&mut self, mbps: u32, dims: (u32, u32)) -> bool {
        if dims.0 == 0 || dims.1 == 0 { return false; }
        let value = dk_core::quality(mbps, dims.0, dims.1);
        if !self.send(json!({"op":"quality", "value":value})) { return false; }
        self.bitrate_request = Some((mbps, dims));
        true
    }
    fn set_frame_rate(&mut self, fps: u32) -> bool {
        if self.send(json!({"op":"fps","value":fps})) {
            self.fps = fps;
            return true;
        }
        false
    }
    fn tick(&mut self, c: &mut Context<Self>) -> u64 {
        #[cfg(windows)]
        self.handle_tray(c);
        #[cfg(windows)]
        self.frame_timer.set(self.page == Page::Viewer && self.fps > 60 && !self.interrupted
            && self.frame.is_some() && self.stats.drawing.recent_motion(Instant::now()));

        if self.page == Page::Settings && self.update_download.refresh_progress() { c.notify(); }
        while let Some((id,image))=self.cover_cache.as_ref().and_then(|cache|cache.next()) {
            // A newer frame or a directory change may have won the race with disk.
            if self.peers.iter().any(|p|p.id==id) && !self.covers.iter().any(|(key,_)|key==&id) {
                self.put_cover(id,image,c);
            }
        }
        let retry_login = self.pending_login.is_some() && matches!(self.page,Page::Home|Page::Overview|Page::Account);
        if (!self.auth.is_null() || retry_login) && !self.busy && Instant::now() >= self.directory_refresh.due {
            self.account("sync", c)
        }
        if self.host && Instant::now() >= self.poll {
            self.invite_tick(c);
            self.poll = Instant::now() + Duration::from_millis(if self.terminal_invite.is_some(){300}else{600});
            if let Some(mut list) = self
                .engine
                .as_ref()
                .and_then(|x| x.take(2))
                .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
            {
                list.retain(|v| v["disconnected"] != true);
                list.sort_by_key(|v| v["id"].as_i64());
                #[cfg(windows)]
                {
                    // The engine also checks the encrypted channel, account proof and ticket.
                    let trusted = !self.auth.is_null() && !self.directory_stale
                        && matches!(list.as_slice(), [peer] if self.peers.iter().any(|p| peer["peer_id"] == p.id));
                    if self.curtain.refresh(&list, trusted, |v|self.engine.is_some_and(|b|b.send(v))) { c.notify(); }
                }
                let feedback_changed = self.pause_requests.reconcile(&list, Instant::now());
                if feedback_changed || list != self.incoming {
                    let joined = list.iter().any(|next| !self.incoming.iter().any(|old| old["id"] == next["id"]));
                    self.incoming = list;
                    if joined { self.return_to_desktop(c); }
                    c.notify()
                }
            } else {
                #[cfg(windows)]
                if self.curtain.refresh(&[], false, |v|self.engine.is_some_and(|b|b.send(v))) { c.notify(); }
            }
        }
        self.files_tick(c);
        if let Some(delay) = self.terminal_tick(c) { return delay; }
        if let (Page::Viewer, Some(phase)) = (self.page, self.android_inbox) {
            return self.tick_android_inbox(phase, c);
        }
        if self.page != Page::Viewer {
            return if self.files.running(){5}else{120};
        }
        if self.interrupted { return 200; }
        if self.curtain_pending && self.frame.is_some() && self.remote_curtain.action().is_some() {
            self.curtain_pending = false;
            if self.viewer_account_tools() && !self.directory_stale && self.remote_curtain.idle() {
                let ok=self.send(json!({"op":"curtain_request","text":"request"}));
                self.remote_curtain.submitted("request",ok);
                c.notify();
            }
        }
        if self.remote_curtain.expire(Instant::now()) { c.notify(); }
        if self.stats.expire(Instant::now()) { c.notify(); }
        let Some(b) = self.engine else { return 200 };
        if let Some(raw) = b.take(1) {
            if let Ok(msg) = serde_json::from_slice::<Value>(&raw) {
                match msg["name"].as_str() {
                    Some("msgbox") => {
                        let k = msg["type"].as_str().unwrap_or_default();
                        let detail = msg["text"].as_str().unwrap_or_default();
                        if let Some(reason) = dk_core::interruption(k, detail) {
                            self.interrupt_viewer(reason.into(), c);
                            return 200;
                        }
                        self.release_inputs();
                        self.ask = k.contains("password") || k.contains("re-input");
                        if self.ask {
                            self.close_panels();
                            self.reset_editor(c);
                            self.fields[4].update(c,|f,c| { f.reset(); c.notify(); });
                            self.notice=if k.contains("re-input") {"远控密码不正确，请重试".into()}else{String::new()};
                        } else if k == "success" && detail == "Connected, waiting for image..." {
                            self.viewer_progress(ViewerStage::FirstFrame);
                        } else {
                            self.notice = format!("{}  {}", msg["title"].as_str().unwrap_or(""), detail);
                        }
                    }
                    Some("curtain") if self.viewer_account_tools() => {
                        self.remote_curtain.update(msg["state"].as_str().unwrap_or_default());
                    }
                    Some("input_permission") => {
                        let granted = !self.view && msg["allowed"] == true &&
                            self.send(json!({"op":"input_resume","revision":msg["revision"]}));
                        self.apply_input_grant(granted, c);
                    }
                    Some("clip_text") => self.exchange.received(msg["text"].as_str()),
                    Some("clip_off") => self.exchange=TextExchange{open:self.exchange.open,note:"远端已限制剪贴板或键鼠权限",..Default::default()},
                    Some("wallpaper") => {
                        if let Some(jpeg)=msg["jpeg"].as_str() {self.receive_cover(jpeg,c);}
                    }
                    Some("peer_info" | "sync_peer_info") => {
                        if msg["name"]=="peer_info" {
                            self.viewer_progress(ViewerStage::FirstFrame);
                            self.stats.peer_info(&msg);
                            self.remote_curtain.advertise(&msg);
                            let supports=msg["platform_additions"].as_str().and_then(|s|serde_json::from_str::<Value>(s).ok())
                                .is_some_and(|v|v["deskkite_wallpaper_preview"]==1);
                            if supports && self.directory_target && !self.view && self.return_page==Page::Home {
                                self.cover_due=Some(Instant::now());
                            }
                            let cross=Shortcuts::for_peer(cfg!(target_os="macos"),msg["platform"].as_str().unwrap_or(""));
                            let keyboard = KeyboardPeer::from_platform(msg["platform"].as_str().unwrap_or_default());
                            if self.cross_platform!=cross || self.keyboard_peer!=keyboard { self.release_inputs(); }
                            self.keyboard_peer=keyboard;
                            self.cross_platform=cross;
                        }
                        let displays: Vec<Value> =
                            serde_json::from_str(msg["displays"].as_str().unwrap_or("[]"))
                                .unwrap_or_default();
                        let selected = self.selected_display
                            .or_else(|| self.frame.as_ref().map(|_| self.index));
                        if selected.is_some_and(|i| dk_core::display_replaced(&self.displays, &displays, i)) {
                            self.retry_display = None;
                            self.interrupt_viewer("所选显示屏已断开或被替换，请重新连接".into(), c);
                            return 200;
                        }
                        if self.displays.get(self.index) != displays.get(self.index) {
                            self.reset_editor(c);
                            self.release_inputs();
                        }
                        self.displays = displays;
                        if msg["name"] == "peer_info" && self.selected_display.is_none() {
                            let current = msg["current_display"].as_str().and_then(|s| s.parse::<usize>().ok());
                            if !self.restore_selection(current) {
                                self.interrupt_viewer("无法恢复先前的显示屏，请重新连接".into(), c);
                                return 200;
                            }
                        }
                        self.ask = false;
                    }
                    Some("file_off") => self.files.disconnect(0),
                    Some("connection_ready") => {
                        self.viewer_progress(ViewerStage::Authenticating);
                        self.files.disconnect(0);
                        self.exchange=TextExchange::default();
                        self.interrupted = false;
                        self.remote_curtain=Default::default();
                        self.stats.connected(&msg, Instant::now());
                    }
                    Some("update_quality_status") if self.switching.is_none() && self.frame.is_some() => {
                        self.stats.sample(&msg,self.index,Instant::now());
                    }
                    _ => {}
                }
                c.notify()
            }
        }
        if self.frame.is_none() {
            // Complete first-frame and monitor-switch handshakes even while occluded.
            if self.read_video_frame(&b, c) { c.notify(); }
        } else if self.frame_demand.request(&b) {
            c.notify();
        }
        if self.ask {
            self.frame_wait = None;
        } else if let Some(message) = self.frame_wait.as_ref().and_then(|wait| wait.expired(Instant::now())) {
            self.interrupt_viewer(message.into(), c);
            return 200;
        }
        if let (Some(started), Some(target)) = (self.switching, self.selected_display) {
            if started.elapsed() > Duration::from_secs(12) {
                // A host can keep advertising a display that no longer produces frames.
                self.retry_display = None;
                let label = self.display_label(target);
                self.interrupt_viewer(format!("{label} 未在 12 秒内返回画面，请重试连接"), c);
                return 60;
            }
        }
        self.sync_clipboard(c);
        if self.frame.is_some() && self.cover_due.is_some_and(|t| Instant::now()>=t) {
            self.cover_due = if self.peers.iter().any(|p|p.id==self.target) && self.send(json!({"op":"wallpaper"})) {
                Some(Instant::now()+Duration::from_secs(30))
            } else { None };
        }
        if self.frame.is_some() { self.frame_demand.poll_interval_ms(Instant::now()) } else { 12 }
    }
    fn read_video_frame(&mut self, bridge: &Bridge, c: &mut Context<Self>) -> bool {
        #[cfg(all(windows, feature="windows-bgra"))]
        if let Some((meta, texture)) = self.video_device.texture(bridge) {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(usize::MAX / 2);
            let id = gpui::ImageId(NEXT.fetch_add(1, Ordering::Relaxed));
            return self.receive_video(meta, VideoImage::DirectX(texture, id), c);
        }
        #[cfg(all(target_os="macos", feature="metal-video"))]
        if let Some((meta, surface)) = bridge.surface() {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(usize::MAX / 2);
            let id = gpui::ImageId(NEXT.fetch_add(1, Ordering::Relaxed));
            return self.receive_video(meta, VideoImage::Surface(surface, id), c);
        }
        #[cfg(all(windows, feature="windows-bgra"))]
        if let Some((meta, image)) = bridge.packed_picture() {
            return self.receive_video(meta, VideoImage::Pixels(Arc::new(image)), c);
        }
        if let Some((meta, pixels)) = bridge.picture() {
            return self.receive_picture(meta, pixels, c);
        }
        false
    }
    fn receive_picture(&mut self, meta: [u32;3], pixels: Vec<u8>, c: &mut Context<Self>) -> bool {
        let Some(picture) = image::RgbaImage::from_raw(meta[0], meta[1], pixels) else { return false };
        self.receive_video(meta, VideoImage::Pixels(Arc::new(RenderImage::new([image::Frame::new(picture)]))), c)
    }
    fn receive_video(&mut self, [w,h,index]: [u32;3], image: VideoImage, c: &mut Context<Self>) -> bool {
        let index = index as usize;
        match self.selected_display {
            Some(selected) if selected != index => return false,
            None if self.retry_display.is_some() => return false,
            _ => self.retry_display = None,
        }
        self.switching = None;
        let switched = self.switch_frame.take().is_some();
        if let Some((mbps, previous_size)) = self.bitrate_request {
            if (self.index != index || previous_size != (w, h)) && !self.request_bitrate(mbps, (w, h)) {
                self.bitrate_request = None;
            }
        }
        if self.index != index || self.dims != (w, h) {
            self.stats.reset_samples();
            self.release_inputs();
            self.reset_editor(c);
        }
        self.index = index;
        if self.frame.is_none() {
            self.notice.clear();
            self.ask = false;
            if !switched && self.return_page == Page::Home && self.directory_target {
                self.select_home(self.target.clone());
            }
        }
        self.frame_wait = None;
        self.frame = Some(Arc::new(image));
        self.dims = (w, h);
        true
    }
    fn show_peer(&mut self, id: &str, c: &mut Context<Self>) {
        if !self.peers.iter().any(|peer| peer.id == id) { return; }
        self.notice.clear();
        self.select_home(id.to_owned());
        self.page = Page::Home;
        self.fields[3].update(c, |field, _| field.reset());
        c.notify();
    }

    fn select_home(&mut self, id: String) {
        self.restore_cover(&id);
        self.last = id;
        if !self.temporary_session && std::fs::write(self.root.join("last"), &self.last).is_err() {
            self.notice = "本次已选择设备，但无法保存选择".into();
        }
    }
    fn connect_android_inbox(&mut self, c: &mut Context<Self>) {
        let Some(peer) = dk_core::select(&self.peers, &self.last) else { return };
        if self.page != Page::Home || self.auth.is_null() || self.directory_stale || !accepts_files(&peer) {
            self.notice = "请刷新设备，并在手机上开启接收文件".into();
            return;
        }
        if self.files.running() {
            self.notice = "请先完成或取消当前文件传输".into();
            return;
        }
        if !self.send(json!({"op":"connect","text":peer.id,"send_to_inbox":true})) {
            self.notice = "无法发起文件传输，请检查两端的 DeskKite 版本并刷新设备".into();
            return;
        }
        self.android_inbox = Some(InboxPhase::Connecting(Instant::now()));
        self.target = peer.id;
        self.return_page = self.page;
        self.page = Page::Viewer;
        self.directory_target = true;
        self.remote_input = false;
        self.view = true;
        self.confirm = false;
        self.interrupted = false;
        self.files.open = false;
        self.notice = "正在连接手机…".into();
        c.notify();
    }

    fn tick_android_inbox(&mut self, phase: InboxPhase, c: &mut Context<Self>) -> u64 {
        let mut failure = None;
        if let Some(event) = self.engine.and_then(|b| b.take(1))
            .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok()) {
            match event["name"].as_str() {
                Some("inbox_ready") if matches!(phase, InboxPhase::Connecting(_)) => {
                    self.android_inbox = Some(InboxPhase::Ready);
                    self.show_files(0);
                    self.notice.clear();
                    c.notify();
                    return 5;
                }
                Some("msgbox") => {
                    let kind = event["type"].as_str().unwrap_or("");
                    let detail = event["text"].as_str().unwrap_or("");
                    failure = dk_core::interruption(kind, detail).or_else(||
                        (kind != "success").then_some("手机未接受文件连接，请确认对方已开启接收文件"));
                }
                _ => {}
            }
        }
        if matches!(phase, InboxPhase::Connecting(start) if start.elapsed() >= Duration::from_secs(30)) {
            failure = Some("连接手机超时，请刷新设备后重试");
        }
        if let Some(reason) = failure {
            let file_note = self.files.interruption_note(0);
            self.leave_viewer(c);
            self.notice = file_note.unwrap_or(reason).into();
            c.notify();
        }
        if self.files.running() { 5 } else { 30 }
    }

    fn connect(&mut self, view: bool, w: &mut Window, c: &mut Context<Self>) {
        if self.busy && self.auth.is_null() {
            self.notice = "正在核对登录状态，请稍后再试".into();
            return;
        }
        let input = self.field(3, c);
        let (id, directory) = match resolve_target(self.page, &input, &self.last, &self.id.id, &self.peers) {
            Ok((id, directory)) => (id.to_owned(), directory),
            Err(message) => { self.notice = message.into(); return; }
        };
        if directory && self.directory_stale {
            self.notice = "请先刷新设备，确认对方当前可接收连接".into();
            return;
        }
        self.directory_target = directory;
        self.return_page = self.page;
        self.retry_pending = None;
        w.focus(&self.focus);
        self.start_viewer(id, view, ViewerRoute::Automatic);
        if self.page == Page::Viewer { self.open_remote_window(w,c); }
    }
    fn interrupt_viewer(&mut self, reason: String, c: &mut Context<Self>) {
        let file_note = self.files.interruption_note(0);
        if self.frame.is_some() && self.selected_display == Some(self.index) {
            self.retry_display = Some((std::mem::take(&mut self.displays), self.index));
        }
        self.close(c);
        self.page = Page::Viewer;
        self.interrupted = true;
        self.frame_wait = None;
        self.switching = None;
        self.menu = false;
        self.stats = link_stats::LinkStats::default();
        self.cross_platform = false;
        self.keyboard_peer = KeyboardPeer::Other;
        self.displays.clear();
        self.dims = (0,0);
        self.notice = reason;
        self.interrupted_file_note = file_note;
        c.notify();
    }
    fn retry_viewer(&mut self, route: ViewerRoute, w: &mut Window, c: &mut Context<Self>) {
        if !self.interrupted || self.page != Page::Viewer || self.retry_pending.is_some() { return; }
        w.focus(&self.focus);
        if self.directory_target {
            self.retry_pending = Some(route);
            self.notice = "正在刷新设备状态…".into();
            // An in-flight directory refresh will consume the pending route.
            self.account("sync", c);
        } else {
            self.start_viewer(self.target.clone(), self.view, route);
        }
    }
    fn start_viewer(&mut self, id: String, view: bool, route: ViewerRoute) {
        if self.files.running(){self.notice="请先完成或取消当前文件传输".into();return}
        self.files.open=false;
        if !self.interrupted || self.target != id { self.retry_display = None; }
        let view = view || self.peers.iter().find(|peer| peer.id == id).is_some_and(view_only);
        let cover = self.return_page==Page::Home && self.directory_target && !view;
        self.cover_due=None;
        #[cfg(all(windows, feature="windows-bgra"))]
        self.video_device.begin_session(self.engine.as_ref());
        let started = Instant::now();
        if !self.send(route.request(&id, view, cover)) {
            self.notice = "远控核心不可用，请检查安装文件".into();
            return;
        }
        self.close_panels();
        self.bitrate_request = None;
        self.fps = 0;
        self.frame_wait = Some(FrameWait::new(ViewerStage::Connecting, Instant::now()));
        self.target = id;
        self.curtain_default = cover && self.privacy_path().is_some_and(|p| p.is_dir());
        self.curtain_pending = self.curtain_default;
        self.curtain_save_error = false;
        self.page = Page::Viewer;
        self.view = view;
        self.remote_input = true;
        self.notice = ViewerStage::Connecting.pending().into();
        self.ask = false;
        self.confirm = false;
        self.stats = link_stats::LinkStats::connecting(route, started);
        self.cross_platform = false;
        self.keyboard_peer = KeyboardPeer::Other;
        self.displays.clear();
        self.index = 0;
        self.selected_display = None;
        self.switching = None;
        self.interrupted = false;
        self.interrupted_file_note = None;
        self.dims = (0, 0);
    }
    fn open_ime(&mut self, window: &mut Window, c: &mut Context<Self>) {
        if !self.editor || !self.input_ready() { return; }
        let field = input::field("使用本机输入法，选词后发送", false, c);
        field.update(c, |f, _| f.continuous = true);
        c.subscribe(&field, |desk, source, edit: &input::RemoteTextEdit, cx| {
            if desk.ime_field.as_ref() != Some(&source) || !desk.editor || !desk.input_ready() { return; }
            let result = match edit {
                input::RemoteTextEdit::Commit(text) => text_command(true, text).and_then(|msg| {
                    desk.send(msg).then_some(()).ok_or("文字发送失败，请重新输入")
                }),
                input::RemoteTextEdit::DeleteKey(key) => {
                    let press = |down| json!({"op":"key", "text":key, "down":down});
                    (desk.send(press(true)) && desk.send(press(false))).then_some(()).ok_or("删除键发送失败")
                }
            };
            desk.draft_error = result.err().unwrap_or("");
            cx.notify();
        }).detach();
        self.draft_error = "";
        window.focus(&field.read(c).focus_handle(c));
        self.ime_field = Some(field);
        c.notify();
    }

    fn reset_editor(&mut self, c: &mut Context<Self>) {
        self.ime_field = None;
        self.editor = false;
        self.draft_error = "";
        self.fields[5].update(c, |f, cx| { f.reset(); cx.notify(); });
    }
    fn close(&mut self, c: &mut Context<Self>) {
        self.remote_curtain=Default::default();
        self.android_inbox = None;
        self.interrupted_file_note = None;
        self.files.disconnect(0);
        self.close_panels();
        self.stats = link_stats::LinkStats::default();
        self.exchange=TextExchange::default();
        self.reset_editor(c);
        self.release_inputs();
        self.send(json!({"op":"close"}));
        self.frame_demand = Default::default();
        self.frame = None;
        self.switch_frame = None;
        self.switching = None;
        self.page = self.return_page;
        self.retry_pending = None;
        self.notice.clear();
        self.confirm = false;
        self.ask = false;
        self.fields[4].update(c, |f, _| f.reset());
    }
    fn leave_viewer(&mut self, c: &mut Context<Self>) {
        if let Some(remote) = self.remote_window.take() {
            #[cfg(target_os="macos")]
            self.sync_mac_menus();
            self.fullscreen_from_session = false;
            self.fullscreen_requested = None;
            c.defer(move |cx| { let _ = remote.update(cx, |_,w,_| w.remove_window()); });
        }
        c.notify();
        self.close(c);
        self.interrupted = false;
        self.retry_display = None;
        self.target.clear();
        self.directory_target = false;
        self.fields[3].update(c, |f, cx| { f.reset(); cx.notify(); });
    }
    fn apply_input_grant(&mut self, granted: bool, c: &mut Context<Self>) {
        self.curtain_pending=false;
        self.remote_curtain.reset();
        self.remote_input = granted;
        self.held = HeldInputs::default();
        self.drag_modifiers = DragModifiers::default();
        self.wheel = Wheel::default();
        self.reset_editor(c);
        if !granted {
            self.exchange = TextExchange::default();
            self.files.disconnect(0);
            self.direct_panel=false;
        }
    }

    fn viewer_account_tools(&self) -> bool {
        self.page == Page::Viewer && self.directory_target && self.return_page == Page::Home
            && self.remote_input && !self.view && !self.interrupted
    }

    fn accepts_input(&self) -> bool {
        !self.editor && self.input_ready()
    }
    fn input_ready(&self) -> bool {
        self.page == Page::Viewer && !self.exit_prompt && !self.view && self.remote_input && !self.menu && !self.stats.open && !self.confirm && !self.ask && !self.interrupted
            && self.frame.is_some() && self.switching.is_none()
            && self.input_display_ready()
    }
    fn input_display_ready(&self)->bool{
        self.displays.get(self.index).is_some_and(|d|
            d["x"].as_i64().is_some() && d["y"].as_i64().is_some())
    }
    fn release_inputs(&mut self) {
        self.wheel = Wheel::default();
        let engine = self.engine;
        self.held.clear(|msg| { if let Some(b) = engine { b.send(msg); } });
        self.drag_modifiers.update(Modifiers::default(), |msg| engine.is_some_and(|b| b.send(msg)));

    }
    fn save_shortcuts(&mut self, next: Shortcuts) {
        match std::fs::write(self.root.join("shortcuts.json"),json!(next.0).to_string()) {
            Ok(()) => {self.shortcuts=next; self.notice.clear();}
            Err(_) => self.notice="未能保存按键映射，仍使用原设置".into(),
        }
    }
    fn key(&mut self, k: &Keystroke, down: bool, repeat: bool, caps: bool) {
        if !self.accepts_input() {
            return;
        }
        let m = k.modifiers;
        let Some(key) = remote_key(&k.key) else { return };
        let Some(engine) = self.engine else { return };
        let (key,m)=if self.cross_platform {
            self.shortcuts.translate(cfg!(target_os="macos"),key,m)
        } else { (key,m) };
        let command_chord=cfg!(target_os="macos") && k.modifiers.platform;
        let key = HeldKey::from_stroke(k, key, m, self.keyboard_peer, caps);
        self.held.key_event(key, down, repeat, command_chord, |message| engine.send(message));
    }
    fn pointer(&self, pos: Point<Pixels>, w: &Window) -> Option<(i32,i32)> {
        if !self.accepts_input() { return None; }
        let (pos, area) = session_window::video_position(pos, w.viewport_size())?;
        remote_point(pos, area, self.dims, self.displays.get(self.index)?)
    }
    fn pointer_modifiers(&self, local: Modifiers) -> Modifiers {
        if self.cross_platform {
            self.shortcuts.modifiers(cfg!(target_os = "macos"), local)
        } else {
            local
        }
    }
    fn move_remote(&self, (x, y): (i32,i32), modifiers: Modifiers) -> bool {
        self.send(mouse_message(json!({"type":"move","x":x.to_string(),"y":y.to_string()}), modifiers))
    }
    fn scroll(&mut self, e: &ScrollWheelEvent, w: &Window) {
        let Some(pos) = self.pointer(e.position, w) else {
            self.wheel = Wheel::default();
            return;
        };
        let (x,y) = self.wheel.push(e.delta, e.touch_phase, pos, Instant::now());
        let modifiers = self.pointer_modifiers(e.modifiers);
        if (x,y) != (0,0) && self.move_remote(pos, modifiers) {
            self.send(mouse_message(json!({"type":"wheel","x":x.to_string(),"y":y.to_string()}), modifiers));
        }
    }
    fn mouse(&mut self, pos: Point<Pixels>, w: &Window, local: Modifiers, kind: &str, btn: &'static str) {
        if !self.accepts_input() { return; }
        if kind == "up" && !self.held.0.contains(&Press::Button(btn)) { return; }
        let modifiers = self.pointer_modifiers(local);
        let pointer = self.pointer(pos, w);
        let mapped_drag = cfg!(target_os = "macos") && self.cross_platform;
        let engine = self.engine;
        let left_held = self.held.0.contains(&Press::Button("left"));
        if mapped_drag && (left_held || (pointer.is_some() && kind == "down" && btn == "left")) {
            self.drag_modifiers.update(modifiers, |msg| engine.is_some_and(|b| b.send(msg)));
        }
        let moved = pointer.is_some_and(|p| self.move_remote(p, modifiers));
        // Even outside the picture we must release a drag that began inside.
        if !moved || kind != "move" { self.wheel = Wheel::default(); }
        if !moved && kind != "up" {
            if mapped_drag && !left_held {
                self.drag_modifiers.update(Modifiers::default(), |msg| engine.is_some_and(|b| b.send(msg)));
            }
            return;
        }
        if kind != "move" {
            let Some(engine) = self.engine else { return };
            self.held.dispatch(Press::Button(btn), kind == "down", false, |_| {
                engine.send(mouse_message(json!({"type":kind,"buttons":btn}), modifiers))
            });
            if mapped_drag && btn == "left" && !self.held.0.contains(&Press::Button("left")) {
                self.drag_modifiers.update(Modifiers::default(), |msg| engine.send(msg));
            }
            // AppKit can deliver a completed navigation swipe as a down event alone.
            if cfg!(target_os = "macos") && kind == "down" && matches!(btn, "back" | "forward") {
                self.held.dispatch(Press::Button(btn), false, false, |_| {
                    engine.send(mouse_message(json!({"type":"up","buttons":btn}), modifiers))
                });
            }
        }
    }
    fn display_label(&self, i: usize) -> String {
        match self.displays.get(i).and_then(|display| display["name"].as_str()).map(str::trim).filter(|name| !name.is_empty()) {
            Some(model) => format!("显示屏 {}（{}）", i + 1, model),
            None => format!("显示屏 {}", i + 1),
        }
    }
    fn restore_selection(&mut self, current: Option<usize>) -> bool {
        let Some((previous, i)) = self.retry_display.as_ref() else { return true };
        let Some(target) = dk_core::restore_display(previous, *i, &self.displays) else {
            self.retry_display = None;
            return true;
        };
        // Preserve the confirmed source across transport failures until its
        // first frame arrives. The next inventory may put it at a new index.
        if current != Some(target) && !self.send(json!({"op":"display","index":target})) {
            return false;
        }
        self.selected_display = Some(target);
        self.switching = Some(Instant::now());
        self.notice = format!("正在恢复{}…", self.display_label(target));
        true
    }
    fn choose_display(&mut self, i: usize, w: &mut Window) {
        if self.page != Page::Viewer || self.editor || self.index == i || i >= self.displays.len()
            || self.switching.is_some() || self.interrupted || self.frame.is_none()
            || self.ask || self.confirm || self.exit_prompt { return; }
        self.release_inputs();
        if self.send(json!({"op":"display","index":i})) {
            self.selected_display = Some(i);
            self.switching = Some(Instant::now());
            self.close_panels();
            self.stats.reset_samples();
            self.frame_demand = Default::default();
            self.switch_frame = self.frame.take();
            self.notice = format!("正在切换到{}…", self.display_label(i));
            w.focus(&self.focus);
        }
    }
    fn session_overlay(&self, panel: impl IntoElement) -> Div {
        let mut stack = div().relative().size_full().bg(rgb(VIDEO_BACKGROUND));
        if let Some(frame) = &self.frame {
            stack = stack.child(self.stats.drawing.video(frame.clone()));
        }
        stack.child(div().absolute().inset_0().p_3().pt(px(8.)).flex().flex_col().items_end().child(panel))
    }

    fn viewer(&mut self, w: &mut Window, c: &mut Context<Self>, palette: Palette) -> Div {
        if let Some(phase) = self.android_inbox {
            let name = self.peers.iter().find(|p| p.id == self.target)
                .map(|p| p.name.as_str()).filter(|s| !s.is_empty()).unwrap_or(&self.target);
            let mut page = div().size_full().flex().flex_col().bg(rgb(palette.paper))
                .text_color(rgb(palette.ink)).track_focus(&self.focus)
                .child(div().w_full().flex().items_center().justify_between().px_5().py_3()
                    .border_b_1().border_color(rgb(palette.line))
                    .child(format!("发送文件到 {}", name))
                    .child(button("返回设备", false, |s, _, c| {
                        if s.files.running() { s.confirm = true; } else { s.leave_viewer(c); }
                    }, c)));
            let mut body = div().flex_1().flex().flex_col().items_center().justify_center().gap_3();
            if self.confirm {
                body = body.child("断开连接并取消当前传输？")
                    .child(button("继续传输", true, |s, _, _| s.confirm = false, c))
                    .child(button("断开连接", false, |s, _, c| s.leave_viewer(c), c));
            } else {
                body = match phase {
                    InboxPhase::Connecting(_) => body.child(self.notice.clone()),
                    InboxPhase::Ready => body.child(self.files_panel(c, true, palette)),
                };
            }
            page = page.child(body);
            return page;
        }
        let bar=self.viewer_bar(w,c);
        if self.ask && !self.confirm && !self.fields[4].read(c).focus_handle(c).is_focused(w){
            w.focus(&self.fields[4].read(c).focus_handle(c));
        }
        let mut canvas = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(rgb(palette.paper));
        if self.interrupted {
            canvas=canvas.child(icon("disconnect",36.,palette.warning))
                .child(heading(self.notice.clone()).max_w(px(580.)).text_center().text_size(px(20.)))
                .child(caption(format!("设备  {}",self.viewer_name()),palette).max_w(px(530.)));
            if let Some(note) = self.interrupted_file_note {
                canvas = canvas.child(div().text_sm().text_color(rgb(palette.muted)).child(note));
            }
            canvas = canvas.child(
                div().flex().gap_3()
                    .child(button(if self.return_page == Page::Assist {"返回协助"} else {"返回设备"},
                        false, |s, _, c| s.leave_viewer(c), c))
                    .child(button(if self.retry_pending.is_some() { "正在核对设备…" } else { "重试" }, true,
                        |s, w, c| s.retry_viewer(ViewerRoute::Automatic, w, c), c))
                    .when(self.retry_pending.is_none(), |row| row.child(button("用中转重试", false,
                        |s, w, c| s.retry_viewer(ViewerRoute::RelayOnce, w, c), c)))
            ).child(div().text_sm().text_color(rgb(palette.muted))
                .child("直连不稳定时可用中转，仅本次生效，会消耗服务器流量。")
            );
        } else if self.editor && self.ime_field.is_none() {
            let field = self.fields[5].read(c);
            let draft = field.content.to_string();
            let error = field.paste_error.unwrap_or(self.draft_error);
            let draft_empty = draft.is_empty();
            let valid = error.is_empty() && !draft_empty && self.input_ready();
            let editor = div().w(px(530.)).max_w_full().bg(rgb(palette.paper)).rounded_xl().shadow_lg().p_5()
                .flex().flex_col().gap_3()
                .child(row().gap_2().child(icon("keyboard",20.,palette.accent)).child(div().flex_1().font_weight(FontWeight::SEMIBOLD).text_size(px(18.)).child("发送文字"))
                    .child(div().text_size(px(12.)).text_color(rgb(palette.muted)).child(format!("{} / 4096 字节", draft.len()))))
                .child(self.fields[5].clone())
                .child(div().id("draft-preview").h(px(82.)).overflow_y_scroll().bg(rgb(palette.side))
                    .p_2().rounded_md().text_size(px(14.)).child(if draft.is_empty() {
                        "请先在远端选中输入框，再在这里预览文字。".to_owned()
                    } else { draft }))
                .child(div().text_size(px(12.)).text_color(rgb(if error.is_empty(){palette.muted}else{palette.warning}))
                    .child(if error.is_empty() { "仅发送纯文本，粘贴时换行和制表符将转为空格。" } else { error }))
                .child(div().flex().items_center().gap_2()
                    .when(draft_empty, |row| row.child(button("连续输入", false, |s,w,c| s.open_ime(w,c), c)))
                    .child(button("粘贴本机文字", false, |s,w,c| {
                        if !s.editor || !s.input_ready() { return; }
                        s.fields[5].update(c, |f,cx| f.paste_plain(w,cx));
                        w.focus(&s.fields[5].read(c).focus_handle(c));
                    },c))
                    .child(button("清空", false, |s,w,c| {
                        s.fields[5].update(c, |f,cx| { f.reset(); cx.notify(); });
                        w.focus(&s.fields[5].read(c).focus_handle(c));
                    },c))
                    .child(div().flex_1())
                    .child(button("取消", false, |s,w,c| { s.reset_editor(c); w.focus(&s.focus); },c))
                    .child(button("发送", valid, |s,w,c| {
                        if s.fields[5].read(c).paste_error.is_some() { return; }
                        match text_command(s.editor && s.input_ready(), &s.field(5,c)) {
                            Err(msg) => s.draft_error = msg,
                            Ok(msg) => if s.send(msg) {
                                s.reset_editor(c);
                                w.focus(&s.focus);
                            } else { s.draft_error = "发送失败，请重试"; }
                        }
                    },c)));
            canvas=canvas.child(self.modal_on_video(editor));
        } else if self.menu && self.files.open && !self.confirm && self.viewer_account_tools() {
            canvas=canvas.child(self.session_overlay(self.files_panel(c, true, palette)));
        } else if self.menu && self.exchange.open && !self.confirm && self.viewer_account_tools() {
            let active=self.exchange.enabled;
            let clipboard = div().w(px(480.)).max_w_full().bg(rgb(palette.side)).rounded_xl().p_5()
                .flex().flex_col().gap_3()
                .child(div().flex().items_center().justify_between().child("文字剪贴板")
                    .child(button(if active {"关闭交换"} else {"本次连接开启"},!active,|s,_,_|{
                        let on=!s.exchange.enabled;
                        let ok=s.send(json!({"op":"clip_enable","enabled":on}));
                        s.exchange=TextExchange{open:true,enabled:ok && on,incoming:None,auto:None,
                            note:if !ok {"操作失败，请核对远端权限和加密状态"} else if on {"等待远端复制文字"} else {"已关闭并清空收到的文字"}};
                    },c)))
                .child(div().text_size(px(13.)).text_color(rgb(palette.muted))
                    .child("开启后可交换 64 KiB 以内的纯文字。发送会覆盖远端剪贴板，复制到本机会覆盖本机剪贴板。"))
                .when(active,|d|d.child(div().text_size(px(13.)).text_color(rgb(palette.muted))
                    .child("自动同步将双向覆盖新复制的文字。窗口失焦后停止交换。请勿复制密码。"))
                    .child(button(if self.exchange.auto.is_some() {"改为手动交换"} else {"开启前台自动同步"},self.exchange.auto.is_some(),|s,w,_|{
                        if !s.exchange.enabled || !w.is_window_active(){return}
                        if s.exchange.auto.take().is_some(){s.exchange.note="已改为手动交换";return}
                        let Some(seq)=clip_sync::generation() else{s.exchange.note="无法获取剪贴板状态";return};
                        if !s.send(json!({"op":"clip_enable","enabled":true})){s.exchange.note="远端未允许同步";return}
                        s.exchange.incoming=None;
                        s.exchange.auto=Some(clip_sync::AutoClip::start(seq));
                        s.exchange.note="正在同步新复制的文字";
                    },c)))
                .when(active && self.exchange.auto.is_none(),|d|d.child(div().flex().gap_2()
                    .child(button("发送本机剪贴板",false,|s,_,c|{
                        if !s.exchange.enabled{return}
                        let value=c.read_from_clipboard().and_then(|v|v.text());
                        s.exchange.note=match value.filter(|v|valid_clip(v)) {
                            Some(v)=>if s.send(json!({"op":"clip_send","text":v})) {"文字已提交发送"} else {"发送失败，请检查远端权限"},
                            None=>"本机剪贴板无有效文字或超过 64 KiB",
                        }
                    },c))
                    .when(self.exchange.incoming.is_some(),|row|row.child(button("复制到本机",true,|s,_,c|{
                        if s.exchange.enabled {
                            if let Some(v)=s.exchange.incoming.take(){
                                c.write_to_clipboard(ClipboardItem::new_string(v));
                                s.exchange.note="已复制到本机";
                            }
                        }
                    },c)))))
                .when(!self.exchange.note.is_empty(),|d|d.child(caption(self.exchange.note,palette)))
                .child(button(if self.direct_panel {"返回桌面"} else {"返回控制中心"},false,|s,_,_|s.back_from_tool(),c));
            canvas = canvas.child(self.session_overlay(div().id("viewer-clipboard").max_h_full().max_w_full().overflow_y_scroll().child(clipboard)));
        } else if self.stats.open && !self.confirm {
            let width = px(454.);
            let left = (self.signal_center.get() - width / 2.).max(px(10.))
                .min((w.viewport_size().width - width - px(10.)).max(px(10.)));
            let panel = self.stats.panel(self.index, self.dims, false, c, palette);
            let mut stack=div().relative().size_full().bg(rgb(VIDEO_BACKGROUND));
            if let Some(frame)=&self.frame {stack=stack.child(self.stats.drawing.video(frame.clone()));}
            canvas=canvas.child(stack.child(div().absolute().inset_0().occlude()
                .on_mouse_down(MouseButton::Left,c.listener(|s,_,_,c| {s.stats.open=false;c.stop_propagation();c.notify();})))
                .child(div().absolute().top(px(7.)).bottom(px(10.)).left(left).w(width).max_w_full()
                    .flex().flex_col().child(panel)));
        } else if self.menu && !self.confirm {
            canvas=canvas.child(self.session_overlay(self.controls_panel(c,palette,w.is_fullscreen(),w.viewport_size().height<px(575.))));
        } else if self.confirm {
            canvas=canvas.child(self.confirm_disconnect(palette,c));
        } else if self.ask {
            canvas=canvas.bg(rgb(palette.side)).child(self.password_dialog(palette,c));
        } else if let Some(still) = &self.switch_frame {
            // No mouse/scroll handlers on a frozen frame.
            canvas = canvas.bg(rgb(VIDEO_BACKGROUND))
                .child(self.stats.drawing.video(still.clone()));
        } else if let Some(f) = &self.frame {
            canvas = canvas.bg(rgb(VIDEO_BACKGROUND)).child(self.stats.drawing.video(f.clone()))
                .on_scroll_wheel(c.listener(|s, e: &ScrollWheelEvent, w, _| s.scroll(e, w)))
                .on_mouse_move(c.listener(|s, e: &MouseMoveEvent, w, _| s.mouse(e.position,w,e.modifiers,"move","")));
            for (b, k) in [
                (MouseButton::Left, "left"),
                (MouseButton::Right, "right"),
                (MouseButton::Middle, "wheel"),
                (MouseButton::Navigate(NavigationDirection::Back), "back"),
                (MouseButton::Navigate(NavigationDirection::Forward), "forward"),
            ] {
                canvas = canvas
                    .on_mouse_down(
                        b,
                        c.listener(move |s, e: &MouseDownEvent, w, _| {
                            s.mouse(e.position, w, e.modifiers, "down", k)
                        }),
                    )
                    .on_mouse_up(
                        b,
                        c.listener(move |s, e: &MouseUpEvent, w, _| {
                            s.mouse(e.position, w, e.modifiers, "up", k)
                        }),
                    )
                    .on_mouse_up_out(
                        b,
                        c.listener(move |s, e: &MouseUpEvent, w, _| {
                            s.mouse(e.position, w, e.modifiers, "up", k)
                        }),
                    );
            }
        } else {
            canvas=canvas.child(icon("monitor",38.,palette.accent))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(18.)).max_w(px(530.)).truncate().child(self.viewer_name()))
                .child(caption(&self.notice,palette).max_w(px(560.)))
                .child(button("取消连接",false,|s,_,c|s.leave_viewer(c),c));
        }
        if let Some(field) = &self.ime_field {
            if self.editor && self.input_ready() {
                let mut strip = div().w(px(460.)).max_w_full().flex().flex_col().gap_1()
                    .rounded_lg().border_1().border_color(rgb(palette.line)).bg(rgb(palette.paper)).p_2()
                    .child(div().flex().items_center().gap_2()
                        .child(div().min_w_0().flex_1().child(field.clone()))
                        .child(button("完成", false, |s,w,c| { s.reset_editor(c); w.focus(&s.focus); }, c)));
                if !self.draft_error.is_empty() {
                    strip = strip.child(div().text_sm().text_color(rgb(palette.warning)).child(self.draft_error));
                }
                canvas = canvas.relative().child(div().absolute().bottom_0().left_0().right_0()
                    .p_2().flex().justify_center().child(strip));
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_color(rgb(palette.ink))
            .track_focus(&self.focus)
            .on_key_down(c.listener(|s, e: &KeyDownEvent, w, c| {
                if s.confirm && e.keystroke.key == "escape" {
                    s.confirm=false;
                    if s.ask {w.focus(&s.fields[4].read(c).focus_handle(c));} else {w.focus(&s.focus);}
                    c.stop_propagation();
                    c.notify();
                }else if s.ask && !s.confirm && matches!(e.keystroke.key.as_str(),"enter"|"return") && !e.is_held {
                    if !s.fields[4].read(c).composing(){
                        s.verify_remote(w,c);c.stop_propagation();c.notify();
                    }
                }else if s.editor && e.keystroke.key == "escape" {
                    s.reset_editor(c);
                    w.focus(&s.focus);
                    c.notify();
                } else { s.key(&e.keystroke, true, e.is_held, w.capslock().on); }
            }))
            .on_key_up(c.listener(|s, e: &KeyUpEvent, w, c| {
                if (s.menu || s.stats.open) && !s.confirm && e.keystroke.key == "escape" {
                    if s.stats.open || s.exchange.open || s.files.open {
                        s.back_from_tool();
                    } else {
                        s.menu = false;
                    }
                    w.focus(&s.focus);
                    c.notify();
                } else { s.key(&e.keystroke, false, false, w.capslock().on); }
            }))
            .on_modifiers_changed(c.listener(|s, e: &ModifiersChangedEvent, _, _| {
                if cfg!(target_os = "macos") && s.cross_platform && s.accepts_input()
                    && s.held.0.contains(&Press::Button("left")) {
                    let modifiers = s.pointer_modifiers(e.modifiers);
                    let engine = s.engine;
                    s.drag_modifiers.update(modifiers, |msg| engine.is_some_and(|b| b.send(msg)));
                }
            }))
            .relative()
            .child(bar)
            .child(canvas)
            .when(!self.incoming.is_empty(), |d| {
                d.child(div().absolute().bottom_0().right_0().w(px(640.)).max_w_full().p_2().child(self.inbound(palette,c)))
            })
    }
}
impl Render for Desk {
    fn render(&mut self, w: &mut Window, c: &mut Context<Self>) -> impl IntoElement {
        let remote = w.window_handle().downcast::<session_window::RemoteWindow>().is_some();
        if remote && self.remote_window != Some(w.window_handle()) { return div(); }
        if !remote && self.remote_window.is_some() {
            return self.session_home(w,c);
        }
        if let Some(invite)=&self.terminal_invite { return invite.render(self,c); }
        if let Some(panel) = &mut self.terminal { return panel.render(w, c); }
        #[cfg(all(windows, feature="windows-bgra"))]
        self.video_device.update(self.engine.as_ref(), w.video_device());
        if self.page == Page::Viewer && !self.interrupted {
            if self.frame_demand.take_request() {
                if let Some(b) = self.engine {
                    if self.read_video_frame(&b, c) {
                        #[cfg(all(windows, feature = "windows-bgra"))]
                        if matches!(self.frame.as_deref(), Some(VideoImage::DirectX(..)))
                            && self.frame_demand.schedule_after_texture(self.fps)
                        {
                            w.request_animation_frame();
                        }
                    }
                }
            }
        }
        self.frame_cache.update_scene(self.frame.as_ref().or(self.switch_frame.as_ref()).and_then(|image| image.pixels()), c);
        let palette = Palette::resolve(self.theme, w.appearance());
        if self.page == Page::Viewer {
            return self.viewer(w, c, palette);
        }
        self.restore_workspace_window(w);
        let base = self.workspace(w,c,palette);
        self.check_device_actions();
        if let Some(shown)=self.rename.as_ref() {
            return base.relative()
                .on_key_down(c.listener(|s,e:&KeyDownEvent,w,c|{
                    if s.fields[6].read(c).composing() { return; }
                    match e.keystroke.key.as_str() {
                        "escape" => s.rename=None,
                        "enter" if !s.busy => s.account("rename",c),
                        _ => return,
                    }
                    if s.rename.is_none() { w.focus(&s.focus); }
                    c.stop_propagation();c.notify();
                }))
                .child(self.rename_dialog(shown,palette,c));
        }
        if let Some(shown) = self.removal.as_ref() {
            return base.relative()
                .on_key_down(c.listener(|s, e: &KeyDownEvent, w, c| {
                    if e.keystroke.key == "escape" && !s.busy {
                        s.removal = None;
                        w.focus(&s.focus);
                        c.notify();
                    }
                    c.stop_propagation();
                }))
                .child(self.removal_dialog(shown,palette,c));
        }
        self.popup_layer(base,palette,w,c)
    }
}
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
enum MacAccess { Screen, Input }

#[cfg(target_os = "macos")]
impl MacAccess {
    fn name(self) -> &'static str {
        match self { Self::Screen => "屏幕录制", Self::Input => "键鼠控制" }
    }
    fn reason(self) -> &'static str {
        match self { Self::Screen => "允许对方查看本机画面", Self::Input => "允许对方操作本机鼠标和键盘" }
    }
    fn granted(self, status: (bool, bool)) -> bool {
        match self { Self::Screen => status.0, Self::Input => status.1 }
    }
    fn action(self, granted: bool, requested: bool) -> &'static str {
        if granted || requested { "设置" } else { "申请" }
    }
    fn pane(self) -> &'static str {
        match self {
            Self::Screen => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
            Self::Input => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        }
    }
    // Only a foreground click may reach this function. The OS owns confirmation.
    fn request(self) {
        use std::ffi::c_void;
        type Ref = *const c_void;
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" { fn CGRequestScreenCaptureAccess() -> bool; }
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            static kAXTrustedCheckOptionPrompt: Ref;
            fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
        }
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFBooleanTrue: Ref;
            fn CFDictionaryCreate(allocator: Ref, keys: *const Ref, values: *const Ref,
                count: isize, key_callbacks: Ref, value_callbacks: Ref) -> Ref;
            fn CFRelease(object: Ref);
        }
        // Both entries are framework constants. No retain callbacks are needed.
        unsafe {
            match self {
                Self::Screen => { CGRequestScreenCaptureAccess(); }
                Self::Input => {
                    let null = std::ptr::null();
                    let options = CFDictionaryCreate(null, &kAXTrustedCheckOptionPrompt,
                        &kCFBooleanTrue, 1, null, null);
                    if !options.is_null() {
                        AXIsProcessTrustedWithOptions(options);
                        CFRelease(options);
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn preview_bundle(exe: PathBuf) -> Option<PathBuf> {
    if !exe.ends_with("Contents/MacOS/DeskKitePreview") { return None; }
    let app = exe.ancestors().nth(3)?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

#[cfg(target_os = "macos")]
#[::core::prelude::v1::test]
fn permission_actions_are_independent_and_do_not_repeat_prompts() {
    for p in [MacAccess::Screen, MacAccess::Input] {
        assert_eq!(p.action(false, false), "申请");
        assert_eq!(p.action(true, false), "设置");
        assert_eq!(p.action(false, true), "设置");
        assert_eq!(p.action(true, true), "设置");
    }
    assert!(MacAccess::Screen.granted((true, false)));
    assert!(!MacAccess::Input.granted((true, false)));
    assert!(!MacAccess::Screen.granted((false, true)));
    assert!(MacAccess::Input.granted((false, true)));
    assert_ne!(MacAccess::Screen.pane(), MacAccess::Input.pane());
    let app = PathBuf::from("/Volumes/预览/DeskKite.app");
    assert_eq!(preview_bundle(app.join("Contents/MacOS/DeskKitePreview")), Some(app));
    assert!(preview_bundle("/tmp/target/debug/dk-desktop".into()).is_none());
    assert!(preview_bundle("/Applications/DeskKite.app/Contents/MacOS/DeskKite".into()).is_none());
}

#[cfg(target_os = "macos")]
fn host_permissions() -> (bool, bool) {
    #[link(name="CoreGraphics", kind="framework")]
    unsafe extern "C" {fn CGPreflightScreenCaptureAccess() -> bool;}
    #[link(name="ApplicationServices",kind="framework")]
    unsafe extern "C" {fn AXIsProcessTrusted() -> bool;}
    // Only preflight the current signed application. Never request consent in the background.
    unsafe { (CGPreflightScreenCaptureAccess(), AXIsProcessTrusted()) }
}
fn exit_warning(viewer: bool, host: bool, transfer: bool, committing: bool) -> Option<&'static str> {
    match (viewer, host, transfer, committing) {
        (_, _, _, true) => Some("请等文件保存完成后再退出。"),
        (_, _, true, _) => Some("退出会中断文件传输、断开所有远控连接，并停止接收新连接。"),
        (true, true, _, _) => Some("退出会断开所有远控连接，并停止接收新连接。"),
        (true, false, _, _) => Some("退出会断开当前远控连接。"),
        (false, true, _, _) => Some("退出会断开已接入的设备，并停止接收新连接。"),
        _ => None,
    }
}

#[::core::prelude::v1::test]
fn exit_checks_both_directions_and_guards_final_save() {
    for mask in 0..16 {
        let msg = exit_warning(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0);
        assert_eq!(msg.is_none(), mask == 0);
        if mask & 8 != 0 { assert!(msg.unwrap().contains("保存完成")); }
        else if mask & 4 != 0 { assert!(msg.unwrap().contains("中断文件传输")); }
    }
}

#[cfg(target_os="macos")]
actions!(preview_window, [ExitPreview, TogglePreviewFullScreen, ShowHome, ShowViewer]);

fn main() {
    #[cfg(any(windows, target_os = "macos"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--check-install-engine")) {
        // Exercise the normal loader before account or window initialization.
        let Some(bridge) = Bridge::open() else { std::process::exit(1) };
        println!("video={}", bridge.installation_video_path());
        return;
    }
    #[cfg(any(target_os="macos", windows))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--preview-version")) {
        println!("{}", dk_core::updates::CURRENT);
        return;
    }
    #[cfg(target_os="macos")]
    if std::env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--check-permissions")) {
        let (screen,input)=host_permissions();
        println!("screen={screen} input={input}");
        return;
    }
    if Bridge::probe_child(){return}
    #[cfg(windows)]
    if tray::reopen_existing() { return; }
    let app=Application::new().with_assets(symbols::Symbols);
    #[cfg(target_os="macos")]
    app.on_reopen(background::reopen);
    app.run(|cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        startup::begin(profile_root(), cx);
    });
}

fn profile_root() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    };
    base.is_absolute().then(|| base.join("DeskKite2Preview"))
}

fn open_desktop(root: PathBuf, id: Identity, cx: &mut App) -> bool {
    input::keys(cx);
    let bounds = Bounds::centered(None, size(px(988.), px(650.)), cx);
    let Ok(_handle) = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(760.), px(500.))),
            titlebar: Some(TitlebarOptions {
                title: Some("DeskKite".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        |_window, cx| cx.new(|cx| {
            let desk = Desk::new(cx, root, id);
            let weak = cx.weak_entity();
            #[cfg(windows)]
            tray::attach(_window);
            _window.on_window_should_close(cx, move |w, cx| {
                weak.update(cx, |s: &mut Desk, c| s.close_to_background(w, c)).unwrap_or(true)
            });
            cx.on_release(|s: &mut Desk, _| s.release_inputs()).detach();
            cx.observe_window_activation(_window, |s: &mut Desk, w, _cx| {
                if w.is_window_active() { s.in_background=false; }
                if !w.is_window_active() {
                    s.device_popup=None;
                    s.conceal_password(_cx);
                    if s.ime_field.is_some() { s.reset_editor(_cx); }
                    s.release_inputs();
                    s.stop_auto("窗口已失焦，已停止交换");
                    _cx.notify();
                }
                if w.is_window_active() && !s.busy
                    && matches!(s.page, Page::Home | Page::Overview | Page::Account | Page::Assist) {
                    s.directory_refresh.activated(Instant::now());
                }
                #[cfg(target_os = "macos")]
                if w.is_window_active() && (s.page == Page::Settings || !s.auth.is_null()) {
                    s.refresh_permissions();
                    _cx.notify();
                }
            }).detach();
            desk
        }),
    ) else { return false; };
    #[cfg(target_os="macos")]
    {
        cx.bind_keys([
            KeyBinding::new("cmd-q", ExitPreview, None),
            KeyBinding::new("ctrl-cmd-f", TogglePreviewFullScreen, None),
        ]);
        cx.on_action(move |_: &ShowHome, cx| {
            cx.defer(move |cx| background::mac::raise(_handle.into(),cx));
        });
        cx.on_action(move |_: &ShowViewer, cx| {
            cx.defer(move |cx| {
                if let Ok(Some(remote)) = _handle.update(cx,|s,_,_|s.remote_window) {
                    background::mac::raise(remote,cx);
                }
            });
        });
        cx.on_action(move |_: &ExitPreview, cx| {
            cx.defer(move |cx| {
                let _ = _handle.update(cx, |s, w, c| {
                    if s.in_background || s.remote_window.is_some() {
                        c.activate(true);
                        w.activate_window();
                    }
                    if s.request_exit(w, c) { w.remove_window(); }
                });
            });
        });
        cx.on_action(move |_: &TogglePreviewFullScreen, cx| {
            if let Some(active) = cx.active_window() {
                cx.defer(move |cx| { let _ = active.update(cx, |_, w, _| w.toggle_fullscreen()); });
            }
        });
        cx.set_menus(vec![
            Menu { name: "DeskKite".into(),
                   items: vec![MenuItem::action("退出 DeskKite", ExitPreview)] },
            Menu { name: "窗口".into(),
                   items: vec![MenuItem::action("切换全屏", TogglePreviewFullScreen)] },
        ]);
        let menus=background::mac::Menus::install(cx);
        let _=_handle.update(cx,|s,_,_|s.mac_menus=menus);
    }
    cx.activate(true);
    true
}

#[::core::prelude::v1::test]
fn accepts_only_directory_tokens() {
    assert!(valid_token(&[b'A';43]));
    assert!(!valid_token(&[b'A';42]));
    assert!(!valid_token(&[b' ';43]));
    assert!(!valid_token(&[255;43]));
}

#[::core::prelude::v1::test]
fn interruption_kinds_do_not_confuse_password_prompts() {
    for kind in ["error", "custom-error", "close", "relay-hint", "relay-hint2", "restarting-show", "restarting"] {
        assert!(dk_core::interruption(kind, "").is_some(), "{kind}");
    }
    for kind in ["input-password", "re-input-password", "connecting", "wait-accept"] {
        assert_eq!(dk_core::interruption(kind, ""), None);
    }
}

#[::core::prelude::v1::test]
fn retry_requires_same_host_in_fresh_directory() {
    let mut peer: Peer = serde_json::from_value(json!({"id":"123456","name":"QA","os":"windows","online":true,"version":"2","caps":["host"]})).unwrap();
    assert!(retry_blocker(&[], "123456").is_some());
    assert!(retry_blocker(std::slice::from_ref(&peer), "654321").is_some());
    assert_eq!(retry_blocker(std::slice::from_ref(&peer), "123456"), None);
    peer.online = false;
    assert!(retry_blocker(std::slice::from_ref(&peer), "123456").is_some());
    peer.online = true;
    peer.caps.clear();
    assert!(retry_blocker(&[peer], "123456").is_some());
}


#[::core::prelude::v1::test]
fn assistance_never_falls_back_to_home() {
    let peers:Vec<Peer>=serde_json::from_value(json!([
        {"id":"win-01","name":"ZK","os":"windows","online":true,"version":"2","caps":["host"]},
        {"id":"off_02","name":"Mac","os":"macos","online":false}
    ])).unwrap();
    let get=|page,id|resolve_target(page,id,"win-01","local",&peers);
    for bad in ["","  ","abc","local","id:123","a bcd","远端设备","off_02","123456789012345678901234567890123"] {
        assert!(get(Page::Assist,bad).is_err());
    }
    assert_eq!(get(Page::Assist,"  guest_01 "),Ok(("guest_01",false)));
    assert_eq!(get(Page::Assist,"  win-01 "),Ok(("win-01",true)));
    assert_eq!(get(Page::Home,"guest_01"),Ok(("win-01",true)));
    assert!(resolve_target(Page::Home,"","guest_01","local",&peers).is_err());
    assert!(get(Page::Settings,"win-01").is_err());
}

#[::core::prelude::v1::test]
fn signout_forgets_only_the_home_selection() {
    let root=std::env::temp_dir().join(format!("dk-selection-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir(&root).unwrap();
    for (name,value) in [("last","previous-peer"),("theme","2"),("identity.json","identity")] {
        std::fs::write(root.join(name),value).unwrap();
    }
    clear_selection(&root).unwrap();
    clear_selection(&root).unwrap();
    assert!(!root.join("last").exists());
    for (name,value) in [("theme","2"),("identity.json","identity")] {
        assert_eq!(std::fs::read_to_string(root.join(name)).unwrap(),value);
        std::fs::remove_file(root.join(name)).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}

#[::core::prelude::v1::test]
fn command_chords_do_not_wait_for_appkit_key_up() {
    let key = || HeldKey { commit_text: false, local:"a".into(), text:"a".into(), modifiers: Default::default() };
    let mut held=HeldInputs::default();
    let mut events=vec![];
    for (down,repeat,chord) in [(true,false,true),(true,true,true),(false,false,false),(true,false,true)] {
        held.key_event(key(),down,repeat,chord,|m|{events.push(m["down"].as_bool().unwrap());true});
    }
    assert_eq!(events,[true,false,true,false]);
    assert!(held.0.is_empty());
    held.key_event(key(),true,false,true,|m|m["down"] == true);
    assert_eq!(held.0,vec![Press::Key(key())]);
    held.clear(|e|assert_eq!(e["down"],false));
    held.key_event(key(),true,false,true,|_|false);
    assert!(held.0.is_empty());
    held.key_event(key(),true,false,false,|_|true);
    assert_eq!(held.0.len(),1);
}

#[::core::prelude::v1::test]
fn opening_video_has_a_separate_bounded_wait_for_each_stage() {
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let mut wait = FrameWait::new(ViewerStage::Connecting, start);
    assert_eq!(wait.expired(at(35)), Some(ViewerStage::Connecting.timeout()));
    assert!(wait.advance(ViewerStage::Authenticating, at(30)));
    assert_eq!(wait.expired(at(35)), None);
    assert!(wait.advance(ViewerStage::FirstFrame, at(51)));
    assert!(!wait.advance(ViewerStage::Authenticating, at(64)));
    assert!(!wait.advance(ViewerStage::FirstFrame, at(80)));
    assert_eq!(wait.expired(at(85)), None);
    assert_eq!(wait.expired(at(86)), Some(ViewerStage::FirstFrame.timeout()));
}

#[::core::prelude::v1::test]
fn overview_lists_named_devices_once_and_preserves_offline_rows() {
    let entry = |id: &str, name: &str, online: bool| json!({
        "id":id, "name":name, "os":"windows", "online":online
    });
    let peers = overview_peers(&json!([entry("local","This PC",true), entry("win1","ZK",true),
        entry("win2","ZK",false), entry("win1","Duplicate",false), entry(" ","Empty",true)]), "local");
    assert_eq!(peers.iter().map(|p| (p.id.as_str(), p.online)).collect::<Vec<_>>(),
               [("win1",true), ("win2",false)]);
    let same_name = overview_peers(&json!([entry("win1","书房",true), entry("win2","书房",false),
        entry("win3","客厅",true), entry("win2","错误副本",true)]), "local");
    assert_eq!(duplicate_names(&same_name), ["书房"].into_iter().collect());
    assert!(duplicate_names(&same_name[1..]).is_empty());
    assert_eq!(online_label(peers[0].online, true), "上次在线");
    assert_eq!(online_label(peers[1].online, true), "上次离线");
}

#[::core::prelude::v1::test]
fn directory_refresh_recovers_without_duplicate_requests() {
    let mut time = Instant::now();
    let mut refresh = DirectoryRefresh::new(time);
    for seconds in [2, 4, 8, 16, 30, 30] {
        refresh.completed(time, true);
        assert_eq!(refresh.due - time, Duration::from_secs(seconds));
        time = refresh.due;
    }
    refresh.completed(time, false);
    let normal = time + Duration::from_secs(30);
    refresh.activated(time + Duration::from_secs(4));
    assert_eq!(refresh.due, normal);
    time += Duration::from_secs(5);
    refresh.activated(time);
    assert_eq!(refresh.due, time);
    refresh.completed(time, true);
    assert_eq!(refresh.due - time, Duration::from_secs(2));
}

#[::core::prelude::v1::test]
fn host_changes_during_sync_publish_without_waiting_for_heartbeat() {
    use HostAvailability::*;
    let now = Instant::now();
    for (sent, current) in [(Closed, Control), (Closed, WatchOnly), (Control, WatchOnly),
                            (WatchOnly, Control), (Control, NeedsScreen), (NeedsScreen, Control)] {
        let mut state = DirectoryRefresh::new(now);
        state.finished_sync(now, sent, current, true);
        assert_eq!(state.due, now);
        assert_eq!(state.published_host, Some(sent));
        if current != NeedsScreen {
            assert_eq!(state.receiving_status(current, false), "正在同步接收状态…");
        }
        state.finished_sync(now, current, current, true);
        assert_eq!(state.due, now + DirectoryRefresh::HEARTBEAT);
        assert_eq!(state.receiving_status(current, false), current.label());
    }
}

#[::core::prelude::v1::test]
fn failed_sync_does_not_claim_receiving_is_ready_or_spin() {
    use HostAvailability::*;
    let now = Instant::now();
    let mut state = DirectoryRefresh::new(now);
    state.finished_sync(now, Closed, Control, false);
    assert_eq!(state.due, now);
    state.finished_sync(now, Control, Control, false);
    assert_eq!(state.published_host, None);
    assert!(state.due > now);
    assert_eq!(state.receiving_status(Control, true), "接收状态同步失败，正在重试");
    assert_eq!(state.receiving_status(NeedsScreen, true), NeedsScreen.label());
    state.finished_sync(now, Control, Control, true);
    assert_eq!(state.receiving_status(Control, false), Control.label());
    assert_eq!(state.due, now + DirectoryRefresh::HEARTBEAT);
}
