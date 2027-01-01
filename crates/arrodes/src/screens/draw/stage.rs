//! The drawing itself: the picture, the marks over it, their handles, and the two ways it stands on the screen.

use allied_gpui::{
    Around, Button, ButtonSize, FloatingCard, Guide, Icon, Look, MarkHandles, NoteTone, NumberField, Ruler, ScreenNote,
    SelectionFrame, SheetClear, SheetGrid, Tone, Toolbar, WindowFrame, WindowStage,
};
use arrodes_core::drawing::align;
use arrodes_core::drawing::hand::{Handle, Tool};
use arrodes_core::drawing::mark::Kind;
use arrodes_core::drawing::work::Ground;
use arrodes_core::reshape::Side;
use gpui_kit::{
    canvas, div, img, prelude::FluentBuilder, AnyElement, App, Bounds, Context, CursorStyle, ExternalPaths,
    InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Render, ScrollEvent, Styled, Window,
};
use kurbo::{Rect, Vec2};

use super::bars::RATIOS;
use super::{Drag, DrawScreen, Place};
use crate::screens::ink;
use crate::screens::support::{act, change, everywhere, hint, Titled};
use crate::screens::tools::Open;
use crate::words::Words;

/// A part of a picture is never cut smaller than this.
const LEAST: f64 = 8.0;

/// How long a side of an empty sheet can be made, in pixels.
const SHEET_ROOM: (f32, f32) = (50.0, 8000.0);

/// The handles of a block in the order in which the design system counts them.
pub const SIDES: [Side; 8] = [
    Side { across: -1, down: -1 },
    Side { across: 1, down: -1 },
    Side { across: -1, down: 1 },
    Side { across: 1, down: 1 },
    Side { across: 0, down: -1 },
    Side { across: -1, down: 0 },
    Side { across: 1, down: 0 },
    Side { across: 0, down: 1 },
];

/// Which of the handles is the lower right one.
pub const LAST_CORNER: usize = 3;

/// The largest frame of a fixed shape in the same place.
pub fn in_ratio(frame: Rect, ratio: f64, whole: Rect) -> Rect {
    let width = frame.width().min(whole.x1 - frame.x0).min((whole.y1 - frame.y0) * ratio).max(LEAST);
    Rect::new(frame.x0, frame.y0, frame.x0 + width, frame.y0 + width / ratio)
}

/// The side or corner of a frame that is so near, counted as in [`SIDES`].
pub fn side_at(frame: Rect, at: kurbo::Point, reach: f64) -> Option<usize> {
    let near = |a: f64, b: f64| (a - b).abs() <= reach;
    let along = |at: f64, from: f64, to: f64| at > from - reach && at < to + reach;
    let across = if near(at.x, frame.x0) { -1 } else { i8::from(near(at.x, frame.x1)) };
    let down = if near(at.y, frame.y0) { -1 } else { i8::from(near(at.y, frame.y1)) };
    let there = along(at.x, frame.x0, frame.x1) && along(at.y, frame.y0, frame.y1) && (across, down) != (0, 0);
    SIDES.iter().position(|side| there && (side.across, side.down) == (across, down))
}

/// A new frame from where the mouse was pressed to where it is now; none while that is too small to be meant.
pub fn new_frame(from: kurbo::Point, to: kurbo::Point, ratio: Option<f64>, whole: Rect) -> Option<Rect> {
    let inside = |at: kurbo::Point| kurbo::Point::new(at.x.clamp(whole.x0, whole.x1), at.y.clamp(whole.y0, whole.y1));
    let (from, to) = (inside(from), inside(to));
    let (mut width, mut height) = ((to.x - from.x).abs(), (to.y - from.y).abs());
    if width < LEAST || height < LEAST {
        return None;
    }
    let (left, up) = (to.x < from.x, to.y < from.y);
    if let Some(ratio) = ratio {
        let across = if left { from.x - whole.x0 } else { whole.x1 - from.x };
        let down = if up { from.y - whole.y0 } else { whole.y1 - from.y };
        width = width.max(height * ratio).min(across).min(down * ratio);
        height = width / ratio;
    }
    let corner = (if left { from.x - width } else { from.x }, if up { from.y - height } else { from.y });
    Some(Rect::from_origin_size(corner, (width, height)))
}

/// Whether a press there begins a new frame: beside the one there is, or while that is still everything.
pub fn begins_anew(frame: Rect, at: kurbo::Point, whole: Rect) -> bool {
    !frame.contains(at) || frame.width() > whole.width() - 1.0 && frame.height() > whole.height() - 1.0
}

