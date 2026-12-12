// One outstanding echo per authenticated viewer. A reliable stream can hide
// packet loss, so report missed deadlines separately from WebRTC probe loss.
#[derive(Default)]
struct RouteProbe {
    sent: bool,
    serial: i64,
    pending: Option<(i64, Instant)>,
    outcomes: std::collections::VecDeque<bool>,
}

impl RouteProbe {
    const DEADLINE: Duration = Duration::from_secs(2);

    fn record(&mut self, late: bool) {
        if self.outcomes.len() == 40 {
            self.outcomes.pop_front();
        }
        self.outcomes.push_back(late);
    }

    fn begin(&mut self, now: Instant) -> Option<Message> {
        if let Some((_, start)) = self.pending {
            if now.saturating_duration_since(start) < Self::DEADLINE {
                return None;
            }
            self.record(true);
        }
        self.serial = self.serial.checked_add(1).unwrap_or(1);
        self.pending = Some((self.serial, now));
        self.sent = false;
        let mut msg = Message::new();
        msg.set_test_delay(TestDelay {
            from_client: true,
            time: self.serial,
            ..Default::default()
        });
        Some(msg)
    }

    fn release(&mut self, msg: &Message, now: Instant) -> bool {
        let Some((id, start)) = self.pending else {
            return false;
        };
        if self.sent || now.saturating_duration_since(start) >= Self::DEADLINE {
            return false;
        }
        let mut expected = Message::new();
        expected.set_test_delay(TestDelay {
            from_client: true,
            time: id,
            ..Default::default()
        });
        self.sent = msg == &expected;
        self.sent
    }

    fn reply(&mut self, probe: &TestDelay, now: Instant) {
        let Some((id, start)) = self.pending else {
            return;
        };
        if !self.sent || !probe.from_client || id != probe.time {
            return;
        }
        self.pending = None;
        self.record(now.saturating_duration_since(start) >= Self::DEADLINE);
    }

    fn tenths(&self) -> Option<usize> {
        let n = self.outcomes.len();
        if n < 4 {
            return None;
        }
        let missed = self.outcomes.iter().filter(|late| **late).count();
        Some((missed * 1000 + n / 2) / n)
    }
}

#[cfg(test)]
mod preview_route_tests {
    use super::*;

    #[test]
    fn late_echoes_duplicates_and_window_rollover() {
        let mut probe = RouteProbe::default();
        let start = Instant::now();
        let first_msg = probe.begin(start).unwrap();
        let first = first_msg.test_delay().clone();
        probe.reply(&first, start);
        assert!(probe.release(&first_msg, start));
        assert!(!probe.release(&first_msg, start));
        assert!(first.from_client);
        assert!(probe.begin(start + Duration::from_millis(1999)).is_none());
        let t = start + RouteProbe::DEADLINE;
        let second_msg = probe.begin(t).unwrap();
        let second = second_msg.test_delay().clone();
        assert!(!probe.release(&first_msg, t));
        assert!(probe.release(&second_msg, t));
        probe.reply(&first, t);
        assert!(probe.pending.is_some());
        let mut wrong_direction = second.clone();
        wrong_direction.from_client = false;
        probe.reply(&wrong_direction, t);
        assert!(probe.pending.is_some());
        probe.reply(&second, t);
        probe.reply(&second, t);
        assert_eq!(probe.outcomes.len(), 2);
        let third = probe.begin(t).unwrap();
        assert!(probe.release(&third, t));
        probe.reply(third.test_delay(), t + RouteProbe::DEADLINE);
        assert_eq!(probe.tenths(), None);
        for i in 0..40 {
            let at = t + Duration::from_secs(3 + i);
            let msg = probe.begin(at).unwrap();
            assert!(probe.release(&msg, at));
            probe.reply(msg.test_delay(), at + Duration::from_millis(10));
            if i == 0 {
                assert_eq!(probe.tenths(), Some(500));
            }
        }
        assert_eq!(probe.outcomes.len(), 40);
        assert_eq!(probe.tenths(), Some(0));
        assert_eq!(RouteProbe::default().tenths(), None);
    }
}
