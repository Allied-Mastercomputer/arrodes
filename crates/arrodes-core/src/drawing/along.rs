//! What was drawn on a picture stays on it when the picture is moved, resized, turned or mirrored. A place that hides something would
//! else show it again.

use kurbo::{Affine, Point, Rect, Size};

use super::mark::{Kind, Mark};
use super::sheet::{Id, Item};
use crate::reshape::Block;

/// From the square of one by one to where a picture stands; `None` for every other mark.
fn standing(mark: &Mark) -> Option<Affine> {
    let Kind::Picture { block, flipped, tipped, .. } = &mark.kind else { return None };
    let turn = |back: bool| if back { -1.0 } else { 1.0 };
    let size = (block.size.width.max(1.0) * turn(*flipped), block.size.height.max(1.0) * turn(*tipped));
    let middle = Affine::translate(block.middle.to_vec2()) * Affine::rotate(block.angle);
    Some(middle * Affine::scale_non_uniform(size.0, size.1) * Affine::translate((-0.5, -0.5)))
}

/// What lies on the pictures among `moving`, each with its picture. What is moved by itself is left out, and so are pictures.
#[must_use]
pub fn notes_on(items: &[Item], moving: &[Id]) -> Vec<(Id, Id)> {
    let inside = |item: &Item, at: Point| {
        let place = standing(&item.mark)?.inverse() * at;
        Rect::new(0.0, 0.0, 1.0, 1.0).contains(place).then_some(item.id)
    };
    let notes = items.iter().enumerate().filter(|(_, item)| !matches!(item.mark.kind, Kind::Picture { .. }));
    let notes = notes.filter(|(_, item)| !moving.contains(&item.id));
    // the uppermost picture below it is the one it was drawn on
    let on = |(i, note): (usize, &Item)| {
        let middle = note.mark.bounds().center();
        items[..i].iter().rev().find_map(|item| inside(item, middle)).map(|picture| (note.id, picture))
    };
    notes.filter_map(on).filter(|(_, picture)| moving.contains(picture)).collect()
}

/// The note after its picture has become another one.
#[must_use]
pub fn carried(note: &Mark, before: &Mark, after: &Mark) -> Mark {
    let (Some(from), Some(to)) = (standing(before), standing(after)) else { return note.clone() };
    let way = to * from.inverse();
    let mut mark = note.clone();
    match &mut mark.kind {
        Kind::Line { from, to } => (*from, *to) = (way * *from, way * *to),
        Kind::Arrow { from, to, bend, .. } => {
            (*from, *to) = (way * *from, way * *to);
            *bend = bend.map(|bend| way * bend);
        }
        Kind::Pen { points, .. } => points.iter_mut().for_each(|point| *point = way * *point),
        // words and signs stay as large as they are, and can be read
        Kind::Text { block, .. } | Kind::Sign { block, .. } => block.middle = way * block.middle,
        // these always stand straight, and cover at least what they covered
        Kind::Hide { block, .. } | Kind::Stress { block, .. } => {
            let room = way.transform_rect_bbox(Rect::from_center_size(block.middle, block.size));
            *block = Block { middle: room.center(), size: room.size(), angle: 0.0 };
        }
        Kind::Shape { block, .. } => {
            let along = |x: f64, y: f64| {
                let (sin, cos) = block.angle.sin_cos();
                let end = Point::new(x * cos - y * sin, x * sin + y * cos);
                (way * end) - (way * Point::ZERO)
            };
            let (wide, high) = (along(block.size.width, 0.0), along(0.0, block.size.height));
            let size = Size::new(wide.hypot(), high.hypot());
            let angle = if size.width > 0.0 { wide.atan2() } else { block.angle };
            *block = Block { middle: way * block.middle, size, angle };
        }
        Kind::Picture { .. } => {}
    }
    mark
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::bitmap::Bitmap;
    use crate::drawing::mark::{HideLook, PictureLook, Style};
    use crate::drawing::sheet::Sheet;

    fn picture(middle: (f64, f64)) -> Mark {
        let picture = Arc::new(Bitmap::filled(100, 60, [1, 2, 3, 255]));
        let block = Block { middle: middle.into(), size: Size::new(100.0, 60.0), angle: 0.0 };
        let kind = Kind::Picture { look: PictureLook::Plain, picture, block, flipped: false, tipped: false };
        Mark::new(kind, Style::default())
    }

    fn hidden(middle: (f64, f64)) -> Mark {
        let block = Block { middle: middle.into(), size: Size::new(20.0, 10.0), angle: 0.0 };
        Mark::new(Kind::Hide { look: HideLook::Black, block }, Style::default())
    }

    /// The first picture is chosen; something is hidden on each of the two.
    fn sheet() -> (Sheet, [Id; 2]) {
        let mut sheet = Sheet::default();
        let first = sheet.add(picture((50.0, 30.0)));
        sheet.add(picture((200.0, 30.0)));
        let notes = [sheet.add(hidden((80.0, 10.0))), sheet.add(hidden((230.0, 10.0)))];
        sheet.choose([first]);
        (sheet, notes)
    }

    fn room(sheet: &Sheet, id: Id) -> Rect {
        sheet.get(id).unwrap().bounds()
    }

    #[test]
    fn what_is_hidden_stays_hidden_when_its_picture_turns_and_is_mirrored() {
        let (mut sheet, [on, beside]) = sheet();
        let before = room(&sheet, beside);
        let turn = |mark: &Mark| {
            let block = mark.block().unwrap();
            mark.clone().with_block(Block { angle: block.angle + std::f64::consts::FRAC_PI_2, ..block })
        };
        sheet.change_chosen(turn);
        // 30 to the right of the middle and 20 above it, a quarter turn on
        let turned = room(&sheet, on);
        assert!((turned.center() - Point::new(70.0, 60.0)).hypot() < 1e-6, "{turned:?}");
        assert!((turned.width() - 10.0).abs() < 1e-6 && (turned.height() - 20.0).abs() < 1e-6);
        sheet.change_chosen(|mark| {
            let mut mark = mark.clone();
            if let Kind::Picture { flipped, .. } = &mut mark.kind {
                *flipped = true;
            }
            mark
        });
        assert!((room(&sheet, on).center() - Point::new(70.0, 0.0)).hypot() < 1e-6);
        assert_eq!(room(&sheet, beside), before, "it is on the other picture");
        sheet.undo();
        sheet.undo();
        assert_eq!(room(&sheet, on).center(), Point::new(80.0, 10.0), "both come back in one step");
    }

    #[test]
    fn a_note_goes_with_a_picture_that_is_moved_and_not_twice_when_both_are_chosen() {
        let (mut sheet, [on, _]) = sheet();
        sheet.move_chosen((5.0, 7.0).into());
        assert_eq!(room(&sheet, on).center(), Point::new(85.0, 17.0));
        let first = sheet.items()[0].id;
        sheet.choose([first, on]);
        sheet.move_chosen((5.0, 7.0).into());
        assert_eq!(room(&sheet, on).center(), Point::new(90.0, 24.0));
    }
}
