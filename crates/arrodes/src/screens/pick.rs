//! Picking what is captured, on a frozen picture of the desktop. Every monitor has a window of its own; what they share is
//! in [`PickState`].

use std::sync::Arc;

use allied_gpui::{
    shadows, Button, Icon, Look, ScreenNote, Segmented, SelectionFrame, Styling, Tone, ToolButton, Toolbar,
    ToolbarSeparator,
};
use arrodes_core::area::Area;
use arrodes_core::gesture::{Pick, Picked};
use arrodes_core::port::Monitor;
use arrodes_core::settings::Source;
use gpui_kit::{
    div, img, prelude::FluentBuilder, relative, App, AppContext, Context, CursorStyle, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Render, RenderImage, Styled, Window,
};

use super::place::{round, View};
use super::support::{act, change, keep_out, to_image};
use crate::studio::{Picking, Purpose, Studio};

/// How much the loupe enlarges.
const LOUPE: f32 = 4.0;

/// What the windows of all monitors share.
pub struct PickState {
    studio: Entity<Studio>,
    picking: Picking,
    source: Source,
    pick: Pick,
    /// The pointer, in desktop pixels.
    at: (i32, i32),
    /// The monitor chosen in the bar; `None` for the one with the pointer.
    monitor: Option<u64>,
    /// The main window has asked what to take already, so nothing of it is asked again.
    asked: bool,
}

impl PickState {
    pub fn new(studio: Entity<Studio>, picking: Picking, at: (i32, i32), asked: bool) -> Self {
        let source = picking.source;
        Self { studio, picking, source, pick: Pick::default(), at, monitor: None, asked }
    }

    fn monitor_at(&self, place: (i32, i32)) -> Option<Monitor> {
        let point = Area { left: place.0, top: place.1, width: 1, height: 1 };
        self.picking.monitors.iter().find(|m| point.within(m.area).is_some()).copied()
    }

    fn chosen_monitor(&self) -> Option<Monitor> {
        let named = self.monitor.and_then(|id| self.picking.monitors.iter().find(|m| m.id == id).copied());
        named.or_else(|| self.monitor_at(self.at))
    }

    /// What a click would take now.
    fn lit(&self) -> Option<Area> {
        match self.source {
            Source::Monitor | Source::Tab => self.chosen_monitor().map(|m| m.area),
            Source::Window | Source::Region => self.picking.frame_at(self.at),
        }
    }

    fn finish(&mut self, area: Option<Area>, cx: &mut Context<'_, Self>) {
        if let Some(area) = area {
            self.studio.update(cx, |studio, cx| studio.picked(area, cx));
        }
    }

    fn release(&mut self, place: (i32, i32), cx: &mut Context<'_, Self>) {
        let picked = match self.pick.release(place) {
            None => None,
            // only a region is dragged; for a window or a monitor the place where the button goes up counts
            Some(Picked::Area(area)) if self.source == Source::Region => Some(area),
            Some(_) => self.lit(),
        };
        self.finish(picked, cx);
    }

    fn set_purpose(&mut self, purpose: Purpose, cx: &mut Context<'_, Self>) {
        self.picking.purpose = purpose;
        self.studio.update(cx, |studio, _| studio.set_purpose(purpose));
        cx.notify();
    }
}

/// The picking screen on one monitor.
pub struct PickScreen {
    state: Entity<PickState>,
    monitor: Monitor,
    view: View,
    picture: Arc<RenderImage>,
    focus: FocusHandle,
}

impl PickScreen {
    pub fn new(state: Entity<PickState>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let system = state.read(cx).studio.read(cx).system().clone();
        keep_out(window, &system);
        let shot = state.read(cx).picking.shot.clone();
        let start = (shot.area.left, shot.area.top);
        let local = Area { left: monitor.area.left - start.0, top: monitor.area.top - start.1, ..monitor.area };
        let part = shot.picture.crop(local).unwrap_or_else(|| shot.picture.clone());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // places are kept in desktop pixels, so the view starts at the zero of the desktop
        Self { state, monitor, view: View::of_monitor(&monitor, (0, 0)), picture: to_image(&part), focus }
    }

