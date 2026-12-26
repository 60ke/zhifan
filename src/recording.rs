//! Recording is opt-in and process-local. A timeout can only stop recording.
use chrono::{DateTime, Local};
use std::time::{Duration, Instant, SystemTime};

pub const LIMITS: [(u8, &str); 3] = [(1, "1 分钟"), (15, "15 分钟"), (60, "1 小时")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Start,
    Minutes(u8),
    Pause,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Session {
    Paused,
    Continuous,
    Timed {
        monotonic: Instant,
        wall: SystemTime,
    },
}

impl Session {
    pub fn active(self) -> bool {
        self != Self::Paused
    }

    pub fn button(self) -> Action {
        if self.active() {
            Action::Pause
        } else {
            Action::Start
        }
    }

    pub fn next(self, action: Action) -> Self {
        // A delayed tray or window event must not turn a pause into a start,
        // or extend a timed session by replaying its original start command.
        match action {
            Action::Pause => Self::Paused,
            _ if self.active() => self,
            Action::Start => Self::Continuous,
            Action::Minutes(n) => {
                let duration = Duration::from_secs(u64::from(n) * 60);
                Self::Timed {
                    monotonic: Instant::now() + duration,
                    wall: SystemTime::now() + duration,
                }
            }
        }
    }

    pub fn expired(self) -> bool {
        matches!(self, Self::Timed { .. }) && self.expired_at(Instant::now(), SystemTime::now())
    }

    // Some monotonic clocks stop during suspend. Neither sleep nor a clock
    // rollback should grant a longer recording window.
    fn expired_at(self, tick: Instant, now: SystemTime) -> bool {
        matches!(self,Self::Timed{monotonic,wall} if tick>=monotonic || now>=wall)
    }

    pub fn end_time(self) -> Option<String> {
        let Self::Timed { wall, .. } = self else {
            return None;
        };
        Some(DateTime::<Local>::from(wall).format("%H:%M:%S").to_string())
    }

    pub fn label(self) -> String {
        match self.end_time() {
            Some(end) => format!("记录至 {end}"),
            None if self.active() => "记录中".into(),
            None => "已暂停".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn either_clock_ends_a_session_at_the_boundary() {
        let session = Session::Paused.next(Action::Minutes(1));
        let Session::Timed { monotonic, wall } = session else {
            panic!()
        };
        let early = Duration::from_millis(1);
        assert!(!session.expired_at(monotonic - early, wall - early));
        assert!(session.expired_at(monotonic, wall - early));
        assert!(session.expired_at(monotonic - early, wall));
        assert!(session.expired_at(monotonic, wall));
    }
    #[test]
    fn repeated_commands_do_not_toggle_or_extend() {
        let timed = Session::Paused.next(Action::Minutes(15));
        assert_eq!(timed.next(Action::Start), timed);
        assert_eq!(timed.next(Action::Minutes(60)), timed);
        assert_eq!(
            timed.next(Action::Pause).next(Action::Pause),
            Session::Paused
        );
        assert_eq!(Session::Paused.next(Action::Start), Session::Continuous);
        assert!(!Session::Continuous.expired());
    }
}
