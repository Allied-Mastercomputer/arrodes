//! The ring that goes along with the pointer while it is recorded. No recording sees this window, and clicks fall through it: the
//! video gets the same ring laid over its pictures.

use std::sync::Arc;

use arrodes_common::mixer::{draw_halo, HALO_SIZE};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Monitor, GLANCE};
use gpui_kit::{div, img, Context, Entity, IntoElement, ParentElement, Render, RenderImage, Styled, Task, Window};

use super::support::{keep_out, number, to_clear_image};
use crate::studio::Studio;

pub struct HaloScreen {
    ring: Arc<RenderImage>,
    /// Whether the pointer is over what is recorded.
    over: bool,
    _turn: Task<()>,
}

impl HaloScreen {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let scale = f64::from(monitor.scale);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few dozen pixels")]
        let side = (HALO_SIZE * scale * 2.0 + 4.0 * scale).ceil() as u32;
        let mut ring = Bitmap::filled(side, side, [0; 4]);
        draw_halo(&mut ring, kurbo::Point::new(f64::from(side) / 2.0, f64::from(side) / 2.0), scale);
        let window = number(window);
        if let Some(number) = window {
            system.own_windows.let_clicks_through(number, true);
        }
        let turn = cx.spawn(async move |screen, cx| {
            let mut last = None;
            loop {
                cx.background_executor().timer(GLANCE).await;
                let at = system.screen.pointer();
                if last.replace(at) == Some(at) {
                    continue;
                }
                if let Some(number) = window {
                    let half = side.cast_signed() / 2;
                    let place = Area { left: at.0 - half, top: at.1 - half, width: side, height: side };
                    system.own_windows.place(number, place);
                }
                let looked = screen.update(cx, |screen: &mut Self, cx| {
                    let here = Area { left: at.0, top: at.1, width: 1, height: 1 };
                    let place = studio.read(cx).drawing_place();
                    let over = place.is_some_and(|(_, area)| here.within(area).is_some());
                    if std::mem::replace(&mut screen.over, over) != over {
                        cx.notify();
                    }
                });
                if looked.is_err() {
                    break;
                }
            }
        });
        Self { ring: to_clear_image(&ring), over: false, _turn: turn }
    }
}

impl Render for HaloScreen {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().children(self.over.then(|| img(self.ring.clone()).size_full()))
    }
}
