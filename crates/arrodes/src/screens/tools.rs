//! The tools for drawing, wherever they are used: on a picture, on a sheet, and on the screen while it is recorded.

use std::rc::Rc;
use std::sync::Arc;

use allied_gpui::{
    Button, FloatingCard, Icon, Look, Menu, MenuItem, MenuSeparator, NumberField, Segmented, Select, SizePicker,
    SliderRow, Swatches, Tone, ToolButton, Toolbar, ToolbarNote, ToolbarRule, ToolbarSeparator,
};
use am_tokens::window::PENS as INKS;
use arrodes_core::drawing::align::{Axis, Edge};
use arrodes_core::drawing::hand::{Hand, PenTool, ShapeTool, SignTool, Tool, EXAMPLE};
use arrodes_core::drawing::mark::{
    ArrowLook, Colour, HideLook, Kind, PictureLook, ShapeLook, Sign, StressLook, Style, TextLook, LINES, LINE_ROOM,
    WORDS, WORDS_ROOM,
};
use arrodes_core::drawing::scene::Writer;
use gpui_kit::{
    div, AnyElement, App, Context, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::ink::colour;
use super::support::{act, change};
use crate::words::Words;

/// The colours that are offered; any other can be mixed.
pub fn colours() -> [Colour; INKS.len()] {
    INKS.map(|(_, pen)| Colour::of(pen))
}

/// The little pictures that are offered as signs.
const EMOJI: [&str; 8] = ["👀", "👍", "👎", "✅", "❌", "⚠️", "🔥", "❓"];

/// What is open beside the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    More,
    Colour,
    /// The tools that have no place of their own in a narrow window.
    Tools,
}

/// A screen on which is drawn.
pub trait Drawn: Sized + 'static {
    fn hand(&self) -> &Hand;
    fn hand_mut(&mut self) -> &mut Hand;
    fn writer(&self) -> Arc<dyn Writer>;
    fn open(&mut self) -> &mut Option<Open>;
    /// What the bar says while nothing is in hand.
    fn nothing_in_hand(&self, words: Words) -> &'static str {
        words.nothing_chosen()
    }
    /// Whether there is room for everything about a mark beside the drawing; else a short menu has to do.
    fn has_details(&self) -> bool {
        false
    }
    /// Whether there is time to mix a colour. While something is recorded only the usual ones are offered.
    fn mixes_colours(&self) -> bool {
        true
    }
    /// Whether the window is large enough for a list of the usual sizes; else they are typed or gone through step by step.
    fn lists_sizes(&self) -> bool {
        true
    }
    /// Whether the bar has no room for every look and every colour side by side: then it shows the one that is used, and the others
    /// when they are asked for.
    fn is_narrow(&self) -> bool {
        false
    }
    /// Whether there is no room for the usual sizes beside the one that is typed.
    fn is_tight(&self) -> bool {
        self.is_narrow()
    }
    /// Something was drawn or changed.
    fn touched(&mut self, cx: &mut Context<'_, Self>);

    fn take(&mut self, tool: Tool, cx: &mut Context<'_, Self>) {
        let writer = self.writer();
        self.hand_mut().take(tool, &*writer);
        *self.open() = None;
        self.touched(cx);
    }

    fn restyle(&mut self, change: impl Fn(&mut Style), cx: &mut Context<'_, Self>) {
        let writer = self.writer();
        self.hand_mut().restyle(change, &*writer);
        self.touched(cx);
    }

    fn edit(&mut self, change: impl FnOnce(&mut Hand), cx: &mut Context<'_, Self>) {
        change(self.hand_mut());
        self.touched(cx);
    }
}

/// What the bar is about: the kind of the chosen mark, else the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum About {
    Shape,
    Arrow,
    Pen,
    Text,
    Sign,
    Hide,
    Stress,
    Picture,
    Fill,
    Pipette,
    View,
    Crop,
}

