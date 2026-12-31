//! The keys that were just pressed, over the screen while it is recorded. No recording sees this window: the video gets the same
//! keys laid over its pictures, at the place this window is dragged to.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use allied_gpui::{
    Icon, Look, MarkHandles, NoteTone, NumberField, ScreenNote, ToolButton, Toolbar, ToolbarGrip, ToolbarSeparator,
};
use arrodes_common::mixer::keys_picture;
use arrodes_core::area::Area;
use arrodes_core::gesture::Grip;
use arrodes_core::port::{Monitor, POLL};
use arrodes_core::settings::{KeysPlace, KeysStyle};
use gpui_kit::{
    canvas, div, img, prelude::FluentBuilder, AnyElement, App, Bounds, Context, CursorStyle, Entity,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Render, RenderImage, ScrollEvent, Styled, Task, Window,
};

use super::place::{on_desktop, View};
use super::support::{act, change, everywhere, keep_out, over, stay_in_front, to_clear_image, Floating};
use crate::studio::{Studio, StudioEvent};
use crate::words::Words;

/// How far the keys stand from the edges of the video, at a scale of 100 %.
const MARGIN: f32 = 36.0;

/// About the room the keys take at a scale of 100 %, with their tools above them.
const ROOM: (f32, f32) = (360.0, 160.0);
/// The part of it that lies below the middle of the keys.
const BELOW: f32 = 45.0;

/// Where the keys and their tools stand over the video, for what else has to be reached beside them.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "some hundred pixels")]
pub fn room_of(video: Area, monitor: &Monitor, style: KeysStyle) -> Area {
    let scaled = |length: f32| (length * monitor.scale) as i32;
    let (width, height) = (scaled(ROOM.0), scaled(ROOM.1));
    let (across, down) = (video.width.cast_signed(), video.height.cast_signed());
    let part = |thousandths: u32, whole: i32| (i64::from(thousandths) * i64::from(whole) / 1000) as i32;
    let edge = scaled(MARGIN) + width / 2;
    let low = down - scaled(MARGIN) - scaled(BELOW);
    let (x, y) = match (style.at, style.place) {
        (Some((x, y)), _) => (part(x, across), part(y, down)),
        (None, KeysPlace::Center) => (across / 2, low),
        (None, KeysPlace::Left) => (edge, low),
        (None, KeysPlace::Right) => (across - edge, low),
    };
    let top = video.top + y + scaled(BELOW) - height;
    Area { left: video.left + x - width / 2, top, width: width.cast_unsigned(), height: height.cast_unsigned() }
}

/// The keys while the pointer has hold of them.
#[derive(Debug, Clone, Copy)]
struct Held {
    grip: Grip,
    /// Where the window stood then, and where it was pressed, in pixels of the desktop.
    area: Area,
    from: (i32, i32),
    style: KeysStyle,
}

impl Held {
    /// How the keys are shown when the pointer has gone to `to`: elsewhere, or larger or smaller around their middle.
    fn pulled(&self, to: (i32, i32), video: Area) -> KeysStyle {
        let half = |long: u32| f64::from(long) / 2.0;
        let middle =
            (f64::from(self.area.left) + half(self.area.width), f64::from(self.area.top) + half(self.area.height));
        let share = |at: f64, start: i32, whole: u32| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "thousandths")]
            let share = ((at - f64::from(start)) * 1000.0 / f64::from(whole.max(1))).round().clamp(0.0, 1000.0) as u32;
            share
        };
        let stands = |(x, y): (f64, f64)| Some((share(x, video.left, video.width), share(y, video.top, video.height)));
        if self.grip == Grip::Inside {
            let way = (f64::from(to.0 - self.from.0), f64::from(to.1 - self.from.1));
            return KeysStyle { at: stands((middle.0 + way.0, middle.1 + way.1)), ..self.style };
        }
        let far = |(x, y): (i32, i32)| (f64::from(x) - middle.0).hypot(f64::from(y) - middle.1);
        let percent = self.style.factor() * 100.0 * far(to) / far(self.from).max(1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "some hundred percent")]
        let percent = percent.round().clamp(f64::from(KeysStyle::PERCENT.0), f64::from(KeysStyle::PERCENT.1)) as u32;
        KeysStyle { at: stands(middle), percent: Some(percent), ..self.style }
    }
}

