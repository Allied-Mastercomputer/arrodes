//! A screenshot with marks on it. Every change is a [`Command`], so it can be undone and done again.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::area::Area;
use crate::bitmap::Bitmap;
use crate::paint::{Bgra, Picture};
use crate::port::{Letters, Shot};

/// The colours of marks. They end up in the picture, so they are the same in every theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ink {
    #[default]
    Red,
    Amber,
    Green,
    Blue,
    Black,
}

impl Ink {
    pub const ALL: [Self; 5] = [Self::Red, Self::Amber, Self::Green, Self::Blue, Self::Black];

    /// Red, green, blue as one number, the way the interface writes colours.
    #[must_use]
    pub const fn rgb(self) -> u32 {
        match self {
            Self::Red => 0x00e5_252a,
            Self::Amber => 0x00f5_a300,
            Self::Green => 0x0012_924f,
            Self::Blue => 0x0017_69e0,
            Self::Black => 0x0015_191c,
        }
    }

    fn bgra(self) -> Bgra {
        let [_, r, g, b] = self.rgb().to_be_bytes();
        [b, g, r, 255]
    }
}

/// How bold lines are and how large text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    Small,
    #[default]
    Medium,
    Large,
}

impl Weight {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    #[must_use]
    pub const fn line(self) -> f32 {
        match self {
            Self::Small => 2.0,
            Self::Medium => 4.0,
            Self::Large => 6.0,
        }
    }

    #[must_use]
    pub const fn text(self) -> i32 {
        match self {
            Self::Small => 18,
            Self::Medium => 24,
            Self::Large => 32,
        }
    }
}

/// A place in the shot, in its pixels.
pub type Place = (f32, f32);

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Line,
    Arrow,
    Frame,
    Blur,
    Text(String),
}

/// One mark. A text starts at `from` and does not use `to`.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub from: Place,
    pub to: Place,
    pub ink: Ink,
    pub weight: Weight,
}

impl Mark {
    /// The straight lines a line, arrow or frame is made of.
    #[must_use]
    pub fn strokes(&self) -> Vec<(Place, Place)> {
        let (a, b) = (self.from, self.to);
        match self.shape {
            Shape::Line => vec![(a, b)],
            Shape::Arrow => {
                let angle = (b.1 - a.1).atan2(b.0 - a.0);
                let length = 14.0 + self.weight.line() * 3.0;
                let wing = |turn: f32| {
                    let (sin, cos) = (angle + turn).sin_cos();
                    (b.0 - length * cos, b.1 - length * sin)
                };
                vec![(a, b), (wing(0.5), b), (wing(-0.5), b)]
            }
            Shape::Frame => {
                let (c, d) = ((b.0, a.1), (a.0, b.1));
                vec![(a, c), (c, b), (b, d), (d, a)]
            }
            Shape::Blur | Shape::Text(_) => Vec::new(),
        }
    }

    /// The rectangle between both ends.
    #[must_use]
    pub fn area(&self) -> Area {
        #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of i32")]
        let whole = |p: Place| (p.0.round() as i32, p.1.round() as i32);
        Area::between(whole(self.from), whole(self.to))
    }

    /// The mark at another place.
    #[must_use]
    pub fn moved(&self, (x, y): Place) -> Self {
        let by = |place: Place| (place.0 + x, place.1 + y);
        Self { from: by(self.from), to: by(self.to), ..self.clone() }
    }

    /// The room it takes. That of a text is guessed: how wide it is only shows when it is drawn.
    #[must_use]
    pub fn bounds(&self) -> Area {
        let Shape::Text(text) = &self.shape else { return self.area() };
        let (size, letters) = (self.weight.text(), i32::try_from(text.chars().count()).unwrap_or(i32::MAX));
        #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of i32")]
        let (left, top) = (self.from.0.round() as i32, self.from.1.round() as i32);
        let width = letters.saturating_mul(size).saturating_mul(3) / 5;
        Area::between((left, top), (left.saturating_add(width), top + size * 4 / 3))
    }

    /// Whether a press at `at` is meant for it: on its lines, or on the text or the hidden part itself.
    #[must_use]
    pub fn is_at(&self, at: Place, reach: f32) -> bool {
        if matches!(self.shape, Shape::Blur | Shape::Text(_)) {
            #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of i32")]
            let point = Area { left: at.0 as i32, top: at.1 as i32, width: 1, height: 1 };
            return point.within(self.bounds()).is_some();
        }
        self.strokes().into_iter().any(|line| away_from(at, line) <= reach + self.weight.line() / 2.0)
    }

