use gpui::{ImageId, ObjectFit, canvas, prelude::*};
use crate::video_image::VideoImage;
use std::{
    cell::RefCell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

// The paint callback and the viewer ticker both run on GPUI's foreground thread.
#[derive(Clone, Default)]
pub(crate) struct DrawingRate(Rc<RefCell<Sample>>);

#[derive(Default)]
struct Sample {
    since: Option<Instant>,
    last_image: Option<ImageId>,
    last_change: Option<Instant>,
    longest_hold: Duration,
    hold_ms: Option<f64>,
    new_images: u32,
    fps: Option<u32>,
}

impl DrawingRate {
    fn painted(&self, id: ImageId, now: Instant) {
        let mut sample = self.0.borrow_mut();
        if sample.last_image != Some(id) {
            if let (Some(start), Some(last)) = (sample.since, sample.last_change) {
                let gap = now.saturating_duration_since(last.max(start));
                sample.longest_hold = sample.longest_hold.max(gap);
            }
            sample.last_change = Some(now);
        }
        if sample.since.is_none() {
            sample.since = Some(now);
            sample.last_image = Some(id);
        } else if sample.last_image != Some(id) {
            sample.last_image = Some(id);
            sample.new_images += 1;
        }
    }

    #[cfg(any(windows, test))]
    pub(crate) fn recent_motion(&self, now: Instant) -> bool {
        self.0.borrow().last_change.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(1))
    }

    pub(crate) fn fps(&self) -> Option<u32> {
        self.0.borrow().fps
    }

    pub(crate) fn longest_hold_ms(&self) -> Option<f64> {
        self.0.borrow().hold_ms
    }

    pub(crate) fn advance(&self, now: Instant) -> bool {
        let mut sample = self.0.borrow_mut();
        let Some(start) = sample.since else {
            return false;
        };
        let elapsed = now.saturating_duration_since(start);
        if elapsed < Duration::from_secs(1) {
            return false;
        }
        let previous = (sample.fps, sample.hold_ms);
        if elapsed > Duration::from_secs(3) {
            // A sleeping or suspended ticker cannot supply a recent interval.
            *sample = Sample::default();
        } else {
            // Count the tail even if the last frame is still on screen. A
            // hold across two sampling windows contributes only its overlap.
            let tail = now.saturating_duration_since(sample.last_change.unwrap_or(start).max(start));
            let hold = sample.longest_hold.max(tail);
            sample.hold_ms = Some((hold.as_secs_f64() * 10_000.0).round() / 10.0);
            sample.longest_hold = Duration::ZERO;
            sample.fps = Some((sample.new_images as f64 / elapsed.as_secs_f64()).round() as u32);
            sample.since = Some(now);
            sample.new_images = 0;
        }
        previous != (sample.fps, sample.hold_ms)
    }

    pub(crate) fn video(&self, frame: Arc<VideoImage>) -> impl IntoElement + use<> {
        let meter = self.clone();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let fitted = ObjectFit::Contain.get_bounds(bounds, frame.size());
                let id = frame.id();
                let painted = match frame.as_ref() {
                    #[cfg(all(windows, feature="windows-bgra"))]
                    VideoImage::DirectX(frame, _) => {
                        window.paint_video_frame(fitted, frame.clone());
                        true
                    }
                    VideoImage::Pixels(image) => window.paint_image(fitted, Default::default(), image.clone(), 0, false).is_ok(),
                    #[cfg(all(target_os="macos", feature="metal-video"))]
                    VideoImage::Surface(surface, _) => {
                        window.paint_video_surface(fitted, surface.clone());
                        true
                    }
                };
                if painted { meter.painted(id, Instant::now()); }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_distinct_paints_and_uses_elapsed_time() {
        let meter = DrawingRate::default();
        let t = Instant::now();
        assert!(!meter.advance(t));
        for i in 0..=90 {
            let at = t + Duration::from_millis(i * 16);
            meter.painted(ImageId(i as usize), at);
            meter.painted(ImageId(i as usize), at);
        }
        assert!(meter.advance(t + Duration::from_millis(1500)));
        assert_eq!(meter.fps(), Some(60));
        assert!(meter.advance(t + Duration::from_millis(2500)));
        assert_eq!(meter.fps(), Some(0));
        assert!(!meter.advance(t + Duration::from_millis(3500)));
    }

    #[test]
    fn idle_or_repeated_image_does_not_keep_the_fast_timer_running() {
        let meter = DrawingRate::default();
        let start = Instant::now();
        assert!(!meter.recent_motion(start));
        meter.painted(ImageId(1), start);
        let later = start + Duration::from_secs(1);
        assert!(meter.recent_motion(start));
        meter.painted(ImageId(1), later);
        assert!(!meter.recent_motion(later));
        meter.painted(ImageId(2), later);
        assert!(meter.recent_motion(later));
    }

    #[test]
    fn reports_holds_between_distinct_images_including_window_edges() {
        let meter = DrawingRate::default();
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        assert_eq!(meter.longest_hold_ms(), None);
        for (id, t) in [(0, 0), (1, 80), (1, 400), (2, 650), (3, 900)] {
            meter.painted(ImageId(id), ms(t));
        }
        assert!(meter.advance(ms(1000)));
        assert_eq!(meter.longest_hold_ms(), Some(570.0));
        meter.painted(ImageId(4), ms(1250));
        assert!(meter.advance(ms(2000)));
        assert_eq!(meter.longest_hold_ms(), Some(750.0));
        assert!(meter.advance(ms(3000)));
        assert_eq!(meter.longest_hold_ms(), Some(1000.0));
        assert!(meter.advance(ms(6500)));
        assert_eq!(meter.longest_hold_ms(), None);
    }

    #[test]
    fn suspended_or_replaced_stream_starts_without_a_reading() {
        let old = DrawingRate::default();
        let t = Instant::now();
        old.painted(ImageId(1), t);
        old.advance(t + Duration::from_secs(1));
        let new = DrawingRate::default();
        old.painted(ImageId(2), t + Duration::from_secs(2));
        assert_eq!(new.fps(), None);
        assert!(old.advance(t + Duration::from_secs(5)));
        assert_eq!(old.fps(), None);
        assert!(!old.advance(t + Duration::from_secs(6)));
    }
}