/// The picture of the keys, and what it was made of.
struct Made {
    text: String,
    style: KeysStyle,
    size: (u32, u32),
    image: Arc<RenderImage>,
}

pub struct KeysScreen {
    studio: Entity<Studio>,
    monitor: Monitor,
    shown: Option<String>,
    made: Option<Made>,
    floating: Rc<Floating>,
    held: Option<Held>,
    /// How they are shown while they are held; the settings follow when they are let go.
    wanted: Option<KeysStyle>,
    /// The pointer is on them: they show that they can be moved and made larger.
    near: bool,
    /// Where the keys are in the window.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The part of a step the wheel has gone.
    rolled: f32,
    _turn: Task<()>,
    _front: Task<()>,
}

impl KeysScreen {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let turn = cx.spawn(async move |screen, cx| loop {
            cx.background_executor().timer(POLL).await;
            let looked = screen.update(cx, |screen: &mut Self, cx| {
                let now = screen.studio.read(cx).keys_now();
                if now != screen.shown {
                    screen.shown = now;
                    cx.notify();
                }
            });
            if looked.is_err() {
                break;
            }
        });
        let front = stay_in_front(window, &system, cx);
        let floating = Floating::new(&system, monitor);
        // they stand in the region, which can be pulled to another place before it is recorded
        cx.subscribe(&studio, |_, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::RecordingChanged) {
                cx.notify();
            }
        })
        .detach();
        Self {
            studio,
            monitor,
            shown: None,
            made: None,
            floating,
            held: None,
            wanted: None,
            near: false,
            bounds: Rc::default(),
            rolled: 0.0,
            _turn: turn,
            _front: front,
        }
    }

    /// Where the keys stand on the desktop, without what is shown around them while they are pointed at.
    fn keys_area(&self) -> Option<Area> {
        let window = self.floating.placed()?;
        let keys = on_desktop(&self.monitor, self.bounds.get());
        let corner = on_desktop(&self.monitor, Bounds::default());
        Some(Area { left: window.left + keys.left - corner.left, top: window.top + keys.top - corner.top, ..keys })
    }

    fn press(&mut self, grip: Grip, cx: &mut Context<'_, Self>) {
        let Some(area) = self.keys_area() else { return };
        let studio = self.studio.read(cx);
        let (from, style) = (studio.system().screen.pointer(), studio.settings().keys_style());
        tracing::info!("the keys are held: {grip:?} at {from:?} of {area:?}");
        self.held = Some(Held { grip, area, from, style });
        cx.notify();
    }

    /// The window follows the pointer itself until it is let go. The system could move it as well, but tells only that it was moved
    /// and not when that ends, so a hand that rests for a moment would be taken for one that has let go.
    fn follow(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
        let Some(held) = self.held else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.let_go(cx);
            return;
        }
        let Some(video) = self.studio.read(cx).plan().map(|plan| plan.area) else { return };
        let to = self.studio.read(cx).system().screen.pointer();
        self.wanted = Some(held.pulled(to, video));
        cx.notify();
    }

    fn pointed_at(&mut self, over: bool, cx: &mut Context<'_, Self>) {
        let near = over || self.held.is_some();
        if self.near != near {
            self.near = near;
            cx.notify();
        }
    }

    fn let_go(&mut self, cx: &mut Context<'_, Self>) {
        self.held = None;
        if let Some(style) = self.wanted.take() {
            tracing::info!("the keys are let go: {:?}, {:?} percent", style.at, style.percent);
            self.studio.update(cx, |studio, cx| studio.place_keys(style.at, style.percent, cx));
        }
        cx.notify();
    }
}

