//! The hand on a sheet: which tool it holds, and what a press, a drag and a release do with it. It knows nothing of the window.

use am_tokens::window::INK;
use kurbo::{Point, Rect, Vec2};

use super::align::{snap_moved, snap_point, to_grid, Guide};
use super::along::{carried, notes_on};
use super::mark::{
    block_at, block_between, ArrowLook, Colour, HideLook, Kind, Mark, PictureLook, ShapeLook, Sign, StressLook, Style,
    TextLook, Whole, WORDS_ROOM,
};
use super::scene::{sign_size, text_size, Writer};
use super::sheet::{Id, Sheet};
use crate::reshape::{Block, Manner, Side};

/// Something shorter than this was a slip of the mouse, in pixels of the picture.
const SLIP: f64 = 4.0;
/// Straight lines are held to steps of 15 degrees.
const STEP: f64 = std::f64::consts::PI / 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Chooses, moves and changes marks.
    #[default]
    Choose,
    /// Moves the view, not the marks.
    View,
    Shape,
    Arrow,
    Pen,
    Text,
    Sign,
    Hide,
    Stress,
    Fill,
    /// Takes a colour from the picture.
    Pipette,
    Crop,
}

/// What the tool for shapes draws. A line is one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeTool {
    Shape(ShapeLook),
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PenTool {
    #[default]
    Pen,
    Highlighter,
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SignTool {
    #[default]
    Numbers,
    Letters,
    Bubble,
    Emoji,
}

/// What stands in a new bubble, until something is written there.
pub const EXAMPLE: &str = "!";

/// The look each tool used last, which it draws next.
#[derive(Debug, Clone, PartialEq)]
pub struct Looks {
    pub shape: ShapeTool,
    pub arrow: ArrowLook,
    pub pen: PenTool,
    /// The highlighter has a colour of its own, as one that is held in the hand.
    pub highlighter: Colour,
    pub text: TextLook,
    pub sign: SignTool,
    pub emoji: String,
    pub hide: HideLook,
    pub stress: StressLook,
}

impl Default for Looks {
    fn default() -> Self {
        Self {
            shape: ShapeTool::Shape(ShapeLook::default()),
            arrow: ArrowLook::default(),
            pen: PenTool::default(),
            highlighter: Colour::of(INK.pen_yellow),
            text: TextLook::default(),
            sign: SignTool::default(),
            emoji: "👀".to_owned(),
            hide: HideLook::default(),
            stress: StressLook::default(),
        }
    }
}

/// The keys that are held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
    /// Square, round, straight or in steps; with a press it adds to what is chosen.
    pub shift: bool,
    /// From the middle; also no guide lines.
    pub alt: bool,
}

/// What a mark catches on while it is moved.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Catching {
    /// It goes wherever the pointer goes.
    Off,
    /// The edges and middles of other marks, and equal gaps.
    #[default]
    Lines,
    /// A grid with so many pixels from one line to the next.
    Grid(f64),
}

impl Catching {
    /// The key turns it round for one drag: what catches goes freely, and what goes freely catches.
    fn with(self, held: Held) -> Self {
        match self {
            Self::Off if held.alt => Self::Lines,
            Self::Lines | Self::Grid(_) if held.alt => Self::Off,
            now => now,
        }
    }

    #[must_use]
    pub fn grid(self) -> Option<f64> {
        if let Self::Grid(step) = self {
            Some(step)
        } else {
            None
        }
    }
}

/// What of a chosen mark was taken hold of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    Side(Side),
    Turn,
    From,
    To,
    Bend,
}

#[derive(Debug, Clone)]
enum Hold {
    /// A new mark grows from here.
    Drawing {
        id: Id,
        from: Point,
    },
    Pen {
        id: Id,
    },
    Erasing,
    Moving {
        from: Point,
        before: Vec<(Id, Mark)>,
        bounds: Rect,
    },
    Pulling {
        id: Id,
        handle: Handle,
        before: Mark,
        from: Point,
        /// What was drawn on it, when it is a picture.
        notes: Vec<(Id, Mark)>,
    },
    /// Several marks are pulled by the frame around them.
    Together {
        handle: Handle,
        from: Point,
        before: Vec<(Id, Mark)>,
        /// The frame as it was, and as it is now.
        frame: Block,
        now: Block,
    },
    /// A rectangle over the sheet, for all that lies in it.
    Band {
        from: Point,
        to: Point,
    },
}

/// Words that are being typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Typing {
    pub id: Id,
    pub text: String,
    /// It was added for these words, so it goes when none are typed.
    fresh: bool,
}

/// What the window has to do after a press.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Asked {
    Nothing,
    /// Show the field for words over the mark that is being typed.
    Type,
    /// Tell the colour of the picture at this place.
    Colour(Point),
    /// Move the view with the mouse.
    View,
}

#[derive(Debug, Clone, Default)]
pub struct Hand {
    pub sheet: Sheet,
    pub looks: Looks,
    /// How the next mark looks.
    pub style: Style,
    pub catching: Catching,
    tool: Tool,
    /// The tool that waits while a colour is taken or the picture is cut.
    waiting: Tool,
    hold: Option<Hold>,
    typing: Option<Typing>,
    guides: Vec<Guide>,
}

impl Hand {
    #[must_use]
    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// A hand that draws the same way on an empty sheet, with the same tool.
    #[must_use]
    pub fn fresh(&self) -> Self {
        let tool = if self.tool == Tool::Crop { self.waiting } else { self.tool };
        let mut hand = Self { tool, ..Self::default() };
        hand.draw_like(self);
        hand
    }

