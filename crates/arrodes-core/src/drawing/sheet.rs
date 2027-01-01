//! A sheet with its marks: what is chosen, what is changed, and the way back.

use std::collections::VecDeque;

use kurbo::{Point, Rect, Vec2};

use super::align::{aligned, spread, Axis, Edge};
use super::along::{carried, notes_on};
use super::mark::{Kind, Mark, ShapeLook, Style};
use super::scene::{is_at, paints, veil, Paint, Writer};

/// So many steps can be taken back.
const STEPS: usize = 100;
/// A copy lies so far beside its original, in pixels of the picture.
const BESIDE: Vec2 = Vec2::new(16.0, 16.0);

/// Stays with a mark as long as it is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: Id,
    pub mark: Mark,
}

/// The marks of a picture, the last one on top of all others.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    items: Vec<Item>,
    chosen: Vec<Id>,
    next: u64,
    /// The part of the picture that is kept; all of it when nothing was cut.
    cut: Option<Rect>,
    past: VecDeque<State>,
    ahead: Vec<State>,
    /// How it was before the change that is going on, such as a drag. It becomes one step.
    before: Option<State>,
}

/// What a step leads back to.
#[derive(Debug, Clone, PartialEq)]
struct State {
    items: Vec<Item>,
    cut: Option<Rect>,
}

impl Sheet {
    #[must_use]
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    #[must_use]
    pub fn get(&self, id: Id) -> Option<&Mark> {
        self.items.iter().find(|item| item.id == id).map(|item| &item.mark)
    }

    // ---- choosing ----

    #[must_use]
    pub fn chosen(&self) -> &[Id] {
        &self.chosen
    }

    /// The one chosen mark, when it is only one.
    #[must_use]
    pub fn only_chosen(&self) -> Option<(Id, &Mark)> {
        let [id] = self.chosen.as_slice() else { return None };
        self.get(*id).map(|mark| (*id, mark))
    }

    pub fn choose(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.chosen = ids.into_iter().filter(|id| self.items.iter().any(|item| item.id == *id)).collect();
    }

    /// Adds a mark to what is chosen, or takes it out again.
    pub fn choose_also(&mut self, id: Id) {
        if self.chosen.contains(&id) {
            self.chosen.retain(|other| *other != id);
        } else if self.get(id).is_some() {
            self.chosen.push(id);
        }
    }

    /// The topmost mark a press at `at` is meant for. What is hidden or held fast is not taken by the mouse.
    #[must_use]
    pub fn at(&self, at: Point, reach: f64) -> Option<Id> {
        let taken = |item: &&Item| !item.mark.fast && is_at(&item.mark, at, reach);
        self.items.iter().rev().find(taken).map(|item| item.id)
    }

    /// The marks that lie wholly in a rectangle that was dragged over the sheet.
    #[must_use]
    pub fn within(&self, room: Rect) -> Vec<Id> {
        let inside = |item: &&Item| {
            let bounds = item.mark.bounds();
            !item.mark.hidden && !item.mark.fast && room.union(bounds) == room
        };
        self.items.iter().filter(inside).map(|item| item.id).collect()
    }

    /// The rectangles of all that is seen and not chosen: what a moved mark finds its place beside.
    #[must_use]
    pub fn others(&self) -> Vec<Rect> {
        let other = |item: &&Item| !item.mark.hidden && !self.chosen.contains(&item.id);
        self.items.iter().filter(other).map(|item| item.mark.bounds()).collect()
    }

    // ---- the way back ----

    /// Begins a change that goes on for a while, such as a drag. All of it is one step.
    pub fn begin(&mut self) {
        self.before.get_or_insert_with(|| State { items: self.items.clone(), cut: self.cut });
    }

    fn is(&self, state: &State) -> bool {
        state.cut == self.cut && state.items == self.items
    }

    #[must_use]
    pub fn cut(&self) -> Option<Rect> {
        self.cut
    }

    /// Another part is kept, which is a step of its own.
    pub fn cut_to(&mut self, part: Option<Rect>) {
        self.step(|sheet| sheet.cut = part);
    }

