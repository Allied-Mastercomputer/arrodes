//! What is being worked on in the drawing window: a picture with marks on it, or a sheet on which several pictures stand.

use std::sync::Arc;

use am_tokens::window::INK;
use kurbo::{Point, Rect, Size, Vec2};
use serde::{Deserialize, Serialize};

use super::hand::Hand;
use super::join::{arrange, picture_under, sheet_of, Order, Way, SHEET};
use super::mark::{block_between, Colour, Kind, Mark, PictureLook, Sign, Style};
use super::scene::{paints, sign_size, Paint, Writer};
use super::sheet::{Id, Item};
use crate::area::Area;
use crate::bitmap::Bitmap;
use crate::port::Shot;
use crate::reshape::Block;

/// So far, in pixels of the picture, a pressed picture may move and is still only pressed.
const TREMBLE: f64 = 8.0;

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

/// What a file with layers says about a drawing. The pictures lie beside it and are named by their numbers.
#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    base: StoredBase,
    size: Size,
    frame: Rect,
    marks: Vec<StoredMark>,
}

#[derive(Serialize, Deserialize)]
enum StoredBase {
    Picture(usize),
    Sheet { ground: Ground, order: Order, numbered: bool },
}

#[derive(Serialize, Deserialize)]
struct StoredMark {
    #[serde(flatten)]
    mark: Mark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    picture: Option<usize>,
}

/// Grows when an older app could not read the file any more.
const VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct Work {
    base: Base,
    size: Size,
    pub hand: Hand,
}

fn rect_of(area: Area) -> Rect {
    Rect::from_origin_size((f64::from(area.left), f64::from(area.top)), (f64::from(area.width), f64::from(area.height)))
}