/// The frame after one of its handles, or all of it, was pulled so far.
pub fn pull_frame(before: Rect, side: Option<usize>, way: Vec2, ratio: usize, whole: Rect) -> Rect {
    let Some(side) = side.and_then(|side| SIDES.get(side)) else {
        let x = way.x.clamp(whole.x0 - before.x0, whole.x1 - before.x1);
        let y = way.y.clamp(whole.y0 - before.y0, whole.y1 - before.y1);
        return before + Vec2::new(x, y);
    };
    let mut frame = before;
    match side.across {
        -1 => frame.x0 = (before.x0 + way.x).clamp(whole.x0, before.x1 - LEAST),
        1 => frame.x1 = (before.x1 + way.x).clamp(before.x0 + LEAST, whole.x1),
        _ => {}
    }
    match side.down {
        -1 => frame.y0 = (before.y0 + way.y).clamp(whole.y0, before.y1 - LEAST),
        1 => frame.y1 = (before.y1 + way.y).clamp(before.y0 + LEAST, whole.y1),
        _ => {}
    }
    let Some(ratio) = RATIOS.get(ratio).copied().flatten() else { return frame };
    // the side that was not pulled follows, away from the corner that stays
    let wide = if side.across == 0 { frame.height() * ratio } else { frame.width() };
    let across = if side.across < 0 { before.x1 - whole.x0 } else { whole.x1 - before.x0 };
    let down = if side.down < 0 { before.y1 - whole.y0 } else { whole.y1 - before.y0 };
    let wide = wide.min(across).min(down * ratio).max(LEAST);
    let x0 = if side.across < 0 { before.x1 - wide } else { before.x0 };
    let y0 = if side.down < 0 { before.y1 - wide / ratio } else { before.y0 };
    Rect::new(x0, y0, x0 + wide, y0 + wide / ratio)
}

#[allow(clippy::cast_possible_truncation, reason = "a place in a picture needs no more than f32 holds")]
fn narrow(number: f64) -> f32 {
    number as f32
}

