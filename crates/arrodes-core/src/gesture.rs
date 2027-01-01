//! What a drag does to an area: picking it, moving it, pulling an edge. Places are in the pixels of the area.

use crate::area::Area;

/// A drag shorter than this is a click.
const CLICK: u32 = 6;
/// An edge cannot be pulled closer to the other one than this.
const SMALLEST: i32 = 8;

type Place = (i32, i32);

/// The part of an area that is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// Moves the whole area.
    Inside,
    /// Pulls the named edges: two for a corner.
    Edges { left: bool, top: bool, right: bool, bottom: bool },
}

impl Grip {
    /// What a press at `place` takes hold of; an edge is caught from `reach` pixels away on both sides.
    #[must_use]
    pub fn at(area: Area, place: Place, reach: i32) -> Option<Self> {
        let (right, bottom) = corner(area);
        let (x, y) = place;
        let across = x >= area.left - reach && x <= right + reach;
        let along = y >= area.top - reach && y <= bottom + reach;
        if !(across && along) {
            return None;
        }
        let near = |a: i32, b: i32| (a - b).abs() <= reach;
        let (left_edge, right_edge) = (near(x, area.left), near(x, right));
        let (top_edge, bottom_edge) = (near(y, area.top), near(y, bottom));
        if left_edge || right_edge || top_edge || bottom_edge {
            // on a tiny area both sides are near: the right and lower one lets it grow
            return Some(Self::Edges {
                left: left_edge && !right_edge,
                top: top_edge && !bottom_edge,
                right: right_edge,
                bottom: bottom_edge,
            });
        }
        Some(Self::Inside)
    }

    /// The area after dragging from `from` to `to`. It stays inside `bounds` and never turns over.
    #[must_use]
    pub fn drag(self, area: Area, from: Place, to: Place, bounds: Area) -> Area {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let (right, bottom) = corner(area);
        let (most_right, most_bottom) = corner(bounds);
        match self {
            Self::Inside => {
                let slide =
                    |start: i32, end: i32, by: i32, low: i32, high: i32| start + by.min(high - end).max(low - start);
                Area {
                    left: slide(area.left, right, dx, bounds.left, most_right),
                    top: slide(area.top, bottom, dy, bounds.top, most_bottom),
                    ..area
                }
            }
            Self::Edges { left, top, right: pulls_right, bottom: pulls_bottom } => {
                let new_left = if left { (area.left + dx).min(right - SMALLEST).max(bounds.left) } else { area.left };
                let new_top = if top { (area.top + dy).min(bottom - SMALLEST).max(bounds.top) } else { area.top };
                let new_right =
                    if pulls_right { (right + dx).max(area.left + SMALLEST).min(most_right) } else { right };
                let new_bottom =
                    if pulls_bottom { (bottom + dy).max(area.top + SMALLEST).min(most_bottom) } else { bottom };
                Area::between((new_left, new_top), (new_right, new_bottom))
            }
        }
    }
}

fn corner(area: Area) -> Place {
    (area.left.saturating_add_unsigned(area.width), area.top.saturating_add_unsigned(area.height))
}

/// Picking an area: aim, press, drag, let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pick {
    #[default]
    Aiming,
    Dragging {
        from: Place,
        to: Place,
        /// Both sides are as long as the shorter one.
        square: bool,
    },
}

/// How a pick ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    Area(Area),
    /// Pressed and let go at one place: take what is there.
    Click(Place),
}

impl Pick {
    pub fn press(&mut self, place: Place) {
        *self = Self::Dragging { from: place, to: place, square: false };
    }

    pub fn move_to(&mut self, place: Place) {
        if let Self::Dragging { to, .. } = self {
            *to = place;
        }
    }

    /// The whole area goes along with the pointer, and keeps its size.
    pub fn carry_to(&mut self, place: Place) {
        if let Self::Dragging { from, to, .. } = self {
            *from = (from.0 + place.0 - to.0, from.1 + place.1 - to.1);
            *to = place;
        }
    }

