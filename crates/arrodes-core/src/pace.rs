//! How often the pictures of a recording are written.

use std::time::Duration;

/// Lets a picture through when its time has come. A screen may change far more often than a video shows.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    every: Duration,
    /// The moment for the next picture. It stands on an even beat: a picture that comes late does not push all those after it.
    next: Duration,
}

impl Pace {
    #[must_use]
    pub fn new(fps: u32) -> Self {
        Self { every: Duration::from_secs(1) / fps.max(1), next: Duration::ZERO }
    }

    /// `now` is the time since any fixed moment.
    #[must_use]
    pub fn is_due(&self, now: Duration) -> bool {
        // The picture nearest to the beat, not the first one after it: one that is a hair early would else be left out,
        // and the next is a whole refresh of the screen later. A quarter is half a refresh at 30 pictures on 60 Hz.
        now + self.every / 4 >= self.next
    }

    pub fn written(&mut self, now: Duration) {
        self.next += self.every;
        if self.next < now {
            // nothing came for a while: the beat begins anew, and nothing is made up for
            self.next = now + self.every;
        }
    }
}

/// How long the system may wait between two pictures of a screen that is drawn `refresh` times a second. It counts from the picture
/// before and refuses one that comes a hair early, so the time ends in the middle between two refreshes and never on one.
#[must_use]
pub fn between(fps: u32, refresh: u32) -> Duration {
    let (fps, refresh) = (fps.max(1), refresh.max(1));
    let every = (refresh + fps / 2) / fps;
    // only a screen that fits evenly has all its extra pictures left out here; for the others the pace of the video chooses
    let even = every > 0 && (every * fps).abs_diff(refresh) <= every;
    let halves = if even { every * 2 - 1 } else { 1 };
    Duration::from_secs(1) * halves / (2 * refresh.max(fps))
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
    fn the_system_is_never_asked_to_wait_for_exactly_one_refresh() {
        for (fps, refresh, kept) in
            [(30, 60, 2), (30, 59, 2), (60, 60, 1), (24, 144, 6), (30, 144, 1), (60, 165, 1), (30, 30, 1)]
        {
            let one = Duration::from_secs(1) / refresh;
            let wait = between(fps, refresh);
            assert!(wait > one * (kept - 1) + one / 4 && wait + one / 4 < one * kept, "{fps} of {refresh}: {wait:?}");
        }
        assert!(between(30, 0) <= Duration::from_secs(1) / 30);
    }

    #[test]
    fn a_fast_screen_does_not_make_a_fast_video() {
        assert_eq!(written(60, 30), 30);
        assert!((29..=31).contains(&written(144, 30)));
        assert!((29..=31).contains(&written(240, 30)));
        assert_eq!(written(30, 30), 30);
        assert!((23..=25).contains(&written(60, 24)));
        assert_eq!(written(10, 30), 10);
    }

    #[test]
    fn pictures_that_come_unevenly_do_not_make_the_video_slower() {
        let (mut pace, mut count) = (Pace::new(15), 0);
        // every 20 ms somebody looks, as the sound does
        for now in (0..5000).step_by(20).map(Duration::from_millis) {
            if pace.is_due(now) {
                pace.written(now);
                count += 1;
            }
        }
        assert!((74..=76).contains(&count), "{count} of 75");
    }
}
