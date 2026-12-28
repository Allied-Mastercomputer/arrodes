//! What every screen needs: calls back into its view, pictures for GPUI, and the numbers of its window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use allied_gpui::{shadows, Look, Styling, TitleBar};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::gesture::Grip;
use arrodes_core::port::{Monitor, OwnWindows, System};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::window_paddings;
use gpui_kit::{
    canvas, div, img, size, AnyElement, App, Bounds, Context, CursorStyle, DisplayId, Div, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, MouseEvent, MouseMoveEvent, ObjectFit, ParentElement, Pixels, Point,
    RenderImage, SharedString, Size, StatefulInteractiveElement, Styled, StyledImage, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::place::on_desktop;
use super::stack::Stack;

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

/// The same for a picture one can see through. A drawing keeps its colours multiplied by how much they cover; the window wants them
/// as they are.
pub fn to_clear_image(picture: &Bitmap) -> Arc<RenderImage> {
    let mut picture = picture.clone();
    for pixel in picture.bgra_mut().as_chunks_mut::<4>().0 {
        let cover = u16::from(pixel[3]);
        if (1..255).contains(&cover) {
            for part in &mut pixel[..3] {
                *part = u8::try_from(u16::from(*part) * 255 / cover).unwrap_or(u8::MAX);
            }
        }
    }
    to_image(&picture)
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

/// A control that says what it does, and the key for it, when the mouse rests on it. The words are those it is named with.
pub fn told(name: &str, key: Option<&str>, control: impl IntoElement) -> impl IntoElement {
    let text = SharedString::from(key.map_or_else(|| name.to_owned(), |key| format!("{name} ({key})")));
    let id = SharedString::from(format!("told {name}"));
    div().id(id).flex_none().child(control).tooltip(move |window, cx| {
        let (look, text) = (Look::of(cx), text.clone());
        Tooltip::element(move |_, _| div().debug_selector(|| format!("tooltip {text}")).child(text.clone()))
            .bg(look.color.surface_overlay)
            .border_color(look.color.line_strong)
            .rounded(look.radius.tooltip)
            .shadow(shadows(look.elevation.tooltip))
            .text(&look.text.label_12)
            .text_color(look.color.text_primary)
            .build(window, cx)
    })
}

/// A window without a frame that covers the whole monitor and lies over everything.
pub fn overlay(monitor: &Monitor, cx: &App) -> Option<WindowOptions> {
    let id = DisplayId::new(monitor.id);
    let bounds = cx.displays().iter().find(|display| display.id() == id)?.bounds();
    // shown by the desk, once it no longer jumps
    Some(WindowOptions { show: false, focus: true, ..floating(bounds, id) })
}

/// A window without a frame over everything. Its ground is clear, so only what is drawn in it is seen.
pub fn floating(bounds: Bounds<Pixels>, display: DisplayId) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // it says something in passing: the person goes on typing elsewhere
        focus: false,
        display_id: Some(display),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some(crate::brand::APP_ID.to_owned()),
        ..WindowOptions::default()
    }
}

/// The number the system has for a window.
pub fn number(window: &Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok();
    match handle.map(|handle| handle.as_raw()) {
        Some(RawWindowHandle::Win32(handle)) => Some(handle.hwnd.get()),
        // a window of a test has no number, but can be asked for things all the same
        _ => {
            cfg!(test).then(|| isize::try_from(window.window_handle().window_id().as_u64() & 0xffff_ffff).unwrap_or(0))
        }
    }
}

/// Keeps a window of the app out of the pictures and recordings of the person. It goes at once when it is closed, so what is
/// behind it does not jump.
pub fn keep_out(window: &Window, system: &System) {
    if let Some(number) = number(window) {
        system.own_windows.hide_from_capture(number);
        system.own_windows.stand_still(number);
    }
}

/// Puts the content of an overlay exactly over its monitor. The interface puts such a window a little too high, and a picture of
/// the screen in it would look as if the whole screen had jumped. It is shown with the keyboard when `active`.
pub fn cover_monitor(window: &Window, system: &System, monitor: &Monitor, active: bool, cx: &App) {
    if active {
        window.activate_window();
    }
    if let Some(number) = number(window) {
        let (own_windows, area) = (system.own_windows.clone(), monitor.area);
        // after the window was shown, which is on its way since the line above
        cx.foreground_executor().spawn(async move { own_windows.place(number, area) }).detach();
    }
}

