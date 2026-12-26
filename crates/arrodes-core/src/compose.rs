//! Joins several pictures into one.

use serde::{Deserialize, Serialize};

use crate::bitmap::Bitmap;
use crate::markup::Ink;
use crate::port::Letters;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Row,
    Column,
}

/// How the pictures stand together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub direction: Direction,
    /// Between the pictures and around them, in pixels.
    pub gap: u32,
    pub numbered: bool,
}

const GROUND: [u8; 4] = [255; 4];
const BADGE: i32 = 20;

/// Every picture gets the height of the lowest one in a row, or the width of the narrowest in a column, so none is made
/// larger. `None` without pictures.
#[must_use]
pub fn join(pictures: &[&Bitmap], layout: Layout, letters: &dyn Letters) -> Option<Bitmap> {
    let row = layout.direction == Direction::Row;
    let across = pictures.iter().map(|p| if row { p.height() } else { p.width() }).min()?;
    let resized: Vec<Bitmap> =
        pictures.iter().map(|p| if row { p.fitted(u32::MAX, across) } else { p.fitted(across, u32::MAX) }).collect();
    let along: u32 = resized.iter().map(|p| if row { p.width() } else { p.height() }).sum();
    let gaps = layout.gap * (u32::try_from(resized.len()).ok()? + 1);
    let (long, short) = (along + gaps, across + 2 * layout.gap);
    let mut joined = if row { Bitmap::filled(long, short, GROUND) } else { Bitmap::filled(short, long, GROUND) };
    let gap = layout.gap.cast_signed();
    let mut at = gap;
    for (i, picture) in resized.iter().enumerate() {
        let (left, top) = if row { (at, gap) } else { (gap, at) };
        joined.put(picture, left, top);
        if layout.numbered {
            badge(&mut joined, (left + BADGE + 8, top + BADGE + 8), i + 1, letters);
        }
        at += gap + if row { picture.width() } else { picture.height() }.cast_signed();
    }
    Some(joined)
}

fn badge(picture: &mut Bitmap, center: (i32, i32), number: usize, letters: &dyn Letters) {
    let [_, r, g, b] = Ink::Red.rgb().to_be_bytes();
    let red = [b, g, r, 255];
    picture.picture().ring(center, BADGE, red, red, 1);
    if let Some(text) = letters.draw(&number.to_string(), 24) {
        let half = |side: usize| i32::try_from(side / 2).unwrap_or_default();
        let (left, top) = (center.0 - half(text.width), center.1 - half(text.height));
        picture.picture().stamp(left, top, text.width, &text.cover, [255; 4]);
    }
}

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

    fn sizes(direction: Direction) -> (u32, u32) {
        let (a, b) = (Bitmap::filled(100, 50, [0; 4]), Bitmap::filled(200, 100, [0; 4]));
        let joined = join(&[&a, &b], Layout { direction, gap: 10, numbered: true }, &NoLetters).unwrap();
        (joined.width(), joined.height())
    }

    #[test]
    fn pictures_in_a_row_share_the_smaller_height() {
        assert_eq!(sizes(Direction::Row), (100 + 100 + 30, 50 + 20));
    }

    #[test]
    fn pictures_in_a_column_share_the_smaller_width() {
        assert_eq!(sizes(Direction::Column), (100 + 20, 50 + 50 + 30));
    }

    #[test]
    fn nothing_to_join_gives_nothing() {
        assert!(join(&[], Layout { direction: Direction::Row, gap: 0, numbered: false }, &NoLetters).is_none());
    }
}
