//! Opens and closes the windows. It follows the studio and the screens; no screen knows another one.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use allied_gpui::Look;
use am_tokens::window::{theme, COMFORTABLE};
use am_tokens::Shade;
use arrodes_core::area::Area;
use arrodes_core::markup::Document;
use arrodes_core::port::{Monitor, POLL};
use arrodes_core::settings::{hotkey_text, Appearance, Deed};
use gpui_kit::{
    size, AnyWindowHandle, App, AppContext, Bounds, Context, DisplayId, Entity, Pixels, Render, Size, Window,
    WindowAppearance, WindowBounds, WindowOptions,
};

use super::bar::{RecordBar, RecordFrame};
use super::card::{CardEvent, NoticeCard, PictureCard, ReplayCard, Told};
use super::done::{DoneEvent, DoneScreen};
use super::edit::{EditEvent, EditScreen};
use super::home::{HomeEvent, HomeScreen};
use super::library::{LibraryEvent, LibraryScreen};
use super::merge::{MergeEvent, MergeScreen};
use super::pick::{self, PickScreen};
use super::preferences::PreferencesScreen;
use super::steps::StepsScreen;
use super::support::{floating, overlay};
use super::thumbs::Thumbs;
use super::wait::WaitScreen;
use crate::studio::{Notice, Picking, PickingEnd, Purpose, Studio, StudioEvent};

/// The theme of the design; the app does not offer others.
const THEME: &str = "github";

/// After this long a new window has been drawn, also on a slow monitor.
const DRAWN: Duration = POLL.saturating_mul(2);

/// The windows. There is at most one of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Home,
    Preferences,
    Library,
    Steps,
    Merge,
    Done,
    Edit,
    Card,
    Replay,
    Notice,
    Wait,
    Frame,
    Bar,
    Pick(u64),
}

/// The monitor on which most of an area lies.
fn most_of(area: Area, monitors: &[Monitor]) -> Option<Monitor> {
    let seen = |m: &Monitor| area.within(m.area).map_or(0, |part| u64::from(part.width) * u64::from(part.height));
    monitors.iter().filter(|m| seen(m) > 0).max_by_key(|m| seen(m)).copied()
}

pub struct Desk {
    studio: Entity<Studio>,
    thumbs: Entity<Thumbs>,
    windows: HashMap<Slot, AnyWindowHandle>,
    /// Windows on their way: a second call meanwhile opens no second one.
    opening: HashSet<Slot>,
    merge: Option<Entity<MergeScreen>>,
    /// Windows that go as soon as the next one stands in their place, so that the desktop does not flash up between.
    leaving: Vec<AnyWindowHandle>,
    /// Whether the main window began what is going on.
    from_home: bool,
    quitting: bool,
    /// What the notice says.
    told: Entity<Told>,
}

