//! Marking up a document with a tool in the hand. The screen passes on what the pointer does and draws what is here.

use crate::area::Area;
use crate::gesture::Grip;
use crate::markup::{Document, Ink, Mark, Place, Shape, Weight};

/// A mark shorter than this was a slip of the hand.
const SHORTEST: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Moves the frame and pulls its edges, and takes hold of marks.
    #[default]
    Select,
    Line,
    Frame,
    Arrow,
    Text,
    Blur,
}

impl Tool {
    pub const ALL: [Self; 6] = [Self::Select, Self::Line, Self::Frame, Self::Arrow, Self::Text, Self::Blur];

    /// The key that takes the tool into the hand.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Select => "v",
            Self::Line => "l",
            Self::Frame => "r",
            Self::Arrow => "a",
            Self::Text => "t",
            Self::Blur => "b",
        }
    }

    const fn shape(self) -> Option<Shape> {
        match self {
            Self::Line => Some(Shape::Line),
            Self::Frame => Some(Shape::Frame),
            Self::Arrow => Some(Shape::Arrow),
            Self::Blur => Some(Shape::Blur),
            Self::Select | Self::Text => None,
        }
    }
}

/// What the hand is doing between press and release.
#[derive(Debug, Clone, PartialEq)]
enum Hold {
    Drawing(Mark),
    Framing { grip: Grip, from: (i32, i32), before: Area, now: Area },
    Carrying { index: usize, from: Place, before: Mark, now: Mark },
}

/// A text that is being typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Typing {
    pub at: Place,
    pub text: String,
}

/// A document and the tool that works on it.
#[derive(Debug, Clone)]
pub struct Editor {
    document: Document,
    pub tool: Tool,
    pub ink: Ink,
    pub weight: Weight,
    hold: Option<Hold>,
    typing: Option<Typing>,
    /// The mark that was pressed last, to be moved or taken away.
    chosen: Option<usize>,
}

impl Editor {
    #[must_use]
    pub fn new(document: Document, ink: Ink, weight: Weight) -> Self {
        Self { document, tool: Tool::default(), ink, weight, hold: None, typing: None, chosen: None }
    }

    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The mark that is being drawn.
    #[must_use]
    pub fn draft(&self) -> Option<&Mark> {
        match &self.hold {
            Some(Hold::Drawing(mark)) => Some(mark),
            // what is hidden is only worked out again when it is let go; until then its edge is shown
            Some(Hold::Carrying { now, .. }) if now.shape == Shape::Blur => Some(now),
            _ => None,
        }
    }

    /// The marks as they are now, also while one is being carried.
    #[must_use]
    pub fn marks(&self) -> Vec<Mark> {
        let mut marks = self.document.marks().to_vec();
        if let Some(Hold::Carrying { index, now, .. }) = &self.hold {
            marks[*index] = now.clone();
        }
        marks
    }

    /// The mark that is chosen, where it is now.
    #[must_use]
    pub fn chosen(&self) -> Option<Mark> {
        self.chosen.filter(|_| self.tool == Tool::Select).and_then(|index| self.marks().get(index).cloned())
    }

    /// Lets go of the chosen mark. Whether there was one.
    pub fn unchoose(&mut self) -> bool {
        let chosen = self.chosen().is_some();
        self.chosen = None;
        chosen
    }

    /// Takes the chosen mark away. Whether there was one.
    pub fn remove_chosen(&mut self) -> bool {
        let there = self.chosen().is_some();
        if let Some(index) = self.chosen.take().filter(|_| there) {
            self.document.remove(index);
        }
        there
    }

    /// The frame as it is now, also while it is being pulled.
    #[must_use]
    pub fn frame(&self) -> Area {
        match &self.hold {
            Some(Hold::Framing { now, .. }) => *now,
            _ => self.document.frame(),
        }
    }

    #[must_use]
    pub fn typing(&self) -> Option<&Typing> {
        self.typing.as_ref()
    }

    /// What of the frame a press at `at` would take hold of. The edges can be pulled with every tool.
    #[must_use]
    pub fn grip(&self, at: Place, reach: i32) -> Option<Grip> {
        let grip = Grip::at(self.document.frame(), round(at), reach);
        grip.filter(|grip| self.tool == Tool::Select || *grip != Grip::Inside)
    }

