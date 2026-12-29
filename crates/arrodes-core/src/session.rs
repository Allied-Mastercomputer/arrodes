//! The life of one recording: ready, counting down, running or paused, closing. Each state holds only what it needs, so a
//! recording that is both paused and not started cannot be written down.

use std::time::{Duration, Instant};

/// The states. Time is handed in, never read here, so every step can be tested.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Session {
    #[default]
    Idle,
    Counting {
        until: Instant,
    },
    Running {
        since: Instant,
        /// Recorded before `since`, without the pauses.
        before: Duration,
    },
    Paused {
        recorded: Duration,
    },
    /// The file is being closed.
    Closing,
}

/// What the app has to do after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Nothing,
    Start,
    Pause,
    Resume,
    Finish,
}

impl Session {
    /// Begins the countdown, or starts at once when `countdown` is zero. Only an idle session can begin.
    pub fn begin(&mut self, now: Instant, countdown: Duration) -> Effect {
        if *self != Self::Idle {
            return Effect::Nothing;
        }
        *self = Self::Counting { until: now + countdown };
        self.tick(now)
    }

    /// Starts at once instead of counting on.
    pub fn hurry(&mut self, now: Instant) -> Effect {
        if let Self::Counting { until } = self {
            *until = now;
        }
        self.tick(now)
    }

    /// Moves on when the countdown is over.
    pub fn tick(&mut self, now: Instant) -> Effect {
        match *self {
            Self::Counting { until } if now >= until => {
                *self = Self::Running { since: now, before: Duration::ZERO };
                Effect::Start
            }
            _ => Effect::Nothing,
        }
    }

    /// Nothing is recorded yet although it has begun, as while the person looks for the tab: the time begins only after this.
    pub fn hold_at_the_start(&mut self, now: Instant) {
        match self {
            Self::Running { since, before } => (*since, *before) = (now, Duration::ZERO),
            Self::Paused { recorded } => *recorded = Duration::ZERO,
            Self::Idle | Self::Counting { .. } | Self::Closing => {}
        }
    }

    pub fn toggle_pause(&mut self, now: Instant) -> Effect {
        match *self {
            Self::Running { since, before } => {
                *self = Self::Paused { recorded: before + (now - since) };
                Effect::Pause
            }
            Self::Paused { recorded } => {
                *self = Self::Running { since: now, before: recorded };
                Effect::Resume
            }
            _ => Effect::Nothing,
        }
    }

    /// Ends a recording, or gives up a countdown.
    pub fn stop(&mut self) -> Effect {
        match *self {
            Self::Running { .. } | Self::Paused { .. } => {
                *self = Self::Closing;
                Effect::Finish
            }
            Self::Counting { .. } => {
                *self = Self::Idle;
                Effect::Nothing
            }
            Self::Idle | Self::Closing => Effect::Nothing,
        }
    }

    /// The file is closed, or the start has failed.
    pub fn reset(&mut self) {
        *self = Self::Idle;
    }

    /// Whole seconds left before it starts, counted down to 1.
    #[must_use]
    pub fn countdown(&self, now: Instant) -> Option<u64> {
        match *self {
            Self::Counting { until } => Some((until - now).as_millis().div_ceil(1000).try_into().unwrap_or(u64::MAX)),
            _ => None,
        }
    }

    /// How much is recorded, without the pauses.
    #[must_use]
    pub fn recorded(&self, now: Instant) -> Option<Duration> {
        match *self {
            Self::Running { since, before } => Some(before + (now - since)),
            Self::Paused { recorded } => Some(recorded),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_paused(&self) -> bool {
        matches!(self, Self::Paused { .. })
    }

    #[must_use]
    pub fn is_idle(&self) -> bool {
        *self == Self::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn the_countdown_runs_out_and_recording_starts_once() {
        let start = Instant::now();
        let mut session = Session::default();
        assert_eq!(session.begin(start, 3 * SECOND), Effect::Nothing);
        assert_eq!(session.countdown(start), Some(3));
        assert_eq!(session.tick(start + SECOND * 5 / 2), Effect::Nothing);
        assert_eq!(session.countdown(start + SECOND * 5 / 2), Some(1));
        assert_eq!(session.tick(start + 3 * SECOND), Effect::Start);
        assert_eq!(session.tick(start + 4 * SECOND), Effect::Nothing);
    }

    #[test]
    fn a_pause_is_not_part_of_the_length() {
        let start = Instant::now();
        let mut session = Session::default();
        assert_eq!(session.begin(start, Duration::ZERO), Effect::Start);
        assert_eq!(session.toggle_pause(start + 10 * SECOND), Effect::Pause);
        assert_eq!(session.recorded(start + 60 * SECOND), Some(10 * SECOND));
        assert_eq!(session.toggle_pause(start + 60 * SECOND), Effect::Resume);
        assert_eq!(session.recorded(start + 65 * SECOND), Some(15 * SECOND));
    }

    #[test]
    fn looking_for_the_tab_is_not_part_of_the_length() {
        let start = Instant::now();
        let mut session = Session::default();
        session.begin(start, Duration::ZERO);
        session.hold_at_the_start(start + 20 * SECOND);
        assert_eq!(session.recorded(start + 20 * SECOND), Some(Duration::ZERO));
        assert_eq!(session.recorded(start + 25 * SECOND), Some(5 * SECOND));
        assert_eq!(session.stop(), Effect::Finish);
        session.hold_at_the_start(start + 30 * SECOND);
        assert_eq!(session, Session::Closing);
    }

    #[test]
    fn stopping_a_countdown_records_nothing() {
        let start = Instant::now();
        let mut session = Session::default();
        session.begin(start, 3 * SECOND);
        assert_eq!(session.stop(), Effect::Nothing);
        assert!(session.is_idle());
        assert_eq!(session.stop(), Effect::Nothing);
    }

    #[test]
    fn a_recording_that_is_closing_cannot_be_started_or_stopped_again() {
        let start = Instant::now();
        let mut session = Session::default();
        session.begin(start, Duration::ZERO);
        assert_eq!(session.stop(), Effect::Finish);
        assert_eq!(session.stop(), Effect::Nothing);
        assert_eq!(session.begin(start, Duration::ZERO), Effect::Nothing);
        session.reset();
        assert_eq!(session.begin(start, Duration::ZERO), Effect::Start);
    }
}
