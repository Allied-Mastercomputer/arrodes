//! How often the pictures of a recording are written.

use std::time::Duration;

/// Parts of a step from one picture of the video to the next.
const STEP: u128 = 1_000_000_000;
/// So much of a step a picture may come before its place. At 30 pictures on a screen of 60 Hz half a step is one refresh: the one that
/// is a hair early is taken, the one in the middle is not.
const EARLY: u128 = STEP / 4;
/// So much of a step a picture may come after its place and still take it. Together the two are more than a step, so a screen that runs a
/// little faster or slower than the video loses or repeats a single picture now and then, and never many in a row.
const LATE: u128 = STEP;

/// Gives each picture one place in a video that has its pictures at even distances. A screen may change far more often than that, and its
/// pictures come unevenly. Were their own times written, two would fall on one place and the place beside it would show the one before again.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    fps: u32,
    /// The first place that is free.
    next: u64,
}

impl Pace {
    #[must_use]
    pub fn new(fps: u32) -> Self {
        Self { fps: fps.max(1), next: 0 }
    }

    /// The place of a picture from this moment of the video; `None` when it is one too many.
    #[must_use]
    pub fn place(&self, moment: Duration) -> Option<u64> {
        // in parts of a step, of which there are as many as nanoseconds in a second
        let (exact, free) = (moment.as_nanos() * u128::from(self.fps), u128::from(self.next) * STEP);
        if exact + EARLY < free {
            None
        } else if exact <= free + LATE {
            Some(self.next)
        } else {
            // nothing came for a while: the places in between stay as they are
            u64::try_from((exact + STEP / 2) / STEP).ok()
        }
    }

    /// The place is taken, and so are all before it.
    pub fn taken(&mut self, place: u64) {
        self.next = place + 1;
    }

    /// When the picture at this place is shown.
    #[must_use]
    pub fn moment(&self, place: u64) -> Duration {
        Duration::from_nanos(place * 1_000_000_000 / u64::from(self.fps))
    }

    /// How long one picture is shown.
    #[must_use]
    pub fn step(&self) -> Duration {
        Duration::from_secs(1) / self.fps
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

    /// The places that pictures from these moments get.
    fn places(fps: u32, moments: impl Iterator<Item = Duration>) -> Vec<u64> {
        let mut pace = Pace::new(fps);
        moments
            .filter_map(|moment| {
                let free = pace.place(moment)?;
                pace.taken(free);
                Some(free)
            })
            .collect()
    }

    fn written(source: u32, fps: u32) -> usize {
        places(fps, (0..source).map(|i| Duration::from_secs(1) * i / source)).len()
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
        // every 20 ms somebody looks, as the sound does
        let count = places(15, (0..5000).step_by(20).map(Duration::from_millis)).len();
        assert!((74..=76).contains(&count), "{count} of 75");
    }

    #[test]
    fn no_picture_is_lost_for_coming_a_little_early_or_late() {
        // a minute of a screen that is not exactly as fast as the video, whose pictures come up to 1.5 ms beside their time
        for (rate, most) in [(60.0, 0), (60.1, 7), (59.94, 5)] {
            let beside = |i: u32| f64::from(i * 7919 % 31) / 10_000.0;
            let moments = (0..3600).map(|i| Duration::from_secs_f64(f64::from(i) / rate + beside(i)));
            let places = places(60, moments);
            let lost = 3600 - places.len();
            let empty = places.windows(2).filter(|two| two[1] != two[0] + 1).count();
            assert!(lost + empty <= most, "{rate} Hz: {lost} lost, {empty} places stayed empty");
        }
    }

    #[test]
    fn after_a_rest_a_picture_is_shown_when_it_came() {
        let places = places(30, [0, 33, 1000, 1033].into_iter().map(Duration::from_millis));
        assert_eq!(places, [0, 1, 30, 31]);
        assert_eq!(Pace::new(30).moment(30), Duration::from_secs(1));
    }
}
