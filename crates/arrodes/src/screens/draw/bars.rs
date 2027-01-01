//! The tools and bars around the drawing.

use allied_gpui::{
    Button, Icon, Look, Menu, MenuItem, Segmented, Tone, ToolButton, Toolbar, ToolbarNote, ToolbarSeparator, WindowBar,
};
use arrodes_core::drawing::hand::{Catching, PenTool, Tool};
use arrodes_core::drawing::work::{whole_pixels, Work};
use gpui_kit::{div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled};

use super::{DrawEvent, DrawScreen, Place};
use crate::screens::support::{act, change, hint};
use crate::screens::tools::{self, Drawn, Open};
use crate::words::Words;

/// The fixed shapes a part can be cut to: across over down. The first is free.
pub const RATIOS: [Option<f64>; 4] = [None, Some(16.0 / 9.0), Some(4.0 / 3.0), Some(1.0)];

/// The letters that take a tool, as most programs for drawing have them.
const LETTERS: [(&str, Tool); 12] = [
    ("V", Tool::Choose),
    ("H", Tool::View),
    ("R", Tool::Shape),
    ("A", Tool::Arrow),
    ("P", Tool::Pen),
    ("T", Tool::Text),
    ("N", Tool::Sign),
    ("B", Tool::Hide),
    ("S", Tool::Stress),
    ("F", Tool::Fill),
    ("I", Tool::Pipette),
    ("C", Tool::Crop),
];

/// The tool a letter takes.
pub fn tool_of(letter: &str) -> Option<Tool> {
    LETTERS.iter().find(|(own, _)| own.eq_ignore_ascii_case(letter)).map(|(_, tool)| *tool)
}

/// The button of a tool, with the letter that takes it.
fn lettered(button: ToolButton, tool: Tool) -> ToolButton {
    let letter = LETTERS.iter().find(|(_, own)| *own == tool).map(|(letter, _)| *letter);
    button.keys(letter)
}

fn button(id: &'static str, label: &'static str, icon: Icon, tone: Tone) -> Button {
    Button::new(id, label).icon(icon).tone(tone)
}

impl DrawScreen {
    /// All tools at the left of the window: one below the other, or in two columns when the window is too low for that.
    pub(super) fn instruments(&self, low: bool, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let tool = |which| lettered(tools::tool(self, which, words, cx), which);
        let pen = |which| tools::pen(self, which, words, cx);
        let first = Toolbar::new()
            .upright()
            .child(tool(Tool::Choose))
            .child(tool(Tool::View))
            .child(tools::rule(true))
            .child(pen(PenTool::Pen))
            .child(pen(PenTool::Highlighter))
            .child(pen(PenTool::Eraser))
            .child(tool(Tool::Shape))
            .child(tool(Tool::Arrow))
            .child(tool(Tool::Text))
            .child(tool(Tool::Sign));
        let rest = [Tool::Fill, Tool::Pipette, Tool::Hide, Tool::Stress, Tool::Crop];
        let row = div().flex().flex_none().items_start().gap(Look::of(cx).density.inline_gap);
        if self.is_narrow() {
            let unfold = act(cx, |screen: &mut Self, _, cx| {
                screen.open = (screen.open != Some(Open::Tools)).then_some(Open::Tools);
                cx.notify();
            });
            let (hand, unfolded) = (&self.work.hand, self.open == Some(Open::Tools));
            let inside = rest.contains(&hand.tool()) || hand.tool() == Tool::Pen && hand.looks.pen != PenTool::Pen;
            let more =
                ToolButton::new("more-tools", Icon::Ellipsis, words.more_tools(), unfold).pressed(unfolded || inside);
            let few = Toolbar::new()
                .upright()
                .child(tool(Tool::Choose))
                .child(tool(Tool::View))
                .child(pen(PenTool::Pen))
                .children([Tool::Shape, Tool::Arrow, Tool::Text, Tool::Sign].map(tool))
                .child(more);
            let menu = unfolded.then(|| {
                let place = div().absolute().left_full().bottom_0().pl(Look::of(cx).density.row_gap);
                gpui_kit::deferred(place.child(div().occlude().child(self.other_tools(&rest, words, cx))))
            });
            return row.relative().child(few).children(menu);
        }
        if low {
            row.child(first).child(Toolbar::new().upright().children(rest.map(tool)))
        } else {
            row.child(first.child(tools::rule(true)).children(rest.map(tool)))
        }
    }

