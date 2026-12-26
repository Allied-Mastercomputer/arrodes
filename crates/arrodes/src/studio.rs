//! The one place that knows what the app is doing. Screens call its methods and follow its events; it knows no screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::compose::{join, Layout};
use arrodes_core::export::ExportPlan;
use arrodes_core::library::{self, Entry};
use arrodes_core::markup::{Document, SETTLE};
use arrodes_core::port::{
    Call, Extras, Film, Monitor, PortError, PortResult, RecordPlan, Replay, Report, Shell, Shot, System, Take, POLL,
};
use arrodes_core::session::{Effect, Session};
use arrodes_core::settings::{Deed, Naming, Settings, Source};
use arrodes_core::steps::{Action, Steps};
use gpui_kit::{Context, EventEmitter, Task};

use crate::words::Words;

/// Data rate while recording: high, because the video may be written once more when it is exported.
const RECORD_BPS: u32 = 8_000_000;
/// The replay runs all day, so it asks less of the machine.
const REPLAY_BPS: u32 = 4_000_000;

/// So much of a window title goes into a file name: Windows allows only short paths in many programs.
const LONGEST_TITLE: usize = 60;

/// What a picked area is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Picture,
    Video,
}

/// A frozen desktop on which an area is being picked.
#[derive(Debug, Clone)]
pub struct Picking {
    pub purpose: Purpose,
    pub shot: Arc<Shot>,
    pub monitors: Vec<Monitor>,
    /// The windows, the front one first: a click takes the one under the pointer.
    pub windows: Vec<Area>,
}

impl Picking {
    /// What a click at `place` takes: the front window there, else the monitor.
    #[must_use]
    pub fn frame_at(&self, place: (i32, i32)) -> Option<Area> {
        let point = Area { left: place.0, top: place.1, width: 1, height: 1 };
        let monitor = self.monitors.iter().find(|m| point.within(m.area).is_some())?;
        let window = self.windows.iter().find(|w| point.within(**w).is_some());
        window.and_then(|w| w.within(monitor.area)).or(Some(monitor.area))
    }
}

/// Something to tell the person in passing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Done(&'static str),
    Failed(String),
}

/// What happened. Each screen follows the ones it shows.
#[derive(Debug, Clone)]
pub enum StudioEvent {
    PickingStarted(Picking),
    PickingEnded,
    /// A picture was taken and is on the clipboard already.
    Captured(Document),
    /// The recording has moved on: countdown, running, paused, closing, idle.
    RecordingChanged,
    Recorded(PathBuf),
    ReplaySaved(PathBuf),
    StepsChanged,
    LibraryChanged,
    SettingsChanged,
    Notice(Notice),
    /// The main window is wanted at the front.
    OpenRequested,
    QuitRequested,
}

/// Where the app keeps things, and what it says about the machine.
#[derive(Debug, Clone)]
pub struct Places {
    pub settings: PathBuf,
    /// Used when the person has chosen no folder.
    pub pictures: PathBuf,
    pub videos: PathBuf,
    pub machine: String,
}

/// A recording from its plan to its file.
#[derive(Default)]
struct Recording {
    session: Session,
    plan: Option<RecordPlan>,
    take: Option<Box<dyn Take>>,
}

/// Steps being recorded; the guard keeps the listener alive.
struct Watching {
    guard: Box<dyn Send>,
    _following: Task<()>,
}

pub struct Studio {
    system: System,
    shell: Box<dyn Shell>,
    places: Places,
    settings: Settings,
    refused: Vec<Deed>,
    picking: Option<Picking>,
    recording: Recording,
    replay: Option<Box<dyn Replay>>,
    steps: Steps,
    watching: Option<Watching>,
    entries: Vec<Entry>,
    /// The window that was in front when the capture began, for the name of the file.
    front: Option<String>,
    /// Counts the changes of the open document, so that only the last one reaches the clipboard.
    changes: u64,
    _poll: Task<()>,
}

impl EventEmitter<StudioEvent> for Studio {}

