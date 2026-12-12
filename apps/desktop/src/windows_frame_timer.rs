// Windows can round the viewer's short poll interval to a full system timer tick.
#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(milliseconds: u32) -> u32;
    fn timeEndPeriod(milliseconds: u32) -> u32;
}

#[derive(Default)]
pub(super) struct FrameTimer {
    requested: bool,
    acquired: bool,
}

impl FrameTimer {
    pub fn set(&mut self, requested: bool) {
        if requested == self.requested {
            return;
        }
        self.requested = requested;
        if requested {
            self.acquired = unsafe { timeBeginPeriod(1) } == 0;
        } else {
            self.release();
        }
    }

    fn release(&mut self) {
        if std::mem::take(&mut self.acquired) {
            unsafe { timeEndPeriod(1); }
        }
    }
}

impl Drop for FrameTimer {
    fn drop(&mut self) {
        self.release();
    }
}
