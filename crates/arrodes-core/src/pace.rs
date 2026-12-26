//! How often the pictures of a recording are written.

use std::time::Duration;

/// Lets a picture through when its time has come. A screen may change far more often than a video shows.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    every: Duration,
    last: Option<Duration>,
}

impl Pace {
    #[must_use]
    pub fn new(fps: u32) -> Self {
        // a little early, else a screen that is just as fast would lose every second picture
        Self { every: Duration::from_secs(1) / fps.max(1) * 9 / 10, last: None }
    }

    /// `now` is the time since any fixed moment.
    #[must_use]
    pub fn is_due(&self, now: Duration) -> bool {
        self.last.is_none_or(|last| now.saturating_sub(last) >= self.every)
    }

    pub fn written(&mut self, now: Duration) {
        self.last = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(source: u64, fps: u32) -> usize {
        let mut pace = Pace::new(fps);
        let all =
            (0..source).map(|i| Duration::from_secs(1) * u32::try_from(i).unwrap() / u32::try_from(source).unwrap());
        all.filter(|now| {
            let due = pace.is_due(*now);
            if due {
                pace.written(*now);
            }
            due
        })
        .count()
    }

    #[test]
    fn a_fast_screen_does_not_make_a_fast_video() {
        assert_eq!(written(60, 30), 30);
        assert!(written(144, 30) <= 34);
        assert!(written(240, 30) <= 34);
        assert_eq!(written(30, 30), 30);
        assert_eq!(written(10, 30), 10);
    }
}
