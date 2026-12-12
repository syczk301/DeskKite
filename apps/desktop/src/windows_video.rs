use std::{ffi::c_void, ptr};
use libloading::Library;
use windows::{core::Interface, Win32::Graphics::{
    Direct3D11::{ID3D11Device, ID3D11Texture2D}, Dxgi::IDXGIDevice,
}};

#[derive(Clone, Copy)]
pub(super) struct Textures {
    set_adapter: unsafe extern "C" fn(i64),
    take: unsafe extern "C" fn(*mut u32, *mut *mut c_void) -> bool,
}

impl Textures {
    pub(super) unsafe fn load(lib: &Library) -> Option<Self> {
        Some(Self {
            set_adapter: unsafe { *lib.get(b"dk_video_adapter").ok()? },
            take: unsafe { *lib.get(b"dk_take_video_texture").ok()? },
        })
    }
    pub(super) fn configure(&self, device: Option<&ID3D11Device>) {
        let luid = device.and_then(|device| unsafe {
            let adapter = device.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?;
            let id = adapter.GetDesc().ok()?.AdapterLuid;
            Some(((id.HighPart as i64) << 32) | i64::from(id.LowPart))
        }).unwrap_or(0);
        unsafe { (self.set_adapter)(luid); }
    }
    pub(super) fn pending(&self) -> bool {
        unsafe { (self.take)(ptr::null_mut(), ptr::null_mut()) }
    }
    pub(super) fn next(&self, device: &ID3D11Device) -> Option<([u32; 3], gpui::DirectXVideoFrame)> {
        let mut raw = ptr::null_mut();
        let mut meta = [0; 3];
        if !unsafe { (self.take)(meta.as_mut_ptr(), &mut raw) } || raw.is_null() { return None; }
        // take transfers the engine's owned COM reference across the DLL boundary.
        let source = unsafe { ID3D11Texture2D::from_raw(raw) };
        match gpui::DirectXVideoFrame::open(device, &source) {
            Ok(frame) => Some((meta, frame)),
            Err(_) => {
                // The next packet reinitializes the decoder on the CPU-readable path.
                self.configure(None);
                None
            }
        }
    }
}