    /// Takes over how another hand draws; what is drawn and the tool stay.
    pub fn draw_like(&mut self, other: &Self) {
        self.looks.clone_from(&other.looks);
        (self.style, self.catching) = (other.style, other.catching);
    }

    /// The tool to go on with after one that is needed only for a moment.
    #[must_use]
    pub fn waiting(&self) -> Tool {
        self.waiting
    }

    /// Takes a tool. What was typed is kept, and nothing is chosen any more.
    pub fn take(&mut self, tool: Tool, writer: &dyn Writer) {
        self.finish_typing(writer);
        if !matches!(self.tool, Tool::Pipette | Tool::Crop) {
            self.waiting = self.tool;
        }
        self.tool = tool;
        self.hold = None;
        self.guides.clear();
        self.sheet.choose([]);
    }

    /// The lines what is being moved stands on.
    #[must_use]
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }

    /// The rectangle that is dragged over the sheet to choose what lies in it.
    #[must_use]
    pub fn band(&self) -> Option<Rect> {
        match &self.hold {
            Some(Hold::Band { from, to }) => Some(Rect::from_points(*from, *to)),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.hold.is_some()
    }

    #[must_use]
    pub fn typing(&self) -> Option<&Typing> {
        self.typing.as_ref()
    }

    // ---- words ----

    pub fn type_words(&mut self, text: String, writer: &dyn Writer) {
        let Some(typing) = self.typing.as_mut() else { return };
        typing.text.clone_from(&text);
        let id = typing.id;
        self.sheet.change(id, |mark| with_words(mark, text, writer));
    }

    /// Whether words were typed. A mark without any goes.
    pub fn finish_typing(&mut self, _: &dyn Writer) -> bool {
        let Some(typing) = self.typing.take() else { return false };
        if typing.text.trim().is_empty() {
            self.sheet.choose([typing.id]);
            self.sheet.remove_chosen();
            if typing.fresh {
                // it was there only for a moment: there is nothing to go back to
                self.sheet.give_up();
                return false;
            }
        }
        self.sheet.end();
        true
    }

    /// Opens the words of a mark again, as a double click does.
    pub fn open_words(&mut self, id: Id) -> bool {
        let words = match self.sheet.get(id).map(|mark| &mark.kind) {
            Some(Kind::Text { text, .. } | Kind::Sign { sign: Sign::Bubble(text), .. }) => text.clone(),
            _ => return false,
        };
        self.hold = None;
        self.sheet.choose([id]);
        self.sheet.begin();
        self.typing = Some(Typing { id, text: words, fresh: false });
        true
    }

    // ---- the mouse ----

    fn place(&self, at: Point, held: Held) -> Point {
        match self.catching.with(held).grid() {
            Some(step) => to_grid(at, step),
            None => at,
        }
    }

    /// `reach` is how near a press has to be to a mark, in pixels of the picture.
    pub fn press(&mut self, at: Point, held: Held, reach: f64, writer: &dyn Writer) -> Asked {
        self.guides.clear();
        let makes =
            matches!(self.tool, Tool::Shape | Tool::Arrow | Tool::Text | Tool::Sign | Tool::Hide | Tool::Stress);
        if let Some(id) = self.typing.as_ref().map(|typing| typing.id) {
            let wrote = self.finish_typing(writer);
            self.sheet.choose([]);
            if self.tool == Tool::Text {
                // the press beside words is done with them. They stay chosen, to be moved or resized; the next one begins new ones
                if wrote && self.sheet.get(id).is_some() {
                    self.sheet.choose([id]);
                }
                return Asked::Nothing;
            }
        } else if makes && self.sheet.at(at, reach).is_some_and(|id| self.sheet.chosen().contains(&id)) {
            // what was just drawn can be put right without another tool
            self.start_moving(at);
            return Asked::Nothing;
        }
        let place = self.place(at, held);
        match self.tool {
            Tool::Choose => self.press_choose(at, held, reach),
            Tool::View => return Asked::View,
            Tool::Pipette => return Asked::Colour(at),
            Tool::Fill => {
                self.sheet.fill(at, self.style);
            }
            Tool::Crop => {}
            Tool::Pen if self.looks.pen == PenTool::Eraser => {
                self.sheet.begin();
                self.sheet.erase(at, reach);
                self.hold = Some(Hold::Erasing);
            }
            Tool::Pen => {
                self.sheet.begin();
                let highlighter = self.looks.pen == PenTool::Highlighter;
                let id = self.sheet.add(Mark::new(Kind::Pen { highlighter, points: vec![at] }, self.next_style()));
                self.sheet.choose([]);
                self.hold = Some(Hold::Pen { id });
            }
            Tool::Text => {
                self.sheet.begin();
                let size = text_size(writer, " ", &self.style);
                let kind = Kind::Text { look: self.looks.text, text: String::new(), block: block_at(place, size) };
                let id = self.sheet.add(Mark::new(kind, self.style));
                self.typing = Some(Typing { id, text: String::new(), fresh: true });
                return Asked::Type;
            }
            Tool::Sign => {
                // a press on one that is there means that one: to move it, or to write in it with the next press
                let sign = |id: &Id| matches!(self.sheet.get(*id).map(|mark| &mark.kind), Some(Kind::Sign { .. }));
                match self.sheet.at(at, reach).filter(sign) {
                    Some(id) => {
                        self.sheet.choose([id]);
                        self.start_moving(at);
                    }
                    None => self.put_sign(at),
                }
            }
            Tool::Shape | Tool::Arrow | Tool::Hide | Tool::Stress => {
                self.sheet.begin();
                let id = self.sheet.add(Mark::new(self.new_kind(place, place), self.style));
                self.hold = Some(Hold::Drawing { id, from: place });
            }
        }
        Asked::Nothing
    }

    fn press_choose(&mut self, at: Point, held: Held, reach: f64) {
        let Some(id) = self.sheet.at(at, reach) else {
            if !held.shift {
                self.sheet.choose([]);
            }
            self.hold = Some(Hold::Band { from: at, to: at });
            return;
        };
        if held.shift {
            self.sheet.choose_also(id);
        } else if !self.sheet.chosen().contains(&id) {
            self.sheet.choose([id]);
        }
        self.start_moving(at);
    }

    /// What was drawn on these pictures.
    fn notes(&self, pictures: &[Id]) -> Vec<(Id, Mark)> {
        let notes = notes_on(self.sheet.items(), pictures).into_iter();
        notes.filter_map(|(note, _)| Some((note, self.sheet.get(note)?.clone()))).collect()
    }

    fn start_moving(&mut self, from: Point) {
        let before: Vec<(Id, Mark)> =
            self.sheet.chosen().iter().filter_map(|id| Some((*id, self.sheet.get(*id)?.clone()))).collect();
        let bounds = before.iter().map(|(_, mark)| mark.bounds()).reduce(|a, b| a.union(b));
        if let Some(bounds) = bounds {
            let mut before = before;
            before.extend(self.notes(self.sheet.chosen()));
            self.sheet.begin();
            self.hold = Some(Hold::Moving { from, before, bounds });
        }
    }

    fn put_sign(&mut self, at: Point) {
        let count = |wanted: fn(&Sign) -> bool| {
            let same = self
                .sheet
                .items()
                .iter()
                .filter(|item| matches!(&item.mark.kind, Kind::Sign { sign, .. } if wanted(sign)));
            u32::try_from(same.count()).unwrap_or(u32::MAX).saturating_add(1)
        };
        let sign = match self.looks.sign {
            SignTool::Numbers => Sign::Number(count(|sign| matches!(sign, Sign::Number(_)))),
            SignTool::Letters => Sign::Letter(count(|sign| matches!(sign, Sign::Letter(_)))),
            SignTool::Bubble => Sign::Bubble(EXAMPLE.to_owned()),
            SignTool::Emoji => Sign::Emoji(self.looks.emoji.clone()),
        };
        let size = sign_size(self.style.words);
        self.sheet.add(Mark::new(Kind::Sign { sign, block: Block { middle: at, size, angle: 0.0 } }, self.style));
        // the next press puts the next one
        self.sheet.choose([]);
    }

    /// What the tool draws between two places.
    fn new_kind(&self, from: Point, to: Point) -> Kind {
        match self.tool {
            Tool::Arrow => {
                let bend = (self.looks.arrow == ArrowLook::Curved).then(|| {
                    let way = to - from;
                    // a fifth of its length to the side
                    from + way / 2.0 + Vec2::new(-way.y, way.x) / 5.0
                });
                Kind::Arrow { look: self.looks.arrow, from, to, bend }
            }
            Tool::Hide => Kind::Hide { look: self.looks.hide, block: block_between(from, to) },
            Tool::Stress => Kind::Stress { look: self.looks.stress, block: block_between(from, to) },
            _ => match self.looks.shape {
                ShapeTool::Line => Kind::Line { from, to },
                ShapeTool::Shape(look) => Kind::Shape { look, block: block_between(from, to) },
            },
        }
    }

    /// The frame around several chosen marks, with which all of them are turned and resized. It turns along while it is pulled, and
    /// stands straight around them again afterwards. `None` when one of them is held fast.
    pub fn common(&self) -> Option<Block> {
        if let Some(Hold::Together { now, .. }) = &self.hold {
            return Some(*now);
        }
        let chosen: Vec<&Mark> = self.sheet.chosen().iter().filter_map(|id| self.sheet.get(*id)).collect();
        if chosen.len() < 2 || chosen.iter().any(|mark| mark.fast) {
            return None;
        }
        let bounds = chosen.into_iter().map(Mark::bounds).reduce(|a, b| a.union(b))?;
        Some(Block { middle: bounds.center(), size: bounds.size(), angle: 0.0 })
    }

    /// The same for the frame: where it is now, and what that makes of the marks.
    fn pulled_together(frame: &Block, handle: Handle, from: Point, at: Point, held: Held) -> (Block, Whole) {
        let Handle::Side(side) = handle else {
            let now = frame.turned_by(from, at, held.shift);
            return (now, Whole::Turned { middle: frame.middle, angle: now.angle });
        };
        let pulled = frame.pulled(side, at, Manner { same_ratio: true, from_middle: held.alt });
        let (new, was) = (pulled.block.size, frame.size);
        let factor = if was.width > was.height { new.width / was.width } else { new.height / was.height };
        // pulled over its own corner it would stand on its head, and that is never meant
        if pulled.mirrored != (false, false) || factor * was.width.max(was.height) < SLIP {
            return (*frame, Whole::Scaled { fixed: frame.middle, factor: 1.0 });
        }
        let fixed = if held.alt { frame.middle } else { frame.handle(Side { across: -side.across, down: -side.down }) };
        (pulled.block, Whole::Scaled { fixed, factor })
    }

    /// Takes hold of a handle of the chosen mark, or of the frame around several.
    pub fn grab(&mut self, handle: Handle, at: Point) {
        if let Some(frame) = self.common() {
            let ids = self.sheet.chosen().to_vec();
            let mut before: Vec<(Id, Mark)> =
                ids.iter().filter_map(|id| Some((*id, self.sheet.get(*id)?.clone()))).collect();
            before.extend(self.notes(&ids));
            self.sheet.begin();
            self.hold = Some(Hold::Together { handle, from: at, before, frame, now: frame });
            return;
        }
        let Some((id, before)) = self.sheet.only_chosen().map(|(id, mark)| (id, mark.clone())) else { return };
        self.sheet.begin();
        let notes = self.notes(&[id]);
        self.hold = Some(Hold::Pulling { id, handle, before, from: at, notes });
    }

    pub fn move_to(&mut self, at: Point, held: Held, reach: f64, writer: &dyn Writer) {
        let Some(mut under_way) = self.hold.take() else { return };
        self.guides.clear();
        match &mut under_way {
            Hold::Drawing { id, from } => {
                let to = self.drawn_to(*from, at, held);
                let from = if held.alt { *from + (*from - to) } else { *from };
                let kind = self.new_kind(from, to);
                self.sheet.change(*id, |mark| Mark { kind, ..mark.clone() });
            }
            Hold::Pen { id } => self.sheet.change(*id, |mark| {
                let mut mark = mark.clone();
                if let Kind::Pen { points, .. } = &mut mark.kind {
                    if held.shift {
                        // a straight stroke from its beginning
                        points.truncate(1);
                    }
                    if points.last() != Some(&at) {
                        points.push(at);
                    }
                }
                mark
            }),
            Hold::Erasing => {
                self.sheet.erase(at, reach);
            }
            Hold::Moving { from, before, bounds } => {
                let mut way = at - *from;
                if held.shift {
                    // straight along the longer of the two ways
                    way = if way.x.abs() > way.y.abs() { Vec2::new(way.x, 0.0) } else { Vec2::new(0.0, way.y) };
                }
                if way.hypot() > 0.0 {
                    match self.catching.with(held) {
                        Catching::Off => {}
                        Catching::Grid(step) => way = to_grid(bounds.origin() + way, step) - bounds.origin(),
                        Catching::Lines => {
                            let snap = snap_moved(*bounds + way, &self.sheet.others(), reach);
                            way += snap.way;
                            self.guides = snap.guides;
                        }
                    }
                }
                for (id, before) in before.iter() {
                    self.sheet.change(*id, |_| before.moved(way));
                }
            }
            Hold::Pulling { id, handle, before, from, notes } => {
                let id = *id;
                let after = self.pulled(before, *handle, *from, at, held, reach, writer);
                for (note, was) in notes.iter() {
                    self.sheet.change(*note, |_| carried(was, before, &after));
                }
                self.sheet.change(id, |_| after);
            }
            Hold::Together { handle, from, before, frame, now } => {
                let (after, whole) = Self::pulled_together(frame, *handle, *from, at, held);
                *now = after;
                for (id, was) in before.iter() {
                    let mut mark = was.along(&whole);
                    if matches!(was.kind, Kind::Text { .. } | Kind::Sign { .. })
                        && matches!(whole, Whole::Scaled { .. })
                    {
                        // letters are as large as whole numbers say, so the room around them is measured anew
                        let middle = mark.block().map(|block| block.middle);
                        mark.style.words = (was.style.words * whole.factor()).round().clamp(WORDS_ROOM.0, WORDS_ROOM.1);
                        mark = measured(mark, writer);
                        if let Some((block, middle)) = mark.block().zip(middle) {
                            mark = mark.with_block(Block { middle, ..block });
                        }
                    }
                    self.sheet.change(*id, |_| mark);
                }
            }
            Hold::Band { to, .. } => *to = at,
        }
        self.hold = Some(under_way);
    }

    /// Where a new mark reaches to.
    fn drawn_to(&self, from: Point, at: Point, held: Held) -> Point {
        let to = self.place(at, held);
        if !held.shift {
            return to;
        }
        let way = to - from;
        let line = self.tool == Tool::Arrow || self.tool == Tool::Shape && self.looks.shape == ShapeTool::Line;
        if line {
            return from + Vec2::from_angle((way.atan2() / STEP).round() * STEP) * way.hypot();
        }
        let side = way.x.abs().max(way.y.abs());
        from + Vec2::new(side.copysign(way.x), side.copysign(way.y))
    }

    #[allow(clippy::too_many_arguments, reason = "each is a part of one movement")]
    fn pulled(
        &mut self,
        before: &Mark,
        handle: Handle,
        from: Point,
        at: Point,
        held: Held,
        reach: f64,
        writer: &dyn Writer,
    ) -> Mark {
        let mut mark = before.clone();
        let mut to = self.place(at, held);
        // a turned one does not stand on upright and level lines
        let straight = before.block().is_none_or(|block| block.angle == 0.0);
        if self.catching.with(held) == Catching::Lines && straight && handle != Handle::Turn {
            let snap = snap_point(at, &self.sheet.others(), reach);
            to = at + snap.way;
            self.guides = snap.guides;
        }
        match (&mut mark.kind, handle) {
            (
                Kind::Line { from: start, to: end } | Kind::Arrow { from: start, to: end, .. },
                Handle::From | Handle::To,
            ) => {
                let (moved, fixed) = if handle == Handle::From { (start, *end) } else { (end, *start) };
                if held.shift {
                    let way = to - fixed;
                    to = fixed + Vec2::from_angle((way.atan2() / STEP).round() * STEP) * way.hypot();
                }
                *moved = to;
            }
            (Kind::Arrow { bend, .. }, Handle::Bend) => *bend = Some(at),
            (_, Handle::Turn) => {
                if let Some(block) = before.block() {
                    return mark.with_block(block.turned_by(from, at, held.shift));
                }
            }
            (Kind::Text { .. } | Kind::Sign { .. }, Handle::Side(side)) => {
                return resized_words(before, side, at - from, writer);
            }
            (_, Handle::Side(side)) => {
                if let Some(block) = before.block() {
                    // a picture is not squeezed, unless it is asked for
                    let picture = matches!(before.kind, Kind::Picture { .. }) && side.across != 0 && side.down != 0;
                    let manner = Manner { same_ratio: held.shift != picture, from_middle: held.alt };
                    let pulled = block.pulled(side, to, manner);
                    if let Kind::Picture { flipped, tipped, .. } = &mut mark.kind {
                        (*flipped, *tipped) = (*flipped != pulled.mirrored.0, *tipped != pulled.mirrored.1);
                    }
                    return mark.with_block(pulled.block);
                }
            }
            _ => {}
        }
        mark
    }

    pub fn release(&mut self, writer: &dyn Writer) {
        self.guides.clear();
        match self.hold.take() {
            Some(Hold::Drawing { id, .. }) => {
                let slip = self.sheet.get(id).is_none_or(|mark| {
                    let bounds = mark.bounds();
                    bounds.width().hypot(bounds.height()) < SLIP
                });
                if slip {
                    self.sheet.give_up();
                } else {
                    self.sheet.end();
                    // the new mark is chosen, so it can be changed at once, and the tool stays in hand for the next one
                    self.sheet.choose([id]);
                }
            }
            Some(Hold::Band { from, to }) => {
                let inside = self.sheet.within(Rect::from_points(from, to));
                let already = self.sheet.chosen().to_vec();
                self.sheet.choose(already.into_iter().chain(inside));
            }
            Some(_) => self.sheet.end(),
            None => {}
        }
        let _ = writer;
    }

    /// Lets go of what is half done, else of what is chosen, else of the tool. Whether there was any of it.
    pub fn escape(&mut self, writer: &dyn Writer) -> bool {
        if self.typing.is_some() {
            self.finish_typing(writer);
        } else if self.hold.take().is_some() {
            self.guides.clear();
            self.sheet.give_up();
        } else if !self.sheet.chosen().is_empty() {
            self.sheet.choose([]);
        } else if self.tool != Tool::Choose {
            self.tool = Tool::Choose;
        } else {
            return false;
        }
        true
    }

    // ---- what is in hand ----

    /// How the mark looks that is drawn next.
    #[must_use]
    pub fn next_style(&self) -> Style {
        if self.highlights() {
            Style { colour: self.looks.highlighter, ..self.style }
        } else {
            self.style
        }
    }

    fn highlights(&self) -> bool {
        self.tool == Tool::Pen && self.looks.pen == PenTool::Highlighter
    }

    /// Gives what is chosen another look, or the next mark when nothing is.
    pub fn restyle(&mut self, change: impl Fn(&mut Style), writer: &dyn Writer) {
        let mut next = self.next_style();
        change(&mut next);
        if self.highlights() {
            self.looks.highlighter = next.colour;
            next.colour = self.style.colour;
        }
        self.style = next;
        self.sheet.change_chosen(|mark| {
            let mut mark = mark.clone();
            let before = mark.style;
            change(&mut mark.style);
            let now = mark.style;
            #[allow(clippy::float_cmp, reason = "it was changed or it was not")]
            let same = (now.words, now.typeface, now.align) == (before.words, before.typeface, before.align);
            if same {
                mark
            } else {
                measured(mark, writer)
            }
        });
    }

    /// Changes the kind of look of what is chosen, such as a box into an ellipse.
    pub fn relook(&mut self, change: impl Fn(&mut Kind), writer: &dyn Writer) {
        self.sheet.change_chosen(|mark| {
            let mut mark = mark.clone();
            change(&mut mark.kind);
            if matches!(mark.kind, Kind::Text { .. }) {
                measured(mark, writer)
            } else {
                mark
            }
        });
    }

    /// The look of pictures, which no tool draws.
    pub fn frame_pictures(&mut self, look: PictureLook) {
        self.sheet.change_chosen(|mark| {
            let mut mark = mark.clone();
            if let Kind::Picture { look: old, .. } = &mut mark.kind {
                *old = look;
            }
            mark
        });
    }
}

