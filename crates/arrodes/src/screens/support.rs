//! What every screen needs: calls back into its view, pictures for GPUI, and the numbers of its window.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use allied_gpui::{Look, Styling, TitleBar};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::gesture::Grip;
use arrodes_core::port::{Monitor, OwnWindows, System, POLL};
use gpui_kit::component::window_paddings;
use gpui_kit::{
    canvas, div, img, size, AnyElement, App, AppContext, Bounds, Context, CursorStyle, Decorations, DisplayId, Div,
    Entity, IntoElement, MouseButton, MouseDownEvent, MouseEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    ObjectFit, ParentElement, Pixels, Point, Render, RenderImage, SharedString, Size, Styled, StyledImage, Task,
    Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::place::{on_desktop, on_interface};
use super::stack::Stack;

/// A press that reaches the view.
#[track_caller]
pub fn act<T: 'static>(
    cx: &Context<'_, T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<'_, T>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let (view, button) = (cx.weak_entity(), std::panic::Location::caller());
    move |window, cx| {
        tracing::debug!(%button, "pressed");
        let _ = view.update(cx, |view, cx| f(view, window, cx));
    }
}

/// A new value that reaches the view.
#[track_caller]
pub fn change<T: 'static, V: ?Sized>(
    cx: &Context<'_, T>,
    f: impl Fn(&mut T, &V, &mut Window, &mut Context<'_, T>) + 'static,
) -> impl Fn(&V, &mut Window, &mut App) + 'static {
    let (view, field) = (cx.weak_entity(), std::panic::Location::caller());
    move |value, window, cx| {
        tracing::trace!(%field, "changed");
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

/// A window with a title bar. The system draws it, and tells when it was asked to close the window.
pub trait Titled: Render + Sized {
    /// What the title bar and the taskbar call the window.
    fn title(&self, cx: &App) -> String;
    /// The person wants the window to go. It may ask first, and goes by itself.
    fn closing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>);
}

/// Keeps the title of a window as its view names it, and leaves the way out to the view.
pub fn tend<V: Titled>(view: &Entity<V>, window: &mut Window, cx: &mut App) {
    let mut told = view.read(cx).title(cx);
    window.set_window_title(&told);
    let follow = move |view: Entity<V>, window: &mut Window, cx: &mut App| {
        let title = view.read(cx).title(cx);
        if title != told {
            window.set_window_title(&title);
            told = title;
        }
    };
    window.observe(view, cx, follow).detach();
    let view = view.downgrade();
    let own = Window::window_handle(window);
    window.on_window_should_close(cx, move |_, cx| {
        let view = view.clone();
        // once the toolkit has its answer: it still holds on to the window while it asks
        cx.spawn(async move |cx| {
            let _ = cx.update_window(own, |_, window, cx| view.update(cx, |view, cx| view.closing(window, cx)));
        })
        .detach();
        false
    });
}

/// Keeps a small window above the frame of what is recorded. That one covers the monitor and comes to the front with every press on
/// it, and then a press meant for the small window would go to the frame.
pub fn stay_in_front<V: 'static>(window: &Window, system: &System, cx: &Context<'_, V>) -> Task<()> {
    let (number, own_windows) = (number(window), system.own_windows.clone());
    cx.spawn(async move |view, cx| {
        let Some(number) = number else { return };
        loop {
            cx.background_executor().timer(POLL).await;
            if view.upgrade().is_none() {
                break;
            }
            own_windows.put_on_top(number);
        }
    })
}

/// Whether something is typed into a field of the window, so that a letter is a letter and no command.
pub fn is_typing(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("Input"))
}

/// All of the room beside the places of the main window, for a screen that stands there.
pub fn place() -> Div {
    div().flex().flex_col().flex_1().size_full().min_w_0().min_h_0()
}

/// A moment as exact as a hand can choose it: minutes, seconds and hundredths.
pub fn exact(millis: u64) -> String {
    format!("{}:{:02}.{:02}", millis / 60_000, millis / 1000 % 60, millis / 10 % 100)
}

/// Whether nobody but the app draws a frame around this window, as on some desktops.
pub fn has_no_bar(window: &Window) -> bool {
    matches!(window.window_decorations(), Decorations::Client { .. })
}