/// The same rectangle on whole pixels, as it is cut.
#[must_use]
pub fn whole_pixels(rect: Rect) -> Rect {
    rect_of(area_of(rect))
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
        let mut work = Self { base, size: rect_of(bounds).size(), hand: Hand::default() };
        work.hand.sheet.set_cut(Some(frame));
        Some(work)
    }

    /// A picture from a file, whole.
    #[must_use]
    pub fn of_picture(picture: Bitmap) -> Self {
        let bounds = picture.bounds();
        let shot = Arc::new(Shot { area: bounds, picture, pointer: None });
        let base = Base::Picture { shot, pointer: false, taken: false };
        Self { base, size: rect_of(bounds).size(), hand: Hand::default() }
    }

    /// An empty sheet to put pictures on.
    #[must_use]
    pub fn sheet() -> Self {
        let base = Base::Sheet { ground: Ground::default(), order: Order::default(), numbered: true };
        Self { base, size: SHEET, hand: Hand::default() }
    }

    /// The drawing as text, and the pictures it speaks of. Everything can be moved again later, and what is hidden is still there.
    #[must_use]
    pub fn to_layers(&self) -> (String, Vec<Arc<Bitmap>>) {
        let mut pictures = Vec::new();
        let mut number = |picture: Arc<Bitmap>| {
            pictures.push(picture);
            pictures.len() - 1
        };
        let base = match &self.base {
            // the pointer is a part of the picture from now on, or it is not
            Base::Picture { .. } => StoredBase::Picture(number(Arc::new(self.ground_picture()))),
            Base::Sheet { ground, order, numbered } => {
                StoredBase::Sheet { ground: *ground, order: *order, numbered: *numbered }
            }
        };
        let marks = self.hand.sheet.items().iter().map(|item| {
            let picture =
                if let Kind::Picture { picture, .. } = &item.mark.kind { Some(picture.clone()) } else { None };
            StoredMark { mark: item.mark.clone(), picture: picture.map(&mut number) }
        });
        let marks = marks.collect();
        let stored = Stored { version: VERSION, base, size: self.size, frame: self.frame(), marks };
        (serde_json::to_string(&stored).unwrap_or_default(), pictures)
    }

    /// `None` for a text of a newer app, one that is damaged, or when one of its pictures is missing.
    #[must_use]
    pub fn from_layers(text: &str, pictures: &[Arc<Bitmap>]) -> Option<Self> {
        let stored: Stored = serde_json::from_str(text).ok().filter(|stored: &Stored| stored.version <= VERSION)?;
        let mut work = match stored.base {
            StoredBase::Picture(number) => Self::of_picture(pictures.get(number)?.as_ref().clone()),
            StoredBase::Sheet { ground, order, numbered } => {
                Self { base: Base::Sheet { ground, order, numbered }, ..Self::sheet() }
            }
        };
        if work.is_sheet() {
            work.size = stored.size;
        }
        work.reframe(stored.frame);
        for StoredMark { mut mark, picture: number } in stored.marks {
            if let Kind::Picture { picture, .. } = &mut mark.kind {
                *picture = pictures.get(number?)?.clone();
            }
            work.hand.sheet.add(mark);
        }
        work.hand.sheet.settle();
        Some(work)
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
        self.hand.sheet.cut().unwrap_or_else(|| self.whole())
    }

    /// Keeps another part. One that lies outside changes nothing.
    pub fn reframe(&mut self, frame: Rect) {
        let inside = frame.intersect(self.whole());
        if inside.width() >= 1.0 && inside.height() >= 1.0 {
            self.hand.sheet.set_cut(Some(whole_pixels(inside)));
        }
    }

    /// The same as a step that can be taken back.
    pub fn crop(&mut self, frame: Rect) {
        let inside = frame.intersect(self.whole());
        if inside.width() >= 1.0 && inside.height() >= 1.0 {
            self.hand.sheet.cut_to(Some(whole_pixels(inside)));
        }
    }

    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.frame() != self.whole()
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
        let (ground, frame) = (self.ground_picture(), area_of(self.frame()));
        let picture = ground.crop(frame).unwrap_or(ground);
        let shift = -self.frame().origin().to_vec2();
        let mut hand = self.hand.fresh();
        hand.sheet.add(picture_mark(Arc::new(picture), Point::ZERO));
        for item in self.hand.sheet.items() {
            hand.sheet.add(item.mark.moved(shift));
        }
        hand.sheet.choose([]);
        *self = Self { hand, ..Self::sheet() };
        self.arrange();
    }

    /// Puts one more picture on the sheet. A picture that was drawn on becomes a sheet by it. It lies on the other pictures and
    /// below what is drawn: words that wait for a new picture are seen on it.
    pub fn add_picture(&mut self, picture: Bitmap) {
        self.to_sheet();
        let place = if self.order().way == Way::Free {
            self.frame().origin() + Vec2::new(80.0, 120.0)
        } else {
            // beside everything: what is drawn on another picture would else be taken for its own when they are arranged
            Point::new(self.frame().x1 + 80.0, self.frame().y0)
        };
        self.hand.sheet.begin();
        let pictures = |items: &[Item]| items.iter().rposition(|item| matches!(item.mark.kind, Kind::Picture { .. }));
        let above = pictures(self.hand.sheet.items()).map_or(0, |last| last + 1);
        let id = self.hand.sheet.add(picture_mark(Arc::new(picture), place));
        self.hand.sheet.put_at(id, above);
        self.hand.sheet.choose([]);
        self.arrange();
        self.hand.sheet.end();
    }

    /// Leaves an empty sheet of the same size. A step back brings everything again.
    pub fn clear(&mut self) {
        self.to_sheet();
        self.hand.sheet.clear();
    }

    /// Puts another picture in the place of one: where it stands among the others, its layer and what is drawn on it stay. One of
    /// another shape is as large as its old place lets it be, and nothing is pressed together.
    pub fn replace_picture(&mut self, id: Id, new: Bitmap) {
        let own = Size::new(new.width().into(), new.height().into());
        let new = Arc::new(new);
        self.hand.sheet.begin();
        self.hand.sheet.change(id, |mark| {
            let mut mark = mark.clone();
            if let Kind::Picture { picture, block, .. } = &mut mark.kind {
                let scale = (block.size.width / own.width.max(1.0)).min(block.size.height / own.height.max(1.0));
                block.size = own * scale;
                *picture = new;
            }
            mark
        });
        self.arrange();
        self.hand.sheet.end();
    }

    /// Where a picture of the sheet can be cropped; none for one that stands at an angle.
    #[must_use]
    pub fn crop_room(&self, id: Id) -> Option<Rect> {
        let block = self.hand.sheet.get(id)?.block()?;
        (block.angle.sin().abs() < 1e-6 && block.angle.cos() > 0.0)
            .then(|| Rect::from_center_size(block.middle, block.size))
    }

    /// Keeps only `part` of one picture. What is left stays where it was seen.
    pub fn crop_picture(&mut self, id: Id, part: Rect) {
        let Some(room) = self.crop_room(id) else { return };
        let part = part.intersect(room);
        self.hand.sheet.begin();
        self.hand.sheet.change(id, |mark| {
            let mut mark = mark.clone();
            if let Kind::Picture { picture, block, flipped, tipped, .. } = &mut mark.kind {
                let (across, down) =
                    (f64::from(picture.width()) / room.width(), f64::from(picture.height()) / room.height());
                // a picture that was turned over shows its right side on the left
                let left = if *flipped { room.x1 - part.x1 } else { part.x0 - room.x0 };
                let top = if *tipped { room.y1 - part.y1 } else { part.y0 - room.y0 };
                let seen =
                    Rect::from_origin_size((left * across, top * down), (part.width() * across, part.height() * down));
                if let Some(rest) = picture.crop(area_of(seen)) {
                    *picture = Arc::new(rest);
                    *block = Block { middle: part.center(), size: part.size(), ..*block };
                }
            }
            mark
        });
        self.arrange();
        self.hand.sheet.end();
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

    /// How large an empty sheet is, or one on which everything stands freely; it grows by itself when something needs more.
    pub fn set_room(&mut self, room: Size) {
        let order = self.order();
        self.set_order(Order { room, ..order });
    }

    /// Whether something was hidden that can still be uncovered in a file with layers.
    #[must_use]
    pub fn hides(&self) -> bool {
        self.hand.sheet.items().iter().any(|item| matches!(item.mark.kind, Kind::Hide { .. }))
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
        self.hand.sheet.uncut();
    }

    /// One step back.
    pub fn undo(&mut self) {
        self.hand.sheet.undo();
        self.follow_pictures();
    }

    /// One step forward.
    pub fn redo(&mut self) {
        self.hand.sheet.redo();
        self.follow_pictures();
    }

    /// Makes the sheet as large as its pictures need where they stand, without moving any.
    pub fn follow_pictures(&mut self) {
        let Base::Sheet { order, .. } = self.base else { return };
        let least = match order.way {
            Way::Free => order.room,
            way if way.grows() => Size::ZERO,
            _ => SHEET,
        };
        let size = sheet_of(self.hand.sheet.items(), least);
        if size != self.size && self.pictures() > 0 {
            self.size = size;
            self.hand.sheet.uncut();
        }
    }

    /// Turns what is chosen, clockwise in radians. The pictures of a sheet make room for one that lies on its side.
    pub fn turn_chosen(&mut self, by: f64) {
        self.hand.sheet.begin();
        self.hand.sheet.change_chosen(|mark| match mark.block() {
            Some(block) => mark.clone().with_block(Block { angle: block.angle + by, ..block }),
            None => mark.clone(),
        });
        self.arrange();
        self.hand.sheet.end();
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
            self.settle();
            return;
        }
        // a press only chooses it, and a hand is never quite still: it stays where the chosen way puts it
        let mut stand = self.hand.sheet.items().to_vec();
        arrange(&mut stand, *order);
        let place = stand.iter().find(|item| item.id == id).map(|item| item.mark.bounds());
        let near = |a: f64, b: f64| (a - b).abs() < TREMBLE;
        if place.is_some_and(|place| {
            near(place.x0, bounds.x0)
                && near(place.y0, bounds.y0)
                && near(place.x1, bounds.x1)
                && near(place.y1, bounds.y1)
        }) {
            self.settle();
            return;
        }
        if let Some(other) = picture_under(self.hand.sheet.items(), bounds.center(), id) {
            // from where all stood before the drag: over the other picture nobody could tell any more what was drawn on which
            let before = self.hand.sheet.before_the_last_step().map(<[Item]>::to_vec);
            self.hand.sheet.amend(|items| {
                if let Some(before) = before.filter(|before| before.len() == items.len()) {
                    *items = before;
                }
                if let Some(this) = items.iter().position(|item| item.id == id) {
                    items.swap(this, other);
                }
            });
        } else {
            order.way = Way::Free;
        }
        self.settle();
    }

    /// Arranges the pictures as the end of a drag.
    fn settle(&mut self) {
        let Base::Sheet { order, .. } = self.base else { return };
        self.size = self.hand.sheet.amend(|items| arrange(items, order));
        self.hand.sheet.uncut();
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

    /// The same where nothing was done to it: it need not be made, and nobody has to keep another copy of it.
    #[must_use]
    pub fn plain_ground(&self) -> Option<&Bitmap> {
        match &self.base {
            Base::Picture { shot, pointer, .. } if !*pointer || shot.pointer.is_none() => Some(&shot.picture),
            Base::Picture { .. } | Base::Sheet { .. } => None,
        }
    }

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
        let words = 26.0;
        let size = sign_size(words);
        let style = Style { colour: Colour::of(INK.pen_red), words, ..Style::default() };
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
        area_of(self.frame())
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
    use super::super::mark::ShapeLook;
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

    /// A box around a place, as the simplest thing that is drawn.
    fn boxed(middle: Point) -> Mark {
        let block = block_between(middle - Vec2::new(10.0, 10.0), middle + Vec2::new(10.0, 10.0));
        Mark::new(Kind::Shape { look: ShapeLook::Box, block }, Style::default())
    }

    #[test]
    fn a_drawing_comes_back_from_its_file_as_it_was() {
        let mut work = Work::sheet();
        work.add_picture(picture(500, 400));
        let mut mark = boxed(Point::new(60.0, 60.0));
        mark.style.inside = Some(Colour([1, 2, 3]));
        mark.style.typeface.family = Some(super::super::mark::family_named("Some Sans"));
        work.hand.sheet.add(mark);
        let (text, pictures) = work.to_layers();
        let back = Work::from_layers(&text, &pictures).unwrap();
        let marks = |work: &Work| work.hand.sheet.items().iter().map(|item| item.mark.clone()).collect::<Vec<_>>();
        assert_eq!((marks(&back), back.frame(), back.is_sheet()), (marks(&work), work.frame(), true));
        assert!(
            !back.hand.sheet.can_undo() && back.hand.sheet.chosen().is_empty(),
            "opening is nothing to go back from"
        );
        assert!(Work::from_layers(&text, &[]).is_none(), "a picture is missing");
        assert!(Work::from_layers(&text.replace("\"version\":1", "\"version\":99"), &pictures).is_none());
    }

    #[test]
    fn a_picture_with_marks_comes_back_with_the_part_that_was_kept() {
        let mut work = Work::of_picture(picture(300, 200));
        work.reframe(Rect::new(10.0, 20.0, 110.0, 70.0));
        work.hand.sheet.add(boxed(Point::new(50.0, 50.0)));
        let (text, pictures) = work.to_layers();
        let back = Work::from_layers(&text, &pictures).unwrap();
        assert_eq!((back.frame(), back.whole(), back.is_sheet()), (work.frame(), work.whole(), false));
        assert_eq!(back.hand.sheet.items().len(), 1);
    }

    #[test]
    fn a_picture_that_takes_the_place_of_another_lies_below_what_is_drawn() {
        let mut work = Work::sheet();
        work.add_picture(picture(500, 400));
        work.add_picture(picture(500, 400));
        let old: Vec<Id> = work.hand.sheet.items().iter().map(|item| item.id).collect();
        let middle = work.hand.sheet.items()[0].mark.bounds().center();
        let drawn = work.hand.sheet.add(boxed(middle));
        work.hand.sheet.choose(old);
        work.hand.sheet.remove_chosen();
        work.add_picture(picture(500, 400));
        work.add_picture(picture(500, 400));
        assert_eq!(work.hand.sheet.items().last().map(|item| item.id), Some(drawn));
        assert_eq!(work.pictures(), 2);
        work.hand.sheet.undo();
        assert_eq!(work.pictures(), 1, "adding a picture is one step");
    }

    #[test]
    fn a_replaced_picture_keeps_its_place_and_its_notes() {
        let mut work = Work::sheet();
        work.add_picture(picture(500, 400));
        work.add_picture(picture(500, 400));
        let ids: Vec<Id> = work.hand.sheet.items().iter().map(|item| item.id).collect();
        let note = work.hand.sheet.add(boxed(work.hand.sheet.get(ids[0]).unwrap().bounds().center()));
        work.replace_picture(ids[0], picture(100, 200));
        let now: Vec<Id> = work.hand.sheet.items().iter().map(|item| item.id).collect();
        assert_eq!(now, [ids[0], ids[1], note]);
        let first = work.hand.sheet.get(ids[0]).unwrap();
        let bounds = first.bounds();
        assert!((bounds.width() * 2.0 - bounds.height()).abs() < 1e-6, "not pressed together: {bounds:?}");
        assert!(bounds.contains(work.hand.sheet.get(note).unwrap().bounds().center()));
        work.hand.sheet.undo();
        assert!((work.hand.sheet.get(ids[0]).unwrap().bounds().width() - 500.0).abs() < 1e-6, "it is one step");
    }

    #[test]
    fn everything_can_be_cleared_and_brought_back() {
        let mut work = Work::of_picture(picture(300, 200));
        work.hand.sheet.add(boxed(Point::new(50.0, 50.0)));
        work.clear();
        assert!(work.is_sheet() && work.hand.sheet.items().is_empty());
        work.hand.sheet.undo();
        assert_eq!((work.pictures(), work.hand.sheet.items().len()), (1, 2));
    }

    #[test]
    fn what_is_drawn_stays_on_its_picture_when_another_comes() {
        let mut work = Work::sheet();
        work.add_picture(picture(500, 400));
        let first = work.hand.sheet.items()[0].id;
        let drawn = work.hand.sheet.add(boxed(work.hand.sheet.get(first).unwrap().bounds().center()));
        work.add_picture(picture(500, 400));
        let bounds = |id| work.hand.sheet.get(id).unwrap().bounds();
        assert!(bounds(first).contains(bounds(drawn).center()));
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
    fn a_picture_on_its_side_has_room_and_keeps_what_is_hidden_on_it() {
        let mut work = Work::of_picture(picture(300, 200));
        work.add_picture(picture(300, 200));
        work.set_order(Order { way: Way::Row, ..Order::default() });
        let first = work.hand.sheet.items()[0].id;
        let hidden = work.hand.sheet.get(first).unwrap().bounds().center() + Vec2::new(100.0, 0.0);
        let block = Block { middle: hidden, size: Size::new(40.0, 20.0), angle: 0.0 };
        let kind = Kind::Hide { look: crate::drawing::mark::HideLook::Black, block };
        let note = work.hand.sheet.add(Mark::new(kind, Style::default()));
        work.hand.sheet.choose([first]);
        work.turn_chosen(std::f64::consts::FRAC_PI_2);
        let (whole, turned) = (work.whole(), work.hand.sheet.get(first).unwrap().bounds());
        assert!((turned.width() - 200.0).abs() < 1e-6 && (turned.height() - 300.0).abs() < 1e-6, "{turned:?}");
        assert!(whole.contains(turned.origin()) && whole.y1 > turned.y1 && whole.x1 > turned.x1, "{whole:?}");
        let middle = turned.center() + Vec2::new(0.0, 100.0);
        assert!((work.hand.sheet.get(note).unwrap().bounds().center() - middle).hypot() < 1e-6);
        work.undo();
        let level = work.whole();
        assert!((level.height() - whole.height() + 100.0).abs() < 1e-6, "the sheet goes back as well: {level:?}");
        work.redo();
        assert_eq!(work.whole(), whole);
        // and it stays so when the pictures are arranged once more
        work.set_order(Order { way: Way::Grid, ..Order::default() });
        let after = work.hand.sheet.get(first).unwrap().bounds();
        assert!(after.height() > after.width() && after.contains(work.hand.sheet.get(note).unwrap().bounds().center()));
    }

    #[test]
    fn one_picture_of_a_sheet_is_cropped_alone() {
        let mut work = Work::of_picture(picture(300, 200));
        work.add_picture(picture(100, 200));
        work.set_order(Order { way: Way::Free, ..Order::default() });
        let id = work.hand.sheet.items()[0].id;
        let room = work.crop_room(id).unwrap();
        let sizes = |work: &Work| -> Vec<(u32, u32)> {
            let size = |item: &Item| match &item.mark.kind {
                Kind::Picture { picture, .. } => (picture.width(), picture.height()),
                _ => (0, 0),
            };
            work.hand.sheet.items().iter().map(size).collect()
        };
        let before = sizes(&work);
        work.crop_picture(id, Rect::new(room.x0, room.y0, room.center().x, room.y1));
        let after = sizes(&work);
        assert_eq!((after[0].0 * 2, after[0].1, after[1]), (before[0].0, before[0].1, before[1]));
        work.undo();
        assert_eq!(sizes(&work), before);
    }

    #[test]
    fn a_crop_is_taken_back_and_done_again() {
        let mut work = Work::of_picture(picture(300, 200));
        let part = Rect::new(10.0, 20.0, 110.0, 70.0);
        work.crop(part);
        assert!(work.frame() == part && work.hand.sheet.can_undo());
        work.undo();
        assert!(!work.is_cut());
        work.redo();
        assert_eq!(work.frame(), part);
        // the part that was taken from the screen is put right without a step
        let mut work = Work::of_picture(picture(300, 200));
        work.reframe(part);
        assert!(work.frame() == part && !work.hand.sheet.can_undo());
    }

    #[test]
    fn two_pictures_that_changed_places_go_back_in_one_step() {
        let mut work = Work::of_picture(picture(300, 200));
        work.add_picture(picture(100, 200));
        work.set_order(Order { way: Way::Row, ..Order::default() });
        let before = work.hand.sheet.items().to_vec();
        let [first, second] = [0, 1].map(|at| before[at].id);
        let there = before[1].mark.bounds().center() - before[0].mark.bounds().center();
        work.hand.sheet.change(first, |mark| mark.moved(there));
        work.dropped(first);
        assert_eq!(work.hand.sheet.items()[0].id, second, "they changed places");
        work.undo();
        assert_eq!(work.hand.sheet.items(), before);
    }

    #[test]
    fn a_picture_that_is_only_pressed_leaves_the_sheet_as_it_is() {
        let mut work = Work::of_picture(picture(300, 200));
        work.add_picture(picture(300, 200));
        work.set_order(Order { way: Way::Row, ..Order::default() });
        let (id, whole) = (work.hand.sheet.items()[0].id, work.whole());
        work.dropped(id);
        work.hand.sheet.change(id, |mark| mark.moved(Vec2::new(3.0, -2.0)));
        work.dropped(id);
        assert_eq!((work.order().way, work.whole()), (Way::Row, whole));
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
