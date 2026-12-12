// Each incoming-view grant has a separate Android process and fresh account handshake.
static MOBILE_VIEW:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub(crate) fn mobile_host_open()->bool {
    MOBILE_VIEW.load(std::sync::atomic::Ordering::Acquire) && scrap::preview_capture::layout().is_some()
}
pub(crate) fn inbox_open() -> bool { mobile_inbox::open() }

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_Remote_inboxPeer(
    env: jni::JNIEnv, _: jni::objects::JObject,
) -> jni::sys::jstring {
    let row = mobile_inbox::peer().map(|(route,id)| json!({"route":route,"id":id}));
    env.new_string(row.map_or_else(String::new, |v|v.to_string()))
        .map(|s|s.into_raw()).unwrap_or(std::ptr::null_mut())
}
// The service process is created anew for each Android projection consent.
static SHARE_AUDIENCE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

pub(crate) fn viewer_allowed(device: &str) -> bool {
    match SHARE_AUDIENCE.get() {
        Some(Some(id)) => device == id,
        Some(None) => true,
        None => false,
    }
}

static SHARE_PLAYBACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
type AudioPacket = [f32; 960]; // 10 ms of stereo PCM at 48 kHz
type PlaybackSender = hbb_common::tokio::sync::broadcast::Sender<AudioPacket>;
fn playback_sender() -> &'static PlaybackSender {
    static SENDER: std::sync::OnceLock<PlaybackSender> = std::sync::OnceLock::new();
    SENDER.get_or_init(|| hbb_common::tokio::sync::broadcast::channel(8).0)
}
pub(crate) fn playback_enabled() -> bool {
    SHARE_PLAYBACK.load(std::sync::atomic::Ordering::Acquire) && mobile_host_open()
}
pub(crate) fn subscribe_playback() -> hbb_common::tokio::sync::broadcast::Receiver<AudioPacket> {
    playback_sender().subscribe()
}
#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_PlaybackCapture_submit(
    env: jni::JNIEnv, _: jni::objects::JObject, data: jni::objects::JFloatArray,
) {
    if !playback_enabled() || playback_sender().receiver_count() == 0 { return; }
    let mut samples = [0.0; 960];
    if matches!(env.get_array_length(&data), Ok(960)) && env.get_float_array_region(&data, 0, &mut samples).is_ok() {
        let _ = playback_sender().send(samples);
    }
}
// The isolated capture process owns these connections for one projection grant.
type LocalViewerClose = hbb_common::tokio::sync::mpsc::UnboundedSender<crate::ipc::Data>;
type ViewerMap = std::collections::BTreeMap<i32, (String, LocalViewerClose)>;

fn account_viewers() -> &'static std::sync::Mutex<ViewerMap> {
    static VIEWERS: std::sync::OnceLock<std::sync::Mutex<ViewerMap>> = std::sync::OnceLock::new();
    VIEWERS.get_or_init(Default::default)
}

pub(crate) fn viewer_joined(route: i32, device: &str, close: LocalViewerClose) {
    account_viewers().lock().unwrap().insert(route, (device.to_owned(), close));
}