/// The mark with other words; its block grows from the upper left corner.
fn with_words(mark: &Mark, words: String, writer: &dyn Writer) -> Mark {
    let mut mark = mark.clone();
    match &mut mark.kind {
        Kind::Text { text, .. } | Kind::Sign { sign: Sign::Bubble(text), .. } => *text = words,
        _ => return mark,
    }
    measured(mark, writer)
}

/// The mark as large as its words are now. The upper left corner stays, also when it is turned.
fn measured(mark: Mark, writer: &dyn Writer) -> Mark {
    let size = match &mark.kind {
        // an empty field is as high as one with a letter
        Kind::Text { text, .. } => text_size(writer, if text.is_empty() { " " } else { text }, &mark.style),
        Kind::Sign { .. } => sign_size(mark.style.words),
        _ => return mark,
    };
    let Some(block) = mark.block() else { return mark };
    let corner = Side { across: -1, down: -1 };
    let new = Block { size, ..block };
    let shift = block.handle(corner) - new.handle(corner);
    mark.with_block(Block { middle: new.middle + shift, ..new })
}

/// Pulling a corner makes the words so large that the corner stays under the pointer.
fn resized_words(before: &Mark, side: Side, way: Vec2, writer: &dyn Writer) -> Mark {
    let Some(block) = before.block() else { return before.clone() };
    let outwards = way.x * f64::from(side.across) + way.y * f64::from(side.down);
    let larger = 1.0 + outwards / (block.size.width + block.size.height).max(1.0);
    let mut mark = before.clone();
    // whole numbers, as they are typed
    mark.style.words = (before.style.words * larger).round().clamp(WORDS_ROOM.0, WORDS_ROOM.1);
    let mark = measured(mark, writer);
    // the opposite corner stays
    let fixed = Side { across: -side.across, down: -side.down };
    let Some(after) = mark.block() else { return mark };
    let shift = block.handle(fixed) - after.handle(fixed);
    mark.with_block(Block { middle: after.middle + shift, ..after })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::mark::Colour;
    use crate::drawing::scene::Writing;
    use kurbo::Size;

    /// Every letter is half as wide as it is high.
    struct Even;

    impl Writer for Even {
        fn write(&self, text: &str, height: f64) -> Writing {
            let longest = text.lines().map(|line| line.chars().count()).max().unwrap_or_default();
            let (longest, lines) = (u32::try_from(longest).unwrap(), u32::try_from(text.split('\n').count()).unwrap());
            let size = Size::new(f64::from(longest) * height / 2.0, f64::from(lines) * height);
            Writing { size, ..Writing::default() }
        }
    }

    const NONE: Held = Held { shift: false, alt: false };
    const SHIFT: Held = Held { shift: true, alt: false };

    fn hand(tool: Tool) -> Hand {
        let mut hand = Hand::default();
        hand.take(tool, &Even);
        hand
    }

    fn drag(hand: &mut Hand, from: (f64, f64), to: (f64, f64), held: Held) {
        hand.press(from.into(), held, 4.0, &Even);
        hand.move_to(Point::from(from).midpoint(to.into()), held, 4.0, &Even);
        hand.move_to(to.into(), held, 4.0, &Even);
        hand.release(&Even);
    }

    fn only(hand: &Hand) -> &Mark {
        let [item] = hand.sheet.items() else { panic!("{:?}", hand.sheet.items()) };
        &item.mark
    }

    #[test]
    fn a_new_mark_is_chosen_and_the_tool_stays_in_hand() {
        let mut hand = hand(Tool::Shape);
        drag(&mut hand, (10.0, 10.0), (60.0, 40.0), NONE);
        assert_eq!((hand.tool(), hand.sheet.chosen().len()), (Tool::Shape, 1));
        assert_eq!(only(&hand).bounds(), Rect::new(10.0, 10.0, 60.0, 40.0));
        hand.sheet.undo();
        assert!(hand.sheet.items().is_empty() && !hand.sheet.can_undo());
    }

    #[test]
    fn with_a_tool_in_hand_the_chosen_mark_is_moved_and_beside_it_a_new_one_is_drawn() {
        let mut hand = hand(Tool::Shape);
        drag(&mut hand, (0.0, 0.0), (40.0, 40.0), NONE);
        // by its line
        drag(&mut hand, (0.0, 20.0), (300.0, 20.0), NONE);
        assert_eq!(only(&hand).bounds(), Rect::new(300.0, 0.0, 340.0, 40.0));
        drag(&mut hand, (0.0, 100.0), (40.0, 140.0), NONE);
        assert_eq!((hand.sheet.items().len(), hand.tool()), (2, Tool::Shape));
    }

    #[test]
    fn a_press_beside_words_ends_them_and_the_next_one_begins_new_ones() {
        let mut hand = hand(Tool::Text);
        hand.press(Point::new(20.0, 30.0), NONE, 4.0, &Even);
        hand.type_words("one".into(), &Even);
        assert_eq!(hand.press(Point::new(300.0, 300.0), NONE, 4.0, &Even), Asked::Nothing);
        let id = hand.sheet.items()[0].id;
        assert!(hand.typing().is_none() && hand.sheet.chosen().contains(&id), "they can be moved and resized at once");
        assert_eq!(hand.press(Point::new(300.0, 300.0), NONE, 4.0, &Even), Asked::Type);
        assert_eq!(hand.sheet.items().len(), 2);
    }

    #[test]
    fn the_tool_before_a_colour_was_taken_waits_and_a_new_sheet_keeps_it() {
        let mut hand = hand(Tool::Arrow);
        hand.take(Tool::Pipette, &Even);
        assert!(matches!(hand.press(Point::ZERO, NONE, 4.0, &Even), Asked::Colour(_)));
        assert_eq!(hand.waiting(), Tool::Arrow);
        hand.take(Tool::Crop, &Even);
        assert_eq!((hand.waiting(), hand.fresh().tool()), (Tool::Arrow, Tool::Arrow));
    }

    #[test]
    fn catching_can_be_switched_off_and_a_key_turns_it_round() {
        let ends = |catching, held| {
            let mut hand = hand(Tool::Shape);
            drag(&mut hand, (0.0, 0.0), (40.0, 40.0), NONE);
            hand.take(Tool::Shape, &Even);
            drag(&mut hand, (200.0, 100.0), (240.0, 140.0), NONE);
            hand.catching = catching;
            // almost in line with the upper edge of the first one
            drag(&mut hand, (200.0, 120.0), (300.0, 22.0), held);
            hand.sheet.items()[1].mark.bounds().y0
        };
        let alt = Held { shift: false, alt: true };
        assert!(ends(Catching::Lines, NONE).abs() < 1e-9 && (ends(Catching::Lines, alt) - 2.0).abs() < 1e-9);
        assert!((ends(Catching::Off, NONE) - 2.0).abs() < 1e-9 && ends(Catching::Off, alt).abs() < 1e-9);
        assert!(ends(Catching::Grid(20.0), NONE).abs() < 1e-9);
    }

    #[test]
    fn a_slip_of_the_mouse_draws_nothing() {
        let mut hand = hand(Tool::Arrow);
        drag(&mut hand, (10.0, 10.0), (12.0, 11.0), NONE);
        assert!(hand.sheet.items().is_empty() && !hand.sheet.can_undo());
        assert_eq!(hand.tool(), Tool::Arrow, "the next try is meant to draw");
    }

    #[test]
    fn shift_makes_squares_and_straight_lines() {
        let mut square = hand(Tool::Shape);
        drag(&mut square, (0.0, 0.0), (50.0, 30.0), SHIFT);
        assert_eq!(only(&square).bounds(), Rect::new(0.0, 0.0, 50.0, 50.0));
        let mut line = hand(Tool::Arrow);
        drag(&mut line, (0.0, 0.0), (100.0, 4.0), SHIFT);
        assert!(only(&line).bounds().height() < 1e-9);
    }

    #[test]
    fn words_are_typed_opened_again_and_go_when_empty() {
        let mut hand = hand(Tool::Text);
        assert_eq!(hand.press(Point::new(20.0, 30.0), NONE, 4.0, &Even), Asked::Type);
        hand.type_words("Nút".into(), &Even);
        hand.type_words("Nút\nlệch".into(), &Even);
        assert!(hand.finish_typing(&Even));
        let id = hand.sheet.items()[0].id;
        assert!((only(&hand).bounds().x0 - 20.0).abs() < 1e-9 && (only(&hand).bounds().y0 - 30.0).abs() < 1e-9);
        hand.sheet.undo();
        assert!(hand.sheet.items().is_empty(), "all of the typing is one step");
        hand.sheet.redo();
        assert!(hand.open_words(id));
        assert_eq!(hand.typing().unwrap().text, "Nút\nlệch");
        hand.type_words(String::new(), &Even);
        hand.finish_typing(&Even);
        assert_eq!(hand.sheet.items(), []);
        hand.sheet.undo();
        assert!(matches!(&only(&hand).kind, Kind::Text { text, .. } if text == "Nút\nlệch"));
    }

    #[test]
    fn a_field_without_words_leaves_no_trace() {
        let mut hand = hand(Tool::Text);
        hand.press(Point::new(20.0, 30.0), NONE, 4.0, &Even);
        assert!(!hand.finish_typing(&Even));
        assert!(hand.sheet.items().is_empty() && !hand.sheet.can_undo());
    }

    #[test]
    fn several_are_chosen_with_a_rectangle_and_moved_together() {
        let mut hand = hand(Tool::Shape);
        for left in [0.0, 100.0] {
            hand.take(Tool::Shape, &Even);
            drag(&mut hand, (left, 0.0), (left + 40.0, 40.0), NONE);
        }
        hand.take(Tool::Choose, &Even);
        drag(&mut hand, (-20.0, -20.0), (300.0, 300.0), NONE);
        assert_eq!(hand.sheet.chosen().len(), 2);
        // by the line of the first one
        drag(&mut hand, (0.0, 20.0), (7.0, 520.0), NONE);
        let lefts: Vec<f64> = hand.sheet.items().iter().map(|item| item.mark.bounds().x0).collect();
        assert_eq!(lefts, [7.0, 107.0]);
        hand.sheet.undo();
        assert!((hand.sheet.items()[0].mark.bounds().y0).abs() < 1e-9);
    }

    #[test]
    fn several_are_turned_and_resized_by_the_frame_around_them() {
        let mut hand = hand(Tool::Shape);
        drag(&mut hand, (0.0, 0.0), (100.0, 100.0), NONE);
        drag(&mut hand, (300.0, 0.0), (400.0, 100.0), NONE);
        hand.take(Tool::Choose, &Even);
        assert_eq!(hand.common(), None, "one alone has handles of its own");
        let all: Vec<Id> = hand.sheet.items().iter().map(|item| item.id).collect();
        hand.sheet.choose(all.clone());
        let frame = hand.common().unwrap();
        assert_eq!((frame.middle, frame.size), (Point::new(200.0, 50.0), Size::new(400.0, 100.0)));
        // the lower right corner outwards: all of it twice as large, and the upper left corner stays
        let corner = Side { across: 1, down: 1 };
        hand.grab(Handle::Side(corner), Point::new(400.0, 100.0));
        hand.move_to(Point::new(800.0, 200.0), NONE, 5.0, &Even);
        hand.release(&Even);
        let blocks = |hand: &Hand| -> Vec<Block> {
            all.iter().map(|id| hand.sheet.get(*id).unwrap().block().unwrap()).collect()
        };
        assert_eq!(blocks(&hand)[1].middle, Point::new(700.0, 100.0));
        assert_eq!(blocks(&hand)[1].size, Size::new(200.0, 200.0));
        // a quarter round its middle: what lay at the right lies below
        hand.grab(Handle::Turn, Point::new(800.0, 100.0));
        hand.move_to(Point::new(400.0, 500.0), NONE, 5.0, &Even);
        assert!(hand.common().unwrap().angle > 1.0, "the frame turns along");
        hand.release(&Even);
        assert!(blocks(&hand)[1].middle.distance(Point::new(400.0, 400.0)) < 1e-6);
        assert!((blocks(&hand)[1].angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert_eq!(hand.common().unwrap().angle, 0.0, "and stands straight again");
        // one step back for each
        hand.sheet.undo();
        assert_eq!(blocks(&hand)[1].middle, Point::new(700.0, 100.0));
    }

    #[test]
    fn signs_count_on_and_the_tool_stays_in_hand() {
        let mut hand = hand(Tool::Sign);
        for left in [10.0, 90.0, 170.0] {
            hand.press(Point::new(left, 10.0), NONE, 4.0, &Even);
            hand.release(&Even);
        }
        let numbers: Vec<String> = hand
            .sheet
            .items()
            .iter()
            .map(|item| if let Kind::Sign { sign, .. } = &item.mark.kind { sign.text() } else { String::new() })
            .collect();
        assert_eq!((numbers, hand.tool()), (["1", "2", "3"].map(String::from).to_vec(), Tool::Sign));
    }

    #[test]
    fn a_corner_of_words_changes_their_size_and_the_opposite_one_stays() {
        let mut hand = hand(Tool::Text);
        hand.press(Point::new(100.0, 100.0), NONE, 4.0, &Even);
        hand.type_words("Lỗi".into(), &Even);
        hand.finish_typing(&Even);
        let id = hand.sheet.items()[0].id;
        hand.sheet.choose([id]);
        let before = only(&hand).bounds();
        hand.grab(Handle::Side(Side { across: -1, down: -1 }), before.origin());
        hand.move_to(before.origin() - Vec2::new(30.0, 30.0), NONE, 4.0, &Even);
        hand.release(&Even);
        let after = only(&hand);
        assert!(after.style.words > Style::default().words && (after.bounds().x1 - before.x1).abs() < 1e-9);
        assert!((after.bounds().y1 - before.y1).abs() < 1e-9);
    }

    #[test]
    fn another_size_or_typeface_measures_the_words_again_and_a_colour_does_not_move_them() {
        let mut hand = hand(Tool::Text);
        hand.press(Point::new(100.0, 100.0), NONE, 4.0, &Even);
        hand.type_words("Lỗi".into(), &Even);
        hand.finish_typing(&Even);
        let before = only(&hand).bounds();
        hand.restyle(|style| style.colour = Colour([9, 9, 9]), &Even);
        assert_eq!(only(&hand).bounds(), before);
        hand.restyle(|style| style.words = 37.0, &Even);
        let after = only(&hand).bounds();
        assert!(after.height() > before.height() && (after.origin() - before.origin()).hypot() < 1e-9);
    }

    #[test]
    fn escape_goes_back_one_thing_after_the_other() {
        let mut hand = hand(Tool::Shape);
        drag(&mut hand, (0.0, 0.0), (50.0, 30.0), NONE);
        hand.press(Point::new(0.0, 15.0), NONE, 4.0, &Even);
        hand.move_to(Point::new(90.0, 90.0), NONE, 4.0, &Even);
        assert!(hand.escape(&Even), "the drag");
        assert!(only(&hand).bounds().x0.abs() < 1e-9);
        assert!(hand.escape(&Even), "the choice");
        assert!(hand.escape(&Even), "the tool");
        assert!(!hand.escape(&Even));
    }

    #[test]
    fn the_highlighter_keeps_a_colour_of_its_own() {
        let mut hand = Hand::default();
        hand.take(Tool::Pen, &Even);
        let pen = hand.next_style().colour;
        hand.looks.pen = PenTool::Highlighter;
        assert_ne!(hand.next_style().colour, pen);
        hand.restyle(|style| style.colour = Colour([9, 9, 9]), &Even);
        assert_eq!(hand.next_style().colour, Colour([9, 9, 9]));
        hand.looks.pen = PenTool::Pen;
        assert_eq!(hand.next_style().colour, pen);
    }

    #[test]
    fn the_eraser_takes_all_it_passes_in_one_step() {
        let mut hand = hand(Tool::Shape);
        for left in [0.0, 100.0, 200.0] {
            hand.take(Tool::Shape, &Even);
            drag(&mut hand, (left, 0.0), (left + 40.0, 40.0), NONE);
        }
        hand.take(Tool::Pen, &Even);
        hand.looks.pen = PenTool::Eraser;
        hand.press(Point::new(0.0, 20.0), NONE, 4.0, &Even);
        hand.move_to(Point::new(100.0, 20.0), NONE, 4.0, &Even);
        hand.release(&Even);
        assert_eq!(hand.sheet.items().len(), 1);
        hand.sheet.undo();
        assert_eq!(hand.sheet.items().len(), 3);
    }
}
