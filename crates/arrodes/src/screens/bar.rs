//! Recording: the frame around the area, and the bar that starts, pauses and stops it. They are two windows, because
//! clicks must fall through the frame to the application under test while the bar still takes them.

use std::rc::Rc;
use std::time::{Duration, Instant};

use allied_gpui::{
    Button, ChipGroup, Countdown, Field, Icon, Look, Menu, MenuItem, MenuSeparator, MenuTitle, NoteTone, Question,
    ScreenNote, SelectionFrame, Tone, ToolButton, Toolbar, ToolbarGrip, ToolbarSeparator, ToolbarStatus,
};
use arrodes_core::area::Area;
use arrodes_core::camera::CameraState;
use arrodes_core::export::RATES;
use arrodes_core::gesture::Grip;
use arrodes_core::port::{Monitor, RecordPlan, POLL};
use arrodes_core::session::Session;
use arrodes_core::settings::{Settings, Source};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, prelude::FluentBuilder, AppContext, Context, CursorStyle, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render,
    Styled, Task, Window,
};

use super::place::{physical, round, View};
use super::support::{act, beyond, change, grip_cursor, keep_out, number, Floating};
use crate::studio::{Studio, StudioEvent, Warning};
use crate::words::Words;

/// The frame around the area, over the whole monitor.
pub struct RecordFrame {
    studio: Entity<Studio>,
    monitor: Monitor,
    view: View,
    pull: Option<(Grip, (i32, i32), Area)>,
    /// What the pointer is over.
    near: Option<Grip>,
    /// Whether clicks fall through now.
    through: Option<bool>,
}

impl RecordFrame {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        Self { studio, monitor, view: View::of_monitor(&monitor, (0, 0)), pull: None, near: None, through: None }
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

/// What takes a recording away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Throw,
    Again,
}

