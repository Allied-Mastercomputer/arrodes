//! Drawing on the screen while it is recorded. The drawing lies in a window over the whole monitor that no recording sees; the video
//! gets the same drawing laid over its pictures. The tools stand in a bar of their own, because clicks fall through the drawing to
//! the apps below when no tool is taken.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use allied_gpui::{
    Guide, Icon, Look, MarkHandles, Menu, MenuItem, MenuSeparator, SelectionFrame, ToolButton, Toolbar, ToolbarGrip,
};
use arrodes_common::easel::paint;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::align;
use arrodes_core::drawing::hand::{Asked, Catching, Hand, Handle, Held, Tool};
use arrodes_core::drawing::mark::Kind;
use arrodes_core::drawing::scene::{Paint, Writer};
use arrodes_core::drawing::sheet::{Id, Sheet};
use arrodes_core::port::{Monitor, POLL};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    div, prelude::FluentBuilder, AnyElement, App, AppContext, Context, CursorStyle, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, Styled, Subscription, Task, Window,
};
use kurbo::{Rect, Vec2};

use super::draw::SIDES;
use super::ink::{self, Inks};
use super::place::{physical, View};
use super::support::{act, everywhere, keep_out, number, Floating};
use super::tools::{self, Drawn, Open};
use crate::studio::Studio;

/// A mark that fades stays so long as it was drawn, and is gone a moment later.
const STAYS: Duration = Duration::from_secs(3);
const FADES: Duration = POLL.saturating_mul(15);
/// So many turns pass before it is looked again where the recorded app is.
const FOLLOWS: u32 = 5;

/// The bar, which also holds everything that is drawn.
pub struct LiveBar {
    studio: Entity<Studio>,
    monitor: Monitor,
    /// The part of the monitor that is in the video, in pixels of the monitor.
    area: Area,
    hand: Hand,
    writer: Arc<dyn Writer>,
    open: Option<Open>,
    set_up: bool,
    upright: bool,
    few: bool,
    /// When each mark was finished that is going to fade.
    fading: Vec<(Id, Instant)>,
    /// A picture of the drawing is being made; whether another one is wanted after it.
    making: Option<bool>,
    /// Turns since it was looked where the recorded thing is.
    turns: u32,
    floating: Rc<Floating>,
    focus: FocusHandle,
    _turn: Task<()>,
}

impl Drawn for LiveBar {
    /// Its window ends right below what is in hand
    fn lists_sizes(&self) -> bool {
        false
    }

    fn mixes_colours(&self) -> bool {
        false
    }

    fn hand(&self) -> &Hand {
        &self.hand
    }

    fn hand_mut(&mut self) -> &mut Hand {
        &mut self.hand
    }

    fn writer(&self) -> Arc<dyn Writer> {
        self.writer.clone()
    }

    fn open(&mut self) -> &mut Option<Open> {
        &mut self.open
    }

    fn touched(&mut self, cx: &mut Context<'_, Self>) {
        self.show_in_video(cx);
        cx.notify();
    }
}

impl LiveBar {
    pub fn new(
        studio: Entity<Studio>,
        monitor: Monitor,
        area: Area,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let own_windows = system.own_windows.clone();
        let front = number(window);
        // the drawing below it is pressed all the time, and would come to lie over the bar
        let turn = cx.spawn(async move |bar, cx| loop {
            cx.background_executor().timer(POLL).await;
            if let Some(front) = front {
                own_windows.put_on_top(front);
            }
            let turned = bar.update(cx, |bar: &mut Self, cx| {
                bar.fade(cx);
                bar.follow(cx);
            });
            if turned.is_err() {
                break;
            }
        });
        let mut hand = Hand::default();
        let writer = system.writer.clone();
        hand.take(Tool::Pen, &*writer);
        let area = Area { left: area.left - monitor.area.left, top: area.top - monitor.area.top, ..area };
        Self {
            studio,
            monitor,
            area,
            hand,
            writer,
            open: None,
            set_up: false,
            upright: false,
            few: false,
            fading: Vec::new(),
            making: None,
            turns: 0,
            floating: Floating::new(&system, monitor),
            focus: cx.focus_handle(),
            _turn: turn,
        }
    }

    fn whole(&self) -> Rect {
        Rect::new(0.0, 0.0, f64::from(self.monitor.area.width), f64::from(self.monitor.area.height))
    }

    pub fn paints(&self) -> Vec<Paint> {
        self.hand.sheet.paints(self.whole(), &*self.writer)
    }

