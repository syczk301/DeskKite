use jni::objects::{JByteBuffer,JObject};
use jni::JNIEnv;
use scrap::preview_capture;

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_CaptureFrames_begin(
    _:JNIEnv,_:JObject,w:i32,h:i32,
)->i64 { preview_capture::begin(w as usize,h as usize).unwrap_or(0) }

#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_CaptureFrames_end(_:JNIEnv,_:JObject,owner:i64) {
    preview_capture::end(owner);
}
#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_CaptureFrames_submit(
    env:JNIEnv,_:JObject,owner:i64,buffer:JByteBuffer,length:i32,stride:i32
)->u8 {
    if length<=0 || stride<=0 {return 0}
    let (Ok(p), Ok(cap))=(env.get_direct_buffer_address(&buffer),env.get_direct_buffer_capacity(&buffer)) else{return 0};
    if p.is_null() || length as usize>cap{return 0}
    // Only borrow the direct buffer inside this call. submit copies the visible pixels.
    let bytes=unsafe{std::slice::from_raw_parts(p,length as usize)};
    preview_capture::submit(owner,stride as usize,bytes).is_some() as u8
}

// Run the local share check through the normal Android Capturer and encoder.
#[no_mangle]
pub extern "system" fn Java_dev_deskkite_preview_CaptureFrames_sample(
    env:JNIEnv,_:JObject,owner:i64
)->jni::sys::jbyteArray {
    use scrap::{Capturer,Display,TraitCapturer,codec::{Encoder,EncoderCfg},vpxcodec::{VpxEncoderConfig,VpxVideoCodecId}};
    use hbb_common::protobuf::Message as _;
    let sample=||->Option<Vec<u8>> {
        let (active,(w,h))=preview_capture::layout()?;
        if active!=owner{return None}
        let mut c=Capturer::new(Display::primary().ok()?).ok()?;
        if preview_capture::layout()?.0!=owner{return None}
        let frame=c.frame(std::time::Duration::ZERO).ok()?;
        let mut encoder=Encoder::new(EncoderCfg::VPX(VpxEncoderConfig{
            width:w as _,height:h as _,quality:1.,codec:VpxVideoCodecId::VP8,keyframe_interval:Some(1)
        }),false).ok()?;
        let (mut yuv,mut tmp)=(Vec::new(),Vec::new());
        let input=frame.to(encoder.yuvfmt(),&mut yuv,&mut tmp).ok()?;
        let vf=encoder.encode_to_message(input,0).ok()?;
        if preview_capture::layout()?.0!=owner{return None}
        vf.write_to_bytes().ok()
    };
    sample().and_then(|bytes|env.byte_array_from_slice(&bytes).ok()).map(|a|a.into_raw()).unwrap_or(std::ptr::null_mut())
}