/// The title bar of our own, for a window that got none from the system.
pub fn title_bar<V: Titled>(view: &V, window: &Window, cx: &Context<'_, V>) -> Option<TitleBar> {
    if !has_no_bar(window) {
        return None;
    }
    let look = Look::of(cx);
    let bar = TitleBar::new(view.title(cx), act(cx, |view: &mut V, window, cx| view.closing(window, cx)))
        .icon(crate::brand::logo(look.density.icon_lg, window))
        .minimize(|window, _| window.minimize_window());
    Some(if window.is_resizable() { bar.maximize(|window, _| window.zoom_window()) } else { bar })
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
    let (id, bounds) = stand(monitor, cx)?;
    let options = floating(bounds, id);
    // the desktop of Linux hands no keys to a window that passes it by, as those over everything do there
    let kind = if cfg!(target_os = "linux") { WindowKind::Normal } else { options.kind };
    let window_decorations = Some(WindowDecorations::Client);
    // shown by the desk, once it no longer jumps
    Some(WindowOptions { show: false, focus: true, kind, window_decorations, ..options })
}

/// Which display of the interface a monitor is, and where it stands there. Some systems give the interface one display that
/// reaches over all monitors.
pub fn stand(monitor: &Monitor, cx: &App) -> Option<(DisplayId, Bounds<Pixels>)> {
    let (displays, id) = (cx.displays(), DisplayId::new(monitor.id));
    if let Some(display) = displays.iter().find(|display| display.id() == id) {
        return Some((id, display.bounds()));
    }
    let bounds = on_interface(monitor);
    let display = displays.iter().find(|display| display.bounds().contains(&bounds.center()))?;
    Some((display.id(), bounds))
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
        Some(RawWindowHandle::Xcb(handle)) => isize::try_from(handle.window.get()).ok(),
        // a window of a test has no number, but can be asked for things all the same
        _ => {
            cfg!(test).then(|| isize::try_from(window.window_handle().window_id().as_u64() & 0xffff_ffff).unwrap_or(0))
        }
    }
}

/// Keeps a window of the app out of the pictures and recordings this app makes. It goes at once when it is closed, so what is
/// behind it does not jump.
pub fn keep_out(window: &Window, system: &System) {
    if let Some(number) = number(window) {
        system.own_windows.hide_from_capture(number);
        system.own_windows.stand_still(number);
        system.own_windows.stand_bare(number);
    }
}

/// Puts the content of an overlay exactly over its monitor. The interface puts such a window a little too high, and a picture of
/// the screen in it would look as if the whole screen had jumped. It is shown with the keyboard when `active`, and then the
/// interface shows it before it can be put right: such a window has to be veiled until then.
pub fn cover_monitor(window: &Window, system: &System, monitor: &Monitor, active: bool, cx: &App) {
    if active {
        window.activate_window();
    }
    if let Some(number) = number(window) {
        let (own_windows, area) = (system.own_windows.clone(), monitor.area);
        // after the window was shown, which is on its way since the line above
        let settle = async move {
            if active {
                own_windows.place(number, area);
            } else {
                own_windows.show_quietly(number, area);
            }
        };
        cx.foreground_executor().spawn(settle).detach();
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

/// Hears a drag with the left button where it has left the window, as when it goes on to the next monitor. The window it began in
/// is told of it to the end, but no element is: each of them hears only what happens over it.
pub fn beyond(
    moved: impl Fn(&MouseMoveEvent, &mut Window, &mut App) + 'static,
    released: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let outside = |window: &Window, place: Point<Pixels>| {
        !Bounds { origin: Point::default(), size: window.viewport_size() }.contains(&place)
    };
    div()
        .absolute()
        .child(everywhere(move |event: &MouseMoveEvent, window, cx| {
            if event.pressed_button == Some(MouseButton::Left) && outside(window, event.position) {
                moved(event, window, cx);
            }
        }))
        .child(everywhere(move |event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left && outside(window, event.position) {
                released(event, window, cx);
            }
        }))
}

/// Tells whether the pointer is over the element this stands in, whatever else lies there. The hover of an element ends where a
/// toolbar covers it, so tools that show themselves under the pointer would be gone the moment it reaches them.
pub fn over<T: 'static>(cx: &Context<'_, T>, tell: fn(&mut T, bool, &mut Context<'_, T>)) -> impl IntoElement {
    let (moves, leaves) = (cx.weak_entity(), cx.weak_entity());
    let listen = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            if phase.capture() {
                let _ = moves.update(cx, |view, cx| tell(view, bounds.contains(&event.position), cx));
            }
        });
        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
            if phase.capture() {
                let _ = leaves.update(cx, |view, cx| tell(view, false, cx));
            }
        });
    };
    let gone = cx.weak_entity();
    // Windows sends no event when the pointer leaves the window: only the window itself is told, and drawn again
    let look = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let inside = window.is_window_hovered();
        let was = window.use_keyed_state("pointer-inside", cx, |_, _| Rc::new(Cell::new(false))).read(cx).clone();
        if was.replace(inside) && !inside {
            window.defer(cx, move |_, cx| drop(gone.update(cx, |view, cx| tell(view, false, cx))));
        }
    };
    canvas(look, listen).absolute().top_0().left_0().size_full()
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
    monitor: Monitor,
    /// Where no bar of the system is.
    free: Area,
    /// Its place among the cards in the corner, as long as it was not dragged away from there.
    seat: Cell<Option<usize>>,
    placed: Cell<Option<Area>>,
    pressed: Cell<Option<Point<Pixels>>>,
    moved: Cell<bool>,
    /// The empty room before its content, to the left and above, and how much of it the window has already.
    room: Cell<(i32, i32)>,
    given: Cell<(i32, i32)>,
}

