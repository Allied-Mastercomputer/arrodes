//! The Arrodes desktop app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::{
    div, AppContext, Context, IntoElement, ParentElement, Render, Styled, TaskExt, Window, WindowOptions,
};

/// The main window.
struct Main;

impl Render for Main {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().flex().items_center().justify_center().child(concat!("Arrodes ", env!("CARGO_PKG_VERSION")))
    }
}

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Main)).detach_and_log_err(cx);
    });
}
