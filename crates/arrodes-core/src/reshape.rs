//! Resizing and turning a mark by its handles, also when it is turned already.
//!
//! The rules follow those of a drawing program whose code may be used; its licence is in `THIRD-PARTY-NOTICES.md`.

use std::f64::consts::{PI, TAU};

use kurbo::{Point, Size, Vec2};

/// Steps of turning while Shift is held: 15 degrees.
const STEP: f64 = PI / 12.0;
/// No side becomes shorter than this many pixels.
const SHORTEST: f64 = 1.0;

/// The room of a mark: a rectangle around its middle, turned clockwise by `angle`.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Block {
    pub middle: Point,
    pub size: Size,
    /// In radians.
    pub angle: f64,
}

/// One of the eight handles: -1 is the left or upper side, 1 the right or lower one, 0 neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Side {
    pub across: i8,
    pub down: i8,
}

impl Side {
    /// From the upper left corner, clockwise.
    pub const ALL: [Self; 8] = [
        Self { across: -1, down: -1 },
        Self { across: 0, down: -1 },
        Self { across: 1, down: -1 },
        Self { across: 1, down: 0 },
        Self { across: 1, down: 1 },
        Self { across: 0, down: 1 },
        Self { across: -1, down: 1 },
        Self { across: -1, down: 0 },
    ];

    fn is_corner(self) -> bool {
        self.across != 0 && self.down != 0
    }

    fn direction(self) -> Vec2 {
        Vec2::new(self.across.into(), self.down.into())
    }
}

/// What the held keys ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Manner {
    /// The sides keep their ratio, as with Shift.
    pub same_ratio: bool,
    /// The middle stays where it is, as with Alt.
    pub from_middle: bool,
}

/// A block after it was pulled, and whether it was pulled over its own opposite side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pulled {
    pub block: Block,
    pub mirrored: (bool, bool),
}

fn turned(way: Vec2, angle: f64) -> Vec2 {
    let (sin, cos) = angle.sin_cos();
    Vec2::new(way.x * cos - way.y * sin, way.x * sin + way.y * cos)
}

/// From the middle of a rectangle to one of its sides or corners.
fn half(direction: Vec2, size: Vec2) -> Vec2 {
    Vec2::new(direction.x * size.x / 2.0, direction.y * size.y / 2.0)
}

impl Block {
    /// Where a handle is, in the coordinates of the picture.
    #[must_use]
    pub fn handle(&self, side: Side) -> Point {
        self.middle + turned(half(side.direction(), self.size.to_vec2()), self.angle)
    }

    /// The place as it would be if the block were not turned, seen from its middle.
    #[must_use]
    pub fn inside_out(&self, place: Point) -> Vec2 {
        turned(place - self.middle, -self.angle)
    }

    /// The block when the handle `side` is at `to`. The opposite side or corner stays where it is, however the block is turned.
    #[must_use]
    pub fn pulled(&self, side: Side, to: Point, manner: Manner) -> Pulled {
        let (before, at, way) = (self.size.to_vec2(), self.inside_out(to), side.direction());
        let along = |way: f64, at: f64, before: f64| match (way == 0.0, manner.from_middle) {
            (true, _) => before,
            (false, true) => 2.0 * way * at,
            (false, false) => way * at + before / 2.0,
        };
        let mut now = Vec2::new(along(way.x, at.x, before.x), along(way.y, at.y, before.y));
        if manner.same_ratio {
            let ratio = (now.x.abs() / before.x.max(SHORTEST), now.y.abs() / before.y.max(SHORTEST));
            now = if side.is_corner() {
                let ratio = ratio.0.max(ratio.1);
                Vec2::new(before.x * ratio * now.x.signum(), before.y * ratio * now.y.signum())
            } else {
                // only one of the two was pulled, and the other follows it
                Vec2::new(now.x * ratio.1, now.y * ratio.0)
            };
        }
        let least = |length: f64| if length.abs() < SHORTEST { SHORTEST.copysign(length) } else { length };
        let now = Vec2::new(least(now.x), least(now.y));
        // the side that does not move; a side that was not pulled keeps its middle
        let fixed = if manner.from_middle { Vec2::ZERO } else { -way };
        let shift = turned(half(fixed, before) - half(fixed, now), self.angle);
        let block = Self { middle: self.middle + shift, size: Size::new(now.x.abs(), now.y.abs()), angle: self.angle };
        Pulled { block, mirrored: (now.x < 0.0, now.y < 0.0) }
    }