pub(crate) fn viewer_left(route: i32) {
    mobile_touch::leave(route);
    account_viewers().lock().unwrap().remove(&route);
}

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_Remote_accountHostRegistered(
    _: jni::JNIEnv, _: jni::objects::JObject,
) -> jni::sys::jboolean {
    (hbb_common::config::get_online_state() > 0 && hbb_common::config::Config::get_key_confirmed()) as _
}

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_Remote_accountViewers(
    env: jni::JNIEnv, _: jni::objects::JObject,
) -> jni::sys::jstring {
    let viewers = account_viewers().lock().unwrap();
    let rows: Vec<_> = viewers.iter().map(|(route, (id, _))| json!({"route":route,"id":id})).collect();
    drop(viewers);
    env.new_string(Value::Array(rows).to_string()).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_Remote_write(
    mut env: jni::JNIEnv, _: jni::objects::JObject, input: jni::objects::JString,
) -> i32 {
    let Ok(raw) = env.get_string(&input) else { return -1 };
    let data: String = raw.into();
    let Ok(v) = serde_json::from_str::<Value>(&data) else { return -1 };
    match v["op"].as_str() {
        Some("init") => {
            let Some(root) = v["root"].as_str().filter(|s| s.starts_with('/')) else {return -1};
            let mut dir = hbb_common::config::APP_DIR.write().unwrap();
            if !dir.is_empty() && dir.as_str() != root {return -1}
            *dir = root.into();
        }
        Some("start_inbox") => {
            if !START.is_completed() || MOBILE_VIEW.load(std::sync::atomic::Ordering::Acquire)
                || LOGIN.lock().unwrap().as_ref().and_then(|v|v["token"].as_str()).unwrap_or("").is_empty() {
                return -1;
            }
            mobile_inbox::enable();
            HOST.call_once(|| { std::thread::spawn(||crate::start_server(true)); });
            return 0
        }
        Some("stop_inbox") => {
            mobile_inbox::disable();
            *LOGIN.lock().unwrap()=None;
            return 0
        }
        Some("file") if v["route"].as_i64().is_some_and(|r| r>0) => {
            let Ok(route)=i32::try_from(v["route"].as_i64().unwrap_or_default()) else {return -1};
            let Some(raw)=v["text"].as_str().filter(|s|s.len() <= 72).and_then(|s|crate::decode64(s).ok()) else {return -1};
            if !mobile_inbox::permits(route,&raw,false) {return -1;}
        }
        Some("disconnect_account_viewer") => {
            if !mobile_host_open() { return -1; }
            let Some(route) = v["route"].as_i64().and_then(|r| i32::try_from(r).ok()) else { return -1; };
            let viewers = account_viewers().lock().unwrap();
            let Some((id, close)) = viewers.get(&route) else { return -1; };
            if v["device"].as_str() != Some(id.as_str()) { return -1; }
            mobile_touch::leave(route);
            return if close.send(crate::ipc::Data::Close).is_ok() { 0 } else { -1 };
        }
        Some("start_account_view") => {
            if inbox_open() {return -1}
            if !START.is_completed() || scrap::preview_capture::layout().is_none()
                || LOGIN.lock().unwrap().as_ref().and_then(|a|a["token"].as_str()).filter(|t|!t.is_empty()).is_none() {return -1}
            let audience = match (v.get("audience"), v.get("viewer")) {
                (None, None) => None, // legacy local caller: same-account viewing
                (Some(scope), None) if scope.as_str() == Some("account") => None,
                (Some(scope), Some(viewer)) if scope.as_str() == Some("device") => {
                    let Some(id) = viewer.as_str().filter(|id| !id.is_empty() && id.len() <= 100) else {return -1};
                    Some(id.to_owned())
                }
                _ => return -1,
            };
            let touch = v["touch"].as_bool().unwrap_or(false);
            if touch && audience.is_none() {return -1;}
            if SHARE_AUDIENCE.set(audience).is_err() {return -1}
            mobile_touch::enable(touch);
            SHARE_PLAYBACK.store(v["playback"].as_bool() == Some(true), std::sync::atomic::Ordering::Release);
            MOBILE_VIEW.store(true,std::sync::atomic::Ordering::Release);
            HOST.call_once(|| { std::thread::spawn(||crate::start_server(true)); });
            return 0
        }
        Some("end_account_view") => {
            mobile_touch::enable(false);
            SHARE_PLAYBACK.store(false, std::sync::atomic::Ordering::Release);
            MOBILE_VIEW.store(false,std::sync::atomic::Ordering::Release);
            *LOGIN.lock().unwrap()=None;
            return 0
        }
        Some("terminal_connect"|"terminal_open"|"terminal_input"|"terminal_resize"|"terminal_stop") => {}
        Some("input_resume"|"file"|"connect"|"auth"|"password"|"clip_enable"|"clip_send"|"wallpaper"|"close"|"display"|"quality"|"fps"|"mouse"|"key"|"text") => {}
        _ => return -1,
    }
    unsafe { dk_send(data.as_ptr(), data.len()) }
}

// read_pixels writes a packed 12-byte header and only the visible bytes of each row.
// The caller owns this direct buffer and reuses it for subsequent frames.
#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_Remote_copyPicture(
    env: jni::JNIEnv, _: jni::objects::JObject, buffer: jni::objects::JByteBuffer,
) -> i32 {
    let (Ok(dst), Ok(cap)) = (env.get_direct_buffer_address(&buffer), env.get_direct_buffer_capacity(&buffer)) else { return 0 };
    unsafe { dk_read(0, dst, cap) as i32 }
}

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_Remote_read(
    env: jni::JNIEnv, _: jni::objects::JObject, kind: i32,
) -> jni::sys::jbyteArray {
    let packet = match kind {
        0 => {
            let needed = unsafe { dk_read(0, std::ptr::null_mut(), 0) };
            if needed == 0 { return std::ptr::null_mut() }
            let mut data = vec![0; needed];
            let used = unsafe { dk_read(0, data.as_mut_ptr(), data.len()) };
            if used == 0 || used > data.len() { return std::ptr::null_mut() }
            data.truncate(used);
            Some(data)
        },
        4 => files::take(usize::MAX).ok(),
        5 => terminal_client::take(usize::MAX).ok(),
        1 => EVENT.lock().ok().and_then(|mut q| q.pop_front().map(|(_,b)| b)),
        _ => None,
    };
    let Some(b) = packet else {return std::ptr::null_mut()};
    env.byte_array_from_slice(&b).map(|a|a.into_raw()).unwrap_or(std::ptr::null_mut())
}

