//! What is being worked on in the drawing window: a picture with marks on it, or a sheet on which several pictures stand.

use std::sync::Arc;

use am_tokens::window::INK;
use kurbo::{Point, Rect, Size, Vec2};
use serde::{Deserialize, Serialize};

use super::hand::Hand;
use super::join::{arrange, picture_under, Order, Way, SHEET};
use super::mark::{block_between, Boldness, Colour, Kind, Mark, PictureLook, Sign, Style};
use super::scene::{paints, sign_size, Paint, Writer};
use super::sheet::Id;
use crate::area::Area;
use crate::bitmap::Bitmap;
use crate::port::Shot;
use crate::reshape::Block;

/// What lies below the pictures of a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ground {
    #[default]
    White,
    Dark,
    /// It can be seen through.
    None,
}

impl Ground {
    #[must_use]
    pub const fn bgra(self) -> [u8; 4] {
        match self {
            Self::White => [255; 4],
            Self::Dark => [INK.ground.b, INK.ground.g, INK.ground.r, 0xff],
            Self::None => [0; 4],
        }
    }
}

#[derive(Debug, Clone)]
enum Base {
    /// One picture that is drawn on. The pointer can be shown in one that was just taken.
    Picture { shot: Arc<Shot>, pointer: bool, taken: bool },
    /// An empty sheet for several pictures.
    Sheet { ground: Ground, order: Order, numbered: bool },
}

#[derive(Debug, Clone)]
pub struct Work {
    base: Base,
    size: Size,
    /// The part that is kept.
    frame: Rect,
    pub hand: Hand,
}

fn rect_of(area: Area) -> Rect {
    Rect::from_origin_size((f64::from(area.left), f64::from(area.top)), (f64::from(area.width), f64::from(area.height)))
}

/// Whole pixels, at least one of them.
fn area_of(rect: Rect) -> Area {
    #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of i32")]
    let whole = |x: f64, y: f64| (x.round() as i32, y.round() as i32);
    let area = Area::between(whole(rect.x0, rect.y0), whole(rect.x1, rect.y1));
    Area { width: area.width.max(1), height: area.height.max(1), ..area }
}

impl Work {
    /// A part of the desktop that was just taken. `frame` is in pixels of the desktop; `None` when it does not touch the shot.
    #[must_use]
    pub fn of_shot(shot: Arc<Shot>, frame: Area, pointer: bool) -> Option<Self> {
        let local = Area { left: frame.left - shot.area.left, top: frame.top - shot.area.top, ..frame };
        let bounds = shot.picture.bounds();
        let frame = rect_of(local.within(bounds)?);
        let base = Base::Picture { shot, pointer, taken: true };
        Some(Self { base, size: rect_of(bounds).size(), frame, hand: Hand::default() })
    }

    /// A picture from a file, whole.
    #[must_use]
    pub fn of_picture(picture: Bitmap) -> Self {
        let bounds = picture.bounds();
        let shot = Arc::new(Shot { area: bounds, picture, pointer: None });
        let base = Base::Picture { shot, pointer: false, taken: false };
        Self { base, size: rect_of(bounds).size(), frame: rect_of(bounds), hand: Hand::default() }
    }

    /// An empty sheet to put pictures on.
    #[must_use]
    pub fn sheet() -> Self {
        let base = Base::Sheet { ground: Ground::default(), order: Order::default(), numbered: true };
        Self { base, size: SHEET, frame: SHEET.to_rect(), hand: Hand::default() }
    }

    /// The picture below the marks; `None` for a sheet.
    #[must_use]
    pub fn shot(&self) -> Option<&Arc<Shot>> {
        match &self.base {
            Base::Picture { shot, .. } => Some(shot),
            Base::Sheet { .. } => None,
        }
    }

    #[must_use]
    pub fn is_sheet(&self) -> bool {
        matches!(self.base, Base::Sheet { .. })
    }

