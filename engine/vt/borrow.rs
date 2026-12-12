// FFmpeg owns the planes. Their lifetime ends as soon as the callback returns.
#[cfg(target_os = "macos")]
pub struct BorrowedYuv<'a> {
    pub width: i32,
    pub height: i32,
    pub y: (&'a [u8], i32),
    pub u_or_uv: (&'a [u8], i32),
    pub v: Option<(&'a [u8], i32)>,
}

#[cfg(target_os = "macos")]
impl Decoder {
    pub fn decode_borrowed<F>(&mut self, packet: &[u8], consume: F) -> Result<bool, i32>
    where
        F: FnMut(BorrowedYuv<'_>),
    {
        unsafe extern "C" fn receive<F: FnMut(BorrowedYuv<'_>)>(
            context: *const c_void, w: c_int, h: c_int, fmt: c_int,
            strides: *mut c_int, planes: *mut *mut u8, _: c_int,
        ) {
            let state = &mut *(context as *mut (F, Option<Box<dyn std::any::Any + Send>>));
            if state.1.is_some() { return; }
            if !(1..=16384).contains(&w) || !(1..=16384).contains(&h)
                || w as i64 * h as i64 * 4 > 128 * 1024 * 1024
                || planes.is_null() || strides.is_null() { return; }
            let nv12 = fmt == AVPixelFormat::AV_PIX_FMT_NV12 as i32;
            if !nv12 && fmt != AVPixelFormat::AV_PIX_FMT_YUV420P as i32 { return; }

            let plane = |i, rows: usize, row_size: usize| {
                let stride = *strides.add(i);
                let ptr = *planes.add(i);
                if ptr.is_null() || stride < row_size as i32 { return None; }
                // Padding after the last row is not part of the borrowed slice.
                let n = (stride as usize).checked_mul(rows - 1)?.checked_add(row_size)?;
                if n > isize::MAX as usize { return None; }
                Some((from_raw_parts(ptr, n), stride))
            };
            let cw = (w as usize + 1) / 2;
            let ch = (h as usize + 1) / 2;
            let Some(y) = plane(0, h as usize, w as usize) else { return };
            let Some(u_or_uv) = plane(1, ch, if nv12 { cw * 2 } else { cw }) else { return };
            let v = if nv12 { None } else {
                let Some(v) = plane(2, ch, cw) else { return };
                Some(v)
            };
            if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                (state.0)(BorrowedYuv { width: w, height: h, y, u_or_uv, v });
            })) { state.1 = Some(panic); }
        }
        let mut state: (F, Option<Box<dyn std::any::Any + Send>>) = (consume, None);
        let len = i32::try_from(packet.len()).map_err(|_| -1)?;
        let rc = unsafe { super::ffmpeg_ram_decode_borrowed(self.codec, packet.as_ptr(), len,
            (&mut state as *mut (F, Option<Box<dyn std::any::Any + Send>>)).cast(), Some(receive::<F>)) };
        if let Some(panic) = state.1 { std::panic::resume_unwind(panic); }
        if rc < 0 { Err(rc) } else { Ok(rc > 0) }
    }
}
