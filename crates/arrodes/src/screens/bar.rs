//! Recording: the frame around the area, and the bar that starts, pauses and stops it. They are two windows, because
//! clicks must fall through the frame to the application under test while the bar still takes them.

use std::rc::Rc;
use std::time::{Duration, Instant};

use allied_gpui::{
    Around, Button, ButtonSize, Countdown, HintSide, Icon, Look, Menu, MenuItem, MenuSeparator, MenuTitle, NoteTone,
    Question, ScreenNote, SelectionFrame, Tone, ToolButton, Toolbar, ToolbarGrip, ToolbarNote, ToolbarRule,
    ToolbarSeparator, ToolbarStatus, ToolbarTime,
};
use arrodes_core::area::Area;
use arrodes_core::camera::CameraState;
use arrodes_core::export::RATES;
use arrodes_core::gesture::Grip;
use arrodes_core::port::{Monitor, POLL};
use arrodes_core::session::Session;
use arrodes_core::settings::{Settings, Source};
use gpui_kit::{
    div, prelude::FluentBuilder, AnyElement, AppContext, Context, CursorStyle, Entity, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render,
    Styled, Task, Window,
};

use super::place::{physical, round, View};
use super::shape::ShapeBar;
use super::support::{act, beyond, grip_cursor, keep_out, number, Floating};
use crate::studio::{Studio, StudioEvent, Warning};
use crate::words::Words;

/// What the frame tells of a recording.
#[allow(clippy::struct_excessive_bools, reason = "each changes how it looks")]
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shown {
    area: Option<Area>,
    of_app: bool,
    speaks_on: Option<u64>,
    idle: bool,
    runs: bool,
    begun: bool,
    closing: bool,
    count: Option<u64>,
    asks_shape: bool,
}

impl Shown {
    pub(super) fn of(studio: &Studio) -> Self {
        let (session, now, plan) = (studio.session(), Instant::now(), studio.plan());
        let begun = session.recorded(now).is_some();
        Self {
            area: plan.map(|plan| plan.area),
            of_app: plan.is_some_and(|plan| plan.app.is_some()),
            speaks_on: plan.map(|plan| plan.monitor.id),
            idle: session.is_idle(),
            runs: begun && !session.is_paused(),
            begun,
            closing: *session == Session::Closing,
            count: session.countdown(now),
            asks_shape: ShapeBar::is_wanted(studio),
        }
    }
}

/// The frame around the area, over the whole monitor.
pub struct RecordFrame {
    studio: Entity<Studio>,
    shape: Entity<ShapeBar>,
    monitor: Monitor,
    view: View,
    shown: Shown,
    pull: Option<(Grip, (i32, i32), Area)>,
    /// What the pointer is over.
    near: Option<Grip>,
    /// Whether clicks fall through now.
    through: Option<bool>,
}

impl RecordFrame {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.observe(&studio, |frame: &mut Self, studio, cx| frame.follow(&studio, cx)).detach();
        cx.subscribe(&studio, |frame: &mut Self, studio, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::SettingsChanged) {
                cx.notify();
            } else {
                frame.follow(&studio, cx);
            }
        })
        .detach();
        let shown = Shown::of(studio.read(cx));
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let shape = cx.new(|cx| ShapeBar::new(studio.clone(), window, cx));
        let view = View::of_monitor(&monitor, (0, 0));
        Self { studio, shape, monitor, view, shown, pull: None, near: None, through: None }
    }

    /// Draws it again when it would look another way, and not with every second of the clock: it is as large as the monitor.
    fn follow(&mut self, studio: &Entity<Studio>, cx: &mut Context<'_, Self>) {
        let shown = Shown::of(studio.read(cx));
        if shown != self.shown {
            self.shown = shown;
            cx.notify();
        }
    }

    fn follow_clicks(&mut self, through: bool, window: &Window, cx: &Context<'_, Self>) {
        if self.through != Some(through) {
            self.through = Some(through);
            if let Some(number) = number(window) {
                self.studio.read(cx).system().own_windows.let_clicks_through(number, through);
            }
        }
    }
}

impl RecordFrame {
    fn moved(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let place = round(self.view.to_picture(event.position));
        if let Some((grip, from, before)) = self.pull {
            let room = self.studio.read(cx).recording_room();
            let area = grip.drag(before, from, place, room.unwrap_or(self.monitor.area));
            self.studio.update(cx, |studio, cx| studio.reframe_recording(area, cx));
            return;
        }
        let reach = self.view.reach(Look::of(cx).density.inset_wide);
        let area = self.studio.read(cx).plan().map(|plan| plan.area);
        let near = area.and_then(|area| Grip::at(area, place, reach));
        if std::mem::replace(&mut self.near, near) != near {
            cx.notify();
        }
    }

    fn released(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<'_, Self>) {
        self.pull = None;
    }
}

