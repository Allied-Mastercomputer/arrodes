//! Picking what is captured, on a frozen picture of the desktop. Every monitor has a window of its own; what they share is
//! in [`PickState`].

use std::sync::Arc;

use allied_gpui::{
    Button, Checkbox, FloatingCard, Icon, Look, Loupe, ScreenNote, SelectionFrame, Tone, ToolButton, Toolbar,
    ToolbarSeparator,
};
use arrodes_core::area::Area;
use arrodes_core::gesture::{Pick, Picked};
use arrodes_core::port::{Monitor, Program};
use arrodes_core::settings::{Settings, Source};
use gpui_kit::{
    div, img, prelude::FluentBuilder, App, AppContext, Context, CursorStyle, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, RenderImage, Styled, Window,
};

use super::place::{round, View};
use super::support::{act, beyond, change, keep_out, to_image};
use crate::studio::{Picking, Purpose, Studio};

/// How much the loupe enlarges.
const LOUPE: f32 = 4.0;

/// A setting that is on or off.
type Flag = fn(&mut Settings) -> &mut bool;

/// What the window of one monitor shows. It is drawn again only when this changes: the mouse is on one monitor, and drawing
/// the others with every movement makes the pictures of this one come unevenly.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shown {
    /// The pointer, when it is on this monitor.
    at: Option<(i32, i32)>,
    source: Source,
    /// All of what would be taken, when a part of it is on this monitor, and whether it is being dragged.
    area: Option<Area>,
    dragged: bool,
}

/// What the windows of all monitors share.
pub struct PickState {
    studio: Entity<Studio>,
    picking: Picking,
    source: Source,
    pick: Pick,
    /// Space is held: the region that is drawn goes along with the pointer.
    carries: bool,
    /// The pointer, in desktop pixels.
    at: (i32, i32),
    /// The programs that can be recorded by themselves.
    apps: Vec<Program>,
}

/// Something of what the windows share may be another now. An event, as `notify` would draw every window that reads the state,
/// whether it shows the change or not.
pub struct Told;

impl EventEmitter<Told> for PickState {}

impl PickState {
    pub fn new(studio: Entity<Studio>, picking: Picking, at: (i32, i32), apps: Vec<Program>) -> Self {
        let source = picking.source;
        Self { studio, picking, source, pick: Pick::default(), carries: false, at, apps }
    }

    fn monitor_at(&self, place: (i32, i32)) -> Option<Monitor> {
        let point = Area { left: place.0, top: place.1, width: 1, height: 1 };
        self.picking.monitors.iter().find(|m| point.within(m.area).is_some()).copied()
    }

    /// The program that is recorded when its window is pressed.
    fn app(&self) -> Option<(Program, Area)> {
        if self.picking.purpose != Purpose::Video || self.source != Source::Window {
            return None;
        }
        let (lit, monitor) = (self.lit()?, self.monitor_at(self.at)?);
        let app = self.apps.iter().find(|app| app.area.within(monitor.area) == Some(lit))?;
        Some((app.clone(), lit))
    }

    /// What a click would take now.
    fn lit(&self) -> Option<Area> {
        match self.source {
            Source::Monitor | Source::Tab => self.monitor_at(self.at).map(|m| m.area),
            Source::Window | Source::Region => self.picking.frame_at(self.at),
        }
    }

    fn shown_on(&self, monitor: &Monitor) -> Shown {
        let dragged = self.pick.area().filter(|_| self.source == Source::Region);
        let area = dragged.or_else(|| self.lit()).filter(|area| area.within(monitor.area).is_some());
        let here = self.monitor_at(self.at).is_some_and(|m| m.id == monitor.id);
        Shown { at: here.then_some(self.at), source: self.source, area, dragged: dragged.is_some() }
    }

    fn finish(&mut self, area: Option<Area>, cx: &mut Context<'_, Self>) {
        tracing::info!(?area, source = ?self.source, purpose = ?self.picking.purpose, "picked");
        if let Some(area) = area {
            let (video, source) = (self.picking.purpose == Purpose::Video, self.source);
            self.studio.update(cx, |studio, cx| {
                if video {
                    // an app that was pressed is recorded as an app, and not as the place where it stands
                    studio.set_source(Purpose::Video, source, cx);
                } else {
                    studio.takes_as(source);
                }
                studio.picked(area, cx);
            });
        }
    }

    fn release(&mut self, place: (i32, i32), cx: &mut Context<'_, Self>) {
        self.carries = false;
        let picked = match self.pick.release(place) {
            None => None,
            // only a region is dragged; for a window or a monitor the place where the button goes up counts
            Some(Picked::Area(area)) if self.source == Source::Region => Some(area),
            Some(_) => self.lit(),
        };
        self.finish(picked, cx);
    }
}