// Called inside the synchronized Kotlin sink on the original decoder thread.
// A worker waiting for the lock must not open a codec for a later connection.
#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_SurfaceVideo_currentWorker(
    _: jni::JNIEnv, _: jni::objects::JObject,
) -> u8 {
    let Some(owner)=VIDEO_OWNER.with(|s|s.get()) else {return 0};
    SID.lock().map(|s|(s.as_ref().map(|v|v.0)==Some(owner)) as u8).unwrap_or(0)
}

#[cfg(feature="mediacodec")]
mod surface {
    use jni::{JavaVM,JNIEnv,objects::{GlobalRef,JObject,JValue}};
    use std::sync::{OnceLock,atomic::Ordering};
    use scrap::mediacodec::*;
    static SINK:OnceLock<(JavaVM,GlobalRef)>=OnceLock::new();
    fn queue(hevc:bool,id:usize,display:usize,bytes:&[u8])->bool{
        let Some((vm,sink))=SINK.get() else{return false};
        let Ok(mut env)=vm.attach_current_thread() else{return false};
        let Ok(array)=env.byte_array_from_slice(bytes) else{return false};
        let result=env.call_method(sink.as_obj(),"packet","(ZII[B)Z",&[
            JValue::Bool(hevc as u8),JValue::Int(id as i32),JValue::Int(display as i32),JValue::Object(array.as_ref())
        ]).and_then(|v|v.z());
        let _=env.delete_local_ref(array);
        if result.is_err(){let _=env.exception_clear();}
        result.unwrap_or(false)
    }
    #[no_mangle]
    pub extern "system" fn Java_dev_deskkite_preview_SurfaceVideo_configure(
        env:JNIEnv,obj:JObject,avc:u8,hevc:u8
    )->u8{
        if SINK.get().is_none(){
            let (Ok(vm),Ok(sink))=(env.get_java_vm(),env.new_global_ref(obj)) else{return 0};
            let _=SINK.set((vm,sink));let _=OUTPUT.set(queue);
        }
        H264_DECODER_SUPPORT.store(avc!=0,Ordering::Release);
        H265_DECODER_SUPPORT.store(hevc!=0,Ordering::Release);
        1
    }
}
