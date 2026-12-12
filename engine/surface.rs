// Android: the UI owns the Surface and codec lifetime. Only compressed packets cross JNI.
use crate::{CodecFormat,ImageRgb};
use hbb_common::{bail,ResultType};
use std::sync::{OnceLock,atomic::{AtomicBool,AtomicUsize,Ordering}};
pub static H264_DECODER_SUPPORT:AtomicBool=AtomicBool::new(false);
pub static H265_DECODER_SUPPORT:AtomicBool=AtomicBool::new(false);
pub static OUTPUT:OnceLock<fn(bool,usize,usize,&[u8])->bool>=OnceLock::new();
static NEXT:AtomicUsize=AtomicUsize::new(1);
thread_local! { pub static SCREEN:std::cell::Cell<usize>=std::cell::Cell::new(0); }
pub fn check_mediacodec(){}
pub struct MediaCodecDecoder{hevc:bool,id:usize}
impl MediaCodecDecoder {
    pub fn new(format:CodecFormat)->Option<Self>{
        let hevc=format==CodecFormat::H265;
        let enabled=if hevc {&H265_DECODER_SUPPORT} else {&H264_DECODER_SUPPORT};
        if !enabled.load(Ordering::Acquire){return None}
        Some(Self{hevc,id:NEXT.fetch_add(1,Ordering::Relaxed)})
    }
    pub fn decode(&mut self, data:&[u8],_:&mut ImageRgb)->ResultType<bool>{
        if !data.is_empty() && data.len()<=16*1024*1024 && OUTPUT.get().map(|f|f(self.hevc,self.id,SCREEN.with(|v|v.get()),data))==Some(true){return Ok(true)}
        let enabled=if self.hevc {&H265_DECODER_SUPPORT} else {&H264_DECODER_SUPPORT};
        enabled.store(false,Ordering::Release);
        bail!("Surface decoder unavailable")
    }
}
