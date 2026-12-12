use std::{ffi::c_void, ptr::NonNull, sync::Mutex};
use std::sync::atomic::{AtomicI64, Ordering};

extern "C" {
    fn dk_snapshot_texture(texture: *mut c_void, dimensions: *mut u32) -> *mut c_void;
    fn dk_release_snapshot(snapshot: *mut c_void);
}

struct Snapshot(NonNull<c_void>);
// This owns a completed D3D11 resource. Only its COM reference crosses threads.
unsafe impl Send for Snapshot {}
impl Drop for Snapshot {
    fn drop(&mut self) { unsafe { dk_release_snapshot(self.0.as_ptr()); } }
}
static LUID: AtomicI64 = AtomicI64::new(0);
static PENDING: Mutex<Option<([u32; 3], Snapshot)>> = Mutex::new(None);

pub fn adapter() -> Option<i64> {
    let luid = LUID.load(Ordering::Acquire);
    (luid != 0).then_some(luid)
}
pub fn clear() { PENDING.lock().unwrap().take(); }

#[no_mangle]
pub extern "C" fn dk_video_adapter(luid: i64) {
    let mut slot = PENDING.lock().unwrap();
    LUID.store(luid, Ordering::Release);
    scrap::codec::set_preview_video_device(luid != 0);
    slot.take();
}
pub fn publish(display: usize, source: *mut c_void) {
    let Some(adapter) = adapter() else { return };
    let owner = super::VIDEO_OWNER.with(|s| s.get());
    if owner.is_none() { return }
    let mut meta = [0, 0, display as u32];
    let texture = unsafe { dk_snapshot_texture(source, meta.as_mut_ptr()) };
    let image = NonNull::new(texture).map(Snapshot);
    let sid = super::SID.lock().unwrap();
    if sid.as_ref().map(|s| s.0) != owner { return }
    let mut slot = PENDING.lock().unwrap();
    if LUID.load(Ordering::Acquire) != adapter { return }
    if let Some(image) = image {
        super::READY.lock().unwrap().take();
        *slot = Some((meta, image));
    } else {
        LUID.store(0, Ordering::Release);
        scrap::codec::set_preview_video_device(false);
        slot.take();
    }
}

#[no_mangle]
pub unsafe extern "C" fn dk_take_video_texture(meta: *mut u32, out: *mut *mut c_void) -> bool {
    let mut slot = PENDING.lock().unwrap();
    let Some((dims, _)) = slot.as_ref() else { return false };
    if !meta.is_null() { std::ptr::copy_nonoverlapping(dims.as_ptr(), meta, 3); }
    if !out.is_null() {
        let (_, frame) = slot.take().unwrap();
        *out = frame.0.as_ptr();
        std::mem::forget(frame);
    }
    true
}
