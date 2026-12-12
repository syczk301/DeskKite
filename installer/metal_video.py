"""Teach the pinned GPUI Metal surface renderer about decoder NV12 ranges."""
from pathlib import Path


def apply(gpui: Path):
    renderer = gpui / "src/platform/mac/metal_renderer.rs"
    shaders = renderer.with_name("shaders.metal")
    before = renderer.read_text()
    original_shader = shaders.read_text()
    src = before
    def replace(a, b):
        nonlocal src
        if src.count(a) != 1:
            raise ValueError("Unexpected GPUI Metal source: " + a[:60])
        src = src.replace(a, b)

    replace("        surfaces: &[PaintSurface],", "        surfaces: &[PaintSurface],\n        command_buffer: &metal::CommandBufferRef,")
    replace("self.draw_surfaces(\n                    surfaces,", "self.draw_surfaces(\n                    surfaces,\n                    command_buffer,")
    a = src.index("            assert_eq!(\n                surface.image_buffer.get_pixel_format()")
    b = src.index("            let y_texture", a)
    src = src[:a] + '''            use core_video::{buffer::CVBufferGetAttachment, image_buffer::*, pixel_buffer::*};
            let buffer = surface.image_buffer.as_concrete_TypeRef();
            let (ys, cs) = match surface.image_buffer.get_pixel_format() {
                kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange => (255.0 / 219.0, 255.0 / 224.0),
                kCVPixelFormatType_420YpCbCr8BiPlanarFullRange => (1.0, 1.0),
                _ => continue,
            };
            let (kr, kb) = unsafe {
                let value = CVBufferGetAttachment(buffer.cast(), kCVImageBufferYCbCrMatrixKey, ptr::null_mut());
                let is = |key| !value.is_null() && core_foundation::base::CFEqual(value, key) != 0;
                if is(kCVImageBufferYCbCrMatrix_ITU_R_709_2.cast()) { (0.2126, 0.0722) }
                else if is(kCVImageBufferYCbCrMatrix_ITU_R_2020.cast()) { (0.2627, 0.0593) }
                else { (0.299, 0.114) }
            };
            let color: [f32; 4] = [kr, kb, ys, cs];
            command_encoder.set_fragment_bytes(0, mem::size_of_val(&color) as u64, color.as_ptr().cast());
''' + src[b:]
    replace("pixel_buffer::kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,", "")
    a = src.index("            let y_texture = self", a)
    b = src.index("            unsafe {\n                let buffer_contents", a)
    block = src[a:b].replace("let y_texture = self", "let Ok(y_texture) = self").replace("let cb_cr_texture = self", "let Ok(cb_cr_texture) = self").replace(")\n                .unwrap();", ") else { continue };")
    fail = "{ crate::Window::disable_video_surfaces(); continue };"
    block = block.replace("{ continue };", fail)
    start = block.index("            // let y_texture = y_texture.get_texture()")
    block = block[:start] + """            unsafe {
                let y = CVMetalTextureGetTexture(y_texture.as_concrete_TypeRef());
                let uv = CVMetalTextureGetTexture(cb_cr_texture.as_concrete_TypeRef());
                if y.is_null() || uv.is_null() {
                    crate::Window::disable_video_surfaces();
                    continue;
                }
                command_encoder.set_fragment_texture(SurfaceInputIndex::YTexture as u64, Some(metal::TextureRef::from_ptr(y.cast())));
                command_encoder.set_fragment_texture(SurfaceInputIndex::CbCrTexture as u64, Some(metal::TextureRef::from_ptr(uv.cast())));
            }
"""
    block += '''            // Core Video can recycle the IOSurface when its wrappers are released.
            // Metal is asynchronous: keep both views and the decoder buffer through completion.
            let source = surface.image_buffer.clone();
            let done = ConcreteBlock::new(move |_| { let _ = (&source, &y_texture, &cb_cr_texture); }).copy();
            command_buffer.add_completed_handler(&done);

'''
    src = src[:a] + block + src[b:]
    a = original_shader.index("                                 texture2d<float> y_texture", original_shader.index("fragment float4 surface_fragment"))
    b = original_shader.index("\n}", a)
    shader = original_shader[:a] + '''                                 constant float4 &color [[buffer(0)]],
                                 texture2d<float> y_texture [[texture(SurfaceInputIndex_YTexture)]],
                                 texture2d<float> cb_cr_texture [[texture(SurfaceInputIndex_CbCrTexture)]]) {
  constexpr sampler s(mag_filter::linear, min_filter::linear);
  float kr = color.x, kb = color.y, kg = 1.0f - kr - kb;
  float y = (y_texture.sample(s, input.texture_position).r - (color.z > 1.0f ? 16.0f / 255.0f : 0.0f)) * color.z;
  float2 uv = (cb_cr_texture.sample(s, input.texture_position).rg - 128.0f / 255.0f) * color.w;
  float r = y + 2.0f * (1.0f - kr) * uv.y;
  float b = y + 2.0f * (1.0f - kb) * uv.x;
  return float4(r, (y - kr*r - kb*b) / kg, b, 1.0f);''' + original_shader[b:]
    assert before == renderer.read_text() and original_shader == shaders.read_text()
    window = gpui / "src/window.rs"
    original_window = window.read_text()
    anchor = "    /// Paint a surface into the scene for the next frame at the current z-index."
    if original_window.count(anchor) != 1:
        raise ValueError("Unexpected GPUI surface API")
    api = """    #[cfg(target_os = "macos")]
    fn failed_video_surface() -> &'static std::sync::atomic::AtomicBool {
        static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        &FAILED
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn disable_video_surfaces() {
        Self::failed_video_surface().store(true, std::sync::atomic::Ordering::Release);
    }

    /// Whether Core Video textures can still be submitted to this renderer.
    #[cfg(target_os = "macos")]
    pub fn video_surfaces_available() -> bool {
        !Self::failed_video_surface().load(std::sync::atomic::Ordering::Acquire)
    }

    /// Paint an NV12 video frame using the patched, range-aware Metal renderer.
    #[cfg(target_os = "macos")]
    pub fn paint_video_surface(&mut self, bounds: Bounds<Pixels>, image_buffer: CVPixelBuffer) {
        self.paint_surface(bounds, image_buffer);
    }

"""
    assert original_window == window.read_text()
    window.write_text(original_window.replace(anchor, api + anchor))
    renderer.write_text(src)
    shaders.write_text(shader)