/// The shapes offered for a region, as width and height.
const SHAPES: [(&str, u32, u32); 3] = [("16:9", 16, 9), ("4:3", 4, 3), ("1:1", 1, 1)];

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
    /// The size of the region, to be typed.
    size: [Entity<InputState>; 2],
    /// How many moments were marked when it was looked at last; while a new one is told, the time it is told.
    marks: u32,
    marked: Option<Task<()>>,
    /// The microphone is lost now; while it is told that it is back, the time that is told.
    voice_lost: bool,
    voice_back: Option<Task<()>>,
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
        let size = [(); 2].map(|()| cx.new(|cx| InputState::new(window, cx)));
        for field in &size {
            cx.subscribe(field, |bar: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    bar.take_size(cx);
                }
            })
            .detach();
        }
        cx.observe_in(&studio, window, |bar, _, window, cx| bar.show_size(window, cx)).detach();
        cx.subscribe_in(&studio, window, |bar, _, _: &StudioEvent, window, cx| bar.show_size(window, cx)).detach();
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
            let own_windows = studio.read(cx).system().own_windows.clone();
            // a press on the frame lifts it over the bar, and then no button could be reached: there would be no way out
            cx.spawn(async move |bar, cx| {
                while bar.upgrade().is_some() {
                    own_windows.put_on_top(number);
                    cx.background_executor().timer(POLL).await;
                }
            })
            .detach();
        }
        let mut bar = Self {
            studio,
            monitor,
            floating,
            asked: None,
            menu: false,
            microphones: Vec::new(),
            cameras: Vec::new(),
            size,
            marks: 0,
            marked: None,
            voice_lost: false,
            voice_back: None,
            focus,
        };
        bar.show_size(window, cx);
        bar
    }

    /// The fields say how large the region is, unless one of them is being typed in.
    fn show_size(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(area) = self.studio.read(cx).plan().map(|plan| plan.area) else { return };
        for (field, now) in self.size.iter().zip([area.width, area.height]) {
            let now = now.to_string();
            if field.read(cx).value() != now && !field.focus_handle(cx).is_focused(window) {
                field.update(cx, |field, cx| field.set_value(now, window, cx));
            }
        }
    }

    fn take_size(&mut self, cx: &mut Context<'_, Self>) {
        let [width, height] = self.size.each_ref().map(|field| field.read(cx).value().trim().parse::<u32>().ok());
        if let (Some(width), Some(height)) = (width.filter(|n| *n > 1), height.filter(|n| *n > 1)) {
            self.reshape(|area| Area { width, height, ..area }, cx);
        }
    }

    /// Another region around the same middle, inside of what can be recorded.
    fn reshape(&mut self, change: impl FnOnce(Area) -> Area, cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| {
            let Some((before, room)) = studio.plan().map(|plan| plan.area).zip(studio.recording_room()) else { return };
            let now = change(before);
            let (width, height) = (now.width.min(room.width), now.height.min(room.height));
            let stand = |at: i32, long: u32, now: u32, start: i32, whole: u32| {
                let middle = at + long.cast_signed() / 2 - now.cast_signed() / 2;
                middle.clamp(start, start + whole.cast_signed() - now.cast_signed())
            };
            let left = stand(before.left, before.width, width, room.left, room.width);
            let top = stand(before.top, before.height, height, room.top, room.height);
            studio.reframe_recording(Area { left, top, width, height }, cx);
        });
    }

    /// The size and shape of a region that is not recorded yet.
    fn shape(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let look = Look::of(cx);
        let area = self.studio.read(cx).plan().map_or_default(|plan| plan.area);
        let is = |width: u32, height: u32| area.width * height == area.height * width;
        let chosen = SHAPES.iter().position(|(_, width, height)| is(*width, *height)).map_or(0, |i| i + 1);
        let names = std::iter::once(words.free()).chain(SHAPES.iter().map(|(name, ..)| *name));
        let shapes = ChipGroup::new(
            "shape",
            names,
            chosen,
            change(cx, |bar: &mut Self, chosen: &usize, _, cx| {
                let Some((_, width, height)) = chosen.checked_sub(1).and_then(|i| SHAPES.get(i)) else { return };
                bar.reshape(
                    |area| {
                        // as large as it was, and never larger: it still holds only what was drawn around
                        let long = (area.width / width).min(area.height / height).max(1);
                        Area { width: long * width, height: long * height, ..area }
                    },
                    cx,
                );
            }),
        );
        let whole = act(cx, |bar: &mut Self, _, cx| {
            let room = bar.studio.read(cx).plan().map(|plan| plan.monitor.area);
            bar.studio.update(cx, |studio, cx| {
                if let Some(room) = room {
                    studio.reframe_recording(room, cx);
                }
            });
        });
        let last = self.studio.read(cx).settings().last_region.map(Area::from);
        let same = last.map(|last| {
            let same = act(cx, move |bar: &mut Self, _, cx| {
                bar.studio.update(cx, |studio, cx| studio.reframe_recording(last, cx));
            });
            ToolButton::new("same", Icon::RotateCcw, words.same_as_last_time(), same)
        });
        let [width, height] = &self.size;
        let field = |state: &Entity<InputState>, name: &'static str| {
            div().w(look.part.camera_small).child(Field::new(state, name))
        };
        Toolbar::new()
            .framed()
            .child(field(width, words.width()))
            .child(field(height, words.height()))
            .child(shapes)
            .child(ToolbarSeparator)
            .child(ToolButton::new("whole", Icon::Maximize, words.whole_screen(), whole))
            .children(same)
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
            ToolButton::new(id, icon, label, choose).pressed(now == source)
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
            .child(ToolButton::new("browser", Icon::Window, words.show_the_browser(), show))
            .child(Button::new("cancel", words.cancel()).icon(Icon::Close).tone(Tone::Secondary).on_click(cancel))
            .child(ToolbarGrip::new(|_, _, _| {}))
    }

    fn rates(now: u32, cx: &Context<'_, Self>) -> ChipGroup {
        let [slow, middle, fast] = RATES;
        let names = [slow.to_string(), middle.to_string(), format!("{fast} fps")];
        let chosen = RATES.iter().position(|rate| *rate == now);
        let choose = change(cx, |bar: &mut Self, chosen: &usize, _, cx| bar.set_rate(RATES[*chosen], cx));
        ChipGroup::new("fps", names, chosen, choose)
    }

    fn set_rate(&self, fps: u32, cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| studio.change_settings(|s| s.fps = fps, cx));
    }

    fn set_small(&mut self, small: bool, cx: &mut Context<'_, Self>) {
        self.menu = false;
        self.studio.update(cx, |studio, cx| studio.change_settings(|s| s.small_bar = small, cx));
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
            let silent = act(cx, |bar: &mut Self, _, cx| {
                bar.menu = false;
                bar.studio.update(cx, |studio, cx| studio.change_settings(|s| s.microphone = false, cx));
            });
            menu = menu
                .child(
                    MenuItem::new("no-microphone", words.no_microphone_wanted(), silent).checked(!settings.microphone),
                )
                .child(MenuSeparator)
                .child(MenuTitle(words.camera_short().into()))
                .children(self.cameras.iter().cloned().enumerate().map(|(i, (id, name))| {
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
                }));
            let unseen = act(cx, |bar: &mut Self, _, cx| {
                bar.menu = false;
                bar.studio.update(cx, |studio, cx| studio.change_settings(|s| s.webcam = false, cx));
            });
            menu = menu
                .child(MenuItem::new("no-camera", words.no_camera_wanted(), unseen).checked(!settings.webcam))
                .child(MenuSeparator);
        }
        let mut extras: Vec<(&'static str, Icon, &'static str, bool, Flag)> =
            vec![("sound-item", Icon::Sound, words.system_sound(), settings.system_sound, |s| &mut s.system_sound)];
        if !studio.records_tab() && studio.can_click() {
            extras.push(("clicks-item", Icon::Click, words.clicks_short(), settings.clicks, |s| &mut s.clicks));
        }
        menu = menu.child(MenuTitle(words.also_in_the_video().into())).children(extras.into_iter().map(
            |(id, icon, label, on, field)| {
                let flip = act(cx, move |bar: &mut Self, _, cx| {
                    bar.studio.update(cx, |studio, cx| {
                        studio.change_settings(|settings| *field(settings) = !*field(settings), cx);
                    });
                });
                MenuItem::new(id, label, flip).icon(icon).checked(on)
            },
        ));
        if !studio.records_tab() {
            menu = menu.child(MenuSeparator).child(MenuTitle(words.frames_per_second().into())).children(RATES.map(
                |rate| {
                    let choose = act(cx, move |bar: &mut Self, _, cx| {
                        bar.menu = false;
                        bar.set_rate(rate, cx);
                    });
                    MenuItem::new(("rate", rate as usize), format!("{rate} fps"), choose).checked(settings.fps == rate)
                },
            ));
        }
        let smaller = act(cx, |bar: &mut Self, _, cx| bar.set_small(true, cx));
        let smaller = MenuItem::new("smaller", words.smaller_bar(), smaller).icon(Icon::Shrink);
        let ask = |ask: Ask| {
            act(cx, move |bar: &mut Self, _, cx| {
                (bar.menu, bar.asked) = (false, Some(ask));
                cx.notify();
            })
        };
        menu.child(MenuSeparator)
            .child(smaller)
            .child(MenuItem::new("again", words.start_again(), ask(Ask::Again)).icon(Icon::RotateCcw))
            .child(
                MenuItem::new("throw-item", words.throw_away_recording(), ask(Ask::Throw)).icon(Icon::Trash).danger(),
            )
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
            "microphone" => true,
            "webcam" => !tab || laid,
            "sound" => !runs,
            "clicks" => !runs && !tab && studio.can_click(),
            "halo" => runs && !tab && studio.can_halo(),
            _ => !tab,
        };
        let mut switches: [(&'static str, Icon, &'static str, bool, Flag); 6] = [
            ("webcam", Icon::VideoCamera, words.webcam(), settings.webcam, |s| &mut s.webcam),
            ("microphone", Icon::Microphone, words.microphone(), settings.microphone, |s| &mut s.microphone),
            ("sound", Icon::Sound, words.system_sound(), settings.system_sound, |s| &mut s.system_sound),
            ("keys", Icon::Keys, words.keys_short(), settings.keys, |s| &mut s.keys),
            ("clicks", Icon::Click, words.clicks_short(), settings.clicks, |s| &mut s.clicks),
            ("halo", Icon::Round, words.halo(), settings.halo, |s| &mut s.halo),
        ];
        if runs {
            // the voice is what is switched most while it runs
            switches.swap(0, 1);
        }
        let small = settings.small_bar && runs;
        let switches: Vec<ToolButton> = switches
            .into_iter()
            .filter(|(id, ..)| shown(id))
            .map(|(id, icon, label, on, field)| {
                let flip = act(cx, move |bar: &mut Self, _, cx| {
                    bar.studio.update(cx, |studio, cx| {
                        studio.change_settings(|settings| *field(settings) = !*field(settings), cx);
                    });
                });
                ToolButton::new(id, icon, label, flip).switch(on)
            })
            .collect();
        let stop = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::stop_recording));
        let draws = studio.draws();
        let draw = act(cx, move |bar: &mut Self, _, cx| {
            bar.studio.update(cx, |studio, cx| studio.set_drawing(!draws, cx));
        });
        let draw = studio
            .can_draw()
            .then(|| ToolButton::new("draw", Icon::Pen, words.draw_on_the_screen(), draw).pressed(draws));
        // the whole bar can be dragged; the grip says so
        let grip = ToolbarGrip::new(|_, _, _| {});
        let bar = if tab && runs && studio.waits_for_tab() {
            Self::waits_for_tab(words, cx)
        } else if let Some(recorded) = recorded {
            let time = clock(recorded.as_secs());
            let pause = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::toggle_pause));
            let choices = act(cx, |bar: &mut Self, _, cx| bar.open_menu(cx));
            let choices = ToolButton::new("choices", Icon::Ellipsis, words.more_choices(), choices).pressed(self.menu);
            let throw = act(cx, |bar: &mut Self, _, cx| {
                (bar.menu, bar.asked) = (false, Some(Ask::Throw));
                cx.notify();
            });
            let throw =
                ToolButton::new("throw", Icon::Trash, words.discard(), throw).pressed(self.asked == Some(Ask::Throw));
            let label = match (session.is_paused(), small) {
                (true, _) => words.stop().to_owned(),
                (false, true) => time.clone(),
                (false, false) => format!("{} {time}", words.stop()),
            };
            let stop = Button::new("stop", label).icon(Icon::Stop).tone(Tone::Danger).on_click(stop);
            if session.is_paused() {
                // what is recorded stands still, and that is what counts now
                let status = ToolbarStatus { live: false, value: time.into(), detail: words.paused().into() };
                let resume = Button::new("pause", words.go_on()).icon(Icon::Record).tone(Tone::Accent);
                Toolbar::new()
                    .framed()
                    .child(status)
                    .child(resume.on_click(pause))
                    .child(stop)
                    .child(ToolbarSeparator)
                    .children(switches)
                    .child(ToolbarSeparator)
                    .child(throw)
                    .child(choices)
                    .child(grip)
            } else if small {
                let larger = act(cx, |bar: &mut Self, _, cx| bar.set_small(false, cx));
                Toolbar::new()
                    .framed()
                    .child(stop)
                    .child(ToolButton::new("pause", Icon::Pause, words.pause(), pause))
                    .children(draw)
                    .child(ToolButton::new("more", Icon::Gear, words.more(), larger))
                    .child(grip)
            } else {
                let mark = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::mark_moment));
                Toolbar::new()
                    .framed()
                    .child(stop)
                    .child(ToolButton::new("pause", Icon::Pause, words.pause(), pause))
                    .child(ToolbarSeparator)
                    .children(switches)
                    .children(draw)
                    .child(ToolButton::new("mark", Icon::Flag, words.mark_this_moment(), mark))
                    .child(ToolbarSeparator)
                    .child(throw)
                    .child(choices)
                    .child(grip)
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
            Toolbar::new()
                .framed()
                .child(Button::new("now", words.start_now()).icon(Icon::Record).tone(Tone::Danger).on_click(hurry))
                .child(ToolButton::new("give-up", Icon::Close, words.stop_countdown(), stop))
        } else {
            let start = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::start_recording));
            let kinds = (!tab).then(|| self.kinds(words, cx));
            Toolbar::new()
                .framed()
                .children(kinds.into_iter().flatten())
                .children((!tab).then_some(ToolbarSeparator))
                .children(switches)
                .child(ToolbarSeparator)
                .children((!tab).then(|| Self::rates(settings.fps, cx)))
                .children((!tab).then_some(ToolbarSeparator))
                .child(Button::new("start", words.begin()).icon(Icon::Record).tone(Tone::Danger).on_click(start))
                .child(ToolButton::new("cancel", Icon::Close, words.cancel(), stop))
        };
        let extra = match self.asked.filter(|_| recorded.is_some()) {
            Some(ask) => Some(self.question(ask, words, cx).into_any_element()),
            None if self.menu && recorded.is_some() => Some(self.menu(words, cx).into_any_element()),
            None => None,
        };
        // a region can still be given an exact size; a whole screen, an app or a tab has its own
        let own = |plan: &RecordPlan| plan.app.is_some() || plan.area == plan.monitor.area;
        let region = session.is_idle() && !tab && studio.plan().is_some_and(|plan| !own(plan));
        let shape = region.then(|| self.shape(words, cx));
        let (monitor, gap) = (self.monitor, physical(&self.monitor, look.density.region_gap));
        // the window ends where the bar ends: only the line around the bar needs room
        let content = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|bar, event: &KeyDownEvent, _, cx| {
                let idle = bar.studio.read(cx).session().is_idle();
                if event.keystroke.key == "escape" && (bar.menu || bar.asked.is_some()) {
                    (bar.menu, bar.asked) = (false, None);
                    cx.notify();
                } else if idle && event.keystroke.key == "escape" {
                    bar.studio.update(cx, Studio::stop_recording);
                }
            }))
            .flex()
            .flex_col()
            .items_center()
            .gap(look.density.row_gap)
            .p(look.border.default)
            .children(self.notes(words, cx))
            .children(extra)
            .children(shape)
            .child(bar);
        let keys = studio.shows_keys().then(|| super::keys::room_of(area, &monitor, settings.keys_style()));
        self.floating.hold(content, move |content, _| beside(area, content, monitor.area, gap, keys))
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
    fn a_whole_monitor_sends_the_bar_to_another_one() {
        let monitor = |id, area| Monitor { id, area, scale: 1.0, primary: id == 1 };
        let monitors = [monitor(1, MONITOR), monitor(2, Area { left: 1920, ..MONITOR })];
        assert_eq!(RecordBar::home(MONITOR, &monitors, &monitors[0]).id, 2);
        assert_eq!(RecordBar::home(BAR, &monitors, &monitors[0]).id, 1);
        assert_eq!(RecordBar::home(MONITOR, &monitors[..1], &monitors[0]).id, 1);
    }
}