impl KeysScreen {
    /// The wheel makes the keys larger or smaller. A touchpad sends many small ways, which are added up to whole steps.
    fn wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<'_, Self>) {
        let line = window.line_height();
        self.rolled += f32::from(event.delta.pixel_delta(line).y) / f32::from(line).max(1.0);
        #[allow(clippy::cast_possible_truncation, reason = "a few steps of a wheel")]
        let steps = self.rolled.trunc() as i32;
        if steps != 0 {
            self.rolled = self.rolled.fract();
            self.studio.update(cx, |studio, cx| studio.resize_keys(steps.signum(), cx));
            cx.notify();
        }
    }

    /// What the keys offer while they are pointed at: a grip, their size as a number, and the way back; while they are pulled only
    /// how large they are.
    fn tools(&self, style: KeysStyle, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        #[allow(clippy::cast_possible_truncation, reason = "some hundred percent")]
        let percent = (style.factor() * 100.0).round() as f32;
        if self.held.is_some() {
            return ScreenNote::new(format!("{percent:.0} %")).into_any_element();
        }
        let screen = cx.weak_entity();
        let grip = ToolbarGrip::new(move |_, _, cx| {
            let _ = screen.update(cx, |screen: &mut Self, cx| screen.press(Grip::Inside, cx));
        });
        let resize = change(cx, |screen: &mut Self, to: &f32, _, cx| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 50 to 300")]
            let percent = to.round() as u32;
            screen.studio.update(cx, |studio, cx| {
                let at = studio.settings().keys_at;
                studio.place_keys(at, Some(percent), cx);
            });
        });
        #[allow(clippy::cast_precision_loss, reason = "from 50 to 300")]
        let room = (KeysStyle::PERCENT.0 as f32, KeysStyle::PERCENT.1 as f32);
        let size = NumberField::new("keys-percent", words.keys_size(), percent, room, resize).step(10.0).unit("%");
        let back = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| studio.place_keys(None, None, cx));
        });
        let hide = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.keys = false, cx));
        });
        Toolbar::new()
            .framed()
            .child(grip)
            .child(size)
            .child(ToolbarSeparator)
            .child(ToolButton::new("back", Icon::RotateCcw, words.back_to_where_they_were(), back))
            .child(ToolButton::new("hide", Icon::Close, words.hide_the_keys(), hide))
            .into_any_element()
    }

    /// The very picture that is laid over the video, made again when something else is to be seen; none while nothing is pressed.
    fn make(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let Some(text) = self.shown.clone() else {
            if let Some(old) = self.made.take() {
                let _ = window.drop_image(old.image);
            }
            return;
        };
        let style = self.wanted.unwrap_or_else(|| studio.settings().keys_style());
        if self.made.as_ref().is_some_and(|made| (&made.text, made.style) == (&text, style)) {
            return;
        }
        let writer = studio.system().writer.clone();
        let picture = keys_picture(&*writer, &text, self.monitor.scale, style);
        let made = picture.map(|picture| Made {
            size: (picture.width(), picture.height()),
            image: to_clear_image(&picture),
            text,
            style,
        });
        if let Some(old) = std::mem::replace(&mut self.made, made) {
            let _ = window.drop_image(old.image);
        }
    }
}

