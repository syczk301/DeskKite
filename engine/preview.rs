// This ABI runs only inside DeskKite 2 Preview. No secrets in argv, files or logs.
use crate::{flutter,flutter_ffi as ffi,ui_session_interface::io_loop};
use hbb_common::config::{Config,APP_NAME};
use serde_json::{json,Value};
use std::sync::{Mutex,Once};
use uuid::Uuid;
// Per-process counters for the isolated host probe. No frame contents, IDs or addresses.
#[cfg(any(windows,target_os="macos"))]
pub(crate) mod pipeline {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::time::Duration;
    pub struct Metric(AtomicU64,AtomicU64);
    impl Metric {
        const fn new()->Self { Self(AtomicU64::new(0), AtomicU64::new(0)) }
        pub fn add(&self,d:Duration){
            self.0.fetch_add(1,Relaxed);
            self.1.fetch_add(d.as_micros() as u64,Relaxed);
        }
        fn read(&self)->[u64;2] { [self.0.load(Relaxed),self.1.load(Relaxed)] }
    }
    pub static CAP:Metric=Metric::new();
    pub static CONVERT:Metric=Metric::new();
    pub static ENCODE:Metric=Metric::new();
    pub static SEND:Metric=Metric::new();
    pub static WAIT:Metric=Metric::new();
    pub static EMPTY:Metric=Metric::new();
    pub fn stats()->[[u64;2];6] {
        [CAP.read(),CONVERT.read(),ENCODE.read(),SEND.read(),WAIT.read(),EMPTY.read()]
    }
}
// The worker inherits the connection id when spawned. Never attribute an old
// frame to whichever viewer happens to be active when decoding completes.
thread_local! {
    pub(crate) static VIDEO_OWNER: std::cell::Cell<Option<Uuid>> = const { std::cell::Cell::new(None) };
}
// Only account control sessions may ask for a wallpaper. This never captures a frame.
static COVER_PEER:Mutex<Option<(Uuid,String)>>=Mutex::new(None);
fn cover_allowed(id:&Uuid)->bool {
    let peer=COVER_PEER.lock().unwrap();
    peer.as_ref().is_some_and(|(owner,target)| owner==id && credentials(target,true).is_some())
}