    fn draw(&self, picture: &mut Picture<'_>, letters: &dyn Letters) {
        for (from, to) in self.strokes() {
            picture.line(from, to, self.weight.line(), self.ink.bgra());
        }
        if let Shape::Text(text) = &self.shape {
            if let Some(shape) = letters.draw(text, self.weight.text()) {
                #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is inside the range of i32")]
                let (left, top) = (self.from.0.round() as i32, self.from.1.round() as i32);
                picture.stamp(left, top, shape.width, &shape.cover, self.ink.bgra());
            }
        }
    }
}

/// How far a place is from a straight line between two others.
fn away_from(at: Place, (from, to): (Place, Place)) -> f32 {
    let (x, y) = (to.0 - from.0, to.1 - from.1);
    let length = x * x + y * y;
    let along = if length > 0.0 { ((at.0 - from.0) * x + (at.1 - from.1) * y) / length } else { 0.0 };
    let along = along.clamp(0.0, 1.0);
    (at.0 - from.0 - along * x).hypot(at.1 - from.1 - along * y)
}

/// One change to a document.
#[derive(Debug, Clone, PartialEq)]
enum Command {
    Add(Mark),
    Change { index: usize, before: Mark, after: Mark },
    Remove { index: usize, mark: Mark },
    Frame { before: Area, after: Area },
    Pointer,
}

/// A shot, the part of it that is wanted, and the marks on it.
#[derive(Debug, Clone)]
pub struct Document {
    shot: Arc<Shot>,
    /// The wanted part, in the shot's own pixels.
    frame: Area,
    marks: Vec<Mark>,
    pointer: bool,
    taken: bool,
    done: Vec<Command>,
    undone: Vec<Command>,
}

impl Document {
    /// `frame` is in desktop pixels. `None` when it does not touch the shot.
    #[must_use]
    pub fn new(shot: Arc<Shot>, frame: Area, pointer: bool) -> Option<Self> {
        let local = Area { left: frame.left - shot.area.left, top: frame.top - shot.area.top, ..frame };
        let frame = local.within(shot.picture.bounds())?;
        Some(Self { shot, frame, marks: Vec::new(), pointer, taken: true, done: Vec::new(), undone: Vec::new() })
    }

    /// A picture opened from a file, whole.
    #[must_use]
    pub fn of_picture(picture: Bitmap) -> Self {
        let frame = picture.bounds();
        let shot = Arc::new(Shot { area: frame, picture, pointer: None });
        Self { shot, frame, marks: Vec::new(), pointer: false, taken: false, done: Vec::new(), undone: Vec::new() }
    }

    #[must_use]
    pub fn shot(&self) -> &Arc<Shot> {
        &self.shot
    }

    /// Whether it was taken from the desktop, and not read from a file or put together.
    #[must_use]
    pub fn is_taken(&self) -> bool {
        self.taken
    }

    #[must_use]
    pub fn frame(&self) -> Area {
        self.frame
    }

