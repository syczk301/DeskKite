use super::{ConnInner, Message, Misc, Subscriber};
use hbb_common::tokio;
use std::{
    io::Cursor,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

extern "C" {
    fn DeskKiteWallpaper(output: *mut u8, capacity: usize, stamp: *mut u64) -> usize;
}

#[derive(Default)]
pub(super) struct Preview {
    last_request: Option<Instant>,
    stamp: Arc<Mutex<u64>>,
}

impl Preview {
    pub(super) fn refresh(
        &mut self,
        mut sender: ConnInner,
        key: hbb_common::sodiumoxide::crypto::box_::PublicKey,
    ) {
        if self
            .last_request
            .is_some_and(|t| t.elapsed() < Duration::from_secs(20))
        {
            return;
        }
        self.last_request = Some(Instant::now());
        let stamp = self.stamp.clone();
        tokio::task::spawn_blocking(move || {
            let Ok(mut previous) = stamp.try_lock() else {
                return;
            };
            let mut current = *previous;
            let mut data = vec![0u8; 24 * 1024 * 1024];
            // The native reader only accepts the current OS wallpaper. The
            // remote request cannot specify a file, display or directory.
            let n = unsafe { DeskKiteWallpaper(data.as_mut_ptr(), data.len(), &mut current) };
            if n == 0 || n > data.len() {
                return;
            }
            if let Some(jpeg) = thumbnail(&data[..n]) {
                let mut misc = Misc::new();
                let sealed = hbb_common::sodiumoxide::crypto::sealedbox::seal(&jpeg, &key);
                misc.set_deskkite_wallpaper(sealed.into());
                let mut msg = Message::new();
                msg.set_misc(misc);
                sender.send(msg.into());
                *previous = current;
            }
        });
    }
}

fn thumbnail(source: &[u8]) -> Option<Vec<u8>> {
    use image::{codecs::jpeg::JpegEncoder, io::Reader, ImageFormat};
    let (w, h) = Reader::with_format(Cursor::new(source), ImageFormat::Jpeg)
        .into_dimensions()
        .ok()?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 40_000_000 {
        return None;
    }
    let img = image::load_from_memory_with_format(source, ImageFormat::Jpeg).ok()?;
    let cw = w.min(h * 5 / 2).max(1);
    let ch = h.min(w * 2 / 5).max(1);
    let cover = img
        .crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch)
        .thumbnail_exact(1200, 480)
        .to_rgb8();
    for quality in [84, 65, 46] {
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, quality)
            .encode_image(&cover)
            .ok()?;
        if bytes.len() <= 256 * 1024 {
            return Some(bytes);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cover_is_bounded_and_never_returns_input_files() {
        assert!(thumbnail(b"not a wallpaper").is_none());
        let mut bytes = Vec::new();
        let img = image::RgbImage::new(320, 640);
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&img)
            .unwrap();
        let cover = thumbnail(&bytes).unwrap();
        assert!(cover.len() <= 256 * 1024);
        let decoded = image::load_from_memory(&cover).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1200, 480));
    }
}