/// Hears the mouse wherever it is in the window. An element only hears it while nothing lies over it, so a drag would end at
/// the first tool it passes. Stands before its brothers: what lies over it comes first and can keep an event to itself.
pub fn everywhere<E: MouseEvent>(heard: impl Fn(&E, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let listen = move |_, (), window: &mut Window, _: &mut App| {
        window.on_mouse_event(move |event: &E, phase, window, cx| {
            if phase.bubble() {
                heard(event, window, cx);
            }
        });
    };
    canvas(|_, _, _| {}, listen).absolute().size_0()
}

/// The size a window is given so that its content has the wanted one. Where the system draws no frame the interface draws
/// one with a shadow around the content, and that is part of the window.
pub fn with_frame(content: Size<Pixels>, window: &Window) -> Size<Pixels> {
    let around = window_paddings(window);
    size(content.width + around.left + around.right, content.height + around.top + around.bottom)
}

/// A window without a frame, exactly as large as its content, so nothing around the content catches a click. It stands where
/// it is put until the person drags it away.
pub struct Floating {
    own_windows: Arc<dyn OwnWindows>,
    /// The system lets no app size its own windows from outside: the window asks for its size itself.
    sizes_itself: bool,
    monitor: Monitor,
    /// Its place among the cards in the corner, as long as it was not dragged away from there.
    seat: Cell<Option<usize>>,
    placed: Cell<Option<Area>>,
    pressed: Cell<Option<Point<Pixels>>>,
    moved: Cell<bool>,
}

impl Floating {
    pub fn new(system: &System, monitor: Monitor) -> Rc<Self> {
        let own_windows = system.own_windows.clone();
        let sizes_itself = !system.capabilities.own_windows.is_ready();
        Rc::new(Self {
            own_windows,
            sizes_itself,
            monitor,
            seat: Cell::default(),
            placed: Cell::default(),
            pressed: Cell::default(),
            moved: Cell::default(),
        })
    }

    /// One of the cards in the lower right corner, above those that are there already.
    pub fn in_corner(system: &System, monitor: Monitor, cx: &mut App) -> Rc<Self> {
        let floating = Self::new(system, monitor);
        floating.seat.set(Some(Stack::of(cx).update(cx, |stack, _| stack.join(monitor.id))));
        floating
    }

    /// The card goes, or was dragged elsewhere: those above it come down.
    pub fn leave_corner(&self, cx: &mut App) {
        let Some(key) = self.seat.take() else { return };
        Stack::of(cx).update(cx, |stack, cx| {
            if stack.leave(key) {
                cx.notify();
            }
        });
    }

    /// Like [`Self::hold`], in the corner of the monitor.
    pub fn hold_in_corner(self: &Rc<Self>, content: Div, gap: i32) -> impl IntoElement {
        let (this, monitor) = (self.clone(), self.monitor.area);
        self.hold(content, move |content, cx| {
            let height = content.height.cast_signed() + gap;
            let lift = this.seat.get().map_or(0, |key| {
                Stack::of(cx).update(cx, |stack, cx| {
                    let (lift, changed) = stack.stand(key, height);
                    if changed {
                        cx.notify();
                    }
                    lift
                })
            });
            let right = monitor.left.saturating_add_unsigned(monitor.width) - content.width.cast_signed() - gap;
            let bottom = monitor.top.saturating_add_unsigned(monitor.height) - height - lift;
            Area { left: right, top: bottom.max(monitor.top), ..content }
        })
    }

    /// Whether the person dragged it away from where it was put.
    pub fn was_moved(&self) -> bool {
        self.moved.get()
    }

    /// Its place is known again, so it is put where it is wanted from now on.
    pub fn settle(&self) {
        self.moved.set(false);
    }

    /// Where the window stands, once its content was measured; in pixels of the desktop.
    pub fn placed(&self) -> Option<Area> {
        self.placed.get()
    }

    /// The whole of the window. `place` says where it goes when its content has the given size.
    pub fn hold(self: &Rc<Self>, content: Div, place: impl Fn(Area, &mut App) -> Area + 'static) -> impl IntoElement {
        let (press, pull) = (self.clone(), self.clone());
        div()
            .flex()
            .child(everywhere(move |event: &MouseDownEvent, _, _| press.pressed.set(Some(event.position))))
            .child(everywhere(move |event: &MouseMoveEvent, window, cx| pull.pull(event, window, cx)))
            // as large as it wants to be: the window follows the content, and never presses it together
            .child(content.relative().flex_none().child(self.fit(place)))
    }

    /// A press that goes on is a drag; a press that stays is meant for a button.
    fn pull(&self, event: &MouseMoveEvent, window: &Window, cx: &mut App) {
        let held = self.pressed.get().filter(|_| event.pressed_button == Some(MouseButton::Left));
        let Some(from) = held else { return };
        let way = event.position - from;
        if way.x.abs().max(way.y.abs()) < Look::of(cx).density.inset {
            return;
        }
        self.pressed.set(None);
        self.moved.set(true);
        self.leave_corner(cx);
        if let Some(number) = number(window) {
            self.own_windows.start_move(number);
        }
    }

    fn fit(self: &Rc<Self>, place: impl Fn(Area, &mut App) -> Area + 'static) -> impl IntoElement {
        let this = self.clone();
        let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let wanted = place(on_desktop(&this.monitor, Bounds { origin: Point::default(), size: bounds.size }), cx);
            if this.sizes_itself {
                if this.placed.replace(Some(wanted)) != Some(wanted) {
                    let content = bounds.size;
                    window.defer(cx, move |window, _| window.resize(with_frame(content, window)));
                }
                return;
            }
            let Some(number) = number(window).filter(|_| this.placed.replace(Some(wanted)) != Some(wanted)) else {
                return;
            };
            let (own_windows, moved) = (this.own_windows.clone(), this.moved.get());
            // after this frame: the system tells the window its new size at once
            cx.foreground_executor()
                .spawn(async move {
                    if moved {
                        own_windows.resize(number, wanted.width, wanted.height);
                    } else {
                        own_windows.place(number, wanted);
                    }
                })
                .detach();
        };
        canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full()
    }
}

/// The pointer over a part of a frame that can be held.
pub fn grip_cursor(grip: Grip) -> CursorStyle {
    match grip {
        Grip::Inside => CursorStyle::OpenHand,
        Grip::Edges { left, top, right, bottom } => match (left || right, top || bottom) {
            (true, true) if left == top => CursorStyle::ResizeUpLeftDownRight,
            (true, true) => CursorStyle::ResizeUpRightDownLeft,
            (true, false) => CursorStyle::ResizeLeftRight,
            _ => CursorStyle::ResizeUpDown,
        },
    }
}
