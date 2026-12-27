//! A part inside the window of another program, which keeps its place there while the window moves and changes its size.

use crate::area::Area;

/// A part of a window, as it was picked. Its places are counted from the upper left corner of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    area: Area,
    /// The size of the window when the part was picked.
    window: (u32, u32),
}

/// One direction of a part: where it begins and how long it is.
fn along(begin: u32, length: u32, before: u32, now: u32) -> (u32, u32) {
    let after = before.saturating_sub(begin + length);
    if begin == 0 && after == 0 {
        // from edge to edge: it stays so
        return (0, now);
    }
    let length = length.min(now);
    let begin = if begin <= after { begin } else { now.saturating_sub(after + length) };
    (begin.min(now - length), length)
}

impl Part {
    /// `picked` and `window` are both in pixels of the desktop. `None` when they do not meet.
    #[must_use]
    pub fn new(picked: Area, window: Area) -> Option<Self> {
        let inside = picked.within(window)?;
        let area = Area { left: inside.left - window.left, top: inside.top - window.top, ..inside };
        Some(Self { area, window: (window.width, window.height) })
    }

    /// Where it is when the window has the size `now`. It keeps its size and its distance from the edges next to it: a list at
    /// the right edge is still at the right edge. A window that has become too small shows less of it.
    #[must_use]
    pub fn in_window(self, now: (u32, u32)) -> Area {
        let (left, width) = along(self.area.left.unsigned_abs(), self.area.width, self.window.0, now.0);
        let (top, height) = along(self.area.top.unsigned_abs(), self.area.height, self.window.1, now.1);
        Area { left: left.cast_signed(), top: top.cast_signed(), width, height }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Area = Area { left: 500, top: 100, width: 1000, height: 800 };

    fn part(left: i32, top: i32, width: u32, height: u32) -> Part {
        Part::new(Area { left: 500 + left, top: 100 + top, width, height }, WINDOW).unwrap()
    }

    #[test]
    fn a_window_that_only_moves_changes_nothing() {
        let picked = Area { left: 10, top: 20, width: 300, height: 200 };
        assert_eq!(part(10, 20, 300, 200).in_window((1000, 800)), picked);
    }

    #[test]
    fn a_part_stays_at_the_edges_next_to_it() {
        let list = part(700, 40, 280, 300);
        assert_eq!(list.in_window((1400, 900)), Area { left: 1100, top: 40, width: 280, height: 300 });
        assert_eq!(part(0, 760, 1000, 40).in_window((600, 500)), Area { left: 0, top: 460, width: 600, height: 40 });
    }

    #[test]
    fn a_window_that_is_too_small_shows_less() {
        let shown = part(100, 100, 600, 600).in_window((400, 300));
        assert_eq!(shown, Area { left: 0, top: 0, width: 400, height: 300 });
    }

    #[test]
    fn only_what_lies_in_the_window_can_be_picked() {
        assert!(Part::new(Area { left: 0, top: 0, width: 100, height: 100 }, WINDOW).is_none());
        let half = Part::new(Area { left: 400, top: 100, width: 200, height: 100 }, WINDOW).unwrap();
        assert_eq!(half.in_window((1000, 800)), Area { left: 0, top: 0, width: 100, height: 100 });
    }
}
