// Retain one extra native surface at 160 FPS to absorb sub-frame scheduling jitter.
use std::time::{Duration, Instant};

pub struct SurfaceQueue<K, T> {
    previous: Option<(Instant, T)>,
    latest: Option<(Instant, T)>,
    key: Option<K>,
    high_rate: bool,
}

impl<K: PartialEq, T> SurfaceQueue<K, T> {
    pub const fn new() -> Self {
        Self {
            previous: None,
            latest: None,
            key: None,
            high_rate: false,
        }
    }

    pub fn set_high_rate(&mut self, enabled: bool) {
        self.high_rate = enabled;
        if !enabled {
            self.previous = None;
        }
    }

    pub fn clear(&mut self) {
        self.previous = None;
        self.latest = None;
        self.key = None;
    }

    pub fn offer(&mut self, key: K, frame: T, now: Instant) {
        self.previous = if self.high_rate && self.key.as_ref() == Some(&key) {
            self.latest.take()
        } else {
            None
        };
        self.key = Some(key);
        self.latest = Some((now, frame));
    }

    pub fn next(&mut self, now: Instant) -> Option<&T> {
        if self
            .previous
            .as_ref()
            .is_some_and(|(t, _)| now.saturating_duration_since(*t) > Duration::from_millis(12))
        {
            self.previous = None;
        }
        self.previous
            .as_ref()
            .or(self.latest.as_ref())
            .map(|(_, frame)| frame)
    }

    pub fn take(&mut self, now: Instant) -> Option<T> {
        self.next(now)?;
        self.previous
            .take()
            .or_else(|| self.latest.take())
            .map(|(_, frame)| frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_order_and_freshness() {
        let t = Instant::now();
        let mut q = SurfaceQueue::new();
        q.set_high_rate(true);
        for n in 0..3 {
            q.offer(0, n, t + Duration::from_millis(n * 6));
        }
        let now = t + Duration::from_millis(18);
        assert_eq!(q.next(now), Some(&1));
        assert_eq!(q.take(now), Some(1));
        assert_eq!(q.take(now), Some(2));
        assert_eq!(q.take(now), None);
        q.offer(0, 3, now);
        q.offer(0, 4, now);
        assert_eq!(q.take(now + Duration::from_millis(13)), Some(4));
        assert_eq!(q.take(now), None);
    }

    #[test]
    fn mode_and_monitor_changes_retire_old_frames() {
        let t = Instant::now();
        let mut q = SurfaceQueue::new();
        q.offer(0, 0, t);
        q.offer(0, 1, t);
        assert_eq!(q.take(t), Some(1));
        q.set_high_rate(true);
        q.offer(0, 2, t);
        q.offer(0, 3, t);
        q.offer(1, 4, t);
        assert_eq!(q.take(t), Some(4));
        q.offer(1, 5, t);
        q.offer(1, 6, t);
        q.set_high_rate(false);
        assert_eq!(q.take(t), Some(6));
        q.offer(1, 7, t);
        q.clear();
        assert_eq!(q.take(t), None);
    }
}
