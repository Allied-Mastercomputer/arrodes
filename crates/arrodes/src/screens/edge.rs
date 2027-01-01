//! The thin line on an edge of the screen that opens half of the ring, and the card that tells how it comes back.

use std::cell::Cell;
use std::rc::Rc;

use allied_gpui::{
    Button, ButtonSize, EdgeTab, FloatingCard, Icon, Kbd, Look, Menu, MenuItem, MenuSeparator, Styling, Tone,
};
use arrodes_core::area::Area;
use arrodes_core::port::Monitor;
use arrodes_core::ring::{at_edge, EdgeLine, EdgeSide, AWAY};
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{
    div, AnyElement, Context, Div, Entity, EventEmitter, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Render, SharedString, Styled, Task, Window,
};

use super::place::physical;
use super::ring::side_of;
use super::support::{act, everywhere, keep_out, number, over, Floating};
use crate::studio::{Studio, StudioEvent};

pub enum EdgeEvent {
    /// Half a ring is to stand in place of the line.
    Opens,
    /// Choose what is in the ring.
    Choose,
    /// It goes for an hour.
    Rests,
    /// It goes for good.
    Off,
}

/// The left button went down on the line.
#[derive(Clone, Copy)]
struct Press {
    from: (i32, i32),
    /// It has gone too far for a click: the line goes along.
    drags: bool,
}

pub struct EdgeScreen {
    studio: Entity<Studio>,
    monitor: Monitor,
    floating: Rc<Floating>,
    /// Where it stands; while it is dragged the settings do not know that yet.
    line: EdgeLine,
    press: Option<Press>,
    menu: bool,
    leaves: Option<Task<()>>,
}

impl EventEmitter<EdgeEvent> for EdgeScreen {}

impl EdgeScreen {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        if let Some(number) = number(window) {
            // the program that is used keeps the keyboard, also when the line is pressed
            system.own_windows.let_clicks_through(number, false);
        }
        cx.subscribe(&studio, |screen: &mut Self, studio, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::SettingsChanged) {
                screen.line = studio.read(cx).settings().ring.edge.clone();
                cx.notify();
            }
        })
        .detach();
        let line = studio.read(cx).settings().ring.edge.clone();
        let floating = Floating::new(&system, monitor);
        Self { studio, monitor, floating, line, press: None, menu: false, leaves: None }
    }

    fn pull(&mut self, cx: &mut Context<'_, Self>) {
        let Some(press) = &mut self.press else { return };
        let (x, y) = self.studio.read(cx).system().screen.pointer();
        let far = physical(&self.monitor, Look::of(cx).density.inset);
        if !press.drags && (x - press.from.0).abs().max((y - press.from.1).abs()) < far {
            return;
        }
        press.drags = true;
        let area = self.floating.free();
        let share = |at: i32, from: i32, length: u32| f64::from(at - from) / f64::from(length.max(1));
        self.line.drag_to((share(x, area.left, area.width), share(y, area.top, area.height)));
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<'_, Self>) {
        match self.press.take() {
            Some(Press { drags: true, .. }) => {
                let line = self.line.clone();
                self.studio.update(cx, |studio, cx| studio.change_settings(|s| s.ring.edge = line, cx));
            }
            Some(_) if !self.menu => cx.emit(EdgeEvent::Opens),
            _ => {}
        }
    }

    fn show_menu(&mut self, menu: bool, cx: &mut Context<'_, Self>) {
        (self.menu, self.leaves) = (menu, None);
        cx.notify();
    }

    /// The menu goes when the pointer does: no window here has the keyboard, so nothing else tells that it is not wanted.
    fn is_near(&mut self, near: bool, cx: &mut Context<'_, Self>) {
        if near {
            self.leaves = None;
        } else if self.menu && self.leaves.is_none() {
            self.leaves = Some(cx.spawn(async move |screen, cx| {
                cx.background_executor().timer(AWAY).await;
                let _ = screen.update(cx, |screen: &mut Self, cx| screen.show_menu(false, cx));
            }));
        }
    }

    fn about(&self, cx: &Context<'_, Self>) -> Menu {
        let words = self.studio.read(cx).words();
        let item = |id: &'static str, name: &'static str, icon, event: fn() -> EdgeEvent| {
            let act = act(cx, move |screen: &mut Self, _, cx| {
                screen.show_menu(false, cx);
                cx.emit(event());
            });
            MenuItem::new(id, name, act).icon(icon)
        };
        Menu::new()
            .child(item("edge-choose", words.choose_what_is_in_it(), Icon::LayoutGrid, || EdgeEvent::Choose))
            .child(MenuSeparator)
            .child(item("edge-hour", words.hide_it_for_an_hour(), Icon::Timer, || EdgeEvent::Rests))
            .child(item("edge-off", words.turn_it_off(), Icon::Eye, || EdgeEvent::Off).off(true))
    }
}

