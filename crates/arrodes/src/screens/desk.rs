//! Opens and closes the windows. It follows the studio and the screens; no screen knows another one.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{Look, Toast};
use am_tokens::window::{theme, COMFORTABLE};
use am_tokens::Shade;
use arrodes_core::area::Area;
use arrodes_core::library::Kind;
use arrodes_core::markup::Document;
use arrodes_core::port::{Monitor, POLL};
use arrodes_core::settings::{hotkey_text, Appearance, Deed};
use gpui_kit::{
    size, AnyWindowHandle, App, AppContext, Bounds, Context, DisplayId, Entity, PathPromptOptions, Pixels, Render,
    RenderImage, Size, TitlebarOptions, WeakEntity, Window, WindowAppearance, WindowBounds, WindowOptions,
};

use super::bar::{RecordBar, RecordFrame};
use super::card::{CardEvent, CardPictures, NoticeCard, PictureCard, ReplayCard, Told};
use super::done::{DoneEvent, DoneScreen};
use super::edit::{EditEvent, EditScreen};
use super::fly::{FlyScreen, Landed};
use super::home::{HomeEvent, HomeScreen};
use super::library::{LibraryEvent, LibraryScreen};
use super::merge::{MergeEvent, MergeScreen};
use super::pick::{self, PickScreen};
use super::preferences::PreferencesScreen;
use super::steps::StepsScreen;
use super::support::{cover_monitor, floating, overlay};
use super::thumbs::Thumbs;
use super::wait::WaitScreen;
use crate::studio::{Answer, Next, Notice, Picking, PickingEnd, Purpose, Studio, StudioEvent};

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
    Fly,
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
    /// The picture on its way, and the card that waits for it.
    fly: Option<Entity<FlyScreen>>,
    card: Option<WeakEntity<PictureCard>>,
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
                let _ = desk.update(cx, |desk: &mut Self, _| {
                    desk.windows.retain(|_, window| there.contains(window));
                    // the pictures that were joined go with their window
                    let merges = desk.windows.contains_key(&Slot::Merge) || desk.opening.contains(&Slot::Merge);
                    desk.merge.take_if(|_| !merges);
                });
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
            fly: None,
            card: None,
            told: cx.new(|_| Told::default()),
        };
        desk.follow_appearance(cx);
        let moves = desk.studio.read(cx).system().own_windows.wants_motion();
        cx.set_reduce_motion(!moves);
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
            StudioEvent::Notice(Notice::NotSaved(text)) => {
                let title = self.studio.read(cx).words().failed();
                self.open_notice((title.to_owned(), text.clone()), cx);
                self.told.update(cx, |told, _| told.folder = true);
            }
            StudioEvent::Notice(Notice::Done(answer)) => self.show_answer(answer, cx),
            StudioEvent::StepsChanged | StudioEvent::LibraryChanged | StudioEvent::Dropped(_) => {}
        }
    }

    /// What went well is said in the window in which it was asked for.
    fn show_answer(&self, answer: &Answer, cx: &mut Context<'_, Self>) {
        let Some(window) = cx.active_window() else { return };
        let (words, studio, answer) = (self.studio.read(cx).words(), self.studio.clone(), answer.clone());
        // the window is busy with the press that led here
        cx.defer(move |cx| {
            let _ = cx.update_window(window, |_, window, cx| {
                let toast = Toast::done(answer.text);
                let toast = match answer.next {
                    Next::Nothing => toast,
                    Next::Folder(folder) => toast.action(words.show_folder(), move |_, cx| {
                        studio.update(cx, |studio, cx| studio.show(&folder, cx));
                    }),
                    Next::Undo => toast.action(words.undo(), move |_, cx| studio.update(cx, Studio::take_back)),
                };
                toast.show(window, cx);
            });
        });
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
        let system = self.studio.read(cx).system().clone();
        // whatever is opened unseen has to be shown by somebody; here, so that none is forgotten
        let covered = options.display_id.filter(|_| !options.show && options.focus);
        let covered = covered.and_then(|id| system.screen.monitors().into_iter().find(|m| DisplayId::new(m.id) == id));
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            let view = build(window, cx);
            if let Some(monitor) = covered {
                cover_monitor(window, &system, &monitor, true, cx);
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
                            arrodes_core::log::note(format_args!("open {slot:?}"));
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
                    Err(error) => arrodes_core::log::note(format_args!("{slot:?} did not open: {error:#}")),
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
            // the taskbar shows the name over the small picture of the window
            titlebar: Some(TitlebarOptions {
                title: Some("Arrodes".into()),
                ..gpui_kit::component::TitleBar::title_bar_options()
            }),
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
                    HomeEvent::Open(kind, path) => desk.open_file(*kind, path.clone(), cx),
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
                    LibraryEvent::Open(kind, path) => desk.open_file(*kind, path.clone(), cx),
                });
            })
            .detach();
            screen
        });
    }

    /// The marks for a picture, the strip for a video, the folder for steps.
    fn open_file(&mut self, kind: Kind, path: PathBuf, cx: &mut Context<'_, Self>) {
        match kind {
            Kind::Picture => self.studio.update(cx, |studio, cx| studio.open_picture(path, cx)),
            Kind::Video => self.open_done(path, cx),
            Kind::Steps => self.studio.update(cx, |studio, cx| studio.show(&path, cx)),
        }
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
        self.studio.update(cx, |studio, _| studio.finish_leaving());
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
        // the card is not seen before its picture has come to it
        let unseen = slot == Slot::Card && self.fly.is_some();
        if self.leaving.is_empty() || unseen || matches!(slot, Slot::Pick(_)) {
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
        // only what was just taken lies over the desktop; an old picture is looked at in a window like any other
        let options = if document.is_taken() { options } else { Self::page(cx) };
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
        match event {
            EditEvent::Done { document, file } => {
                self.from_home = false;
                // the marks go when the picture stands in their place, ready to fly
                self.leaving.extend(self.windows.remove(&Slot::Edit));
                self.finish_edit(document, file.clone(), cx);
            }
            EditEvent::Cancel => {
                self.close(Slot::Edit, cx);
                self.go_home(cx);
            }
            EditEvent::Again => {
                self.close(Slot::Edit, cx);
                self.studio.update(cx, |studio, cx| studio.begin(Purpose::Picture, cx));
            }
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

    /// Everything heavy is done before anything moves, and away from the interface: else the first pictures of the movement are
    /// missing, and it jumps.
    fn open_card(&mut self, document: Document, file: PathBuf, cx: &mut Context<'_, Self>) {
        self.close(Slot::Card, cx);
        let letters = self.studio.read(cx).system().letters.clone();
        let making = cx.background_executor().spawn(async move {
            let pictures = CardPictures::of(&document, &*letters);
            (document, pictures)
        });
        cx.spawn(async move |desk, cx| {
            let (document, pictures) = making.await;
            let _ = desk.update(cx, |desk, cx| desk.show_card(document, pictures, file, cx));
        })
        .detach();
    }

    fn show_card(&mut self, document: Document, pictures: CardPictures, file: PathBuf, cx: &mut Context<'_, Self>) {
        // the person may have gone on already
        if self.studio.read(cx).is_picking() {
            self.let_go(cx);
            return;
        }
        self.close(Slot::Card, cx);
        let flies = self.open_fly(&document, pictures.whole.clone(), cx);
        let monitor = self.monitor_of(&document, cx).or_else(|| self.monitor_here(cx));
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else {
            self.let_go(cx);
            return;
        };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Card, options, cx, move |window, cx| {
            let screen = cx.new(|cx| PictureCard::new(studio, document, pictures, file, flies, monitor, window, cx));
            let _ = desk.update(cx, |desk, _| desk.card = Some(screen.downgrade()));
            cx.subscribe(&screen, move |_, event: &CardEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_card(Slot::Card, event, cx));
            })
            .detach();
            screen
        });
    }

    /// Puts the picture where it was taken, to fly from there to its card. Whether it does: a picture from a file was taken
    /// nowhere, and some people want nothing to move.
    fn open_fly(&mut self, document: &Document, picture: Arc<RenderImage>, cx: &mut Context<'_, Self>) -> bool {
        self.close(Slot::Fly, cx);
        self.fly = None;
        let (shot, frame) = (document.shot().area, document.frame());
        let from = Area { left: shot.left + frame.left, top: shot.top + frame.top, ..frame };
        let taken = document.is_taken() && !cx.reduce_motion();
        let Some(monitor) = self.monitor_of(document, cx).filter(|_| taken) else { return false };
        let Some(options) = overlay(&monitor, cx) else { return false };
        let system = self.studio.read(cx).system().clone();
        let fly = cx.new(|cx| FlyScreen::new(picture, from, &monitor, cx));
        cx.subscribe(&fly, |desk: &mut Self, _, _: &Landed, cx| desk.land(cx)).detach();
        self.fly = Some(fly.clone());
        let options = WindowOptions { focus: false, ..options };
        self.open(Slot::Fly, options, cx, move |window, cx| {
            fly.update(cx, |fly, cx| fly.show(&monitor, &system, window, cx));
            fly
        });
        true
    }

    /// The card takes over from the flying picture.
    fn land(&mut self, cx: &mut Context<'_, Self>) {
        self.fly = None;
        if let Some(card) = self.card.take().and_then(|card| card.upgrade()) {
            card.update(cx, PictureCard::arrive);
        }
        // one more moment, so that the card is drawn below before the picture above it goes
        self.leaving.extend(self.windows.remove(&Slot::Fly));
        self.replace_leaving(Slot::Card, cx);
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
                *told = Told { title, lines: Vec::new(), folder: false };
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

    fn choose_folder(&self, cx: &mut Context<'_, Self>) {
        let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
        let (answer, studio) = (cx.prompt_for_paths(options), self.studio.clone());
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(mut paths))) = answer.await else { return };
            let Some(path) = paths.pop() else { return };
            studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.picture_folder = path, cx));
        })
        .detach();
    }

    fn follow_card(&mut self, slot: Slot, event: &CardEvent, cx: &mut Context<'_, Self>) {
        if let CardEvent::Stands(place) = event {
            if let Some(fly) = self.fly.clone() {
                fly.update(cx, |fly, cx| fly.fly_to(*place, cx));
            }
            return;
        }
        self.close(slot, cx);
        match event {
            CardEvent::Annotate(document, file) => self.open_edit(document.clone(), Some(file.clone()), cx),
            CardEvent::Merge(document) => self.merge_document(document, cx),
            CardEvent::Watch(path) => self.open_done(path.clone(), cx),
            CardEvent::ChooseFolder => self.choose_folder(cx),
            CardEvent::Closed | CardEvent::Stands(_) => {}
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