impl Render for RecordFrame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, session, now) = (studio.words(), *studio.session(), Instant::now());
        let Some(plan) = studio.plan() else { return div().into_any_element() };
        let (area, idle, count) = (plan.area, session.is_idle(), session.countdown(now));
        if plan.app.is_some() && !idle && count.is_none() {
            // an app may be moved or covered; a frame that stays behind would tell something wrong
            self.follow_clicks(true, window, cx);
            return div().into_any_element();
        }
        self.follow_clicks(!idle, window, cx);
        let bounds = self.view.bounds(area);
        // what is written stands in the part that is seen here
        let here = self.view.bounds(area.within(self.monitor.area).unwrap_or(area));
        // a region over several monitors has a frame on each, and only one of them says its size and counts
        let speaks = plan.monitor.id == self.monitor.id;
        let note = if !speaks {
            None
        } else if session == Session::Closing {
            Some(words.saving_video().to_owned())
        } else if session.recorded(now).is_some() || count.is_some() {
            None
        } else {
            Some(words.size(area.width, area.height))
        };
        let upright = speaks && studio.settings().upright_bar && ShapeBar::is_wanted(studio);
        let shape = upright.then(|| self.shape.clone());
        let above = bounds.origin.y - look.density.control_sm - look.density.inset;
        let runs = session.recorded(now).is_some() && !session.is_paused();
        let mut frame = SelectionFrame::new(bounds).live(runs || count.is_some()).handles(idle);
        if idle || count.is_some() {
            frame = frame.shade();
        }
        div()
            .id("record-frame")
            .size_full()
            .relative()
            .overflow_hidden()
            .when(idle, |screen| {
                let reach = self.view.reach(look.density.inset_wide);
                screen
                    .cursor(self.near.map_or(CursorStyle::Arrow, grip_cursor))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |screen, event: &MouseDownEvent, _, cx| {
                            let place = round(screen.view.to_picture(event.position));
                            let area = screen.studio.read(cx).plan().map(|plan| plan.area);
                            screen.pull =
                                area.and_then(|area| Grip::at(area, place, reach).map(|grip| (grip, place, area)));
                        }),
                    )
                    .on_mouse_move(cx.listener(Self::moved))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
                    .child(beyond(cx.listener(Self::moved), cx.listener(Self::released)))
            })
            .child(frame)
            .children(shape.map(|shape| Around::new(here).below(shape)))
            .children(note.map(|note| {
                div()
                    .absolute()
                    .left(here.origin.x.max(look.density.inset))
                    .top(above.max(look.density.inset))
                    .child(ScreenNote::new(note))
            }))
            .children(count.filter(|_| speaks).map(|count| {
                div()
                    .absolute()
                    .left(here.origin.x)
                    .top(here.origin.y)
                    .w(here.size.width)
                    .h(here.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Countdown(u32::try_from(count).unwrap_or(u32::MAX)))
            }))
            .into_any_element()
    }
}

/// How long it is told that a moment was marked.
const TOLD: Duration = Duration::from_secs(2);

/// A setting that is on or off.
type Flag = fn(&mut Settings) -> &mut bool;

/// How the bar stands.
#[derive(Clone, Copy)]
struct Way {
    up: bool,
    small: bool,
}

impl Way {
    /// Without a grip, for the moment of a count.
    fn bare(self) -> Toolbar {
        let bar = Toolbar::new().framed();
        if self.up {
            bar.upright()
        } else {
            bar
        }
    }

    fn bar(self) -> Toolbar {
        let bar = self.bare();
        // the whole bar can be dragged; the grip says so
        let grip = ToolbarGrip::new(|_, _, _| {});
        if self.up {
            bar.child(grip.upright())
        } else {
            bar.child(grip)
        }
    }

    /// Where the buttons tell their names: away from the edge the bar stands at, and not over the other buttons.
    const fn side(self) -> HintSide {
        if self.up {
            HintSide::Left
        } else {
            HintSide::Above
        }
    }

    /// Between two groups.
    fn rule(self) -> AnyElement {
        if self.up {
            ToolbarRule.into_any_element()
        } else {
            ToolbarSeparator.into_any_element()
        }
    }

    /// The one thing the bar is for. Without room for words it is as large as the tools.
    fn main(self, id: &'static str, name: &'static str, icon: Icon) -> Button {
        let button = Button::new(id, name).tone(Tone::Danger);
        if self.up || self.small {
            button.icon_only(icon).size(ButtonSize::Large).hint_side(self.side())
        } else {
            button.icon(icon)
        }
    }

    fn time(self, live: bool, time: String, detail: &'static str) -> AnyElement {
        if self.up {
            ToolbarTime { live, value: time.into() }.into_any_element()
        } else {
            ToolbarStatus { live, value: time.into(), detail: detail.into() }.into_any_element()
        }
    }
}

/// What takes a recording away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Throw,
    Again,
}

/// What the pointer on the bar does.
#[derive(Default)]
struct Near {
    over: bool,
    /// The names of the buttons have room beside the bar. The window has none else: it would take the presses meant for what is below.
    roomy: bool,
    /// How often the pointer has left. Each time the buttons begin anew, so no name stays behind.
    visits: usize,
    rest: Option<Task<()>>,
}