/// The picking screen on one monitor.
pub struct PickScreen {
    state: Entity<PickState>,
    monitor: Monitor,
    view: View,
    picture: Arc<RenderImage>,
    shown: Shown,
    focus: FocusHandle,
    /// How many times it was drawn.
    #[cfg(test)]
    pub(super) drawn: usize,
}

impl PickScreen {
    pub fn new(state: Entity<PickState>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&state, |screen, state, _: &Told, cx| {
            let shown = state.read(cx).shown_on(&screen.monitor);
            if shown != screen.shown {
                screen.shown = shown;
                cx.notify();
            }
        })
        .detach();
        let shown = state.read(cx).shown_on(&monitor);
        let system = state.read(cx).studio.read(cx).system().clone();
        keep_out(window, &system);
        let shot = state.read(cx).picking.shot.clone();
        let start = (shot.area.left, shot.area.top);
        let local = Area { left: monitor.area.left - start.0, top: monitor.area.top - start.1, ..monitor.area };
        let part = shot.picture.crop(local).unwrap_or_else(|| shot.picture.clone());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // places are kept in desktop pixels, so the view starts at the zero of the desktop
        Self {
            state,
            monitor,
            view: View::of_monitor(&monitor, (0, 0)),
            picture: to_image(&part),
            shown,
            focus,
            #[cfg(test)]
            drawn: 0,
        }
    }

    fn tell(&self, cx: &mut Context<'_, Self>, f: impl FnOnce(&mut PickState, &mut Context<'_, PickState>)) {
        self.state.update(cx, |state, cx| {
            f(state, cx);
            cx.emit(Told);
        });
    }

    fn moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let (place, square) = (round(self.view.to_picture(event.position)), event.modifiers.shift);
        self.tell(cx, |state, _| {
            state.at = place;
            state.pick.hold_square(square);
            if state.carries {
                state.pick.carry_to(place);
            } else {
                state.pick.move_to(place);
            }
        });
    }

    fn released(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let place = round(self.view.to_picture(event.position));
        tracing::debug!(?place, window = ?event.position, monitor = self.monitor.id, "mouse up");
        self.tell(cx, |state, cx| state.release(place, cx));
    }

    fn cancel(&self, cx: &mut Context<'_, Self>) {
        tracing::debug!(monitor = self.monitor.id, "picking given up");
        let studio = self.state.read(cx).studio.clone();
        studio.update(cx, Studio::cancel_picking);
    }

    fn tools(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let settings = state.studio.read(cx).settings();
        let words = state.studio.read(cx).words();
        let (purpose, now) = (state.picking.purpose, state.source);
        let tabs = state.studio.read(cx).system().capabilities.tab_capture.is_ready();
        // a tab is chosen in the browser, and there is no picture of one alone
        let tab = (purpose == Purpose::Video && tabs).then(|| {
            let choose = act(cx, |screen: &mut Self, _, cx| {
                let studio = screen.state.read(cx).studio.clone();
                studio.update(cx, |studio, cx| studio.see_previews(Source::Tab, None, cx));
            });
            ToolButton::new("tab", Icon::PanelTop, words.browser_tab(), choose)
        });
        let kind = |id: &'static str, icon, label: &'static str, source| {
            let choose = act(cx, move |screen: &mut Self, _, cx| screen.tell(cx, |state, _| state.source = source));
            ToolButton::new(id, icon, label, choose).pressed(now == source)
        };
        let kinds = [
            Some(kind("screen", Icon::Screen, words.monitor(), Source::Monitor)),
            Some(kind("app", Icon::Window, words.app(), Source::Window)),
            tab,
            Some(kind("region", Icon::Region, words.region(), Source::Region)),
        ];
        let same = settings.last_region.map(|last| {
            let same = act(cx, move |screen: &mut Self, _, cx| {
                screen.tell(cx, |state, cx| state.finish(Some(last.into()), cx));
            });
            let button = ToolButton::new("same", Icon::RotateCcw, words.same_region(), same);
            button.keys((now == Source::Region).then_some("R"))
        });
        let later = (purpose == Purpose::Picture).then(|| {
            let on = settings.delay > 0;
            let flip = act(cx, move |screen: &mut Self, _, cx| {
                let studio = screen.state.read(cx).studio.clone();
                studio.update(cx, |studio, cx| studio.change_settings(|s| s.delay = if on { 0 } else { 3 }, cx));
                cx.notify();
            });
            ToolButton::new("later", Icon::Timer, words.after_three_seconds(), flip).pressed(on)
        });
        let previews = (purpose == Purpose::Video && now != Source::Region).then(|| {
            let see = act(cx, move |screen: &mut Self, _, cx| {
                let studio = screen.state.read(cx).studio.clone();
                studio.update(cx, |studio, cx| studio.see_previews(now, None, cx));
            });
            ToolButton::new("previews", Icon::Images, words.see_previews(), see)
        });
        let several = purpose == Purpose::Picture && now == Source::Monitor && state.picking.monitors.len() > 1;
        let all = several.then(|| {
            let all = act(cx, |screen: &mut Self, _, cx| {
                let studio = screen.state.read(cx).studio.clone();
                studio.update(cx, Studio::picked_everything);
            });
            ToolButton::new("everything", Icon::Maximize, words.all_monitors(), all)
        });
        let cancel = act(cx, |screen: &mut Self, _, cx| screen.cancel(cx));
        Toolbar::new()
            .children(kinds.into_iter().flatten())
            .child(ToolbarSeparator)
            .children(all)
            .children(same)
            .children(later)
            .children(previews)
            .child(ToolbarSeparator)
            .child(ToolButton::new("cancel", Icon::Close, words.cancel(), cancel).keys(["Esc"]))
    }

    /// What goes into the video of the app under the pointer, and whether the whole of it is recorded.
    fn app_card(&self, app: &Program, area: Area, cx: &Context<'_, Self>) -> FloatingCard {
        let look = Look::of(cx);
        let studio = self.state.read(cx).studio.read(cx);
        let (words, settings) = (studio.words(), studio.settings());
        let takes: [(&'static str, &'static str, bool, Flag); 3] = [
            ("camera", words.webcam(), settings.webcam, |s| &mut s.webcam),
            ("microphone", words.microphone(), settings.microphone, |s| &mut s.microphone),
            ("sound", words.system_sound(), settings.system_sound, |s| &mut s.system_sound),
        ];
        let takes = takes.map(|(id, label, on, field)| {
            let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
                let (on, studio) = (*on, screen.state.read(cx).studio.clone());
                studio.update(cx, |studio, cx| studio.change_settings(|s| *field(s) = on, cx));
                cx.notify();
            });
            Checkbox::new(id, label, on, flip)
        });
        let record = act(cx, move |screen: &mut Self, _, cx| {
            screen.tell(cx, |state, cx| state.finish(Some(area), cx));
        });
        let wanted = app.clone();
        let part = act(cx, move |screen: &mut Self, _, cx| {
            let (studio, wanted) = (screen.state.read(cx).studio.clone(), wanted.clone());
            studio.update(cx, |studio, cx| studio.see_previews(Source::Window, Some(wanted), cx));
        });
        FloatingCard::new(app.title.clone(), words.size(app.area.width, app.area.height))
            .child(div().flex().flex_wrap().gap(look.density.inline_gap).children(takes))
            .action(
                Button::new("record-app", words.record_this_app())
                    .icon(Icon::Record)
                    .tone(Tone::Danger)
                    .on_click(record),
            )
            .action(Button::new("part", words.only_a_part()).icon(Icon::Crop).tone(Tone::Secondary).on_click(part))
    }

    /// The pixels around the pointer, enlarged, and where they are.
    fn loupe(&self, at: (i32, i32), cx: &App) -> impl IntoElement {
        let look = Look::of(cx);
        let (d, part) = (&look.density, &look.part);
        let large = View { zoom: self.view.zoom * LOUPE, ..self.view };
        let whole = large.bounds(self.monitor.area).size;
        #[allow(clippy::cast_precision_loss, reason = "a desktop is far smaller than what f32 holds exactly")]
        let place = (at.0 as f32, at.1 as f32);
        let (middle, here) = (large.to_window(place), self.view.to_window(place));
        let (width, height) = (part.loupe_width, part.loupe_height);
        let room = self.view.bounds(self.monitor.area).size;
        let gap = d.section_gap;
        let left = if here.x + width + gap > room.width { here.x - width - gap } else { here.x + gap };
        let below = here.y + height + d.region_gap + gap;
        let top = if below > room.height { here.y - height - d.region_gap - gap } else { here.y + gap };
        let picture = self.picture.clone();
        let media = move |_| {
            img(picture)
                .absolute()
                .left(width / 2.0 - middle.x)
                .top(height / 2.0 - middle.y)
                .w(whole.width)
                .h(whole.height)
                .into_any_element()
        };
        let reading = format!("{}, {}", at.0 - self.monitor.area.left, at.1 - self.monitor.area.top);
        div().absolute().left(left).top(top).child(Loupe::new(media, reading))
    }
}