impl About {
    fn of(hand: &Hand) -> Option<Self> {
        if let Some((_, mark)) = hand.sheet.only_chosen() {
            return Some(match mark.kind {
                Kind::Shape { .. } | Kind::Line { .. } => Self::Shape,
                Kind::Arrow { .. } => Self::Arrow,
                Kind::Pen { .. } => Self::Pen,
                Kind::Text { .. } => Self::Text,
                Kind::Sign { .. } => Self::Sign,
                Kind::Hide { .. } => Self::Hide,
                Kind::Stress { .. } => Self::Stress,
                Kind::Picture { .. } => Self::Picture,
            });
        }
        Some(match hand.tool() {
            Tool::Choose => return None,
            Tool::View => Self::View,
            Tool::Shape => Self::Shape,
            Tool::Arrow => Self::Arrow,
            Tool::Pen => Self::Pen,
            Tool::Text => Self::Text,
            Tool::Sign => Self::Sign,
            Tool::Hide => Self::Hide,
            Tool::Stress => Self::Stress,
            Tool::Fill => Self::Fill,
            Tool::Pipette => Self::Pipette,
            Tool::Crop => Self::Crop,
        })
    }

    /// Whether there are marks of this kind, which can be chosen and taken away again.
    fn can_be_chosen(self) -> bool {
        !matches!(self, Self::Fill | Self::Pipette | Self::View | Self::Crop)
    }

    fn has_colour(self) -> bool {
        matches!(self, Self::Shape | Self::Arrow | Self::Pen | Self::Text | Self::Sign | Self::Fill)
    }

