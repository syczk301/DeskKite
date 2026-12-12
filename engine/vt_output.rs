// All stored handles own one Core Video reference. VideoToolbox publishes immutable frames.
use std::{ffi::c_void, ptr::NonNull, sync::Mutex};
use std::time::Instant;
use self::queue::SurfaceQueue;
type Buffer = *mut c_void;
extern "C" {
    fn dk_vt_begin_output();
    fn dk_vt_end_output() -> Buffer;
    fn CVPixelBufferGetPixelFormatType(buffer: Buffer) -> u32;
    fn CVPixelBufferRelease(buffer: Buffer);
    fn CVPixelBufferGetWidth(buffer: Buffer) -> usize;
    fn CVPixelBufferGetHeight(buffer: Buffer) -> usize;
}
pub(super) struct Surface(NonNull<c_void>);
unsafe impl Send for Surface {}
impl Drop for Surface {
    fn drop(&mut self) { unsafe { CVPixelBufferRelease(self.0.as_ptr()) } }
}
struct Pending { display: usize, surface: Surface }
struct Output { enabled: bool, pending: SurfaceQueue<(usize, usize, usize, u32), Pending> }
static OUTPUT: Mutex<Output> = Mutex::new(Output { enabled: false, pending: SurfaceQueue::new() });

#[no_mangle]
pub extern "C" fn dk_enable_video_surfaces(enable: bool) {
    let mut output = OUTPUT.lock().unwrap();
    output.enabled = enable;
    output.pending.clear();
}
pub(super) fn clear() { OUTPUT.lock().unwrap().pending.clear(); }

pub(super) fn set_high_rate(enable: bool) { OUTPUT.lock().unwrap().pending.set_high_rate(enable); }

// The worker runs synchronously between begin and finish, including FFmpeg's output callbacks.
pub(crate) struct DecodeScope { display: usize }
impl DecodeScope {
    pub(crate) fn begin(display: usize) -> Option<Self> {
        if !OUTPUT.lock().unwrap().enabled { return None; }
        unsafe { dk_vt_begin_output() }
        Some(Self { display })
    }
    pub(crate) fn finish(self, valid: bool) -> bool {
        let display = self.display;
        let buffer = unsafe { dk_vt_end_output() };
        std::mem::forget(self);
        let Some(handle) = NonNull::new(buffer) else { return false };
        let surface = Surface(handle);
        if !valid { return false; }
        // Same lock order as the CPU publisher. A retired worker cannot publish into a new session.
        let sid = super::SID.lock().unwrap();
        if sid.is_none() || sid.as_ref().map(|s| s.0) != super::VIDEO_OWNER.with(|s| s.get()) { return false; }
        let mut output = OUTPUT.lock().unwrap();
        if !output.enabled { return false; }
        super::READY.lock().unwrap().take();
        let p = surface.0.as_ptr();
        let key = unsafe { (display, CVPixelBufferGetWidth(p), CVPixelBufferGetHeight(p), CVPixelBufferGetPixelFormatType(p)) };
        output.pending.offer(key, Pending { display, surface }, Instant::now());
        true
    }
}
impl Drop for DecodeScope {
    fn drop(&mut self) {
        if let Some(handle) = NonNull::new(unsafe { dk_vt_end_output() }) { drop(Surface(handle)); }
    }
}

#[no_mangle]
pub unsafe extern "C" fn dk_video_surface(meta: *mut u32, out: *mut Buffer) -> bool {
    let mut state = OUTPUT.lock().unwrap();
    let now = Instant::now();
    let Some(pending) = state.pending.next(now) else { return false };
    if !meta.is_null() {
        let ptr = pending.surface.0.as_ptr();
        let info = [CVPixelBufferGetWidth(ptr) as u32, CVPixelBufferGetHeight(ptr) as u32, pending.display as u32];
        std::ptr::copy_nonoverlapping(info.as_ptr(), meta, 3);
    }
    if !out.is_null() {
        let frame = state.pending.take(now).unwrap();
        *out = frame.surface.0.as_ptr();
        std::mem::forget(frame.surface);
    }
    true
}
