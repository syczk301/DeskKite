use libloading::Library;
use serde_json::Value;
#[cfg(all(windows, feature="windows-bgra"))]
#[path="windows_bgra.rs"]
mod windows_bgra;
#[cfg(all(windows, feature="windows-bgra"))]
#[path="windows_video.rs"]
mod windows_video;
type SendFn = unsafe extern "C" fn(*const u8, usize) -> i32;
type ReadFn = unsafe extern "C" fn(u8, *mut u8, usize) -> usize;
type PixelsFn = unsafe extern "C" fn(*mut u8,usize,*mut u32)->usize;
#[derive(Clone, Copy)]
pub struct Bridge {
    #[cfg(all(target_os="macos", feature="metal-video"))]
    surface: Option<unsafe extern "C" fn(*mut u32, *mut *mut std::ffi::c_void) -> bool>,
    #[cfg(all(target_os="macos", feature="metal-video"))]
    enable_surface: Option<unsafe extern "C" fn(bool)>,
    #[cfg(all(windows, feature="windows-bgra"))]
    packed: Option<windows_bgra::PackedFrames>,
    #[cfg(all(windows, feature="windows-bgra"))]
    textures: Option<windows_video::Textures>,
    pixels: PixelsFn,
    write: SendFn,
    read: ReadFn,
}
#[cfg(all(windows, feature = "windows-bgra"))]
#[derive(Default)]
pub struct VideoDevice(Option<windows::Win32::Graphics::Direct3D11::ID3D11Device>);

#[cfg(all(windows, feature = "windows-bgra"))]
impl VideoDevice {
    pub fn update(&mut self, engine: Option<&Bridge>, device: Option<windows::Win32::Graphics::Direct3D11::ID3D11Device>) {
        // Don't reset a decoder that fell back to memory on an ordinary repaint.
        if self.0 != device {
            self.0 = device;
            self.begin_session(engine);
        }
    }

    pub fn begin_session(&self, engine: Option<&Bridge>) {
        // Snapshot or import failure disables VRAM in the DLL. Retry once before
        // the next connection creates its decoder, even on the same adapter.
        if let Some(engine) = engine { engine.configure_video_device(self.0.as_ref()); }
    }

    pub fn texture(&self, engine: &Bridge) -> Option<([u32; 3], gpui::DirectXVideoFrame)> {
        engine.texture(self.0.as_ref()?)
    }
}