    /// Lays the drawing over the video. It is made away from the interface, one at a time: a fast hand draws more often than a
    /// picture of a large screen can be made.
    fn show_in_video(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(again) = self.making.as_mut() {
            *again = true;
            return;
        }
        let paints = self.paints();
        if paints.is_empty() {
            self.studio.update(cx, |studio, _| studio.draw_over(None));
            return;
        }
        self.making = Some(false);
        // the video keeps its size when the window of a recorded app gets another one
        let studio = self.studio.read(cx);
        let video = studio.plan().filter(|_| !studio.records_tab()).map(|plan| (plan.area.width, plan.area.height));
        let area = self.area;
        let job = cx.background_executor().spawn(async move {
            let way = Vec2::new(-f64::from(area.left), -f64::from(area.top));
            let paints: Vec<Paint> = paints.iter().map(|paint| paint.moved(way)).collect();
            let mut picture = Bitmap::filled(area.width, area.height, [0; 4]);
            paint(&mut picture, &paints);
            let (width, height) = video.unwrap_or((area.width, area.height));
            if (width, height) == (area.width, area.height) {
                return Arc::new(picture);
            }
            let small = picture.fitted(width, height);
            let middle = |all: u32, one: u32| (all - one.min(all)).cast_signed() / 2;
            let mut whole = Bitmap::filled(width, height, [0; 4]);
            whole.put(&small, middle(width, small.width()), middle(height, small.height()));
            Arc::new(whole)
        });
        cx.spawn(async move |bar, cx| {
            let picture = job.await;
            let _ = bar.update(cx, |bar: &mut Self, cx| {
                bar.studio.update(cx, |studio, _| studio.draw_over(Some(picture)));
                if bar.making.take() == Some(true) {
                    bar.show_in_video(cx);
                }
            });
        })
        .detach();
    }

    /// What was drawn stays on the recorded thing when that is moved.
    fn follow(&mut self, cx: &mut Context<'_, Self>) {
        self.turns += 1;
        if self.turns < FOLLOWS || self.hand.is_busy() || self.hand.typing().is_some() {
            return;
        }
        self.turns = 0;
        let Some((monitor, area)) = self.studio.read(cx).drawing_place() else { return };
        if monitor.id != self.monitor.id {
            // the drawing lies over one monitor only
            self.studio.update(cx, |studio, cx| studio.set_drawing(false, cx));
            return;
        }
        let area = Area { left: area.left - monitor.area.left, top: area.top - monitor.area.top, ..area };
        if area == self.area {
            return;
        }
        let way = Vec2::new(f64::from(area.left - self.area.left), f64::from(area.top - self.area.top));
        self.area = area;
        let ids: Vec<Id> = self.hand.sheet.items().iter().map(|item| item.id).collect();
        for id in ids {
            self.hand.sheet.change(id, |mark| mark.moved(way));
        }
        self.touched(cx);
    }

    /// Marks that were drawn long enough ago go by themselves.
    fn fade(&mut self, cx: &mut Context<'_, Self>) {
        let now = cx.background_executor().now();
        let old: Vec<(Id, f64)> = self
            .fading
            .iter()
            .filter_map(|(id, since)| {
                let past = now.duration_since(*since).checked_sub(STAYS)?;
                Some((*id, (1.0 - past.as_secs_f64() / FADES.as_secs_f64()).max(0.0)))
            })
            .collect();
        if old.is_empty() || self.hand.is_busy() || self.hand.typing().is_some() {
            return;
        }
        for (id, left) in old {
            if left > 0.0 {
                self.hand.sheet.change(id, |mark| {
                    let mut mark = mark.clone();
                    mark.style.opacity = mark.style.opacity.min(left);
                    mark
                });
            } else {
                self.hand.sheet.choose([id]);
                self.hand.sheet.remove_chosen();
                self.fading.retain(|(other, _)| *other != id);
            }
        }
        self.touched(cx);
    }

    /// After the mouse was let go: what was just drawn begins to fade, when that is wanted, and the tool stays in the hand.
    fn drawn(&mut self, tool: Tool, cx: &mut Context<'_, Self>) {
        if self.studio.read(cx).settings().ink_fades {
            let known: Vec<Id> = self.fading.iter().map(|(id, _)| *id).collect();
            let new = self.hand.sheet.items().iter().map(|item| item.id).filter(|id| !known.contains(id));
            let now = cx.background_executor().now();
            let new: Vec<_> = new.map(|id| (id, now)).collect();
            self.fading.extend(new);
        }
        // on a picture a mark is changed right after it was drawn; here the next one follows, and handles would be in the way
        if !matches!(tool, Tool::Choose | Tool::Sign) && self.hand.typing().is_none() {
            let writer = self.writer.clone();
            self.hand.take(tool, &*writer);
        }
        self.touched(cx);
    }

