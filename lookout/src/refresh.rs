use std::time::{Duration, Instant};

pub const MIN_GAP: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub struct Throttle {
    last: Option<Instant>,
}

impl Throttle {
    pub fn should_run(&mut self, now: Instant) -> bool {
        if self
            .last
            .is_some_and(|last| now.duration_since(last) < MIN_GAP)
        {
            return false;
        }
        self.last = Some(now);
        true
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refresh_within_five_seconds_is_skipped() {
        let t0 = Instant::now();
        let mut t = Throttle::default();
        assert!(t.should_run(t0));
        assert!(!t.should_run(t0 + Duration::from_millis(4999)));
        assert!(t.should_run(t0 + Duration::from_secs(5)));
        assert!(!t.should_run(t0 + Duration::from_secs(6)));
    }

    #[test]
    fn reset_lets_the_next_refresh_run() {
        let t0 = Instant::now();
        let mut t = Throttle::default();
        assert!(t.should_run(t0));
        t.reset();
        assert!(t.should_run(t0 + Duration::from_secs(1)));
    }
}
