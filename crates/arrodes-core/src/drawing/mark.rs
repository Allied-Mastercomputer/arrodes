//! Everything that can be put on a picture.

use std::sync::{Arc, Mutex, PoisonError};

use am_tokens::window::{Rgba, INK};
use kurbo::{Point, Rect, Size, Vec2};
use serde::{Deserialize, Serialize};

use crate::bitmap::Bitmap;
use crate::reshape::Block;

/// Red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colour(pub [u8; 3]);

impl Colour {
    /// A colour of the design, for what is drawn into a picture.
    #[must_use]
    pub const fn of(token: Rgba) -> Self {
        Self([token.r, token.g, token.b])
    }

    /// Whether dark words are easier to read on it than light ones.
    #[must_use]
    pub fn is_light(self) -> bool {
        let [r, g, b] = self.0.map(u32::from);
        // how bright the eye takes each of them to be
        (299 * r + 587 * g + 114 * b) / 1000 > 150
    }
}

/// The widths of lines that are offered, in pixels of the picture. Any other can be typed, between the two of `LINE_ROOM`.
pub const LINES: [f64; 6] = [2.0, 4.0, 7.0, 11.0, 16.0, 24.0];
pub const LINE_ROOM: (f64, f64) = (1.0, 100.0);
/// The heights of words that are offered, and between which others can be typed.
pub const WORDS: [f64; 12] = [10.0, 12.0, 14.0, 18.0, 22.0, 26.0, 32.0, 38.0, 48.0, 64.0, 96.0, 144.0];
pub const WORDS_ROOM: (f64, f64) = (6.0, 400.0);
/// How large the blocks are that hide something. Smaller ones could be read.
pub const GRAIN_ROOM: (f64, f64) = (8.0, 60.0);

/// How the lines of a text stand among each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Left,
    Middle,
    Right,
}

/// With what words are written. `None` is the typeface of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Typeface {
    pub family: Option<&'static str>,
    pub bold: bool,
    pub italic: bool,
}

/// The same as it comes from a file, whose text does not live as long as the app.
#[derive(Deserialize)]
struct StoredTypeface {
    #[serde(default)]
    family: Option<String>,
    bold: bool,
    italic: bool,
}

impl<'de> Deserialize<'de> for Typeface {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let StoredTypeface { family, bold, italic } = StoredTypeface::deserialize(from)?;
        Ok(Self { family: family.map(|name| family_named(&name)), bold, italic })
    }
}

impl Default for Typeface {
    fn default() -> Self {
        Self { family: None, bold: true, italic: false }
    }
}