    /// Whether it was taken from the desktop, and not read from a file or put together.
    #[must_use]
    pub fn is_taken(&self) -> bool {
        matches!(self.base, Base::Picture { taken: true, .. })
    }

    /// The whole of it, in its own pixels.
    #[must_use]
    pub fn whole(&self) -> Rect {
        self.size.to_rect()
    }

    /// The part that is kept.
    #[must_use]
    pub fn frame(&self) -> Rect {
        self.frame
    }

    /// Keeps another part. One that lies outside changes nothing.
    pub fn reframe(&mut self, frame: Rect) {
        let inside = frame.intersect(self.whole());
        if inside.width() >= 1.0 && inside.height() >= 1.0 {
            self.frame = rect_of(area_of(inside));
        }
    }

    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.frame != self.whole()
    }

    #[must_use]
    pub fn pointer(&self) -> Option<bool> {
        match &self.base {
            Base::Picture { shot, pointer, .. } if shot.pointer.is_some() => Some(*pointer),
            _ => None,
        }
    }

    pub fn show_pointer(&mut self, shown: bool) {
        if let Base::Picture { pointer, .. } = &mut self.base {
            *pointer = shown;
        }
    }

    // ---- several pictures ----

    /// Makes a sheet of a picture that was drawn on, with the picture as the lowest thing on it.
    pub fn to_sheet(&mut self) {
        let Base::Picture { .. } = &self.base else { return };
        let (ground, frame) = (self.ground_picture(), area_of(self.frame));
        let picture = ground.crop(frame).unwrap_or(ground);
        let shift = -self.frame.origin().to_vec2();
        let mut hand = self.hand.fresh();
        hand.sheet.add(picture_mark(Arc::new(picture), Point::ZERO));
        for item in self.hand.sheet.items() {
            hand.sheet.add(item.mark.moved(shift));
        }
        hand.sheet.choose([]);
        *self = Self { hand, ..Self::sheet() };
        self.arrange();
    }

    /// Puts one more picture on the sheet. A picture that was drawn on becomes a sheet by it.
    pub fn add_picture(&mut self, picture: Bitmap) {
        self.to_sheet();
        let place = self.frame.origin() + Vec2::new(80.0, 120.0);
        self.hand.sheet.add(picture_mark(Arc::new(picture), place));
        self.hand.sheet.choose([]);
        self.arrange();
    }

    #[must_use]
    pub fn pictures(&self) -> usize {
        self.hand.sheet.items().iter().filter(|item| matches!(item.mark.kind, Kind::Picture { .. })).count()
    }

    #[must_use]
    pub fn order(&self) -> Order {
        match self.base {
            Base::Sheet { order, .. } => order,
            Base::Picture { .. } => Order { way: Way::Free, ..Order::default() },
        }
    }

    pub fn set_order(&mut self, new: Order) {
        self.to_sheet();
        if let Base::Sheet { order, .. } = &mut self.base {
            *order = new;
        }
        self.arrange();
    }

    #[must_use]
    pub fn ground(&self) -> Option<Ground> {
        match self.base {
            Base::Sheet { ground, .. } => Some(ground),
            Base::Picture { .. } => None,
        }
    }

    pub fn set_ground(&mut self, new: Ground) {
        if let Base::Sheet { ground, .. } = &mut self.base {
            *ground = new;
        }
    }

    #[must_use]
    pub fn is_numbered(&self) -> bool {
        matches!(self.base, Base::Sheet { numbered: true, .. })
    }

    pub fn set_numbered(&mut self, on: bool) {
        if let Base::Sheet { numbered, .. } = &mut self.base {
            *numbered = on;
        }
    }

    /// Puts the pictures where the chosen way wants them, and makes the sheet as large as they need.
    pub fn arrange(&mut self) {
        let Base::Sheet { order, .. } = self.base else { return };
        self.size = self.hand.sheet.rearrange(|items| arrange(items, order));
        self.frame = self.size.to_rect();
    }

    /// After a picture was dragged: over another one the two change places, else the sheet is free from now on.
    pub fn dropped(&mut self, id: Id) {
        let Base::Sheet { order, .. } = &mut self.base else { return };
        let Some(bounds) =
            self.hand.sheet.get(id).filter(|mark| matches!(mark.kind, Kind::Picture { .. })).map(Mark::bounds)
        else {
            return;
        };
        if order.way == Way::Free {
            self.arrange();
            return;
        }
        if let Some(other) = picture_under(self.hand.sheet.items(), bounds.center(), id) {
            self.hand.sheet.rearrange(|items| {
                if let Some(this) = items.iter().position(|item| item.id == id) {
                    items.swap(this, other);
                }
            });
        } else {
            order.way = Way::Free;
        }
        self.arrange();
    }

    /// The picture that would change places with this one if it were let go now.
    #[must_use]
    pub fn lands_on(&self, id: Id) -> Option<Rect> {
        let Base::Sheet { order, .. } = &self.base else { return None };
        let mark = self.hand.sheet.get(id).filter(|mark| matches!(mark.kind, Kind::Picture { .. }))?;
        let items = self.hand.sheet.items();
        let other = (order.way != Way::Free).then(|| picture_under(items, mark.bounds().center(), id))??;
        items.get(other).map(|item| item.mark.bounds())
    }

    // ---- what is seen ----

    /// The picture below everything that is painted: the shot, or the empty ground of the sheet.
    #[must_use]
    pub fn ground_picture(&self) -> Bitmap {
        match &self.base {
            Base::Picture { shot, pointer, .. } => {
                let mut picture = shot.picture.clone();
                if let (true, Some((patch, (left, top)))) = (*pointer, &shot.pointer) {
                    picture.put(patch, *left, *top);
                }
                picture
            }
            Base::Sheet { ground, .. } => {
                let whole = area_of(self.whole());
                Bitmap::filled(whole.width, whole.height, ground.bgra())
            }
        }
    }

    /// Everything that is painted over the ground.
    #[must_use]
    pub fn paints(&self, writer: &dyn Writer) -> Vec<Paint> {
        let mut all = self.hand.sheet.paints(self.whole(), writer);
        if self.is_numbered() && self.pictures() > 1 {
            all.extend(self.numbers().iter().flat_map(|mark| paints(mark, writer)));
        }
        all
    }

    /// A number in the corner of every picture.
    fn numbers(&self) -> Vec<Mark> {
        let boldness = Boldness::Thick;
        let size = sign_size(boldness);
        let style = Style { colour: Colour::of(INK.pen_red), boldness, ..Style::default() };
        let pictures = self
            .hand
            .sheet
            .items()
            .iter()
            .filter(|item| matches!(item.mark.kind, Kind::Picture { .. }) && !item.mark.hidden);
        pictures
            .zip(1..)
            .map(|(item, number)| {
                let middle = item.mark.bounds().origin() + size.to_vec2() * 0.75;
                Mark::new(Kind::Sign { sign: Sign::Number(number), block: Block { middle, size, angle: 0.0 } }, style)
            })
            .collect()
    }

    /// The part that is kept, in whole pixels.
    #[must_use]
    pub fn kept(&self) -> Area {
        area_of(self.frame)
    }

    /// The colour at a place of the ground, for the pipette.
    #[must_use]
    pub fn colour_at(&self, at: Point) -> Option<Colour> {
        #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
        let area = Area { left: at.x.floor() as i32, top: at.y.floor() as i32, width: 1, height: 1 };
        let under = self.hand.sheet.items().iter().rev().find_map(|item| {
            let Kind::Picture { picture, block, .. } = &item.mark.kind else { return None };
            let inside = block.inside_out(at);
            let (across, down) = (inside.x / block.size.width + 0.5, inside.y / block.size.height + 0.5);
            let there = (0.0..1.0).contains(&across) && (0.0..1.0).contains(&down) && !item.mark.hidden;
            #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
            let place = there.then(|| Area {
                left: (across * f64::from(picture.width())) as i32,
                top: (down * f64::from(picture.height())) as i32,
                width: 1,
                height: 1,
            })?;
            picture.crop(place)
        });
        let pixel = match (&self.base, under) {
            (_, Some(pixel)) => pixel,
            (Base::Picture { shot, .. }, None) => shot.picture.crop(area)?,
            (Base::Sheet { ground, .. }, None) => Bitmap::filled(1, 1, ground.bgra()),
        };
        let [b, g, r, _] = *pixel.bgra().first_chunk::<4>()?;
        Some(Colour([r, g, b]))
    }
}