// Only a verified, encrypted controller can subscribe. No clipboard content in logs or config.
#[derive(Default)]
struct Exchange { secure:bool, enabled:bool }
static CLIP:Mutex<Exchange>=Mutex::new(Exchange{secure:false,enabled:false});
fn clear_clip(){
    let mut q=EVENT.lock().unwrap();
    q.retain(|(k,_)|k!="clip_text");
}
fn clip_text(cb:&base::message_proto::Clipboard)->Option<String>{
    use std::io::Read;
    if cb.format.enum_value()!=Ok(base::message_proto::ClipboardFormat::Text) || cb.content.len()>65536{return None}
    let bytes=if cb.compress {
        let mut b=Vec::new();
        let mut decoder=zstd::Decoder::new(cb.content.as_ref()).ok()?;
        decoder.window_log_max(20).ok()?;
        decoder.take(65537).read_to_end(&mut b).ok()?;
        b
    }else{cb.content.to_vec()};
    if bytes.is_empty() || bytes.len()>65536 || bytes.contains(&0){return None}
    String::from_utf8(bytes).ok()
}
pub fn receive_text(id:Uuid,items:&[base::message_proto::Clipboard]){
    let sid=SID.lock().unwrap();
    if *sid!=Some((id,false)) || !CLIP.lock().unwrap().enabled || !cover_allowed(&id){return}
    let value=items.iter().find(|c|c.format.enum_value()==Ok(base::message_proto::ClipboardFormat::Text)).and_then(clip_text);
    let mut q=EVENT.lock().unwrap();
    q.retain(|(k,_)|k!="clip_text");
    q.push_back(("clip_text".into(),json!({"name":"clip_text","text":value}).to_string().into_bytes()));
}
fn exchange(id:Uuid,enable:Option<bool>,text:&str)->bool{
    use base::message_proto::*;
    let sid=SID.lock().unwrap();
    if *sid!=Some((id,false)){return false}
    let Some(s)=flutter::sessions::get_session_by_session_id(&id) else{return false};
    let mut state=CLIP.lock().unwrap();
    if enable!=Some(false) && (!state.secure || !cover_allowed(&id)
        || !*s.server_keyboard_enabled.read().unwrap() || !*s.server_clipboard_enabled.read().unwrap()
        || s.get_toggle_option("view-only".into())) {return false}
    let mut m=Message::new();
    if let Some(on)=enable {
        state.enabled=false;
        clear_clip();
        let mut o=OptionMessage::default();
        o.disable_clipboard=if on{option_message::BoolOption::No}else{option_message::BoolOption::Yes}.into();
        let mut misc=Misc::new(); misc.set_option(o);m.set_misc(misc);
    }else{
        if !state.enabled || text.is_empty() || text.len()>65536 || text.contains('\0'){return false}
        m.set_clipboard(Clipboard{format:ClipboardFormat::Text.into(),content:text.as_bytes().to_vec().into(),..Default::default()});
    }
    let sent=s.sender.read().unwrap().as_ref().is_some_and(|tx|tx.send(crate::client::Data::Message(m)).is_ok());
    if let Some(on)=enable {state.enabled=sent && on}
    sent
}
static START:Once=Once::new();
static HOST:Once=Once::new();
static LOGIN:Mutex<Option<Value>>=Mutex::new(None);
static SESSION_COMMAND:Mutex<()>=Mutex::new(());
static SID:Mutex<Option<(Uuid,bool)>>=Mutex::new(None);

// A regrant only takes effect after the viewer has discarded gestures from
// the old grant. Revisions survive reconnects so late acknowledgements fail.
struct InputGrant {
    allowed: bool,
    revision: u64,
    pending: bool,
}
impl InputGrant {
    fn begin(&mut self) {
        self.allowed = true;
        self.pending = false;
    }
    fn change(&mut self, allowed: bool) -> Option<u64> {
        if self.allowed == allowed { return None; }
        self.revision += 1;
        self.allowed = allowed;
        self.pending = true;
        Some(self.revision)
    }
    fn acknowledge(&mut self, revision: u64) -> bool {
        if self.revision != revision || !self.allowed { return false; }
        self.pending = false;
        true
    }
    fn ready(&self) -> bool { self.allowed && !self.pending }
}
static INPUT:Mutex<InputGrant> = Mutex::new(InputGrant { allowed:true, revision:0, pending:false });

#[test]
fn input_grant_requires_current_regrant_after_revoke() {
    let mut grant = InputGrant { allowed:true, revision:0, pending:false };
    let denied = grant.change(false).unwrap();
    assert_eq!(grant.change(false), None);
    assert!(!grant.acknowledge(denied));
    let restored = grant.change(true).unwrap();
    assert!(!grant.ready());
    assert!(!grant.acknowledge(denied));
    assert!(grant.acknowledge(restored) && grant.ready());
    grant.begin();
    grant.change(false);
    grant.change(true);
    assert!(!grant.acknowledge(restored) && !grant.ready());
}

#[cfg(test)]
pub(crate) static PREVIEW_TEST_LOCK:Mutex<()>=Mutex::new(());

