//! Opens and closes the windows. It follows the studio and the screens; no screen knows another one.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use allied_gpui::{Look, Toast};
use am_tokens::window::{theme, COMFORTABLE};
use am_tokens::Shade;
use arrodes_common::easel::render;
use arrodes_core::area::Area;
use arrodes_core::drawing::work::Work;
use arrodes_core::library::{is_gif, kind_of_file, Kind, VIDEOS};
use arrodes_core::pieces::pieces;
use arrodes_core::port::{Monitor, Program, POLL};
use arrodes_core::settings::{hotkey_text, Appearance, Deed, Source};
use gpui_kit::{
    size, Anchor, AnyWindowHandle, App, AppContext, Bounds, Context, Entity, PathPromptOptions, Pixels, Point, Render,
    RenderImage, Size, TitlebarOptions, WeakEntity, Window, WindowAppearance, WindowBounds, WindowDecorations,
    WindowOptions,
};

use self::edge::EdgeWatch;
use super::applive::AppScreen;
use super::ask::{Answered, Ask, AskScreen, Start};
use super::bar::{RecordBar, RecordFrame};
use super::camera::{CameraClosed, CameraScreen};
use super::card::{CardEvent, CardPictures, Made, NoticeCard, PictureCard, ReplayCard, Told};
use super::choose::{ChooseEvent, ChooseScreen};
use super::done::{DoneEvent, DoneScreen};
use super::draw::{DrawEvent, DrawScreen, Place};
use super::face::FaceScreen;
use super::files::{FilesEvent, FilesScreen, NewFile};
use super::fly::{FlyScreen, Landed};
use super::halo::HaloScreen;
use super::home::{HomeEvent, HomeScreen, Place as At};
use super::keys::KeysScreen;
use super::lesson::LessonCard;
use super::live::{LiveBar, LiveScreen};
use super::pick::{self, PickScreen};
use super::pin::{PinEvent, PinScreen};
use super::preferences::{gigabytes, Page};
use super::ring::Ring;
use super::say::{Said, SayScreen};
use super::shortcuts::{ShortcutsEvent, ShortcutsScreen};
use super::steps::StepsScreen;
use super::support::{cover_monitor, floating, has_no_bar, number, overlay, stand, tend, with_frame, Titled};
use super::thumbs::Thumbs;
use super::wait::WaitScreen;
use super::welcome::{WelcomeScreen, Welcomed};
use crate::studio::{Answer, Choice, Next, Notice, Picking, PickingEnd, Purpose, Studio, StudioEvent};

/// After this long a new window has been drawn, also on a slow monitor.
const DRAWN: Duration = POLL.saturating_mul(2);
/// A window is seen after this at the latest, also when it was not drawn by then.
const UNVEILED: Duration = POLL.saturating_mul(8);

/// A frame is drawn after it was told of, and is on the monitor one later.
const FRAMES_TO_BE_SEEN: u8 = 2;

/// What the interface is drawn with, once: a driver is behind many a fault that nobody else sees.
fn tell_graphics(window: &Window) {
    static TOLD: std::sync::Once = std::sync::Once::new();
    TOLD.call_once(|| tracing::info!(graphics = ?window.gpu_specs(), "the interface is drawn"));
}

/// Where a new window stands, in the points of the interface and in pixels.
fn tell_opened(slot: Slot, window: AnyWindowHandle, asked: Instant, cx: &mut App) {
    let _ = cx.update_window(window, |_, window, _| {
        let (scale, size) = (window.scale_factor(), window.viewport_size());
        let pixels = (f32::from(size.width) * scale, f32::from(size.height) * scale);
        tracing::info!(
            ?slot,
            number = number(window),
            bounds = ?window.bounds(),
            scale,
            ?pixels,
            after = ?asked.elapsed(),
            "window opened"
        );
    });
}

/// Whether a window of this size is exactly as large as the monitor it covers.
fn fills(size: Size<Pixels>, scale: f32, area: Area) -> bool {
    let whole = |length: Pixels| f64::from(f32::from(length) * scale).round();
    (whole(size.width), whole(size.height)) == (f64::from(area.width), f64::from(area.height))
}

/// A window that did not find its place after so many frames is not waited for any longer.
const PATIENCE: u8 = 120;

/// Waits for a new window to be drawn where it belongs.
#[derive(Debug, Clone, Copy)]
struct Settling {
    /// The monitor it covers. A window that covers none is as large as its content, and settled when that stays.
    cover: Option<Area>,
    last: Size<Pixels>,
    left: u8,
    patience: u8,
}

impl Settling {
    fn new(cover: Option<Area>) -> Self {
        Self { cover, last: Size::default(), left: FRAMES_TO_BE_SEEN, patience: PATIENCE }
    }

    /// Calls back once the window was drawn in its last size for so many frames.
    fn wait(self, window: &Window, then: impl FnOnce(&mut App) + 'static) {
        window.on_next_frame(move |window, cx| {
            let (now, patience) = (window.viewport_size(), self.patience.saturating_sub(1));
            let settled = self.cover.map_or(now == self.last, |area| fills(now, window.scale_factor(), area));
            tracing::trace!(settled, size = ?now, wanted = ?self.cover, left = self.left, "a frame of a new window");
            if settled && self.left == 0 {
                then(cx);
            } else if patience > 0 {
                let left = if settled { self.left - 1 } else { FRAMES_TO_BE_SEEN };
                Self { last: now, left, patience, ..self }.wait(window, then);
            }
        });
    }
}

/// A window that is there and not seen yet.
#[derive(Debug, Clone, Copy)]
struct Veiled {
    asked: Instant,
    drawn: bool,
}

/// The windows. There is at most one of each; those with a number can stand beside each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Home,
    Welcome,
    Shortcuts,
    Steps,
    Done,
    /// The tools over the desktop, where a picture was just taken.
    Edit,
    /// The pictures and videos that are edited.
    Files,
    /// What a test calls the tab of a picture, and that of the video.
    #[cfg(test)]
    Drawing(u64),
    #[cfg(test)]
    Editor,
    Pinned(u64),
    Say,
    Card,
    Fly,
    /// The card for last moments that were saved.
    Replay,
    Notice,
    /// A question before the app ends.
    Ask,
    Wait,
    Frame,
    /// The frame of a region that reaches over to this monitor.
    FrameBeside(u64),
    Bar,
    Choose,
    Camera,
    /// The face, the app that is recorded, and what is drawn on the screen with its tools.
    Face,
    Keys,
    Halo,
    App,
    Live,
    LiveBar,
    Pick(u64),
    /// The ring of actions, unseen until it is called, on each monitor.
    Ring(u64),
    /// The line on the edge of the screen, the card after it was sent away, and the steps that show how all this is used.
    Edge,
    EdgeGone,
    Lesson,
}

/// The monitor on which most of an area lies.
fn most_of(area: Area, monitors: &[Monitor]) -> Option<Monitor> {
    let seen = |m: &Monitor| area.within(m.area).map_or(0, |part| u64::from(part.width) * u64::from(part.height));
    monitors.iter().filter(|m| seen(m) > 0).max_by_key(|m| seen(m)).copied()
}

/// Where on the desktop a picture was taken; `None` for one from a file.
fn taken_from(work: &Work) -> Option<Area> {
    let (shot, frame) = (work.shot().filter(|_| work.is_taken())?.area, work.kept());
    Some(Area { left: shot.left + frame.left, top: shot.top + frame.top, ..frame })
}