    pub fn hold_square(&mut self, on: bool) {
        if let Self::Dragging { square, .. } = self {
            *square = on;
        }
    }

    /// Whether the button is held.
    #[must_use]
    pub const fn is_dragging(&self) -> bool {
        matches!(self, Self::Dragging { .. })
    }

    /// The area so far, once it is more than a click.
    #[must_use]
    pub fn area(&self) -> Option<Area> {
        let Self::Dragging { from, mut to, square } = *self else { return None };
        if square {
            let (across, down) = (to.0 - from.0, to.1 - from.1);
            let side = across.abs().min(down.abs());
            to = (from.0 + side * across.signum(), from.1 + side * down.signum());
        }
        let area = Area::between(from, to);
        (area.width > CLICK && area.height > CLICK).then_some(area)
    }

    /// Letting go. Nothing comes of it when nothing was pressed.
    pub fn release(&mut self, place: Place) -> Option<Picked> {
        self.move_to(place);
        let area = self.area();
        match std::mem::take(self) {
            Self::Aiming => None,
            Self::Dragging { .. } => Some(area.map_or(Picked::Click(place), Picked::Area)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Area = Area { left: -100, top: 0, width: 300, height: 200 };
    const AREA: Area = Area { left: 0, top: 50, width: 100, height: 60 };

    #[test]
    fn a_press_takes_a_corner_an_edge_or_the_inside() {
        let edges = |left, top, right, bottom| Some(Grip::Edges { left, top, right, bottom });
        assert_eq!(Grip::at(AREA, (-3, 52), 8), edges(true, true, false, false));
        assert_eq!(Grip::at(AREA, (103, 80), 8), edges(false, false, true, false));
        assert_eq!(Grip::at(AREA, (50, 80), 8), Some(Grip::Inside));
        assert_eq!(Grip::at(AREA, (120, 80), 8), None);
    }

    #[test]
    fn a_moved_area_keeps_its_size_and_stops_at_the_border() {
        let moved = Grip::Inside.drag(AREA, (50, 80), (900, -900), BOUNDS);
        assert_eq!(moved, Area { left: 100, top: 0, ..AREA });
    }

    #[test]
    fn a_pulled_edge_never_passes_the_other_one() {
        let grip = Grip::at(AREA, (0, 80), 8).unwrap();
        let narrow = grip.drag(AREA, (0, 80), (500, 80), BOUNDS);
        assert_eq!(narrow, Area { left: 92, top: 50, width: 8, height: 60 });
        assert_eq!(grip.drag(AREA, (0, 80), (-500, 80), BOUNDS).left, BOUNDS.left);
    }

    #[test]
    fn a_short_drag_is_a_click_and_a_long_one_an_area() {
        let mut pick = Pick::default();
        assert_eq!(pick.release((5, 5)), None);
        pick.press((10, 10));
        assert_eq!(pick.release((12, 11)), Some(Picked::Click((12, 11))));
        pick.press((40, 30));
        assert_eq!(pick.release((10, 10)), Some(Picked::Area(Area { left: 10, top: 10, width: 30, height: 20 })));
        assert_eq!(pick, Pick::Aiming);
    }

    #[test]
    fn a_region_is_held_square_and_carried_while_it_is_drawn() {
        let mut pick = Pick::default();
        pick.press((100, 100));
        pick.move_to((40, 400));
        pick.hold_square(true);
        assert_eq!(pick.area(), Some(Area { left: 40, top: 100, width: 60, height: 60 }));
        pick.hold_square(false);
        pick.carry_to((50, 420));
        assert_eq!(pick.area(), Some(Area { left: 50, top: 120, width: 60, height: 300 }));
        assert_eq!(pick.release((50, 420)), Some(Picked::Area(Area { left: 50, top: 120, width: 60, height: 300 })));
    }
}