impl Studio {
    pub fn new(system: System, shell: Box<dyn Shell>, places: Places, cx: &mut Context<'_, Self>) -> Self {
        let (settings, problem) = match Settings::load(&places.settings) {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error.to_string())),
        };
        let poll = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL).await;
            if this.update(cx, Self::poll).is_err() {
                break;
            }
        });
        let mut studio = Self {
            system,
            shell,
            places,
            settings,
            refused: Vec::new(),
            picking: None,
            recording: Recording::default(),
            replay: None,
            steps: Steps::default(),
            watching: None,
            entries: Vec::new(),
            front: None,
            changes: 0,
            _poll: poll,
        };
        studio.refused = studio.shell.set_hotkeys(&studio.settings.hotkeys);
        let words = studio.shell.set_words(studio.words().tray());
        studio.report(words, cx);
        if let Some(problem) = problem {
            cx.emit(StudioEvent::Notice(Notice::Failed(problem)));
        }
        studio.follow_replay_setting(cx);
        studio.throw_away_outdated(cx);
        studio
    }

    // ---- what screens read ----

    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    #[must_use]
    pub fn words(&self) -> Words {
        Words(self.settings.language)
    }

    #[must_use]
    pub fn system(&self) -> &System {
        &self.system
    }

    #[must_use]
    pub fn session(&self) -> &Session {
        &self.recording.session
    }

    /// The area and monitor of the recording that runs or is about to.
    #[must_use]
    pub fn plan(&self) -> Option<&RecordPlan> {
        self.recording.plan.as_ref()
    }

    #[must_use]
    pub fn steps(&self) -> &Steps {
        &self.steps
    }

    #[must_use]
    pub fn records_steps(&self) -> bool {
        self.watching.is_some()
    }

    #[must_use]
    pub fn keeps_replay(&self) -> bool {
        self.replay.is_some()
    }

    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The hotkeys the system gave to another program.
    #[must_use]
    pub fn refused_hotkeys(&self) -> &[Deed] {
        &self.refused
    }

    #[must_use]
    pub fn picture_folder(&self) -> &Path {
        chosen(&self.settings.picture_folder, &self.places.pictures)
    }

    #[must_use]
    pub fn video_folder(&self) -> &Path {
        chosen(&self.settings.video_folder, &self.places.videos)
    }

    // ---- picking and pictures ----

    /// Starts a picture or a video from the source that is set, after the delay that is set.
    pub fn begin(&mut self, purpose: Purpose, cx: &mut Context<'_, Self>) {
        let delay = Duration::from_secs(self.settings.delay);
        if delay.is_zero() {
            self.begin_now(purpose, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |studio, cx| studio.begin_now(purpose, cx));
        })
        .detach();
    }

    fn begin_now(&mut self, purpose: Purpose, cx: &mut Context<'_, Self>) {
        if self.picking.is_some() || !self.recording.session.is_idle() {
            return;
        }
        self.front = self.system.screen.front_title();
        let monitors = self.system.screen.monitors();
        let Some(desktop) = around(&monitors) else { return };
        let shot = self.system.screen.capture(desktop);
        let Some(shot) = self.report(shot, cx) else { return };
        let picking = Picking { purpose, shot: Arc::new(shot), monitors, windows: self.system.screen.windows() };
        if self.settings.source == Source::Monitor {
            let here = self.system.screen.pointer();
            let point = Area { left: here.0, top: here.1, width: 1, height: 1 };
            let monitor = picking.monitors.iter().find(|m| point.within(m.area).is_some());
            if let Some(area) = monitor.or(picking.monitors.first()).map(|m| m.area) {
                self.picking = Some(picking);
                self.picked(area, cx);
            }
            return;
        }
        self.picking = Some(picking.clone());
        cx.emit(StudioEvent::PickingStarted(picking));
    }

    /// Every monitor in one picture.
    pub fn capture_everything(&mut self, cx: &mut Context<'_, Self>) {
        self.front = self.system.screen.front_title();
        let monitors = self.system.screen.monitors();
        let Some(desktop) = around(&monitors) else { return };
        let shot = self.system.screen.capture(desktop);
        if let Some(shot) = self.report(shot, cx) {
            self.keep_picture(&Arc::new(shot), desktop, cx);
        }
    }

    pub fn capture_last_region(&mut self, cx: &mut Context<'_, Self>) {
        let Some(region) = self.settings.last_region else {
            self.begin(Purpose::Picture, cx);
            return;
        };
        self.front = self.system.screen.front_title();
        let area = Area::from(region);
        let shot = self.system.screen.capture(area);
        if let Some(shot) = self.report(shot, cx) {
            self.keep_picture(&Arc::new(shot), area, cx);
        }
    }

    /// The answer of the picking screen, in desktop pixels.
    pub fn picked(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        let Some(picking) = self.picking.take() else { return };
        cx.emit(StudioEvent::PickingEnded);
        self.settings.last_region = Some(area.into());
        self.save_settings(cx);
        match picking.purpose {
            Purpose::Picture => self.keep_picture(&picking.shot, area, cx),
            Purpose::Video => self.prepare_recording(area, &picking.monitors, cx),
        }
    }

    pub fn cancel_picking(&mut self, cx: &mut Context<'_, Self>) {
        if self.picking.take().is_some() {
            cx.emit(StudioEvent::PickingEnded);
        }
    }

    fn keep_picture(&mut self, shot: &Arc<Shot>, area: Area, cx: &mut Context<'_, Self>) {
        let Some(document) = Document::new(shot.clone(), area, self.settings.pointer) else {
            self.report::<()>(Err(PortError::EmptyArea), cx);
            return;
        };
        self.copy_document(&document, cx);
        self.save_document(&document, cx);
        cx.emit(StudioEvent::Captured(document));
    }

    /// Opens a picture file to be marked up.
    pub fn open_picture(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        let files = self.system.files.clone();
        self.work(
            cx,
            move || files.load_picture(&path),
            |studio, picture, cx| {
                if let Some(picture) = studio.report(picture, cx) {
                    cx.emit(StudioEvent::Captured(Document::of_picture(picture)));
                }
            },
        );
    }

    /// Call it after every change of a document: the clipboard follows once the hand rests.
    pub fn document_changed(&mut self, document: Document, cx: &mut Context<'_, Self>) {
        self.changes += 1;
        let change = self.changes;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let _ = this.update(cx, |studio, cx| {
                if studio.changes == change {
                    studio.copy_document(&document, cx);
                }
            });
        })
        .detach();
    }

    pub fn copy_document(&mut self, document: &Document, cx: &mut Context<'_, Self>) {
        let (system, document) = (self.system.clone(), document.clone());
        self.work(
            cx,
            move || system.clipboard.put_picture(&document.render(&*system.letters)),
            |studio, copied, cx| {
                studio.report(copied, cx);
            },
        );
    }

    /// Writes the picture into the folder as a new file.
    pub fn save_document(&mut self, document: &Document, cx: &mut Context<'_, Self>) {
        let (system, document) = (self.system.clone(), document.clone());
        let path = self.new_path("png");
        self.work(
            cx,
            move || system.files.save_picture(&document.render(&*system.letters), &path),
            |studio, saved, cx| {
                if studio.report(saved, cx).is_some() {
                    studio.refresh_library(cx);
                }
            },
        );
    }

    /// Joins pictures, copies the result and hands it to `then` to be shown.
    pub fn join_pictures(
        &mut self,
        pictures: Vec<Arc<Bitmap>>,
        layout: Layout,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(&mut Self, Bitmap, &mut Context<'_, Self>) + 'static,
    ) {
        let system = self.system.clone();
        let job = move || {
            let pictures: Vec<&Bitmap> = pictures.iter().map(AsRef::as_ref).collect();
            let joined = join(&pictures, layout, &*system.letters).ok_or(PortError::EmptyArea)?;
            system.clipboard.put_picture(&joined)?;
            Ok(joined)
        };
        self.work(cx, job, |studio, joined, cx| {
            if let Some(joined) = studio.report(joined, cx) {
                then(studio, joined, cx);
            }
        });
    }

    // ---- recording ----

    fn prepare_recording(&mut self, area: Area, monitors: &[Monitor], cx: &mut Context<'_, Self>) {
        let largest = monitors
            .iter()
            .filter_map(|m| area.within(m.area).map(|part| (m, part)))
            .max_by_key(|(_, part)| u64::from(part.width) * u64::from(part.height));
        let Some((monitor, area)) = largest else {
            self.report::<()>(Err(PortError::EmptyArea), cx);
            return;
        };
        self.recording.plan = Some(self.plan_for(*monitor, area, RECORD_BPS));
        cx.emit(StudioEvent::RecordingChanged);
    }

    fn plan_for(&self, monitor: Monitor, area: Area, video_bps: u32) -> RecordPlan {
        let (path, fps, extras) = (self.new_path("mp4"), self.settings.fps, self.settings.extras());
        RecordPlan { monitor, area, path, fps, video_bps, extras, keys_place: self.settings.keys_place }
    }

    /// Changes the area of a recording that has not begun.
    pub fn reframe_recording(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        if !self.recording.session.is_idle() {
            return;
        }
        if let Some(plan) = self.recording.plan.as_mut() {
            if let Some(area) = area.within(plan.monitor.area) {
                plan.area = area;
                cx.emit(StudioEvent::RecordingChanged);
            }
        }
    }

    /// Begins the countdown of the prepared recording.
    pub fn start_recording(&mut self, cx: &mut Context<'_, Self>) {
        if self.recording.plan.is_some() {
            let countdown = Duration::from_secs(self.settings.countdown);
            let effect = self.recording.session.begin(Instant::now(), countdown);
            self.follow(effect, cx);
        }
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<'_, Self>) {
        let effect = self.recording.session.toggle_pause(Instant::now());
        self.follow(effect, cx);
    }

    /// Ends the recording, gives up the countdown, or drops a recording that was only prepared.
    pub fn stop_recording(&mut self, cx: &mut Context<'_, Self>) {
        let effect = self.recording.session.stop();
        if effect == Effect::Nothing && self.recording.session.is_idle() {
            self.recording.plan = None;
        }
        self.follow(effect, cx);
    }

    /// Does what the state of the recording asks for. Every change of the state ends here.
    fn follow(&mut self, effect: Effect, cx: &mut Context<'_, Self>) {
        match effect {
            Effect::Nothing => {}
            Effect::Start => self.open_take(cx),
            Effect::Pause | Effect::Resume => {
                if let Some(take) = self.recording.take.as_mut() {
                    take.pause(effect == Effect::Pause);
                }
            }
            Effect::Finish => self.close_take(cx),
        }
        self.shell.set_recording(self.recording.session.recorded(Instant::now()).is_some());
        cx.emit(StudioEvent::RecordingChanged);
    }

    fn open_take(&mut self, cx: &mut Context<'_, Self>) {
        let Some(mut plan) = self.recording.plan.clone() else { return };
        plan.extras = self.settings.extras();
        let recorder = self.system.recorder.clone();
        self.work(
            cx,
            move || recorder.start(plan),
            |studio, take, cx| {
                let Some(mut take) = studio.report(take, cx) else {
                    studio.recording = Recording::default();
                    studio.follow(Effect::Nothing, cx);
                    return;
                };
                // the person may have paused or stopped while the encoder was opening
                take.pause(studio.recording.session.is_paused());
                studio.recording.take = Some(take);
                if studio.recording.session == Session::Closing {
                    studio.close_take(cx);
                }
            },
        );
    }

    fn close_take(&mut self, cx: &mut Context<'_, Self>) {
        // still opening: `open_take` closes it as soon as it is there
        let Some(take) = self.recording.take.take() else { return };
        let clipboard = self.system.clipboard.clone();
        let job = move || {
            let report = take.finish()?;
            clipboard.put_file(&report.path)?;
            Ok(report)
        };
        self.work(cx, job, |studio, report, cx| {
            studio.recording = Recording::default();
            if let Some(report) = studio.report(report, cx) {
                studio.tell_problems(&report, cx);
                studio.notice(Words::video_ready, cx);
                cx.emit(StudioEvent::Recorded(report.path));
            }
            studio.refresh_library(cx);
            studio.follow(Effect::Nothing, cx);
        });
    }

    fn tell_problems(&self, report: &Report, cx: &mut Context<'_, Self>) {
        for problem in &report.problems {
            cx.emit(StudioEvent::Notice(Notice::Failed(problem.clone())));
        }
    }

    // ---- finished videos ----

    /// Reads a video and `count` pictures spread over it, for the strip on which it is trimmed.
    pub fn read_film(
        &mut self,
        path: PathBuf,
        count: u32,
        height: u32,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(&mut Self, Film, Vec<Bitmap>, &mut Context<'_, Self>) + 'static,
    ) {
        let films = self.system.films.clone();
        let job = move || {
            let film = films.open(&path)?;
            let moments: Vec<Duration> = (0..count).map(|i| film.length * i / count.max(1)).collect();
            Ok((film, films.pictures(&path, &moments, height)?))
        };
        self.work(cx, job, |studio, read, cx| {
            if let Some((film, pictures)) = studio.report(read, cx) {
                then(studio, film, pictures, cx);
            }
        });
    }

    /// Writes a video the way `plan` says, copies the new file and tells its path to `then`.
    pub fn export(
        &mut self,
        from: PathBuf,
        plan: ExportPlan,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(&mut Self, Option<PathBuf>, &mut Context<'_, Self>) + 'static,
    ) {
        let system = self.system.clone();
        let to = self.new_path(plan.format.extension());
        let job = move || {
            system.films.export(&from, &plan, &to)?;
            system.clipboard.put_file(&to)?;
            Ok(to)
        };
        self.work(cx, job, |studio, written, cx| {
            let written = studio.report(written, cx);
            if written.is_some() {
                studio.notice(Words::video_ready, cx);
                studio.refresh_library(cx);
            }
            then(studio, written, cx);
        });
    }

    // ---- the last moments ----

    /// Starts or stops keeping, whatever the settings now ask for.
    fn follow_replay_setting(&mut self, cx: &mut Context<'_, Self>) {
        // the old one is closed on a thread of its own: it waits for its files
        if let Some(old) = self.replay.take() {
            cx.background_executor().spawn(async move { drop(old) }).detach();
        }
        if !self.settings.replay {
            return;
        }
        let monitors = self.system.screen.monitors();
        let Some(monitor) = monitors.iter().find(|m| m.primary).or(monitors.first()).copied() else { return };
        let (recorder, keep) = (self.system.recorder.clone(), self.settings.replay_length());
        let plan = self.plan_for(monitor, monitor.area, REPLAY_BPS);
        self.work(
            cx,
            move || recorder.keep(plan, keep),
            move |studio, replay, cx| {
                if let Some(replay) = studio.report(replay, cx) {
                    if studio.settings.replay && studio.settings.replay_length() == keep {
                        studio.replay = Some(replay);
                    }
                }
                cx.emit(StudioEvent::SettingsChanged);
            },
        );
    }

    /// Saves the last moments; keeping goes on.
    pub fn save_replay(&mut self, cx: &mut Context<'_, Self>) {
        let Some(mut replay) = self.replay.take() else {
            cx.emit(StudioEvent::Notice(Notice::Failed(self.words().replay_is_off().to_owned())));
            return;
        };
        let (length, path) = (self.settings.replay_length(), self.new_path("mp4"));
        let clipboard = self.system.clipboard.clone();
        let job = move || {
            let saved = replay.save(length, &path).and_then(|report| {
                clipboard.put_file(&report.path)?;
                Ok(report)
            });
            (replay, saved)
        };
        self.work(cx, job, |studio, (replay, saved), cx| {
            if studio.settings.replay && studio.replay.is_none() {
                studio.replay = Some(replay);
            }
            if let Some(report) = studio.report(saved, cx) {
                studio.tell_problems(&report, cx);
                studio.notice(Words::replay_saved, cx);
                cx.emit(StudioEvent::ReplaySaved(report.path));
                studio.refresh_library(cx);
            }
        });
    }

    // ---- steps ----

    /// Goes on with the steps there are; `clear_steps` begins new ones.
    pub fn record_steps(&mut self, cx: &mut Context<'_, Self>) {
        if self.watching.is_some() {
            return;
        }
        let (told, mut actions) = futures_channel::mpsc::unbounded();
        let guard = self.system.watcher.watch(Box::new(move |action| {
            let _ = told.unbounded_send(action);
        }));
        let Some(guard) = self.report(guard, cx) else { return };
        let following = cx.spawn(async move |this, cx| {
            while let Some(action) = futures_util::StreamExt::next(&mut actions).await {
                if this.update(cx, |studio, cx| studio.add_step(action, cx)).is_err() {
                    break;
                }
            }
        });
        self.watching = Some(Watching { guard, _following: following });
        cx.emit(StudioEvent::StepsChanged);
    }

    fn add_step(&mut self, action: Action, cx: &mut Context<'_, Self>) {
        if self.watching.is_none() || self.steps.continues(&action) {
            return;
        }
        let place = match action {
            Action::Click { at, .. } => at,
            Action::Shortcut(_) | Action::Typing => self.system.screen.pointer(),
        };
        let point = Area { left: place.0, top: place.1, width: 1, height: 1 };
        let monitors = self.system.screen.monitors();
        let Some(area) = monitors.iter().map(|m| m.area).find(|area| point.within(*area).is_some()) else { return };
        let shot = self.system.screen.capture(area);
        if let Some(shot) = self.report(shot, cx) {
            self.steps.add(action, shot.picture, area, self.settings.language);
            cx.emit(StudioEvent::StepsChanged);
        }
    }

    pub fn stop_steps(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(watching) = self.watching.take() {
            // the guard waits for its thread
            cx.background_executor().spawn(async move { drop(watching.guard) }).detach();
            cx.emit(StudioEvent::StepsChanged);
        }
    }

    /// Changes the steps by hand.
    pub fn edit_steps(&mut self, edit: impl FnOnce(&mut Steps), cx: &mut Context<'_, Self>) {
        edit(&mut self.steps);
        cx.emit(StudioEvent::StepsChanged);
    }

    pub fn clear_steps(&mut self, cx: &mut Context<'_, Self>) {
        self.edit_steps(|steps| *steps = Steps::default(), cx);
    }

    /// The text for a ticket, without pictures.
    #[must_use]
    pub fn steps_text(&self, with_machine: bool) -> String {
        self.steps.markdown(self.settings.language, false, with_machine.then_some(self.places.machine.as_str()))
    }

    pub fn copy_steps(&mut self, with_machine: bool, cx: &mut Context<'_, Self>) {
        let copied = self.system.clipboard.put_text(&self.steps_text(with_machine));
        if self.report(copied, cx).is_some() {
            self.notice(Words::copied, cx);
        }
    }

    /// Writes the text and the pictures into a folder of their own.
    pub fn save_steps(&mut self, with_machine: bool, cx: &mut Context<'_, Self>) {
        let machine = with_machine.then_some(self.places.machine.as_str());
        let text = self.steps.markdown(self.settings.language, true, machine);
        let (steps, files, folder) = (self.steps.clone(), self.system.files.clone(), self.new_path(""));
        let job = move || {
            for (i, step) in steps.all().iter().enumerate() {
                files.save_picture(&step.picture, &folder.join(Steps::picture_name(i)))?;
            }
            std::fs::create_dir_all(&folder)
                .and_then(|()| std::fs::write(folder.join(library::STEPS_FILE), text))
                .map_err(|e| PortError::failed("folder", e))
        };
        self.work(cx, job, |studio, saved, cx| {
            if studio.report(saved, cx).is_some() {
                studio.notice(Words::steps_saved, cx);
                studio.refresh_library(cx);
            }
        });
    }

    // ---- library ----

    pub fn refresh_library(&mut self, cx: &mut Context<'_, Self>) {
        let folders = [self.picture_folder().to_owned(), self.video_folder().to_owned()];
        self.work(
            cx,
            move || library::scan_all(&folders),
            |studio, entries, cx| {
                studio.entries = entries;
                cx.emit(StudioEvent::LibraryChanged);
            },
        );
    }

    /// Moves the files of the app that are older than the settings allow to the bin.
    fn throw_away_outdated(&mut self, cx: &mut Context<'_, Self>) {
        let (days, files) = (self.settings.keep_days, self.system.files.clone());
        let folders = [self.picture_folder().to_owned(), self.video_folder().to_owned()];
        let job = move || {
            let old = library::outdated(&library::scan_all(&folders), days, SystemTime::now());
            old.iter().try_for_each(|path| files.discard(path))
        };
        self.work(cx, job, |studio, gone, cx| {
            studio.report(gone, cx);
            studio.refresh_library(cx);
        });
    }

    /// Copies one entry: a picture as a picture, anything else as a file.
    pub fn copy_entry(&mut self, entry: &Entry, cx: &mut Context<'_, Self>) {
        let (system, path, kind) = (self.system.clone(), entry.path.clone(), entry.kind);
        let job = move || {
            if kind == library::Kind::Picture {
                system.clipboard.put_picture(&system.files.load_picture(&path)?)
            } else {
                system.clipboard.put_file(&path)
            }
        };
        self.work(cx, job, |studio, copied, cx| {
            if studio.report(copied, cx).is_some() {
                studio.notice(Words::copied, cx);
            }
        });
    }

    /// Moves files to the bin, from which the person can take them back.
    pub fn discard(&mut self, paths: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        let files = self.system.files.clone();
        self.work(
            cx,
            move || paths.iter().try_for_each(|path| files.discard(path)),
            |studio, gone, cx| {
                studio.report(gone, cx);
                studio.refresh_library(cx);
            },
        );
    }

    /// Opens a file with its program, or a folder.
    pub fn show(&mut self, path: &Path, cx: &mut Context<'_, Self>) {
        let shown = self.system.files.show(path);
        self.report(shown, cx);
    }

    // ---- settings ----

    /// Changes the settings, writes them and makes everything follow that depends on them.
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<'_, Self>) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        self.save_settings(cx);
        let now = &self.settings;
        let replay = (now.replay, now.replay_seconds) != (before.replay, before.replay_seconds);
        let language = now.language != before.language;
        let folder = (&now.picture_folder, &now.video_folder) != (&before.picture_folder, &before.video_folder);
        let (login, days) = (now.open_at_login != before.open_at_login, now.keep_days != before.keep_days);
        self.switch_extras(before.extras(), cx);
        if language {
            let words = self.shell.set_words(self.words().tray());
            self.report(words, cx);
        }
        if login {
            let set = self.shell.set_open_at_login(self.settings.open_at_login);
            self.report(set, cx);
        }
        if days {
            self.throw_away_outdated(cx);
        } else if folder {
            self.refresh_library(cx);
        }
        if replay {
            self.follow_replay_setting(cx);
        }
        cx.emit(StudioEvent::SettingsChanged);
    }

    /// A switch on the main window also acts on the recording that runs.
    fn switch_extras(&mut self, before: Extras, cx: &mut Context<'_, Self>) {
        let now = self.settings.extras();
        if now != before {
            if let Some(take) = self.recording.take.as_mut() {
                take.switch(now);
                cx.emit(StudioEvent::RecordingChanged);
            }
        }
    }

    /// Gives a deed new keys. The deed that already has them is returned, and then nothing changes.
    pub fn set_hotkey(&mut self, deed: Deed, keys: String, cx: &mut Context<'_, Self>) -> Result<(), Deed> {
        self.settings.hotkeys.set(deed, keys)?;
        self.refused = self.shell.set_hotkeys(&self.settings.hotkeys);
        self.save_settings(cx);
        cx.emit(StudioEvent::SettingsChanged);
        Ok(())
    }

    fn save_settings(&mut self, cx: &mut Context<'_, Self>) {
        if let Err(error) = self.settings.save(&self.places.settings) {
            cx.emit(StudioEvent::Notice(Notice::Failed(error.to_string())));
        }
    }

    // ---- calls from outside, and helpers ----

    fn poll(&mut self, cx: &mut Context<'_, Self>) {
        while let Some(call) = self.shell.next_call() {
            match call {
                Call::Deed(deed) => self.perform(deed, cx),
                Call::Open => cx.emit(StudioEvent::OpenRequested),
                Call::Quit => cx.emit(StudioEvent::QuitRequested),
            }
        }
        let now = Instant::now();
        let shown = self.recording.session.countdown(now);
        let effect = self.recording.session.tick(now);
        if effect != Effect::Nothing {
            self.follow(effect, cx);
        } else if shown.is_some() {
            cx.emit(StudioEvent::RecordingChanged);
        }
        if self.recording.take.as_ref().is_some_and(|take| take.has_ended()) {
            cx.emit(StudioEvent::Notice(Notice::Failed(self.words().recording_ended().to_owned())));
            self.stop_recording(cx);
        }
    }

    /// Does what a hotkey stands for.
    pub fn perform(&mut self, deed: Deed, cx: &mut Context<'_, Self>) {
        match deed {
            Deed::Picture => self.begin(Purpose::Picture, cx),
            Deed::Video if !self.recording.session.is_idle() => self.stop_recording(cx),
            Deed::Video if self.recording.plan.is_some() => self.start_recording(cx),
            Deed::Video => self.begin(Purpose::Video, cx),
            Deed::Replay => self.save_replay(cx),
            Deed::LastRegion => self.capture_last_region(cx),
            Deed::HideKeys => self.change_settings(|settings| settings.keys = !settings.keys, cx),
        }
    }

    /// A new file in the folder of its kind, named the way the settings say. Steps, a folder of their own, have no
    /// extension and stand with the pictures.
    fn new_path(&self, extension: &str) -> PathBuf {
        let folder = if matches!(extension, "mp4" | "gif") { self.video_folder() } else { self.picture_folder() };
        let time = crate::clock::stamp();
        let name = match (self.settings.naming, &self.front) {
            (Naming::WindowAndTime, Some(front)) => {
                format!("{} {time}", front.chars().take(LONGEST_TITLE).collect::<String>())
            }
            _ => time,
        };
        library::free_path(folder, &name, extension)
    }

    /// The value, or `None` after telling the person what went wrong.
    fn report<T>(&self, result: PortResult<T>, cx: &mut Context<'_, Self>) -> Option<T> {
        result
            .map_err(|error| {
                let text = format!("{}: {error}", self.words().failed());
                cx.emit(StudioEvent::Notice(Notice::Failed(text)));
            })
            .ok()
    }

    fn notice(&self, text: impl FnOnce(Words) -> &'static str, cx: &mut Context<'_, Self>) {
        cx.emit(StudioEvent::Notice(Notice::Done(text(self.words()))));
    }

    /// Runs `job` away from the interface and hands its result back to the studio.
    fn work<T: Send + 'static>(
        &self,
        cx: &mut Context<'_, Self>,
        job: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) + 'static,
    ) {
        let running = cx.background_executor().spawn(async move { job() });
        cx.spawn(async move |this, cx| {
            let result = running.await;
            let _ = this.update(cx, |studio, cx| then(studio, result, cx));
        })
        .detach();
    }
}

/// The folder the person has chosen, else the proposed one.
fn chosen<'a>(own: &'a Path, proposed: &'a Path) -> &'a Path {
    if own.as_os_str().is_empty() {
        proposed
    } else {
        own
    }
}

/// The smallest rectangle around every monitor.
fn around(monitors: &[Monitor]) -> Option<Area> {
    let areas = || monitors.iter().map(|m| m.area);
    let left = areas().map(|a| a.left).min()?;
    let top = areas().map(|a| a.top).min()?;
    let right = areas().map(|a| a.left.saturating_add_unsigned(a.width)).max()?;
    let bottom = areas().map(|a| a.top.saturating_add_unsigned(a.height)).max()?;
    Some(Area::between((left, top), (right, bottom)))
}

#[cfg(test)]
mod tests;