    fn clear(&mut self, cx: &mut Context<'_, Self>) {
        self.hand.sheet = Sheet::default();
        self.fading.clear();
        self.touched(cx);
    }

    fn tools(&mut self, words: crate::words::Words, cx: &Context<'_, Self>) -> Toolbar {
        let kinds: &[Tool] = if self.few {
            &[Tool::Pen, Tool::Arrow, Tool::Shape]
        } else {
            &[Tool::Pen, Tool::Arrow, Tool::Shape, Tool::Text, Tool::Sign, Tool::Stress]
        };
        let below = act(cx, |bar: &mut Self, _, cx| bar.take(Tool::Choose, cx));
        let below = ToolButton::new("below", Icon::Pointer, words.use_the_apps_below(), below)
            .pressed(self.hand.tool() == Tool::Choose);
        let clear = act(cx, |bar: &mut Self, _, cx| bar.clear(cx));
        let turn = act(cx, |bar: &mut Self, _, cx| {
            bar.upright = !bar.upright;
            cx.notify();
        });
        let set_up = act(cx, |bar: &mut Self, _, cx| {
            bar.set_up = !bar.set_up;
            cx.notify();
        });
        let upright = self.upright;
        let turned = if upright { words.lay_it_flat() } else { words.stand_it_upright() };
        let tools: Vec<ToolButton> = kinds.iter().map(|kind| tools::tool(self, *kind, words, cx)).collect();
        Toolbar::new()
            .framed()
            .when(upright, Toolbar::upright)
            .child(ToolbarGrip::new(|_, _, _| {}))
            .child(below)
            .child(tools::rule(upright))
            .children(tools)
            .child(tools::rule(upright))
            .children(tools::history(self, words, cx))
            .child(ToolButton::new("clear", Icon::Eraser, words.clear_all(), clear))
            .child(tools::rule(upright))
            .child(ToolButton::new("turn", Icon::RotateCw, turned, turn))
            .child(ToolButton::new("set-up", Icon::Gear, words.set_up_this_bar(), set_up).pressed(self.set_up))
    }

    fn ways(&self, words: crate::words::Words, cx: &Context<'_, Self>) -> Menu {
        let fades = self.studio.read(cx).settings().ink_fades;
        let few = act(cx, |bar: &mut Self, _, cx| {
            bar.few = !bar.few;
            cx.notify();
        });
        let fade = act(cx, |bar: &mut Self, _, cx| {
            bar.studio.update(cx, |studio, cx| studio.change_settings(|s| s.ink_fades = !s.ink_fades, cx));
            bar.fading.clear();
            cx.notify();
        });
        let turn = act(cx, |bar: &mut Self, _, cx| {
            bar.upright = !bar.upright;
            cx.notify();
        });
        let on = self.hand.catching != Catching::Off;
        let catches = act(cx, move |bar: &mut Self, _, cx| {
            bar.hand.catching = if on { Catching::Off } else { Catching::Lines };
            cx.notify();
        });
        Menu::new()
            .child(MenuItem::new("catches", words.catch_on_marks(), catches).icon(Icon::Magnet).checked(on))
            .child(MenuItem::new("upright", words.upright(), turn).icon(Icon::RotateCw).checked(self.upright))
            .child(MenuItem::new("few", words.only_pen_arrow_shape(), few).icon(Icon::Pen).checked(self.few))
            .child(MenuSeparator)
            .child(MenuItem::new("fade", words.marks_fade(), fade).icon(Icon::Timer).checked(fades))
    }
}

impl Render for LiveBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx).clone();
        let words = self.studio.read(cx).words();
        // the menu of the bar stands right beside it, in the place of what is in hand
        let in_hand = self.hand.tool() != Tool::Choose || self.hand.sheet.only_chosen().is_some();
        let hand = (in_hand && !self.set_up).then(|| tools::in_hand(self, words, cx).framed());
        let beside = tools::beside(self, words, cx);
        let ways = self.set_up.then(|| self.ways(words, cx));
        let bar = self.tools(words, cx);
        let content = div()
            .track_focus(&self.focus)
            .flex()
            .gap(look.density.row_gap)
            .p(look.border.default)
            .map(|s| if self.upright { s.items_start() } else { s.flex_col_reverse().items_center() })
            .child(bar)
            .children(hand)
            .children(beside)
            .children(ways);
        let (monitor, upright) = (self.monitor, self.upright);
        let (gap, row) = (physical(&monitor, look.density.region_gap), physical(&monitor, look.density.control_height));
        self.floating.hold(content, move |content, _| {
            let area = monitor.area;
            let bottom = area.top.saturating_add_unsigned(area.height);
            if upright {
                Area { left: area.left + gap, top: area.top + gap, ..content }
            } else {
                // the bar of the recording stands below it
                let left = area.left + (area.width.cast_signed() - content.width.cast_signed()) / 2;
                Area { left, top: bottom - content.height.cast_signed() - gap * 2 - row * 2, ..content }
            }
        })
    }
}