impl DrawScreen {
    /// Everything that is drawn, at its place. The mouse is heard here.
    fn drawing(&mut self, cx: &mut Context<'_, Self>) -> AnyElement {
        let view = self.view;
        let ground_image = self.lay_ground();
        let frame = if self.crop.is_some() { self.work.whole() } else { self.work.frame() };
        let whole = ink::bounds(view, self.work.whole());
        let seen = ink::bounds(view, frame);
        let clear = self.work.ground() == Some(Ground::None);
        // the ground lies in a room that is as large as what is kept, so that nothing is seen beside it
        let ground = div()
            .absolute()
            .overflow_hidden()
            .left(seen.origin.x)
            .top(seen.origin.y)
            .w(seen.size.width)
            .h(seen.size.height)
            .when(self.moves_frame() && self.drag.is_none(), |s| s.cursor(CursorStyle::OpenHand))
            .when(clear, |s| s.child(SheetClear))
            .child(
                img(ground_image.clone())
                    .absolute()
                    .left(whole.origin.x - seen.origin.x)
                    .top(whole.origin.y - seen.origin.y)
                    .w(whole.size.width)
                    .h(whole.size.height),
            )
            .children(self.work.hand.catching.grid().map(|step| SheetGrid::new(view.length(narrow(step)))));
        self.follow_now();
        let inks = self.inks.draw(view, frame);
        let press =
            cx.listener(|screen: &mut Self, event: &MouseDownEvent, window, cx| screen.press(event, window, cx));
        let middle =
            cx.listener(|screen: &mut Self, event: &MouseDownEvent, window, cx| screen.press(event, window, cx));
        let other = cx.listener(|screen: &mut Self, event: &MouseDownEvent, _, cx| screen.press_other(event, cx));
        let wheel = cx.listener(|screen: &mut Self, event: &ScrollEvent, window, cx| {
            if !screen.is_on_handle(event.position, cx) {
                screen.wheel(event, window, cx);
            }
        });
        // a handle keeps the wheel from what lies below it, and the pointer stands on one right after something was drawn
        let desk = cx.weak_entity();
        let wheel_on_handles = move |event: &ScrollEvent, window: &mut Window, cx: &mut App| {
            let _ = desk.update(cx, |screen, cx| {
                if screen.is_on_handle(event.position, cx) {
                    screen.wheel(event, window, cx);
                }
            });
        };
        // the same for the other button: a mark that is chosen has a handle in the middle of each side
        let desk = cx.weak_entity();
        let other_on_handles = move |event: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            if event.button == MouseButton::Right {
                let _ = desk.update(cx, |screen, cx| {
                    if screen.is_on_handle(event.position, cx) {
                        screen.press_other(event, cx);
                    }
                });
            }
        };
        // over the desktop the whole of what was taken is seen, also beside the part that is kept: windows of the app are not in it,
        // and would show there and nowhere else
        let around = (self.place != Place::Window).then(|| {
            let around = img(ground_image.clone()).absolute().left(whole.origin.x).top(whole.origin.y);
            around.w(whole.size.width).h(whole.size.height)
        });
        div()
            .id("drawing")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .children(around)
            .cursor(self.pointer())
            .on_mouse_down(MouseButton::Left, press)
            .on_mouse_down(MouseButton::Middle, middle)
            .on_mouse_down(MouseButton::Right, other)
            .on_scroll(wheel)
            .child(everywhere(wheel_on_handles))
            .child(everywhere(other_on_handles))
            .child(ground)
            .child(inks)
            .children(self.handles(cx))
            .children(self.field())
            .into_any_element()
    }

    fn pointer(&self) -> CursorStyle {
        match (self.drag, self.work.hand.tool()) {
            (Some(Drag::View { .. } | Drag::Frame { side: None, .. }), _) => CursorStyle::ClosedHand,
            _ if self.space => CursorStyle::OpenHand,
            (_, Tool::View) => CursorStyle::OpenHand,
            (_, Tool::Choose) => CursorStyle::Arrow,
            (_, Tool::Crop) if self.crop.is_some_and(|frame| frame != self.work.whole()) => CursorStyle::Arrow,
            (_, Tool::Text) => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        }
    }

    /// What can be taken hold of: the chosen mark, or the frame that is being cut.
    fn handles(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let view = self.view;
        if let Some(frame) = self.crop {
            let desk = cx.weak_entity();
            let handles = MarkHandles::sides("frame", ink::bounds(view, frame), move |grab, _, cx| {
                let (side, from) = (grab.handle, grab.press.position);
                let _ = desk.update(cx, |screen, _| {
                    screen.drag = Some(Drag::Frame { side: Some(side), from: screen.at(from), before: frame });
                });
            });
            let shade = SelectionFrame::new(ink::bounds(view, frame)).shade();
            return vec![shade.into_any_element(), handles.into_any_element()];
        }
        let hand = &self.work.hand;
        let band = hand.band().map(|band| SelectionFrame::new(ink::bounds(view, band)).into_any_element());
        let guides = hand.guides().iter().map(|guide| match guide {
            align::Guide::Upright(x) => Guide::Upright(ink::place(view, kurbo::Point::new(*x, 0.0)).x),
            align::Guide::Level(y) => Guide::Level(ink::place(view, kurbo::Point::new(0.0, *y)).y),
        });
        let guides: Vec<Guide> = guides.collect();
        let mut all: Vec<AnyElement> = band.into_iter().collect();
        let chosen = hand.sheet.chosen();
        if chosen.len() > 1 {
            let rooms: Vec<Rect> = chosen
                .iter()
                .filter_map(|id| hand.sheet.get(*id))
                .map(arrodes_core::drawing::mark::Mark::bounds)
                .collect();
            all.extend(rooms.iter().map(|room| SelectionFrame::new(ink::bounds(view, *room)).into_any_element()));
        }
        if let Some(frame) = hand.common().filter(|_| self.words.is_none()) {
            let desk = cx.weak_entity();
            let names: Vec<Handle> = SIDES[..4].iter().map(|side| Handle::Side(*side)).chain([Handle::Turn]).collect();
            let room = ink::bounds(view, Rect::from_center_size(frame.middle, frame.size));
            let handles = MarkHandles::corners("marks", room, move |grab, _, cx| {
                if let Some(handle) = names.get(grab.handle) {
                    let _ = desk.update(cx, |screen, cx| screen.grab(*handle, &grab.press, cx));
                }
            });
            let handles = handles.turning().turned(narrow(frame.angle.to_degrees())).moving(hand.is_busy());
            all.push(handles.guides(guides.clone()).into_any_element());
        }
        if let Some((_, mark)) = hand.sheet.only_chosen().filter(|(_, mark)| self.words.is_none() && !mark.fast) {
            let desk = cx.weak_entity();
            let grabbed = move |names: Vec<Handle>| {
                move |grab: &allied_gpui::Grab, _: &mut Window, cx: &mut App| {
                    if let Some(handle) = names.get(grab.handle) {
                        let _ = desk.update(cx, |screen, cx| screen.grab(*handle, &grab.press, cx));
                    }
                }
            };
            let handles = match (&mark.kind, mark.block()) {
                (Kind::Line { from, to }, _) => {
                    let names = vec![Handle::From, Handle::To];
                    Some(MarkHandles::ends("mark", ink::place(view, *from), ink::place(view, *to), grabbed(names)))
                }
                (Kind::Arrow { from, to, bend, .. }, _) => {
                    let names = vec![Handle::From, Handle::To, Handle::Bend];
                    let at = bend.unwrap_or_else(|| from.midpoint(*to));
                    let ends =
                        MarkHandles::ends("mark", ink::place(view, *from), ink::place(view, *to), grabbed(names));
                    Some(ends.bending(ink::place(view, at)))
                }
                (kind, Some(block)) => {
                    let room = Rect::from_center_size(block.middle, block.size);
                    let room = ink::bounds(view, room);
                    let words = matches!(kind, Kind::Text { .. } | Kind::Sign { .. });
                    let count = if words { 4 } else { SIDES.len() };
                    let names = SIDES[..count].iter().map(|side| Handle::Side(*side)).chain([Handle::Turn]).collect();
                    let handles = if words {
                        MarkHandles::corners("mark", room, grabbed(names))
                    } else {
                        MarkHandles::sides("mark", room, grabbed(names))
                    };
                    let handles = if mark.can_turn() { handles.turning() } else { handles };
                    Some(handles.turned(narrow(block.angle.to_degrees())).moving(hand.is_busy()))
                }
                (_, None) => {
                    all.push(SelectionFrame::new(ink::bounds(view, mark.bounds())).into_any_element());
                    None
                }
            };
            all.extend(handles.map(|handles| handles.guides(guides).into_any_element()));
        }
        all
    }

    fn field(&self) -> Option<AnyElement> {
        let words = self.words.as_ref()?;
        let mark = self.work.hand.sheet.get(self.work.hand.typing()?.id)?;
        Some(ink::field(self.view, mark, &words.state, &*self.writer))
    }

    /// Hears the size of the room the drawing has; the view follows it in the next frame.
    fn measured(cx: &Context<'_, Self>) -> impl IntoElement {
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let (scale, whole) = (window.scale_factor(), window.viewport_size().width);
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                let before = (screen.room, screen.view, screen.whole);
                screen.whole = whole;
                screen.look_from(bounds, scale);
                if (screen.room, screen.view, screen.whole) != before {
                    let screen = cx.weak_entity();
                    cx.defer(move |cx| drop(screen.update(cx, |_, cx| cx.notify())));
                }
            });
        };
        canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full()
    }

    fn rulers(&self) -> Option<(Ruler, Ruler)> {
        let start = ink::place(self.view, kurbo::Point::ZERO);
        let reach = self.work.hand.sheet.only_chosen().map(|(_, mark)| mark.bounds());
        self.rulers.then(|| {
            let level = Ruler::level(self.room.size.width, start.x, self.view.zoom);
            let upright = Ruler::upright(self.room.size.height, start.y, self.view.zoom);
            match reach {
                Some(room) => {
                    (level.reach(narrow(room.x0), narrow(room.x1)), upright.reach(narrow(room.y0), narrow(room.y1)))
                }
                None => (level, upright),
            }
        })
    }

    /// Seen while files are held over the window.
    fn drop_note(words: Words, cx: &App) -> impl IntoElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(Look::of(cx).color.surface_scrim)
            .invisible()
            .group_drag_over::<ExternalPaths>("drop", Styled::visible)
            .child(ScreenNote::new(words.let_go_to_add()).mark(Icon::Plus, NoteTone::Success))
    }

    /// The picture with which the one in the hand would change places.
    fn landing(&self, words: Words, cx: &App) -> Option<impl IntoElement> {
        let (id, _) = self.work.hand.sheet.only_chosen().filter(|_| self.work.hand.is_busy())?;
        let bounds = ink::bounds(self.view, self.work.lands_on(id)?);
        let note = ScreenNote::new(words.changes_places()).mark(Icon::RotateCcw, NoteTone::Info);
        let foot = div()
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .flex()
            .items_end()
            .p(Look::of(cx).density.inset_wide)
            .child(note);
        Some(div().absolute().top_0().left_0().size_full().child(SelectionFrame::new(bounds)).child(foot))
    }

    /// What an empty sheet offers: files, a new shot, and how large and of what colour it is.
    fn empty_card(&self, words: Words, cx: &Context<'_, Self>) -> FloatingCard {
        let look = Look::of(cx);
        let small = |id: &'static str, label: &'static str, icon| {
            Button::new(id, label).icon(icon).tone(Tone::Secondary).size(ButtonSize::Small)
        };
        let add = act(cx, |_: &mut Self, _, cx| Self::choose_files(cx));
        let take = act(cx, |screen: &mut Self, _, cx| screen.take_one(None, cx));
        let whole = self.work.whole().size();
        let side = |id: &'static str, unit: &'static str, name: &'static str, now: f64, wide: bool| {
            let set = change(cx, move |screen: &mut Self, to: &f32, _, cx| {
                let (mut size, to) = (screen.work.whole().size(), f64::from(*to));
                *(if wide { &mut size.width } else { &mut size.height }) = to;
                screen.change_sheet(|work| work.set_room(size), cx);
                screen.fit(cx);
            });
            let field = NumberField::new(id, name, narrow(now), SHEET_ROOM, set).unit(unit).plain();
            div().flex_1().min_w_0().child(field)
        };
        let sizes = div()
            .flex()
            .items_center()
            .gap(look.density.row_gap)
            .child(hint(words.size_of_it(), cx))
            .child(side("sheet-width", "W", words.width(), whole.width, true))
            .child(side("sheet-height", "H", words.height(), whole.height, false));
        let content =
            div().flex().flex_col().w_full().gap(look.density.section_gap).child(sizes).child(self.grounds(words, cx));
        FloatingCard::new(words.an_empty_sheet(), words.put_pictures_hint())
            .action(content)
            .action(small("add-first", words.open_a_file(), Icon::Folder).on_click(add))
            .action(small("take-first", words.take_picture(), Icon::Camera).on_click(take))
    }

    /// In a window: tools at the left, what is in hand above, the panel at the right.
    fn windowed(&mut self, words: Words, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx).clone();
        let d = &look.density;
        let over = (self.panel && self.open.is_none() && !self.has_panel_room()).then(|| {
            let card = div().occlude().w(look.part.popover_width).child(self.panel_card(words, window, cx));
            gpui_kit::deferred(div().absolute().top_full().right_0().pt(d.row_gap).child(card))
        });
        let upper = div().relative().w_full().child(self.upper_bars(words, cx)).children(over);
        // the tools stand beside the drawing, which was measured when it was drawn last
        let (beside, needed) = (self.room.size.height, Toolbar::length(14, 2, &look));
        let tools = self.instruments(beside > Pixels::ZERO && beside < needed, words, cx);
        let rulers = self.rulers();
        let (level, upright) = rulers.map_or((None, None), |(level, upright)| (Some(level), Some(upright)));
        let empty = self.work.is_sheet() && self.work.hand.sheet.items().is_empty();
        let empty = empty.then(|| {
            let card = div().occlude().child(self.empty_card(words, cx));
            let state = div().flex().justify_center().w(look.part.window_dialog_width).child(card);
            div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(state)
        });
        let warned = self.warned.then(|| ScreenNote::new(words.drop_changes()).mark(Icon::Alert, NoteTone::Warning));
        let warned = warned.map(|note| {
            div().absolute().bottom_0().left_0().w_full().flex().justify_center().pb(d.section_gap).child(note)
        });
        let room = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .child(Self::measured(cx))
            .child(self.drawing(cx))
            .children(empty)
            .children(self.landing(words, cx))
            .children((self.place == Place::Window).then(|| Self::drop_note(words, cx)))
            .children(warned);
        let middle = div().flex().flex_1().min_h_0().children(upright).child(room);
        let seen = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .children(level.map(|level| div().flex().pl(d.control_sm).child(level)))
            .child(middle);
        let stage = div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .gap(d.row_gap)
            .child(upper)
            .child(div().flex().flex_1().min_h_0().items_start().gap(d.row_gap).child(tools).child(seen));
        // where it is narrow, everything about a mark lies over the drawing
        let beside = self.open == Some(Open::More) && self.has_panel_room();
        let panel = match self.details(words, cx).filter(|_| beside) {
            Some(details) => Some(details),
            None => (self.panel && self.has_panel_room()).then(|| self.side_panel(words, window, cx)),
        };
        let question = self.question(words, cx);
        let frame = WindowFrame::new()
            .child(div().flex().flex_1().min_h_0().child(WindowStage::new(stage)).children(panel))
            .child(self.foot(words, cx));
        div().relative().size_full().child(frame).children(question).into_any_element()
    }

    /// Over the desktop: everything stands around the part that was taken, wherever there is room for it.
    fn there_and_then(&mut self, words: Words, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx).clone();
        let d = &look.density;
        let room = window.viewport_size();
        self.look_from(Bounds { origin: gpui_kit::Point::default(), size: room }, window.scale_factor());
        let frame = ink::bounds(self.view, self.work.frame());
        let kept = self.work.kept();
        let shade = self.crop.is_none().then(|| SelectionFrame::new(frame).handles(true).shade());
        let hand = self.hand_bar(words, cx);
        let note = self.warned.then(|| ScreenNote::new(words.drop_changes()).mark(Icon::Alert, NoteTone::Warning));
        let ends = div().flex().flex_col().items_end().gap(d.row_gap);
        let ends = ends.child(self.ends(words, cx)).child(hand).children(note);
        let size = ScreenNote::new(words.size(kept.width, kept.height));
        let bars = Around::new(frame).beside(self.kit(words, cx)).below(ends).above(size);
        div().relative().size_full().child(self.drawing(cx)).children(shade).child(bars).into_any_element()
    }
}