/// The bar. It stands on a monitor that is not recorded when a whole one is.
pub struct RecordBar {
    studio: Entity<Studio>,
    monitor: Monitor,
    floating: Rc<Floating>,
    /// What has to be said once more: a whole recording goes with it.
    asked: Option<Ask>,
    /// The menu with everything that has no button of its own.
    menu: bool,
    /// The microphones and cameras of that menu, each with its name in the system and the one a person reads.
    microphones: Vec<(String, String)>,
    cameras: Vec<(String, String)>,
    shape: Entity<ShapeBar>,
    /// How many moments were marked when it was looked at last; while a new one is told, the time it is told.
    marks: u32,
    marked: Option<Task<()>>,
    /// The microphone is lost now; while it is told that it is back, the time that is told.
    voice_lost: bool,
    voice_back: Option<Task<()>>,
    near: Near,
    focus: FocusHandle,
}

/// The time of a recording as a person reads it.
fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl RecordBar {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let shape = cx.new(|cx| ShapeBar::new(studio.clone(), window, cx));
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        // a press in another window is meant for that
        cx.observe_window_activation(window, |bar, window, cx| {
            if bar.menu && !window.is_window_active() {
                bar.menu = false;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&studio, |bar: &mut Self, studio, _, cx| {
            let marks = studio.read(cx).marks();
            if marks > bar.marks {
                bar.marked = Some(cx.spawn(async move |bar, cx| {
                    cx.background_executor().timer(TOLD).await;
                    let _ = bar.update(cx, |bar: &mut Self, cx| {
                        bar.marked = None;
                        cx.notify();
                    });
                }));
            }
            bar.marks = marks;
            let lost = studio.read(cx).voice_lost();
            if std::mem::replace(&mut bar.voice_lost, lost) && !lost {
                bar.voice_back = Some(cx.spawn(async move |bar, cx| {
                    cx.background_executor().timer(TOLD).await;
                    let _ = bar.update(cx, |bar: &mut Self, cx| {
                        bar.voice_back = None;
                        cx.notify();
                    });
                }));
            }
            cx.notify();
        })
        .detach();
        keep_out(window, studio.read(cx).system());
        let (floating, focus) = (Floating::new(studio.read(cx).system(), monitor), cx.focus_handle());
        window.focus(&focus, cx);
        if let Some(number) = number(window) {
            let system = studio.read(cx).system().clone();
            // a press on the frame lifts it over the bar, and then no button could be reached: there would be no way out
            cx.spawn(async move |bar, cx| loop {
                system.own_windows.put_on_top(number);
                let (window, pointer) = (system.own_windows.content(number), system.screen.pointer());
                let there = bar.update(cx, |bar: &mut Self, cx| {
                    let Some(window) = window else { return };
                    let at = Area { left: pointer.0, top: pointer.1, width: 1, height: 1 };
                    bar.rests(at.within(bar.floating.without_room(window)).is_some(), cx);
                });
                if there.is_err() {
                    return;
                }
                cx.background_executor().timer(POLL).await;
            })
            .detach();
        }
        Self {
            studio,
            monitor,
            floating,
            asked: None,
            menu: false,
            microphones: Vec::new(),
            cameras: Vec::new(),
            shape,
            marks: 0,
            marked: None,
            voice_lost: false,
            voice_back: None,
            near: Near::default(),
            focus,
        }
    }

    /// What is about to be recorded, and the way to something else.
    fn kinds(&self, words: Words, cx: &Context<'_, Self>) -> Vec<ToolButton> {
        let plan = self.studio.read(cx).plan();
        let now = match plan {
            Some(plan) if plan.app.is_some() => Source::Window,
            Some(plan) if plan.area == plan.monitor.area => Source::Monitor,
            _ => Source::Region,
        };
        let tabs = self.studio.read(cx).system().capabilities.tab_capture.is_ready();
        let tab = tabs.then_some(("tab", Icon::PanelTop, words.browser_tab(), Source::Tab));
        let kinds = [
            Some(("screen", Icon::Screen, words.monitor(), Source::Monitor)),
            Some(("app", Icon::Window, words.app(), Source::Window)),
            tab,
            Some(("region", Icon::Region, words.region(), Source::Region)),
        ];
        let kinds = kinds.into_iter().flatten().map(|(id, icon, label, source)| {
            let choose = act(cx, move |bar: &mut Self, _, cx| {
                bar.studio.update(cx, |studio, cx| studio.pick_another(source, cx));
            });
            ToolButton::new(id, icon, label, choose).hint_side(HintSide::Above).pressed(now == source)
        });
        kinds.collect()
    }

    /// Until a tab is chosen the clock stands, and there is nothing to stop yet: only a way to the browser and one back.
    fn waits_for_tab(words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let show = act(cx, |bar: &mut Self, _, cx| bar.studio.read(cx).show_browser());
        let cancel = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::throw_recording_away));
        Toolbar::new()
            .framed()
            .child(ToolbarStatus { live: false, value: clock(0).into(), detail: words.choose_tab_in_browser().into() })
            .child(ToolbarSeparator)
            .child(ToolButton::new("browser", Icon::Window, words.show_the_browser(), show).hint_side(HintSide::Above))
            .child(Button::new("cancel", words.cancel()).icon(Icon::Close).tone(Tone::Secondary).on_click(cancel))
            .child(ToolbarGrip::new(|_, _, _| {}))
    }

    /// Whether the pointer is on the bar now. The system is asked, for a window is not always told that it has left.
    fn rests(&mut self, over: bool, cx: &mut Context<'_, Self>) {
        if over == self.near.over {
            return;
        }
        self.near.over = over;
        self.near.rest = Some(cx.spawn(async move |bar, cx| {
            cx.background_executor().timer(arrodes_core::ring::BAR_REST).await;
            let _ = bar.update(cx, |bar: &mut Self, cx| {
                bar.near.roomy = over;
                if !over {
                    bar.near.visits += 1;
                }
                cx.notify();
            });
        }));
    }

    fn counts(&self, cx: &Context<'_, Self>) -> bool {
        self.studio.read(cx).session().countdown(Instant::now()).is_some()
    }

    fn set_rate(&self, fps: u32, cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| studio.change_settings(|s| s.fps = fps, cx));
    }

    /// Another way to stand, which is kept for the next recording too. It goes where that belongs, wherever it was dragged.
    fn stand(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<'_, Self>) {
        self.menu = false;
        self.floating.settle();
        self.studio.update(cx, |studio, cx| studio.change_settings(change, cx));
    }

    /// Turns the bar, and makes it small or whole again. A small one can only be made whole.
    fn ways(way: Way, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let (name, icon) =
            if way.small { (words.show_everything(), Icon::Maximize2) } else { (words.make_it_small(), Icon::Shrink) };
        let fold = act(cx, move |bar: &mut Self, _, cx| bar.stand(|settings| settings.small_bar = !way.small, cx));
        let fold = ToolButton::new("fold", icon, name, fold).hint_side(way.side()).into_any_element();
        if way.small {
            return vec![fold];
        }
        let name = if way.up { words.lay_it_flat() } else { words.stand_it_upright() };
        let turn = act(cx, move |bar: &mut Self, _, cx| bar.stand(|settings| settings.upright_bar = !way.up, cx));
        vec![ToolButton::new("turn", Icon::RotateCw, name, turn).hint_side(way.side()).into_any_element(), fold]
    }

    /// What is about to be recorded, for a bar that has no room for the other kinds.
    fn what(&self, way: Way, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let studio = self.studio.read(cx);
        let Some(plan) = studio.plan() else { return div().into_any_element() };
        let monitors = studio.system().screen.monitors();
        let screen = monitors.iter().position(|monitor| monitor.id == plan.monitor.id).unwrap_or(0) + 1;
        let (icon, name, source) = if let Some(app) = &plan.app {
            let title = studio.system().screen.programs().into_iter().find(|program| program.window == app.window);
            (Icon::Window, title.map_or_else(|| words.app().to_owned(), |program| program.title), Source::Window)
        } else if plan.area == plan.monitor.area {
            (Icon::Screen, words.screen_number(screen), Source::Monitor)
        } else {
            (Icon::Region, words.size(plan.area.width, plan.area.height), Source::Region)
        };
        if !way.up {
            return ToolbarNote::new(name).into_any_element();
        }
        let choose = act(cx, move |bar: &mut Self, _, cx| {
            bar.studio.update(cx, |studio, cx| studio.pick_another(source, cx));
        });
        ToolButton::new("what", icon, name, choose).hint_side(way.side()).into_any_element()
    }

    /// Opens the menu, and looks what is plugged in now.
    pub(super) fn open_menu(&mut self, cx: &mut Context<'_, Self>) {
        self.menu = !self.menu;
        cx.notify();
        if !self.menu {
            return;
        }
        let system = self.studio.read(cx).system().clone();
        let job = cx.background_executor().spawn(async move {
            let cameras = system.cameras.all().into_iter().map(|camera| (camera.id, camera.name)).collect();
            (system.microphone.all(), cameras)
        });
        cx.spawn(async move |bar, cx| {
            let (microphones, cameras) = job.await;
            let _ = bar.update(cx, |bar: &mut Self, cx| {
                (bar.microphones, bar.cameras) = (microphones, cameras);
                cx.notify();
            });
        })
        .detach();
    }

    fn menu(&self, words: Words, cx: &Context<'_, Self>) -> Menu {
        let studio = self.studio.read(cx);
        let settings = studio.settings();
        let mut menu = Menu::new();
        // the browser has a microphone of its own choice, and the camera of a tab is changed in the settings
        if !studio.records_tab() {
            let own = std::iter::once((String::new(), words.default_microphone().to_owned()));
            menu = menu.child(MenuTitle(words.microphone().into())).children(
                own.chain(self.microphones.iter().cloned()).enumerate().map(|(i, (id, name))| {
                    let checked = settings.microphone && settings.microphone_id == id;
                    let choose = act(cx, move |bar: &mut Self, _, cx| {
                        let id = id.clone();
                        bar.menu = false;
                        bar.studio.update(cx, |studio, cx| {
                            studio.change_settings(|settings| settings.microphone = true, cx);
                            studio.choose_microphone(id, cx);
                        });
                    });
                    MenuItem::new(("microphone", i), name, choose).icon(Icon::Microphone).checked(checked)
                }),
            );
            menu = menu.child(MenuSeparator).child(MenuTitle(words.camera_short().into())).children(
                self.cameras.iter().cloned().enumerate().map(|(i, (id, name))| {
                    let used = if settings.camera.is_empty() { i == 0 } else { settings.camera == id };
                    let choose = act(cx, move |bar: &mut Self, _, cx| {
                        let id = id.clone();
                        bar.menu = false;
                        bar.studio.update(cx, |studio, cx| {
                            studio.choose_camera(id, cx);
                            studio.change_settings(|settings| settings.webcam = true, cx);
                        });
                    });
                    MenuItem::new(("camera", i), name, choose).icon(Icon::VideoCamera).checked(settings.webcam && used)
                }),
            );
            menu = menu.child(MenuSeparator);
        }
        if !studio.records_tab() {
            menu = menu.child(MenuTitle(words.frames_per_second().into())).children(RATES.map(|rate| {
                let choose = act(cx, move |bar: &mut Self, _, cx| {
                    bar.menu = false;
                    bar.set_rate(rate, cx);
                });
                MenuItem::new(("rate", rate as usize), format!("{rate} fps"), choose).checked(settings.fps == rate)
            }));
            menu = menu.child(MenuSeparator);
        }
        let mut extras: Vec<(&'static str, Icon, &'static str, bool, Flag)> = Vec::new();
        if !studio.records_tab() && studio.can_click() {
            extras.push(("clicks-item", Icon::Click, words.clicks_short(), settings.clicks, |s| &mut s.clicks));
        }
        if !studio.records_tab() && studio.can_halo() {
            extras.push(("halo-item", Icon::Round, words.halo(), settings.halo, |s| &mut s.halo));
        }
        let any = !extras.is_empty();
        menu = menu.children(extras.into_iter().map(|(id, icon, label, on, field)| {
            let flip = act(cx, move |bar: &mut Self, _, cx| {
                bar.studio.update(cx, |studio, cx| {
                    studio.change_settings(|settings| *field(settings) = !*field(settings), cx);
                });
            });
            MenuItem::new(id, label, flip).icon(icon).checked(on)
        }));
        if any {
            menu = menu.child(MenuSeparator);
        }
        let ask = |ask: Ask| {
            act(cx, move |bar: &mut Self, _, cx| {
                (bar.menu, bar.asked) = (false, Some(ask));
                cx.notify();
            })
        };
        menu.child(MenuItem::new("again", words.start_again(), ask(Ask::Again)).icon(Icon::RotateCcw))
    }

    /// Asked once more: a whole recording is gone with it.
    fn question(&self, ask: Ask, words: Words, cx: &Context<'_, Self>) -> Question {
        let seconds = self.studio.read(cx).session().recorded(Instant::now()).unwrap_or_default().as_secs();
        let (icon, title, detail, name) = match ask {
            Ask::Throw => {
                (Icon::Trash, words.throw_it_away(), words.seconds_are_gone(seconds), words.throw_away_recording())
            }
            Ask::Again => {
                (Icon::RotateCcw, words.start_again_now(), words.start_again_detail().to_owned(), words.start_again())
            }
        };
        let keep = act(cx, |bar: &mut Self, _, cx| {
            bar.asked = None;
            cx.notify();
        });
        let go = act(cx, move |bar: &mut Self, _, cx| {
            bar.asked = None;
            bar.studio.update(cx, |studio, cx| match ask {
                Ask::Throw => studio.throw_recording_away(cx),
                Ask::Again => studio.start_again(cx),
            });
        });
        Question::new(icon, title, detail)
            .tone(NoteTone::Danger)
            .answer(Button::new("keep", words.keep_recording()).tone(Tone::Secondary).on_click(keep))
            .answer(Button::new("sure", name).tone(Tone::Danger).on_click(go))
    }

    /// What the person should know now, right above the bar.
    fn notes(&self, words: Words, cx: &Context<'_, Self>) -> Vec<ScreenNote> {
        let studio = self.studio.read(cx);
        let mut notes = Vec::new();
        if studio.chooses_tab() {
            notes.push(ScreenNote::new(words.nothing_recorded_yet()).mark(Icon::PanelTop, NoteTone::Info));
        }
        let warning = studio.warning().map(|warning| match warning {
            Warning::TooSlow => (Icon::Alert, words.too_slow(), words.too_slow_hint()),
            Warning::DiskScarce => (Icon::Disk, words.disk_is_scarce(), words.disk_is_scarce_hint()),
            Warning::Unheard => (Icon::Keys, words.keys_not_heard(), words.keys_not_heard_hint()),
            Warning::AppHidden => (Icon::Window, words.app_is_hidden(), words.app_is_hidden_hint()),
        });
        notes.extend(
            warning.map(|(icon, text, detail)| ScreenNote::new(text).mark(icon, NoteTone::Warning).detail(detail)),
        );
        if self.voice_lost {
            notes.push(
                ScreenNote::new(words.microphone_lost())
                    .mark(Icon::Microphone, NoteTone::Danger)
                    .detail(words.still_without_voice()),
            );
        } else if self.voice_back.is_some() {
            notes.push(
                ScreenNote::new(words.microphone_back())
                    .mark(Icon::Microphone, NoteTone::Success)
                    .detail(words.voice_again()),
            );
        } else if studio.is_mute() {
            notes.push(
                ScreenNote::new(words.no_microphone())
                    .mark(Icon::Microphone, NoteTone::Danger)
                    .detail(words.record_without_voice()),
            );
        }
        let lost = studio.settings().webcam.then(|| studio.camera_state()).flatten();
        if matches!(lost, Some(CameraState::Missing | CameraState::Busy | CameraState::Forbidden | CameraState::Failed))
        {
            notes.push(
                ScreenNote::new(words.camera_lost())
                    .mark(Icon::VideoCamera, NoteTone::Danger)
                    .detail(words.still_recording()),
            );
        }
        if self.marked.is_some() {
            notes.push(ScreenNote::done(words.marked(studio.marks())));
        }
        notes
    }

    /// The monitor the bar belongs on: the one of the area, or another one when nothing of it is left free.
    pub fn home(area: Area, monitors: &[Monitor], recorded: &Monitor) -> Monitor {
        let whole = area == recorded.area;
        monitors.iter().find(|m| whole && m.id != recorded.id).or(Some(recorded)).copied().unwrap_or(*recorded)
    }
}