impl Bridge {
    pub fn open() -> Option<Self> {
        let mut path = std::env::current_exe().ok()?;
        path.set_file_name(if cfg!(windows) {
            "dk_engine.dll"
        } else {
            "libdk_engine.dylib"
        });
        // The capture thread lives until process exit. Never unload its code.
        unsafe {
            let lib = Box::leak(Box::new(Library::new(path).ok()?));
            Some(Self {
    #[cfg(all(target_os="macos", feature="metal-video"))]
                surface: lib.get(b"dk_video_surface").ok().map(|sym| *sym),
    #[cfg(all(target_os="macos", feature="metal-video"))]
                enable_surface: lib.get(b"dk_enable_video_surfaces").ok().map(|sym| *sym),
    #[cfg(all(windows, feature="windows-bgra"))]
                packed: windows_bgra::PackedFrames::load(lib),
    #[cfg(all(windows, feature="windows-bgra"))]
                textures: windows_video::Textures::load(lib),
                pixels: *lib.get(b"dk_pixels").ok()?,
                write: *lib.get(b"dk_send").ok()?,
                read: *lib.get(b"dk_read").ok()?,
            })
        }
    }
    // Only used by the packaging preflight. This reports the available ABI,
    // not whether a particular frame will use hardware decoding.
    #[cfg(any(target_os = "macos", windows))]
    pub fn installation_video_path(&self) -> &'static str {
        #[cfg(all(windows, feature = "windows-bgra"))]
        if self.packed.is_some() {
            return if self.textures.is_some() { "d3d11+bgra" } else { "bgra" };
        }
        #[cfg(all(target_os = "macos", feature = "metal-video"))]
        if self.surface.is_some() && self.enable_surface.is_some() {
            return "metal";
        }
        "pixels"
    }

    pub fn send(&self, v: Value) -> bool {
        let b = v.to_string();
        unsafe { (self.write)(b.as_ptr(), b.len()) == 0 }
    }
    pub fn send_file_packet(&self, route:i32, packet:&[u8])->bool {
        use base64::Engine as _;
        route>=0 && packet.len()<=dk_core::transfer::MAX_PACKET &&
            self.send(serde_json::json!({"op":"file","route":route,
                "text":base64::engine::general_purpose::STANDARD.encode(packet)}))
    }

    pub fn file_packet(&self)->Option<(i32,Vec<u8>)> {
        let row=self.take(4)?;
        if !(25..=4+dk_core::transfer::MAX_PACKET).contains(&row.len()){return None}
        let route=i32::from_be_bytes(row[..4].try_into().ok()?);
        (route>=0).then(||(route,row[4..].to_vec()))
    }

    pub fn take(&self, kind: u8) -> Option<Vec<u8>> {
        unsafe {
            let n = (self.read)(kind, std::ptr::null_mut(), 0);
            if n == 0 || n > 134217740 {
                return None;
            }
            let mut b = vec![0; n];
            let m = (self.read)(kind, b.as_mut_ptr(), n);
            if m == 0 || m > n {
                return None;
            }
            b.truncate(m);
            Some(b)
        }
    }

    fn picture_size(&self) -> usize {
        let mut meta = [0; 3];
        let size = unsafe { (self.pixels)(std::ptr::null_mut(), 0, meta.as_mut_ptr()) };
        if size <= 128 * 1024 * 1024 { size } else { 0 }
    }

    #[cfg(all(windows, feature="windows-bgra"))]
    pub fn packed_picture(&self) -> Option<([u32;3], gpui::RenderImage)> {
        self.packed?.take()
    }

    #[cfg(all(windows, feature="windows-bgra"))]
    pub fn configure_video_device(&self, device: Option<&windows::Win32::Graphics::Direct3D11::ID3D11Device>) {
        if let Some(textures) = self.textures { textures.configure(device); }
    }
    #[cfg(all(windows, feature="windows-bgra"))]
    pub fn texture(&self, device: &windows::Win32::Graphics::Direct3D11::ID3D11Device) -> Option<([u32;3], gpui::DirectXVideoFrame)> {
        self.textures?.next(device)
    }

    pub fn picture(&self) -> Option<([u32;3],Vec<u8>)> {
        let n = self.picture_size();
        if n == 0 { return None; }
        let mut meta = [0; 3];
        unsafe {
            let mut frame=Vec::<u8>::with_capacity(n);
            let m=(self.pixels)(frame.as_mut_ptr(),n,meta.as_mut_ptr());
            if m==0 || m>n || u64::from(meta[0])*u64::from(meta[1])!=m as u64/4 || m%4!=0{return None}
            // dk_pixels copies precisely m bytes only on success, even during display switches.
            frame.set_len(m);
            Some((meta,frame))
        }
    }
    #[cfg(all(target_os="macos", feature="metal-video"))]
    pub fn enable_surfaces(&self) {
        if let (Some(enable), Some(_)) = (self.enable_surface, self.surface) { unsafe { enable(gpui::Window::video_surfaces_available()) } }
    }
    #[cfg(all(target_os="macos", feature="metal-video"))]
    pub fn surface(&self) -> Option<([u32;3], core_video::pixel_buffer::CVPixelBuffer)> {
        use core_foundation::base::TCFType;
        let mut meta = [0; 3];
        let mut buffer = std::ptr::null_mut();
        if !unsafe { (self.surface?)(meta.as_mut_ptr(), &mut buffer) } || buffer.is_null() { return None; }
        let image = unsafe { core_video::pixel_buffer::CVPixelBuffer::wrap_under_create_rule(buffer.cast()) };
        if !gpui::Window::video_surfaces_available() {
            if let Some(enable) = self.enable_surface { unsafe { enable(false) } }
            return None;
        }
        Some((meta, image))
    }
    fn has_picture(&self) -> bool {
        #[cfg(all(windows, feature="windows-bgra"))]
        if self.textures.is_some_and(|t| t.pending()) { return true; }
        #[cfg(all(target_os="macos", feature="metal-video"))]
        if self.surface.is_some_and(|f| unsafe { f(std::ptr::null_mut(),std::ptr::null_mut()) }) { return true; }
        self.picture_size() != 0
    }
    pub fn probe_child() -> bool {
        if std::env::args_os().nth(1).as_deref()!=Some(std::ffi::OsStr::new("--preview-codecs")) {return false}
        if let Some(b)=Self::open(){b.send(serde_json::json!({"op":"probe_codecs"}));}
        true
    }
    pub fn detect(&self) -> Option<Value> {
        use std::{process::{Command,Stdio},time::Duration};
        let mut cmd=Command::new(std::env::current_exe().ok()?);
        #[cfg(windows)]
        {use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
        let mut child=cmd.arg("--preview-codecs").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let stdout=child.stdout.take()?;
        let read=std::thread::spawn(move||{
            use std::io::Read;
            let mut out=String::new();
            stdout.take(131072).read_to_string(&mut out).ok()?;
            out.lines().find_map(|l|l.strip_prefix("DK-CODECS ").map(str::to_owned))
        });
        for _ in 0..300 {
            if let Some(status)=child.try_wait().ok()? {
                if !status.success(){return None}
                let text=read.join().ok()??;
                let v:Value=serde_json::from_str(&text).ok()?;
                if !v["ram_decode"].is_array() || !v["ram_encode"].is_array(){return None}
                return self.send(serde_json::json!({"op":"apply_codecs","text":text})).then_some(v)
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _=child.kill();let _=child.wait();None
    }
}

/// A pending redraw owns no pixels. The decoder can supersede a frame until
/// GPUI actually starts building the next scene, even when a window is covered.
#[derive(Default)]
pub struct FrameDemand {
    #[cfg(any(all(windows, feature = "windows-bgra"), test))]
    next_refresh: bool,
    pending_since: Option<std::time::Instant>,
    #[cfg(target_os = "macos")]
    empty_since: Option<std::time::Instant>,
}

impl FrameDemand {
    pub fn request(&mut self, bridge: &Bridge) -> bool {
        if self.pending_since.is_some() { return false; }
        if !bridge.has_picture() {
            #[cfg(target_os = "macos")]
            self.empty_since.get_or_insert_with(std::time::Instant::now);
            return false;
        }
        #[cfg(target_os = "macos")]
        { self.empty_since = None; }
        self.pending_since = Some(std::time::Instant::now());
        true
    }

    /// Continue servicing session events when GPUI defers a queued redraw.
    pub fn poll_interval_ms(&self, now: std::time::Instant) -> u64 {
        if self.pending_since.is_some_and(|at|
            now.saturating_duration_since(at) >= std::time::Duration::from_millis(120)
        ) {
            return 32;
        }
        #[cfg(target_os = "macos")]
        if self.empty_since.is_some_and(|at|
            now.saturating_duration_since(at) >= std::time::Duration::from_millis(250)
        ) {
            return 12;
        }
        2
    }

    /// After importing a high-rate texture, check once at the next display refresh.
    /// An empty read leaves the viewer on its normal polling path.
    #[cfg(any(all(windows, feature = "windows-bgra"), test))]
    pub fn schedule_after_texture(&mut self, fps: u32) -> bool {
        fps > 60 && !std::mem::replace(&mut self.next_refresh, true)
    }

    pub fn take_request(&mut self) -> bool {
        let requested = self.pending_since.take().is_some();
        #[cfg(any(all(windows, feature = "windows-bgra"), test))]
        if std::mem::take(&mut self.next_refresh) { return true; }
        requested
    }

    #[cfg(test)]
    pub fn for_draw(&mut self, bridge: &Bridge) -> Option<([u32; 3], Vec<u8>)> {
        if self.take_request() { bridge.picture() } else { None }
    }
}

#[cfg(test)]
#[path = "../qa/frame_demand.rs"]
mod frame_demand_tests;