    fn looks(self, words: Words) -> Vec<&'static str> {
        match self {
            Self::Shape => {
                vec![words.boxed(), words.rounded(), words.filled(), words.ellipse(), words.line()]
            }
            Self::Arrow => vec![words.plain(), words.bold(), words.curved(), words.two_heads()],
            Self::Pen => vec![words.pen(), words.highlighter(), words.eraser()],
            Self::Text => vec![words.plain(), words.outlined(), words.with_ground(), words.rounded()],
            Self::Sign => vec!["1 2 3", "A B C", words.bubble(), "Emoji"],
            Self::Hide => vec![words.blur(), words.blocks(), words.black()],
            Self::Stress => vec![words.dim_the_rest(), words.dim_round(), words.magnifier()],
            Self::Picture => vec![words.plain(), words.framed(), words.shadow()],
            Self::Fill | Self::Pipette | Self::View | Self::Crop => Vec::new(),
        }
    }

    fn chosen(self, hand: &Hand) -> usize {
        let looks = &hand.looks;
        let one = hand.sheet.only_chosen().map(|(_, mark)| &mark.kind);
        match self {
            Self::Shape => match one {
                Some(Kind::Line { .. }) => SHAPES.len(),
                Some(Kind::Shape { look, .. }) => at(&SHAPES, *look),
                _ => match looks.shape {
                    ShapeTool::Shape(look) => at(&SHAPES, look),
                    ShapeTool::Line => SHAPES.len(),
                },
            },
            Self::Arrow => at(&ARROWS, if let Some(Kind::Arrow { look, .. }) = one { *look } else { looks.arrow }),
            Self::Pen => match one {
                Some(Kind::Pen { highlighter, .. }) => usize::from(*highlighter),
                _ => at(&PENS, looks.pen),
            },
            Self::Text => at(&TEXTS, if let Some(Kind::Text { look, .. }) = one { *look } else { looks.text }),
            Self::Sign => match one {
                Some(Kind::Sign { sign, .. }) => match sign {
                    Sign::Number(_) => 0,
                    Sign::Letter(_) => 1,
                    Sign::Bubble(_) => 2,
                    Sign::Emoji(_) => 3,
                },
                _ => at(&SIGNS, looks.sign),
            },
            Self::Hide => at(&HIDES, if let Some(Kind::Hide { look, .. }) = one { *look } else { looks.hide }),
            Self::Stress => at(&STRESSES, if let Some(Kind::Stress { look, .. }) = one { *look } else { looks.stress }),
            Self::Picture => match one {
                Some(Kind::Picture { look, .. }) => at(&PICTURES, *look),
                _ => 0,
            },
            Self::Fill | Self::Pipette | Self::View | Self::Crop => 0,
        }
    }

    /// Gives the chosen mark this look, and the tool as well, so that the next one has it too.
    fn relook(self, hand: &mut Hand, to: usize, writer: &dyn Writer) {
        match self {
            Self::Shape => {
                let tool = SHAPES.get(to).map_or(ShapeTool::Line, |look| ShapeTool::Shape(*look));
                hand.looks.shape = tool;
                hand.relook(|kind| *kind = reshaped(kind, tool), writer);
            }
            Self::Arrow => {
                let new = ARROWS[to];
                hand.looks.arrow = new;
                hand.relook(
                    |kind| {
                        if let Kind::Arrow { look, bend, from, to } = kind {
                            *look = new;
                            let (way, middle) = (*to - *from, from.midpoint(*to));
                            // a little beside the straight line, as a new one is drawn
                            let beside = middle + kurbo::Vec2::new(way.y, -way.x) / 5.0;
                            *bend = (new == ArrowLook::Curved).then(|| bend.unwrap_or(beside));
                        }
                    },
                    writer,
                );
            }
            Self::Pen => {
                hand.looks.pen = PENS[to];
                hand.relook(
                    |kind| {
                        if let Kind::Pen { highlighter, .. } = kind {
                            *highlighter = to == 1;
                        }
                    },
                    writer,
                );
            }
            Self::Text => {
                hand.looks.text = TEXTS[to];
                hand.relook(
                    |kind| {
                        if let Kind::Text { look, .. } = kind {
                            *look = TEXTS[to];
                        }
                    },
                    writer,
                );
            }
            Self::Sign => {
                hand.looks.sign = SIGNS[to];
                let emoji = hand.looks.emoji.clone();
                hand.relook(
                    |kind| {
                        if let Kind::Sign { sign, .. } = kind {
                            let number = if let Sign::Number(n) | Sign::Letter(n) = sign { *n } else { 1 };
                            *sign = match SIGNS[to] {
                                SignTool::Numbers => Sign::Number(number),
                                SignTool::Letters => Sign::Letter(number),
                                SignTool::Bubble => Sign::Bubble(EXAMPLE.to_owned()),
                                SignTool::Emoji => Sign::Emoji(emoji.clone()),
                            };
                        }
                    },
                    writer,
                );
            }
            Self::Hide => {
                hand.looks.hide = HIDES[to];
                hand.relook(
                    |kind| {
                        if let Kind::Hide { look, .. } = kind {
                            *look = HIDES[to];
                        }
                    },
                    writer,
                );
            }
            Self::Stress => {
                hand.looks.stress = STRESSES[to];
                hand.relook(
                    |kind| {
                        if let Kind::Stress { look, .. } = kind {
                            *look = STRESSES[to];
                        }
                    },
                    writer,
                );
            }
            Self::Picture => hand.frame_pictures(PICTURES[to]),
            Self::Fill | Self::Pipette | Self::View | Self::Crop => {}
        }
    }
}

const SHAPES: [ShapeLook; 4] = [ShapeLook::Box, ShapeLook::Rounded, ShapeLook::Filled, ShapeLook::Ellipse];
const ARROWS: [ArrowLook; 4] = [ArrowLook::Plain, ArrowLook::Bold, ArrowLook::Curved, ArrowLook::TwoHeads];
const PENS: [PenTool; 3] = [PenTool::Pen, PenTool::Highlighter, PenTool::Eraser];
const TEXTS: [TextLook; 4] = [TextLook::Plain, TextLook::Outlined, TextLook::Ground, TextLook::Rounded];
const SIGNS: [SignTool; 4] = [SignTool::Numbers, SignTool::Letters, SignTool::Bubble, SignTool::Emoji];
const HIDES: [HideLook; 3] = [HideLook::Blur, HideLook::Blocks, HideLook::Black];
const STRESSES: [StressLook; 3] = [StressLook::DimRest, StressLook::DimRound, StressLook::Magnifier];
const PICTURES: [PictureLook; 3] = [PictureLook::Plain, PictureLook::Framed, PictureLook::Shadow];

fn at<T: PartialEq + Copy>(all: &[T], one: T) -> usize {
    all.iter().position(|other| *other == one).unwrap_or_default()
}

