//! The ring of actions around the pointer: what can stand in it, and what a press, a flick and a release of its keys mean.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::port::{PortError, PortResult};

/// The most that stand in the ring. Each has a number key and a direction the hand learns.
pub const MOST: usize = 8;
/// With fewer it is no ring.
pub const LEAST: usize = 2;
/// Keys held no longer than this were only pressed: the ring stays, and is used like a menu.
pub const PRESSED: Duration = Duration::from_millis(200);
/// How often the ring tells how it is used.
pub const TOLD: u32 = 5;

/// What can be done from the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RingDeed {
    Picture,
    Video,
    Moments,
    Steps,
    Library,
    /// What was recorded last, once more.
    Again,
    WholeScreen,
    EditPicture,
    EditVideo,
}

impl RingDeed {
    pub const ALL: [Self; 9] = [
        Self::Picture,
        Self::Video,
        Self::Moments,
        Self::Steps,
        Self::Library,
        Self::Again,
        Self::WholeScreen,
        Self::EditPicture,
        Self::EditVideo,
    ];
}

/// What stands in the ring, and how it is called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RingSettings {
    /// Whether its keys call it.
    pub on: bool,
    /// In the order of their numbers. It never changes by itself.
    pub deeds: Vec<RingDeed>,
    /// How often it was called, as long as it still tells how it is used.
    pub calls: u32,
}

impl Default for RingSettings {
    fn default() -> Self {
        let deeds = RingDeed::ALL[..5].to_vec();
        Self { on: true, deeds, calls: 0 }
    }
}

impl RingSettings {
    /// What is shown: a file written by hand may hold too much, too little, or something twice.
    #[must_use]
    pub fn shown(&self) -> Vec<RingDeed> {
        let mut shown: Vec<RingDeed> = Vec::new();
        for deed in &self.deeds {
            if !shown.contains(deed) && shown.len() < MOST {
                shown.push(*deed);
            }
        }
        if shown.len() < LEAST {
            Self::default().deeds
        } else {
            shown
        }
    }
}

/// A key that belongs to the ring while it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingKey {
    /// From 1 to 8.
    Number(u8),
    Forward,
    Back,
    Enter,
    Escape,
}

/// What the hand does with the ring. Places are in pixels of the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beck {
    /// Its keys were pressed, with the pointer there at that moment.
    Called {
        /// A program with more rights is in front, and no key reaches the ring from there.
        beyond: bool,
        at: (i32, i32),
        since: Instant,
    },
    /// One of its keys was let go.
    LetGo {
        at: (i32, i32),
        since: Instant,
    },
    Moved((i32, i32)),
    /// A mouse button was pressed.
    Pressed((i32, i32)),
    Key(RingKey),
}

/// Hears the keys of the ring in every program, for as long as it lives.
pub trait RingEar: Send {
    /// The ring is gone: its number keys and the mouse belong to the others again.
    fn rest(&self);
}

/// Listens for the call. It answers at once, without being asked again and again: the ring has to be seen within 50 ms.
pub trait RingEars: Send + Sync {
    /// `keys` as the settings write them. An error when the system refuses them, mostly because another program has them.
    fn listen(&self, keys: &str, tell: Box<dyn Fn(Beck) + Send>) -> PortResult<Box<dyn RingEar>>;
    /// Whether this system can do it at all.
    fn hears(&self) -> bool {
        true
    }
}

/// For a system that passes no keys to an app in the background.
pub struct NoEars;

impl RingEars for NoEars {
    fn listen(&self, _: &str, _: Box<dyn Fn(Beck) + Send>) -> PortResult<Box<dyn RingEar>> {
        Err(PortError::Unsupported)
    }

    fn hears(&self) -> bool {
        false
    }
}

/// What becomes of the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Stays,
    /// It goes, and nothing is done.
    Goes,
    /// It goes, and this is done; none is the middle.
    Does(Option<usize>),
}