    /// The tools that are used less, by their names.
    fn other_tools(&self, rest: &[Tool], words: Words, cx: &Context<'_, Self>) -> Menu {
        let hand = &self.work.hand;
        let pens = [PenTool::Highlighter, PenTool::Eraser].map(|which| {
            let (icon, name) = tools::pen_name(which, words);
            let take = act(cx, move |screen: &mut Self, _, cx| {
                screen.work.hand.looks.pen = which;
                Drawn::take(screen, Tool::Pen, cx);
            });
            MenuItem::new(name, name, take).icon(icon).checked(hand.tool() == Tool::Pen && hand.looks.pen == which)
        });
        let others = rest.iter().map(|tool| {
            let (icon, name) = tools::group(*tool, words);
            let tool = *tool;
            let take = act(cx, move |screen: &mut Self, _, cx| Drawn::take(screen, tool, cx));
            MenuItem::new(name, name, take).icon(icon).checked(hand.tool() == tool)
        });
        let others: Vec<MenuItem> = others.collect();
        Menu::new().children(pens).children(others)
    }

    /// Fewer of them, beside the place where a picture was just taken.
    pub(super) fn kit(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let kinds = [Tool::Shape, Tool::Arrow, Tool::Pen, Tool::Text, Tool::Sign, Tool::Hide, Tool::Stress];
        let tool = |which| lettered(tools::tool(self, which, words, cx), which);
        Toolbar::new()
            .upright()
            .child(tool(Tool::Choose))
            .child(tools::rule(true))
            .children(kinds.map(tool))
            .child(tools::rule(true))
            .children(tools::history(self, words, cx))
    }

