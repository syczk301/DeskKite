"""Add D3D11 video surfaces to the private, hash-pinned GPUI build."""
from pathlib import Path

HERE = Path(__file__).resolve().parent

def apply(gpui: Path):
    def replace(file, old, new):
        path = gpui / "src" / file
        source = path.read_bytes()
        before = old.encode()
        if source.count(before) != 1:
            raise RuntimeError("Unexpected GPUI video surface code in " + file)
        path.write_bytes(source.replace(before, new.encode()))

    surface = "#[derive(Clone, Debug)]\npub(crate) struct PaintSurface {"
    replace("scene.rs", surface, '#[cfg(windows)]\n' +
            (HERE / "windows_surface.rs").read_text(encoding="utf8").replace(
                "impl DirectXVideoFrame {", "#[cfg(windows)]\nimpl DirectXVideoFrame {") +
            "\n" + surface + """
    #[cfg(windows)]
    pub frame: DirectXVideoFrame,
    #[cfg(windows)]
    pub opacity: f32,""")
    specs = "    fn gpu_specs(&self) -> Option<GpuSpecs>;"
    device = "Option<::windows::Win32::Graphics::Direct3D11::ID3D11Device>"
    replace("platform.rs", specs, specs + "\n    #[cfg(windows)]\n    fn video_device(&self) -> " +
            device + " { None }")
    specs = "    fn gpu_specs(&self) -> Option<GpuSpecs> {"
    replace("platform/windows/window.rs", specs, "    fn video_device(&self) -> " +
            device + " { Some(self.0.state.borrow().renderer.video_device()) }\n\n" + specs)
    anchor = "    /// Removes an image from the sprite atlas."
    replace("window.rs", anchor, """    /// D3D11 device currently backed by this window.
    #[cfg(windows)]
    pub fn video_device(&self) -> """ + device + """ { self.platform_window.video_device() }

    /// Paint a shared video frame in scene order, respecting the current clip and opacity.
    #[cfg(windows)]
    pub fn paint_video_frame(&mut self, bounds: Bounds<Pixels>, frame: crate::DirectXVideoFrame) {
        self.invalidator.debug_assert_paint();
        let scale = self.scale_factor();
        self.next_frame.scene.insert_primitive(crate::PaintSurface {
            order: 0, bounds: bounds.scale(scale),
            content_mask: self.content_mask().scale(scale),
            opacity: self.element_opacity(), frame,
        });
    }

""" + anchor)
    old_draw = """    fn draw_surfaces(&mut self, surfaces: &[PaintSurface]) -> Result<()> {
        if surfaces.is_empty() {
            return Ok(());
        }
        Ok(())
    }"""
    replace("platform/windows/directx_renderer.rs", old_draw,
            "    pub(crate) fn video_device(&self) -> ID3D11Device { self.devices.device.clone() }\n\n" +
            (HERE / "windows_draw_surface.rs").read_text(encoding="utf8").rstrip())