/// The ring from the call to its end.
#[derive(Debug, Clone, Copy)]
pub struct Calling {
    /// Where the pointer was. A flick counts from here, also when the ring had to move away from an edge.
    pub at: (i32, i32),
    since: Instant,
    /// Its keys are still held.
    held: bool,
}

impl Calling {
    #[must_use]
    pub const fn new(at: (i32, i32), since: Instant) -> Self {
        Self { at, since, held: true }
    }

    #[must_use]
    pub const fn is_held(&self) -> bool {
        self.held
    }

    /// The keys are let go while `pointed` is pointed at.
    pub fn let_go(&mut self, pointed: Option<usize>, now: Instant) -> Outcome {
        if !std::mem::take(&mut self.held) {
            return Outcome::Stays;
        }
        match pointed {
            Some(at) => Outcome::Does(Some(at)),
            None if now.duration_since(self.since) < PRESSED => Outcome::Stays,
            None => Outcome::Goes,
        }
    }
}

/// How far the middle of the ring has to stay away from each side of a monitor, in pixels of the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Margins {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Where the middle of the ring stands for a call from `at`: right there, or as far inside as it needs to be seen whole.
#[must_use]
pub fn middle(at: (i32, i32), monitor: crate::area::Area, margins: Margins) -> (i32, i32) {
    let inside = |at: i32, from: i32, length: u32, before: i32, after: i32| {
        let (least, most) = (from + before, from + length.cast_signed() - after);
        // on a monitor that is too small it stands in the middle
        if least > most {
            i32::midpoint(least, most)
        } else {
            at.clamp(least, most)
        }
    };
    (
        inside(at.0, monitor.left, monitor.width, margins.left, margins.right),
        inside(at.1, monitor.top, monitor.height, margins.top, margins.bottom),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::Area;

    fn after(millis: u64, pointed: Option<usize>) -> Outcome {
        let now = Instant::now();
        Calling::new((0, 0), now).let_go(pointed, now + Duration::from_millis(millis))
    }

    #[test]
    fn a_flick_runs_at_once_and_the_middle_is_a_way_out() {
        assert_eq!(after(30, Some(2)), Outcome::Does(Some(2)));
        assert_eq!(after(900, Some(2)), Outcome::Does(Some(2)));
        assert_eq!(after(900, None), Outcome::Goes);
        assert_eq!(after(90, None), Outcome::Stays, "it was only pressed");
    }

    #[test]
    fn keys_that_are_let_go_one_after_the_other_count_once() {
        let now = Instant::now();
        let mut calling = Calling::new((0, 0), now);
        assert_eq!(calling.let_go(None, now), Outcome::Stays);
        assert!(!calling.is_held());
        assert_eq!(calling.let_go(Some(1), now), Outcome::Stays);
    }

    #[test]
    fn near_an_edge_it_stands_inside() {
        let monitor = Area { left: 1920, top: 0, width: 1920, height: 1080 };
        let margins = Margins { left: 120, top: 120, right: 120, bottom: 160 };
        assert_eq!(middle((2500, 500), monitor, margins), (2500, 500));
        assert_eq!(middle((1921, 1079), monitor, margins), (2040, 920));
        assert_eq!(middle((3839, 3), monitor, margins), (3720, 120));
        assert_eq!(middle((10, 10), Area { left: 0, top: 0, width: 100, height: 100 }, margins), (50, 30));
    }

    #[test]
    fn what_a_file_says_is_put_right() {
        let of = |deeds: &[RingDeed]| RingSettings { deeds: deeds.to_vec(), ..RingSettings::default() }.shown();
        assert_eq!(of(&[RingDeed::Picture]), RingDeed::ALL[..5]);
        assert_eq!(of(&RingDeed::ALL).len(), MOST);
        assert_eq!(of(&[RingDeed::Steps, RingDeed::Steps, RingDeed::Video]), [RingDeed::Steps, RingDeed::Video]);
    }
}