impl Titled for DrawScreen {
    fn title(&self, cx: &App) -> String {
        // the dot tells of changes that are in no file yet
        let name = self.name(self.studio.read(cx).words());
        if self.changed {
            format!("• {name}")
        } else {
            name
        }
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.close(cx);
    }
}

impl Render for DrawScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        let words = self.studio.read(cx).words();
        let content = match self.place {
            Place::Window => self.windowed(words, window, cx),
            Place::There(_) => self.there_and_then(words, window, cx),
        };
        let screen = cx.weak_entity();
        let (moves, ends) = (screen.clone(), screen);
        div()
            .size_full()
            .group("drop")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|screen: &mut Self, event: &KeyDownEvent, window, cx| {
                screen.key_down(event, window, cx);
            }))
            .on_key_up(cx.listener(|screen: &mut Self, event: &KeyUpEvent, _, cx| screen.key_up(event, cx)))
            .on_drop(cx.listener(|screen: &mut Self, paths: &ExternalPaths, _, cx| screen.drop_files(paths, cx)))
            .child(everywhere(move |event: &MouseMoveEvent, _, cx| {
                let _ = moves.update(cx, |screen, cx| screen.move_to(event, cx));
            }))
            .child(everywhere(move |event: &MouseUpEvent, _, cx| {
                let _ = ends.update(cx, |screen, cx| screen.release(event, cx));
            }))
            .child(content)
            .children(self.mark_menu(words, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: Rect = Rect::new(0.0, 0.0, 1000.0, 500.0);

    #[test]
    fn a_side_is_found_from_inside_and_outside() {
        let frame = Rect::new(100.0, 100.0, 300.0, 200.0);
        let side = |x: f64, y: f64| side_at(frame, kurbo::Point::new(x, y), 6.0);
        assert_eq!((side(97.0, 103.0), side(300.0, 150.0), side(200.0, 205.0)), (Some(0), Some(6), Some(7)));
        assert_eq!((side(200.0, 150.0), side(97.0, 300.0)), (None, None));
    }

    #[test]
    fn a_frame_stays_in_the_picture_and_keeps_its_shape() {
        let frame = Rect::new(100.0, 100.0, 300.0, 200.0);
        let moved = pull_frame(frame, None, Vec2::new(-400.0, 20.0), 0, WHOLE);
        assert_eq!(moved, Rect::new(0.0, 120.0, 200.0, 220.0));
        let lower_right = pull_frame(frame, Some(3), Vec2::new(5000.0, 0.0), 3, WHOLE);
        assert_eq!((lower_right.width(), lower_right.height()), (400.0, 400.0), "the lower edge is the limit");
        let left = pull_frame(frame, Some(5), Vec2::new(900.0, 0.0), 0, WHOLE);
        assert_eq!((left.x1, left.width()), (300.0, LEAST));
    }
}