/// The name of a typeface for as long as the app runs. There are only as many as somebody chooses, so each is kept once.
#[must_use]
pub fn family_named(name: &str) -> &'static str {
    static KNOWN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(there) = known.iter().find(|there| **there == name) {
        return there;
    }
    let kept: &'static str = Box::leak(name.to_owned().into_boxed_str());
    known.push(kept);
    kept
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ShapeLook {
    Box,
    #[default]
    Rounded,
    Filled,
    Ellipse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArrowLook {
    #[default]
    Plain,
    Bold,
    Curved,
    TwoHeads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextLook {
    #[default]
    Plain,
    Outlined,
    Ground,
    Rounded,
}

/// What a round sign shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sign {
    Number(u32),
    Letter(u32),
    Bubble(String),
    Emoji(String),
}

impl Sign {
    /// 1 is A, 26 is Z, 27 is AA, as in a table.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Number(n) => n.to_string(),
            Self::Letter(n) => {
                let (mut left, mut letters) = (*n, Vec::new());
                while left > 0 {
                    left -= 1;
                    letters.push(char::from(b'A' + u8::try_from(left % 26).unwrap_or_default()));
                    left /= 26;
                }
                letters.iter().rev().collect()
            }
            Self::Bubble(text) | Self::Emoji(text) => text.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HideLook {
    #[default]
    Blur,
    Blocks,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum StressLook {
    #[default]
    DimRest,
    DimRound,
    Magnifier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PictureLook {
    #[default]
    Plain,
    Framed,
    Shadow,
}

/// What a mark is, with its place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Shape {
        look: ShapeLook,
        block: Block,
    },
    Line {
        from: Point,
        to: Point,
    },
    /// `bend`: a place the arrow goes through in its middle.
    Arrow {
        look: ArrowLook,
        from: Point,
        to: Point,
        bend: Option<Point>,
    },
    Pen {
        highlighter: bool,
        points: Vec<Point>,
    },
    /// The block follows the words: it is as large as they are.
    Text {
        look: TextLook,
        text: String,
        block: Block,
    },
    Sign {
        sign: Sign,
        block: Block,
    },
    Hide {
        look: HideLook,
        block: Block,
    },
    Stress {
        look: StressLook,
        block: Block,
    },
    Picture {
        look: PictureLook,
        /// Kept in a file of its own beside the others.
        #[serde(skip, default = "no_picture")]
        picture: Arc<Bitmap>,
        block: Block,
        flipped: bool,
        tipped: bool,
    },
}

fn no_picture() -> Arc<Bitmap> {
    Arc::new(Bitmap::filled(1, 1, [0; 4]))
}

/// How a mark looks, whatever it is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub colour: Colour,
    /// The width of its lines, in pixels of the picture.
    pub line: f64,
    /// The height of its words, in pixels of the picture.
    pub words: f64,
    /// From 0, not seen, to 1.
    pub opacity: f64,
    pub shadow: bool,
    pub dashed: bool,
    /// What a shape is filled with; `None` lets what is below be seen.
    pub inside: Option<Colour>,
    /// How round the corners of a rounded shape are.
    pub corners: f64,
    pub typeface: Typeface,
    pub align: Align,
    /// How large the blocks are that hide something, also below the soft look.
    pub grain: f64,
    /// How dark everything around a stressed place becomes, from 0 to 1.
    pub dark: f64,
}

impl Default for Style {
    fn default() -> Self {
        let colour = Colour::of(INK.pen_red);
        Self {
            colour,
            line: LINES[1],
            words: WORDS[5],
            opacity: 1.0,
            shadow: false,
            dashed: false,
            inside: None,
            corners: 10.0,
            typeface: Typeface::default(),
            align: Align::default(),
            grain: 12.0,
            dark: INK.dim_strength.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub kind: Kind,
    pub style: Style,
    /// Neither seen nor in what is copied and saved.
    pub hidden: bool,
    /// Seen, and not taken by the mouse.
    pub fast: bool,
}

/// What is done to several marks as if they were one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Whole {
    /// Around a point, clockwise in radians.
    Turned { middle: Point, angle: f64 },
    /// Larger or smaller, while one point stays.
    Scaled { fixed: Point, factor: f64 },
}

impl Whole {
    fn place(&self, at: Point) -> Point {
        match *self {
            Self::Turned { middle, angle } => {
                let ((sin, cos), way) = (angle.sin_cos(), at - middle);
                middle + Vec2::new(way.x * cos - way.y * sin, way.x * sin + way.y * cos)
            }
            Self::Scaled { fixed, factor } => fixed + (at - fixed) * factor,
        }
    }

    const fn angle(&self) -> f64 {
        match *self {
            Self::Turned { angle, .. } => angle,
            Self::Scaled { .. } => 0.0,
        }
    }

    /// How much larger everything gets.
    #[must_use]
    pub const fn factor(&self) -> f64 {
        match *self {
            Self::Turned { .. } => 1.0,
            Self::Scaled { factor, .. } => factor,
        }
    }
}

/// The block between two places, whichever way it was drawn.
#[must_use]
pub fn block_between(a: Point, b: Point) -> Block {
    let rect = Rect::from_points(a, b);
    Block { middle: rect.center(), size: rect.size(), angle: 0.0 }
}

impl Mark {
    #[must_use]
    pub fn new(kind: Kind, style: Style) -> Self {
        Self { kind, style, hidden: false, fast: false }
    }

    /// The rectangle of a mark that has one. Lines and strokes of the pen have ends and points instead.
    #[must_use]
    pub fn block(&self) -> Option<Block> {
        match &self.kind {
            Kind::Shape { block, .. }
            | Kind::Text { block, .. }
            | Kind::Sign { block, .. }
            | Kind::Hide { block, .. }
            | Kind::Stress { block, .. }
            | Kind::Picture { block, .. } => Some(*block),
            Kind::Line { .. } | Kind::Arrow { .. } | Kind::Pen { .. } => None,
        }
    }

    /// The mark with another rectangle. One without a rectangle stays as it is.
    #[must_use]
    pub fn with_block(mut self, new: Block) -> Self {
        match &mut self.kind {
            Kind::Shape { block, .. }
            | Kind::Text { block, .. }
            | Kind::Sign { block, .. }
            | Kind::Hide { block, .. }
            | Kind::Stress { block, .. }
            | Kind::Picture { block, .. } => *block = new,
            Kind::Line { .. } | Kind::Arrow { .. } | Kind::Pen { .. } => {}
        }
        self
    }

    /// Whether it can stand at an angle. What hides or stresses something always stands straight.
    #[must_use]
    pub fn can_turn(&self) -> bool {
        matches!(self.kind, Kind::Shape { .. } | Kind::Text { .. } | Kind::Sign { .. } | Kind::Picture { .. })
    }

    /// The mark when everything around it is turned or made larger with it, apart from how large its words are. What always stands
    /// straight, and a number, only goes along.
    #[must_use]
    pub fn along(&self, whole: &Whole) -> Self {
        let mut mark = self.clone();
        let place = |at: Point| whole.place(at);
        match &mut mark.kind {
            Kind::Line { from, to } => (*from, *to) = (place(*from), place(*to)),
            Kind::Arrow { from, to, bend, .. } => {
                (*from, *to) = (place(*from), place(*to));
                *bend = bend.map(place);
            }
            Kind::Pen { points, .. } => points.iter_mut().for_each(|point| *point = place(*point)),
            _ => {
                let counts = matches!(&self.kind, Kind::Sign { sign: Sign::Number(_) | Sign::Letter(_), .. });
                if let Some(block) = self.block() {
                    let angle = if self.can_turn() && !counts { block.angle + whole.angle() } else { block.angle };
                    return mark.with_block(Block {
                        middle: place(block.middle),
                        size: block.size * whole.factor(),
                        angle,
                    });
                }
            }
        }
        mark
    }

    /// The mark at another place.
    #[must_use]
    pub fn moved(&self, way: Vec2) -> Self {
        let mut mark = self.clone();
        match &mut mark.kind {
            Kind::Line { from, to } => (*from, *to) = (*from + way, *to + way),
            Kind::Arrow { from, to, bend, .. } => {
                (*from, *to) = (*from + way, *to + way);
                *bend = bend.map(|bend| bend + way);
            }
            Kind::Pen { points, .. } => points.iter_mut().for_each(|point| *point += way),
            _ => {
                if let Some(block) = self.block() {
                    return mark.with_block(Block { middle: block.middle + way, ..block });
                }
            }
        }
        mark
    }

    /// The upright rectangle around it, without the width of its lines.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        let around = |points: &[Point]| {
            let Some((first, rest)) = points.split_first() else { return Rect::ZERO };
            rest.iter().fold(Rect::from_points(*first, *first), |rect, point| rect.union_pt(*point))
        };
        match &self.kind {
            Kind::Line { from, to } => around(&[*from, *to]),
            Kind::Arrow { from, to, bend, .. } => around(&[*from, *to, bend.unwrap_or(*to)]),
            Kind::Pen { points, .. } => around(points),
            _ => self.block().map_or(Rect::ZERO, |block| around(&corners(&block))),
        }
    }
}

