//! Joins several pictures into one.

use serde::{Deserialize, Serialize};

use crate::area::Area;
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

/// How large the pictures become.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sizing {
    /// Each as it is, in the middle of the row or column.
    #[default]
    Keep,
    /// All as high as the lowest one in a row, or as wide as the narrowest in a column.
    Same,
}

/// How the pictures stand together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub direction: Direction,
    pub sizing: Sizing,
    /// Between the pictures and around them, in pixels.
    pub gap: u32,
    pub numbered: bool,
}

/// Where every picture stands in the joined one. What is shown and what is saved both come from here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub width: u32,
    pub height: u32,
    pub pictures: Vec<Area>,
}

const GROUND: [u8; 4] = [255; 4];
const BADGE: i32 = 20;

impl Layout {
    /// Places pictures of these sizes. `None` without pictures, or when the result could not be counted in pixels.
    #[must_use]
    pub fn places(self, sizes: &[(u32, u32)]) -> Option<Places> {
        let row = self.direction == Direction::Row;
        // along the row or column first, then across it
        let turn = |(a, b): (u32, u32)| if row { (a, b) } else { (b, a) };
        let mut sizes: Vec<(u32, u32)> = sizes.iter().map(|size| turn(*size)).collect();
        if self.sizing == Sizing::Same {
            let across = sizes.iter().map(|(_, across)| *across).min()?;
            for (long, short) in &mut sizes {
                let scaled = u64::from(*long) * u64::from(across) / u64::from((*short).max(1));
                (*long, *short) = (u32::try_from(scaled).ok()?.max(1), across);
            }
        }
        let widest = sizes.iter().map(|(_, across)| *across).max()?;
        let mut at = self.gap;
        let mut pictures = Vec::with_capacity(sizes.len());
        for (long, short) in sizes {
            let (left, top) = turn((at, self.gap + (widest - short) / 2));
            let (width, height) = turn((long, short));
            pictures.push(Area { left: i32::try_from(left).ok()?, top: i32::try_from(top).ok()?, width, height });
            at = at.checked_add(long)?.checked_add(self.gap)?;
        }
        let (width, height) = turn((at, widest.checked_add(2 * self.gap)?));
        Some(Places { width, height, pictures })
    }
}

/// `None` without pictures.
#[must_use]
pub fn join(pictures: &[&Bitmap], layout: Layout, letters: &dyn Letters) -> Option<Bitmap> {
    let sizes: Vec<_> = pictures.iter().map(|picture| (picture.width(), picture.height())).collect();
    let places = layout.places(&sizes)?;
    let mut joined = Bitmap::filled(places.width, places.height, GROUND);
    for (i, (picture, place)) in pictures.iter().zip(&places.pictures).enumerate() {
        if (picture.width(), picture.height()) == (place.width, place.height) {
            joined.put(picture, place.left, place.top);
        } else {
            joined.put(&picture.fitted(place.width, place.height), place.left, place.top);
        }
        if layout.numbered {
            badge(&mut joined, (place.left + BADGE + 8, place.top + BADGE + 8), i + 1, letters);
        }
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

    const ALL: [(u32, u32); 3] = [(100, 50), (200, 100), (40, 300)];

    fn layout(direction: Direction, sizing: Sizing) -> Layout {
        Layout { direction, sizing, gap: 10, numbered: true }
    }

    #[test]
    fn no_picture_covers_another_or_leaves_the_joined_one() {
        for direction in [Direction::Row, Direction::Column] {
            for sizing in [Sizing::Keep, Sizing::Same] {
                let places = layout(direction, sizing).places(&ALL).unwrap();
                let whole = Area { left: 0, top: 0, width: places.width, height: places.height };
                for (i, place) in places.pictures.iter().enumerate() {
                    assert_eq!(place.within(whole), Some(*place));
                    assert!(places.pictures[..i].iter().all(|other| place.within(*other).is_none()));
                }
            }
        }
    }

    #[test]
    fn a_small_picture_does_not_make_the_others_small() {
        let places = layout(Direction::Column, Sizing::Keep).places(&ALL).unwrap();
        assert_eq!((places.width, places.height), (200 + 20, 50 + 100 + 300 + 40));
        assert!(places.pictures.iter().zip(ALL).all(|(place, size)| (place.width, place.height) == size));
        assert_eq!(places.pictures[0].left, 10 + 50, "in the middle");
    }

    #[test]
    fn pictures_of_the_same_size_share_the_smaller_one() {
        let two = &ALL[..2];
        let row = layout(Direction::Row, Sizing::Same).places(two).unwrap();
        assert_eq!((row.width, row.height), (100 + 100 + 30, 50 + 20));
        let column = layout(Direction::Column, Sizing::Same).places(two).unwrap();
        assert_eq!((column.width, column.height), (100 + 20, 50 + 50 + 30));
    }

    #[test]
    fn the_joined_picture_is_as_large_as_its_places_say() {
        let (a, b) = (Bitmap::filled(100, 50, [0; 4]), Bitmap::filled(200, 100, [0; 4]));
        let layout = layout(Direction::Column, Sizing::Keep);
        let joined = join(&[&a, &b], layout, &NoLetters).unwrap();
        let places = layout.places(&ALL[..2]).unwrap();
        assert_eq!((joined.width(), joined.height()), (places.width, places.height));
    }

    #[test]
    fn nothing_to_join_gives_nothing() {
        assert!(join(&[], layout(Direction::Row, Sizing::Keep), &NoLetters).is_none());
    }
}