/// A shape as another one, where it stands. A line goes from one corner of the room to the other.
fn reshaped(kind: &Kind, to: ShapeTool) -> Kind {
    match (kind, to) {
        (Kind::Shape { block, .. }, ShapeTool::Shape(look)) => Kind::Shape { look, block: *block },
        (Kind::Shape { block, .. }, ShapeTool::Line) => {
            let half = block.size.to_vec2() / 2.0;
            Kind::Line { from: block.middle - half, to: block.middle + half }
        }
        (Kind::Line { from, to }, ShapeTool::Shape(look)) => {
            Kind::Shape { look, block: arrodes_core::drawing::mark::block_between(*from, *to) }
        }
        _ => kind.clone(),
    }
}

/// A group of tools: its icon and its name.
pub fn group(tool: Tool, words: Words) -> (Icon, &'static str) {
    match tool {
        Tool::Choose => (Icon::Pointer, words.choose_and_move()),
        Tool::View => (Icon::Hand, words.move_the_view()),
        Tool::Shape => (Icon::Square, words.shape()),
        Tool::Arrow => (Icon::MoveUpRight, words.arrow()),
        Tool::Pen => (Icon::Pen, words.pen_and_eraser()),
        Tool::Text => (Icon::Text, words.text()),
        Tool::Sign => (Icon::ListOrdered, words.number_bubble_emoji()),
        Tool::Hide => (Icon::Blur, words.hide_what_is_private()),
        Tool::Stress => (Icon::SunDim, words.point_it_out()),
        Tool::Fill => (Icon::PaintBucket, words.fill_a_shape()),
        Tool::Pipette => (Icon::Pipette, words.take_a_colour()),
        Tool::Crop => (Icon::Crop, words.crop()),
    }
}

/// The button of a tool.
pub fn tool<T: Drawn>(view: &T, tool: Tool, words: Words, cx: &Context<'_, T>) -> ToolButton {
    let (icon, name) = group(tool, words);
    let take = act(cx, move |view: &mut T, _, cx| view.take(tool, cx));
    ToolButton::new(name, icon, name, take).pressed(view.hand().tool() == tool)
}

/// One of the pens, as a tool of its own.
pub fn pen_name(which: PenTool, words: Words) -> (Icon, &'static str) {
    match which {
        PenTool::Pen => (Icon::Pen, words.pen()),
        PenTool::Highlighter => (Icon::Highlighter, words.highlighter()),
        PenTool::Eraser => (Icon::Eraser, words.eraser()),
    }
}

pub fn pen<T: Drawn>(view: &T, which: PenTool, words: Words, cx: &Context<'_, T>) -> ToolButton {
    let (icon, name) = pen_name(which, words);
    let take = act(cx, move |view: &mut T, _, cx| {
        view.hand_mut().looks.pen = which;
        view.take(Tool::Pen, cx);
    });
    let hand = view.hand();
    ToolButton::new(name, icon, name, take).pressed(hand.tool() == Tool::Pen && hand.looks.pen == which)
}

/// One step back, one step forward.
pub fn history<T: Drawn>(view: &T, words: Words, cx: &Context<'_, T>) -> [ToolButton; 2] {
    let sheet = &view.hand().sheet;
    let undo = act(cx, |view: &mut T, _, cx| view.edit(|hand| hand.sheet.undo(), cx));
    let redo = act(cx, |view: &mut T, _, cx| view.edit(|hand| hand.sheet.redo(), cx));
    [
        ToolButton::new("undo", Icon::Undo2, words.undo(), undo).keys(["Ctrl", "Z"]).disabled(!sheet.can_undo()),
        ToolButton::new("redo", Icon::Redo, words.redo(), redo).keys(["Ctrl", "Y"]).disabled(!sheet.can_redo()),
    ]
}