    /// The bar that agrees to again part of the picture.
    fn crop_bar(&self, frame: kurbo::Rect, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let shapes = Segmented::new(
            "ratio",
            [words.free(), "16:9", "4:3", "1:1"],
            self.ratio,
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.ratio = *chosen;
                if let (Some(ratio), Some(frame)) = (RATIOS[*chosen], screen.crop) {
                    screen.crop = Some(whole_pixels(super::stage::in_ratio(frame, ratio, screen.crop_room())));
                }
                cx.notify();
            }),
        );
        let give_up = act(cx, |screen: &mut Self, _, cx| Drawn::take(screen, Tool::Choose, cx));
        let agree = act(cx, |screen: &mut Self, _, cx| screen.agree_crop(cx));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the size of a picture")]
        let (width, height) = (frame.width().round() as u32, frame.height().round() as u32);
        Toolbar::new()
            .child(shapes)
            .child(ToolbarNote::new(words.size(width, height)))
            .child(ToolbarSeparator)
            .child({
                let button = Button::new("crop-cancel", words.cancel()).tone(Tone::Ghost);
                button.on_click(give_up)
            })
            .child({
                let button = Button::new("crop-agree", words.crop()).icon(Icon::Crop).tone(Tone::Accent);
                button.on_click(agree)
            })
    }

    /// What is in hand, or how the picture is cut, with what is open below it.
    pub(super) fn hand_bar(&mut self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        let bar = match self.crop {
            Some(frame) => self.crop_bar(frame, words, cx),
            None => tools::in_hand(self, words, cx),
        };
        // the colours open below the colours, the menu below its button
        let left = self.open == Some(Open::Colour);
        let details =
            (self.open == Some(Open::More) && !self.has_panel_room()).then(|| self.details_card(words, cx)).flatten();
        let open = details.or_else(|| tools::beside(self, words, cx));
        div()
            .relative()
            .min_w_0()
            .child(div().flex().child(bar))
            .children(open.map(|open| {
                let place = div().absolute().top_full().pt(look.density.row_gap);
                gpui_kit::deferred(if left { place.left_0() } else { place.right_0() }.child(open))
            }))
            .into_any_element()
    }

    /// The upper row of the window: the file, back and forward, what is in hand, and the panel.
    pub(super) fn upper_bars(&mut self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let hand = self.hand_bar(words, cx);
        let open = act(cx, |screen: &mut Self, _, cx| {
            screen.panel = !screen.panel;
            cx.notify();
        });
        let panel = ToolButton::new("panel", Icon::PanelRight, words.arrange(), open).pressed(self.panel);
        // everything about one mark takes the place of the panel, so there is nothing to open then
        let panel = (self.open != Some(Open::More) || !self.has_panel_room()).then(|| Toolbar::new().child(panel));
        div()
            .flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap(look.density.row_gap)
            .child(div().flex_none().child(self.file_bar(words, cx)))
            .child(hand)
            .children(panel.map(|panel| div().flex_none().child(panel)))
    }

    /// The lower edge of the window: how the drawing is looked at, and what is done with it.
    pub(super) fn foot(&self, words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let by = |step: f32| act(cx, move |screen: &mut Self, _, cx| screen.zoom_by(step, cx));
        let real = act(cx, |screen: &mut Self, _, cx| screen.show_at(1.0, cx));
        let fit = act(cx, |screen: &mut Self, _, cx| screen.fit(cx));
        let catches = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            screen.work.hand.catching = [Catching::Off, Catching::Lines, Catching::Grid(super::GRID)][*to];
            screen.keep_hand(cx);
            cx.notify();
        });
        let now = match self.work.hand.catching {
            Catching::Off => 0,
            Catching::Lines => 1,
            Catching::Grid(_) => 2,
        };
        let look = Look::of(cx);
        // the magnet says what the three words are about
        let catches = div()
            .flex()
            .items_center()
            .gap(look.density.inline_gap)
            .child(Icon::Magnet.draw(look.density.icon, look.color.text_secondary))
            .child(Segmented::new("hold-at", [words.off(), words.lines(), words.grid()], now, catches));
        // while something is moved the key is worth more than the size
        let note = match (self.work.hand.is_busy(), self.work.hand.catching) {
            (true, Catching::Off) => words.alt_catches().to_owned(),
            (true, _) => words.alt_frees().to_owned(),
            (false, _) => words.size(self.work.kept().width, self.work.kept().height),
        };
        let rulers = act(cx, |screen: &mut Self, _, cx| {
            screen.rulers = !screen.rulers;
            cx.notify();
        });
        let looking: [AnyElement; 7] = [
            Button::new("smaller", words.smaller())
                .icon_only(Icon::ZoomOut)
                .tone(Tone::Ghost)
                .on_click(by(-0.25))
                .into_any_element(),
            Button::new("real", format!("{:.0} %", self.share() * 100.0))
                .tone(Tone::Ghost)
                .on_click(real)
                .into_any_element(),
            Button::new("larger", words.larger())
                .icon_only(Icon::Zoom)
                .tone(Tone::Ghost)
                .on_click(by(0.25))
                .into_any_element(),
            Button::new("fit", words.fit())
                .tone(if self.zoom.is_none() { Tone::Secondary } else { Tone::Ghost })
                .on_click(fit)
                .into_any_element(),
            catches.into_any_element(),
            ToolButton::new("rulers", Icon::Ruler, words.rulers(), rulers).pressed(self.rulers).into_any_element(),
            hint(note, cx).into_any_element(),
        ];
        // it reaches below the panel as well
        let narrow = !self.has_panel_room();
        let looking = looking.into_iter().take(if narrow { 5 } else { 7 });
        let pin = act(cx, |screen: &mut Self, _, cx| cx.emit(DrawEvent::Pin(screen.work.clone())));
        let save = act(cx, |screen: &mut Self, _, cx| screen.save(false, cx));
        let copy = act(cx, |screen: &mut Self, _, cx| screen.copy(cx));
        WindowBar::bottom()
            .children(looking)
            .end({
                let button = button("pin", words.keep_on_top(), Icon::Pin, Tone::Secondary);
                if narrow { button.icon_only(Icon::Pin) } else { button }.on_click(pin)
            })
            .end(button("save", words.save(), Icon::Download, Tone::Secondary).on_click(save))
            .end(button("copy", words.copy(), Icon::Copy, Tone::Accent).on_click(copy))
    }

    /// What is done with a picture that was just taken, below it.
    pub(super) fn ends(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let copy = act(cx, |screen: &mut Self, _, cx| screen.copy(cx));
        let save = act(cx, |screen: &mut Self, _, cx| {
            screen.changed = false;
            cx.emit(DrawEvent::Save(screen.work.clone()));
        });
        let close = act(cx, |screen: &mut Self, _, cx| screen.close(cx));
        let catches = act(cx, |screen: &mut Self, _, cx| {
            let off = screen.work.hand.catching == Catching::Off;
            screen.work.hand.catching = if off { Catching::Lines } else { Catching::Off };
            screen.keep_hand(cx);
            cx.notify();
        });
        let on = self.work.hand.catching != Catching::Off;
        let name = if on { words.catches_on_marks() } else { words.moves_freely() };
        let catches = ToolButton::new("magnet", Icon::Magnet, name, catches).pressed(on);
        let go =
            |event: fn(Work) -> DrawEvent| act(cx, move |screen: &mut Self, _, cx| cx.emit(event(screen.work.clone())));
        debug_assert!(self.place != Place::Window, "a window has its own lower edge");
        let copy = button("copy", words.copy(), Icon::Copy, Tone::Accent).keys(["Enter"]).on_click(copy);
        let save = button("save", words.save(), Icon::Download, Tone::Secondary).keys(["Ctrl", "S"]).on_click(save);
        let again = act(cx, |_: &mut Self, _, cx| cx.emit(DrawEvent::Again));
        let again = button("again", words.take_again(), Icon::RotateCcw, Tone::Secondary).on_click(again);
        let more = [
            ("window", Icon::Pen, words.open_in_the_editor(), DrawEvent::OpenWindow as fn(Work) -> DrawEvent),
            ("pin", Icon::Pin, words.keep_on_top(), DrawEvent::Pin),
        ];
        let more = more.map(|(id, icon, name, event)| ToolButton::new(id, icon, name, go(event)));
        let close = ToolButton::new("close", Icon::Close, words.close_keep_nothing(), close).keys(["Esc"]);
        Toolbar::new()
            .child(copy)
            .child(save)
            .child(again)
            .child(ToolbarSeparator)
            .child(catches)
            .children(more)
            .child(ToolbarSeparator)
            .child(close)
    }
}