    /// The sheet has another size, so nothing is cut from it any more.
    pub fn uncut(&mut self) {
        self.cut = None;
    }

    /// Another part is kept, and was from the beginning: no step leads back from it.
    pub fn set_cut(&mut self, part: Option<Rect>) {
        self.cut = part;
        for state in self.past.iter_mut().chain(&mut self.ahead).chain(&mut self.before) {
            state.cut = part;
        }
    }

    /// Ends the change. One that left everything as it was is no step.
    pub fn end(&mut self) {
        if let Some(before) = self.before.take().filter(|before| !self.is(before)) {
            self.past.push_back(before);
            if self.past.len() > STEPS {
                self.past.pop_front();
            }
            self.ahead.clear();
        }
    }

    /// Whether the change that is going on has changed anything yet. Choosing and looking around is no change.
    #[must_use]
    pub fn is_changing(&self) -> bool {
        self.before.as_ref().is_some_and(|before| !self.is(before))
    }

    /// Gives up the change that is going on.
    pub fn give_up(&mut self) {
        if let Some(before) = self.before.take() {
            self.restore(before);
        }
    }

    fn restore(&mut self, state: State) -> State {
        let now = State {
            items: std::mem::replace(&mut self.items, state.items),
            cut: std::mem::replace(&mut self.cut, state.cut),
        };
        let chosen = std::mem::take(&mut self.chosen);
        self.choose(chosen);
        now
    }

    /// What is there now is where everything begins: nothing is chosen, and no step leads back from it.
    pub fn settle(&mut self) {
        self.chosen.clear();
        (self.before, self.past, self.ahead) = (None, VecDeque::new(), Vec::new());
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.ahead.is_empty()
    }

    pub fn undo(&mut self) {
        self.end();
        if let Some(before) = self.past.pop_back() {
            let now = self.restore(before);
            self.ahead.push(now);
        }
    }

    pub fn redo(&mut self) {
        self.end();
        if let Some(after) = self.ahead.pop() {
            let now = self.restore(after);
            self.past.push_back(now);
        }
    }

