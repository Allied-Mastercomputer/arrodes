//! Putting several pictures together on one sheet: in one of a few ways, or freely.

use kurbo::{Point, Rect, Size, Vec2};

use super::align::Edge;
use super::mark::{block_between, Kind, Mark};
use super::sheet::Item;
use crate::reshape::Block;

/// Around the pictures and between them, in pixels of the sheet.
const GAP: f64 = 20.0;
/// The sheet of the ways that share it out.
pub const SHEET: Size = Size::new(1920.0, 1200.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Way {
    #[default]
    Row,
    Column,
    Grid,
    /// One large, the others beside it.
    Left,
    /// One large, the others below it.
    Top,
    /// One over the other, each a little further.
    Steps,
    /// One whole, the others small in its corner.
    Corner,
    /// Wherever they are dragged.
    Free,
}

impl Way {
    pub const ALL: [Self; 8] =
        [Self::Row, Self::Column, Self::Grid, Self::Left, Self::Top, Self::Steps, Self::Corner, Self::Free];

    /// Whether the pictures keep their size and the sheet grows with them.
    #[must_use]
    pub const fn grows(self) -> bool {
        matches!(self, Self::Row | Self::Column)
    }

    /// Where `count` pictures stand: left, top, width and height in hundredths of the sheet.
    #[must_use]
    pub fn cells(self, count: usize) -> Vec<[f64; 4]> {
        #[allow(clippy::cast_precision_loss, reason = "a few pictures")]
        let n = count.max(1) as f64;
        let rest = (n - 1.0).max(1.0);
        let cell = |i: usize| {
            #[allow(clippy::cast_precision_loss, reason = "a few pictures")]
            let i = i as f64;
            let first = i == 0.0;
            match self {
                Self::Row => [3.0 + i * 94.0 / n, 3.0, 94.0 / n - 2.0, 94.0],
                Self::Column => [3.0, 3.0 + i * 94.0 / n, 94.0, 94.0 / n - 3.0],
                Self::Grid => {
                    let across = n.sqrt().ceil();
                    let down = (n / across).ceil();
                    let (x, y) = (i % across, (i / across).floor());
                    [3.0 + x * 94.0 / across, 3.0 + y * 94.0 / down, 94.0 / across - 2.0, 94.0 / down - 3.0]
                }
                Self::Left if first => [3.0, 3.0, 62.0, 94.0],
                Self::Left => [67.0, 3.0 + (i - 1.0) * 94.0 / rest, 30.0, 94.0 / rest - 3.0],
                Self::Top if first => [3.0, 3.0, 94.0, 62.0],
                Self::Top => [3.0 + (i - 1.0) * 94.0 / rest, 68.0, 94.0 / rest - 2.0, 29.0],
                Self::Steps => [3.0 + i * 40.0 / rest, 3.0 + i * 40.0 / rest, 54.0, 54.0],
                Self::Corner if first => [3.0, 3.0, 94.0, 94.0],
                Self::Corner => [69.0 - (i - 1.0) * 27.0 % 81.0, 68.0, 25.0, 26.0],
                Self::Free => [[6.0, 10.0, 42.0, 40.0], [54.0, 18.0, 38.0, 38.0], [30.0, 56.0, 36.0, 34.0]][if first {
                    0
                } else if i % 2.0 == 0.0 {
                    2
                } else {
                    1
                }],
            }
        };
        (0..count).map(cell).collect()
    }
}

/// How the pictures of a way that grows stand beside each other.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Order {
    pub way: Way,
    /// All as high, or as wide, as the largest one; else each keeps its own size.
    pub same_size: bool,
    pub align: Edge,
    /// How large a sheet is at least on which everything stands freely.
    #[serde(default = "usual_sheet")]
    pub room: Size,
}

fn usual_sheet() -> Size {
    SHEET
}

impl Default for Order {
    fn default() -> Self {
        Self { way: Way::default(), same_size: false, align: Edge::Middle, room: SHEET }
    }
}

/// The own size of the picture of a mark, as it was taken.
fn own(mark: &Mark) -> Option<Size> {
    let Kind::Picture { picture, .. } = &mark.kind else { return None };
    Some(Size::new(picture.width().into(), picture.height().into()))
}

