#[cfg(target_os = "macos")]
impl HwRamDecoder {
    pub fn decode_into_rgb(&mut self, data: &[u8], rgb: &mut ImageRgb) -> ResultType<bool> {
        let argb = match rgb.fmt() {
            ImageFormat::ARGB => true,
            ImageFormat::ABGR => false,
            other => bail!("unsupported Mac decoder output {:?}", other),
        };
        let mut converted = false;
        self.decoder.decode_borrowed(data, |frame| {
            let (w, h) = (frame.width as usize, frame.height as usize);
            let align = rgb.align();
            let stride = (w * 4 + align - 1) & !(align - 1);
            if stride * h > 128 * 1024 * 1024 { return; }
            rgb.raw.resize(stride * h, 0);
            let (y, ys) = frame.y;
            let (u, us) = frame.u_or_uv;
            let rc = unsafe {
                if let Some((v, vs)) = frame.v {
                    let convert = if argb { I420ToARGB } else { I420ToABGR };
                    convert(y.as_ptr(), ys, u.as_ptr(), us, v.as_ptr(), vs,
                        rgb.raw.as_mut_ptr(), stride as i32, frame.width, frame.height)
                } else {
                    let convert = if argb { NV12ToARGB } else { NV12ToABGR };
                    convert(y.as_ptr(), ys, u.as_ptr(), us,
                        rgb.raw.as_mut_ptr(), stride as i32, frame.width, frame.height)
                }
            };
            if rc == 0 {
                rgb.w = w;
                rgb.h = h;
                converted = true;
            }
        }).map_err(|e| anyhow!(e))?;
        Ok(converted)
    }
}