    /// One step. Inside of a change that is going on it belongs to that one.
    fn step<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let own = self.before.is_none();
        self.begin();
        let result = change(self);
        if own {
            self.end();
        }
        result
    }

    // ---- changing ----

    /// Puts a mark on top and chooses it.
    pub fn add(&mut self, mark: Mark) -> Id {
        self.step(|sheet| {
            let id = sheet.put(mark);
            sheet.chosen = vec![id];
            id
        })
    }

    fn put(&mut self, mark: Mark) -> Id {
        self.next += 1;
        let id = Id(self.next);
        self.items.push(Item { id, mark });
        id
    }

    /// Changes one mark.
    pub fn change(&mut self, id: Id, change: impl FnOnce(&Mark) -> Mark) {
        self.step(|sheet| {
            if let Some(item) = sheet.items.iter_mut().find(|item| item.id == id) {
                item.mark = change(&item.mark);
            }
        });
    }

    /// Changes all that is chosen.
    pub fn change_chosen(&mut self, mut change: impl FnMut(&Mark) -> Mark) {
        self.step(|sheet| {
            sheet.with_notes(|sheet| {
                for item in sheet.items.iter_mut().filter(|item| sheet.chosen.contains(&item.id)) {
                    item.mark = change(&item.mark);
                }
            });
        });
    }

    /// Changes the marks as a part of the last step, so that both are taken back at once. A step that is undone by it is none.
    pub fn amend<T>(&mut self, change: impl FnOnce(&mut Vec<Item>) -> T) -> T {
        let result = change(&mut self.items);
        if self.before.is_none() && self.past.back().is_some_and(|past| self.is(past)) {
            self.past.pop_back();
        }
        result
    }

    /// Changes what is chosen; what was drawn on a chosen picture goes with it.
    fn with_notes(&mut self, change: impl FnOnce(&mut Self)) {
        let notes = notes_on(&self.items, &self.chosen);
        let before: Vec<Item> =
            self.items.iter().filter(|item| notes.iter().any(|(_, on)| *on == item.id)).cloned().collect();
        change(self);
        for (note, on) in notes {
            let was = before.iter().find(|item| item.id == on).map(|item| &item.mark);
            let is = self.get(on).cloned();
            let (Some(was), Some(is)) = (was, is) else { continue };
            if let Some(item) = self.items.iter_mut().find(|item| item.id == note) {
                item.mark = carried(&item.mark, was, &is);
            }
        }
    }

    /// The marks as they were before the last step.
    #[must_use]
    pub fn before_the_last_step(&self) -> Option<&[Item]> {
        self.past.back().map(|past| past.items.as_slice())
    }

    pub fn restyle_chosen(&mut self, change: impl Fn(&mut Style)) {
        self.change_chosen(|mark| {
            let mut mark = mark.clone();
            change(&mut mark.style);
            mark
        });
    }

    /// Takes everything away, in one step that can be taken back.
    pub fn clear(&mut self) {
        self.step(|sheet| {
            sheet.items.clear();
            sheet.chosen.clear();
        });
    }

    pub fn remove_chosen(&mut self) {
        self.step(|sheet| {
            let chosen = std::mem::take(&mut sheet.chosen);
            sheet.items.retain(|item| !chosen.contains(&item.id));
        });
    }

    /// Takes away the mark under the eraser. Pictures stay: they are the ground, not a mark on it.
    pub fn erase(&mut self, at: Point, reach: f64) -> bool {
        let found =
            self.at(at, reach).filter(|id| !matches!(self.get(*id), Some(Mark { kind: Kind::Picture { .. }, .. })));
        if let Some(id) = found {
            self.step(|sheet| {
                sheet.items.retain(|item| item.id != id);
                sheet.chosen.retain(|other| *other != id);
            });
        }
        found.is_some()
    }

    /// Fills the shape a place lies in, also inside of its frame. The line of a frame keeps its colour.
    pub fn fill(&mut self, at: Point, style: Style) -> bool {
        let inside = |item: &&Item| {
            let Kind::Shape { block, .. } = &item.mark.kind else { return false };
            let way = block.inside_out(at);
            let within = way.x.abs() <= block.size.width / 2.0 && way.y.abs() <= block.size.height / 2.0;
            within && !item.mark.hidden && !item.mark.fast
        };
        let Some(id) = self.items.iter().rev().find(inside).map(|item| item.id) else { return false };
        self.change(id, |mark| {
            let mut mark = mark.clone();
            if matches!(mark.kind, Kind::Shape { look: ShapeLook::Filled, .. }) {
                mark.style.colour = style.colour;
            } else {
                mark.style.inside = Some(style.colour);
            }
            mark
        });
        true
    }

    /// The chosen marks, from the lowest to the topmost, to be put somewhere else.
    #[must_use]
    pub fn taken_along(&self) -> Vec<Mark> {
        self.items.iter().filter(|item| self.chosen.contains(&item.id)).map(|item| item.mark.clone()).collect()
    }

    /// Puts marks on top, a little beside where they were, and chooses them.
    pub fn paste(&mut self, marks: &[Mark]) {
        self.step(|sheet| {
            sheet.chosen = marks.iter().map(|mark| sheet.put(mark.moved(BESIDE))).collect();
        });
    }

    pub fn duplicate_chosen(&mut self) {
        let marks = self.taken_along();
        self.paste(&marks);
    }

    /// On top of all others, or below them. Among each other the chosen ones keep their order.
    pub fn order_chosen(&mut self, to_front: bool) {
        self.step(|sheet| {
            let (chosen, rest): (Vec<_>, Vec<_>) =
                std::mem::take(&mut sheet.items).into_iter().partition(|item| sheet.chosen.contains(&item.id));
            sheet.items = if to_front { [rest, chosen].concat() } else { [chosen, rest].concat() };
        });
    }

    /// Puts a mark at another place in the order, counted from the lowest.
    pub fn put_at(&mut self, id: Id, place: usize) {
        self.step(|sheet| {
            if let Some(from) = sheet.items.iter().position(|item| item.id == id) {
                let item = sheet.items.remove(from);
                sheet.items.insert(place.min(sheet.items.len()), item);
            }
        });
    }

    /// Changes several marks and their order at once, as arranging pictures does.
    pub fn rearrange<T>(&mut self, change: impl FnOnce(&mut Vec<Item>) -> T) -> T {
        self.step(|sheet| change(&mut sheet.items))
    }

    pub fn move_chosen(&mut self, way: Vec2) {
        self.change_chosen(|mark| mark.moved(way));
    }

    fn move_each(&mut self, find: impl FnOnce(&[Rect]) -> Vec<Vec2>) {
        self.step(|sheet| {
            sheet.with_notes(|sheet| {
                let chosen = &sheet.chosen;
                let mut moved: Vec<&mut Item> =
                    sheet.items.iter_mut().filter(|item| chosen.contains(&item.id)).collect();
                let bounds: Vec<Rect> = moved.iter().map(|item| item.mark.bounds()).collect();
                for (item, way) in moved.iter_mut().zip(find(&bounds)) {
                    item.mark = item.mark.moved(way);
                }
            });
        });
    }

    pub fn align_chosen(&mut self, axis: Axis, edge: Edge) {
        self.move_each(|bounds| aligned(bounds, axis, edge));
    }

    pub fn spread_chosen(&mut self, axis: Axis) {
        self.move_each(|bounds| spread(bounds, axis));
    }

    // ---- what is seen ----

    /// Everything to be painted over a sheet of the size `whole`. The dark around a stressed place lies over the pictures and
    /// below what was drawn, so that words can still be read.
    #[must_use]
    pub fn paints(&self, whole: Rect, writer: &dyn Writer) -> Vec<Paint> {
        let below = |mark: &Mark| matches!(mark.kind, Kind::Picture { .. } | Kind::Hide { .. } | Kind::Stress { .. });
        let marks = || self.items.iter().map(|item| &item.mark);
        let first = marks().position(|mark| !below(mark)).unwrap_or(self.items.len());
        let painted = |mark: &Mark| paints(mark, writer);
        let mut all: Vec<Paint> = marks().take(first).flat_map(painted).collect();
        all.extend(veil(marks(), whole));
        all.extend(marks().skip(first).flat_map(painted));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::super::mark::{block_between, Colour, HideLook, StressLook};
    use super::*;
    use crate::drawing::scene::Writing;

    struct Mute;

    impl Writer for Mute {
        fn write(&self, _: &str, _: f64) -> Writing {
            Writing::default()
        }
    }

    fn shape(left: f64, top: f64) -> Mark {
        let block = block_between(Point::new(left, top), Point::new(left + 40.0, top + 20.0));
        Mark::new(Kind::Shape { look: ShapeLook::Filled, block }, Style::default())
    }

    fn sheet(places: &[(f64, f64)]) -> (Sheet, Vec<Id>) {
        let mut sheet = Sheet::default();
        let ids = places.iter().map(|(left, top)| sheet.add(shape(*left, *top))).collect();
        (sheet, ids)
    }

    #[test]
    fn a_long_drag_is_one_step_back() {
        let (mut sheet, ids) = sheet(&[(0.0, 0.0)]);
        sheet.begin();
        for _ in 0..30 {
            sheet.move_chosen(Vec2::new(1.0, 0.0));
        }
        sheet.end();
        let left = |sheet: &Sheet| sheet.get(ids[0]).unwrap().bounds().x0;
        assert!((left(&sheet) - 30.0).abs() < 1e-9);
        sheet.undo();
        assert!(left(&sheet).abs() < 1e-9);
        sheet.redo();
        assert!((left(&sheet) - 30.0).abs() < 1e-9);
    }

    #[test]
    fn every_change_can_be_taken_back_to_an_empty_sheet_and_done_again() {
        let (mut sheet, ids) = sheet(&[(0.0, 0.0), (100.0, 7.0), (230.0, 40.0)]);
        sheet.choose(ids.clone());
        sheet.align_chosen(Axis::Down, Edge::Start);
        sheet.spread_chosen(Axis::Across);
        sheet.duplicate_chosen();
        sheet.order_chosen(false);
        sheet.restyle_chosen(|style| style.dashed = true);
        sheet.put_at(ids[0], 0);
        sheet.erase(Point::new(120.0, 10.0), 0.0);
        sheet.remove_chosen();
        let last = sheet.items().to_vec();
        let mut steps = 0;
        while sheet.can_undo() {
            sheet.undo();
            steps += 1;
        }
        assert!(sheet.items().is_empty() && steps == 11, "{steps} steps");
        while sheet.can_redo() {
            sheet.redo();
        }
        assert_eq!(sheet.items(), last);
    }

    #[test]
    fn a_change_that_changes_nothing_is_no_step_and_one_given_up_leaves_no_trace() {
        let (mut sheet, ids) = sheet(&[(0.0, 0.0)]);
        sheet.move_chosen(Vec2::ZERO);
        sheet.begin();
        sheet.move_chosen(Vec2::new(9.0, 9.0));
        sheet.give_up();
        assert_eq!(sheet.get(ids[0]), Some(&shape(0.0, 0.0)));
        sheet.undo();
        assert!(sheet.items().is_empty() && !sheet.can_undo(), "only the adding was a step");
    }

    #[test]
    fn the_mouse_takes_the_topmost_and_passes_what_is_hidden_or_held_fast() {
        let (mut sheet, ids) = sheet(&[(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)]);
        let at = Point::new(10.0, 10.0);
        assert_eq!(sheet.at(at, 0.0), Some(ids[2]));
        sheet.change(ids[2], |mark| Mark { hidden: true, ..mark.clone() });
        sheet.change(ids[1], |mark| Mark { fast: true, ..mark.clone() });
        assert_eq!(sheet.at(at, 0.0), Some(ids[0]));
        assert_eq!(sheet.within(Rect::new(-1.0, -1.0, 99.0, 99.0)), [ids[0]]);
    }

    #[test]
    fn copies_lie_beside_their_originals_and_are_chosen() {
        let (mut sheet, ids) = sheet(&[(0.0, 0.0), (100.0, 0.0)]);
        sheet.choose(ids.clone());
        sheet.duplicate_chosen();
        assert_eq!(sheet.items().len(), 4);
        assert!(sheet.chosen().len() == 2 && sheet.chosen().iter().all(|id| !ids.contains(id)));
        assert_eq!(sheet.get(sheet.chosen()[0]).unwrap(), &shape(0.0, 0.0).moved(BESIDE));
    }

    #[test]
    fn a_shape_is_filled_from_inside_of_its_frame() {
        let mut sheet = Sheet::default();
        let block = block_between(Point::ZERO, Point::new(100.0, 100.0));
        let id = sheet.add(Mark::new(Kind::Shape { look: ShapeLook::Box, block }, Style::default()));
        assert!(!sheet.fill(Point::new(150.0, 50.0), Style::default()));
        let blue = Colour([0, 0, 255]);
        assert!(sheet.fill(Point::new(50.0, 50.0), Style { colour: blue, ..Style::default() }));
        let mark = sheet.get(id).unwrap();
        assert!(mark.style.inside == Some(blue) && mark.style.colour == Style::default().colour, "the line stays");
    }

    #[test]
    fn the_dark_lies_over_pictures_and_below_what_was_drawn() {
        let mut sheet = Sheet::default();
        let block = block_between(Point::new(10.0, 10.0), Point::new(60.0, 60.0));
        sheet.add(Mark::new(Kind::Hide { look: HideLook::Blur, block }, Style::default()));
        sheet.add(shape(0.0, 0.0));
        sheet.add(Mark::new(Kind::Stress { look: StressLook::DimRest, block }, Style::default()));
        let paints = sheet.paints(Rect::new(0.0, 0.0, 200.0, 200.0), &Mute);
        assert!(matches!(
            paints.as_slice(),
            [Paint::Hidden { .. }, Paint::Surface { opacity, .. }, Paint::Surface { opacity: full, .. }]
                if *opacity < 1.0 && (*full - 1.0).abs() < 1e-9
        ));
    }
}