#[test]
fn input_grant_coalesces_updates_and_scopes_them_to_the_session() {
    let _test=PREVIEW_TEST_LOCK.lock().unwrap();
    let id = Uuid::new_v4();
    *SID.lock().unwrap() = Some((id,false));
    INPUT.lock().unwrap().begin();
    let permission = |who, allowed:bool| event(&who, &json!({"name":"permission",
        "keyboard":allowed.to_string()}).to_string());
    let send = |v:Value| {
        let wire = v.to_string();
        unsafe { dk_send(wire.as_ptr(), wire.len()) }
    };
    permission(Uuid::new_v4(),false);
    assert!(INPUT.lock().unwrap().ready());
    permission(id,false);
    for op in ["key","mouse","text"] {
        assert_eq!(send(json!({"op":op})), -6);
    }
    permission(id,true);
    assert!(!INPUT.lock().unwrap().ready());
    let updates:Vec<_> = EVENT.lock().unwrap().iter().filter(|(k,_)|k=="input_permission")
        .map(|(_,b)|serde_json::from_slice::<Value>(b).unwrap()).collect();
    assert_eq!(updates.len(),1);
    assert_eq!(updates[0]["allowed"],true);
    let acknowledge = json!({"op":"input_resume","revision":updates[0]["revision"]});
    *SID.lock().unwrap()=Some((id,true));
    assert_eq!(send(acknowledge.clone()),-6);
    *SID.lock().unwrap()=Some((id,false));
    assert_eq!(send(acknowledge),0);
    assert!(INPUT.lock().unwrap().ready());
    EVENT.lock().unwrap().clear();
    SID.lock().unwrap().take();
}