    /// The block turned as far as the pointer went around its middle, from `from` to `to`; in steps of 15 degrees when `steps` is
    /// set. The handle need not stand over the middle for that.
    #[must_use]
    pub fn turned_by(&self, from: Point, to: Point, steps: bool) -> Self {
        let looks = |at: Point| (at - self.middle).y.atan2((at - self.middle).x);
        let mut angle = self.angle + looks(to) - looks(from);
        if steps {
            angle = (angle / STEP).round() * STEP;
        }
        Self { angle: angle.rem_euclid(TAU), ..*self }
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_2;

    use super::*;

    const ANGLES: [f64; 5] = [0.0, 0.4, FRAC_PI_2, 2.5, 5.9];

    fn block(angle: f64) -> Block {
        Block { middle: Point::new(200.0, 150.0), size: Size::new(120.0, 60.0), angle }
    }

    fn near(a: Point, b: Point) -> bool {
        a.distance(b) < 1e-6
    }

    fn opposite(side: Side) -> Side {
        Side { across: -side.across, down: -side.down }
    }

    #[test]
    fn a_handle_goes_where_it_is_pulled_and_the_opposite_one_stays() {
        for angle in ANGLES {
            for side in Side::ALL {
                let before = block(angle);
                // along the block's own directions, so that a side only moves its own way
                let way = Vec2::new(f64::from(side.across) * 30.0, f64::from(side.down) * 20.0);
                let to = before.handle(side) + turned(way, angle);
                let Pulled { block: after, mirrored } = before.pulled(side, to, Manner::default());
                assert!(near(after.handle(side), to), "{side:?} at {angle}");
                assert!(near(after.handle(opposite(side)), before.handle(opposite(side))), "{side:?} at {angle}");
                assert_eq!(mirrored, (false, false));
            }
        }
    }

    #[test]
    fn with_shift_the_ratio_stays_and_with_alt_the_middle() {
        for angle in ANGLES {
            for side in Side::ALL {
                let before = block(angle);
                let to = before.handle(side) + turned(side.direction() * 25.0, angle);
                let ratio = before.pulled(side, to, Manner { same_ratio: true, from_middle: false }).block;
                assert!((ratio.size.width / ratio.size.height - 2.0).abs() < 1e-6, "{side:?} at {angle}");
                assert!(near(ratio.handle(opposite(side)), before.handle(opposite(side))), "{side:?} at {angle}");
                let middle = before.pulled(side, to, Manner { same_ratio: false, from_middle: true }).block;
                assert!(near(middle.middle, before.middle) && near(middle.handle(side), to), "{side:?} at {angle}");
            }
        }
    }

    #[test]
    fn a_block_pulled_over_itself_is_mirrored_and_never_vanishes() {
        for angle in ANGLES {
            let (before, side) = (block(angle), Side { across: 1, down: 1 });
            let fixed = before.handle(opposite(side));
            let beyond = before.pulled(side, fixed + turned(Vec2::new(-40.0, -30.0), angle), Manner::default());
            assert_eq!(beyond.mirrored, (true, true));
            assert!((beyond.block.size.width - 40.0).abs() < 1e-6 && (beyond.block.size.height - 30.0).abs() < 1e-6);
            let nothing = before.pulled(side, fixed, Manner::default()).block.size;
            assert!(nothing.width >= SHORTEST && nothing.height >= SHORTEST);
        }
    }

    #[test]
    fn it_turns_after_the_pointer_and_in_steps() {
        let before = block(0.0);
        let at = |x: f64, y: f64| before.middle + Vec2::new(x, y);
        let handle = at(70.0, -40.0);
        assert!(before.turned_by(handle, handle, false).angle.abs() < 1e-9, "taking hold of it turns nothing");
        assert!((before.turned_by(handle, at(40.0, 70.0), false).angle - FRAC_PI_2).abs() < 1e-9);
        assert!((before.turned_by(handle, at(41.0, 66.0), true).angle - FRAC_PI_2).abs() < 1e-9);
    }
}