    /// Moves the region by some pixels, or its lower right corner when `corner` is set, as the arrow keys do.
    pub fn nudge(&mut self, (x, y): (i32, i32), corner: bool) -> bool {
        if self.tool != Tool::Select {
            return false;
        }
        if let (Some(mark), Some(index)) = (self.chosen(), self.chosen) {
            #[allow(clippy::cast_precision_loss, reason = "a few pixels")]
            self.document.change(index, mark.moved((x as f32, y as f32)));
            return true;
        }
        let frame = self.document.frame();
        let (width, height) = (frame.width.cast_signed(), frame.height.cast_signed());
        let (grip, from) = if corner {
            (
                Grip::Edges { left: false, top: false, right: true, bottom: true },
                (frame.left + width, frame.top + height),
            )
        } else {
            (Grip::Inside, (frame.left + width / 2, frame.top + height / 2))
        };
        self.finish_typing();
        self.hold = Some(Hold::Framing { grip, from, before: frame, now: frame });
        #[allow(clippy::cast_precision_loss, reason = "a picture has a few thousand pixels a side")]
        let to = ((from.0 + x) as f32, (from.1 + y) as f32);
        self.move_to(to);
        self.release(to)
    }

    /// `reach` is how near the pointer has to be to an edge.
    pub fn press(&mut self, at: Place, reach: i32) {
        self.finish_typing();
        let whole = round(at);
        let frame = self.document.frame();
        let grip = self.grip(at, reach);
        #[allow(clippy::cast_precision_loss, reason = "a few pixels")]
        let near = reach as f32;
        // the one drawn last lies on top
        let marks = self.document.marks().iter();
        let index = marks.enumerate().rev().find(|(_, mark)| mark.is_at(at, near)).map(|(index, _)| index);
        self.chosen = index.filter(|_| self.tool == Tool::Select && !matches!(grip, Some(Grip::Edges { .. })));
        if let Some(index) = self.chosen {
            let mark = self.document.marks()[index].clone();
            self.hold = Some(Hold::Carrying { index, from: at, before: mark.clone(), now: mark });
        } else if let Some(grip) = grip {
            self.hold = Some(Hold::Framing { grip, from: whole, before: frame, now: frame });
        } else if self.tool == Tool::Text {
            self.typing = Some(Typing { at, text: String::new() });
        } else if let Some(shape) = self.tool.shape() {
            self.hold = Some(Hold::Drawing(Mark { shape, from: at, to: at, ink: self.ink, weight: self.weight }));
        }
    }

    pub fn move_to(&mut self, at: Place) {
        let bounds = self.document.shot().picture.bounds();
        match &mut self.hold {
            Some(Hold::Drawing(mark)) => mark.to = at,
            Some(Hold::Framing { grip, from, before, now }) => *now = grip.drag(*before, *from, round(at), bounds),
            Some(Hold::Carrying { from, before, now, .. }) => *now = before.moved((at.0 - from.0, at.1 - from.1)),
            None => {}
        }
    }

    /// Whether the document has changed.
    pub fn release(&mut self, at: Place) -> bool {
        self.move_to(at);
        match self.hold.take() {
            Some(Hold::Drawing(mark)) => {
                let long = (mark.to.0 - mark.from.0).hypot(mark.to.1 - mark.from.1) >= SHORTEST;
                if long {
                    self.document.add(mark);
                }
                long
            }
            Some(Hold::Framing { before, now, .. }) => {
                self.document.reframe(now);
                now != before
            }
            Some(Hold::Carrying { index, from, now, .. }) => {
                // a press only chooses it
                let carried = (at.0 - from.0).hypot(at.1 - from.1) >= SHORTEST;
                if carried {
                    self.document.change(index, now);
                }
                carried
            }
            None => false,
        }
    }

    /// Lets go of what is half done.
    pub fn cancel(&mut self) {
        self.hold = None;
        self.typing = None;
        self.chosen = None;
    }

    pub fn type_text(&mut self, text: String) {
        if let Some(typing) = self.typing.as_mut() {
            typing.text = text;
        }
    }

    /// Puts the typed text on the picture. Whether there was any.
    pub fn finish_typing(&mut self) -> bool {
        let Some(typing) = self.typing.take().filter(|typing| !typing.text.trim().is_empty()) else { return false };
        let shape = Shape::Text(typing.text);
        self.document.add(Mark { shape, from: typing.at, to: typing.at, ink: self.ink, weight: self.weight });
        true
    }

    pub fn undo(&mut self) {
        self.cancel();
        self.document.undo();
    }

    pub fn redo(&mut self) {
        self.cancel();
        self.document.redo();
    }

    pub fn toggle_pointer(&mut self) {
        self.document.toggle_pointer();
    }
}