    #[must_use]
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    #[must_use]
    pub fn shows_pointer(&self) -> bool {
        self.pointer
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn add(&mut self, mark: Mark) {
        self.run(Command::Add(mark));
    }

    /// Puts another mark in the place of one.
    pub fn change(&mut self, index: usize, after: Mark) {
        if let Some(before) = self.marks.get(index).filter(|before| **before != after).cloned() {
            self.run(Command::Change { index, before, after });
        }
    }

    pub fn remove(&mut self, index: usize) {
        if let Some(mark) = self.marks.get(index).cloned() {
            self.run(Command::Remove { index, mark });
        }
    }

    /// Changes the wanted part. A frame outside the shot changes nothing.
    pub fn reframe(&mut self, frame: Area) {
        if let Some(after) = frame.within(self.shot.picture.bounds()).filter(|after| *after != self.frame) {
            self.run(Command::Frame { before: self.frame, after });
        }
    }

    pub fn toggle_pointer(&mut self) {
        self.run(Command::Pointer);
    }

    fn run(&mut self, command: Command) {
        self.apply(&command);
        self.done.push(command);
        self.undone.clear();
    }

    fn apply(&mut self, command: &Command) {
        match command {
            Command::Add(mark) => self.marks.push(mark.clone()),
            Command::Change { index, after, .. } => self.marks[*index] = after.clone(),
            Command::Remove { index, .. } => drop(self.marks.remove(*index)),
            Command::Frame { after, .. } => self.frame = *after,
            Command::Pointer => self.pointer = !self.pointer,
        }
    }

    pub fn undo(&mut self) {
        let Some(command) = self.done.pop() else { return };
        match &command {
            Command::Add(_) => drop(self.marks.pop()),
            Command::Change { index, before, .. } => self.marks[*index] = before.clone(),
            Command::Remove { index, mark } => self.marks.insert(*index, mark.clone()),
            Command::Frame { before, .. } => self.frame = *before,
            Command::Pointer => self.pointer = !self.pointer,
        }
        self.undone.push(command);
    }

    pub fn redo(&mut self) {
        let Some(command) = self.undone.pop() else { return };
        self.apply(&command);
        self.done.push(command);
    }

    /// The finished picture: what is copied and saved.
    #[must_use]
    pub fn render(&self, letters: &dyn Letters) -> Bitmap {
        let mut picture = self.shot.picture.clone();
        if let (true, Some((patch, (left, top)))) = (self.pointer, &self.shot.pointer) {
            picture.put(patch, *left, *top);
        }
        for mark in &self.marks {
            if mark.shape == Shape::Blur {
                picture.pixelate(mark.area(), BLUR_BLOCK);
            } else {
                mark.draw(&mut picture.picture(), letters);
            }
        }
        picture.crop(self.frame).unwrap_or(picture)
    }
}

/// The typeface of text marks, on the screen and in the saved picture alike.
pub const LETTERS: &str = "Segoe UI";

/// The side of the blocks that hide something, in pixels.
pub const BLUR_BLOCK: u32 = 12;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::Lettering;

    struct NoLetters;

    impl Letters for NoLetters {
        fn draw(&self, _: &str, _: i32) -> Option<Lettering> {
            None
        }
    }

    const WHITE: [u8; 4] = [255; 4];

    fn document() -> Document {
        let area = Area { left: -100, top: 50, width: 40, height: 30 };
        let pointer = Some((Bitmap::filled(2, 2, [0, 0, 0, 255]), (20, 20)));
        let shot = Shot { area, picture: Bitmap::filled(40, 30, WHITE), pointer };
        Document::new(Arc::new(shot), Area { left: -90, top: 60, width: 20, height: 15 }, true).unwrap()
    }

    fn line() -> Mark {
        Mark { shape: Shape::Line, from: (10.0, 12.0), to: (30.0, 12.0), ink: Ink::Red, weight: Weight::Medium }
    }

    #[test]
    fn the_result_is_the_frame_with_its_marks() {
        let mut document = document();
        document.add(line());
        let picture = document.render(&NoLetters);
        assert_eq!((picture.width(), picture.height()), (20, 15));
        assert_eq!(picture.crop(Area { left: 10, top: 2, width: 1, height: 1 }).unwrap().bgra(), Ink::Red.bgra());
    }

    #[test]
    fn undo_and_redo_go_back_and_forth_over_every_kind_of_change() {
        let mut document = document();
        let before = document.render(&NoLetters);
        document.add(line());
        document.toggle_pointer();
        document.reframe(Area { left: 0, top: 0, width: 10, height: 10 });
        let after = document.render(&NoLetters);
        for _ in 0..3 {
            document.undo();
        }
        assert_eq!(document.render(&NoLetters), before);
        assert!(!document.can_undo());
        for _ in 0..3 {
            document.redo();
        }
        assert_eq!(document.render(&NoLetters), after);
    }

    #[test]
    fn a_new_change_ends_what_could_be_redone() {
        let mut document = document();
        document.add(line());
        document.undo();
        document.toggle_pointer();
        assert!(!document.can_redo());
    }

    #[test]
    fn an_arrow_has_two_wings_at_its_end() {
        let strokes = Mark { shape: Shape::Arrow, ..line() }.strokes();
        assert_eq!(strokes.len(), 3);
        assert!(strokes[1..].iter().all(|(wing, tip)| *tip == (30.0, 12.0) && wing.0 < 30.0));
    }

    #[test]
    fn every_weight_is_heavier_than_the_one_before() {
        let [small, medium, large] = Weight::ALL;
        assert!(small.line() < medium.line() && medium.line() < large.line());
        assert!(small.text() < medium.text() && medium.text() < large.text());
    }
}