/// Where a bar that stands upright goes: to the right side, half way up.
fn upright(bar: Area, monitor: Area, gap: i32) -> Area {
    let (width, height) = (bar.width.cast_signed(), bar.height.cast_signed());
    let left = monitor.left.saturating_add_unsigned(monitor.width) - gap - width;
    let top = monitor.top + (monitor.height.cast_signed() - height) / 2;
    Area { left: left.max(monitor.left), top: top.max(monitor.top), ..bar }
}

/// Where the bar goes: under the area, else above it, else at the lower edge of its monitor. The pressed keys stay free, so that both
/// can be reached.
fn beside(area: Area, bar: Area, monitor: Area, gap: i32, keys: Option<Area>) -> Area {
    let (width, height) = (bar.width.cast_signed(), bar.height.cast_signed());
    let bottom = monitor.top.saturating_add_unsigned(monitor.height);
    let right = monitor.left.saturating_add_unsigned(monitor.width);
    let same = area.within(monitor).is_some() && area != monitor;
    let around = if same { area } else { monitor };
    let left = around.left + (around.width.cast_signed() - width) / 2;
    let under = around.top.saturating_add_unsigned(around.height) + gap;
    let top = if same && under + height + gap <= bottom {
        under
    } else if same && around.top - gap - height >= monitor.top {
        around.top - gap - height
    } else {
        bottom - gap - height
    };
    let bar = Area { left: left.clamp(monitor.left, (right - width).max(monitor.left)), top, ..bar };
    let Some(keys) = keys.filter(|keys| bar.within(*keys).is_some()) else { return bar };
    let above = keys.top - gap - height;
    let top = if above >= monitor.top { above } else { keys.top.saturating_add_unsigned(keys.height) + gap };
    Area { top, ..bar }
}