/// Puts the pictures in their places; what was drawn on one goes with it. The sheet that holds them comes back.
pub fn arrange(items: &mut [Item], order: Order) -> Size {
    let pictures: Vec<(usize, Size)> =
        items.iter().enumerate().filter_map(|(i, item)| Some((i, own(&item.mark)?))).collect();
    if order.way == Way::Free || pictures.is_empty() {
        return sheet_of(items, order.room);
    }
    let sizes: Vec<Size> = pictures.iter().map(|(_, size)| *size).collect();
    let (places, sheet) = if order.way.grows() { beside(&sizes, order) } else { shared(&sizes, order.way) };
    let before: Vec<(Rect, usize)> = pictures.iter().map(|(i, _)| (items[*i].mark.bounds(), *i)).collect();
    // what was drawn on a picture is found before anything has moved
    let drawn: Vec<(usize, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| own(&item.mark).is_none())
        .filter_map(|(i, item)| {
            let middle = item.mark.bounds().center();
            let on = before.iter().rposition(|(rect, _)| rect.contains(middle))?;
            Some((i, on))
        })
        .collect();
    for (i, on) in drawn {
        items[i].mark = carried(&items[i].mark, before[on].0, places[on]);
    }
    for ((i, _), place) in pictures.iter().zip(&places) {
        items[*i].mark = items[*i].mark.clone().with_block(block_of(*place));
    }
    sheet
}

fn block_of(rect: Rect) -> Block {
    block_between(rect.origin(), Point::new(rect.x1, rect.y1))
}

fn beside(sizes: &[Size], order: Order) -> (Vec<Rect>, Size) {
    let row = order.way == Way::Row;
    // along the row or column first, then across it
    let turn = |size: Size| if row { (size.width, size.height) } else { (size.height, size.width) };
    let largest = sizes.iter().map(|size| turn(*size).1).fold(0.0, f64::max);
    let sizes: Vec<(f64, f64)> = sizes
        .iter()
        .map(|size| {
            let (along, across) = turn(*size);
            if order.same_size {
                (along * largest / across.max(1.0), largest)
            } else {
                (along, across)
            }
        })
        .collect();
    let mut at = GAP;
    let places = sizes
        .iter()
        .map(|(along, across)| {
            let start = match order.align {
                Edge::Start => GAP,
                Edge::Middle => GAP + (largest - across) / 2.0,
                Edge::End => GAP + largest - across,
            };
            let place = if row {
                Rect::from_origin_size((at, start), (*along, *across))
            } else {
                Rect::from_origin_size((start, at), (*across, *along))
            };
            at += along + GAP;
            place
        })
        .collect();
    let across = largest + 2.0 * GAP;
    (places, if row { Size::new(at, across) } else { Size::new(across, at) })
}

fn shared(sizes: &[Size], way: Way) -> (Vec<Rect>, Size) {
    let cells = way.cells(sizes.len());
    let places = sizes.iter().zip(cells).map(|(size, [left, top, width, height])| {
        let cell = Rect::from_origin_size(
            (left * SHEET.width / 100.0, top * SHEET.height / 100.0),
            (width * SHEET.width / 100.0, height * SHEET.height / 100.0),
        );
        // the whole picture is seen, as large as it fits
        let scale = (cell.width() / size.width.max(1.0)).min(cell.height() / size.height.max(1.0));
        Rect::from_center_size(cell.center(), *size * scale)
    });
    (places.collect(), SHEET)
}

/// A mark that goes with its picture, and grows and shrinks with it.
fn carried(mark: &Mark, from: Rect, to: Rect) -> Mark {
    let scale = to.width() / from.width().max(1.0);
    let place = |at: Point| to.origin() + (at - from.origin()) * scale;
    let mut mark = mark.clone();
    match &mut mark.kind {
        Kind::Line { from, to } => (*from, *to) = (place(*from), place(*to)),
        Kind::Arrow { from, to, bend, .. } => {
            (*from, *to) = (place(*from), place(*to));
            *bend = bend.map(place);
        }
        Kind::Pen { points, .. } => points.iter_mut().for_each(|point| *point = place(*point)),
        // words and signs have sizes of their own: they move and stay as large as they are
        Kind::Text { block, .. } | Kind::Sign { block, .. } => block.middle = place(block.middle),
        _ => {
            if let Some(block) = mark.block() {
                let block = Block { middle: place(block.middle), size: block.size * scale, ..block };
                return mark.with_block(block);
            }
        }
    }
    mark
}