    fn tell(&self, cx: &mut Context<'_, Self>, f: impl FnOnce(&mut PickState, &mut Context<'_, PickState>)) {
        self.state.update(cx, |state, cx| {
            f(state, cx);
            cx.notify();
        });
    }

    fn cancel(&self, cx: &mut Context<'_, Self>) {
        let studio = self.state.read(cx).studio.clone();
        studio.update(cx, Studio::cancel_picking);
    }

    fn tools(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let words = state.studio.read(cx).words();
        let purpose = usize::from(state.picking.purpose == Purpose::Video);
        let source = match state.source {
            Source::Region => 0,
            Source::Window => 1,
            Source::Monitor | Source::Tab => 2,
        };
        let has_last = state.studio.read(cx).settings().last_region.is_some();
        let cancel =
            ToolButton::new("cancel", Icon::Close, words.cancel_key(), act(cx, |screen, _, cx| screen.cancel(cx)));
        if state.asked {
            return Toolbar::new().child(cancel.show_label());
        }
        // for the last moments only a place is chosen
        let purposes = (state.picking.purpose != Purpose::Moments).then(|| {
            Segmented::new(
                "purpose",
                [words.capture(), words.record()],
                purpose,
                change(cx, |screen, chosen: &usize, _, cx| {
                    let purpose = if *chosen == 0 { Purpose::Picture } else { Purpose::Video };
                    screen.tell(cx, |state, cx| state.set_purpose(purpose, cx));
                }),
            )
        });
        let between = purposes.is_some().then_some(ToolbarSeparator);
        Toolbar::new()
            .children(purposes)
            .children(between)
            .child(Segmented::new(
                "source",
                [words.region(), words.window(), words.monitor()],
                source,
                change(cx, |screen, chosen: &usize, _, cx| {
                    let source = [Source::Region, Source::Window, Source::Monitor][*chosen];
                    screen.tell(cx, |state, _| state.source = source);
                }),
            ))
            .child(ToolbarSeparator)
            .child(Button::new("last-region", words.last_region()).tone(Tone::Ghost).disabled(!has_last).on_click(act(
                cx,
                |screen, _, cx| {
                    let last = screen.state.read(cx).studio.read(cx).settings().last_region;
                    screen.tell(cx, |state, cx| state.finish(last.map(Area::from), cx));
                },
            )))
            .child(cancel.show_label())
    }

    /// The bar with which a monitor is chosen by name.
    fn monitors(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let words = state.studio.read(cx).words();
        let ids: Vec<u64> = state.picking.monitors.iter().map(|m| m.id).collect();
        let chosen = state.monitor.and_then(|id| ids.iter().position(|i| *i == id)).map_or(0, |i| i + 1);
        let names = std::iter::once(words.monitor_with_pointer().to_owned())
            .chain((1..=ids.len()).map(|n| words.monitor_number(n)));
        let video = state.picking.purpose != Purpose::Picture;
        Toolbar::new()
            .child(Segmented::new(
                "monitor",
                names,
                chosen,
                change(cx, move |screen, chosen: &usize, _, cx| {
                    let id = chosen.checked_sub(1).and_then(|i| ids.get(i).copied());
                    screen.tell(cx, |state, _| state.monitor = id);
                }),
            ))
            .when(!video, |bar| {
                bar.child(Button::new("everything", words.all_monitors()).tone(Tone::Ghost).on_click(act(
                    cx,
                    |screen, _, cx| {
                        let studio = screen.state.read(cx).studio.clone();
                        studio.update(cx, Studio::picked_everything);
                    },
                )))
            })
            .child(ToolbarSeparator)
            .child(Button::new("take", if video { words.record() } else { words.capture() }).on_click(act(
                cx,
                |screen, _, cx| {
                    let area = screen.state.read(cx).chosen_monitor().map(|m| m.area);
                    screen.tell(cx, |state, cx| state.finish(area, cx));
                },
            )))
    }

    /// The pixels around the pointer, enlarged, and where they are.
    fn loupe(&self, at: (i32, i32), cx: &App) -> impl IntoElement {
        let look = Look::of(cx);
        let (c, d, part) = (&look.color, &look.density, &look.part);
        let large = View { zoom: self.view.zoom * LOUPE, ..self.view };
        let whole = large.bounds(self.monitor.area);
        #[allow(clippy::cast_precision_loss, reason = "a desktop is far smaller than what f32 holds exactly")]
        let place = (at.0 as f32, at.1 as f32);
        let (middle, here) = (large.to_window(place), self.view.to_window(place));
        let (width, height) = (part.loupe_width, part.loupe_height);
        let room = self.view.bounds(self.monitor.area).size;
        let gap = d.section_gap;
        let left = if here.x + width + gap > room.width { here.x - width - gap } else { here.x + gap };
        let below = here.y + height + d.region_gap + gap;
        let top = if below > room.height { here.y - height - d.region_gap - gap } else { here.y + gap };
        let cross = |line: gpui_kit::Div| line.absolute().bg(c.accent_default);
        div()
            .absolute()
            .left(left)
            .top(top)
            .w(width)
            .overflow_hidden()
            .rounded(look.radius.card)
            .bg(c.surface_overlay)
            .shadow(shadows(look.elevation.menu))
            .child(
                div()
                    .relative()
                    .w(width)
                    .h(height)
                    .overflow_hidden()
                    .child(
                        img(self.picture.clone())
                            .absolute()
                            .left(width / 2.0 - middle.x)
                            .top(height / 2.0 - middle.y)
                            .w(whole.size.width)
                            .h(whole.size.height),
                    )
                    .child(cross(div()).left(relative(0.5)).top_0().h_full().w(look.border.focus))
                    .child(cross(div()).top(relative(0.5)).left_0().w_full().h(look.border.focus)),
            )
            .child(
                div()
                    .p(d.inset_tight)
                    .text_center()
                    .text(&look.text.label_12_mono)
                    .text_color(c.text_primary)
                    .child(format!("{}, {}", at.0 - self.monitor.area.left, at.1 - self.monitor.area.top)),
            )
    }
}