fn picture_mark(picture: Arc<Bitmap>, place: Point) -> Mark {
    let (width, height) = (f64::from(picture.width()), f64::from(picture.height()));
    let block = block_between(place, place + Vec2::new(width, height));
    let kind = Kind::Picture { look: PictureLook::Framed, picture, block, flipped: false, tipped: false };
    Mark::new(kind, Style::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Bitmap {
        Bitmap::filled(width, height, [1, 2, 3, 255])
    }

    #[test]
    fn a_second_picture_makes_a_sheet_and_nothing_covers_anything() {
        let mut work = Work::of_picture(picture(300, 200));
        work.reframe(Rect::new(0.0, 0.0, 100.0, 50.0));
        work.add_picture(picture(80, 400));
        assert!(work.is_sheet() && work.pictures() == 2);
        let places: Vec<Rect> = work.hand.sheet.items().iter().map(|item| item.mark.bounds()).collect();
        assert!((places[0].width() - 100.0).abs() < 1e-9, "only the part that was kept goes along");
        assert!(places[0].intersect(places[1]).area() <= 0.0);
    }

    #[test]
    fn a_picture_dropped_on_another_changes_places_and_elsewhere_the_sheet_is_free() {
        let mut work = Work::sheet();
        for _ in 0..3 {
            work.add_picture(picture(200, 100));
        }
        let ids: Vec<Id> = work.hand.sheet.items().iter().map(|item| item.id).collect();
        let third = work.hand.sheet.get(ids[2]).unwrap().bounds().center();
        work.hand.sheet.change(ids[0], |mark| mark.moved(third - mark.bounds().center()));
        work.dropped(ids[0]);
        let now: Vec<Id> = work.hand.sheet.items().iter().map(|item| item.id).collect();
        assert_eq!((now, work.order().way), (vec![ids[2], ids[1], ids[0]], Way::Row));
        work.hand.sheet.change(ids[1], |mark| mark.moved(Vec2::new(0.0, 900.0)));
        work.dropped(ids[1]);
        assert_eq!(work.order().way, Way::Free);
    }

    #[test]
    fn the_pipette_takes_the_colour_that_is_seen() {
        let mut work = Work::of_picture(picture(30, 20));
        assert_eq!(work.colour_at(Point::new(5.0, 5.0)), Some(Colour([3, 2, 1])));
        assert_eq!(work.colour_at(Point::new(50.0, 5.0)), None);
        work.to_sheet();
        assert_eq!(work.colour_at(Point::new(1.0, 1.0)), Some(Colour([255; 3])), "the ground beside it");
    }

    #[test]
    fn a_frame_outside_of_the_picture_changes_nothing() {
        let mut work = Work::of_picture(picture(30, 20));
        work.reframe(Rect::new(100.0, 100.0, 120.0, 120.0));
        assert!(!work.is_cut());
        work.reframe(Rect::new(20.0, 10.0, 90.0, 90.0));
        assert_eq!(work.kept(), Area { left: 20, top: 10, width: 10, height: 10 });
    }
}