impl Render for KeysScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.make(window, cx);
        let look = Look::of(cx).clone();
        let studio = self.studio.read(cx);
        let words = studio.words();
        let style = self.wanted.unwrap_or_else(|| studio.settings().keys_style());
        let KeysStyle { at, place, .. } = style;
        let video = studio.plan().map_or(self.monitor.area, |plan| plan.area);
        let view = View::of_monitor(&self.monitor, (0, 0));
        let waits = self.made.is_none();
        #[allow(clippy::cast_precision_loss, reason = "a few hundred pixels")]
        let keys: AnyElement = match &self.made {
            Some(made) => {
                let (width, height, name) = (made.size.0 as f32, made.size.1 as f32, made.text.clone());
                let picture = img(made.image.clone()).w(view.length(width)).h(view.length(height));
                div().debug_selector(move || name).child(picture).into_any_element()
            }
            // so that they can be found and dragged before a key is pressed; the video does not have that
            None => ScreenNote::new(words.keys_show_here())
                .mark(Icon::Keys, NoteTone::Info)
                .detail(words.drag_them())
                .into_any_element(),
        };
        let (bounds, own) = (self.bounds.clone(), self.bounds.clone());
        let measure = canvas(move |place, _, _| bounds.set(place), |_, (), _, _| {});
        let hold = cx.listener(|screen: &mut Self, _: &MouseDownEvent, _, cx| screen.press(Grip::Inside, cx));
        let wheel = cx.listener(|screen: &mut Self, event: &ScrollEvent, window, cx| screen.wheel(event, window, cx));
        let handles = (self.near && !waits).then(|| {
            let size = own.get().size;
            let screen = cx.weak_entity();
            MarkHandles::corners("keys", Bounds { origin: Point::default(), size }, move |grab, _, cx| {
                let (right, bottom) = (grab.handle % 2 == 1, grab.handle >= 2);
                let grip = Grip::Edges { left: !right, top: !bottom, right, bottom };
                let _ = screen.update(cx, |screen: &mut Self, cx| screen.press(grip, cx));
            })
            .moving(self.held.is_some())
        });
        let moves = self.held.is_some_and(|held| held.grip == Grip::Inside);
        let keys = div()
            .debug_selector(|| "the pressed keys".into())
            .relative()
            .flex_none()
            .cursor(if moves { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_mouse_down(MouseButton::Left, hold)
            .on_scroll(wheel)
            .child(measure.absolute().top_0().left_0().size_full())
            .child(keys)
            .children(handles);
        let (screen, end) = (cx.weak_entity(), cx.weak_entity());
        let follow = move |event: &MouseMoveEvent, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, cx| screen.follow(event, cx));
        };
        let let_go = move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| {
            let _ = end.update(cx, |screen: &mut Self, cx| screen.let_go(cx));
        };
        let tools = self.near.then(|| self.tools(style, words, cx));
        // near an edge of the video the tools stand on the side where there is room
        let (across, down) = at.unwrap_or((500, 1000));
        let content = div()
            .id("keys")
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .p(look.density.inset)
            .child(over(cx, Self::pointed_at))
            .map(|s| match across {
                0..=150 => s.items_start(),
                850.. => s.items_end(),
                _ => s.items_center(),
            })
            .child(everywhere(follow))
            .child(everywhere(let_go));
        let content =
            if down < 150 { content.child(keys).children(tools) } else { content.children(tools).child(keys) };
        #[allow(clippy::cast_possible_truncation, reason = "a few dozen pixels")]
        let margin = (MARGIN * self.monitor.scale) as i32;
        let monitor = self.monitor;
        self.floating.hold_in_place(div().child(content), move |content, _| {
            // the keys stand where they are in the video, and the window goes around them with everything else
            let keys = on_desktop(&monitor, own.get());
            let corner = on_desktop(&monitor, Bounds::default());
            let room = |whole: u32, long: u32| (whole.cast_signed() - long.cast_signed()).max(0);
            let (across, down) = (room(video.width, keys.width), room(video.height, keys.height));
            let stand = |thousandths: u32, whole: u32, long: u32, most: i32| {
                let middle = u64::from(thousandths) * u64::from(whole) / 1000;
                (i32::try_from(middle).unwrap_or_default() - long.cast_signed() / 2).clamp(0, most)
            };
            let (left, top) = match (at, place) {
                (Some((x, y)), _) => {
                    (stand(x, video.width, keys.width, across), stand(y, video.height, keys.height, down))
                }
                (None, KeysPlace::Center) => (across / 2, (down - margin).max(0)),
                (None, KeysPlace::Left) => (margin.min(across), (down - margin).max(0)),
                (None, KeysPlace::Right) => ((across - margin).max(0), (down - margin).max(0)),
            };
            Area {
                left: video.left + left - (keys.left - corner.left),
                top: video.top + top - (keys.top - corner.top),
                ..content
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: Area = Area { left: 0, top: 0, width: 1000, height: 1000 };

    fn held(grip: Grip, from: (i32, i32)) -> Held {
        let area = Area { left: 400, top: 900, width: 200, height: 60 };
        Held { grip, area, from, style: KeysStyle::default() }
    }

    #[test]
    fn they_go_where_the_pointer_goes_and_stay_in_the_video() {
        let held = held(Grip::Inside, (420, 910));
        assert_eq!(held.pulled((120, 110), VIDEO).at, Some((200, 130)));
        assert_eq!(held.pulled((420, 910), VIDEO).at, Some((500, 930)), "nothing jumps when it is taken hold of");
        assert_eq!(held.pulled((-5000, 5000), VIDEO).at, Some((0, 1000)));
    }

    #[test]
    fn an_edge_makes_them_larger_around_their_middle() {
        let edge = Grip::Edges { left: false, top: false, right: true, bottom: false };
        let held = held(edge, (600, 930));
        let larger = held.pulled((700, 930), VIDEO);
        assert_eq!((larger.percent, larger.at), (Some(200), Some((500, 930))));
        assert_eq!(held.pulled((505, 930), VIDEO).percent, Some(KeysStyle::PERCENT.0));
    }
}
