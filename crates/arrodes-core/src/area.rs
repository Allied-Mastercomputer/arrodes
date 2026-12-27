//! Rectangles in physical pixels of the whole desktop. A monitor left of or above the main one has negative coordinates.

/// A rectangle on the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// The rectangle between two corners, whichever way it was dragged.
    #[must_use]
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Self {
        Self { left: a.0.min(b.0), top: a.1.min(b.1), width: a.0.abs_diff(b.0), height: a.1.abs_diff(b.1) }
    }

    /// The part inside `outer`, or `None` when they do not meet.
    #[must_use]
    pub fn within(self, outer: Self) -> Option<Self> {
        let left = self.left.max(outer.left);
        let top = self.top.max(outer.top);
        let right =
            (self.left.saturating_add_unsigned(self.width)).min(outer.left.saturating_add_unsigned(outer.width));
        let bottom =
            (self.top.saturating_add_unsigned(self.height)).min(outer.top.saturating_add_unsigned(outer.height));
        (right > left && bottom > top).then(|| Self::between((left, top), (right, bottom)))
    }

    /// The place of a whole window whose content is to fill this rectangle. `window` and `content` say where both are now: what
    /// lies between them is the border the system keeps around the content, seen or not.
    #[must_use]
    pub fn with_border(self, window: Self, content: Self) -> Self {
        Self {
            left: self.left - (content.left - window.left),
            top: self.top - (content.top - window.top),
            width: self.width + window.width.saturating_sub(content.width),
            height: self.height + window.height.saturating_sub(content.height),
        }
    }

    /// The same rectangle with even sides, which video encoders ask for.
    #[must_use]
    pub fn even(self) -> Self {
        Self { width: self.width & !1, height: self.height & !1, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT_MONITOR: Area = Area { left: -1920, top: 0, width: 1920, height: 1080 };

    #[test]
    fn a_drag_in_any_direction_gives_the_same_area() {
        let area = Area { left: -300, top: 10, width: 200, height: 90 };
        assert_eq!(Area::between((-300, 10), (-100, 100)), area);
        assert_eq!(Area::between((-100, 100), (-300, 10)), area);
    }

    #[test]
    fn an_area_is_cut_at_the_edge_of_its_monitor() {
        let area = Area { left: -100, top: 1000, width: 300, height: 300 };
        assert_eq!(area.within(LEFT_MONITOR), Some(Area { left: -100, top: 1000, width: 100, height: 80 }));
        assert_eq!(Area { left: 0, ..area }.within(LEFT_MONITOR), None);
    }

    #[test]
    fn a_window_is_larger_than_its_content_by_its_border() {
        let window = Area { left: 100, top: 50, width: 406, height: 303 };
        let content = Area { left: 103, top: 50, width: 400, height: 300 };
        let wanted = Area { left: -1500, top: 900, width: 700, height: 60 };
        assert_eq!(wanted.with_border(window, content), Area { left: -1503, top: 900, width: 706, height: 63 });
        assert_eq!(wanted.with_border(content, content), wanted, "nothing is added without a border");
    }

    #[test]
    fn an_odd_area_loses_one_pixel() {
        assert_eq!(
            Area { left: 1, top: 1, width: 101, height: 80 }.even(),
            Area { left: 1, top: 1, width: 100, height: 80 }
        );
    }
}
