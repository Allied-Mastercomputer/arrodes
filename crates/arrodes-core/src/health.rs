//! How a running recording is doing: whether pictures are lost, and whether the disk still has room.

use std::time::{Duration, Instant};

/// So much stays free on the disk. With less, a recording ends by itself while it can still be completed.
pub const RESERVE: u64 = 512 * 1024 * 1024;
/// With less than this the person is told.
pub const SCARCE: u64 = 2 * 1024 * 1024 * 1024;
/// Pictures lost between two looks before it counts: a few are lost now and then on any machine.
const FEW: u64 = 10;
/// The time between two looks.
const LOOK: Duration = Duration::from_secs(4);

/// What is known of a running recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a fault of its own")]
pub struct Health {
    /// Pictures that were due.
    pub due: u64,
    /// Those of them for which the encoder had no time.
    pub lost: u64,
    /// The size of the video so far.
    pub bytes: u64,
    /// What is free on its disk; `None` when nobody knows.
    pub free: Option<u64>,
    /// The recorded app is minimised: Windows sends no pictures of it, and the video holds the last one.
    pub hidden: bool,
    /// The person works in a program with more rights, whose keys and clicks the system passes to nobody.
    pub unheard: bool,
    /// The person has not chosen a tab in the browser yet.
    pub choosing: bool,
    /// How large the pictures of the recorded tab are, when something can be drawn over them.
    pub tab: Option<(u32, u32)>,
    /// The microphone is wanted and gives nothing, as after it was unplugged.
    pub voice_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disk {
    Fine,
    Scarce,
    Full,
}

/// Judges a disk with `free` bytes for a recording of `bytes`, which is copied once when it is completed.
#[must_use]
pub fn disk(free: Option<u64>, bytes: u64) -> Disk {
    match free.map(|free| free.saturating_sub(bytes)) {
        Some(left) if left < RESERVE => Disk::Full,
        Some(left) if left < SCARCE => Disk::Scarce,
        _ => Disk::Fine,
    }
}

/// Notices when the machine cannot keep up.
#[derive(Debug, Default)]
pub struct Watch {
    seen: Option<(Instant, Health)>,
    slow: bool,
}

impl Watch {
    /// Whether pictures were lost lately. It changes at most every few seconds, so a warning can be read.
    pub fn is_slow(&mut self, now: Instant, health: Health) -> bool {
        let Some((at, before)) = self.seen else {
            self.seen = Some((now, health));
            return false;
        };
        if now.saturating_duration_since(at) >= LOOK {
            self.slow = health.lost.saturating_sub(before.lost) > FEW;
            self.seen = Some((now, health));
        }
        self.slow
    }
}

/// Bits a second for a video of this size, so that small letters stay readable on a large screen as well.
#[must_use]
pub fn bits_per_second(width: u32, height: u32, fps: u32) -> u32 {
    /// Hundredths of a bit for each point of a picture.
    const SHARE: u64 = 15;
    let points = u64::from(width) * u64::from(height) * u64::from(fps);
    let bits = (points * SHARE / 100).clamp(4_000_000, 60_000_000);
    u32::try_from(bits).unwrap_or(60_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn a_recording_ends_while_it_can_still_be_completed() {
        assert_eq!(disk(Some(100 * GB), GB), Disk::Fine);
        assert_eq!(disk(Some(3 * GB), 2 * GB), Disk::Scarce);
        assert_eq!(disk(Some(3 * GB), 3 * GB), Disk::Full);
        assert_eq!(disk(None, GB), Disk::Fine, "nobody knows, so nobody is stopped");
    }

    #[test]
    fn a_machine_that_cannot_keep_up_is_noticed_and_forgiven() {
        let (mut watch, begin) = (Watch::default(), Instant::now());
        let after =
            |seconds, lost| (begin + Duration::from_secs(seconds), Health { due: 1000, lost, ..Health::default() });
        let mut look = |(now, health)| watch.is_slow(now, health);
        assert!(!look(after(0, 0)));
        assert!(!look(after(5, 8)), "a few are nothing");
        assert!(look(after(10, 40)));
        assert!(look(after(12, 40)), "it can be read for a while");
        assert!(!look(after(15, 41)));
    }

    #[test]
    fn a_larger_and_a_faster_video_gets_more() {
        assert_eq!(bits_per_second(1920, 1080, 30), 9_331_200);
        assert!(bits_per_second(3840, 2160, 30) > 3 * bits_per_second(1920, 1080, 30));
        assert_eq!(bits_per_second(320, 200, 15), 4_000_000);
        assert_eq!(bits_per_second(7680, 4320, 60), 60_000_000);
    }
}
