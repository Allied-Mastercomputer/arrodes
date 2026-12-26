//! The picture on its way from where it was taken to its card, so the person sees where it goes. The window covers the monitor,
//! shows nothing else and lets every click through.

use std::sync::Arc;
use std::time::Duration;

use allied_gpui::Look;
use am_tokens::window::{Transition, MOTION};
use arrodes_core::area::Area;
use arrodes_core::ease::along;
use arrodes_core::port::{Monitor, System};
use gpui_kit::{
    div, img, Animation, AnimationExt, App, Bounds, Context, EventEmitter, IntoElement, ObjectFit, ParentElement,
    Pixels, Render, RenderImage, Styled, StyledImage, Window,
};

use super::place::View;
use super::support::{keep_out, number};

/// The picture has reached its card.
pub struct Landed;

pub struct FlyScreen {
    picture: Arc<RenderImage>,
    from: Bounds<Pixels>,
    view: View,
    /// `None` while the card is not there yet: the picture waits where it was taken.
    to: Option<Bounds<Pixels>>,
}

impl EventEmitter<Landed> for FlyScreen {}

fn time(of: Transition) -> Duration {
    Duration::from_secs(1) * of.duration_ms / 1000
}

/// The way across a monitor is long, so it gets the time of two movements: in one the eye would only see jumps.
fn flight() -> Duration {
    time(MOTION.slide) + time(MOTION.expand)
}

impl FlyScreen {
    /// Puts its window over the monitor.
    pub fn show(&self, monitor: &Monitor, system: &System, window: &Window, cx: &App) {
        keep_out(window, system);
        if let Some(number) = number(window) {
            system.own_windows.let_clicks_through(number, true);
            // after this: the system tells the window at once that it is shown, and the app is busy making it
            let (own_windows, area) = (system.own_windows.clone(), monitor.area);
            cx.foreground_executor().spawn(async move { own_windows.show_quietly(number, area) }).detach();
        }
    }

    pub fn new(picture: Arc<RenderImage>, from: Area, monitor: &Monitor, _: &mut Context<'_, Self>) -> Self {
        let view = View::of_monitor(monitor, (0, 0));
        Self { picture, from: view.bounds(from), view, to: None }
    }

    pub fn fly_to(&mut self, to: Area, cx: &mut Context<'_, Self>) {
        if self.to.is_some() {
            return;
        }
        self.to = Some(self.view.bounds(to));
        cx.spawn(async move |fly, cx| {
            cx.background_executor().timer(flight()).await;
            let _ = fly.update(cx, |_, cx| cx.emit(Landed));
        })
        .detach();
        cx.notify();
    }
}

impl Render for FlyScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let corner = Look::of(cx).radius.overlay;
        let (from, picture) = (self.from, img(self.picture.clone()).size_full().object_fit(ObjectFit::Cover));
        let place = move |bounds: Bounds<Pixels>| {
            let place = div().absolute().left(bounds.origin.x).top(bounds.origin.y);
            place.w(bounds.size.width).h(bounds.size.height)
        };
        let shown = match self.to {
            None => place(from).child(picture).into_any_element(),
            Some(to) => {
                let way = Animation::new(flight()).with_easing(|part| along(MOTION.slide.curve, part));
                place(from)
                    .child(picture)
                    .rounded(corner)
                    .overflow_hidden()
                    .with_animation("fly", way, move |shown, part| {
                        let between = |a: Pixels, b: Pixels| a + (b - a) * part;
                        shown
                            .left(between(from.origin.x, to.origin.x))
                            .top(between(from.origin.y, to.origin.y))
                            .w(between(from.size.width, to.size.width))
                            .h(between(from.size.height, to.size.height))
                    })
                    .into_any_element()
            }
        };
        div().size_full().relative().overflow_hidden().child(shown)
    }
}