fn round(at: Place) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of i32")]
    let whole = (at.0.round() as i32, at.1.round() as i32);
    whole
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::Bitmap;

    fn editor(tool: Tool) -> Editor {
        let document = Document::of_picture(Bitmap::filled(100, 80, [255; 4]));
        Editor { tool, ..Editor::new(document, Ink::Blue, Weight::Small) }
    }

    fn drag(editor: &mut Editor, from: Place, to: Place) -> bool {
        editor.press(from, 4);
        editor.move_to(to);
        editor.release(to)
    }

    #[test]
    fn a_drag_with_a_tool_leaves_a_mark_in_the_chosen_ink() {
        let mut editor = editor(Tool::Frame);
        assert!(drag(&mut editor, (20.0, 20.0), (60.0, 50.0)));
        let mark = &editor.document().marks()[0];
        assert_eq!((mark.shape.clone(), mark.ink, mark.weight), (Shape::Frame, Ink::Blue, Weight::Small));
    }

    #[test]
    fn the_arrow_keys_move_the_region_and_its_corner() {
        let mut editor = editor(Tool::Select);
        // away from the edges of the picture first
        editor.nudge((-10, -10), true);
        let before = editor.document().frame();
        editor.nudge((3, 2), false);
        let moved = editor.document().frame();
        assert_eq!((moved.left, moved.top), (before.left + 3, before.top + 2));
        assert_eq!((moved.width, moved.height), (before.width, before.height));
        editor.nudge((-5, -4), true);
        let smaller = editor.document().frame();
        assert_eq!((smaller.width, smaller.height), (before.width - 5, before.height - 4));
        assert_eq!((smaller.left, smaller.top), (moved.left, moved.top));
        editor.tool = Tool::Arrow;
        assert!(!editor.nudge((1, 0), false));
    }

    #[test]
    fn a_mark_is_carried_taken_away_and_brought_back() {
        let mut editor = editor(Tool::Arrow);
        drag(&mut editor, (20.0, 20.0), (60.0, 20.0));
        editor.tool = Tool::Select;
        assert!(!drag(&mut editor, (40.0, 20.0), (41.0, 20.0)), "a press only chooses it");
        assert_eq!(editor.chosen().unwrap().from, (20.0, 20.0));
        assert!(drag(&mut editor, (40.0, 20.0), (50.0, 30.0)));
        assert_eq!(editor.document().marks()[0].from, (30.0, 30.0));
        assert!(editor.nudge((1, 0), false));
        assert_eq!(editor.document().marks()[0].from, (31.0, 30.0));
        assert!(editor.remove_chosen() && editor.document().marks().is_empty());
        assert!(!editor.remove_chosen());
        editor.undo();
        assert_eq!(editor.document().marks()[0].from, (31.0, 30.0));
        editor.undo();
        editor.undo();
        assert_eq!(editor.document().marks()[0].from, (20.0, 20.0));
        editor.redo();
        assert_eq!(editor.document().marks()[0].from, (30.0, 30.0));
        // beside every mark the press is for the region again
        editor.press((40.0, 60.0), 4);
        assert!(editor.chosen().is_none());
    }

    #[test]
    fn a_text_and_a_hidden_part_are_taken_from_within() {
        let mut editor = editor(Tool::Blur);
        drag(&mut editor, (20.0, 20.0), (60.0, 50.0));
        editor.tool = Tool::Text;
        editor.press((20.0, 60.0), 4);
        editor.type_text("here".to_owned());
        editor.finish_typing();
        editor.tool = Tool::Select;
        for (at, index) in [((40.0, 35.0), 0), ((30.0, 68.0), 1)] {
            editor.press(at, 2);
            assert_eq!(editor.chosen(), Some(editor.document().marks()[index].clone()));
            editor.release(at);
        }
        assert!(editor.unchoose() && !editor.unchoose());
    }

    #[test]
    fn a_slip_leaves_nothing() {
        let mut editor = editor(Tool::Arrow);
        assert!(!drag(&mut editor, (20.0, 20.0), (22.0, 21.0)));
        assert!(!editor.document().can_undo());
    }

    #[test]
    fn an_edge_is_pulled_with_any_tool_and_can_be_undone() {
        let mut editor = editor(Tool::Arrow);
        assert!(drag(&mut editor, (100.0, 40.0), (70.0, 40.0)));
        assert_eq!(editor.frame(), Area { left: 0, top: 0, width: 70, height: 80 });
        editor.undo();
        assert_eq!(editor.frame().width, 100);
    }

    #[test]
    fn a_text_is_kept_when_the_hand_goes_on_elsewhere() {
        let mut editor = editor(Tool::Text);
        editor.press((30.0, 30.0), 4);
        editor.type_text("Nút lệch".into());
        editor.press((50.0, 50.0), 4);
        assert_eq!(editor.document().marks()[0].shape, Shape::Text("Nút lệch".into()));
        assert_eq!(editor.typing().map(|t| t.at), Some((50.0, 50.0)));
        assert!(!editor.finish_typing());
    }
}