impl Render for EdgeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let side = self.line.side;
        let mark = crate::brand::logo(look.density.icon, window);
        let pressed = cx.weak_entity();
        let tab = EdgeTab::new("edge", side_of(side), mark)
            .on_press(move |_, _, cx| {
                let _ = pressed.update(cx, |screen: &mut Self, cx| {
                    let from = screen.studio.read(cx).system().screen.pointer();
                    screen.press = Some(Press { from, drags: false });
                });
            })
            .on_menu(act(cx, |screen: &mut Self, _, cx| screen.show_menu(!screen.menu, cx)));
        let tab = if self.line.presses || self.menu || self.press.is_some() {
            tab
        } else {
            tab.on_rest(act(cx, |screen: &mut Self, _, cx| {
                // its menu was asked for meanwhile
                if !screen.menu {
                    cx.emit(EdgeEvent::Opens);
                }
            }))
        };
        let (pulls, ends) = (cx.weak_entity(), cx.weak_entity());
        let menu = self.menu.then(|| self.about(cx));
        let content = div().flex().items_start();
        let content = match side {
            EdgeSide::Left => content.child(tab).children(menu),
            EdgeSide::Right => content.children(menu).child(tab),
            EdgeSide::Top => content.flex_col().child(tab).children(menu),
            EdgeSide::Bottom => content.flex_col().children(menu).child(tab),
        };
        let content = content
            .child(everywhere(move |event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    let _ = pulls.update(cx, Self::pull);
                }
            }))
            .child(everywhere(move |event: &MouseUpEvent, _, cx| {
                if event.button == MouseButton::Left {
                    let _ = ends.update(cx, Self::let_go);
                }
            }))
            .child(over(cx, Self::is_near));
        let (area, line) = (self.floating.free(), self.line.clone());
        // with its menu it begins where it began before, and does not jump under the pointer
        let half = physical(&self.monitor, look.part.edge_tab_length) / 2;
        let place = move |content: Area, _: &mut gpui_kit::App| {
            let length = if side.is_upright() { content.height } else { content.width };
            let middle = line.middle(area) - half + length.cast_signed() / 2;
            at_edge(side, middle, (content.width, content.height), area)
        };
        self.floating.hold_in_place(content, place)
    }
}

pub enum GoneEvent {
    Closed,
    /// The line is wanted after all.
    Back,
}

/// Says that the line is away, and how it comes back.
pub struct GoneCard {
    studio: Entity<Studio>,
    monitor: Monitor,
    floating: Rc<Floating>,
    /// It comes back by itself.
    hour: bool,
    leave: Cell<Option<Task<()>>>,
}

impl EventEmitter<GoneEvent> for GoneCard {}

impl GoneCard {
    pub fn new(
        studio: Entity<Studio>,
        monitor: Monitor,
        hour: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let card = Self { studio, monitor, floating: Floating::new(&system, monitor), hour, leave: Cell::default() };
        card.stay(false, cx);
        card
    }

    fn stay(&self, stay: bool, cx: &Context<'_, Self>) {
        self.leave.set((!stay).then(|| {
            cx.spawn(async move |card, cx| {
                cx.background_executor().timer(super::card::NOTICE).await;
                let _ = card.update(cx, |_: &mut Self, cx| cx.emit(GoneEvent::Closed));
            })
        }));
    }
}

/// The keys as caps beside each other.
pub fn caps(keys: &str, look: &Look) -> Div {
    let caps: Vec<AnyElement> =
        keys.split(" + ").map(|key| Kbd(SharedString::from(key.to_owned())).into_any_element()).collect();
    div().flex().gap(look.density.inset_tight).children(caps)
}

/// The keys of the ring, and a few words about them.
pub fn caps_and(keys: &str, text: &'static str, look: &Look) -> Div {
    let words = div().text(&look.text.label_13).text_color(look.color.text_secondary).child(text);
    div().flex().items_center().gap(look.density.row_gap).child(caps(keys, look)).child(words)
}

impl Render for GoneCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let words = studio.words();
        let keys = studio.hears_ring().then(|| hotkey_text(studio.settings().hotkeys.get(Deed::Ring)));
        let (title, text) = if self.hour {
            (words.line_away_for_an_hour(), words.line_comes_back())
        } else {
            (words.line_is_off(), words.line_on_again())
        };
        let back = act(cx, |_: &mut Self, _, cx| cx.emit(GoneEvent::Back));
        let card = FloatingCard::new(title, text)
            .framed()
            .on_close(words.close_card(), act(cx, |_: &mut Self, _, cx| cx.emit(GoneEvent::Closed)))
            .action(
                Button::new("put-it-back", words.put_it_back())
                    .icon(Icon::Undo2)
                    .size(ButtonSize::Small)
                    .tone(Tone::Secondary)
                    .on_click(back),
            )
            .children(keys.filter(|keys| !keys.is_empty()).map(|keys| caps_and(&keys, words.still_calls_it(), &look)));
        let content = div()
            .id("gone")
            .child(over(cx, |card: &mut Self, over, cx| card.stay(over, cx)))
            .p(look.border.default)
            .child(card);
        let (area, gap) = (self.floating.free(), physical(&self.monitor, look.density.card_padding));
        self.floating.hold(div().child(content), move |content, _| Area {
            left: area.left + gap,
            top: area.top + area.height.cast_signed() - gap - content.height.cast_signed(),
            ..content
        })
    }
}
