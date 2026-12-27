//! The count before a picture, right where it will be taken. The window lets every click through, so the person can open a
//! menu or point at something in the meantime.

use allied_gpui::{Countdown, Look, ScreenNote, SelectionFrame};
use arrodes_core::port::Monitor;
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{div, Context, Entity, IntoElement, ParentElement, Render, Styled, Window};

use super::place::View;
use super::support::{cover_monitor, keep_out, number};
use crate::studio::Studio;

pub struct WaitScreen {
    studio: Entity<Studio>,
    view: View,
}

impl WaitScreen {
    pub fn new(studio: Entity<Studio>, monitor: &Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        cover_monitor(window, &system, monitor, false, cx);
        if let Some(number) = number(window) {
            system.own_windows.let_clicks_through(number, true);
        }
        Self { studio, view: View::of_monitor(monitor, (0, 0)) }
    }
}

impl Render for WaitScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let Some(waiting) = studio.waiting() else { return div().into_any_element() };
        let keys = hotkey_text(studio.settings().hotkeys.get(Deed::Picture));
        let bounds = self.view.bounds(waiting.area);
        let below = bounds.origin.y + bounds.size.height + look.density.inset;
        let lowest = window.viewport_size().height - look.density.control_sm - look.density.inset;
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .child(SelectionFrame::new(bounds))
            .child(
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Countdown(u32::try_from(waiting.left).unwrap_or(u32::MAX))),
            )
            .child(
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(below.min(lowest))
                    .w(bounds.size.width)
                    .flex()
                    .justify_center()
                    .child(ScreenNote::new(studio.words().press_again_to_cancel(&keys))),
            )
            .into_any_element()
    }
}
