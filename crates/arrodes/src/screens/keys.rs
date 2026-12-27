//! The keys that were just pressed, over the screen while it is recorded. No recording sees this window: the video gets the same
//! keys laid over its pictures, at the place this window is dragged to.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use arrodes_common::mixer::keys_picture;
use arrodes_core::area::Area;
use arrodes_core::port::{Monitor, POLL};
use arrodes_core::settings::{KeysPlace, KeysStyle};
use gpui_kit::{
    div, img, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, RenderImage, Styled, Task,
    Window,
};

use super::place::{physical, View};
use super::support::{keep_out, to_clear_image, Floating};
use crate::studio::Studio;

/// The window stands still that long before its place is taken over.
const SETTLED: std::time::Duration = POLL.saturating_mul(6);
/// How far the keys stand from the edges of the video, at a scale of 100 %.
const MARGIN: f32 = 36.0;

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
    settle: Cell<Option<Task<()>>>,
    _turn: Task<()>,
}

impl KeysScreen {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        cx.observe_window_bounds(window, |screen, window, cx| screen.moved(window, cx)).detach();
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
        let floating = Floating::new(&system, monitor);
        Self { studio, monitor, shown: None, made: None, floating, settle: Cell::default(), _turn: turn }
    }

    /// The person dragged the window: the keys in the video go with it.
    fn moved(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if !self.floating.was_moved() {
            return;
        }
        let bounds = window.bounds();
        let Some(video) = self.studio.read(cx).plan().map(|plan| plan.area) else { return };
        let middle = bounds.center();
        let along = |at: i32, start: i32, whole: u32| {
            let share = i64::from(at - start) * 1000 / i64::from(whole.max(1));
            u32::try_from(share.clamp(0, 1000)).unwrap_or_default()
        };
        let across = along(physical(&self.monitor, middle.x), video.left, video.width);
        let down = along(physical(&self.monitor, middle.y), video.top, video.height);
        self.settle.set(Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                screen.floating.settle();
                screen.studio.update(cx, |studio, cx| studio.move_keys((across, down), cx));
                cx.notify();
            });
        })));
    }
}

impl KeysScreen {
    /// The very picture that is laid over the video, made again when something else is to be seen. While nothing is pressed it
    /// says what it is, so that it can be found and dragged; the video does not have that.
    fn make(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let text = self.shown.clone().unwrap_or_else(|| studio.words().keys_show_here().to_owned());
        let style = studio.settings().keys_style();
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
        let studio = self.studio.read(cx);
        let settings = studio.settings();
        let (at, place) = (settings.keys_at, settings.keys_place);
        let video = studio.plan().map_or(self.monitor.area, |plan| plan.area);
        let view = View::of_monitor(&self.monitor, (0, 0));
        #[allow(clippy::cast_precision_loss, reason = "a few hundred pixels")]
        let press = self.made.as_ref().map(|made| {
            let (width, height, name) = (made.size.0 as f32, made.size.1 as f32, made.text.clone());
            let picture = img(made.image.clone()).w(view.length(width)).h(view.length(height));
            div().debug_selector(move || name).child(picture)
        });
        #[allow(clippy::cast_possible_truncation, reason = "a few dozen pixels")]
        let margin = (MARGIN * self.monitor.scale) as i32;
        self.floating.hold(div().cursor_grab().children(press), move |content, _| {
            let room = |whole: u32, long: u32| (whole.cast_signed() - long.cast_signed()).max(0);
            let (across, down) = (room(video.width, content.width), room(video.height, content.height));
            let stand = |thousandths: u32, whole: u32, long: u32, most: i32| {
                let middle = u64::from(thousandths) * u64::from(whole) / 1000;
                (i32::try_from(middle).unwrap_or_default() - long.cast_signed() / 2).clamp(0, most)
            };
            let (left, top) = match (at, place) {
                (Some((x, y)), _) => {
                    (stand(x, video.width, content.width, across), stand(y, video.height, content.height, down))
                }
                (None, KeysPlace::Center) => (across / 2, (down - margin).max(0)),
                (None, KeysPlace::Left) => (margin.min(across), (down - margin).max(0)),
                (None, KeysPlace::Right) => ((across - margin).max(0), (down - margin).max(0)),
            };
            Area { left: video.left + left, top: video.top + top, ..content }
        })
    }
}