impl Render for PickScreen {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let state = self.state.read(cx);
        let words = state.studio.read(cx).words();
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        let Shown { at, source, area, dragged } = self.shown;
        let here = at.is_some();
        let seen = area.and_then(|area| area.within(self.monitor.area));
        let app = state.app().filter(|_| here);
        let size = area.filter(|_| dragged).map(|area| (area, format!("{} × {}", area.width, area.height)));
        let (bounds, whole) = (seen.map(|area| self.view.bounds(area)), self.view.bounds(self.monitor.area));
        div()
            .id("pick")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .cursor(if source == Source::Region { CursorStyle::Crosshair } else { CursorStyle::PointingHand })
            .on_key_down(cx.listener(|screen, event: &KeyDownEvent, _, cx| match event.keystroke.key.as_str() {
                "escape" => screen.cancel(cx),
                "r" => {
                    let last = screen.state.read(cx).studio.read(cx).settings().last_region;
                    if last.is_some() && screen.state.read(cx).source == Source::Region {
                        screen.tell(cx, |state, cx| state.finish(last.map(Area::from), cx));
                    }
                }
                "space" if screen.state.read(cx).pick.is_dragging() => screen.tell(cx, |state, _| state.carries = true),
                "enter" | "space" => {
                    let area = screen.state.read(cx).lit();
                    screen.tell(cx, |state, cx| state.finish(area, cx));
                }
                _ => {}
            }))
            .on_key_up(cx.listener(|screen, event: &KeyUpEvent, _, cx| {
                if event.keystroke.key == "space" {
                    screen.tell(cx, |state, _| state.carries = false);
                }
            }))
            .on_modifiers_changed(cx.listener(|screen, event: &ModifiersChangedEvent, _, cx| {
                let square = event.modifiers.shift;
                screen.tell(cx, |state, _| state.pick.hold_square(square));
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|screen, event: &MouseDownEvent, _, cx| {
                    let place = round(screen.view.to_picture(event.position));
                    tracing::debug!(?place, window = ?event.position, monitor = screen.monitor.id, "mouse down");
                    screen.tell(cx, |state, _| state.pick.press(place));
                }),
            )
            // once it is let go: what lies below would take the rest of the press, and open its menu
            .on_mouse_up(MouseButton::Right, cx.listener(|screen, _: &MouseUpEvent, _, cx| screen.cancel(cx)))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .child(beyond(cx.listener(Self::moved), cx.listener(Self::released)))
            // in its own size and not in that of the window: it would be stretched whenever the two differ for a moment
            .child(
                img(self.picture.clone())
                    .absolute()
                    .left(whole.origin.x)
                    .top(whole.origin.y)
                    .w(whole.size.width)
                    .h(whole.size.height),
            )
            .map(|screen| match bounds {
                Some(bounds) => screen.child(SelectionFrame::new(bounds).shade()),
                None => screen.child(div().absolute().top_0().left_0().size_full().bg(look.color.surface_scrim)),
            })
            .children(at.filter(|_| source == Source::Region).map(|at| self.loupe(at, cx)))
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
            .when(here && !dragged, |screen| {
                screen.child(
                    div()
                        .absolute()
                        .top(look.density.section_gap)
                        .left_0()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(div().occlude().child(self.tools(cx))),
                )
            })
            // over the card the pointer is still on its app: the press goes to the card, and not through it
            .children(app.map(|(app, area)| {
                let bounds = self.view.bounds(area);
                let card = div().occlude().child(self.app_card(&app, area, cx));
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(card)
            }))
            .when(here && !dragged, |screen| {
                screen.child(
                    div().absolute().bottom(look.density.section_gap).left_0().w_full().flex().justify_center().child(
                        ScreenNote::new(match source {
                            Source::Monitor | Source::Tab => words.monitor_hint(),
                            Source::Window => words.window_hint(),
                            Source::Region => words.pick_hint(),
                        }),
                    ),
                )
            })
    }
}

/// The shared state, made where the windows are opened.
pub fn state(studio: &Entity<Studio>, picking: Picking, cx: &mut App) -> Entity<PickState> {
    let at = studio.read(cx).system().screen.pointer();
    let video = picking.purpose == Purpose::Video;
    let apps = if video { studio.read(cx).system().screen.programs() } else { Vec::new() };
    let studio = studio.clone();
    cx.new(|_| PickState::new(studio, picking, at, apps))
}
