//! The ring of actions around the pointer: what can stand in it, and what a press, a flick and a release of its keys mean.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::port::{PortError, PortResult};

/// The most that stand in the ring. Each has a number key and a direction the hand learns.
pub const MOST: usize = 8;
/// With fewer it is no ring.
pub const LEAST: usize = 2;
/// How long the pointer rests on the bar, or is away from it, before the names of its buttons get room or lose it. Shorter than
/// it takes a name to show, and long enough for a pointer that only passes.
pub const BAR_REST: Duration = Duration::from_millis(250);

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

/// Half a ring, or the menu of the line, goes when the pointer has been away for so long.
pub const AWAY: Duration = Duration::from_millis(350);
/// A quick hand is done by then, and no pictures are made for it.
pub const CURIOUS: Duration = Duration::from_millis(150);
/// How often it is looked where the pointer is meanwhile.
pub const NEAR: Duration = Duration::from_millis(50);
/// The half ring is looked at for a moment before a lesson goes on.
pub const SEEN: Duration = Duration::from_millis(900);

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
    /// The side button of the mouse, held, calls it as well.
    pub side_button: bool,
    pub edge: EdgeLine,
    /// The person has been shown how it is used.
    pub learnt: bool,
}

/// The thin line on an edge of the screen that opens half of the ring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EdgeLine {
    pub on: bool,
    pub side: EdgeSide,
    /// How far along that edge it stands, in thousandths.
    pub along: u32,
    /// It opens when it is pressed, and not when the pointer rests on it.
    pub presses: bool,
}

impl Default for EdgeLine {
    fn default() -> Self {
        Self { on: true, side: EdgeSide::default(), along: 420, presses: false }
    }
}

/// An edge of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeSide {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

impl Default for RingSettings {
    fn default() -> Self {
        let deeds = RingDeed::ALL[..5].to_vec();
        Self { on: true, deeds, calls: 0, side_button: false, edge: EdgeLine::default(), learnt: false }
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

impl EdgeLine {
    /// Where on the edges the line goes when it is dragged to a place, told in parts of the screen from its upper left corner. The
    /// sides are nearer than they look: most screens are wider than high.
    pub fn drag_to(&mut self, (x, y): (f64, f64)) {
        const WIDER: f64 = 1.6;
        let edges = [
            (EdgeSide::Left, x * WIDER),
            (EdgeSide::Right, (1.0 - x) * WIDER),
            (EdgeSide::Top, y),
            (EdgeSide::Bottom, 1.0 - y),
        ];
        let nearest = edges.into_iter().min_by(|a, b| a.1.total_cmp(&b.1));
        self.side = nearest.map_or(self.side, |(side, _)| side);
        let along = if self.side.is_upright() { y } else { x };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "between 50 and 950")]
        let along = (along.clamp(0.05, 0.95) * 1000.0).round() as u32;
        self.along = along;
    }

    /// The middle of the line along its edge, in pixels of the desktop.
    #[must_use]
    pub fn middle(&self, monitor: crate::area::Area) -> i32 {
        let (from, length) =
            if self.side.is_upright() { (monitor.top, monitor.height) } else { (monitor.left, monitor.width) };
        let share = u64::from(length) * u64::from(self.along.min(1000)) / 1000;
        from.saturating_add(i32::try_from(share).unwrap_or(i32::MAX))
    }
}

impl EdgeSide {
    /// The left and the right one.
    #[must_use]
    pub const fn is_upright(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// Something of this size against an edge, its middle as near to `middle` as the monitor lets it be seen whole.
#[must_use]
pub fn at_edge(
    side: EdgeSide,
    middle: i32,
    (width, height): (u32, u32),
    monitor: crate::area::Area,
) -> crate::area::Area {
    let (width_, height_) = (width.cast_signed(), height.cast_signed());
    let (right, bottom) = (monitor.left + monitor.width.cast_signed(), monitor.top + monitor.height.cast_signed());
    let inside = |from: i32, to: i32, length: i32| (middle - length / 2).min(to - length).max(from);
    let (left, top) = match side {
        EdgeSide::Left => (monitor.left, inside(monitor.top, bottom, height_)),
        EdgeSide::Right => (right - width_, inside(monitor.top, bottom, height_)),
        EdgeSide::Top => (inside(monitor.left, right, width_), monitor.top),
        EdgeSide::Bottom => (inside(monitor.left, right, width_), bottom - height_),
    };
    crate::area::Area { left, top, width, height }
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
    /// Another program came to the front.
    Left,
    Key(RingKey),
}

/// Hears the keys of the ring in every program, for as long as it lives.
pub trait RingEar: Send {
    /// The ring is gone: its number keys and the mouse belong to the others again.
    fn rest(&self);
    /// Calls the ring without its keys, as from a menu. It stays until something is chosen.
    fn call(&self);
}

/// Listens for the call. It answers at once, without being asked again and again: the ring has to be seen within 50 ms.
pub trait RingEars: Send + Sync {
    /// `keys` as the settings write them; empty when it is not called by keys. `side`: by the side button of the mouse too. An error
    /// when the system refuses the keys, mostly because another program has them.
    fn listen(&self, keys: &str, side: bool, tell: Box<dyn Fn(Beck) + Send>) -> PortResult<Box<dyn RingEar>>;
    /// Whether nothing else on this keyboard lives on these keys, such as the switch of an input method.
    fn suits(&self, _keys: &str) -> bool {
        true
    }
    /// Whether this system can do it at all.
    fn hears(&self) -> bool {
        true
    }
}

/// For a system that passes no keys to an app in the background.
pub struct NoEars;

impl RingEars for NoEars {
    fn listen(&self, _: &str, _: bool, _: Box<dyn Fn(Beck) + Send>) -> PortResult<Box<dyn RingEar>> {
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

    /// When it was called, which tells one call from the next.
    #[must_use]
    pub const fn since(&self) -> Instant {
        self.since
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
    fn the_line_goes_to_the_nearest_edge() {
        let mut line = EdgeLine::default();
        let places = [
            ((0.1, 0.5), EdgeSide::Left, 500),
            ((0.95, 0.01), EdgeSide::Top, 950),
            ((0.5, 0.9), EdgeSide::Bottom, 500),
        ];
        for (to, side, along) in places {
            line.drag_to(to);
            assert_eq!((line.side, line.along), (side, along));
        }
        line.drag_to((0.99, 0.999));
        assert_eq!((line.side, line.along), (EdgeSide::Bottom, 950), "never into the corner");
    }

    #[test]
    fn what_opens_at_an_edge_is_seen_whole() {
        let monitor = Area { left: 1920, top: 0, width: 1920, height: 1080 };
        let area = |side, middle| at_edge(side, middle, (100, 300), monitor);
        assert_eq!(area(EdgeSide::Left, 540), Area { left: 1920, top: 390, width: 100, height: 300 });
        assert_eq!(area(EdgeSide::Right, 20), Area { left: 3740, top: 0, width: 100, height: 300 });
        assert_eq!(area(EdgeSide::Bottom, 3830), Area { left: 3740, top: 780, width: 100, height: 300 });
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