/// Everything about what is in hand: the look, the colour, the size, and what else can be done with the chosen mark.
pub fn in_hand<T: Drawn>(view: &mut T, words: Words, cx: &Context<'_, T>) -> Toolbar {
    let open = *view.open();
    let view = &*view;
    let hand = view.hand();
    if hand.sheet.chosen().len() > 1 {
        return several(hand.sheet.chosen().len(), words, cx);
    }
    let Some(about) = About::of(hand) else {
        return Toolbar::new().child(ToolbarNote::new(view.nothing_in_hand(words)));
    };
    let one = hand.sheet.only_chosen().map(|(_, mark)| mark);
    let style = one.map_or_else(|| hand.next_style(), |mark| mark.style);
    let gap = Look::of(cx).density.inline_gap;
    let looks = about.looks(words);
    let bar = div().flex().items_center().gap(gap);
    // words give way, controls do not
    let mut bar = if looks.is_empty() { bar.min_w_0() } else { bar.flex_none() };
    bar = if looks.is_empty() {
        bar.child(ToolbarNote::new(group(hand.tool(), words).1))
    } else {
        let relook = change(cx, move |view: &mut T, to: &usize, _, cx| {
            let (to, writer) = (*to, view.writer());
            view.edit(|hand| about.relook(hand, to, &*writer), cx);
        });
        let chosen = about.chosen(hand);
        if view.is_narrow() {
            let width = Look::of(cx).part.field_narrow;
            bar.child(div().flex_none().w(width).child(Select::new("look", looks, chosen, relook)))
        } else {
            bar.child(Segmented::new("look", looks, chosen, relook))
        }
    };
    let emoji = match one.map(|mark| &mark.kind) {
        Some(Kind::Sign { sign: Sign::Emoji(emoji), .. }) => Some(emoji.clone()),
        None if about == About::Sign && hand.looks.sign == SignTool::Emoji => Some(hand.looks.emoji.clone()),
        _ => None,
    };
    let erases = about == About::Pen && one.is_none() && hand.looks.pen == PenTool::Eraser;
    if let Some(emoji) = emoji {
        bar = bar.child(ToolbarSeparator).child(all_emoji(&emoji, cx));
    } else if about.has_colour() && !erases {
        let known = colours().iter().position(|other| *other == style.colour);
        let names = words.colours();
        let mut swatches: Vec<(SharedString, Hsla)> =
            colours().into_iter().zip(names).map(|(of, name)| (name.into(), colour(of, 1.0))).collect();
        let narrow = view.is_narrow();
        if narrow {
            let name = known.map_or(words.own_colour().into(), |at| swatches[at].0.clone());
            swatches = vec![(name, colour(style.colour, 1.0))];
        }
        let pick = change(cx, move |view: &mut T, to: &usize, _, cx| {
            // the only one there is in use already
            if !narrow {
                let colour = colours()[*to];
                view.restyle(|style| style.colour = colour, cx);
            }
        });
        let own = act(cx, |view: &mut T, _, cx| toggle(view, Open::Colour, cx));
        let name = if narrow { words.other_colours() } else { words.own_colour() };
        let own = ToolButton::new("own-colour", Icon::Palette, name, own)
            .pressed(open == Some(Open::Colour) || known.is_none());
        bar = bar
            .child(ToolbarSeparator)
            .child(Swatches::new(swatches, if narrow { 0 } else { known.unwrap_or(INKS.len()) }, pick))
            .children(view.mixes_colours().then_some(own));
        if about != About::Fill {
            let worded = matches!(about, About::Text | About::Sign);
            bar = bar
                .child(ToolbarSeparator)
                .children((!worded && !view.is_tight()).then(|| thickness(&style, cx)))
                .child(size_in_numbers(view.lists_sizes(), worded, &style, words, cx));
        }
    }
    // what does not fit is reached with the wheel; a second row would push the drawing down
    let mut all = Toolbar::new().child(div().id("in-hand").flex().min_w_0().overflow_x_scroll().child(bar));
    // they are there before a mark is chosen as well: a bar that grows under the mouse moves everything around it
    if about.can_be_chosen() {
        let nothing = one.is_none();
        let remove = act(cx, |view: &mut T, _, cx| view.edit(|hand| hand.sheet.remove_chosen(), cx));
        let more = act(cx, |view: &mut T, _, cx| toggle(view, Open::More, cx));
        let (icon, name) = if view.has_details() {
            (Icon::Gear, words.everything_about())
        } else {
            (Icon::Ellipsis, words.more_about())
        };
        all = all
            .child(ToolbarSeparator)
            .child(ToolButton::new("remove", Icon::Trash, words.remove(), remove).disabled(nothing))
            .child(ToolButton::new("more", icon, name, more).pressed(open == Some(Open::More)).disabled(nothing));
    }
    all
}