/// The field for words over the screen.
struct Words {
    state: Entity<TextareaState>,
    _follow: Subscription,
}

/// The drawing itself, over the whole monitor.
pub struct LiveScreen {
    bar: Entity<LiveBar>,
    view: View,
    inks: Inks,
    /// Nothing lies below the drawing that could be blurred, so this is empty.
    ground: Bitmap,
    words: Option<Words>,
    through: Option<bool>,
    focus: FocusHandle,
}

impl LiveScreen {
    pub fn new(bar: Entity<LiveBar>, monitor: &Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        keep_out(window, bar.read(cx).studio.read(cx).system());
        cx.observe(&bar, |screen: &mut Self, bar, cx| {
            let paints = bar.read(cx).paints();
            screen.inks.follow(&screen.ground, &paints, false);
            cx.notify();
        })
        .detach();
        let start = (monitor.area.left, monitor.area.top);
        Self {
            bar,
            view: View::of_monitor(monitor, start),
            inks: Inks::default(),
            ground: Bitmap::filled(1, 1, [0; 4]),
            words: None,
            through: None,
            focus: cx.focus_handle(),
        }
    }

    /// Without a tool the clicks are meant for the apps below.
    fn follow_clicks(&mut self, through: bool, window: &Window, cx: &App) {
        if self.through.replace(through) != Some(through) {
            if let Some(number) = number(window) {
                self.bar.read(cx).studio.read(cx).system().own_windows.let_clicks_through(number, through);
            }
        }
    }

    fn at(&self, place: Point<Pixels>) -> kurbo::Point {
        let (x, y) = self.view.to_picture(place);
        kurbo::Point::new(f64::from(x), f64::from(y))
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.words = None;
        window.focus(&self.focus, cx);
        let (at, reach) = (self.at(event.position), f64::from(self.view.reach(Look::of(cx).density.inset_wide)));
        let held = Held { shift: event.modifiers.shift, alt: event.modifiers.alt };
        let asked = self.bar.update(cx, |bar, cx| {
            bar.open = None;
            let writer = bar.writer.clone();
            let ends_words = bar.hand.typing().is_some() && bar.hand.tool() == Tool::Text;
            let asked = bar.hand.press(at, held, reach, &*writer);
            if ends_words {
                bar.drawn(Tool::Text, cx);
            }
            bar.touched(cx);
            asked
        });
        if asked == Asked::Type {
            self.type_words(window, cx);
        }
    }