/// From the upper left one, clockwise.
#[must_use]
pub fn corners(block: &Block) -> [Point; 4] {
    use crate::reshape::Side;
    [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(across, down)| block.handle(Side { across, down }))
}

/// The block around words of this size whose upper left corner stands at `place`.
#[must_use]
pub fn block_at(place: Point, size: Size) -> Block {
    Block { middle: place + size.to_vec2() / 2.0, size, angle: 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_count_like_the_columns_of_a_table() {
        let letters = [1, 26, 27, 52, 703].map(|n| Sign::Letter(n).text());
        assert_eq!(letters, ["A", "Z", "AA", "AZ", "AAA"]);
        assert_eq!(Sign::Number(12).text(), "12");
    }

    #[test]
    fn a_moved_mark_takes_all_of_itself_along() {
        let way = Vec2::new(10.0, -4.0);
        let (from, to, bend) = (Point::new(1.0, 2.0), Point::new(30.0, 40.0), Point::new(20.0, 5.0));
        let arrow = Kind::Arrow { look: ArrowLook::Curved, from, to, bend: Some(bend) };
        let kinds = [
            arrow,
            Kind::Line { from, to },
            Kind::Pen { highlighter: false, points: vec![from, bend, to] },
            Kind::Hide { look: HideLook::Blur, block: block_between(from, to) },
        ];
        for kind in kinds {
            let mark = Mark::new(kind, Style::default());
            let (before, after) = (mark.bounds(), mark.moved(way).bounds());
            assert!((after.origin() - before.origin() - way).hypot() < 1e-9, "{mark:?}");
            assert!((after.width() - before.width()).abs() < 1e-9);
        }
    }

    #[test]
    fn words_on_a_colour_can_be_read() {
        assert!(Colour([0xff, 0xd2, 0x3f]).is_light() && Colour([255; 3]).is_light());
        assert!(!Colour([0x15, 0x19, 0x1c]).is_light() && !Colour([0x47, 0x85, 0xff]).is_light());
    }
}