impl Floating {
    pub fn new(system: &System, monitor: Monitor) -> Rc<Self> {
        let own_windows = system.own_windows.clone();
        Rc::new(Self {
            own_windows,
            monitor,
            free: system.screen.free(&monitor),
            seat: Cell::default(),
            placed: Cell::default(),
            pressed: Cell::default(),
            moved: Cell::default(),
            room: Cell::default(),
            given: Cell::default(),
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
        let (this, monitor) = (self.clone(), self.free);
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

    /// The part of its monitor where no bar of the system is.
    pub const fn free(&self) -> Area {
        self.free
    }

    /// Whether the person dragged it away from where it was put.
    pub fn was_moved(&self) -> bool {
        self.moved.get()
    }

    /// Its place is known again, so it is put where it is wanted from now on.
    pub fn settle(&self) {
        self.moved.set(false);
    }

    /// Says how much of the content is empty room to the left and above, so a window that was dragged keeps the rest where it is.
    pub fn leave_room(&self, room: (i32, i32)) {
        self.room.set(room);
    }

    /// The window without that room, when it stands in `window`.
    pub fn without_room(&self, window: Area) -> Area {
        let (left, top) = self.given.get();
        Area {
            left: window.left + left,
            top: window.top + top,
            width: window.width.saturating_sub(left.unsigned_abs()),
            height: window.height.saturating_sub(top.unsigned_abs()),
        }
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

    /// The same for a window that follows the pointer by its own hand: only its size and its place are looked after here.
    pub fn hold_in_place(
        self: &Rc<Self>,
        content: Div,
        place: impl Fn(Area, &mut App) -> Area + 'static,
    ) -> impl IntoElement {
        div().flex().child(content.relative().flex_none().child(self.fit(place)))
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
            let number = number(window);
            // a window the system lets nobody place from outside asks for its size itself
            if number.is_none() {
                if this.placed.replace(Some(wanted)) != Some(wanted) {
                    let content = bounds.size;
                    window.defer(cx, move |window, _| window.resize(with_frame(content, window)));
                }
                return;
            }
            let Some(number) = number.filter(|_| this.placed.replace(Some(wanted)) != Some(wanted)) else {
                return;
            };
            let (own_windows, moved) = (this.own_windows.clone(), this.moved.get());
            let room = this.room.get();
            let given = this.given.replace(room);
            let by = (given.0 - room.0, given.1 - room.1);
            // after this frame: the system tells the window its new size at once
            cx.foreground_executor()
                .spawn(async move {
                    if moved {
                        own_windows.reshape(number, by, wanted.width, wanted.height);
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
