use gpui::{App, RenderImage};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct FrameCache {
    scene_image: Option<Arc<RenderImage>>,
}

impl FrameCache {
    pub(crate) fn update_scene(&mut self, next: Option<&Arc<RenderImage>>, cx: &mut App) {
        if self.scene_image.as_ref().map(|image| image.id) == next.map(|image| image.id) {
            return;
        }
        if let Some(old) = std::mem::replace(&mut self.scene_image, next.cloned()) {
            // Called while building the new scene. The old scene can be presented
            // until this draw completes and the active window returns to App.
            cx.defer(move |app| app.drop_image(old, None));
        }
    }
}
