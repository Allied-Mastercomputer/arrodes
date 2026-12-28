//! The tools and bars around the drawing.

use allied_gpui::{
    Button, ButtonSize, Chip, ChipGroup, Icon, Look, Tone, ToolButton, Toolbar, ToolbarNote, ToolbarSeparator,
    WindowBar,
};
use arrodes_core::drawing::hand::{PenTool, Tool};
use arrodes_core::drawing::work::Work;
use gpui_kit::{div, AnyElement, Context, IntoElement, ParentElement, Styled};

use super::{DrawEvent, DrawScreen, Place};
use crate::screens::support::{act, change, hint, told};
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

fn letter_of(tool: Tool) -> Option<&'static str> {
    LETTERS.iter().find(|(_, own)| *own == tool).map(|(letter, _)| *letter)
}

fn large(id: &'static str, label: &'static str, icon: Icon, tone: Tone) -> Button {
    Button::new(id, label).icon(icon).tone(tone).size(ButtonSize::Large)
}

impl DrawScreen {
    /// All tools at the left of the window: one below the other, or in two columns when the window is too low for that.
    pub(super) fn instruments(&self, low: bool, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let tool = |which| tools::tool(self, which, words, cx);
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
        if low {
            row.child(first).child(Toolbar::new().upright().children(rest.map(tool)))
        } else {
            row.child(first.child(tools::rule(true)).children(rest.map(tool)))
        }
    }

    /// Fewer of them, beside the place where a picture was just taken.
    pub(super) fn kit(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let kinds = [Tool::Shape, Tool::Arrow, Tool::Pen, Tool::Text, Tool::Sign, Tool::Hide, Tool::Stress];
        let tool = |which| told(tools::group(which, words).1, letter_of(which), tools::tool(self, which, words, cx));
        let [undo, redo] = tools::history(self, words, cx);
        Toolbar::new()
            .upright()
            .child(tool(Tool::Choose))
            .child(tools::rule(true))
            .children(kinds.map(tool))
            .child(tools::rule(true))
            .child(told(words.undo(), Some("Ctrl+Z"), undo))
            .child(told(words.redo(), Some("Ctrl+Y"), redo))
    }

    /// The bar that agrees to another part of the picture.
    fn crop_bar(&self, frame: kurbo::Rect, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let shapes = ChipGroup::new(
            "ratio",
            [words.free(), "16:9", "4:3", "1:1"],
            self.ratio,
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.ratio = *chosen;
                if let (Some(ratio), Some(frame)) = (RATIOS[*chosen], screen.crop) {
                    screen.crop = Some(super::stage::in_ratio(frame, ratio, screen.work.whole()));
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
                let button = Button::new("crop-cancel", words.cancel()).tone(Tone::Ghost).size(ButtonSize::Large);
                button.on_click(give_up)
            })
            .child({
                let button = Button::new("crop-agree", words.crop()).icon(Icon::Crop).tone(Tone::Accent);
                button.size(ButtonSize::Large).on_click(agree)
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
        let open = tools::beside(self, words, cx);
        div()
            .relative()
            .child(bar)
            .children(open.map(|open| {
                let place = div().absolute().top_full().pt(look.density.row_gap);
                gpui_kit::deferred(if left { place.left_0() } else { place.right_0() }.child(open))
            }))
            .into_any_element()
    }

    /// The upper row of the window: back and forward, what is in hand, and the panel.
    pub(super) fn upper_bars(&mut self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let hand = self.hand_bar(words, cx);
        let open = act(cx, |screen: &mut Self, _, cx| {
            screen.panel = !screen.panel;
            cx.notify();
        });
        let panel = ToolButton::new("panel", Icon::PanelRight, words.join_and_arrange(), open).pressed(self.panel);
        div()
            .flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap(look.density.row_gap)
            .child(Toolbar::new().children(tools::history(self, words, cx)))
            .child(hand)
            .child(Toolbar::new().child(panel))
    }

    /// The lower edge of the window: how the drawing is looked at, and what is done with it.
    pub(super) fn foot(&self, words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let by = |step: f32| act(cx, move |screen: &mut Self, _, cx| screen.zoom_by(step, cx));
        let real = act(cx, |screen: &mut Self, _, cx| screen.show_at(1.0, cx));
        let fit = change(cx, |screen: &mut Self, _: &bool, _, cx| screen.fit(cx));
        let grid = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            screen.work.hand.grid = on.then_some(super::GRID);
            cx.notify();
        });
        let rulers = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            screen.rulers = *on;
            cx.notify();
        });
        let kept = self.work.kept();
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
            Chip::new("fit", words.fit(), self.zoom.is_none(), fit).into_any_element(),
            Chip::new("grid", words.grid(), self.work.hand.grid.is_some(), grid)
                .icon(Icon::LayoutGrid)
                .into_any_element(),
            Chip::new("rulers", words.rulers(), self.rulers, rulers).icon(Icon::Ruler).into_any_element(),
            hint(words.size(kept.width, kept.height), cx).into_any_element(),
        ];
        let pin = act(cx, |screen: &mut Self, _, cx| cx.emit(DrawEvent::Pin(screen.work.clone())));
        let save = act(cx, |screen: &mut Self, _, cx| screen.save(cx));
        let copy = act(cx, |screen: &mut Self, _, cx| screen.copy(cx));
        WindowBar::bottom()
            .children(looking)
            .end(large("pin", words.keep_on_top(), Icon::Pin, Tone::Secondary).on_click(pin))
            .end(large("save", words.save(), Icon::Download, Tone::Secondary).on_click(save))
            .end(large("copy", words.copy(), Icon::Copy, Tone::Accent).on_click(copy))
    }

    /// What is done with a picture that was just taken, below it.
    pub(super) fn ends(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let copy = act(cx, |screen: &mut Self, _, cx| screen.copy(cx));
        let save = act(cx, |screen: &mut Self, _, cx| screen.save(cx));
        let close = act(cx, |screen: &mut Self, _, cx| screen.close(cx));
        let go =
            |event: fn(Work) -> DrawEvent| act(cx, move |screen: &mut Self, _, cx| cx.emit(event(screen.work.clone())));
        debug_assert!(self.place != Place::Window, "a window has its own lower edge");
        let copy = large("copy", words.copy(), Icon::Copy, Tone::Accent).on_click(copy);
        let save = large("save", words.save(), Icon::Download, Tone::Secondary).on_click(save);
        let more = [
            ("join", Icon::Merge, words.join_with_others(), DrawEvent::Join as fn(Work) -> DrawEvent),
            ("pin", Icon::Pin, words.keep_on_top(), DrawEvent::Pin),
            ("window", Icon::Ellipsis, words.open_in_a_window(), DrawEvent::OpenWindow),
        ];
        let more = more.map(|(id, icon, name, event)| told(name, None, ToolButton::new(id, icon, name, go(event))));
        let close = ToolButton::new("close", Icon::Close, words.close_keep_nothing(), close);
        Toolbar::new()
            .child(told(words.copy(), Some("Enter"), copy))
            .child(told(words.save(), Some("Ctrl+S"), save))
            .child(ToolbarSeparator)
            .children(more)
            .child(ToolbarSeparator)
            .child(told(words.close_keep_nothing(), Some("Esc"), close))
    }
}