fn all_emoji<T: Drawn>(now: &str, cx: &Context<'_, T>) -> Segmented {
    let chosen = EMOJI.iter().position(|other| *other == now).unwrap_or(EMOJI.len());
    let pick = change(cx, |view: &mut T, to: &usize, _, cx| {
        let (emoji, writer) = (EMOJI[*to].to_owned(), view.writer());
        view.edit(
            |hand| {
                hand.looks.emoji.clone_from(&emoji);
                hand.relook(
                    |kind| {
                        if let Kind::Sign { sign, .. } = kind {
                            *sign = Sign::Emoji(emoji.clone());
                        }
                    },
                    &*writer,
                );
            },
            cx,
        );
    });
    Segmented::new("emoji", EMOJI, chosen, pick)
}

fn toggle<T: Drawn>(view: &mut T, what: Open, cx: &mut Context<'_, T>) {
    let open = view.open();
    *open = if *open == Some(what) { None } else { Some(what) };
    cx.notify();
}

/// The four usual lines, to be seen before they are chosen. One between them has its number only.
fn thickness<T: Drawn>(now: &Style, cx: &Context<'_, T>) -> SizePicker {
    let pick = change(cx, |view: &mut T, to: &usize, _, cx| {
        let line = LINES[*to];
        view.restyle(|style| style.line = line, cx);
    });
    #[allow(clippy::cast_possible_truncation, reason = "a line is a few pixels wide")]
    let lines = LINES[..4].iter().map(|line| Pixels::from(*line as f32));
    let chosen = LINES[..4].iter().position(|line| (line - now.line).abs() < 0.5).unwrap_or(usize::MAX);
    SizePicker::lines("size", lines, chosen, pick)
}

/// How thick the lines or how high the words are, as a number.
fn size_in_numbers<T: Drawn>(lists: bool, worded: bool, now: &Style, words: Words, cx: &Context<'_, T>) -> NumberField {
    let set = change(cx, move |view: &mut T, to: &f32, _, cx| {
        let to = f64::from(*to);
        view.restyle(|style| *(if worded { &mut style.words } else { &mut style.line }) = to, cx);
    });
    let (name, value, room, usual) = if worded {
        (words.size_of_the_text(), now.words, WORDS_ROOM, &WORDS[..])
    } else {
        (words.thickness(), now.line, LINE_ROOM, &LINES[..])
    };
    #[allow(clippy::cast_possible_truncation, reason = "some hundred pixels at most")]
    let short = |size: f64| size.round() as f32;
    NumberField::new("size-number", name, short(value), (short(room.0), short(room.1)), set)
        .presets(usual.iter().filter(|_| lists).map(|size| short(*size)))
}

