//! The engine lends an immutable packed BGRA frame. Its own DLL releases the
//! original allocation after the last GPUI scene reference is gone.
use gpui::RenderImage;
use libloading::Library;
use std::{ffi::c_void, ptr::NonNull};

type Acquire = unsafe extern "C" fn(*mut u32, *mut *const u8, *mut usize) -> *mut c_void;
type Release = unsafe extern "C" fn(*mut c_void);

#[derive(Clone, Copy)]
pub(super) struct PackedFrames {
    acquire: Acquire,
    release: Release,
}

impl PackedFrames {
    pub(super) unsafe fn load(library: &Library) -> Option<Self> {
        Some(Self {
            acquire: *unsafe { library.get(b"dk_acquire_packed_bgra").ok()? },
            release: *unsafe { library.get(b"dk_release_packed_bgra").ok()? },
        })
    }

    pub(super) fn take(self) -> Option<([u32; 3], RenderImage)> {
        let mut meta = [0; 3];
        let mut bytes = std::ptr::null();
        let mut len = 0;
        let handle = NonNull::new(unsafe { (self.acquire)(meta.as_mut_ptr(), &mut bytes, &mut len) })?;
        // Adopt the release obligation even if the engine supplies invalid metadata.
        let owner = FrameOwner { handle, bytes, len, release: self.release };
        let expected = u64::from(meta[0]).checked_mul(u64::from(meta[1]))?.checked_mul(4)?;
        if bytes.is_null() || len == 0 || len > 128 * 1024 * 1024 || len as u64 != expected {
            return None;
        }
        Some((meta, RenderImage::from_bgra_owner(meta[0], meta[1], owner)?))
    }
}

struct FrameOwner {
    handle: NonNull<c_void>,
    bytes: *const u8,
    len: usize,
    release: Release,
}

// The DLL removes the picture from the producer queue before publishing these
// pointers. Only Drop can return its buffer to the mutex-protected decoder pool.
unsafe impl Send for FrameOwner {}
unsafe impl Sync for FrameOwner {}

impl AsRef<[u8]> for FrameOwner {
    fn as_ref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bytes, self.len) }
    }
}

impl Drop for FrameOwner {
    fn drop(&mut self) {
        unsafe { (self.release)(self.handle.as_ptr()); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    static DROPS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn acquire(meta: *mut u32, bytes: *mut *const u8, len: *mut usize) -> *mut c_void {
        let frame = Box::new([41u8, 22, 13, 255]);
        unsafe {
            meta.copy_from_nonoverlapping([1, 1, 2].as_ptr(), 3);
            *bytes = frame.as_ptr();
            *len = frame.len();
        }
        Box::into_raw(frame).cast()
    }

    unsafe extern "C" fn release(handle: *mut c_void) {
        drop(unsafe { Box::from_raw(handle.cast::<[u8;4]>()) });
        DROPS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn returns_each_allocation_once_even_if_metadata_is_invalid() {
        let source = PackedFrames { acquire, release };
        let (meta, image) = source.take().unwrap();
        assert_eq!(meta, [1, 1, 2]);
        let scene = Arc::new(image);
        let second_scene = scene.clone();
        drop(scene);
        assert_eq!(DROPS.load(Ordering::SeqCst), 0);
        assert_eq!(second_scene.frame_count(), 1);
        assert_eq!(second_scene.as_bytes(0), Some([41, 22, 13, 255].as_slice()));
        assert_eq!(second_scene.as_bytes(1), None);
        drop(second_scene);
        assert_eq!(DROPS.load(Ordering::SeqCst), 1);

        unsafe extern "C" fn malformed(m: *mut u32, b: *mut *const u8, l: *mut usize) -> *mut c_void {
            let handle = unsafe { acquire(m, b, l) };
            unsafe { *m = u32::MAX; }
            handle
        }
        assert!(PackedFrames { acquire: malformed, release }.take().is_none());
        assert_eq!(DROPS.load(Ordering::SeqCst), 2);
    }
}