#[allow(clippy::struct_excessive_bools, reason = "each is a state of its own")]
pub struct Desk {
    studio: Entity<Studio>,
    thumbs: Entity<Thumbs>,
    windows: HashMap<Slot, AnyWindowHandle>,
    /// Windows on their way: a second call meanwhile opens no second one.
    opening: HashSet<Slot>,
    /// The drawings in windows, the last one at the end.
    /// The picture that was just taken, with the tools over it.
    edit: Option<WeakEntity<DrawScreen>>,
    files: Option<WeakEntity<FilesScreen>>,
    /// What waits to be opened there.
    unopened: Vec<NewFile>,
    /// Something is taken or recorded for the files that are open, and comes to them.
    taking: bool,
    /// Another video is recorded from the window of the last one, which waits unseen until it is there.
    another: bool,
    /// The video in the window of a finished one.
    done: Option<PathBuf>,
    ring: Entity<Ring>,
    edge: EdgeWatch,
    lesson: Option<WeakEntity<LessonCard>>,
    /// The next picture belongs to this drawing.
    adding: Option<u64>,
    /// Counts the windows that can stand beside each other.
    count: u64,
    say: Option<WeakEntity<SayScreen>>,
    home: Option<WeakEntity<HomeScreen>>,
    /// Windows that go as soon as the next one stands in their place, so that the desktop does not flash up between.
    leaving: Vec<AnyWindowHandle>,
    /// The windows that are not drawn in their place yet. The system shows a new window where and as large as it likes, and seen
    /// then, it would jump. No picking screen is seen before all are ready, or one monitor would turn dark after the other.
    veiled: HashMap<Slot, Veiled>,
    /// Whether the main window was put away for what is going on, and comes back after it.
    from_home: bool,
    /// Where the person was in the main window when it was last seen.
    place: At,
    quitting: bool,
    /// What the app is drawn on now, and whether its windows get no title bar from the system.
    shade: Shade,
    own_bars: bool,
    /// The monitor the frame of a recording was opened on.
    framed: Option<u64>,
    /// The monitor the pressed keys were opened for.
    keys_on: Option<u64>,
    /// The recording that was begun last, to try it once more.
    last: Option<Start>,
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
                });
            });
        })
        .detach();
        let system = studio.read(cx).system().clone();
        for monitor in system.screen.monitors() {
            tracing::info!(?monitor, "a monitor");
        }
        let thumbs = cx.new(|_| Thumbs::new(system));
        let mut desk = Self {
            studio,
            thumbs,
            windows: HashMap::new(),
            opening: HashSet::new(),
            edit: None,
            files: None,
            unopened: Vec::new(),
            taking: false,
            another: false,
            done: None,
            ring: cx.new(|_| Ring::default()),
            edge: EdgeWatch::default(),
            lesson: None,
            adding: None,
            count: 0,
            say: None,
            home: None,
            leaving: Vec::new(),
            veiled: HashMap::new(),
            from_home: false,
            place: At::Video,
            quitting: false,
            framed: None,
            keys_on: None,
            shade: Shade::Dark,
            own_bars: false,
            last: None,
            fly: None,
            card: None,
            told: cx.new(|_| Told::default()),
        };
        // the sheet with all keys, from every window
        let sheet = cx.weak_entity();
        cx.observe_keystrokes(move |desk: &mut Self, event, _, cx| {
            let typing = desk.studio.read(cx).is_typing_hotkey();
            // it may be the very key somebody wants for something else
            if event.keystroke.key == "f1" && !typing {
                let sheet = sheet.clone();
                cx.defer(move |cx| {
                    let _ = sheet.update(cx, |desk: &mut Self, cx| desk.open_shortcuts(cx));
                });
            }
        })
        .detach();
        desk.follow_appearance(cx);
        Self::ready_rings_later(cx);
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
            StudioEvent::Captured { work, file, edit } => self.follow_picture(work, file.clone(), *edit, cx),
            StudioEvent::NoTab(browser) => self.ask(Ask::NoTab(browser.clone()), cx),
            StudioEvent::NotStarted(why) => {
                self.from_home = false;
                self.end_taking(cx);
                self.ask(Ask::NotStarted(why.clone()), cx);
            }
            StudioEvent::PreviewsWanted(source, part) => self.open_chooser(*source, part.clone(), cx),
            StudioEvent::RecordingChanged => self.follow_recording(cx),
            StudioEvent::Recorded(path) => {
                self.replace_done(cx);
                self.go_home_quietly(cx);
                if self.end_taking(cx) {
                    self.edit_video(path.clone(), cx);
                } else if self.studio.read(cx).settings().card_after_video {
                    self.open_replay(path.clone(), Made::Recorded, cx);
                    // its card takes the place of this one when it is made
                    if self.studio.read(cx).settings().gif {
                        self.studio.update(cx, |studio, cx| studio.make_gif(path.clone(), cx));
                    }
                } else {
                    self.open_done(path.clone(), cx);
                }
            }
            StudioEvent::RecordedToEdit(folder) => {
                self.replace_done(cx);
                self.go_home_quietly(cx);
                self.end_taking(cx);
                self.open_editor(folder.clone(), cx);
            }
            StudioEvent::ReadyToEdit(folder) => self.open_editor(folder.clone(), cx),
            StudioEvent::ReplaySaved(path) => self.open_replay(path.clone(), Made::Moments, cx),
            StudioEvent::Rescued(path) => self.open_replay(path.clone(), Made::Rescued, cx),
            StudioEvent::Beck(beck) => self.beckon(*beck, cx),
            StudioEvent::SettingsChanged => {
                self.follow_appearance(cx);
                self.ready_rings(cx);
            }
            StudioEvent::OpenRequested => {
                // while a recording runs its bar is what the person looks for, not the window that begins one
                let runs = self.studio.read(cx).session().recorded(Instant::now()).is_some();
                if !(runs && self.raise(Slot::Bar, cx)) {
                    self.open_home(cx);
                }
            }
            StudioEvent::ReplayWanted => self.open_at(At::Moments, None, cx),
            StudioEvent::ExportChanged => self.tell_of_export(cx),
            StudioEvent::CountGivenUp => {
                self.end_taking(cx);
                self.follow_waiting(cx);
                self.go_home(cx);
            }
            StudioEvent::LibraryRequested => self.open_at(At::Library, None, cx),
            StudioEvent::SettingsRequested => self.open_preferences(Page::General, cx),
            StudioEvent::ShortcutsRequested => self.open_shortcuts(cx),
            StudioEvent::FilesHanded(files) => {
                // one video is watched; of several each has its tab, for there is one window to watch in
                if let [file] = files.as_slice() {
                    let video = kind_of_file(file) == Some(Kind::Video);
                    self.open_file(if video { Kind::Video } else { Kind::Picture }, file.clone(), cx);
                } else {
                    let files = files.clone();
                    self.studio.update(cx, |studio, cx| studio.open_all(files, cx));
                }
            }
            StudioEvent::StepsRequested => self.open_steps(cx),
            StudioEvent::EditPictureRequested => self.open_at(At::EditPicture, None, cx),
            StudioEvent::EditVideoRequested => self.open_at(At::EditVideo, None, cx),
            StudioEvent::LossRequested { again } => {
                let recorded = self.studio.read(cx).session().recorded(Instant::now());
                if let Some(length) = recorded {
                    self.ask(Ask::Loss { again: *again, seconds: length.as_secs() }, cx);
                }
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
            StudioEvent::Notice(Notice::Gone(text)) => self.show_gone(text.clone(), cx),
            StudioEvent::StepsChanged
            | StudioEvent::LibraryChanged
            | StudioEvent::Renamed { .. }
            | StudioEvent::CameraChanged
            | StudioEvent::KeyTyped(..)
            | StudioEvent::Dropped(_) => {}
        }
    }

    /// What went well is said in the window in which it was asked for.
    fn show_answer(&mut self, answer: &Answer, cx: &mut Context<'_, Self>) {
        let Some(window) = cx.active_window().filter(|window| self.can_toast(*window)) else {
            self.say(answer.text.clone(), cx);
            return;
        };
        let (words, studio, answer) = (self.studio.read(cx).words(), self.studio.clone(), answer.clone());
        // over the files the upper corner has the filter and the search, which are wanted next
        let home = self.home.as_ref().and_then(WeakEntity::upgrade);
        let low = self.windows.get(&Slot::Home) == Some(&window)
            && home.is_some_and(|home| home.read(cx).stands_at() == At::Library);
        // the window is busy with the press that led here
        cx.defer(move |cx| {
            let _ = cx.update_window(window, |_, window, cx| {
                let toast = Toast::done(answer.text);
                let toast = if low { toast.place(Anchor::BottomCenter) } else { toast };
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

    /// Nothing is broken, so it is no card of its own.
    fn show_gone(&mut self, text: String, cx: &mut Context<'_, Self>) {
        let Some(window) = cx.active_window().filter(|window| self.can_toast(*window)) else {
            self.say(text, cx);
            return;
        };
        cx.defer(move |cx| {
            let _ = cx.update_window(window, |_, window, cx| Toast::failed(text).show(window, cx));
        });
    }

    fn follow_appearance(&mut self, cx: &mut Context<'_, Self>) {
        let shade = match self.studio.read(cx).settings().appearance {
            Appearance::Dark => Shade::Dark,
            Appearance::Light => Shade::Light,
            Appearance::System => match cx.window_appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Shade::Dark,
                WindowAppearance::Light | WindowAppearance::VibrantLight => Shade::Light,
            },
        };
        if let Some(theme) = theme(&self.studio.read(cx).settings().theme).or_else(|| theme("github")) {
            let look = Look::new(theme, shade, &COMFORTABLE);
            Look::set(if self.own_bars { look } else { look.with_system_title_bar() }, cx);
        }
        self.shade = shade;
        // a window may be busy with the press that led here
        let desk = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = desk.update(cx, |desk, cx| {
                for window in desk.windows.values().copied().collect::<Vec<_>>() {
                    desk.shade_bar(window, cx);
                }
            });
        });
    }

    /// The title bar the system draws goes along with the shade of the app.
    fn shade_bar(&self, window: AnyWindowHandle, cx: &mut Context<'_, Self>) {
        let own_windows = self.studio.read(cx).system().own_windows.clone();
        if let Ok(Some(number)) = cx.update_window(window, |_, window, _| number(window)) {
            own_windows.shade_title_bar(number, self.shade == Shade::Dark);
        }
    }

    /// Opens a window with a title bar.
    fn open_titled<V: Titled>(
        &mut self,
        slot: Slot,
        options: WindowOptions,
        cx: &mut Context<'_, Self>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    ) {
        let (desk, in_front) = (cx.weak_entity(), options.focus);
        let kept = self.kept_area(slot, &options, cx);
        let (options, area) = self.here(options, cx);
        let area = kept.or(area);
        self.open(slot, options, cx, move |window, cx| {
            if let Some(area) = area {
                let own_windows = desk.read_with(cx, |desk, cx| desk.studio.read(cx).system().own_windows.clone());
                if let Some((own_windows, number)) = own_windows.ok().zip(number(window)) {
                    own_windows.veil(number, true);
                    let drawn = cx.background_executor().timer(DRAWN);
                    let settle = async move {
                        own_windows.place(number, area);
                        drawn.await;
                        own_windows.veil(number, false);
                    };
                    cx.foreground_executor().spawn(settle).detach();
                }
            }
            let view = build(window, cx);
            tend(&view, window, cx);
            // it is the answer to what the person did, and is seen although they are in another program by now
            let own_windows = desk.read_with(cx, |desk, cx| desk.studio.read(cx).system().own_windows.clone());
            if let Some((own_windows, number)) = own_windows.ok().zip(number(window)).filter(|_| in_front) {
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(DRAWN).await;
                    own_windows.bring_forward(number);
                    // a browser whose page was just closed takes the keyboard for itself
                    let _ = handle.update(cx, |_, window, _| window.activate_window());
                })
                .detach();
            }
            if has_no_bar(window) {
                let _ = desk.update(cx, |desk, cx| {
                    desk.own_bars = true;
                    desk.follow_appearance(cx);
                });
            }
            window
                .observe_window_appearance(move |_, cx| {
                    let desk = desk.clone();
                    // the toolkit gives the bar the shade of the system right after this
                    let later = cx.background_executor().timer(DRAWN);
                    cx.spawn(async move |cx| {
                        later.await;
                        let _ = desk.update(cx, |desk: &mut Self, cx| desk.follow_appearance(cx));
                    })
                    .detach();
                })
                .detach();
            view
        });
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
        let asked = Instant::now();
        // the system puts a window with a frame of its own where it was asked for
        let veils = options.titlebar.is_none();
        if veils {
            self.veiled.insert(slot, Veiled { asked, drawn: false });
            cx.spawn(async move |desk, cx| {
                cx.background_executor().timer(UNVEILED).await;
                let _ = desk.update(cx, |desk, cx| desk.is_late(slot, asked, cx));
            })
            .detach();
        }
        // whatever is opened unseen has to be shown by somebody; here, so that none is forgotten
        let unseen = !options.show && options.focus;
        let place = options.window_bounds.filter(|_| unseen).map(|bounds| bounds.get_bounds().origin);
        let covers = |monitor: &Monitor, origin: Point<Pixels>| {
            stand(monitor, cx).is_some_and(|(id, area)| options.display_id == Some(id) && area.contains(&origin))
        };
        let covered = place.and_then(|origin| system.screen.monitors().into_iter().find(|m| covers(m, origin)));
        let framed = options.titlebar.as_ref().and(options.window_bounds).map(|bounds| bounds.get_bounds().size);
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            // the frame the interface draws itself takes its room from the size that was asked for
            if let Some(content) = framed {
                window.defer(cx, move |window, _| {
                    let size = with_frame(content, window);
                    if size != content {
                        window.resize(size);
                    }
                });
            }
            tell_graphics(window);
            if let Some(number) = number(window).filter(|_| veils) {
                system.own_windows.veil(number, true);
            }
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
                            tell_opened(slot, window, asked, cx);
                            desk.windows.insert(slot, window);
                            desk.shade_bar(window, cx);
                            if matches!(slot, Slot::Ring(_)) {
                                // nobody has called it yet
                                desk.veiled.remove(&slot);
                            } else if veils {
                                desk.unveil_once_drawn(slot, window, covered.map(|monitor| monitor.area), cx);
                            } else {
                                desk.replace_leaving(slot, cx);
                            }
                            if slot == Slot::Frame {
                                desk.open_bar(cx);
                            }
                            // it was asked for while the window was on its way
                            if slot == Slot::Files && !desk.unopened.is_empty() {
                                desk.open_files(cx);
                            }
                        } else {
                            tracing::debug!(?slot, "the window is not wanted any more");
                            desk.veiled.remove(&slot);
                            let _ = cx.update_window(window, |_, window, _| window.remove_window());
                        }
                    }
                    // a card would fail the same way
                    Err(error) => {
                        desk.veiled.remove(&slot);
                        tracing::error!(?slot, "the window did not open: {error:#}");
                    }
                }
            });
        })
        .detach();
    }

    fn is_wanted(&self, slot: Slot, cx: &App) -> bool {
        let studio = self.studio.read(cx);
        match slot {
            Slot::Pick(_) => studio.is_picking(),
            Slot::Frame | Slot::Bar | Slot::App => studio.plan().is_some(),
            Slot::FrameBeside(id) => self.frames_beside(cx).iter().any(|monitor| monitor.id == id),
            Slot::Face => studio.face_place().is_some(),
            Slot::Keys => studio.shows_keys(),
            Slot::Halo => studio.shows_halo(),
            Slot::Live | Slot::LiveBar => studio.draws(),
            Slot::Wait => studio.waiting().is_some(),
            Slot::Edge => self.wants_edge(cx),
            _ => true,
        }
    }

    /// Whether the window was there.
    fn raise(&mut self, slot: Slot, cx: &mut Context<'_, Self>) -> bool {
        let Some(window) = self.windows.get(&slot).copied() else { return false };
        let own_windows = self.studio.read(cx).system().own_windows.clone();
        let raised = cx.update_window(window, |_, window, _| {
            window.activate_window();
            if let Some(number) = number(window) {
                own_windows.bring_forward(number);
            }
        });
        let raised = raised.is_ok();
        if !raised {
            self.windows.remove(&slot);
        }
        raised
    }

    fn close(&mut self, slot: Slot, cx: &mut Context<'_, Self>) {
        if slot == Slot::Home {
            self.remember_place(cx);
        }
        self.veiled.remove(&slot);
        if let Some(window) = self.windows.remove(&slot) {
            tracing::debug!(?slot, "window closed");
            let _ = cx.update_window(window, |_, window, _| window.remove_window());
        }
    }

    fn windowed(size: Size<Pixels>, cx: &App) -> WindowOptions {
        let bounds = Bounds::centered(None, size, cx);
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // the taskbar shows the name over the small picture of the window
            titlebar: Some(TitlebarOptions { title: Some("Arrodes".into()), ..TitlebarOptions::default() }),
            window_decorations: Some(WindowDecorations::Server),
            window_min_size: Some(size),
            app_id: Some(crate::brand::APP_ID.to_owned()),
            ..WindowOptions::default()
        }
    }

    /// A window in which something is worked on: most of the screen, and never smaller than a page.
    fn workshop(cx: &App) -> WindowOptions {
        const PART: f32 = 0.8;
        let options = Self::page(cx);
        let (Some(display), Some(least)) = (cx.primary_display(), options.window_min_size) else { return options };
        let room = display.bounds().size;
        let size = size((room.width * PART).max(least.width), (room.height * PART).max(least.height));
        WindowOptions { window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))), ..options }
    }

    /// A window with a few questions: a dialog with its own space around it.
    fn dialog(cx: &App) -> WindowOptions {
        let look = Look::of(cx);
        let around = look.density.card_padding;
        Self::windowed(size(look.part.dialog_width + around + around, look.part.window_page_height), cx)
    }

    /// The one window with all the places at its side.
    fn home(cx: &App) -> WindowOptions {
        let look = Look::of(cx);
        Self::windowed(size(look.part.window_home_width, look.part.window_home_height), cx)
    }

    fn page(cx: &App) -> WindowOptions {
        let look = Look::of(cx);
        Self::windowed(size(look.part.window_page_width, look.part.window_page_height), cx)
    }

    /// The same window in the middle of the monitor the person works on, and no larger than there is room for: its lower edge has
    /// the button that everything else leads to. Away from the main monitor also the place of its content in desktop pixels: the
    /// interface makes a window too large where things have another size than there.
    fn here(&self, options: WindowOptions, cx: &App) -> (WindowOptions, Option<Area>) {
        // the rest is for the title bar and the frame of the system
        const PART: f32 = 0.94;
        let monitor = self.monitor_here(cx);
        let display = monitor.and_then(|monitor| stand(&monitor, cx)).map(|(id, _)| id);
        let shown = display.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display());
        let (Some(shown), Some(bounds)) = (shown, options.window_bounds) else { return (options, None) };
        let (whole, seen) = (shown.bounds(), shown.visible_bounds());
        let room = seen.size.map(|side| side * PART);
        let bounds = Bounds::centered(display, bounds.get_bounds().size.min(&room), cx);
        let area = monitor.filter(|monitor| !monitor.primary).map(|monitor| {
            // the title bar comes on top of it
            let lower = (seen.size.height - room.height) / 4.0;
            let from = bounds.origin - whole.origin + gpui_kit::point(Pixels::ZERO, lower);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place on a monitor")]
            let pixels = |length: Pixels| (length.as_f32() * monitor.scale).round().max(0.0) as u32;
            Area {
                left: monitor.area.left.saturating_add_unsigned(pixels(from.x)),
                top: monitor.area.top.saturating_add_unsigned(pixels(from.y)),
                width: pixels(bounds.size.width),
                height: pixels(bounds.size.height),
            }
        });
        let options = WindowOptions {
            display_id: display,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: options.window_min_size.map(|least| least.min(&room)),
            ..options
        };
        (options, area)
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
        let (id, Bounds { origin, .. }) = stand(monitor, cx)?;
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
        if !self.raise(Slot::Home, cx) {
            self.open_at(self.place, None, cx);
        }
    }

    /// The main window at one of its places, and at a page of the settings.
    fn open_at(&mut self, place: At, page: Option<Page>, cx: &mut Context<'_, Self>) {
        self.open_main(place, page, true, cx);
    }

    /// Without the keyboard when `focus` is off: the person goes on in the program that has it.
    fn open_main(&mut self, place: At, page: Option<Page>, focus: bool, cx: &mut Context<'_, Self>) {
        let show = move |screen: &mut HomeScreen, cx: &mut Context<'_, HomeScreen>| match page {
            Some(page) => screen.settings(page, cx),
            None => screen.go(place, cx),
        };
        if let Some(screen) = self.home.as_ref().and_then(WeakEntity::upgrade) {
            screen.update(cx, show);
        }
        let (studio, thumbs, desk) = (self.studio.clone(), self.thumbs.clone(), cx.weak_entity());
        self.open_titled(Slot::Home, WindowOptions { focus, ..Self::home(cx) }, cx, move |window, cx| {
            let screen = cx.new(|cx| HomeScreen::new(studio, thumbs, place, window, cx));
            screen.update(cx, show);
            let _ = desk.update(cx, |desk, _| desk.home = Some(screen.downgrade()));
            cx.subscribe(&screen, move |_, event: &HomeEvent, cx| {
                let _ = desk.update(cx, |desk, cx| match event {
                    HomeEvent::Begin(purpose) => desk.begin_from_home(*purpose, cx),
                    HomeEvent::Choose(source) => desk.open_chooser(*source, None, cx),
                    HomeEvent::Camera => desk.open_camera(cx),
                    HomeEvent::Lesson => desk.teach_ring(cx),
                    HomeEvent::Shortcuts => desk.open_shortcuts(cx),
                    HomeEvent::Steps => {
                        desk.open_steps(cx);
                        desk.studio.update(cx, |studio, cx| {
                            if !studio.records_steps() {
                                studio.record_steps(cx);
                            }
                        });
                    }
                    HomeEvent::ShowSteps => desk.open_steps(cx),
                    HomeEvent::Open(kind, path) => desk.open_file(*kind, path.clone(), cx),
                    HomeEvent::Together(paths) => desk.merge_files(paths.clone(), cx),
                    HomeEvent::Pasted(picture) => {
                        desk.open_drawing(Work::of_picture((**picture).clone()), false, cx);
                    }
                    HomeEvent::NewSheet => desk.open_drawing(Work::sheet(), true, cx),
                    HomeEvent::EditVideo(path) => desk.edit_video(path.clone(), cx),
                    HomeEvent::Closed => desk.tell_of_tray(cx),
                });
            })
            .detach();
            screen
        });
    }

    fn open_preferences(&mut self, page: Page, cx: &mut Context<'_, Self>) {
        self.open_at(At::Settings, Some(page), cx);
    }

    fn open_shortcuts(&mut self, cx: &mut Context<'_, Self>) {
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open_titled(Slot::Shortcuts, Self::page(cx), cx, move |window, cx| {
            let screen = cx.new(|cx| ShortcutsScreen::new(studio, window, cx));
            cx.subscribe(&screen, move |_, event: &ShortcutsEvent, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    desk.close(Slot::Shortcuts, cx);
                    if matches!(event, ShortcutsEvent::Change) {
                        desk.open_preferences(Page::Hotkeys, cx);
                    }
                });
            })
            .detach();
            screen
        });
    }

    /// The window a person sees when they open the app: at the very first time, what has to be looked at once.
    pub fn open_first(&mut self, cx: &mut Context<'_, Self>) {
        if self.studio.read(cx).settings().welcomed {
            self.open_home(cx);
            return;
        }
        let options = Self::dialog(cx);
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open_titled(Slot::Welcome, options, cx, move |_, cx| {
            let screen = cx.new(|cx| WelcomeScreen::new(studio, cx));
            cx.subscribe(&screen, move |_, _: &Welcomed, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    desk.studio.update(cx, |studio, cx| studio.change_settings(|s| s.welcomed = true, cx));
                    desk.close(Slot::Welcome, cx);
                    desk.open_home(cx);
                });
            })
            .detach();
            screen
        });
    }

    /// The app was started to open files, and not to begin something.
    pub fn open_handed(&mut self, cx: &mut Context<'_, Self>) {
        self.studio.update(cx, Studio::take_handed);
    }

    /// The marks for a picture, the strip for a video, the folder for steps.
    fn open_file(&mut self, kind: Kind, path: PathBuf, cx: &mut Context<'_, Self>) {
        match kind {
            Kind::Picture => self.studio.update(cx, |studio, cx| studio.open_picture(path, cx)),
            Kind::Video => self.open_done(path, cx),
            Kind::Project => self.open_editor(path, cx),
            Kind::Steps => self.studio.update(cx, |studio, cx| studio.show(&path, cx)),
        }
    }

    fn open_steps(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.clone();
        self.open_titled(Slot::Steps, Self::page(cx), cx, move |window, cx| {
            cx.new(|cx| StepsScreen::new(studio, window, cx))
        });
    }

    fn follow_picture(&mut self, work: &Work, file: Option<PathBuf>, edit: bool, cx: &mut Context<'_, Self>) {
        // with the tools something is still done with it, and the main window waits for that
        if !edit {
            self.go_home_quietly(cx);
        }
        let wanted = self.adding.take().and_then(|number| self.drawing(number, cx));
        if let Some((number, drawing)) = wanted {
            let picture = render(work, &*self.studio.read(cx).system().writer);
            self.end_taking(cx);
            drawing.update(cx, |drawing, cx| drawing.receive(picture, cx));
            if let Some(files) = self.files.as_ref().and_then(WeakEntity::upgrade) {
                files.update(cx, |files, cx| files.show_picture(number, cx));
            }
            self.let_go(cx);
        } else if self.end_taking(cx) {
            // it was wanted from there, however pictures are usually gone on with
            let unsaved = file.is_none();
            self.open_file_tab(work.clone(), file, false, unsaved, cx);
        } else if edit && work.is_taken() {
            self.open_edit(work.clone(), cx);
        } else if edit {
            let unsaved = file.is_none();
            self.open_file_tab(work.clone(), file, false, unsaved, cx);
        } else if let Some(file) = file {
            self.open_card(work.clone(), file, cx);
        } else {
            self.let_go(cx);
        }
    }

    fn drawing(&self, number: u64, cx: &App) -> Option<(u64, Entity<DrawScreen>)> {
        self.files.as_ref()?.upgrade()?.read(cx).picture(number).map(|drawing| (number, drawing))
    }

    /// The next picture is wanted while the last one is still open. What was drawn on it is not lost by that; one that nobody touched
    /// was only a try.
    fn put_edit_aside(&mut self, cx: &mut Context<'_, Self>) {
        let screen = self.edit.take().and_then(|screen| screen.upgrade());
        if let Some(screen) = screen.filter(|_| self.windows.contains_key(&Slot::Edit)) {
            let work = screen.read(cx).drawn();
            if work.hand.sheet.can_undo() {
                self.studio.update(cx, |studio, cx| studio.put_aside(&work, cx));
            }
        }
        self.close(Slot::Edit, cx);
    }

    /// The tools right over the place where the picture was taken.
    fn open_edit(&mut self, work: Work, cx: &mut Context<'_, Self>) {
        self.put_edit_aside(cx);
        let monitor = self.monitor_of(&work, cx).or_else(|| self.monitor_here(cx));
        let Some((monitor, options)) = self.on_monitor(monitor, overlay, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Edit, options, cx, move |window, cx| {
            let screen = cx.new(|cx| DrawScreen::new(studio, work, Place::There(monitor), false, window, cx));
            let _ = desk.update(cx, |desk, _| desk.edit = Some(screen.downgrade()));
            cx.subscribe(&screen, move |_, event: &DrawEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_drawing(None, event, cx));
            })
            .detach();
            screen
        });
    }

    /// A drawing in a window of its own. `join`: the panel for several pictures is open.
    fn open_drawing(&mut self, work: Work, join: bool, cx: &mut Context<'_, Self>) {
        self.open_drawing_of(work, None, join, cx);
    }

    /// The same for one that was read from a file, which it can be saved to again.
    fn open_drawing_of(&mut self, work: Work, file: Option<PathBuf>, join: bool, cx: &mut Context<'_, Self>) {
        self.open_file_tab(work, file, join, false, cx);
    }

    fn open_file_tab(
        &mut self,
        work: Work,
        file: Option<PathBuf>,
        join: bool,
        unsaved: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.count += 1;
        let work = Box::new(work);
        self.unopened.push(NewFile::Picture { number: self.count, work, file, join, unsaved });
        self.open_files(cx);
    }

    /// The files that are open, by the names a test has for them.
    #[cfg(test)]
    fn tabs(&self, cx: &App) -> Vec<Slot> {
        let files =
            self.files.as_ref().and_then(WeakEntity::upgrade).filter(|_| self.windows.contains_key(&Slot::Files));
        let named = |number: Option<u64>| number.map_or(Slot::Editor, Slot::Drawing);
        files.map_or_default(|files| files.read(cx).numbers().into_iter().map(named).collect())
    }

    #[cfg(test)]
    fn window_of(slot: Slot) -> Slot {
        if matches!(slot, Slot::Drawing(_) | Slot::Editor) {
            Slot::Files
        } else {
            slot
        }
    }

    /// Opens what waits for it in the one window for all files.
    fn open_files(&mut self, cx: &mut Context<'_, Self>) {
        let there = self.files.as_ref().and_then(WeakEntity::upgrade);
        if let Some((window, files)) = self.windows.get(&Slot::Files).copied().zip(there) {
            let desk = cx.weak_entity();
            // the window may be the one that asks for it, and is busy until that is done
            cx.defer(move |cx| {
                let new = desk.update(cx, |desk: &mut Self, _| std::mem::take(&mut desk.unopened)).unwrap_or_default();
                let _ = cx.update_window(window, |_, window, cx| {
                    files.update(cx, |files, cx| new.into_iter().for_each(|new| files.add(new, window, cx)));
                });
                let _ = desk.update(cx, |desk: &mut Self, cx| {
                    desk.raise(Slot::Files, cx);
                    desk.let_go(cx);
                });
            });
            return;
        }
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        // it goes on with less room than a page has: what finds no place there is folded away
        let least = Look::of(cx).part;
        let least = size(least.window_page_width * 0.8, least.window_page_height);
        let options = WindowOptions { window_min_size: Some(least), ..Self::workshop(cx) };
        self.open_titled(Slot::Files, options, cx, move |window, cx| {
            let screen = cx.new(|cx| FilesScreen::new(studio, window, cx));
            let own = screen.downgrade();
            let new = desk.update(cx, |desk: &mut Self, _| {
                desk.files = Some(own);
                std::mem::take(&mut desk.unopened)
            });
            screen.update(cx, |files, cx| {
                new.unwrap_or_default().into_iter().for_each(|new| files.add(new, window, cx));
            });
            cx.subscribe(&screen, move |_, event: &FilesEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_files(event, cx));
            })
            .detach();
            screen
        });
    }

    fn follow_files(&mut self, event: &FilesEvent, cx: &mut Context<'_, Self>) {
        match event {
            FilesEvent::Begin(purpose, source) => {
                let purpose = *purpose;
                if let Some(source) = *source {
                    self.studio.update(cx, |studio, cx| studio.set_source(purpose, source, cx));
                }
                self.once_files_are_away(cx, move |desk, cx| {
                    if purpose == Purpose::Video {
                        if desk.windows.contains_key(&Slot::Home) {
                            desk.put_home_away(cx);
                        }
                        desk.start(Start::Begin(purpose), false, cx);
                    } else {
                        desk.studio.update(cx, |studio, cx| studio.begin(purpose, cx));
                    }
                });
            }
            FilesEvent::Draw(number, event) => self.follow_drawing(Some(*number), event, cx),
            FilesEvent::NewSheet => self.open_drawing(Work::sheet(), true, cx),
            FilesEvent::Pasted(picture) => {
                self.open_file_tab(Work::of_picture((**picture).clone()), None, false, true, cx);
            }
            FilesEvent::Together(picture) => {
                let mut work = Work::sheet();
                work.add_picture((**picture).clone());
                self.open_file_tab(work, None, true, true, cx);
            }
            FilesEvent::Open(path) => {
                let ending = path.extension().map(|ending| ending.to_string_lossy().to_ascii_lowercase());
                if path.is_dir() || ending.is_some_and(|ending| VIDEOS.contains(&&*ending)) {
                    self.edit_video(path.clone(), cx);
                } else {
                    self.studio.update(cx, |studio, cx| studio.open_picture(path.clone(), cx));
                }
            }
            FilesEvent::Watch(path) => self.open_done(path.clone(), cx),
            FilesEvent::Closed => {
                self.close(Slot::Files, cx);
                self.go_home(cx);
            }
        }
    }

    /// The files are not seen while something is taken for them. The window stays as it is: nothing in it is closed. What is taken
    /// begins after that, or the window would be in the picture.
    fn once_files_are_away(
        &mut self,
        cx: &mut Context<'_, Self>,
        begin: impl FnOnce(&mut Self, &mut Context<'_, Self>) + 'static,
    ) {
        self.taking = true;
        self.veil(Slot::Files, true, cx);
        let desk = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = desk.update(cx, begin);
        });
    }

    /// Whether something was taken for them. They are seen again.
    fn end_taking(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let taking = std::mem::take(&mut self.taking);
        if taking {
            self.veil(Slot::Files, false, cx);
            self.raise(Slot::Files, cx);
        }
        if std::mem::take(&mut self.another) {
            self.veil(Slot::Done, false, cx);
            self.raise(Slot::Done, cx);
        }
        taking
    }

    /// The new video is there, and its window or its card takes the place of the one before.
    fn replace_done(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.another) {
            self.close(Slot::Done, cx);
        }
    }

    fn veil(&self, slot: Slot, veiled: bool, cx: &mut Context<'_, Self>) {
        let own_windows = self.studio.read(cx).system().own_windows.clone();
        let Some(window) = self.windows.get(&slot).copied() else { return };
        let desk = cx.weak_entity();
        // the press that led here may come from this very window
        cx.defer(move |cx| {
            // it may be over by now
            if veiled && !desk.read_with(cx, |desk, _| desk.taking || desk.another).unwrap_or_default() {
                return;
            }
            if let Ok(Some(number)) = cx.update_window(window, |_, window, _| number(window)) {
                own_windows.veil(number, veiled);
            }
        });
    }

    /// A video that is done while nobody has it open is told of.
    fn tell_of_export(&mut self, cx: &mut Context<'_, Self>) {
        let Some((of, path)) = self.studio.read(cx).exported() else { return };
        let files = self.files.as_ref().and_then(WeakEntity::upgrade);
        let open = files.is_some_and(|files| files.read(cx).shows_video(&of, cx));
        // the window of another video tells nothing of this one
        let seen = self.windows.contains_key(&Slot::Done) && self.done.as_ref() == Some(&of);
        if !open && !seen {
            self.studio.update(cx, Studio::forget_export);
            self.open_replay(path, Made::Recorded, cx);
        }
    }

    fn merge_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        let files = self.studio.read(cx).system().files.clone();
        let reading = cx
            .background_executor()
            .spawn(async move { paths.iter().filter_map(|path| files.load_picture(path).ok()).collect::<Vec<_>>() });
        cx.spawn(async move |desk, cx| {
            let pictures = reading.await;
            let _ = desk.update(cx, |desk, cx| {
                let mut work = Work::sheet();
                for picture in pictures {
                    work.add_picture(picture);
                }
                desk.open_drawing(work, true, cx);
            });
        })
        .detach();
    }

    /// `number`: which of the open pictures it is about; none for the one that was just taken.
    fn follow_drawing(&mut self, number: Option<u64>, event: &DrawEvent, cx: &mut Context<'_, Self>) {
        let slot = Slot::Edit;
        match event {
            DrawEvent::Copy(work) => {
                self.close(slot, cx);
                self.go_home_quietly(cx);
                self.studio.update(cx, |studio, cx| studio.copy_work(work, cx));
            }
            DrawEvent::Save(work) => {
                self.close(slot, cx);
                self.go_home_quietly(cx);
                self.studio.update(cx, |studio, cx| {
                    studio.save_work(work, cx);
                });
            }
            DrawEvent::OpenWindow(work) => {
                self.close(slot, cx);
                self.go_home_quietly(cx);
                // it is in no file yet, and closing it has to ask
                self.open_file_tab(work.clone(), None, false, true, cx);
            }
            DrawEvent::Pin(work) => {
                if number.is_none() {
                    self.close(slot, cx);
                    self.go_home_quietly(cx);
                }
                self.pin(work, cx);
            }
            DrawEvent::TakeOne => {
                self.adding = number;
                self.once_files_are_away(cx, |desk, cx| {
                    desk.studio.update(cx, |studio, cx| studio.begin(Purpose::Picture, cx));
                });
            }
            DrawEvent::Open(_) => {}
            DrawEvent::Again => {
                self.edit = None;
                self.close(slot, cx);
                self.studio.update(cx, Studio::take_again);
            }
            DrawEvent::Close => {
                self.close(slot, cx);
                self.go_home(cx);
            }
        }
    }

    fn pin(&mut self, work: &Work, cx: &mut Context<'_, Self>) {
        self.count += 1;
        let (slot, from) = (Slot::Pinned(self.count), taken_from(work));
        let picture = render(work, &*self.studio.read(cx).system().writer);
        let monitor = self.monitor_of(work, cx).or_else(|| self.monitor_here(cx));
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else { return };
        let (studio, desk, work) = (self.studio.clone(), cx.weak_entity(), work.clone());
        self.open(slot, options, cx, move |_, cx| {
            let screen = cx.new(|cx| PinScreen::new(studio, work, &picture, from, monitor, cx));
            cx.subscribe(&screen, move |_, event: &PinEvent, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    desk.close(slot, cx);
                    if let PinEvent::Draw(work) = event {
                        desk.open_file_tab((**work).clone(), None, false, true, cx);
                    }
                });
            })
            .detach();
            screen
        });
    }

    /// Whether a window is one with a title, in which something can be said for a moment.
    fn can_toast(&self, window: AnyWindowHandle) -> bool {
        self.windows.iter().any(|(slot, other)| {
            *other == window && matches!(slot, Slot::Home | Slot::Steps | Slot::Done | Slot::Files | Slot::Camera)
        })
    }

    /// Says one line in the corner of the screen.
    fn say(&mut self, text: String, cx: &mut Context<'_, Self>) {
        if let Some(screen) = self.say.as_ref().and_then(WeakEntity::upgrade) {
            screen.update(cx, |screen, cx| screen.say(text, cx));
            return;
        }
        let monitor = self.monitor_here(cx);
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Say, options, cx, move |window, cx| {
            let screen = cx.new(|cx| SayScreen::new(&studio, text, monitor, window, cx));
            let _ = desk.update(cx, |desk, _| desk.say = Some(screen.downgrade()));
            cx.subscribe(&screen, move |_, _: &Said, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    desk.say = None;
                    desk.close(Slot::Say, cx);
                });
            })
            .detach();
            screen
        });
    }

    fn open_done(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        if is_gif(&path) {
            self.studio.update(cx, |studio, cx| studio.show(&path, cx));
            return;
        }
        self.close(Slot::Done, cx);
        self.done = Some(path.clone());
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open_titled(Slot::Done, Self::page(cx), cx, move |window, cx| {
            let screen = cx.new(|cx| DoneScreen::new(studio, path, window, cx));
            cx.subscribe(&screen, move |_, event: &DoneEvent, cx| {
                let _ = desk.update(cx, |desk, cx| match event {
                    DoneEvent::RecordAnother => {
                        // it is there again when nothing comes of the new one
                        desk.another = true;
                        desk.veil(Slot::Done, true, cx);
                        desk.studio.update(cx, |studio, cx| studio.begin(Purpose::Video, cx));
                    }
                    DoneEvent::Edit(path) => {
                        desk.close(Slot::Done, cx);
                        desk.edit_video(path.clone(), cx);
                    }
                    DoneEvent::Watch(path) => desk.open_done(path.clone(), cx),
                });
            })
            .detach();
            screen
        });
    }

    fn open_picking(&mut self, picking: &Picking, cx: &mut Context<'_, Self>) {
        self.close(Slot::Card, cx);
        self.put_edit_aside(cx);
        let state = pick::state(&self.studio, picking.clone(), cx);
        for monitor in picking.monitors.clone() {
            tracing::debug!(?monitor, "something is picked on this monitor");
            let Some(options) = overlay(&monitor, cx) else {
                tracing::warn!(?monitor, "the interface does not know this monitor: nothing is picked on it");
                continue;
            };
            let state = state.clone();
            self.open(Slot::Pick(monitor.id), options, cx, move |window, cx| {
                cx.new(|cx| PickScreen::new(state, monitor, window, cx))
            });
        }
    }

    fn unveil_once_drawn(
        &mut self,
        slot: Slot,
        window: AnyWindowHandle,
        cover: Option<Area>,
        cx: &mut Context<'_, Self>,
    ) {
        // the others did not wait for it
        if !self.veiled.contains_key(&slot) {
            self.lift_veil(window, cx);
            return;
        }
        let desk = cx.weak_entity();
        let _ = cx.update_window(window, |_, window, _| {
            Settling::new(cover).wait(window, move |cx| {
                let _ = desk.update(cx, |desk, cx| desk.is_drawn(slot, cx));
            });
        });
    }

    fn is_drawn(&mut self, slot: Slot, cx: &mut Context<'_, Self>) {
        let Some(veiled) = self.veiled.get_mut(&slot) else { return };
        veiled.drawn = true;
        let waits = |(other, veiled): (&Slot, &Veiled)| matches!(other, Slot::Pick(_)) && !veiled.drawn;
        if matches!(slot, Slot::Pick(_)) && self.veiled.iter().any(waits) {
            return;
        }
        // this comes from inside of a frame, and the window that is drawn cannot be reached before that is over
        let desk = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = desk.update(cx, |desk, cx| desk.unveil(slot, cx));
        });
    }

    /// `asked` tells the window that was waited for from a later one in the same slot.
    fn is_late(&mut self, slot: Slot, asked: Instant, cx: &mut Context<'_, Self>) {
        if self.veiled.get(&slot).is_some_and(|veiled| veiled.asked == asked) {
            self.unveil(slot, cx);
        }
    }

    /// The window is seen, a picking screen together with all others, and what it stands in for goes.
    fn unveil(&mut self, slot: Slot, cx: &mut Context<'_, Self>) {
        let picks = matches!(slot, Slot::Pick(_));
        let together = |other: &Slot| *other == slot || picks && matches!(other, Slot::Pick(_));
        let slots: Vec<Slot> = self.veiled.keys().copied().filter(together).collect();
        for slot in slots {
            let Some(Veiled { asked, drawn }) = self.veiled.remove(&slot) else { continue };
            let after = asked.elapsed();
            if drawn {
                tracing::debug!(?slot, ?after, "window seen");
            } else {
                tracing::warn!(?slot, ?after, "window seen before it was drawn in its place: it may jump");
            }
            if let Some(window) = self.windows.get(&slot).copied() {
                self.lift_veil(window, cx);
            }
        }
        if !picks {
            self.replace_leaving(slot, cx);
        } else if self.studio.read(cx).is_picking() {
            self.let_go(cx);
        }
    }

    fn lift_veil(&self, window: AnyWindowHandle, cx: &mut Context<'_, Self>) {
        let own_windows = self.studio.read(cx).system().own_windows.clone();
        if let Ok(Some(number)) = cx.update_window(window, |_, window, _| number(window)) {
            own_windows.veil(number, false);
        }
    }

    fn begin_from_home(&mut self, purpose: Purpose, cx: &mut Context<'_, Self>) {
        if purpose == Purpose::Video {
            self.put_home_away(cx);
            self.start(Start::Begin(purpose), false, cx);
        } else {
            // it stays where it is when no picture shows it: nobody has closed it
            if !self.studio.read(cx).system().own_windows.stays_out_of_pictures() {
                self.put_home_away(cx);
            }
            self.studio.update(cx, |studio, cx| studio.begin(purpose, cx));
        }
        if self.studio.read(cx).is_picking() {
            return;
        }
        // whatever comes instead of a picking screen takes its place, and nothing may come at all
        cx.spawn(async move |desk, cx| {
            cx.background_executor().timer(UNVEILED).await;
            let _ = desk.update(cx, |desk, cx| {
                if !desk.studio.read(cx).is_picking() {
                    desk.let_go(cx);
                }
            });
        })
        .detach();
    }

    /// The main window makes room for what begins, and comes back after it. Where no picture shows it, it goes only once something
    /// else is seen, so that the bare desktop does not flash up between.
    fn put_home_away(&mut self, cx: &mut Context<'_, Self>) {
        self.from_home = true;
        if !self.studio.read(cx).system().own_windows.stays_out_of_pictures() {
            self.close(Slot::Home, cx);
            return;
        }
        self.remember_place(cx);
        self.leaving.extend(self.windows.remove(&Slot::Home));
    }

    /// Where the main window was left, if a monitor still shows it there and it has room for its content.
    fn kept_area(&self, slot: Slot, options: &WindowOptions, cx: &App) -> Option<Area> {
        let studio = self.studio.read(cx);
        let area: Area = studio.settings().home_at.filter(|_| slot == Slot::Home)?.into();
        // its upper edge has the title bar above it, by which it is moved
        let edge = Area { height: 1, ..area };
        let monitor = studio.system().screen.monitors().into_iter().find(|monitor| {
            edge.within(monitor.area).is_some_and(|seen| seen.width > area.width / 2) && area.top > monitor.area.top
        })?;
        let least = options.window_min_size?;
        let fits = |has: u32, least: Pixels| has + 2 >= super::place::physical(&monitor, least).unsigned_abs();
        (fits(area.width, least.width) && fits(area.height, least.height)).then_some(area)
    }

    fn remember_place(&mut self, cx: &mut Context<'_, Self>) {
        let own_windows = self.studio.read(cx).system().own_windows.clone();
        let home = self.windows.get(&Slot::Home).copied();
        let number = home.and_then(|window| cx.update_window(window, |_, window, _| number(window)).ok().flatten());
        if let Some(area) = number.and_then(|number| own_windows.content(number)) {
            self.studio.update(cx, |studio, cx| studio.keep_home(area, cx));
        }
        if let Some(screen) = self.home.as_ref().and_then(WeakEntity::upgrade) {
            self.place = screen.read(cx).stands_at();
        }
    }

    /// Asks first when something would be cut off by it.
    fn quit(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        if studio.session().recorded(Instant::now()).is_some() {
            self.ask(Ask::Recording, cx);
        } else if studio.is_exporting() {
            self.ask(Ask::Exporting, cx);
        } else {
            self.quit_now(cx);
        }
    }

    fn ask(&mut self, ask: Ask, cx: &mut Context<'_, Self>) {
        self.close(Slot::Ask, cx);
        let monitor = self.monitor_here(cx);
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else {
            // nobody can be asked, and then it goes on
            self.follow_answer(ask, true, cx);
            return;
        };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Ask, WindowOptions { focus: true, ..options }, cx, move |window, cx| {
            let screen = cx.new(|cx| AskScreen::new(studio, monitor, ask.clone(), window, cx));
            cx.subscribe(&screen, move |_, Answered(goes_on): &Answered, cx| {
                let (ask, goes_on) = (ask.clone(), *goes_on);
                let _ = desk.update(cx, |desk: &mut Self, cx| {
                    desk.close(Slot::Ask, cx);
                    desk.follow_answer(ask, goes_on, cx);
                });
            })
            .detach();
            screen
        });
    }

    fn follow_answer(&mut self, ask: Ask, goes_on: bool, cx: &mut Context<'_, Self>) {
        if !goes_on {
            self.end_taking(cx);
        }
        match (ask, goes_on) {
            (Ask::Recording | Ask::Exporting, true) => self.quit_now(cx),
            (Ask::Recording | Ask::Exporting | Ask::Loss { .. }, false) => {}
            (Ask::Loss { again: true, .. }, true) => self.studio.update(cx, Studio::start_again),
            (Ask::Loss { again: false, .. }, true) => self.studio.update(cx, Studio::throw_recording_away),
            (Ask::NoMicrophone(start), true) => self.start(start, true, cx),
            (Ask::LittleRoom(start, ..), true) => self.start_now(start, cx),
            (Ask::LittleRoom(..), false) => self.open_preferences(Page::Files, cx),
            (Ask::AppGone(_), true) => self.open_chooser(Source::Window, None, cx),
            (Ask::NoTab(browser), true) => self.start_now(Start::Record(Choice::Tab(browser)), cx),
            (Ask::NotStarted(_), true) => match self.last.clone() {
                Some(start) => self.start_now(start, cx),
                None => self.open_home(cx),
            },
            (Ask::NotStarted(why), false) => {
                self.studio.update(cx, |studio, cx| studio.copy_text(&why, cx));
                self.open_home(cx);
            }
            (Ask::NoMicrophone(_) | Ask::AppGone(_) | Ask::NoTab(_), false) => self.open_home(cx),
        }
    }

    /// Begins a recording, after asking about what it would miss. `heard`: about the microphone it was asked already.
    fn start(&mut self, start: Start, heard: bool, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        if let Start::Record(Choice::App { program, .. }) = &start {
            if !studio.system().screen.programs().iter().any(|now| now.window == program.window) {
                self.ask(Ask::AppGone(program.title.clone()), cx);
                return;
            }
        }
        if !heard && studio.is_mute() && studio.settings().asks_voice {
            self.ask(Ask::NoMicrophone(start), cx);
        } else if let Some((free, minutes)) = studio.little_room() {
            self.ask(Ask::LittleRoom(start, gigabytes(free), minutes), cx);
        } else {
            self.start_now(start, cx);
        }
    }

    fn start_now(&mut self, start: Start, cx: &mut Context<'_, Self>) {
        self.last = Some(start.clone());
        // the files come back by themselves
        self.from_home |= !self.taking;
        self.studio.update(cx, |studio, cx| match start {
            Start::Begin(purpose) => studio.begin(purpose, cx),
            Start::Record(choice) => studio.record(choice, cx),
        });
    }

    /// A recording is finished and saved first.
    fn quit_now(&mut self, cx: &mut Context<'_, Self>) {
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
        if self.studio.read(cx).settings().close_quits {
            self.quit(cx);
            return;
        }
        self.teach_once(cx);
        let studio = self.studio.read(cx);
        if studio.settings().knows_tray {
            return;
        }
        let (words, keys) = (studio.words(), hotkey_text(studio.settings().hotkeys.get(Deed::Open)));
        self.open_notice((words.still_running().to_owned(), words.how_to_quit(&keys)), cx);
        self.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.knows_tray = true, cx));
    }

    /// What the main window was put away for is over. Something else is looked at now, or the person goes on in another program, so it
    /// comes back without the keyboard.
    fn go_home_quietly(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.from_home) && !self.quitting && !self.windows.contains_key(&Slot::Home) {
            self.open_main(self.place, None, false, cx);
        }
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
            self.end_taking(cx);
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
        if self.windows.contains_key(&Slot::Home) {
            // the time is there to put something in its place, and the main window would lie over it
            self.put_home_away(cx);
        }
        let studio = self.studio.clone();
        self.open(Slot::Wait, options, cx, move |window, cx| {
            cx.new(|cx| WaitScreen::new(studio, &monitor, window, cx))
        });
    }

    /// The monitor on which most of a shot was taken.
    fn monitor_of(&self, work: &Work, cx: &App) -> Option<Monitor> {
        most_of(taken_from(work)?, &self.studio.read(cx).system().screen.monitors())
    }

    /// Everything heavy is done before anything moves, and away from the interface: else the first pictures of the movement are
    /// missing, and it jumps.
    fn open_card(&mut self, work: Work, file: PathBuf, cx: &mut Context<'_, Self>) {
        self.close(Slot::Card, cx);
        let writer = self.studio.read(cx).system().writer.clone();
        let making = cx.background_executor().spawn(async move {
            let pictures = CardPictures::of(&work, &*writer);
            (work, pictures)
        });
        cx.spawn(async move |desk, cx| {
            let (work, pictures) = making.await;
            let _ = desk.update(cx, |desk, cx| desk.show_card(work, pictures, file, cx));
        })
        .detach();
    }

    fn show_card(&mut self, work: Work, pictures: CardPictures, file: PathBuf, cx: &mut Context<'_, Self>) {
        // the person may have gone on already
        if self.studio.read(cx).is_picking() {
            self.let_go(cx);
            return;
        }
        self.close(Slot::Card, cx);
        let flies = self.open_fly(&work, pictures.whole.clone(), cx);
        let monitor = self.monitor_of(&work, cx).or_else(|| self.monitor_here(cx));
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else {
            self.let_go(cx);
            return;
        };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Card, options, cx, move |window, cx| {
            let screen = cx.new(|cx| PictureCard::new(studio, work, pictures, file, flies, monitor, window, cx));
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
    fn open_fly(&mut self, work: &Work, picture: Arc<RenderImage>, cx: &mut Context<'_, Self>) -> bool {
        self.close(Slot::Fly, cx);
        self.fly = None;
        let Some(from) = taken_from(work) else { return false };
        let taken = work.is_taken() && !cx.reduce_motion();
        let Some(monitor) = self.monitor_of(work, cx).filter(|_| taken) else { return false };
        let Some(options) = overlay(&monitor, cx) else { return false };
        let system = self.studio.read(cx).system().clone();
        let fly = cx.new(|cx| FlyScreen::new(picture, from, &monitor, cx));
        cx.subscribe(&fly, |desk: &mut Self, _, _: &Landed, cx| desk.land(cx)).detach();
        self.fly = Some(fly.clone());
        let options = WindowOptions { focus: false, ..options };
        self.open(Slot::Fly, options, cx, move |window, cx| {
            FlyScreen::show(&monitor, &system, window, cx);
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

    fn open_replay(&mut self, saved: PathBuf, made: Made, cx: &mut Context<'_, Self>) {
        // the card of an earlier video would tell of the wrong one
        self.close(Slot::Replay, cx);
        let monitor = self.monitor_here(cx);
        let Some((monitor, options)) = self.on_monitor(monitor, Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Replay, options, cx, move |window, cx| {
            let screen = cx.new(|cx| ReplayCard::new(studio, monitor, window, cx));
            screen.update(cx, |screen, cx| screen.show(saved, made, cx));
            cx.subscribe(&screen, move |_, event: &CardEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_card(Slot::Replay, event, cx));
            })
            .detach();
            screen
        });
    }

    /// Says it in the card that is there, or in a new one. Two faults at once are both told.
    fn open_notice(&mut self, (title, text): (String, String), cx: &mut Context<'_, Self>) {
        tracing::info!("told: {text}");
        let there = self.windows.contains_key(&Slot::Notice) || self.opening.contains(&Slot::Notice);
        self.told.update(cx, |told, cx| {
            if !there || told.title != title {
                *told = Told { title, lines: Vec::new(), folder: false, keys: false };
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
            CardEvent::Annotate(work, file) => self.open_drawing_of(work.clone(), Some(file.clone()), false, cx),
            CardEvent::Watch(path) => self.open_done(path.clone(), cx),
            CardEvent::Edit(path) => self.edit_video(path.clone(), cx),
            CardEvent::ChooseFolder => self.choose_folder(cx),
            CardEvent::OtherKeys => self.open_preferences(Page::Ring, cx),
            CardEvent::Closed | CardEvent::Stands(_) => {}
        }
    }

    /// What stands on the screen as long as there is something to record.
    fn follow_recording(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let studio_picks = studio.is_picking() || studio.waiting().is_some();
        let Some(plan) = studio.plan().cloned() else {
            for slot in
                [Slot::Frame, Slot::Bar, Slot::Face, Slot::Keys, Slot::Halo, Slot::App, Slot::Live, Slot::LiveBar]
            {
                self.close(slot, cx);
            }
            (self.framed, self.keys_on) = (None, None);
            self.follow_frames(cx);
            if self.quitting {
                cx.quit();
            } else if !studio_picks {
                self.end_taking(cx);
                self.go_home(cx);
            }
            return;
        };
        let recorded = plan.monitor;
        let (face, draws, tab) = (studio.face_place().is_some(), studio.draws(), studio.records_tab());
        let runs = !studio.session().is_idle();
        if tab {
            // it has no place on the screen
            if !self.windows.contains_key(&Slot::Bar) {
                self.open_bar(cx);
            }
            self.follow_drawing_tools(draws, cx);
        }
        if face && (!tab || self.studio.read(cx).can_draw()) {
            self.open_beside(Slot::Face, recorded, cx, |studio, monitor, window, cx| {
                cx.new(|cx| FaceScreen::new(studio, monitor, window, cx))
            });
        } else {
            self.close(Slot::Face, cx);
        }
        if tab {
            if self.studio.read(cx).tab_window().is_some() {
                self.open_beside(Slot::App, recorded, cx, |studio, monitor, window, cx| {
                    cx.new(|cx| AppScreen::new(studio, monitor, window, cx))
                });
            }
            return;
        }
        // they are as large as things are on the monitor of the region
        if self.keys_on.replace(recorded.id).is_some_and(|monitor| monitor != recorded.id) {
            self.close(Slot::Keys, cx);
        }
        if self.studio.read(cx).shows_keys() {
            self.open_beside(Slot::Keys, recorded, cx, |studio, monitor, window, cx| {
                cx.new(|cx| KeysScreen::new(studio, monitor, window, cx))
            });
        } else {
            self.close(Slot::Keys, cx);
        }
        if self.studio.read(cx).shows_halo() {
            self.open_beside(Slot::Halo, recorded, cx, |studio, monitor, window, cx| {
                cx.new(|cx| HaloScreen::new(studio, monitor, window, cx))
            });
        } else {
            self.close(Slot::Halo, cx);
        }
        if plan.app.is_some() && runs {
            self.open_beside(Slot::App, recorded, cx, |studio, monitor, window, cx| {
                cx.new(|cx| AppScreen::new(studio, monitor, window, cx))
            });
        }
        self.follow_drawing_tools(draws, cx);
        self.follow_frames(cx);
        if self.windows.contains_key(&Slot::Frame) {
            return;
        }
        if let Some(options) = overlay(&recorded, cx) {
            let studio = self.studio.clone();
            self.framed = Some(recorded.id);
            self.open(Slot::Frame, options, cx, move |window, cx| {
                cx.new(|cx| RecordFrame::new(studio, recorded, window, cx))
            });
            self.follow_frames(cx);
        } else if !self.windows.contains_key(&Slot::Bar) {
            // no frame, but never a recording that nobody can stop
            self.open_bar(cx);
        }
    }

    /// The monitors that need a frame beside the first one: those the region reaches over to.
    fn frames_beside(&self, cx: &App) -> Vec<Monitor> {
        let studio = self.studio.read(cx);
        let Some((plan, framed)) = studio.plan().filter(|plan| plan.app.is_none()).zip(self.framed) else {
            return Vec::new();
        };
        if studio.records_tab() {
            return Vec::new();
        }
        let pieces = pieces(plan.area, &studio.system().screen.monitors());
        pieces.into_iter().map(|piece| piece.monitor).filter(|monitor| monitor.id != framed).collect()
    }

    fn follow_frames(&mut self, cx: &mut Context<'_, Self>) {
        let wanted = self.frames_beside(cx);
        let there: Vec<Slot> =
            self.windows.keys().filter(|slot| matches!(slot, Slot::FrameBeside(_))).copied().collect();
        for slot in there {
            if !wanted.iter().any(|monitor| slot == Slot::FrameBeside(monitor.id)) {
                self.close(slot, cx);
            }
        }
        for monitor in wanted {
            let slot = Slot::FrameBeside(monitor.id);
            if self.windows.contains_key(&slot) || self.opening.contains(&slot) {
                continue;
            }
            let Some(options) = overlay(&monitor, cx) else { continue };
            // not in front: the hand may be pulling the region at this moment, in the other frame
            let options = WindowOptions { focus: false, ..options };
            let studio = self.studio.clone();
            self.open(slot, options, cx, move |window, cx| {
                let system = studio.read(cx).system().clone();
                cover_monitor(window, &system, &monitor, false, cx);
                cx.new(|cx| RecordFrame::new(studio, monitor, window, cx))
            });
        }
    }

    /// A floating window of the recording, unless it is there.
    fn open_beside<V: Render>(
        &mut self,
        slot: Slot,
        monitor: Monitor,
        cx: &mut Context<'_, Self>,
        build: impl FnOnce(Entity<Studio>, Monitor, &mut Window, &mut App) -> Entity<V> + 'static,
    ) {
        if self.windows.contains_key(&slot) || self.opening.contains(&slot) {
            return;
        }
        let Some((monitor, options)) = self.on_monitor(Some(monitor), Self::small, cx) else { return };
        let studio = self.studio.clone();
        self.open(slot, options, cx, move |window, cx| build(studio, monitor, window, cx));
    }

    fn follow_drawing_tools(&mut self, draws: bool, cx: &mut Context<'_, Self>) {
        if !draws {
            self.close(Slot::Live, cx);
            self.close(Slot::LiveBar, cx);
        } else if !self.windows.contains_key(&Slot::LiveBar) {
            if let Some((monitor, area)) = self.studio.read(cx).drawing_place() {
                self.open_live(area, monitor, cx);
            }
        }
    }

    /// The drawing comes first, and then its bar over it.
    fn open_live(&mut self, area: Area, monitor: Monitor, cx: &mut Context<'_, Self>) {
        if self.windows.contains_key(&Slot::LiveBar) || self.opening.contains(&Slot::LiveBar) {
            return;
        }
        let desk = cx.weak_entity();
        self.open_beside(Slot::LiveBar, monitor, cx, move |studio, monitor, window, cx| {
            let bar = cx.new(|cx| LiveBar::new(studio, monitor, area, window, cx));
            let drawn = bar.clone();
            // the desk is busy with this window until it is open
            cx.defer(move |cx| {
                let _ = desk.update(cx, |desk: &mut Self, cx| {
                    let Some(options) = overlay(&monitor, cx) else { return };
                    desk.open(Slot::Live, options, cx, move |window, cx| {
                        cx.new(|cx| LiveScreen::new(drawn, &monitor, window, cx))
                    });
                });
            });
            bar
        });
    }

    /// A recording with its parts, or a finished video.
    fn edit_video(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        if path.is_dir() {
            self.open_editor(path, cx);
        } else {
            self.studio.update(cx, |studio, cx| studio.edit_video(path, cx));
        }
    }

    /// The recording in this folder, to be cut and changed.
    fn open_editor(&mut self, folder: PathBuf, cx: &mut Context<'_, Self>) {
        self.unopened.push(NewFile::Video(folder));
        self.open_files(cx);
    }

    fn open_camera(&mut self, cx: &mut Context<'_, Self>) {
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open_titled(Slot::Camera, Self::page(cx), cx, move |_, cx| {
            let screen = cx.new(|cx| CameraScreen::new(studio, cx));
            cx.subscribe(&screen, move |_, _: &CameraClosed, cx| {
                let _ = desk.update(cx, |desk, cx| desk.close(Slot::Camera, cx));
            })
            .detach();
            screen
        });
    }

    // ---- choosing what to record ----

    /// `part`: the app of which only a part is wanted.
    fn open_chooser(&mut self, source: Source, part: Option<Program>, cx: &mut Context<'_, Self>) {
        self.close(Slot::Home, cx);
        self.from_home = true;
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open_titled(Slot::Choose, Self::page(cx), cx, move |window, cx| {
            let screen = cx.new(|cx| ChooseScreen::new(studio, source, part, window, cx));
            cx.subscribe(&screen, move |_, event: &ChooseEvent, cx| {
                let _ = desk.update(cx, |desk, cx| desk.follow_choice(event, cx));
            })
            .detach();
            screen
        });
    }

    fn follow_choice(&mut self, event: &ChooseEvent, cx: &mut Context<'_, Self>) {
        self.close(Slot::Choose, cx);
        match event {
            ChooseEvent::Record(choice) => self.start(Start::Record(choice.clone()), false, cx),
            ChooseEvent::OnTheScreen(source) => self.studio.update(cx, |studio, cx| {
                studio.set_source(Purpose::Video, *source, cx);
                studio.begin(Purpose::Video, cx);
            }),
            ChooseEvent::Closed => self.go_home(cx),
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

mod edge;
mod ring;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod use_cases;
#[cfg(test)]
mod user;
