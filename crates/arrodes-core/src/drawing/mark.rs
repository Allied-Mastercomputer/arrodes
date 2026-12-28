//! Everything that can be put on a picture.

use std::sync::Arc;

use am_tokens::window::{Rgba, INK};
use kurbo::{Point, Rect, Size, Vec2};

use crate::bitmap::Bitmap;
use crate::reshape::Block;

/// Red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// How bold lines are, and how large words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Boldness {
    Thin,
    #[default]
    Medium,
    Thick,
    Heavy,
}

impl Boldness {
    pub const ALL: [Self; 4] = [Self::Thin, Self::Medium, Self::Thick, Self::Heavy];

    /// The width of a line, in pixels of the picture.
    #[must_use]
    pub const fn line(self) -> f64 {
        match self {
            Self::Thin => 2.0,
            Self::Medium => 4.0,
            Self::Thick => 7.0,
            Self::Heavy => 11.0,
        }
    }

    /// The height of words, in pixels of the picture.
    #[must_use]
    pub const fn words(self) -> f64 {
        match self {
            Self::Thin => 14.0,
            Self::Medium => 18.0,
            Self::Thick => 26.0,
            Self::Heavy => 38.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeLook {
    Box,
    #[default]
    Rounded,
    Filled,
    Ellipse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArrowLook {
    #[default]
    Plain,
    Bold,
    Curved,
    TwoHeads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextLook {
    #[default]
    Plain,
    Outlined,
    Ground,
    Rounded,
}

/// What a round sign shows.
#[derive(Debug, Clone, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HideLook {
    #[default]
    Blur,
    Blocks,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StressLook {
    #[default]
    DimRest,
    DimRound,
    Magnifier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PictureLook {
    #[default]
    Plain,
    Framed,
    Shadow,
}

/// What a mark is, with its place.
#[derive(Debug, Clone, PartialEq)]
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
        picture: Arc<Bitmap>,
        block: Block,
        flipped: bool,
        tipped: bool,
    },
}

/// How a mark looks, whatever it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    pub colour: Colour,
    pub boldness: Boldness,
    /// From 0, not seen, to 1.
    pub opacity: f64,
    pub shadow: bool,
    pub dashed: bool,
}

impl Default for Style {
    fn default() -> Self {
        let colour = Colour::of(INK.pen_red);
        Self { colour, boldness: Boldness::default(), opacity: 1.0, shadow: false, dashed: false }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub kind: Kind,
    pub style: Style,
    /// Neither seen nor in what is copied and saved.
    pub hidden: bool,
    /// Seen, and not taken by the mouse.
    pub fast: bool,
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
