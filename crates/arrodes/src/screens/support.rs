//! What every screen needs: calls back into its view, pictures for GPUI, and the numbers of its window.

use std::sync::Arc;

use allied_gpui::{Look, Styling, TitleBar};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Monitor, OwnWindows, System};
use gpui_kit::{
    canvas, div, img, AnyElement, App, Bounds, Context, DisplayId, IntoElement, ObjectFit, ParentElement, Pixels,
    RenderImage, SharedString, Styled, StyledImage, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::place::on_desktop;

/// A press that reaches the view.
pub fn act<T: 'static>(
    cx: &Context<'_, T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<'_, T>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = cx.weak_entity();
    move |window, cx| {
        let _ = view.update(cx, |view, cx| f(view, window, cx));
    }
}

/// A new value that reaches the view.
pub fn change<T: 'static, V: ?Sized>(
    cx: &Context<'_, T>,
    f: impl Fn(&mut T, &V, &mut Window, &mut Context<'_, T>) + 'static,
) -> impl Fn(&V, &mut Window, &mut App) + 'static {
    let view = cx.weak_entity();
    move |value, window, cx| {
        let _ = view.update(cx, |view, cx| f(view, value, window, cx));
    }
}

pub fn to_image(picture: &Bitmap) -> Arc<RenderImage> {
    let pixels = image::RgbaImage::from_raw(picture.width(), picture.height(), picture.bgra().to_vec());
    // a bitmap always holds as many bytes as its size says
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels.unwrap_or_default())]))
}

/// The title bar every window of the app has, with the mark of the app.
pub fn title_bar(
    title: impl Into<SharedString>,
    close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> TitleBar {
    let look = Look::of(cx);
    TitleBar::new(title, close).icon(crate::brand::mark(look.density.icon_lg, look.color.text_secondary))
}

/// The picture of a tile, or its empty place while there is none.
pub fn cover(picture: Option<Arc<RenderImage>>, cx: &App) -> impl FnOnce(Pixels) -> AnyElement + 'static {
    let empty = Look::of(cx).color.surface_active;
    move |corner| match picture {
        Some(picture) => img(picture).size_full().object_fit(ObjectFit::Cover).rounded(corner).into_any_element(),
        None => div().size_full().rounded(corner).bg(empty).into_any_element(),
    }
}

/// A line of secondary text.
pub fn hint(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let look = Look::of(cx);
    div().text(&look.text.copy_13).text_color(look.color.text_secondary).child(text.into())
}

/// A window without a frame that covers the whole monitor and lies over everything.
pub fn overlay(monitor: &Monitor, cx: &App) -> Option<WindowOptions> {
    let id = DisplayId::new(monitor.id);
    let bounds = cx.displays().iter().find(|display| display.id() == id)?.bounds();
    Some(floating(bounds, id))
}

/// A window without a frame over everything. Its ground is clear, so only what is drawn in it is seen.
pub fn floating(bounds: Bounds<Pixels>, display: DisplayId) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: Some(display),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    }
}

/// The number the system has for a window.
pub fn number(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Keeps a window of the app out of the pictures and recordings of the person.
pub fn keep_out(window: &Window, system: &System) {
    if let Some(number) = number(window) {
        system.own_windows.hide_from_capture(number);
    }
}

/// Makes a floating window exactly as large as its content and puts it where `place` says, so nothing around the content
/// catches a click. It stands beside the content, inside the same parent, and draws nothing.
pub fn fitted(
    own_windows: Arc<dyn OwnWindows>,
    monitor: Monitor,
    place: impl Fn(Area) -> Area + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let content = on_desktop(&monitor, Bounds { origin: gpui_kit::Point::default(), size: bounds.size });
            if let Some(number) = number(window) {
                own_windows.place(number, place(content));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