impl Render for PickScreen {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let state = self.state.read(cx);
        let words = state.studio.read(cx).words();
        let (at, source) = (state.at, state.source);
        let here = state.monitor_at(at).is_some_and(|m| m.id == self.monitor.id);
        let dragged = state.pick.area().filter(|_| source == Source::Region);
        let seen = dragged.or_else(|| state.lit()).and_then(|area| area.within(self.monitor.area));
        let many = state.picking.monitors.len() > 1;
        let size = dragged.map(|area| (area, format!("{} × {}", area.width, area.height)));
        let line = look.border.default;
        #[allow(clippy::cast_precision_loss, reason = "a desktop is far smaller than what f32 holds exactly")]
        let pointer = self.view.to_window((at.0 as f32, at.1 as f32));
        let hair = |hair: gpui_kit::Div| hair.absolute().bg(look.color.accent_default);
        let bounds = seen.map(|area| self.view.bounds(area));
        div()
            .id("pick")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .cursor(if source == Source::Region { CursorStyle::Crosshair } else { CursorStyle::PointingHand })
            .on_key_down(cx.listener(|screen, event: &KeyDownEvent, _, cx| match event.keystroke.key.as_str() {
                "escape" => screen.cancel(cx),
                "enter" | "space" => {
                    let area = screen.state.read(cx).lit();
                    screen.tell(cx, |state, cx| state.finish(area, cx));
                }
                _ => {}
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|screen, event: &MouseDownEvent, _, cx| {
                    let place = round(screen.view.to_picture(event.position));
                    screen.tell(cx, |state, _| state.pick.press(place));
                }),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(|screen, _: &MouseDownEvent, _, cx| screen.cancel(cx)))
            .on_mouse_move(cx.listener(|screen, event: &MouseMoveEvent, _, cx| {
                let place = round(screen.view.to_picture(event.position));
                screen.tell(cx, |state, _| {
                    state.at = place;
                    state.pick.move_to(place);
                });
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|screen, event: &MouseUpEvent, _, cx| {
                    let place = round(screen.view.to_picture(event.position));
                    screen.tell(cx, |state, cx| state.release(place, cx));
                }),
            )
            .child(img(self.picture.clone()).absolute().top_0().left_0().size_full())
            .map(|screen| match bounds {
                Some(bounds) => screen.child(SelectionFrame::new(bounds).shade()),
                None => screen.child(div().absolute().top_0().left_0().size_full().bg(look.color.surface_scrim)),
            })
            .when(here && source == Source::Region, |screen| {
                screen
                    .child(hair(div()).left_0().w_full().h(line).top(pointer.y))
                    .child(hair(div()).top_0().h_full().w(line).left(pointer.x))
                    .child(self.loupe(at, cx))
            })
            .children(size.and_then(|(area, text)| {
                let bounds = self.view.bounds(area.within(self.monitor.area)?);
                let above = bounds.origin.y - look.density.control_sm - look.density.inset;
                Some(
                    div()
                        .absolute()
                        .left(bounds.origin.x)
                        .top(above.max(look.density.inset))
                        .child(ScreenNote::new(text)),
                )
            }))
            .when(here && dragged.is_none(), |screen| {
                screen.child(
                    div()
                        .absolute()
                        .top(look.density.section_gap)
                        .left_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(look.density.stack_gap)
                        .child(self.tools(cx))
                        .child(ScreenNote::new(match source {
                            Source::Monitor | Source::Tab => words.monitor_hint(),
                            Source::Window => words.window_hint(),
                            Source::Region => words.pick_hint(),
                        })),
                )
            })
            .when(here && many && source == Source::Monitor, |screen| {
                screen.child(
                    div()
                        .absolute()
                        .bottom(look.density.region_gap)
                        .left_0()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(self.monitors(cx)),
                )
            })
    }
}

/// The shared state, made where the windows are opened.
pub fn state(studio: &Entity<Studio>, picking: Picking, asked: bool, cx: &mut App) -> Entity<PickState> {
    let at = studio.read(cx).system().screen.pointer();
    let studio = studio.clone();
    cx.new(|_| PickState::new(studio, picking, at, asked))
}
