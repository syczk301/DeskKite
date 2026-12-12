// Per-display counter shared by the decoder and the session statistics timer.
#[derive(Default)]
struct DecodedFrames(std::sync::atomic::AtomicUsize);

impl DecodedFrames {
    fn record(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn take_fps(&self, elapsed_ms: u128) -> i32 {
        debug_assert!(elapsed_ms > 0);
        let frames = self.0.swap(0, std::sync::atomic::Ordering::Relaxed);
        ((frames as u128 * 1000 / elapsed_ms).min(i32::MAX as u128)) as i32
    }
}

#[cfg(test)]
mod decoded_frames_tests {
    use super::DecodedFrames;
    use std::sync::{atomic::Ordering, Barrier};

    #[test]
    fn rate_uses_elapsed_time_and_starts_a_new_interval() {
        let counter = DecodedFrames::default();
        for _ in 0..240 { counter.record(); }
        assert_eq!(counter.take_fps(1500), 160);
        assert_eq!(counter.take_fps(1000), 0);
        counter.record();
        assert_eq!(counter.take_fps(i32::MAX as u128 + 500), 0);
        counter.0.store(usize::MAX, Ordering::Relaxed);
        assert_eq!(counter.take_fps(1000), i32::MAX);
    }

    #[test]
    fn samples_account_for_every_concurrent_decode() {
        let counter = DecodedFrames::default();
        let ready = Barrier::new(2);
        std::thread::scope(|scope| {
            let producer = scope.spawn(|| {
                ready.wait();
                for _ in 0..400_000 { counter.record(); }
            });
            ready.wait();
            let mut total = 0;
            while !producer.is_finished() {
                total += counter.take_fps(1000);
                std::thread::yield_now();
            }
            producer.join().unwrap();
            assert_eq!(total + counter.take_fps(1000), 400_000);
        });
    }
}