    fn type_words(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(typing) = self.bar.read(cx).hand.typing().cloned() else { return };
        let state = cx.new(|cx| TextareaState::new(window, cx).default_value(typing.text));
        let follow = cx.subscribe_in(&state, window, |screen: &mut Self, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let text = state.read(cx).value().to_string();
                screen.bar.update(cx, |bar, cx| {
                    let writer = bar.writer.clone();
                    bar.hand.type_words(text, &*writer);
                    bar.touched(cx);
                });
            }
        });
        state.update(cx, |state, cx| state.focus(window, cx));
        cx.stop_propagation();
        self.words = Some(Words { state, _follow: follow });
    }

    fn move_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
        if !self.bar.read(cx).hand.is_busy() {
            return;
        }
        let (at, reach) = (self.at(event.position), f64::from(self.view.reach(Look::of(cx).density.inset_wide)));
        let held = Held { shift: event.modifiers.shift, alt: event.modifiers.alt };
        self.bar.update(cx, |bar, cx| {
            let writer = bar.writer.clone();
            bar.hand.move_to(at, held, reach, &*writer);
            bar.touched(cx);
        });
    }

    fn release(&mut self, cx: &mut Context<'_, Self>) {
        self.bar.update(cx, |bar, cx| {
            if bar.hand.is_busy() {
                let (tool, writer) = (bar.hand.tool(), bar.writer.clone());
                bar.hand.release(&*writer);
                bar.drawn(tool, cx);
            }
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if key == "escape" {
            let typed = self.words.take().is_some();
            window.focus(&self.focus, cx);
            self.bar.update(cx, |bar, cx| {
                let writer = bar.writer.clone();
                if typed {
                    bar.hand.finish_typing(&*writer);
                    bar.drawn(Tool::Text, cx);
                } else if !bar.hand.escape(&*writer) {
                    bar.studio.update(cx, |studio, cx| studio.set_drawing(false, cx));
                }
                bar.touched(cx);
            });
        } else if self.words.is_none() {
            let main = keys.control || keys.platform;
            self.bar.update(cx, |bar, cx| match key {
                "z" if main && keys.shift => bar.edit(|hand| hand.sheet.redo(), cx),
                "z" if main => bar.edit(|hand| hand.sheet.undo(), cx),
                "delete" | "backspace" => bar.edit(|hand| hand.sheet.remove_chosen(), cx),
                _ => {}
            });
        }
    }

    /// The handles of the one mark that is chosen.
    fn handles(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let hand = &self.bar.read(cx).hand;
        let view = self.view;
        let mut all: Vec<AnyElement> = hand
            .band()
            .map(|band| SelectionFrame::new(ink::bounds(view, band)).into_any_element())
            .into_iter()
            .collect();
        let Some((_, mark)) = hand.sheet.only_chosen().filter(|_| self.words.is_none()) else { return all };
        let screen = cx.weak_entity();
        let grabbed = move |names: Vec<Handle>| {
            move |grab: &allied_gpui::Grab, _: &mut Window, cx: &mut App| {
                let Some(handle) = names.get(grab.handle).copied() else { return };
                let _ = screen.update(cx, |screen: &mut Self, cx| {
                    let at = screen.at(grab.press.position);
                    screen.bar.update(cx, |bar, _| bar.hand.grab(handle, at));
                });
            }
        };
        let handles = match (&mark.kind, mark.block()) {
            (Kind::Line { from, to } | Kind::Arrow { from, to, .. }, _) => {
                let names = vec![Handle::From, Handle::To];
                MarkHandles::ends("mark", ink::place(view, *from), ink::place(view, *to), grabbed(names))
            }
            (_, Some(block)) => {
                let room = ink::bounds(view, Rect::from_center_size(block.middle, block.size));
                let names = SIDES.iter().map(|side| Handle::Side(*side)).collect();
                #[allow(clippy::cast_possible_truncation, reason = "an angle")]
                MarkHandles::sides("mark", room, grabbed(names)).turned(block.angle.to_degrees() as f32)
            }
            _ => return all,
        };
        let guides = hand.guides().iter().map(|guide| match guide {
            align::Guide::Upright(x) => Guide::Upright(ink::place(view, kurbo::Point::new(*x, 0.0)).x),
            align::Guide::Level(y) => Guide::Level(ink::place(view, kurbo::Point::new(0.0, *y)).y),
        });
        all.push(handles.guides(guides.collect::<Vec<_>>()).into_any_element());
        all
    }

    fn field(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let words = self.words.as_ref()?;
        let bar = self.bar.read(cx);
        let mark = bar.hand.sheet.get(bar.hand.typing()?.id)?;
        Some(ink::field(self.view, mark, &words.state, &*bar.writer))
    }
}

impl Render for LiveScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let bar = self.bar.read(cx);
        let (tool, whole) = (bar.hand.tool(), bar.whole());
        let through = tool == Tool::Choose && bar.hand.sheet.chosen().is_empty() && self.words.is_none();
        self.follow_clicks(through, window, cx);
        let screen = cx.weak_entity();
        let (moves, ends) = (screen.clone(), screen);
        div()
            .id("live")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .cursor(if tool == Tool::Text { CursorStyle::IBeam } else { CursorStyle::Crosshair })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|screen: &mut Self, event: &MouseDownEvent, window, cx| {
                    screen.press(event, window, cx);
                }),
            )
            .on_key_down(
                cx.listener(|screen: &mut Self, event: &KeyDownEvent, window, cx| screen.key(event, window, cx)),
            )
            .child(everywhere(move |event: &MouseMoveEvent, _, cx| {
                let _ = moves.update(cx, |screen: &mut Self, cx| screen.move_to(event, cx));
            }))
            .child(everywhere(move |_: &MouseUpEvent, _, cx| {
                let _ = ends.update(cx, |screen: &mut Self, cx| screen.release(cx));
            }))
            .child(self.inks.draw(self.view, whole))
            .children(self.handles(cx))
            .children(self.field(cx))
    }
}