/// Several marks: they are put in line with each other.
fn several<T: Drawn>(count: usize, words: Words, cx: &Context<'_, T>) -> Toolbar {
    let align = |icon, name: &'static str, axis, edge| {
        let act = act(cx, move |view: &mut T, _, cx| view.edit(|hand| hand.sheet.align_chosen(axis, edge), cx));
        ToolButton::new(name, icon, name, act)
    };
    let spread = |icon, name: &'static str, axis| {
        let act = act(cx, move |view: &mut T, _, cx| view.edit(|hand| hand.sheet.spread_chosen(axis), cx));
        ToolButton::new(name, icon, name, act).disabled(count < 3)
    };
    let twin = act(cx, |view: &mut T, _, cx| view.edit(|hand| hand.sheet.duplicate_chosen(), cx));
    let remove = act(cx, |view: &mut T, _, cx| view.edit(|hand| hand.sheet.remove_chosen(), cx));
    Toolbar::new()
        .child(ToolbarNote::new(words.chosen(count)))
        .child(ToolbarSeparator)
        .child(align(Icon::AlignStartVertical, words.line_left(), Axis::Across, Edge::Start))
        .child(align(Icon::AlignCenterVertical, words.line_middle(), Axis::Across, Edge::Middle))
        .child(align(Icon::AlignEndVertical, words.line_right(), Axis::Across, Edge::End))
        .child(align(Icon::AlignStartHorizontal, words.line_top(), Axis::Down, Edge::Start))
        .child(align(Icon::AlignCenterHorizontal, words.line_level(), Axis::Down, Edge::Middle))
        .child(align(Icon::AlignEndHorizontal, words.line_bottom(), Axis::Down, Edge::End))
        .child(spread(Icon::ArrowLeftRight, words.spread_across(), Axis::Across))
        .child(spread(Icon::ArrowUpDown, words.spread_down(), Axis::Down))
        .child(ToolbarSeparator)
        .child(ToolButton::new("twin", Icon::CopyPlus, words.one_more_of_them(), twin))
        .child(ToolButton::new("remove", Icon::Trash, words.remove(), remove))
}

/// What is open beside the bar: the menu about the mark, or the own colour.
pub fn beside<T: Drawn>(view: &mut T, words: Words, cx: &Context<'_, T>) -> Option<AnyElement> {
    let open = (*view.open()).filter(|open| *open != Open::More || !view.has_details())?;
    let width = Look::of(cx).part.popover_width;
    let content = match open {
        Open::More => more(view, words, cx)?.into_any_element(),
        Open::Colour => own_colour(view, words, cx).into_any_element(),
        Open::Tools => return None,
    };
    Some(div().occlude().w(width).child(content).into_any_element())
}

fn more<T: Drawn>(view: &T, words: Words, cx: &Context<'_, T>) -> Option<Menu> {
    let hand = view.hand();
    let first = *hand.sheet.chosen().first()?;
    let mark = hand.sheet.get(first)?;
    let entry = |id: &'static str, name: &'static str, icon, edit: fn(&mut Hand)| {
        let act = act(cx, move |view: &mut T, _, cx| {
            *view.open() = None;
            view.edit(edit, cx);
        });
        MenuItem::new(id, name, act).icon(icon)
    };
    let flag = |id: &'static str, name: &'static str, icon, on: bool, set: fn(&mut Style, bool)| {
        let act = act(cx, move |view: &mut T, _, cx| view.restyle(|style| set(style, !on), cx));
        MenuItem::new(id, name, act).icon(icon).checked(on)
    };
    let lines = matches!(mark.kind, Kind::Shape { .. } | Kind::Line { .. } | Kind::Arrow { .. });
    let mut menu = Menu::new()
        .child(
            entry("twin", words.one_more_of_it(), Icon::CopyPlus, |hand| hand.sheet.duplicate_chosen())
                .keys(["Ctrl", "D"]),
        )
        .child(MenuSeparator)
        .child(flag("shadow", words.shadow(), Icon::Square, mark.style.shadow, |style, on| style.shadow = on));
    if lines {
        menu = menu.child(flag("dashed", words.dashed_line(), Icon::Ellipsis, mark.style.dashed, |style, on| {
            style.dashed = on;
        }));
    }
    Some(
        menu.child(MenuSeparator)
            .child(entry("front", words.in_front(), Icon::BringToFront, |hand| hand.sheet.order_chosen(true)))
            .child(entry("behind", words.behind(), Icon::SendToBack, |hand| hand.sheet.order_chosen(false)))
            .child(entry("fast", words.hold_fast(), Icon::Lock, hold_fast))
            .child(MenuSeparator)
            .child(
                entry("remove", words.remove(), Icon::Trash, |hand| hand.sheet.remove_chosen()).danger().keys(["Del"]),
            ),
    )
}

/// What is chosen cannot be moved by mistake any more, and the mouse does not find it.
pub fn hold_fast(hand: &mut Hand) {
    hand.sheet.change_chosen(|mark| {
        let mut mark = mark.clone();
        mark.fast = true;
        mark
    });
    hand.sheet.choose([]);
}