impl Desk {
    pub fn new(studio: Entity<Studio>, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |desk: &mut Self, _, event: &StudioEvent, cx| desk.follow(event, cx)).detach();
        // a window that was closed from outside, or by its own title bar, is forgotten
        let desk = cx.weak_entity();
        cx.on_window_closed(move |cx, _| {
            let desk = desk.clone();
            // the desk may be the one that closes it, and is busy until that is done
            cx.defer(move |cx| {
                let there = cx.windows();
                let _ = desk.update(cx, |desk: &mut Self, _| desk.windows.retain(|_, window| there.contains(window)));
            });
        })
        .detach();
        let system = studio.read(cx).system().clone();
        let thumbs = cx.new(|_| Thumbs::new(system));
        let mut desk = Self {
            studio,
            thumbs,
            windows: HashMap::new(),
            opening: HashSet::new(),
            merge: None,
            leaving: Vec::new(),
            from_home: false,
            quitting: false,
            told: cx.new(|_| Told::default()),
        };
        desk.follow_appearance(cx);
        let (title, early) =
            desk.studio.update(cx, |studio, _| (studio.words().failed().to_owned(), studio.take_early()));
        for text in early {
            desk.open_notice((title.clone(), text), cx);
        }
        desk
    }

    fn follow(&mut self, event: &StudioEvent, cx: &mut Context<'_, Self>) {
        match event {
            StudioEvent::PickingStarted(picking) => self.open_picking(picking, cx),
            StudioEvent::PickingEnded(end) => self.end_picking(*end, cx),
            StudioEvent::WaitingChanged => self.follow_waiting(cx),
            StudioEvent::Captured { document, file, edit: true } => {
                self.open_edit(document.clone(), file.clone(), cx);
            }
            StudioEvent::Captured { document, file, .. } => {
                self.from_home = false;
                if let Some(file) = file {
                    self.open_card(document.clone(), file.clone(), cx);
                }
            }
            StudioEvent::RecordingChanged => self.follow_recording(cx),
            StudioEvent::Recorded(path) => {
                self.from_home = false;
                self.open_done(path.clone(), cx);
            }
            StudioEvent::ReplaySaved(path) => self.open_replay(Some(path.clone()), cx),
            StudioEvent::SettingsChanged => self.follow_appearance(cx),
            StudioEvent::OpenRequested => self.open_home(cx),
            StudioEvent::ReplayWanted => self.open_replay(None, cx),
            StudioEvent::CountGivenUp => {
                self.follow_waiting(cx);
                self.go_home(cx);
            }
            StudioEvent::QuitRequested => self.quit(cx),
            StudioEvent::Notice(Notice::Failed(text)) => {
                let title = self.studio.read(cx).words().failed();
                self.open_notice((title.to_owned(), text.clone()), cx);
            }
            // what went well is seen in the window where it was done
            StudioEvent::Notice(Notice::Done(_)) | StudioEvent::StepsChanged | StudioEvent::LibraryChanged => {}
        }
    }

    fn follow_appearance(&self, cx: &mut Context<'_, Self>) {
        let shade = match self.studio.read(cx).settings().appearance {
            Appearance::Dark => Shade::Dark,
            Appearance::Light => Shade::Light,
            Appearance::System => match cx.window_appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Shade::Dark,
                WindowAppearance::Light | WindowAppearance::VibrantLight => Shade::Light,
            },
        };
        if let Some(theme) = theme(THEME) {
            Look::set(Look::new(theme, shade, &COMFORTABLE), cx);
        }
    }

    // ---- windows ----

    /// Opens a window in its slot, or brings the one that is there to the front.
    fn open<V: Render>(
        &mut self,
        slot: Slot,
        options: WindowOptions,
        cx: &mut Context<'_, Self>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) {
        if self.raise(slot, cx) || !self.opening.insert(slot) {
            return;
        }
        let hidden = !options.show;
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            let view = build(window, cx);
            if hidden {
                window.activate_window();
            }
            view
        });
        cx.spawn(async move |desk, cx| {
            let opened = opening.await;
            let _ = desk.update(cx, |desk, cx| {
                desk.opening.remove(&slot);
                match opened {
                    Ok((window, _)) => {
                        // the reason to open it may be gone by now
                        if desk.is_wanted(slot, cx) {
                            crate::log::note(format_args!("open {slot:?}"));
                            desk.windows.insert(slot, window);
                            desk.replace_leaving(slot, cx);
                            if slot == Slot::Frame {
                                desk.open_bar(cx);
                            }
                        } else {
                            let _ = cx.update_window(window, |_, window, _| window.remove_window());
                        }
                    }
                    // a card would fail the same way
                    Err(error) => crate::log::note(format_args!("{slot:?} did not open: {error:#}")),
                }
            });
        })
        .detach();
    }

    fn is_wanted(&self, slot: Slot, cx: &App) -> bool {
        let studio = self.studio.read(cx);
        match slot {
            Slot::Pick(_) => studio.is_picking(),
            Slot::Frame | Slot::Bar => studio.plan().is_some(),
            Slot::Wait => studio.waiting().is_some(),
            _ => true,
        }
    }

    /// Whether the window was there.
    fn raise(&mut self, slot: Slot, cx: &mut Context<'_, Self>) -> bool {
        let Some(window) = self.windows.get(&slot).copied() else { return false };
        let raised = cx.update_window(window, |_, window, _| window.activate_window()).is_ok();
        if !raised {
            self.windows.remove(&slot);
        }
        raised
    }

    fn close(&mut self, slot: Slot, cx: &mut Context<'_, Self>) {
        if let Some(window) = self.windows.remove(&slot) {
            let _ = cx.update_window(window, |_, window, _| window.remove_window());
        }
    }

    fn windowed(size: Size<Pixels>, cx: &App) -> WindowOptions {
        let bounds = Bounds::centered(None, size, cx);
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(gpui_kit::component::TitleBar::title_bar_options()),
            window_min_size: Some(size),
            ..WindowOptions::default()
        }
    }

    fn page(cx: &App) -> WindowOptions {
        let look = Look::of(cx);
        Self::windowed(size(look.part.window_page_width, look.part.window_page_height), cx)
    }

    /// The monitor with the pointer, else the main one.
    fn monitor_here(&self, cx: &App) -> Option<Monitor> {
        let screen = &self.studio.read(cx).system().screen;
        let (monitors, (left, top)) = (screen.monitors(), screen.pointer());
        let point = Area { left, top, width: 1, height: 1 };
        let here = monitors.iter().find(|m| point.within(m.area).is_some());
        here.or_else(|| monitors.iter().find(|m| m.primary)).or(monitors.first()).copied()
    }

    /// A floating window of any size on a monitor: it takes the size of its content at once.
    fn small(monitor: &Monitor, cx: &App) -> Option<WindowOptions> {
        let look = Look::of(cx);
        let id = DisplayId::new(monitor.id);
        let origin = cx.displays().iter().find(|display| display.id() == id)?.bounds().origin;
        let size = size(look.part.window_page_width, look.part.window_dialog_height);
        Some(floating(Bounds { origin, size }, id))
    }

    /// The wanted monitor with the options of a window on it. When the interface does not know that monitor, as right after it
    /// was plugged in, any other one: a window in the wrong place is better than none.
    fn on_monitor(
        &self,
        wanted: Option<Monitor>,
        options: impl Fn(&Monitor, &App) -> Option<WindowOptions>,
        cx: &App,
    ) -> Option<(Monitor, WindowOptions)> {
        let others = self.studio.read(cx).system().screen.monitors();
        wanted.into_iter().chain(others).find_map(|monitor| Some((monitor, options(&monitor, cx)?)))
    }

    // ---- each window ----

    pub fn open_home(&mut self, cx: &mut Context<'_, Self>) {
        let look = Look::of(cx);
        let options = Self::windowed(size(look.part.window_dialog_width, look.part.window_dialog_height), cx);
        let (studio, thumbs, desk) = (self.studio.clone(), self.thumbs.clone(), cx.weak_entity());
        self.open(Slot::Home, options, cx, move |window, cx| {
            let screen = cx.new(|cx| HomeScreen::new(studio, thumbs, window, cx));
            cx.subscribe(&screen, move |_, event: &HomeEvent, cx| {
                let _ = desk.update(cx, |desk, cx| match event {
                    HomeEvent::Begin(purpose) => desk.begin_from_home(*purpose, cx),
                    HomeEvent::Settings => desk.open_preferences(cx),
                    HomeEvent::Library => desk.open_library(cx),
                    HomeEvent::Steps => desk.open_steps(cx),
                    HomeEvent::Replay if desk.studio.read(cx).keeps_replay() => {
                        desk.studio.update(cx, Studio::save_replay);
                    }
                    HomeEvent::Replay => desk.open_replay(None, cx),
                    HomeEvent::Closed => desk.tell_of_tray(cx),
                });
            })
            .detach();
            screen
        });
    }

    fn open_preferences(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.clone();
        self.open(Slot::Preferences, Self::page(cx), cx, move |window, cx| {
            cx.new(|cx| PreferencesScreen::new(studio, window, cx))
        });
    }

    fn open_library(&mut self, cx: &mut Context<'_, Self>) {
        let (studio, thumbs, desk) = (self.studio.clone(), self.thumbs.clone(), cx.weak_entity());
        self.open(Slot::Library, Self::page(cx), cx, move |window, cx| {
            let screen = cx.new(|cx| LibraryScreen::new(studio, thumbs, window, cx));
            cx.subscribe(&screen, move |_, event: &LibraryEvent, cx| {
                let _ = desk.update(cx, |desk, cx| match event {
                    LibraryEvent::Merge(paths) => desk.merge_files(paths.clone(), cx),
                    LibraryEvent::Watch(path) => desk.open_done(path.clone(), cx),
                    LibraryEvent::Show(path) => {
                        let path = path.clone();
                        desk.studio.update(cx, |studio, cx| studio.show(&path, cx));
                    }
                    LibraryEvent::Annotate(path) => {
                        let path = path.clone();
                        desk.studio.update(cx, |studio, cx| studio.open_picture(path, cx));
                    }
                });
            })
            .detach();
            screen
        });
    }

    fn open_steps(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.clone();
        self.open(Slot::Steps, Self::page(cx), cx, move |window, cx| cx.new(|cx| StepsScreen::new(studio, window, cx)));
    }

    /// The window for joining, with what is in it already when it is open.
    fn merge_screen(&mut self, cx: &mut Context<'_, Self>) -> Entity<MergeScreen> {
        let open = self.raise(Slot::Merge, cx);
        if let Some(screen) = self.merge.clone().filter(|_| open) {
            return screen;
        }
        let studio = self.studio.clone();
        let screen = cx.new(|_| MergeScreen::new(studio));
        cx.subscribe(&screen, |desk: &mut Self, _, MergeEvent::Annotate(document), cx| {
            desk.close(Slot::Merge, cx);
            desk.open_edit(document.clone(), None, cx);
        })
        .detach();
        self.merge = Some(screen.clone());
        let shown = screen.clone();
        self.open(Slot::Merge, Self::page(cx), cx, move |_, _| shown);
        screen
    }

    fn merge_document(&mut self, document: &Document, cx: &mut Context<'_, Self>) {
        let picture = document.render(&*self.studio.read(cx).system().letters);
        self.merge_screen(cx).update(cx, |screen, cx| screen.add(picture, cx));
    }

    fn merge_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        let screen = self.merge_screen(cx);
        let files = self.studio.read(cx).system().files.clone();
        let reading = cx
            .background_executor()
            .spawn(async move { paths.iter().filter_map(|path| files.load_picture(path).ok()).collect::<Vec<_>>() });
        cx.spawn(async move |_, cx| {
            for picture in reading.await {
                screen.update(cx, |screen, cx| screen.add(picture, cx));
            }
        })
        .detach();
    }

    fn open_done(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        self.close(Slot::Done, cx);
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Done, Self::page(cx), cx, move |_, cx| {
            let screen = cx.new(|cx| DoneScreen::new(studio, path, cx));
            cx.subscribe(&screen, move |_, DoneEvent::RecordAnother, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    desk.close(Slot::Done, cx);
                    desk.studio.update(cx, |studio, cx| studio.begin(Purpose::Video, cx));
                });
            })
            .detach();
            screen
        });
    }

    fn open_picking(&mut self, picking: &Picking, cx: &mut Context<'_, Self>) {
        self.close(Slot::Card, cx);
        let state = pick::state(&self.studio, picking.clone(), self.from_home, cx);
        for monitor in picking.monitors.clone() {
            let Some(options) = overlay(&monitor, cx) else { continue };
            let state = state.clone();
            self.open(Slot::Pick(monitor.id), options, cx, move |window, cx| {
                cx.new(|cx| PickScreen::new(state, monitor, window, cx))
            });
        }
    }

    fn begin_from_home(&mut self, purpose: Purpose, cx: &mut Context<'_, Self>) {
        self.close(Slot::Home, cx);
        self.from_home = true;
        self.studio.update(cx, |studio, cx| studio.begin(purpose, cx));
    }

    /// A recording is finished and saved first.
    fn quit(&mut self, cx: &mut Context<'_, Self>) {
        self.quitting = true;
        if self.studio.read(cx).session().is_idle() {
            cx.quit();
        } else {
            self.studio.update(cx, Studio::stop_recording);
        }
    }

    /// Said once, the first time the window is closed.
    fn tell_of_tray(&mut self, cx: &mut Context<'_, Self>) {
        self.close(Slot::Home, cx);
        let studio = self.studio.read(cx);
        if studio.settings().knows_tray {
            return;
        }
        let (words, keys) = (studio.words(), hotkey_text(studio.settings().hotkeys.get(Deed::Picture)));
        self.open_notice((words.still_running().to_owned(), words.how_to_quit(&keys)), cx);
        self.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.knows_tray = true, cx));
    }

    /// Nothing came of what the main window began, so it is there again.
    fn go_home(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.from_home) {
            self.open_home(cx);
        }
    }

    fn end_picking(&mut self, end: PickingEnd, cx: &mut Context<'_, Self>) {
        let open: Vec<Slot> = self.windows.keys().copied().filter(|slot| matches!(slot, Slot::Pick(_))).collect();
        self.leaving.extend(open.into_iter().filter_map(|slot| self.windows.remove(&slot)));
        if end != PickingEnd::Replaced {
            self.let_go(cx);
        }
        if end == PickingEnd::Cancelled {
            self.go_home(cx);
        }
    }

    /// The windows that wait to leave go once the one in `slot` has been drawn.
    fn replace_leaving(&self, slot: Slot, cx: &mut Context<'_, Self>) {
        if self.leaving.is_empty() || matches!(slot, Slot::Pick(_)) {
            return;
        }
        cx.spawn(async move |desk, cx| {
            cx.background_executor().timer(DRAWN).await;
            let _ = desk.update(cx, Self::let_go);
        })
        .detach();
    }

    fn let_go(&mut self, cx: &mut Context<'_, Self>) {
        for window in std::mem::take(&mut self.leaving) {
            let _ = cx.update_window(window, |_, window, _| window.remove_window());
        }
    }

    /// The count stands on the monitor of the area. It never takes the keyboard from the person.
    fn follow_waiting(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let Some(waiting) = studio.waiting() else {
            self.close(Slot::Wait, cx);
            return;
        };
        if self.windows.contains_key(&Slot::Wait) {
            return;
        }
        let monitor = most_of(waiting.area, &studio.system().screen.monitors());
        let Some((monitor, options)) = self.on_monitor(monitor, overlay, cx) else { return };
        let options = WindowOptions { show: true, focus: false, ..options };
        let studio = self.studio.clone();
        self.open(Slot::Wait, options, cx, move |window, cx| {
            cx.new(|cx| WaitScreen::new(studio, &monitor, window, cx))
        });
    }

    fn open_edit(&mut self, document: Document, file: Option<PathBuf>, cx: &mut Context<'_, Self>) {
        self.close(Slot::Edit, cx);
        let monitor = self.monitor_of(&document, cx).or_else(|| self.monitor_here(cx));
        let Some((monitor, options)) = self.on_monitor(monitor, overlay, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Edit, options, cx, move |window, cx| {
            let screen = cx.new(|cx| EditScreen::new(studio, document, file, &monitor, window, cx));
            cx.subscribe(&screen, move |_, event: &EditEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.end_edit(event, cx));
            })
            .detach();
            screen
        });
    }

    fn end_edit(&mut self, event: &EditEvent, cx: &mut Context<'_, Self>) {
        self.close(Slot::Edit, cx);
        match event {
            EditEvent::Done { document, file } => {
                self.from_home = false;
                self.finish_edit(document, file.clone(), cx);
            }
            EditEvent::Cancel => self.go_home(cx),
            EditEvent::Again => self.studio.update(cx, |studio, cx| studio.begin(Purpose::Picture, cx)),
        }
    }

    /// A picture that no file holds yet becomes a new one; the card stands for it.
    fn finish_edit(&mut self, document: &Document, file: Option<PathBuf>, cx: &mut Context<'_, Self>) {
        let file = self.studio.update(cx, |studio, cx| {
            studio.copy_document(document, cx);
            file.unwrap_or_else(|| studio.save_document(document, cx))
        });
        self.open_card(document.clone(), file, cx);
    }

    /// The monitor on which most of a shot was taken.
    fn monitor_of(&self, document: &Document, cx: &App) -> Option<Monitor> {
        let (shot, frame) = (document.shot().area, document.frame());
        let place = Area { left: shot.left + frame.left, top: shot.top + frame.top, ..frame };
        most_of(place, &self.studio.read(cx).system().screen.monitors())
    }

    fn open_card(&mut self, document: Document, file: PathBuf, cx: &mut Context<'_, Self>) {
        self.close(Slot::Card, cx);
        let monitor = self.monitor_of(&document, cx).or_else(|| self.monitor_here(cx));
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Card, options, cx, move |window, cx| {
            let screen = cx.new(|cx| PictureCard::new(studio, document, file, monitor, window, cx));
            cx.subscribe(&screen, move |_, event: &CardEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_card(Slot::Card, event, cx));
            })
            .detach();
            screen
        });
    }

    fn open_replay(&mut self, saved: Option<PathBuf>, cx: &mut Context<'_, Self>) {
        if self.raise(Slot::Replay, cx) {
            return;
        }
        let monitor = self.monitor_here(cx);
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Replay, options, cx, move |window, cx| {
            let screen = cx.new(|cx| ReplayCard::new(studio, monitor, window, cx));
            if let Some(path) = saved {
                screen.update(cx, |screen, cx| screen.show(path, cx));
            }
            cx.subscribe(&screen, move |_, event: &CardEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_card(Slot::Replay, event, cx));
            })
            .detach();
            screen
        });
    }

    /// Says it in the card that is there, or in a new one. Two faults at once are both told.
    fn open_notice(&mut self, (title, text): (String, String), cx: &mut Context<'_, Self>) {
        let there = self.windows.contains_key(&Slot::Notice) || self.opening.contains(&Slot::Notice);
        self.told.update(cx, |told, cx| {
            if !there || told.title != title {
                *told = Told { title, lines: Vec::new() };
            }
            if !told.lines.contains(&text) {
                told.lines.push(text);
            }
            cx.notify();
        });
        if there {
            return;
        }
        let told = self.told.clone();
        let monitor = self.monitor_here(cx);
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Notice, options, cx, move |window, cx| {
            let screen = cx.new(|cx| NoticeCard::new(studio, told, monitor, window, cx));
            cx.subscribe(&screen, move |_, event: &CardEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_card(Slot::Notice, event, cx));
            })
            .detach();
            screen
        });
    }

    fn follow_card(&mut self, slot: Slot, event: &CardEvent, cx: &mut Context<'_, Self>) {
        self.close(slot, cx);
        match event {
            CardEvent::Annotate(document, file) => self.open_edit(document.clone(), Some(file.clone()), cx),
            CardEvent::Merge(document) => self.merge_document(document, cx),
            CardEvent::Watch(path) => self.open_done(path.clone(), cx),
            CardEvent::Closed => {}
        }
    }

    /// The frame and the bar stand as long as there is something to record.
    fn follow_recording(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let studio_picks = studio.is_picking() || studio.waiting().is_some();
        let Some(recorded) = studio.plan().map(|plan| plan.monitor) else {
            self.close(Slot::Frame, cx);
            self.close(Slot::Bar, cx);
            if self.quitting {
                cx.quit();
            } else if !studio_picks {
                self.go_home(cx);
            }
            return;
        };
        if self.windows.contains_key(&Slot::Frame) {
            return;
        }
        if let Some(options) = overlay(&recorded, cx) {
            let studio = self.studio.clone();
            self.open(Slot::Frame, options, cx, move |window, cx| {
                cx.new(|cx| RecordFrame::new(studio, recorded, window, cx))
            });
        } else if !self.windows.contains_key(&Slot::Bar) {
            // no frame, but never a recording that nobody can stop
            self.open_bar(cx);
        }
    }

    /// The bar comes after the frame, so it stands over it.
    fn open_bar(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let Some(plan) = studio.plan() else { return };
        let home = RecordBar::home(plan.area, &studio.system().screen.monitors(), &plan.monitor);
        let Some((home, options)) = self.on_monitor(Some(home), Self::small, cx) else { return };
        let studio = self.studio.clone();
        let options = WindowOptions { focus: true, ..options };
        self.open(Slot::Bar, options, cx, move |window, cx| cx.new(|cx| RecordBar::new(studio, home, window, cx)));
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod use_cases;
#[cfg(test)]
mod user;