impl Render for RecordBar {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, session, now) = (studio.words(), *studio.session(), Instant::now());
        let settings = studio.settings().clone();
        let area = studio.plan().map_or(self.monitor.area, |plan| plan.area);
        // the browser makes the video of a tab: neither keys nor clicks can be told to belong to it, and some browsers cannot lay
        // a face over it
        let (tab, laid) = (studio.records_tab(), studio.can_draw());
        let (recorded, counting) = (session.recorded(now), session.countdown(now).is_some());
        let runs = recorded.is_some();
        // while it runs, what is seldom changed stands in the menu
        let shown = |id: &str| match id {
            "microphone" | "sound" => true,
            "webcam" => !tab || laid,
            "clicks" => !runs && !tab && studio.can_click(),
            _ => !tab,
        };
        // an app is recorded without any sound when that was chosen for it
        let quiet = studio.is_app_quiet();
        let mut switches: [(&'static str, Icon, &'static str, bool, Flag); 5] = [
            ("webcam", Icon::VideoCamera, words.webcam(), settings.webcam, |s| &mut s.webcam),
            ("microphone", Icon::Microphone, words.microphone(), settings.microphone, |s| &mut s.microphone),
            ("sound", Icon::Sound, words.system_sound(), settings.system_sound && !quiet, |s| &mut s.system_sound),
            ("keys", Icon::Keys, words.keys_short(), settings.keys, |s| &mut s.keys),
            ("clicks", Icon::Click, words.clicks_short(), settings.clicks, |s| &mut s.clicks),
        ];
        if runs {
            // the voice is what is switched most while it runs
            switches[..3].rotate_left(1);
        }
        let way = Way { up: settings.upright_bar, small: settings.small_bar };
        let switches: Vec<ToolButton> = switches
            .into_iter()
            .filter(|(id, ..)| shown(id))
            .map(|(id, icon, label, on, field)| {
                let flip = act(cx, move |bar: &mut Self, _, cx| {
                    bar.studio.update(cx, |studio, cx| {
                        if quiet && id == "sound" {
                            studio.hear_app(cx);
                            return;
                        }
                        studio.change_settings(|settings| *field(settings) = !*field(settings), cx);
                    });
                });
                ToolButton::new(id, icon, label, flip).hint_side(way.side()).switch(on)
            })
            .collect();
        let stop = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::stop_recording));
        let draws = studio.draws();
        let draw = act(cx, move |bar: &mut Self, _, cx| {
            bar.studio.update(cx, |studio, cx| studio.set_drawing(!draws, cx));
        });
        let draw = studio.can_draw().then(|| {
            ToolButton::new("draw", Icon::Pen, words.draw_on_the_screen(), draw).hint_side(way.side()).pressed(draws)
        });
        let bar = if tab && runs && studio.waits_for_tab() {
            Self::waits_for_tab(words, cx)
        } else if let Some(recorded) = recorded {
            let paused = session.is_paused();
            let pause = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::toggle_pause));
            let (icon, name) = if paused { (Icon::Play, words.go_on()) } else { (Icon::Pause, words.pause()) };
            let bar = way
                .bar()
                .child(way.time(!paused, clock(recorded.as_secs()), if paused { words.paused() } else { "" }))
                .child(way.main("stop", words.stop(), Icon::Stop).on_click(stop))
                .child(ToolButton::new("pause", icon, name, pause).hint_side(way.side()))
                .child(way.rule());
            if way.small {
                bar.children(Self::ways(way, words, cx))
            } else {
                let choices = act(cx, |bar: &mut Self, _, cx| bar.open_menu(cx));
                let choices = ToolButton::new("choices", Icon::Ellipsis, words.more_choices(), choices)
                    .hint_side(way.side())
                    .pressed(self.menu);
                let throw = act(cx, |bar: &mut Self, _, cx| {
                    (bar.menu, bar.asked) = (false, Some(Ask::Throw));
                    cx.notify();
                });
                let throw = ToolButton::new("throw", Icon::Trash, words.discard(), throw)
                    .hint_side(way.side())
                    .pressed(self.asked == Some(Ask::Throw));
                let mark = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::mark_moment));
                bar.children(switches)
                    .children(draw)
                    .child(ToolButton::new("mark", Icon::Flag, words.mark_this_moment(), mark).hint_side(way.side()))
                    .child(way.rule())
                    .child(choices)
                    .child(throw)
                    .child(way.rule())
                    .children(Self::ways(way, words, cx))
            }
        } else if session == Session::Closing {
            // the file is being completed; the choices for the next recording have no place here
            Toolbar::new().framed().child(div().debug_selector(|| words.saving_video().into()).child(ToolbarStatus {
                live: false,
                value: words.saving_video().into(),
                detail: "".into(),
            }))
        } else if counting {
            let hurry = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::start_recording));
            way.bar()
                .child(way.main("now", words.start_now(), Icon::Record).on_click(hurry))
                .child(ToolButton::new("give-up", Icon::Close, words.stop_countdown(), stop).hint_side(way.side()))
        } else {
            let start = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::start_recording));
            let start = way.main("start", words.begin(), Icon::Record).on_click(start);
            let cancel = ToolButton::new("cancel", Icon::Close, words.cancel(), stop).hint_side(way.side());
            if way.small {
                way.bar()
                    .child(self.what(way, words, cx))
                    .child(start)
                    .child(way.rule())
                    .children(Self::ways(way, words, cx))
            } else {
                let kinds = (!tab).then(|| self.kinds(words, cx));
                way.bar()
                    .children(kinds.into_iter().flatten())
                    .children((!tab).then(|| way.rule()))
                    .children(switches)
                    .child(way.rule())
                    .child(start)
                    .child(cancel)
                    .child(way.rule())
                    .children(Self::ways(way, words, cx))
            }
        };
        let question = self.asked.filter(|_| recorded.is_some()).map(|ask| self.question(ask, words, cx));
        let menu = (self.menu && recorded.is_some() && question.is_none()).then(|| self.menu(words, cx));
        // under the region itself when this one stands upright
        let shape = (ShapeBar::is_wanted(studio) && !way.up).then(|| self.shape.clone());
        let (monitor, gap) = (self.monitor, physical(&self.monitor, look.density.region_gap));
        // the window ends where the bar ends: only the line around the bar needs room
        let content = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|bar, event: &KeyDownEvent, _, cx| {
                let idle = bar.studio.read(cx).session().is_idle();
                if event.keystroke.key == "escape" && (bar.menu || bar.asked.is_some()) {
                    (bar.menu, bar.asked) = (false, None);
                    cx.notify();
                } else if (idle || bar.counts(cx)) && event.keystroke.key == "escape" {
                    bar.studio.update(cx, Studio::stop_recording);
                } else if bar.counts(cx) && event.keystroke.key == "enter" {
                    bar.studio.update(cx, Studio::start_recording);
                }
            }))
            .flex()
            .items_center()
            .gap(look.density.row_gap)
            .p(look.border.default);
        let rest = self.notes(words, cx).into_iter().map(IntoElement::into_any_element);
        let rest = rest.chain(question.map(IntoElement::into_any_element));
        let rest: Vec<AnyElement> = rest.chain(shape.map(IntoElement::into_any_element)).collect();
        // what is said for a moment lies flat, and stands where the upright bar stood
        let upright_now = way.up && !(tab && runs && studio.waits_for_tab()) && session != Session::Closing;
        let bar = div().id(("bar", self.near.visits)).child(bar);
        let roomy = self.near.roomy && rest.is_empty() && menu.is_none();
        let (wide, high) = (look.part.popover_width, look.density.control_lg);
        let free = roomy.then(|| if upright_now { div().w(wide) } else { div().h(high) });
        let between = look.density.row_gap;
        let room = match (roomy, upright_now) {
            (false, _) => (0, 0),
            (true, true) => (physical(&monitor, wide + between), 0),
            (true, false) => (0, physical(&monitor, high + between)),
        };
        self.floating.leave_room(room);
        let content = content.children(free);
        let content = if upright_now {
            // what is said stands beside it, towards the middle of the screen
            let rest = (!rest.is_empty())
                .then(|| div().flex().flex_col().items_end().gap(look.density.row_gap).children(rest));
            content.children(rest).children(menu.map(|menu| div().self_end().child(menu))).child(bar)
        } else {
            content.flex_col().children(rest).children(menu.map(|menu| div().self_end().child(menu))).child(bar)
        };
        let keys = studio.shows_keys().then(|| super::keys::room_of(area, &monitor, settings.keys_style()));
        self.floating.hold(content, move |content, _| {
            if way.up {
                upright(content, monitor.area, gap)
            } else {
                // the bar itself goes where it belongs, and the room stands over it
                let over = room.1.unsigned_abs();
                let bar = Area { height: content.height.saturating_sub(over), ..content };
                let bar = beside(area, bar, monitor.area, gap, keys);
                Area { top: bar.top - room.1, height: content.height, ..bar }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use arrodes_core::settings::KeysStyle;

    use super::*;

    const MONITOR: Area = Area { left: 0, top: 0, width: 1920, height: 1080 };
    const BAR: Area = Area { left: 0, top: 0, width: 600, height: 80 };

    fn top(area: Area) -> i32 {
        beside(area, BAR, MONITOR, 16, None).top
    }

    #[test]
    fn the_bar_leaves_the_pressed_keys_free() {
        let monitor = Monitor { id: 1, area: MONITOR, scale: 1.25, primary: true };
        for at in [None, Some((500, 950)), Some((500, 20))] {
            let keys = crate::screens::keys::room_of(MONITOR, &monitor, KeysStyle { at, ..KeysStyle::default() });
            let bar = beside(MONITOR, BAR, MONITOR, 16, Some(keys));
            assert!(bar.within(keys).is_none() && bar.within(MONITOR) == Some(bar), "{at:?}: {bar:?} and {keys:?}");
        }
    }

    #[test]
    fn the_bar_never_covers_the_area_when_there_is_room() {
        assert_eq!(top(Area { left: 100, top: 100, width: 800, height: 400 }), 516);
        assert_eq!(top(Area { left: 100, top: 300, width: 800, height: 760 }), 204);
        assert_eq!(top(MONITOR), 1080 - 16 - 80);
    }

    #[test]
    fn an_upright_bar_stands_at_the_right() {
        let bar = Area { left: 0, top: 0, width: 80, height: 600 };
        assert_eq!(upright(bar, MONITOR, 20), Area { left: 1820, top: 240, ..bar });
        assert_eq!(upright(Area { height: 2000, ..bar }, MONITOR, 20).top, 0);
    }

    #[test]
    fn a_whole_monitor_sends_the_bar_to_another_one() {
        let monitor = |id, area| Monitor { id, area, scale: 1.0, primary: id == 1 };
        let monitors = [monitor(1, MONITOR), monitor(2, Area { left: 1920, ..MONITOR })];
        assert_eq!(RecordBar::home(MONITOR, &monitors, &monitors[0]).id, 2);
        assert_eq!(RecordBar::home(BAR, &monitors, &monitors[0]).id, 1);
        assert_eq!(RecordBar::home(MONITOR, &monitors[..1], &monitors[0]).id, 1);
    }
}