use std::collections::VecDeque;
static EVENT:Mutex<VecDeque<(String, Vec<u8>)>>=Mutex::new(VecDeque::new());
pub fn credentials(other:&str,issue:bool)->Option<(String,String)>{
    let l=LOGIN.lock().ok()?;let v=l.as_ref()?;
    if issue && !v["devices"].as_array()?.iter().any(|d| d["id"]==other) {return None}
    Some((v["token"].as_str()?.into(),v["device"].as_str()?.into()))
}
pub fn event(id:&Uuid,s:&str){
    let sid=SID.lock().unwrap();
    if sid.as_ref().map(|x|x.0)!=Some(*id){return}
    if let Ok(v)=serde_json::from_str::<Value>(s){
        if terminal_client::consume(*id,&v){return}
        if v["name"]=="connection_ready" || (v["name"]=="permission" && v["keyboard"]=="false") {
            curtain::reset(false);
        }
        if v["name"]=="permission" {
            if let Some(allowed)=match v["keyboard"].as_str() {
                Some("true") => Some(true), Some("false") => Some(false), _ => None,
            } {
                if let Some(revision)=INPUT.lock().unwrap().change(allowed) {
                    let mut q=EVENT.lock().unwrap();
                    q.retain(|(k,_)|k!="input_permission");
                    q.push_back(("input_permission".into(),json!({"name":"input_permission",
                        "allowed":allowed,"revision":revision}).to_string().into_bytes()));
                }
            }
        }
        if v["name"]=="connection_ready" || (v["name"]=="permission" && (v["file"]=="false" || v["keyboard"]=="false")){files::clear(0);}
        if v["name"]=="permission" && (v["file"]=="false" || v["keyboard"]=="false"){
            let mut q=EVENT.lock().unwrap();
            q.retain(|(k,_)|k!="file_off");
            q.push_back(("file_off".into(),br#"{"name":"file_off"}"#.to_vec()));
        }
        if v["name"]=="connection_ready" {
            *CLIP.lock().unwrap()=Exchange{secure:v["secure"]=="true" || v["secure"]==true,enabled:false};
            clear_clip();
        }
        if v["name"]=="permission" && (v["keyboard"]=="false" || v["clipboard"]=="false") {
            CLIP.lock().unwrap().enabled=false;
            clear_clip();
            let mut q=EVENT.lock().unwrap();
            q.retain(|(k,_)|k!="clip_off");
            q.push_back(("clip_off".into(),br#"{"name":"clip_off"}"#.to_vec()));
        }
        if v["name"]=="sync_platform_additions" && cover_allowed(id) {
            let Some(raw)=v["platform_additions"].as_str().filter(|s|s.len()<=350_000) else{return};
            let Ok(data)=serde_json::from_str::<Value>(raw) else{return};
            let Some(jpeg)=data["deskkite_wallpaper"].as_str().filter(|s|!s.is_empty() && s.len()<=349_528) else{return};
            let mut e=EVENT.lock().unwrap();
            e.retain(|(k,_)|k!="wallpaper");
            e.push_back(("wallpaper".into(),json!({"name":"wallpaper","jpeg":jpeg}).to_string().into_bytes()));
            return;
        }
        if matches!(v["name"].as_str(),Some("inbox_ready"|"connection_ready"|"msgbox"|"peer_info"|"sync_peer_info"|"switch_display"|"update_quality_status")){
            let mut e=EVENT.lock().unwrap();
            let name=v["name"].as_str().unwrap_or_default();
            // The engine emits latency and video in independent messages.
            // Keep the latest of each even when both arrive before the next UI poll.
            let name=if name=="update_quality_status" && v["speed"].as_str().unwrap_or("").is_empty() {
                "quality_latency"
            }else{name};
            e.retain(|(k,_)|k!=name);
            e.push_back((name.into(),s.as_bytes().to_vec()));
        }
    }
}
// Keep one pending picture and one spare allocation. A slow renderer never builds a queue.
struct Picture { meta:[u32;3], pixels:Vec<u8> }
static READY:Mutex<Option<Picture>>=Mutex::new(None);
static SPARE:Mutex<Vec<u8>>=Mutex::new(Vec::new());
pub fn frame(display:usize,img:&mut scrap::ImageRgb)->bool{
    let sid=SID.lock().unwrap();
    if sid.is_none() || sid.as_ref().map(|s|s.0)!=VIDEO_OWNER.with(|s|s.get()) || img.w==0 || img.h==0 || img.w>16384 || img.h>16384 ||
        img.raw.len()<img.w*img.h*4 || img.raw.len()%img.h!=0 || img.raw.len()>128*1024*1024 {return true}
    #[cfg(target_os="macos")] vt_output::clear();
    #[cfg(all(windows,feature="vram"))] windows_output::clear();
    let mut ready=READY.lock().unwrap();
    let mut pixels=ready.take().map(|p|p.pixels)
        .unwrap_or_else(||std::mem::take(&mut *SPARE.lock().unwrap()));
    // Publish immediately. Only the frame actually read by the viewer needs packing.
    std::mem::swap(&mut img.raw, &mut pixels);
    *ready=Some(Picture{meta:[img.w as u32,img.h as u32,display as u32],pixels});
    true
}
// A packed frame can stay in decoder-owned memory until the Windows scene releases it.
// Padded rows remain in READY for dk_pixels to pack. A retained frame never aliases SPARE.
#[cfg(windows)]
#[no_mangle]
pub unsafe extern "C" fn dk_acquire_packed_bgra(meta: *mut u32, bytes: *mut *const u8, len: *mut usize) -> *mut std::ffi::c_void {
    if meta.is_null() || bytes.is_null() || len.is_null() { return std::ptr::null_mut(); }
    let mut slot = READY.lock().unwrap();
    let Some(packet) = slot.as_ref() else { return std::ptr::null_mut() };
    let packed = packet.meta[0] as usize * packet.meta[1] as usize * 4;
    if packet.pixels.len() != packed { return std::ptr::null_mut(); }
    let packet = Box::new(slot.take().unwrap());
    std::ptr::copy_nonoverlapping(packet.meta.as_ptr(), meta, 3);
    *bytes = packet.pixels.as_ptr();
    *len = packed;
    Box::into_raw(packet).cast()
}

#[cfg(windows)]
#[no_mangle]
pub unsafe extern "C" fn dk_release_packed_bgra(handle: *mut std::ffi::c_void) {
    if !handle.is_null() {
        let packet = Box::from_raw(handle.cast::<Picture>());
        *SPARE.lock().unwrap() = packet.pixels;
    }
}

// The UI allocates its own Vec. No cross-module deallocation, even on Windows.
unsafe fn read_pixels(dst:*mut u8,cap:usize,meta:*mut u32,header:usize)->usize{
    let mut slot=READY.lock().unwrap();
    let Some(packet)=slot.as_ref() else{return 0};
    let row_bytes = packet.meta[0] as usize * 4;
    let height = packet.meta[1] as usize;
    let payload = row_bytes * height;
    let n = header + payload;
    if cap<n || dst.is_null() || meta.is_null(){return n}
    let packet=slot.take().unwrap();
    drop(slot);
    std::ptr::copy_nonoverlapping(packet.meta.as_ptr().cast::<u8>(),meta.cast::<u8>(),12);
    let out = dst.add(header);
    if packet.pixels.len() == payload {
        std::ptr::copy_nonoverlapping(packet.pixels.as_ptr(), out, payload);
    } else {
        let stride = packet.pixels.len() / height;
        for (y, row) in packet.pixels.chunks_exact(stride).enumerate() {
            std::ptr::copy_nonoverlapping(row.as_ptr(), out.add(y * row_bytes), row_bytes);
        }
    }
    *SPARE.lock().unwrap()=packet.pixels;
    n
}
#[no_mangle]
pub unsafe extern "C" fn dk_pixels(dst:*mut u8,cap:usize,meta:*mut u32)->usize {
    read_pixels(dst,cap,meta,0)
}
#[cfg(all(test, windows))]
mod packed_frame_tests {
    use super::*;
    use std::ptr;

    #[test]
    fn retained_frames_and_padded_rows() {
        fn publish(pixels: Vec<u8>) -> *const u8 {
            let address = pixels.as_ptr();
            *READY.lock().unwrap() = Some(Picture { meta: [2, 2, 3], pixels });
            address
        }

        let mut data = ptr::null();
        let mut len = 0;
        let mut meta = [0; 3];
        unsafe {
            let first = publish(vec![11; 16]);
            assert!(dk_acquire_packed_bgra(ptr::null_mut(), &mut data, &mut len).is_null());
            let a = dk_acquire_packed_bgra(meta.as_mut_ptr(), &mut data, &mut len);
            assert!(!a.is_null());
            assert_eq!((data, len, meta), (first, 16, [2, 2, 3]));

            let second = publish(vec![22; 16]);
            let b = dk_acquire_packed_bgra(meta.as_mut_ptr(), &mut data, &mut len);
            assert!(!b.is_null());
            assert_eq!(data, second);
            assert_ne!(first, second);
            assert!(dk_acquire_packed_bgra(meta.as_mut_ptr(), &mut data, &mut len).is_null());
            dk_release_packed_bgra(b);
            assert_eq!(std::slice::from_raw_parts(first, 16), &[11; 16]);

            publish([&[4; 8][..], &[99; 4], &[7; 8], &[99; 4]].concat());
            assert!(dk_acquire_packed_bgra(meta.as_mut_ptr(), &mut data, &mut len).is_null());
            let mut out = [0; 16];
            assert_eq!(dk_pixels(out.as_mut_ptr(), 15, meta.as_mut_ptr()), 16);
            assert_eq!(out, [0; 16]);
            assert_eq!(dk_pixels(out.as_mut_ptr(), out.len(), meta.as_mut_ptr()), 16);
            assert_eq!(&out[..8], &[4; 8]);
            assert_eq!(&out[8..], &[7; 8]);
            assert_eq!(meta, [2, 2, 3]);
            assert_eq!(dk_pixels(ptr::null_mut(), 0, meta.as_mut_ptr()), 0);
            dk_release_packed_bgra(a);
            dk_release_packed_bgra(ptr::null_mut());
            assert_eq!(SPARE.lock().unwrap().as_ptr(), first);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn dk_read(which:u8,dst:*mut u8,cap:usize)->usize{
    #[cfg(any(windows,target_os="macos"))]
    if which==3 && HOST.is_completed(){
        let q=crate::server::video_service::VIDEO_QOS.lock().unwrap();
        let s=json!({"fps":q.fps(),"kbps":q.bitrate(),"cap":q.preview_cap(),"stages":pipeline::stats()}).to_string();
        if cap>=s.len()&&!dst.is_null(){std::ptr::copy_nonoverlapping(s.as_ptr(),dst,s.len());}
        return s.len()
    }
    #[cfg(any(windows,target_os="macos"))]
    if which==6 {
        let packet=terminal_host::status();
        if cap>=packet.len() && !dst.is_null(){std::ptr::copy_nonoverlapping(packet.as_ptr(),dst,packet.len())}
        return packet.len()
    }
    if which==5 {
        return match terminal_client::take(if dst.is_null(){0}else{cap}){
            Ok(b)=>{std::ptr::copy_nonoverlapping(b.as_ptr(),dst,b.len());b.len()}
            Err(n)=>n,
        }
    }
    if which==2{let s=ffi::cm_get_clients_state();
        #[cfg(windows)]
        let s=curtain::host::annotate(s);
        if cap>=s.len()&&!dst.is_null(){std::ptr::copy_nonoverlapping(s.as_ptr(),dst,s.len());}return s.len()}
    if which==4 {
        return match files::take(if dst.is_null(){0}else{cap}){
            Ok(b)=>{std::ptr::copy_nonoverlapping(b.as_ptr(),dst,b.len());b.len()}
            Err(n)=>n,
        }
    }
    if which==1 {
        let mut q=EVENT.lock().unwrap();
        let Some((_,b))=q.front() else{return 0};
        let n=b.len();
        if cap>=n&&!dst.is_null(){std::ptr::copy_nonoverlapping(b.as_ptr(),dst,n);q.pop_front();}
        return n
    }
    if which!=0{return 0}
    read_pixels(dst,cap,dst.cast::<u32>(),12)
}
#[no_mangle]
pub unsafe extern "C" fn dk_send(data:*const u8,len:usize)->i32{
    if data.is_null()||len>1024*1024{return -1}
    let Ok(v)=serde_json::from_slice::<Value>(std::slice::from_raw_parts(data,len)) else{return -1};
    let op=v["op"].as_str().unwrap_or("");
    let text=v["text"].as_str().unwrap_or("");
    // Never hold SID over session_add/close. They can synchronously emit events.
    let _command=if matches!(op,"connect"|"close"|"auth") || op.starts_with("terminal_"){
        Some(SESSION_COMMAND.lock().unwrap())
    }else{None};
    match op{
        #[cfg(any(windows,target_os="macos"))]
        "probe_codecs" if !START.is_completed()=>{
            *APP_NAME.write().unwrap()="DeskKitePreview".into();
            let codecs=scrap::hwcodec::check_available_hwcodec();
            // The parent can exit while the driver is probing. A closed pipe must
            // not panic across this C ABI boundary or invoke the OS crash reporter.
            use std::io::Write as _;
            let mut out=std::io::stdout().lock();
            return if writeln!(out,"DK-CODECS {}",codecs).and_then(|_|out.flush()).is_ok(){0}else{-1}
        }
        #[cfg(any(windows,target_os="macos"))]
        "apply_codecs" if START.is_completed()=>{
            if text.len()>65536 || serde_json::from_str::<scrap::hwcodec::HwCodecConfig>(text).is_err(){return -1}
            scrap::hwcodec::HwCodecConfig::set(text.to_owned());
            return 0
        }
        "init"=>{
            if text.len()!=10||!text.bytes().all(|c|c.is_ascii_digit()){return -1}
            START.call_once(||{
                #[cfg(debug_assertions)]
                if std::env::var_os("DK_PREVIEW_QA_LOG").is_some(){let _=hbb_common::init_log(false,"preview");}
                *APP_NAME.write().unwrap()="DeskKitePreview".into();
                Config::set_id(text);
                Config::set_option("custom-rendezvous-server".into(),"121.40.53.169".into());
                Config::set_option("key".into(),"bwtQR814LHnmy2gpQoJRQQrSH9LYbINDhmaBgoZgmG4=".into());
            });
            return if Config::get_id()==text{0}else{-2}
        }
        "curtain_request"=>return if curtain::send(text){0}else{-6},
        #[cfg(windows)]
        "curtain_reply"=>return if curtain::host::answer(&v){0}else{-6},
        #[cfg(windows)]
        "curtain_guard"=>return if v["enable"].as_bool().is_some_and(curtain::host::guard){0}else{-6},
        "file"=>return if files::dispatch(&v){0}else{-6},
        "auth"=>{
            let changed={
                let mut login=LOGIN.lock().unwrap();
                let changed=login.as_ref().is_some_and(|old|old["token"]!=v["token"] || old["device"]!=v["device"]);
                *login=if v["token"].is_string(){Some(v)}else{None};
                changed
            };
            #[cfg(any(windows,target_os="macos"))]
            terminal_host::account_updated(changed);
            terminal_client::revoke_unlisted(changed);
            return 0
        }
        #[cfg(any(windows,target_os="macos"))]
        "terminal_arm"=>return if terminal_host::arm(){0}else{-6},
        #[cfg(any(windows,target_os="macos"))]
        "terminal_answer"=>return if terminal_host::answer(&v){0}else{-6},
        #[cfg(any(windows,target_os="macos"))]
        "terminal_disarm"=>{terminal_host::revoke();return 0}
        #[cfg(any(windows,target_os="macos"))]
        "terminal_connect"|"connect" if terminal_host::busy()=>return -3,
        "terminal_connect" if START.is_completed()=>return terminal_client::start(text,&v),
        "host" if START.is_completed() && LOGIN.lock().unwrap().is_some()=>{
            HOST.call_once(||{ffi::cm_init();std::thread::spawn(||crate::start_server(true,false));});return 0
        }
        #[cfg(any(target_os="macos",windows))]
        "pause_input" if HOST.is_completed() => {
            let Some(id) = v["id"].as_i64().and_then(|n| i32::try_from(n).ok()) else {return -1};
            let (Some(peer),Some(paused)) = (v["peer"].as_str(),v["paused"].as_bool()) else {return -1};
            return if crate::ui_cm_interface::preview_pause_input(id,peer,paused){0}else{-6}
        }
        "disconnect_peer" if HOST.is_completed()=>{if let Some(i)=v["id"].as_i64(){ffi::cm_close_connection(i as i32);return 0}return -1}
        "connect" if START.is_completed() && !text.is_empty()=>{
            if SID.lock().unwrap().is_some(){return -3}
            let id=Uuid::new_v4();
            let inbox=v["send_to_inbox"]==true;
            if inbox && !LOGIN.lock().unwrap().as_ref().and_then(|v|v["devices"].as_array()).is_some_and(|devices|
                devices.iter().any(|d| d["id"]==text && d["os"]=="android"
                    && d["caps"].as_array().is_some_and(|caps|caps.iter().any(|cap|cap=="receive_files")))) {return -6}
            let view=inbox || v["view"].as_bool().unwrap_or(true);
            let method=if inbox{"deskkite-inbox"}else if view{"deskkite-watch"}else if credentials(text,true).is_some(){"deskkite-account"}else{""};
            let Ok(s)=flutter::session_add(&id,text,false,false,false,false,false,"",false,String::new(),false,None,method)else{return -4};
            // session_add(force_relay=true) also sets peer_relay, which gets saved
            // on login. A retry must affect only this transport, never the next call.
            if v["relay_once"] == true {
                let mut lc = s.lc.write().unwrap();
                lc.policy_relay = true;
                lc.force_relay = true;
            }
            curtain::reset(true);
            files::select_outbox(inbox.then_some(id));
            *COVER_PEER.lock().unwrap()=(method=="deskkite-account" && v["cover"]==true).then(||(id,text.to_owned()));
            #[cfg(target_os="macos")] vt_output::set_high_rate(false);
            INPUT.lock().unwrap().begin();
            *SID.lock().unwrap()=Some((id,view));
            let session=(*s).clone();
            std::thread::spawn(move||{let round=session.connection_round_state.lock().unwrap().new_round();io_loop(session,round);});return 0
        }
        _=>()
    }
    let Some((id,view))=*SID.lock().unwrap() else{return -5};
    if let Some(code)=terminal_client::dispatch(id,op,&v){return code}
    let op=if op=="terminal_stop"{"close"}else{op};
    if op=="input_resume" {
        return if !view && v["revision"].as_u64().is_some_and(|r|INPUT.lock().unwrap().acknowledge(r)){0}else{-6}
    }
    if matches!(op,"key"|"mouse"|"text") && (view || !INPUT.lock().unwrap().ready()
        || !flutter::sessions::get_session_by_session_id(&id)
            .is_some_and(|s|*s.server_keyboard_enabled.read().unwrap())) {return -6}
    match op{
        "clip_enable" if !view=>{let Some(on)=v["enabled"].as_bool() else{return -1};if !exchange(id,Some(on),""){return -6}}
        "clip_send" if !view=>{if !exchange(id,None,text){return -6}}
        "close"=>{SID.lock().unwrap().take();curtain::reset(false);files::select_outbox(None);files::clear(0);*CLIP.lock().unwrap()=Exchange::default();COVER_PEER.lock().unwrap().take();ffi::session_close(id); #[cfg(all(windows,feature="vram"))] windows_output::clear(); #[cfg(target_os="macos")] vt_output::clear(); READY.lock().unwrap().take();*SPARE.lock().unwrap()=Vec::new();EVENT.lock().unwrap().clear();}
        "password"=>ffi::session_login(id,String::new(),String::new(),text.into(),false),
        "wallpaper" if !view && cover_allowed(&id)=>ffi::session_toggle_option(id,"deskkite-wallpaper".into()),
        "display"=>ffi::session_switch_display(true,id,vec![v["index"].as_i64().unwrap_or(0) as i32]),
        "quality"=>{if let Some(n)=v["value"].as_i64().filter(|x|(1..=10000).contains(x)){ffi::session_set_custom_image_quality(id,n as i32)}else{return -1}}
        "fps"=>{if let Some(n)=v["value"].as_i64().filter(|x|[30,60,90,120,160].contains(x)){
            #[cfg(target_os="macos")] vt_output::set_high_rate(matches!(n, 120 | 160));
            ffi::session_set_custom_fps(id,n as i32)
        }else{return -1}}
        "mouse" if !view=>ffi::session_send_mouse(id,v["data"].to_string()),
        "key" if !view=>ffi::session_input_key(id,text.into(),v["down"]==true,false,v["alt"]==true,v["ctrl"]==true,v["shift"]==true,v["cmd"]==true),
        "text" if !view=>ffi::session_input_string(id,text.into()),
        _=>return -6
    }
    0
}

// The transport and the renderer independently reject unrelated or late data.
pub(crate) fn terminal_channel(
    terminal: bool,
    authorized: bool,
    secure: bool,
    allowed: bool,
) -> bool {
    terminal && authorized && secure && allowed
}

#[cfg(test)]
mod terminal_policy_tests {
    #[test]
    fn desktop_sessions_and_incomplete_permissions_never_carry_terminal_data() {
        for flags in 0..16 {
            assert_eq!(
                super::terminal_channel(
                    flags & 1 != 0,
                    flags & 2 != 0,
                    flags & 4 != 0,
                    flags & 8 != 0
                ),
                flags == 15
            );
        }
    }
}
