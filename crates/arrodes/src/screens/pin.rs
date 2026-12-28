//! A picture that stays on the screen above all windows, to look at while something else is done. It is dragged anywhere, made
//! larger and smaller with the wheel, and goes with a double click or Escape.

use std::rc::Rc;
use std::sync::Arc;

use allied_gpui::{Icon, Look, ToolButton, Toolbar};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::work::Work;
use arrodes_core::port::Monitor;
use gpui_kit::{
    div, img, prelude::FluentBuilder, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, ParentElement, Render, RenderImage, ScrollEvent, Styled, Window,
};

use super::support::{act, to_image, Floating};
use crate::studio::Studio;

/// How small and how large it can be made, beside its real size.
const SIZES: (f32, f32) = (0.2, 3.0);

pub enum PinEvent {
    /// It is not wanted any more.
    Gone,
    /// To be drawn on, in a window of its own.
    Draw(Box<Work>),
}

pub struct PinScreen {
    studio: Entity<Studio>,
    /// What it was made of, to copy it and to go on with it.
    work: Work,
    picture: Arc<RenderImage>,
    size: (u32, u32),
    monitor: Monitor,
    /// Where it was taken; there it stands at first.
    from: Option<Area>,
    scale: f32,
    /// What lies below is seen through it.
    clear: bool,
    floating: Rc<Floating>,
    focus: FocusHandle,
}

impl EventEmitter<PinEvent> for PinScreen {}

impl PinScreen {
    pub fn new(
        studio: Entity<Studio>,
        work: Work,
        picture: &Bitmap,
        from: Option<Area>,
        monitor: Monitor,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let floating = Floating::new(studio.read(cx).system(), monitor);
        let size = (picture.width(), picture.height());
        #[allow(clippy::cast_precision_loss, reason = "the size of a picture")]
        let fits =
            (monitor.area.width as f32 * 0.8 / size.0 as f32).min(monitor.area.height as f32 * 0.8 / size.1 as f32);
        Self {
            studio,
            work,
            picture: to_image(picture),
            size,
            monitor,
            from,
            scale: fits.min(1.0),
            clear: false,
            floating,
            focus: cx.focus_handle(),
        }
    }
}

impl Render for PinScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let words = self.studio.read(cx).words();
        #[allow(clippy::cast_precision_loss, reason = "the size of a picture")]
        let side = |pixels: u32| gpui_kit::px(pixels as f32 * self.scale / self.monitor.scale);
        let (width, height) = (side(self.size.0), side(self.size.1));
        let through = act(cx, |screen: &mut Self, _, cx| {
            screen.clear = !screen.clear;
            cx.notify();
        });
        let copy = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| studio.copy_work(&screen.work, cx));
        });
        let draw = act(cx, |screen: &mut Self, _, cx| cx.emit(PinEvent::Draw(Box::new(screen.work.clone()))));
        let away = act(cx, |_: &mut Self, _, cx| cx.emit(PinEvent::Gone));
        let tools = Toolbar::new()
            .framed()
            .child(ToolButton::new("through", Icon::Blur, words.see_through_it(), through).pressed(self.clear))
            .child(ToolButton::new("copy", Icon::Copy, words.copy(), copy))
            .child(ToolButton::new("draw", Icon::MoveUpRight, words.annotate(), draw))
            .child(ToolButton::new("away", Icon::Close, words.take_away(), away));
        let content = div()
            .id("pinned")
            .relative()
            .track_focus(&self.focus)
            .w(width)
            .h(height)
            .border(look.border.default)
            .border_color(look.color.line_strong)
            .child(img(self.picture.clone()).size_full())
            .when(self.clear, |s| s.opacity(look.opacity.disabled))
            .on_scroll(cx.listener(|screen, event: &ScrollEvent, window, cx| {
                let up = f32::from(event.delta.pixel_delta(window.line_height()).y) > 0.0;
                screen.scale = (screen.scale * if up { 1.1 } else { 1.0 / 1.1 }).clamp(SIZES.0, SIZES.1);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|screen, event: &MouseDownEvent, window, cx| {
                    window.focus(&screen.focus, cx);
                    if event.click_count == 2 {
                        cx.emit(PinEvent::Gone);
                    }
                }),
            )
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(PinEvent::Gone);
                }
            }));
        let content = div().flex().flex_col().items_center().gap(look.density.stack_gap).child(content).child(tools);
        let (from, monitor) = (self.from, self.monitor.area);
        self.floating.hold(div().child(content), move |content, _| {
            let (left, top) = match from {
                Some(from) => (from.left, from.top),
                None => (
                    monitor.left + (monitor.width.cast_signed() - content.width.cast_signed()) / 2,
                    monitor.top + (monitor.height.cast_signed() - content.height.cast_signed()) / 2,
                ),
            };
            Area { left, top, ..content }
        })
    }
}
