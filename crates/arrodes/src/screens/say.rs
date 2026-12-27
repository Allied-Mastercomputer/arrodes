//! One line in the corner of the screen that says what was just done, for when no window of the app is there to say it.

use std::rc::Rc;
use std::time::Duration;

use allied_gpui::{Look, ScreenNote};
use arrodes_core::port::Monitor;
use gpui_kit::{div, Context, Entity, EventEmitter, IntoElement, ParentElement, Render, Task, Window};

use super::place::physical;
use super::support::{keep_out, Floating};
use crate::studio::Studio;

/// Long enough to read one line.
const STAYS: Duration = Duration::from_secs(3);

/// It has been read.
pub struct Said;

pub struct SayScreen {
    text: String,
    monitor: Monitor,
    floating: Rc<Floating>,
    leave: Task<()>,
}

impl EventEmitter<Said> for SayScreen {}

impl super::card::Cornered for SayScreen {
    fn floating(&self) -> &Rc<Floating> {
        &self.floating
    }
}

impl SayScreen {
    pub fn new(
        studio: &Entity<Studio>,
        text: String,
        monitor: Monitor,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        super::card::follow_stack(cx);
        let floating = Floating::in_corner(&system, monitor, cx);
        Self { text, monitor, floating, leave: Self::wait(cx) }
    }

    fn wait(cx: &Context<'_, Self>) -> Task<()> {
        cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(STAYS).await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                screen.floating.leave_corner(cx);
                cx.emit(Said);
            });
        })
    }

    /// Something else was done meanwhile.
    pub fn say(&mut self, text: String, cx: &mut Context<'_, Self>) {
        self.text = text;
        self.leave = Self::wait(cx);
        cx.notify();
    }
}

impl Render for SayScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let gap = physical(&self.monitor, Look::of(cx).density.region_gap);
        self.floating.hold_in_corner(div().child(ScreenNote::done(self.text.clone())), gap)
    }
}
