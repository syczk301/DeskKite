use gpui::{DevicePixels, ImageId, RenderImage, Size};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) enum VideoImage {
    Pixels(Arc<RenderImage>),
    #[cfg(all(windows, feature="windows-bgra"))]
    DirectX(gpui::DirectXVideoFrame, ImageId),
    #[cfg(all(target_os = "macos", feature = "metal-video"))]
    Surface(core_video::pixel_buffer::CVPixelBuffer, ImageId),
}

impl VideoImage {
    pub fn pixels(&self) -> Option<&Arc<RenderImage>> {
        match self {
            Self::Pixels(image) => Some(image),
            #[cfg(all(windows, feature="windows-bgra"))]
            Self::DirectX(..) => None,
            #[cfg(all(target_os = "macos", feature = "metal-video"))]
            Self::Surface(..) => None,
        }
    }
    pub fn id(&self) -> ImageId {
        match self {
            Self::Pixels(image) => image.id,
            #[cfg(all(windows, feature="windows-bgra"))]
            Self::DirectX(_, id) => *id,
            #[cfg(all(target_os = "macos", feature = "metal-video"))]
            Self::Surface(_, id) => *id,
        }
    }
    pub fn size(&self) -> Size<DevicePixels> {
        match self {
            Self::Pixels(image) => image.size(0),
            #[cfg(all(windows, feature="windows-bgra"))]
            Self::DirectX(frame, _) => frame.size(),
            #[cfg(all(target_os = "macos", feature = "metal-video"))]
            Self::Surface(buffer, _) => gpui::size(DevicePixels(buffer.get_width() as i32), DevicePixels(buffer.get_height() as i32)),
        }
    }
}