/// A sheet that holds everything, never smaller than `least`.
#[must_use]
pub fn sheet_of(items: &[Item], least: Size) -> Size {
    let edge = |item: &Item| {
        let bounds = item.mark.bounds();
        Vec2::new(bounds.x1 + GAP, bounds.y1 + GAP)
    };
    let far = items.iter().filter(|item| own(&item.mark).is_some()).map(edge);
    far.fold(least, |size, far| Size::new(size.width.max(far.x), size.height.max(far.y)))
}

/// The picture below a place other than `not`: the one that changes places with it when it is dropped there.
#[must_use]
pub fn picture_under(items: &[Item], at: Point, not: super::sheet::Id) -> Option<usize> {
    items.iter().rposition(|item| item.id != not && own(&item.mark).is_some() && item.mark.bounds().contains(at))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::mark::{PictureLook, ShapeLook, Style};
    use super::super::sheet::Sheet;
    use super::*;
    use crate::bitmap::Bitmap;

    fn picture(width: u32, height: u32) -> Mark {
        let picture = Arc::new(Bitmap::filled(width, height, [9, 9, 9, 255]));
        let block = block_between(Point::ZERO, Point::new(width.into(), height.into()));
        let kind = Kind::Picture { look: PictureLook::Plain, picture, block, flipped: false, tipped: false };
        Mark::new(kind, Style::default())
    }

    fn items(sizes: &[(u32, u32)]) -> Vec<Item> {
        let mut sheet = Sheet::default();
        for (width, height) in sizes {
            sheet.add(picture(*width, *height));
        }
        sheet.items().to_vec()
    }

    const SIZES: [(u32, u32); 5] = [(640, 372), (300, 420), (820, 300), (220, 128), (100, 900)];

    #[test]
    fn stacked_pictures_keep_their_size_and_never_cover_each_other() {
        for way in [Way::Row, Way::Column] {
            for same_size in [false, true] {
                for align in [Edge::Start, Edge::Middle, Edge::End] {
                    let mut items = items(&SIZES);
                    let sheet = arrange(&mut items, Order { way, same_size, align, ..Order::default() }).to_rect();
                    let places: Vec<Rect> = items.iter().map(|item| item.mark.bounds()).collect();
                    for (i, place) in places.iter().enumerate() {
                        assert_eq!(sheet.union(*place), sheet);
                        assert!(places[..i].iter().all(|other| other.intersect(*place).area() <= 0.0));
                        if !same_size {
                            assert!((place.width() - f64::from(SIZES[i].0)).abs() < 1e-6);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_way_shows_every_picture_whole() {
        for way in Way::ALL {
            for count in 1..=5 {
                let mut items = items(&SIZES[..count]);
                let sheet = arrange(&mut items, Order { way, ..Order::default() }).to_rect();
                for (item, (width, height)) in items.iter().zip(SIZES) {
                    let place = item.mark.bounds();
                    assert_eq!(sheet.union(place), sheet, "{way:?} with {count}");
                    let ratio = place.width() / place.height() * f64::from(height) / f64::from(width);
                    assert!((ratio - 1.0).abs() < 1e-6, "{way:?} squeezes a picture");
                }
            }
        }
    }

    #[test]
    fn what_was_drawn_on_a_picture_goes_with_it() {
        let mut sheet = Sheet::default();
        sheet.add(picture(400, 200));
        sheet.add(picture(400, 200).moved(Vec2::new(1000.0, 0.0)));
        let block = block_between(Point::new(1100.0, 50.0), Point::new(1200.0, 100.0));
        sheet.add(Mark::new(Kind::Shape { look: ShapeLook::Box, block }, Style::default()));
        let mut items = sheet.items().to_vec();
        arrange(&mut items, Order { way: Way::Column, ..Order::default() });
        let (on, mark) = (items[1].mark.bounds(), items[2].mark.bounds());
        assert!((mark.origin() - on.origin() - Vec2::new(100.0, 50.0)).hypot() < 1e-6);
    }

    #[test]
    fn a_free_sheet_grows_with_what_is_dragged_out_of_it() {
        let mut sheet = Sheet::default();
        sheet.add(picture(400, 200).moved(Vec2::new(3000.0, 0.0)));
        let mut items = sheet.items().to_vec();
        let size = arrange(&mut items, Order { way: Way::Free, ..Order::default() });
        assert_eq!(size, Size::new(3420.0, SHEET.height));
    }
}
