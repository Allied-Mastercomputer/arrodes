//! The frozen picture over one monitor, on which an area is dragged.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use arrodes_core::area::Area;
use arrodes_windows::monitor::Monitor;
use gpui_kit::{
    black, blue, div, img, px, white, Context, CursorStyle, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, RenderImage, Styled, Window,
};

/// A drag shorter than this, in desktop pixels, takes the whole monitor.
const SHORTEST: u32 = 8;

/// The answer of the overlays, read by the main window.
#[derive(Default)]
pub enum Picked {
    #[default]
    Nothing,
    Cancelled,
    Area(Area),
}

pub struct Picker {
    monitor: Monitor,
    scale: f32,
    picture: Arc<RenderImage>,
    from: Option<Point<Pixels>>,
    to: Point<Pixels>,
    answer: Rc<RefCell<Picked>>,
}

impl Picker {
    pub fn new(monitor: Monitor, scale: f32, picture: Arc<RenderImage>, answer: Rc<RefCell<Picked>>) -> Self {
        Self { monitor, scale, picture, from: None, to: Point::default(), answer }
    }

    /// From a place in this window to a pixel of the desktop.
    fn on_desktop(&self, place: Point<Pixels>) -> (i32, i32) {
        #[allow(clippy::cast_possible_truncation, reason = "a monitor is far smaller than the range of i32")]
        let pixels = |at: Pixels| (f32::from(at) * self.scale).round() as i32;
        (self.monitor.area.left + pixels(place.x), self.monitor.area.top + pixels(place.y))
    }

    fn area(&self) -> Option<Area> {
        let dragged = Area::between(self.on_desktop(self.from?), self.on_desktop(self.to));
        dragged.within(self.monitor.area)
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.scale = window.scale_factor();
        let shade = black().opacity(0.45);
        let mut layer = div()
            .size_full()
            .relative()
            .cursor(CursorStyle::Crosshair)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|picker, event: &MouseDownEvent, _, cx| {
                    picker.from = Some(event.position);
                    picker.to = event.position;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|picker, _: &MouseDownEvent, _, _| *picker.answer.borrow_mut() = Picked::Cancelled),
            )
            .on_mouse_move(cx.listener(|picker, event: &MouseMoveEvent, _, cx| {
                picker.to = event.position;
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|picker, event: &MouseUpEvent, _, _| {
                    if picker.from.is_none() {
                        return;
                    }
                    picker.to = event.position;
                    let long = |a: &Area| a.width >= SHORTEST && a.height >= SHORTEST;
                    let area = picker.area().filter(long).unwrap_or(picker.monitor.area);
                    *picker.answer.borrow_mut() = Picked::Area(area);
                }),
            )
            .child(img(self.picture.clone()).absolute().top_0().left_0().size_full());
        let Some(from) = self.from else {
            let (x, y) = self.on_desktop(self.to);
            let hint = format!("Kéo để chọn vùng, bấm một cái để lấy cả màn hình. {x}, {y}");
            return layer
                .child(div().absolute().top_0().left_0().size_full().bg(shade))
                .child(div().absolute().top_4().left_4().p_2().bg(black()).text_color(white()).child(hint));
        };
        let (left, right) = (from.x.min(self.to.x), from.x.max(self.to.x));
        let (top, bottom) = (from.y.min(self.to.y), from.y.max(self.to.y));
        let size = self.area().map_or_else(String::new, |a| format!("{} × {}", a.width, a.height));
        for part in [
            div().top_0().left_0().w_full().h(top),
            div().top(bottom).left_0().w_full().bottom_0(),
            div().top(top).left_0().w(left).h(bottom - top),
            div().top(top).left(right).right_0().h(bottom - top),
        ] {
            layer = layer.child(part.absolute().bg(shade));
        }
        layer
            .child(div().absolute().top(top).left(left).w(right - left).h(bottom - top).border_2().border_color(blue()))
            .child(
                div()
                    .absolute()
                    .top((top - px(32.)).max(px(0.)))
                    .left(left)
                    .p_1()
                    .bg(black())
                    .text_color(white())
                    .child(size),
            )
    }
}
