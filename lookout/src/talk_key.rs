use std::time::{Duration, Instant};

pub const DOUBLE_PRESS: Duration = Duration::from_millis(400);

#[derive(Debug, PartialEq)]
pub enum Action {
    Start,
    Stop,
    /// Call `waited` after `DOUBLE_PRESS`.
    Wait,
    Nothing,
}

/// Holding the key listens until it is released. A double press listens until the next press.
#[derive(Default)]
pub enum TalkKey {
    #[default]
    Idle,
    Held(Instant),
    Tapped(Instant),
    HandsFree,
}

impl TalkKey {
    pub fn pressed(&mut self, now: Instant) -> Action {
        let (next, action) = match self {
            TalkKey::Idle => (TalkKey::Held(now), Action::Start),
            TalkKey::Held(_) => return Action::Nothing,
            TalkKey::Tapped(_) => (TalkKey::HandsFree, Action::Nothing),
            TalkKey::HandsFree => (TalkKey::Idle, Action::Stop),
        };
        *self = next;
        action
    }

    pub fn released(&mut self, now: Instant) -> Action {
        let TalkKey::Held(since) = *self else {
            return Action::Nothing;
        };
        if now - since < DOUBLE_PRESS {
            *self = TalkKey::Tapped(now);
            Action::Wait
        } else {
            *self = TalkKey::Idle;
            Action::Stop
        }
    }

    pub fn waited(&mut self, now: Instant) -> Action {
        match *self {
            // A wait that began before a newer tap ends too early for it.
            TalkKey::Tapped(at) if now - at >= DOUBLE_PRESS => {
                *self = TalkKey::Idle;
                Action::Stop
            }
            _ => Action::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn holding_listens_until_the_release() {
        let (mut key, t) = (TalkKey::default(), Instant::now());
        assert_eq!(key.pressed(t), Action::Start);
        assert_eq!(key.released(at(t, 2000)), Action::Stop);
        assert_eq!(key.pressed(at(t, 2100)), Action::Start);
    }

    #[test]
    fn a_double_press_listens_until_the_next_press() {
        let (mut key, t) = (TalkKey::default(), Instant::now());
        assert_eq!(key.pressed(t), Action::Start);
        assert_eq!(key.released(at(t, 100)), Action::Wait);
        assert_eq!(key.pressed(at(t, 250)), Action::Nothing);
        assert_eq!(key.released(at(t, 350)), Action::Nothing);
        assert_eq!(key.waited(at(t, 500)), Action::Nothing);
        assert_eq!(key.pressed(at(t, 60_000)), Action::Stop);
        assert_eq!(key.released(at(t, 60_100)), Action::Nothing);
        assert_eq!(key.pressed(at(t, 60_200)), Action::Start);
    }

    #[test]
    fn one_tap_stops_after_the_wait() {
        let (mut key, t) = (TalkKey::default(), Instant::now());
        key.pressed(t);
        assert_eq!(key.released(at(t, 100)), Action::Wait);
        assert_eq!(key.waited(at(t, 500)), Action::Stop);
        assert_eq!(key.pressed(at(t, 600)), Action::Start);
    }

    #[test]
    fn an_old_wait_does_not_end_a_newer_tap() {
        let (mut key, t) = (TalkKey::default(), Instant::now());
        key.pressed(t);
        key.released(at(t, 50));
        key.pressed(at(t, 100));
        key.pressed(at(t, 200));
        key.pressed(at(t, 300));
        assert_eq!(key.released(at(t, 350)), Action::Wait);
        assert_eq!(key.waited(at(t, 450)), Action::Nothing);
        assert_eq!(key.waited(at(t, 750)), Action::Stop);
    }
}