/// Every colour that is offered. One row of them is wider than a card or a panel, so there are two.
pub fn all_colours(
    known: Option<usize>,
    pick: impl Fn(&usize, &mut Window, &mut App) + 'static,
    words: Words,
    cx: &App,
) -> Div {
    let names = colours().into_iter().zip(words.colours()).map(|(of, name)| (name.into(), colour(of, 1.0)));
    let mut upper: Vec<(SharedString, Hsla)> = names.collect();
    let half = upper.len().div_ceil(2);
    let lower = upper.split_off(half);
    let (pick, known) = (Rc::new(pick), known.unwrap_or(INKS.len()));
    let row = |colours: Vec<(SharedString, Hsla)>, first: usize| {
        let (pick, none) = (pick.clone(), colours.len());
        let pick = move |to: &usize, window: &mut Window, cx: &mut App| pick(&(first + to), window, cx);
        Swatches::new(colours, known.checked_sub(first).unwrap_or(none), pick)
    };
    div().flex().flex_col().gap(Look::of(cx).density.row_gap).child(row(upper, 0)).child(row(lower, half))
}

fn own_colour<T: Drawn>(view: &T, words: Words, cx: &Context<'_, T>) -> FloatingCard {
    let hand = view.hand();
    let style = hand.sheet.only_chosen().map_or_else(|| hand.next_style(), |(_, mark)| mark.style);
    let one = hand.sheet.only_chosen().is_some();
    let now = colour(style.colour, 1.0);
    let part = |id: &'static str, name: &'static str, value: f32, most: f32, set: fn(&mut Hsla, f32)| {
        let mix = change(cx, move |view: &mut T, to: &f32, _, cx| {
            let mut mixed = now;
            set(&mut mixed, *to);
            let rgb = mixed.to_rgb();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it lies between 0 and 255")]
            let whole = [rgb.r, rgb.g, rgb.b].map(|part| (part.clamp(0.0, 1.0) * 255.0).round() as u8);
            view.restyle(|style| style.colour = Colour(whole), cx);
        });
        SliderRow::new(id, name, format!("{:.0}", value * most), value, mix)
    };
    let through = change(cx, |view: &mut T, to: &f32, _, cx| {
        // never quite gone: it could not be found again
        let opacity = 1.0 - f64::from(*to) * 0.9;
        view.restyle(|style| style.opacity = opacity, cx);
    });
    #[allow(clippy::cast_possible_truncation, reason = "it lies between 0 and 1")]
    let clear = ((1.0 - style.opacity) / 0.9) as f32;
    let look = Look::of(cx);
    let pipette = act(cx, |view: &mut T, _, cx| view.take(Tool::Pipette, cx));
    // those that found no room in the bar
    let all = view.is_narrow().then(|| {
        let pick = change(cx, |view: &mut T, to: &usize, _, cx| {
            let colour = colours()[*to];
            view.restyle(|style| style.colour = colour, cx);
        });
        let known = colours().iter().position(|other| *other == style.colour);
        all_colours(known, pick, words, cx)
    });
    let title = if view.is_narrow() { words.colour() } else { words.own_colour() };
    FloatingCard::new(title, "").action(
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(look.density.section_gap)
            .children(all)
            .child(part("hue", words.colour(), now.h, 360.0, |colour, to| colour.h = to))
            .child(part("strength", words.strength(), now.s, 100.0, |colour, to| colour.s = to))
            .child(part("lightness", words.lightness(), now.l, 100.0, |colour, to| colour.l = to))
            .child(
                div().flex().child(
                    Button::new("pipette", words.take_it_from_the_picture())
                        .tone(Tone::Secondary)
                        .icon(Icon::Pipette)
                        .wide()
                        .on_click(pipette),
                ),
            )
            .children(one.then(|| {
                SliderRow::new("through", words.see_through(), format!("{:.0} %", clear * 90.0), clear, through)
            })),
    )
}

/// The rule between two groups of a bar that may stand upright.
pub fn rule(upright: bool) -> AnyElement {
    if upright {
        ToolbarRule.into_any_element()
    } else {
        ToolbarSeparator.into_any_element()
    }
}
