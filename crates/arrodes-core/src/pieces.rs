//! A region that lies over several monitors comes from each of them in a piece of its own.

use crate::area::Area;
use crate::port::Monitor;

/// What one monitor gives to a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub monitor: Monitor,
    /// The part of the monitor, counted from its own upper left corner.
    pub part: Area,
    /// Where that part stands in the picture.
    pub at: (i32, i32),
}

/// The pieces a region is put together from; none when it lies on no monitor. What lies between monitors belongs to none.
#[must_use]
pub fn pieces(region: Area, monitors: &[Monitor]) -> Vec<Piece> {
    let piece = |monitor: &Monitor| {
        let seen = region.within(monitor.area)?;
        let part = Area { left: seen.left - monitor.area.left, top: seen.top - monitor.area.top, ..seen };
        Some(Piece { monitor: *monitor, part, at: (seen.left - region.left, seen.top - region.top) })
    };
    monitors.iter().filter_map(piece).collect()
}

/// The monitor on which most of a region lies, and that part of it.
#[must_use]
pub fn largest(region: Area, monitors: &[Monitor]) -> Option<(Monitor, Area)> {
    let size = |area: Area| u64::from(area.width) * u64::from(area.height);
    let parts = monitors.iter().filter_map(|monitor| Some((*monitor, region.within(monitor.area)?)));
    parts.max_by_key(|(_, part)| size(*part))
}

/// The smallest rectangle around every monitor.
#[must_use]
pub fn around(monitors: &[Monitor]) -> Option<Area> {
    let areas = || monitors.iter().map(|m| m.area);
    let left = areas().map(|a| a.left).min()?;
    let top = areas().map(|a| a.top).min()?;
    let right = areas().map(|a| a.left.saturating_add_unsigned(a.width)).max()?;
    let bottom = areas().map(|a| a.top.saturating_add_unsigned(a.height)).max()?;
    Some(Area::between((left, top), (right, bottom)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::Bitmap;

    const LEFT: Monitor =
        Monitor { id: 1, area: Area { left: -200, top: 0, width: 200, height: 100 }, scale: 1.0, primary: false };
    /// Lower than the other one.
    const MAIN: Monitor =
        Monitor { id: 2, area: Area { left: 0, top: 20, width: 300, height: 100 }, scale: 1.5, primary: true };

    #[test]
    fn a_region_on_one_monitor_is_one_piece() {
        let region = Area { left: 10, top: 30, width: 50, height: 40 };
        let all = pieces(region, &[LEFT, MAIN]);
        assert_eq!(all, [Piece { monitor: MAIN, part: Area { left: 10, top: 10, ..region }, at: (0, 0) }]);
        assert_eq!(pieces(Area { top: 500, ..region }, &[LEFT, MAIN]), []);
    }

    #[test]
    fn the_pieces_of_a_wide_region_make_the_whole_picture() {
        let region = Area { left: -30, top: 0, width: 70, height: 50 };
        let mut picture = Bitmap::filled(region.width, region.height, [0, 0, 0, 255]);
        for piece in pieces(region, &[LEFT, MAIN]) {
            let shade = if piece.monitor.id == 1 { 100 } else { 200 };
            let part = Bitmap::filled(piece.part.width, piece.part.height, [shade, shade, shade, 255]);
            picture.put(&part, piece.at.0, piece.at.1);
        }
        let shade = |x: usize, y: usize| picture.bgra()[(y * region.width as usize + x) * 4];
        assert_eq!([shade(0, 0), shade(29, 49)], [100, 100], "the left monitor");
        assert_eq!([shade(30, 20), shade(69, 49)], [200, 200], "the main one");
        assert_eq!(shade(30, 19), 0, "above the main monitor there is nothing");
    }

    #[test]
    fn the_largest_part_tells_the_monitor() {
        let region = Area { left: -30, top: 20, width: 70, height: 50 };
        assert_eq!(largest(region, &[LEFT, MAIN]), Some((MAIN, Area { left: 0, top: 20, width: 40, height: 50 })));
        assert_eq!(around(&[LEFT, MAIN]), Some(Area { left: -200, top: 0, width: 500, height: 120 }));
    }
}
