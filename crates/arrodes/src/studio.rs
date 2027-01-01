//! The one place that knows what the app is doing. Screens call its methods and follow its events; it knows no screen.

mod export;
mod live;
pub mod safety;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use arrodes_common::easel;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::cue::Cue;
use arrodes_core::drawing::hand::Hand;
use arrodes_core::drawing::work::Work;
use arrodes_core::health::{self, Disk, Watch};
use arrodes_core::library::{self, Entry, Kind};
use arrodes_core::part::Part;
use arrodes_core::pieces::{around, largest};
use arrodes_core::port::{
    Browser, Call, Extras, Files, Film, Host, Monitor, PortError, PortResult, Program, RecordPlan, Replay, Report,
    Shell, Shot, Speaker, System, Take, TrayMenus, TrayState, POLL,
};
use arrodes_core::project::{Event, Happening, Project, CAMERA, EVENTS, MICROPHONE, SCREEN, SYSTEM};
use arrodes_core::ring::{Beck, RingEar};
use arrodes_core::session::{Effect, Session};
use arrodes_core::settings::{hotkey_text, AfterPicture, Deed, Held, Hotkeys, Naming, Settings, Source};
use arrodes_core::steps::{Action, Steps};
use arrodes_core::turns::Turns;
use gpui_kit::{Context, EventEmitter, Task};

use crate::words::Words;

pub use export::Export;
pub use live::{face_in, Choice};

/// The replay runs all day, so it asks less of the machine.
const REPLAY_BPS: u32 = 4_000_000;
const REPLAY_FPS: u32 = 15;
/// For a video whose rate cannot be known.
const USUAL_RATE: u32 = 30;
/// A video this old is offered to be deleted.
const OLD: Duration = Duration::from_hours(24 * 90);

/// So much of a window title goes into a file name: Windows allows only short paths in many programs.
const LONGEST_TITLE: usize = 60;

/// What a picked area is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Picture,
    Video,
    /// What the last moments are kept of.
    Moments,
}

/// What of the source is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(not(test), allow(dead_code, reason = "no screen asks for it now; hotkeys and tests choose it"))]
pub enum Target {
    /// The person picks it on the screen.
    #[default]
    Pick,
    Monitor(u64),
    Everything,
    FrontWindow,
    LastRegion,
}

/// How long files can be taken back; a little longer than the answer with its button stays.
const TAKE_BACK: Duration = Duration::from_secs(12);

/// How picking an area came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickingEnd {
    Cancelled,
    /// A window follows at once in the place of the picking screen.
    Replaced,
    /// A count runs first, over the living desktop.
    Counting,
}

/// The count between the choice of an area and its picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// Seconds.
    pub left: u64,
    pub area: Area,
}

/// A frozen desktop on which an area is being picked.
#[derive(Debug, Clone)]
pub struct Picking {
    pub purpose: Purpose,
    /// What is offered first.
    pub source: Source,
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
    Done(Answer),
    Failed(String),
    /// What was asked for is not there; it is said in the window in which it was asked for.
    Gone(String),
    /// A picture did not get to the disk; another folder may help.
    NotSaved(String),
}

/// What went well, and what can be done next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub next: Next,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Look at the folder in which it was put.
    Folder(PathBuf),
    /// Take the files back that were just thrown away.
    Undo,
}

/// What happened. Each screen follows the ones it shows.
#[derive(Debug, Clone)]
pub enum StudioEvent {
    /// A key for the hotkey that is typed, which its window does not hear.
    KeyTyped(Held, &'static str),
    /// The browser was asked, and no tab was chosen.
    NoTab(Browser),
    /// A recording did not begin, and why.
    NotStarted(String),
    /// What can be recorded is to be seen in a list of small pictures.
    PreviewsWanted(Source, Option<Program>),
    /// The folder in which a video is edited.
    ReadyToEdit(PathBuf),
    PickingStarted(Picking),
    PickingEnded(PickingEnd),
    /// The count before a picture has moved on or ended.
    WaitingChanged,
    CountGivenUp,
    /// There is a picture. `edit`: the tools are wanted next, and nothing is kept before the person says so; else it is kept the
    /// way the settings say.
    Captured {
        work: Box<Work>,
        /// The file that holds it, when there is one.
        file: Option<PathBuf>,
        edit: bool,
    },
    /// How far the video of an edited recording is.
    ExportChanged,
    /// The camera has begun, was lost, or stands elsewhere.
    CameraChanged,
    /// The recording has moved on: countdown, running, paused, closing, idle.
    RecordingChanged,
    Recorded(PathBuf),
    /// A recording whose parts are edited first; the folder.
    RecordedToEdit(PathBuf),
    ReplaySaved(PathBuf),
    /// A recording that was cut off by a crash is whole again: its file, or its folder when it can still be edited.
    Rescued(PathBuf),
    StepsChanged,
    LibraryChanged,
    /// A file has another name from now on.
    Renamed {
        from: PathBuf,
        to: PathBuf,
    },
    /// Another program has taken these files.
    Dropped(Vec<PathBuf>),
    SettingsChanged,
    /// The last moments are wanted, but they are not being kept.
    ReplayWanted,
    Notice(Notice),
    /// The main window is wanted at the front.
    OpenRequested,
    LibraryRequested,
    SettingsRequested,
    /// The ring was called, or something was done with it.
    Beck(Beck),
    /// The sheet with all keys.
    ShortcutsRequested,
    /// The system opens these with the app.
    FilesHanded(Vec<PathBuf>),
    /// The window with the steps, asked for by a hotkey or in the tray.
    StepsRequested,
    EditPictureRequested,
    EditVideoRequested,
    /// The running recording is to go, and with `again` a new one takes its place.
    LossRequested {
        again: bool,
    },
    QuitRequested,
}

/// Where the app keeps things, and what it says about the machine.
#[derive(Debug, Clone)]
pub struct Places {
    pub settings: PathBuf,
    /// Used when the person has chosen no folder.
    pub pictures: PathBuf,
    pub videos: PathBuf,
    /// Where the log of the app is kept.
    pub logs: PathBuf,
    /// Drawings that nobody saved yet: not among the pictures of the person, who could not open them with anything else.
    pub aside: PathBuf,
    /// Names of files the system asked the app to open.
    pub handed: PathBuf,
    pub machine: String,
}

impl Places {
    /// Where the moments are kept that were marked in a finished video, which has no place for them itself.
    fn marks_of(&self, video: &Path) -> PathBuf {
        let mut name = video.file_name().unwrap_or_default().to_owned();
        name.push(".jsonl");
        self.aside.with_file_name("marks").join(name)
    }
}

fn read_marks(library: &dyn arrodes_core::repository::LibraryRepository, file: &Path) -> Vec<Duration> {
    let events = library.read_text(file).map_or_default(|text| Event::read_all(&text));
    let marks = events.iter().filter(|event| event.what == Happening::Mark);
    marks.map(|event| arrodes_core::project::time(event.at)).collect()
}

fn as_events(marks: &[Duration]) -> String {
    let event = |at: &Duration| Event { at: arrodes_core::project::millis(*at), what: Happening::Mark };
    Event::write_all(&marks.iter().map(event).collect::<Vec<_>>())
}

/// The same files as anybody can open them: a drawing with layers goes out as the picture it is when it is finished.
fn for_everybody(files: &dyn Files, paths: &[PathBuf]) -> PortResult<Vec<PathBuf>> {
    let flat = |path: &PathBuf| {
        if !library::is_layered(path) {
            return Ok(path.clone());
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let to = std::env::temp_dir().join(format!("{}.png", name.trim_end_matches(library::UNSAVED)));
        files.save_picture(&files.load_picture(path)?, &to).map(|()| to)
    };
    paths.iter().map(flat).collect()
}

/// What the person should know while a recording runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    TooSlow,
    /// Keys and clicks of the program in front do not reach the app.
    Unheard,
    DiskScarce,
    AppHidden,
}

/// A recording from its plan to its file.
#[derive(Default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a state of its own")]
struct Recording {
    session: Session,
    plan: Option<RecordPlan>,
    take: Option<Box<dyn Take>>,
    watch: Watch,
    warning: Option<Warning>,
    /// The browser whose tab is recorded.
    browser: Option<Browser>,
    /// What the chosen tab is called, and which of the tabs it is: another one can be shared on the way.
    tab: Option<(u64, String)>,
    /// The app goes out of sight at the start, and whether it is.
    hide: bool,
    hidden: bool,
    marks: u32,
    /// The person does not want it.
    thrown: bool,
    /// The same is recorded once more, from the beginning.
    again: bool,
    /// The tools for drawing on the screen are there.
    draws: bool,
}

/// What the files of the app take. Of a heap, the files and how many bytes they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Space {
    pub used: u64,
    /// `None` when nobody knows.
    pub free: Option<u64>,
    /// The parts of recordings of which a video was made.
    pub tracks: (Vec<PathBuf>, u64),
    /// Videos that are older than three months.
    pub old: (Vec<PathBuf>, u64),
    /// What the pictures take.
    pub pictures: u64,
}

/// Steps being recorded; the guard keeps the listener alive.
struct Watching {
    guard: Box<dyn Send>,
    _following: Task<()>,
}

#[allow(clippy::struct_excessive_bools, reason = "each is a state of its own")]
pub struct Studio {
    system: System,
    shell: Box<dyn Shell>,
    places: Places,
    settings: Settings,
    refused: Vec<Deed>,
    /// A hotkey is on Print Screen, and the system opens its own snipping tool with it.
    print_screen_is_held: bool,
    picking: Option<Picking>,
    /// What the last picture was taken of, for one that is taken again.
    taken_as: Source,
    /// The picking that begins is one more try: it is shown even when nothing is left to choose.
    again: bool,
    recording: Recording,
    replay: Option<Box<dyn Replay>>,
    steps: Steps,
    watching: Option<Watching>,
    entries: Vec<Entry>,
    /// The recordings that were cut off the last time and are whole again.
    rescued: Vec<PathBuf>,
    /// How was drawn last, for the next picture.
    last_hand: Option<Hand>,
    /// Whether the own windows are kept out of what is recorded now.
    kept_out: bool,
    /// Files on their way to the bin, the oldest first.
    leaving: Vec<(Vec<PathBuf>, Task<()>)>,
    /// The window that was in front when the capture began, for the name of the file.
    front: Option<String>,
    target: Target,
    /// While a new hotkey is being typed, the old ones do nothing.
    typing_hotkey: bool,
    /// Hears the keys of the ring.
    ring_ear: Option<(Box<dyn RingEar>, Task<()>)>,
    /// What the tray offers now.
    menus: TrayMenus,
    /// The files that were given a name in this run, so that no two get the same one.
    promised: RefCell<HashSet<PathBuf>>,
    /// What goes to the clipboard, in the order it was asked for.
    copies: Turns,
    /// While files are being dragged out.
    dragging: bool,
    /// Whether the last picture did not get to the disk.
    unsaved: bool,
    /// The app ends: what is open now is not let go by the person.
    ends: bool,
    /// The seconds of the countdown and of the recording the screens know of.
    told: (Option<u64>, Option<u64>),
    /// Since when the last moments are being kept without a break, and the seconds the card was told of.
    kept_since: Option<Instant>,
    told_kept: Option<u64>,
    /// Whether Escape reaches the app from every window now.
    hears_escape: bool,
    /// What went wrong before anybody could be told.
    early: Vec<String>,
    waiting: Option<Waiting>,
    /// Whether the microphone was found silent when it was looked at last.
    mute: bool,
    /// Ends the count when it goes.
    counting: Option<Task<()>>,
    eye: live::Eye,
    export: export::Exporting,
    /// The moments that were marked in the videos of this run.
    marked: HashMap<PathBuf, Vec<Duration>>,
    _poll: Task<()>,
}

impl EventEmitter<StudioEvent> for Studio {}

impl Studio {
    pub fn new(system: System, shell: Box<dyn Shell>, places: Places, cx: &mut Context<'_, Self>) -> Self {
        let (settings, problem) = match system.settings.load(&places.settings) {
            Ok(settings) => (settings, None),
            Err(error) => {
                // the next change would write over what the person had set
                system.settings.keep_broken(&places.settings);
                (Settings::default(), Some(error.to_string()))
            }
        };
        // it asks a lot of the machine, so it never begins behind the back of the person
        let settings = Settings { replay: false, ..settings };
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
            print_screen_is_held: false,
            picking: None,
            taken_as: Source::Region,
            again: false,
            recording: Recording::default(),
            replay: None,
            steps: Steps::default(),
            watching: None,
            entries: Vec::new(),
            rescued: Vec::new(),
            last_hand: None,
            kept_out: false,
            leaving: Vec::new(),
            front: None,
            target: Target::default(),
            typing_hotkey: false,
            ring_ear: None,
            menus: TrayMenus::default(),
            promised: RefCell::default(),
            copies: Turns::default(),
            dragging: false,
            unsaved: false,
            ends: false,
            told: (None, None),
            kept_since: None,
            told_kept: None,
            hears_escape: false,
            early: Vec::new(),
            waiting: None,
            mute: false,
            counting: None,
            eye: live::Eye::default(),
            export: export::Exporting::default(),
            marked: HashMap::new(),
            _poll: poll,
        };
        studio.set_hotkeys(cx);
        if studio.settings.open_at_login {
            // the system knows a program by its place, and a new version may lie in another one
            let set = studio.shell.set_open_at_login(true);
            if let Err(error) = set {
                tracing::warn!("the start with the system still opens the program of before: {error}");
            }
        }
        studio.menus = studio.words().tray(&studio.settings, false, studio.calls_in_tray());
        let words = studio.shell.set_menus(studio.menus.clone());
        // nobody listens yet
        studio.early = problem.into_iter().chain(words.err().map(|error| error.to_string())).collect();
        studio.rescue_cut_off(cx);
        studio.rescue_drawings(cx);
        studio
    }

    // ---- what screens read ----

    /// What went wrong at the start. It is handed out once.
    pub fn take_early(&mut self) -> Vec<String> {
        std::mem::take(&mut self.early)
    }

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

    #[must_use]
    pub fn last_hand(&self) -> Option<&Hand> {
        self.last_hand.as_ref()
    }

    pub fn keep_hand(&mut self, hand: Hand) {
        self.last_hand = Some(hand);
    }

    /// Whether this one was cut off by a crash and rescued when the app began.
    #[must_use]
    pub fn is_rescued(&self, path: &Path) -> bool {
        self.rescued.iter().any(|rescued| rescued == path)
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

    /// Starts a picture or a video from the source that is set. While a count runs, it ends the count instead.
    pub fn begin(&mut self, purpose: Purpose, cx: &mut Context<'_, Self>) {
        tracing::info!("begin {purpose:?}");
        if self.counting.is_some() {
            self.end_count(cx);
            return;
        }
        // the picking screen would stand in the way of the work that is recorded
        let recorded = self.recording.plan.as_ref().map(|plan| plan.area);
        if let Some(area) = recorded.filter(|_| purpose == Purpose::Picture && !self.recording.session.is_idle()) {
            self.shoot_now(area, cx);
            return;
        }
        // the same key again takes it back
        if self.picking.is_some() {
            self.cancel_picking(cx);
            return;
        }
        if self.recording.plan.is_some() {
            return;
        }
        if purpose == Purpose::Picture && self.target == Target::Everything {
            self.capture_everything(cx);
            return;
        }
        let monitors = self.system.screen.monitors();
        let Some(desktop) = around(&monitors) else { return };
        self.front = self.system.screen.front_title();
        let shot = self.system.screen.capture(desktop);
        let Some(shot) = Self::report(shot, cx) else {
            cx.emit(StudioEvent::PickingEnded(PickingEnd::Cancelled));
            return;
        };
        tracing::info!("captured {} x {}", desktop.width, desktop.height);
        let moments = purpose == Purpose::Moments;
        let again = std::mem::take(&mut self.again);
        let source = match self.source_of(purpose) {
            _ if moments => Source::Region,
            _ if again => self.taken_as,
            // a tab cannot be pointed at on the screen
            Source::Tab => Source::Monitor,
            source => source,
        };
        let windows = self.system.screen.windows();
        tracing::info!("{} windows", windows.len());
        let picking = Picking { purpose, source, shot: Arc::new(shot), monitors, windows };
        let known = if moments || again { None } else { self.known_target(&picking) };
        if purpose == Purpose::Picture {
            self.taken_as = source;
        }
        self.picking = Some(picking.clone());
        match known {
            Some(area) => self.take(area, false, cx),
            None => cx.emit(StudioEvent::PickingStarted(picking)),
        }
    }

    /// Gives the picking up for a list with small pictures of the same things.
    /// With `part`, it is that app, to choose a part of it.
    pub fn see_previews(&mut self, source: Source, part: Option<Program>, cx: &mut Context<'_, Self>) {
        if self.picking.take().is_some() {
            self.follow_escape();
            cx.emit(StudioEvent::PickingEnded(PickingEnd::Replaced));
            cx.emit(StudioEvent::PreviewsWanted(source, part));
        }
    }

    /// What is free on the disk of the videos, and for how many minutes that is enough. `None` while there is plenty, and when
    /// nobody knows.
    #[must_use]
    pub fn little_room(&self) -> Option<(u64, u64)> {
        const PLENTY: u64 = 2_000_000_000;
        let free = self.system.library.free(self.video_folder()).filter(|free| *free < PLENTY)?;
        // one that is full already is told when the recording is about to begin
        if health::disk(Some(free), 0) == Disk::Full {
            return None;
        }
        let area = self.system.screen.monitors().first().map_or((1920, 1080), |m| (m.area.width, m.area.height));
        let second = u64::from(health::bits_per_second(area.0, area.1, self.settings.fps)) / 8;
        // it is copied once when it is completed
        Some((free, free / 2 / second.max(1) / 60))
    }

    /// Puts a text where it can be pasted.
    pub fn copy_text(&mut self, text: &str, cx: &mut Context<'_, Self>) {
        let (clipboard, text) = (self.system.clipboard.clone(), text.to_owned());
        Self::work(
            cx,
            move || clipboard.put_text(&text),
            |_, done, cx| {
                Self::report(done, cx);
            },
        );
    }

    /// Opens the settings of the system in which the camera is allowed.
    pub fn open_camera_privacy(&mut self, cx: &mut Context<'_, Self>) {
        let files = self.system.files.clone();
        Self::work(
            cx,
            move || files.open_camera_privacy(),
            |_, done, cx| {
                Self::report(done, cx);
            },
        );
    }

    /// The area when nothing is left to pick.
    fn known_target(&self, picking: &Picking) -> Option<Area> {
        match self.target {
            Target::Monitor(id) => picking.monitors.iter().find(|m| m.id == id).map(|m| m.area),
            Target::FrontWindow => picking.windows.first().copied(),
            Target::LastRegion => self.settings.last_region.map(Area::from),
            Target::Pick | Target::Everything => {
                let only = picking.monitors.first().filter(|_| picking.monitors.len() == 1);
                only.filter(|_| picking.source == Source::Monitor).map(|m| m.area)
            }
        }
    }

    /// Whether something covers the screen that Escape takes away: a choice, a count, or a recording that has not begun.
    fn is_in_the_way(&self) -> bool {
        let session = &self.recording.session;
        let prepared = session.is_idle() || session.countdown(Instant::now()).is_some();
        self.counting.is_some() || self.picking.is_some() || self.recording.plan.is_some() && prepared
    }

    /// Escape is heard from every window as long as something is in the way: there is always a way out.
    fn follow_escape(&mut self) {
        let wanted = self.is_in_the_way();
        if std::mem::replace(&mut self.hears_escape, wanted) != wanted {
            self.shell.hear_escape(wanted);
        }
    }

    fn escape(&mut self, cx: &mut Context<'_, Self>) {
        if self.counting.is_some() {
            self.end_count(cx);
        } else if self.picking.is_some() {
            self.cancel_picking(cx);
        } else if self.is_in_the_way() {
            self.stop_recording(cx);
        }
    }

    /// Gives the picture up before its count is over.
    fn end_count(&mut self, cx: &mut Context<'_, Self>) {
        if self.counting.take().is_some() {
            self.waiting = None;
            self.follow_escape();
            cx.emit(StudioEvent::CountGivenUp);
        }
    }

    /// Every monitor in one picture.
    pub fn capture_everything(&mut self, cx: &mut Context<'_, Self>) {
        self.front = self.system.screen.front_title();
        if let Some(desktop) = around(&self.system.screen.monitors()) {
            self.shoot(desktop, cx);
        }
    }

    /// All of one monitor.
    pub fn capture_monitor(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        self.front = self.system.screen.front_title();
        self.shoot(area, cx);
    }

    pub fn capture_last_region(&mut self, cx: &mut Context<'_, Self>) {
        // its monitor may have been unplugged since
        let there = self.system.screen.monitors();
        let last = self.settings.last_region.filter(|region| {
            let area = Area::from(*region);
            there.iter().any(|monitor| area.within(monitor.area).is_some())
        });
        let Some(region) = last else {
            self.begin(Purpose::Picture, cx);
            return;
        };
        self.front = self.system.screen.front_title();
        self.shoot(region.into(), cx);
    }

    /// Takes a picture of `area` as it is after the delay that is set. The person sees the count in the meantime.
    fn shoot(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        let delay = self.settings.delay;
        if delay == 0 {
            self.shoot_now(area, cx);
            return;
        }
        self.counting = Some(cx.spawn(async move |this, cx| {
            for left in (1..=delay).rev() {
                let told = this.update(cx, |studio, cx| {
                    studio.waiting = Some(Waiting { left, area });
                    studio.cue(Cue::Tick);
                    cx.emit(StudioEvent::WaitingChanged);
                });
                if told.is_err() {
                    return;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
            let _ = this.update(cx, |studio, cx| {
                studio.waiting = None;
                cx.emit(StudioEvent::WaitingChanged);
                studio.shoot_now(area, cx);
                // last: this ends the task that runs here
                studio.counting = None;
                studio.follow_escape();
            });
        }));
        self.follow_escape();
    }

    /// The whole desktop is taken, so the frame can still be pulled over more of it.
    fn shoot_now(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        let Some(desktop) = around(&self.system.screen.monitors()) else { return };
        let shot = self.system.screen.capture(desktop);
        match Self::report(shot, cx) {
            Some(shot) => self.keep_picture(&Arc::new(shot), area, cx),
            None => cx.emit(StudioEvent::PickingEnded(PickingEnd::Cancelled)),
        }
    }

    /// Looks whether the microphone can be heard, so that it is told before a recording and not after it.
    pub fn check_microphone(&mut self, cx: &mut Context<'_, Self>) {
        if !self.settings.microphone {
            return;
        }
        let (microphone, chosen) = (self.system.microphone.clone(), self.chosen_microphone());
        Self::work(
            cx,
            move || microphone.problem(chosen.as_deref()),
            |studio, problem, cx| {
                if let Some(problem) = &problem {
                    tracing::warn!("microphone: {problem}");
                }
                if std::mem::replace(&mut studio.mute, problem.is_some()) != problem.is_some() {
                    cx.emit(StudioEvent::SettingsChanged);
                    cx.emit(StudioEvent::RecordingChanged);
                }
            },
        );
    }

    fn chosen_microphone(&self) -> Option<String> {
        Some(self.settings.microphone_id.clone()).filter(|id| !id.is_empty())
    }

    /// Takes another microphone; empty for the one the system uses.
    pub fn choose_microphone(&mut self, id: String, cx: &mut Context<'_, Self>) {
        self.change_settings(|settings| settings.microphone_id = id, cx);
        self.check_microphone(cx);
    }

    /// Whether a microphone is wanted that cannot be heard.
    #[must_use]
    pub fn is_mute(&self) -> bool {
        self.settings.microphone && self.mute
    }

    /// The count before a picture, while it runs.
    #[must_use]
    pub fn waiting(&self) -> Option<Waiting> {
        self.waiting
    }

    /// The answer of the picking screen, in desktop pixels.
    pub fn picked(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        self.take(area, true, cx);
    }

    /// Takes every monitor at once, as the picking screen offers.
    pub fn picked_everything(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(desktop) = self.picking.as_ref().and_then(|picking| around(&picking.monitors)) {
            self.take(desktop, false, cx);
        }
    }

    /// `by_hand`: the area was drawn, so it is offered again as the last region.
    fn take(&mut self, area: Area, by_hand: bool, cx: &mut Context<'_, Self>) {
        let Some(picking) = self.picking.take() else { return };
        if by_hand && picking.windows.contains(&area) {
            // the file is named after the window that was chosen, and not after the one that was in front before
            let programs = self.system.screen.programs();
            self.front =
                programs.into_iter().find(|program| program.area == area).map(|p| p.title).or(self.front.take());
        }
        let delayed = self.settings.delay > 0;
        let moments = picking.purpose == Purpose::Moments;
        // nothing comes in place of the picking screen when only the choice was wanted
        let counting = delayed && picking.purpose == Purpose::Picture || moments;
        cx.emit(StudioEvent::PickingEnded(if counting { PickingEnd::Counting } else { PickingEnd::Replaced }));
        if by_hand && !moments {
            self.settings.last_region = Some(area.into());
            self.save_settings(cx);
        }
        match picking.purpose {
            Purpose::Picture if delayed => self.shoot(area, cx),
            Purpose::Picture => self.keep_picture(&picking.shot, area, cx),
            Purpose::Moments => self.change_settings(|settings| settings.replay_area = Some(area.into()), cx),
            Purpose::Video => {
                self.prepare_recording(area, &picking.monitors, cx);
                // with a delay nothing else has to be pressed
                if delayed {
                    self.count_down(self.settings.delay, cx);
                }
            }
        }
    }

    /// Whether the last picture did not get to the disk. It is told until one does.
    #[must_use]
    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    #[must_use]
    pub fn is_picking(&self) -> bool {
        self.picking.is_some()
    }

    #[cfg(test)]
    pub fn set_target(&mut self, target: Target, cx: &mut Context<'_, Self>) {
        self.target = target;
        cx.emit(StudioEvent::SettingsChanged);
    }

    /// Changes the source; what was chosen of the old one means nothing for the new one.
    pub fn set_source(&mut self, purpose: Purpose, source: Source, cx: &mut Context<'_, Self>) {
        self.target = Target::Pick;
        self.change_settings(
            |settings| match purpose {
                Purpose::Picture => settings.picture_source = source,
                Purpose::Video | Purpose::Moments => settings.source = source,
            },
            cx,
        );
    }

    /// The picture that was just taken is not the right one: the choice is there again, of the same kind.
    pub fn take_again(&mut self, cx: &mut Context<'_, Self>) {
        self.again = true;
        self.begin(Purpose::Picture, cx);
        self.again = false;
    }

    /// Another kind was chosen while the picture was picked.
    pub const fn takes_as(&mut self, source: Source) {
        self.taken_as = source;
    }

    /// What is captured when nothing else is said.
    #[must_use]
    pub fn source_of(&self, purpose: Purpose) -> Source {
        match purpose {
            Purpose::Picture => self.settings.picture_source,
            Purpose::Video | Purpose::Moments => self.settings.source,
        }
    }

    pub fn cancel_picking(&mut self, cx: &mut Context<'_, Self>) {
        if self.picking.take().is_some() {
            cx.emit(StudioEvent::PickingEnded(PickingEnd::Cancelled));
        }
    }

    fn keep_picture(&mut self, shot: &Arc<Shot>, area: Area, cx: &mut Context<'_, Self>) {
        let Some(work) = Work::of_shot(shot.clone(), area, self.settings.picture_pointer) else {
            Self::report::<()>(Err(PortError::EmptyArea), cx);
            return;
        };
        self.cue(Cue::Shutter);
        // while something is recorded the tools would stand in the way of it
        let recording = !self.recording.session.is_idle();
        let after = if recording { AfterPicture::Save } else { self.settings.after_picture };
        let (edit, file) = match after {
            AfterPicture::Tools => (true, None),
            AfterPicture::Copy => {
                self.copy_work(&work, cx);
                (false, None)
            }
            // its card says it
            AfterPicture::Save => (false, Some(self.write_work(&work, false, cx))),
        };
        cx.emit(StudioEvent::Captured { work: Box::new(work), file, edit });
    }

    /// Opens a picture file to be marked up.
    pub fn open_picture(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        let (files, file) = (self.system.files.clone(), path.clone());
        Self::work(
            cx,
            move || read_work(&*files, &path),
            |_, work, cx| {
                if let Some(work) = Self::report(work, cx) {
                    let work = Box::new(work);
                    cx.emit(StudioEvent::Captured { work, file: Some(file), edit: true });
                }
            },
        );
    }

    pub fn copy_work(&mut self, work: &Work, cx: &mut Context<'_, Self>) {
        let (system, work, turn) = (self.system.clone(), work.clone(), self.copies.take());
        let job = move || {
            let picture = easel::render(&work, &*system.writer);
            turn.act(|| system.clipboard.put_picture(&picture))
        };
        Self::work(cx, job, |studio, copied, cx| {
            if Self::report(copied, cx).is_some() {
                Self::answer(studio.words().copied_no_file(), Next::Nothing, cx);
            }
        });
    }

    /// Writes a drawing to the file the person chose: with its layers, or as one flat picture. `then` hears whether it is there.
    pub fn save_work_as(
        &mut self,
        work: &Work,
        path: PathBuf,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(bool, &mut Context<'_, Self>) + 'static,
    ) {
        let (system, work) = (self.system.clone(), work.clone());
        let folder = path.parent().map_or_default(Path::to_owned);
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let job = move || {
            if library::is_layered(&path) {
                system.files.save_layers(&work, &path)
            } else {
                system.files.save_picture(&easel::render(&work, &*system.writer), &path)
            }
        };
        Self::work(cx, job, move |studio, saved, cx| {
            let saved = Self::report(saved, cx).is_some();
            if saved {
                Self::answer(studio.words().saved_as(&name), Next::Folder(folder), cx);
                studio.refresh_library(cx);
            }
            then(saved, cx);
        });
    }

    /// Where a new picture is kept when nobody gave it a name.
    #[must_use]
    pub fn picture_path(&self) -> PathBuf {
        self.new_path(if self.settings.jpeg { "jpg" } else { "png" })
    }

    /// Puts a drawing aside that was neither saved nor copied, with all that was drawn: the next picture needs its place.
    pub fn put_aside(&mut self, work: &Work, cx: &mut Context<'_, Self>) {
        let ending = format!("{}.{}", library::UNSAVED.trim_start_matches('.'), library::LAYERS);
        let path = self.new_path_in(Some(&self.places.aside), &ending);
        let (files, work) = (self.system.files.clone(), work.clone());
        Self::work(
            cx,
            move || files.save_layers(&work, &path),
            |studio, kept, cx| {
                if Self::report(kept, cx).is_some() {
                    Self::answer(studio.words().last_is_in_the_library(), Next::Nothing, cx);
                    studio.refresh_library(cx);
                }
            },
        );
    }

    /// A drawing that was put aside has a file of its own now.
    pub fn forget_put_aside(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        self.throw_away(vec![path], cx);
    }

    /// Writes the picture into the folder as a new file and says which.
    pub fn save_work(&mut self, work: &Work, cx: &mut Context<'_, Self>) -> PathBuf {
        self.write_work(work, true, cx)
    }

    /// `told`: it is said when it is there.
    fn write_work(&mut self, work: &Work, told: bool, cx: &mut Context<'_, Self>) -> PathBuf {
        let (system, work) = (self.system.clone(), work.clone());
        let path = self.new_path(if self.settings.jpeg { "jpg" } else { "png" });
        let file = path.clone();
        Self::work(
            cx,
            move || system.files.save_picture(&easel::render(&work, &*system.writer), &path),
            move |studio, saved, cx| match saved {
                Ok(()) => {
                    studio.unsaved = false;
                    if told {
                        let next = Next::Folder(studio.picture_folder().to_owned());
                        Self::answer(studio.words().picture_saved(), next, cx);
                    }
                    studio.refresh_library(cx);
                }
                Err(error) => {
                    studio.unsaved = true;
                    let text = format!("{error}. {}", studio.words().try_another_folder());
                    cx.emit(StudioEvent::Notice(Notice::NotSaved(text)));
                    cx.emit(StudioEvent::LibraryChanged);
                }
            },
        );
        file
    }

    // ---- recording ----

    fn prepare_recording(&mut self, area: Area, monitors: &[Monitor], cx: &mut Context<'_, Self>) {
        let Some((monitor, area)) = self.recordable(area, monitors) else {
            Self::report::<()>(Err(PortError::EmptyArea), cx);
            return;
        };
        let mut plan = self.plan_for(monitor, area, 0);
        if let Some(app) = self.app_at(monitor, area) {
            // the whole of it, also what lies beyond the edge of the screen
            (plan.app, plan.area) = (Some(app), app.frame);
        }
        self.recording.plan = Some(plan);
        self.check_microphone(cx);
        cx.emit(StudioEvent::RecordingChanged);
    }

    /// What can be recorded of a region, and the monitor with most of it: all of it that lies on the desktop, or only the part on
    /// that monitor where the system cannot put several together.
    fn recordable(&self, area: Area, monitors: &[Monitor]) -> Option<(Monitor, Area)> {
        let (monitor, part) = largest(area, monitors)?;
        let wide = self.system.capabilities.wide_regions.is_ready();
        let whole = around(monitors).filter(|_| wide).and_then(|desktop| area.within(desktop));
        Some((monitor, whole.unwrap_or(part)))
    }

    /// How far the area of a recording can reach that has not begun.
    #[must_use]
    pub fn recording_room(&self) -> Option<Area> {
        let plan = self.recording.plan.as_ref()?;
        if let Some(app) = plan.app {
            return Some(app.frame);
        }
        let wide = self.system.capabilities.wide_regions.is_ready();
        let desktop = wide.then(|| around(&self.system.screen.monitors())).flatten();
        Some(desktop.unwrap_or(plan.monitor.area))
    }

    /// The program whose window was chosen, when a window was asked for and not a place on the screen.
    fn app_at(&self, monitor: Monitor, area: Area) -> Option<Host> {
        if self.settings.source != Source::Window && self.target != Target::FrontWindow {
            return None;
        }
        let programs = self.system.screen.programs();
        let chosen = programs.into_iter().find(|program| {
            program.area == area
                || program.area.within(monitor.area).is_some_and(|seen| Some(seen) == area.within(monitor.area))
        })?;
        let part = Part::new(chosen.area, chosen.area)?;
        Some(Host { window: chosen.window, process: chosen.process, frame: chosen.area, part, own_sound: true })
    }

    fn plan_for(&self, monitor: Monitor, area: Area, video_bps: u32) -> RecordPlan {
        let (path, fps, extras) = (self.new_path("mp4"), self.settings.fps, self.settings.extras());
        RecordPlan {
            monitor,
            area,
            app: None,
            path,
            fps,
            video_bps,
            extras,
            keys_place: self.settings.keys_place,
            keys_look: self.settings.keys_look,
            own_keys: Deed::ALL.iter().map(|deed| hotkey_text(self.settings.hotkeys.get(*deed))).collect(),
            microphone: self.chosen_microphone(),
            theme: self.settings.theme.clone(),
            appearance: self.settings.appearance,
            language: self.settings.language,
        }
    }

    /// Changes the area of a recording that has not begun.
    pub fn reframe_recording(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        if !self.recording.session.is_idle() {
            return;
        }
        let Some(bounds) = self.recording_room() else { return };
        let monitors = self.system.screen.monitors();
        if let Some((plan, area)) = self.recording.plan.as_mut().zip(area.within(bounds)) {
            if let Some(app) = plan.app.as_mut() {
                app.part = Part::new(area, bounds).unwrap_or(app.part);
            } else {
                // a place between the monitors shows nothing
                let Some((monitor, _)) = largest(area, &monitors) else { return };
                plan.monitor = monitor;
            }
            plan.area = area;
            cx.emit(StudioEvent::RecordingChanged);
        }
    }

    /// Lets go of what was about to be recorded, and asks for something of another kind.
    pub fn pick_another(&mut self, source: Source, cx: &mut Context<'_, Self>) {
        if self.recording.session.is_idle() {
            self.recording = Recording::default();
            self.set_source(Purpose::Video, source, cx);
            if source == Source::Tab {
                // there is nothing to point at on the screen: the browser is chosen, and the tab in it
                cx.emit(StudioEvent::PreviewsWanted(source, None));
            } else {
                self.begin(Purpose::Video, cx);
            }
            cx.emit(StudioEvent::RecordingChanged);
        }
    }

    /// Starts the prepared recording. With a delay it has started by itself.
    pub fn start_recording(&mut self, cx: &mut Context<'_, Self>) {
        if self.recording.session.countdown(Instant::now()).is_some() {
            let effect = self.recording.session.hurry(Instant::now());
            self.follow(effect, cx);
            return;
        }
        self.count_down(0, cx);
    }

    fn count_down(&mut self, seconds: u64, cx: &mut Context<'_, Self>) {
        if self.recording.plan.is_some() {
            let countdown = Duration::from_secs(seconds);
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

    /// Ends the recording and moves what was recorded to the bin.
    pub fn throw_recording_away(&mut self, cx: &mut Context<'_, Self>) {
        self.recording.thrown = true;
        self.stop_recording(cx);
    }

    /// Throws away what was recorded so far, and records the same from the beginning.
    pub fn start_again(&mut self, cx: &mut Context<'_, Self>) {
        self.recording.again = true;
        self.throw_recording_away(cx);
    }

    /// Does what the state of the recording asks for. Every change of the state ends here.
    fn follow(&mut self, effect: Effect, cx: &mut Context<'_, Self>) {
        self.keep_own_windows_out();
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
        self.show_menus(cx);
        self.show_in_tray();
        cx.emit(StudioEvent::RecordingChanged);
    }

    /// The bar and the other windows are not in the video, and other programs can take pictures of them as soon as it is over.
    fn keep_own_windows_out(&mut self) {
        // a tab comes from the browser, which sees none of them
        let screen = !self.recording.session.is_idle() && !self.records_tab();
        let records = screen || self.settings.replay;
        if std::mem::replace(&mut self.kept_out, records) != records {
            self.system.own_windows.set_recorded(records);
        }
    }

    fn open_take(&mut self, cx: &mut Context<'_, Self>) {
        let Some(mut plan) = self.recording.plan.clone() else { return };
        let region = plan.app.is_none() && self.recording.browser.is_none();
        self.settings.last_recorded = region.then(|| plan.area.into());
        self.save_settings(cx);
        // both can be changed in the bar until the start
        (plan.extras, plan.fps) = (self.wanted_extras(), self.settings.fps);
        plan.video_bps = health::bits_per_second(plan.area.width, plan.area.height, plan.fps);
        let (browser, tabs) = (self.recording.browser.clone(), self.system.tabs.clone());
        // a tab comes from the browser as one video
        let edit = self.settings.edit_first && browser.is_none();
        if edit {
            plan.path = self.new_path("");
            if let Some(name) = plan.path.file_name().map(ToOwned::to_owned) {
                plan.path = self.video_folder().join(name);
            }
        }
        let (recorder, library, speaker) = (self.system.recorder.clone(), self.system.library.clone(), self.speaker());
        Self::work(
            cx,
            move || {
                let free = plan.path.parent().and_then(|folder| library.free(folder));
                if health::disk(free, 0) == Disk::Full {
                    return Err(PortError::NoRoom);
                }
                // to its end: the recording may hear what the machine plays
                if let Some(speaker) = speaker {
                    speaker.play(Cue::Start, true);
                }
                match browser {
                    Some(browser) => tabs.start(&browser, plan),
                    None if edit => recorder.start_to_edit(plan),
                    None => recorder.start(plan),
                }
            },
            |studio, take, cx| {
                let take = match take {
                    Err(PortError::NoRoom) => {
                        cx.emit(StudioEvent::Notice(Notice::Failed(studio.words().disk_is_full().to_owned())));
                        None
                    }
                    Err(error) => {
                        cx.emit(StudioEvent::NotStarted(error.to_string()));
                        None
                    }
                    Ok(take) => Some(take),
                };
                let Some(mut take) = take else {
                    studio.recording = Recording::default();
                    studio.follow(Effect::Nothing, cx);
                    return;
                };
                // the person may have paused or stopped while the encoder was opening
                take.pause(studio.recording.session.is_paused());
                studio.recording.take = Some(take);
                studio.follow_face(cx);
                let keys = studio.settings.keys_style();
                if let Some(take) = studio.recording.take.as_mut() {
                    take.style_keys(keys);
                }
                if studio.recording.hide {
                    studio.hide_app(true, cx);
                }
                if studio.recording.session == Session::Closing {
                    studio.close_take(cx);
                }
            },
        );
    }

    fn close_take(&mut self, cx: &mut Context<'_, Self>) {
        // still opening: `open_take` closes it as soon as it is there
        let Some(take) = self.recording.take.take() else { return };
        let (speaker, thrown, files) = (self.speaker(), self.recording.thrown, self.system.files.clone());
        let (library, settings) = (self.system.library.clone(), self.settings.clone());
        let tab = self.recording.tab.as_ref().filter(|_| settings.naming == Naming::WindowAndTime).map(|(_, title)| {
            let time = self.recording.plan.as_ref().and_then(|plan| plan.path.file_stem()).unwrap_or_default();
            format!("{} {}", title.chars().take(LONGEST_TITLE).collect::<String>(), time.to_string_lossy())
        });
        let job = move || {
            let report = take.finish()?;
            if thrown {
                files.discard(&report.path)?;
                return Ok(None);
            }
            if let Some(speaker) = speaker {
                speaker.play(Cue::Stop, false);
            }
            let mut report = report;
            if let Some(name) = tab {
                // a name that cannot be had is no reason to lose the video
                report.path = library.rename(&report.path, &name).unwrap_or(report.path);
            }
            if report.path.is_dir() {
                let file = Project::file(&report.path);
                if let Some(mut project) = library.read_text(&file).ok().and_then(|text| Project::from_text(&text)) {
                    project.show_as(&settings);
                    library.save_text(&file, &project.to_text())?;
                }
            }
            Ok(Some(report))
        };
        Self::work(cx, job, |studio, report, cx| {
            let last = std::mem::take(&mut studio.recording);
            if last.again && last.plan.is_some() {
                // a fault is told all the same; the new recording begins with a file of its own
                Self::report(report, cx);
                let plan = last.plan.map(|plan| RecordPlan { path: studio.new_path("mp4"), ..plan });
                studio.recording = Recording { plan, browser: last.browser, hide: last.hide, ..Recording::default() };
                studio.follow(Effect::Nothing, cx);
                studio.count_down(0, cx);
                return;
            }
            studio.let_camera_go();
            if let (Err(PortError::NoTab), Some(browser)) = (&report, last.browser) {
                studio.follow(Effect::Nothing, cx);
                cx.emit(StudioEvent::NoTab(browser));
                return;
            }
            if let Some(report) = Self::report(report, cx).flatten() {
                Self::tell_problems(&report, cx);
                studio.keep_marks(&report.path, report.marks.clone(), cx);
                cx.emit(if report.path.is_dir() {
                    StudioEvent::RecordedToEdit(report.path)
                } else {
                    StudioEvent::Recorded(report.path)
                });
            }
            studio.refresh_library(cx);
            studio.follow(Effect::Nothing, cx);
        });
    }

    /// The speaker, unless the person wants it quiet.
    fn speaker(&self) -> Option<Arc<dyn Speaker>> {
        self.settings.sounds.then(|| self.system.speaker.clone())
    }

    fn cue(&self, cue: Cue) {
        // a recording would hear it
        let heard = self.recording.take.is_some() && self.settings.system_sound;
        if let Some(speaker) = self.speaker().filter(|_| !heard) {
            speaker.play(cue, false);
        }
    }

    fn tell_problems(report: &Report, cx: &mut Context<'_, Self>) {
        for problem in &report.problems {
            cx.emit(StudioEvent::Notice(Notice::Failed(problem.clone())));
        }
    }

    // ---- finished videos ----

    #[cfg(test)]
    pub fn was_marked(&mut self, video: &Path, marks: Vec<Duration>, cx: &Context<'_, Self>) {
        self.keep_marks(video, marks, cx);
    }

    /// They are found again when the app was closed in between.
    fn keep_marks(&mut self, video: &Path, marks: Vec<Duration>, cx: &Context<'_, Self>) {
        if !marks.is_empty() && !video.is_dir() {
            let (library, file, text) = (self.system.library.clone(), self.places.marks_of(video), as_events(&marks));
            let keep = async move {
                if let Err(error) = library.save_text(&file, &text) {
                    tracing::warn!("the marks were not kept: {error}");
                }
            };
            cx.background_executor().spawn(keep).detach();
        }
        self.marked.insert(video.to_owned(), marks);
    }

    /// The moments that were marked while this video was recorded.
    #[must_use]
    pub fn marked_in(&self, path: &Path) -> &[Duration] {
        self.marked.get(path).map_or(&[], Vec::as_slice)
    }

    /// Reads a video and `count` pictures spread over it, for the strip on which it is trimmed. `then` gets `None` for a file
    /// that cannot be read.
    pub fn read_film(
        &mut self,
        path: PathBuf,
        count: u32,
        height: u32,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(&mut Self, Option<(Film, Vec<Bitmap>)>, &mut Context<'_, Self>) + 'static,
    ) {
        let (films, library) = (self.system.films.clone(), self.system.library.clone());
        let (video, noted) = (path.clone(), self.places.marks_of(&path));
        let job = move || {
            let film = films.open(&path)?;
            let moments: Vec<Duration> = (0..count).map(|i| film.length * i / count.max(1)).collect();
            Ok((film, films.pictures(&path, &moments, height)?, read_marks(&*library, &noted)))
        };
        Self::work(cx, job, |studio, read, cx| {
            let read = Self::report(read, cx).map(|(film, pictures, marks)| {
                studio.marked.entry(video).or_insert(marks);
                (film, pictures)
            });
            then(studio, read, cx);
        });
    }

    /// Opens several files in their order, each in a tab of its own. One that cannot be read is told, and the others open all the same.
    pub fn open_all(&mut self, paths: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        enum Ready {
            Picture(Box<Work>, PathBuf),
            Video(PathBuf),
        }
        let system = self.system.clone();
        let jobs: Vec<Box<dyn FnOnce() -> PortResult<Ready> + Send>> = paths
            .into_iter()
            .map(|path| -> Box<dyn FnOnce() -> PortResult<Ready> + Send> {
                if library::kind_of_file(&path) == Some(Kind::Video) {
                    let make = self.project_of(path);
                    return Box::new(move || make().map(Ready::Video));
                }
                let files = system.files.clone();
                Box::new(move || Ok(Ready::Picture(Box::new(read_work(&*files, &path)?), path)))
            })
            .collect();
        cx.spawn(async move |studio, cx| {
            for job in jobs {
                let ready = cx.background_executor().spawn(async move { job() }).await;
                let told = studio.update(cx, |_, cx| match Self::report(ready, cx) {
                    Some(Ready::Picture(work, file)) => {
                        cx.emit(StudioEvent::Captured { work, file: Some(file), edit: true });
                    }
                    Some(Ready::Video(folder)) => cx.emit(StudioEvent::ReadyToEdit(folder)),
                    None => {}
                });
                if told.is_err() {
                    return;
                }
            }
            let _ = studio.update(cx, Self::refresh_library);
        })
        .detach();
    }

    /// Makes a finished video ready to be edited, wherever it comes from. The file itself is not touched: what is done with it is
    /// kept in a folder beside the recordings, and one that was begun before is gone on with.
    pub fn edit_video(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        let job = self.project_of(path);
        Self::work(cx, job, |studio, folder, cx| {
            if let Some(folder) = Self::report(folder, cx) {
                cx.emit(StudioEvent::ReadyToEdit(folder));
                studio.refresh_library(cx);
            }
        });
    }

    /// Finds the folder in which this video is edited, or begins one. It waits for a disk.
    fn project_of(&self, path: PathBuf) -> impl FnOnce() -> PortResult<PathBuf> + Send + use<> {
        let (films, library) = (self.system.films.clone(), self.system.library.clone());
        let videos = self.video_folder().to_owned();
        let (known, noted) = (self.marked_in(&path).to_vec(), self.places.marks_of(&path));
        move || {
            let projects = library.all(std::slice::from_ref(&videos)).into_iter();
            let begun = projects.filter(|entry| entry.kind == Kind::Project).map(|entry| entry.path).find(|folder| {
                let text = library.read_text(&Project::file(folder)).ok();
                text.and_then(|text| Project::from_text(&text))
                    .is_some_and(|project| project.source.as_ref() == Some(&path))
            });
            if let Some(folder) = begun {
                return Ok(folder);
            }
            let film = films.open(&path)?;
            let fps = films.rate(&path).unwrap_or(USUAL_RATE);
            let length = arrodes_core::project::millis(film.length);
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let project = Project::of_video(path, (film.width, film.height), fps, length);
            let folder = library.free_path(&videos, &name, "");
            library.save_text(&Project::file(&folder), &project.to_text())?;
            let marks = if known.is_empty() { read_marks(&*library, &noted) } else { known };
            if !marks.is_empty() {
                library.save_text(&folder.join(EVENTS), &as_events(&marks))?;
            }
            Ok(folder)
        }
    }

    /// Keeps a recording once more beside itself, the way it is edited now.
    pub fn copy_project(&mut self, folder: PathBuf, project: Project, cx: &mut Context<'_, Self>) {
        let library = self.system.library.clone();
        let job = move || -> PortResult<PathBuf> {
            let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let to = library.free_path(folder.parent().unwrap_or(&folder), &name, "");
            library.copy_folder(&folder, &to)?;
            library.save_text(&Project::file(&to), &project.to_text())?;
            Ok(to)
        };
        Self::work(cx, job, |studio, copy, cx| {
            if let Some(copy) = Self::report(copy, cx) {
                let name = copy.file_name().unwrap_or_default().to_string_lossy().into_owned();
                Self::answer(studio.words().copy_saved(&name), Next::Nothing, cx);
                studio.refresh_library(cx);
            }
        });
    }

    /// Tells `then` the rate a video was recorded at, when that can be known.
    pub fn read_rate(
        &mut self,
        path: PathBuf,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(u32, &mut Context<'_, Self>) + 'static,
    ) {
        let films = self.system.films.clone();
        Self::work(
            cx,
            move || films.rate(&path),
            |_, rate, cx| {
                if let Some(rate) = rate {
                    then(rate, cx);
                }
            },
        );
    }

    // ---- the last moments ----

    /// The monitor and the part of it the last moments are kept of. What was chosen may be gone, as with an unplugged monitor.
    #[must_use]
    pub fn replay_place(&self) -> Option<(Monitor, Area)> {
        let monitors = self.system.screen.monitors();
        let chosen = self.settings.replay_area.map(Area::from).and_then(|area| self.recordable(area, &monitors));
        let main = || monitors.iter().find(|monitor| monitor.primary).or(monitors.first());
        chosen.or_else(|| main().map(|monitor| (*monitor, monitor.area)))
    }

    /// The seconds that could be saved now: less than was asked for as long as it has not run for that time.
    #[must_use]
    pub fn kept(&self) -> Option<u64> {
        self.kept_since.map(|since| since.elapsed().as_secs().min(self.settings.replay_seconds))
    }

    /// The tray shows whenever the screen is being recorded, also for the last moments.
    fn show_in_tray(&mut self) {
        let recorded = self.recording.session.recorded(Instant::now());
        self.shell.set_state(match recorded {
            Some(_) => TrayState::Recording,
            None if self.settings.replay => TrayState::Keeping,
            None => TrayState::Waiting,
        });
        if let Some(length) = recorded {
            let seconds = length.as_secs();
            let title = self.words().recording_for(&format!("{}:{:02}", seconds / 60, seconds % 60));
            self.shell.tell_recorded(&title);
        }
    }

    /// Gives the tray its menus again when what they say has changed: the language, a hotkey, or whether it is paused.
    fn show_menus(&mut self, cx: &mut Context<'_, Self>) {
        let menus = self.words().tray(&self.settings, self.recording.session.is_paused(), self.calls_in_tray());
        if menus != self.menus {
            self.menus = menus.clone();
            let shown = self.shell.set_menus(menus);
            Self::report(shown, cx);
        }
    }

    /// Starts or stops keeping, whatever the settings now ask for.
    fn follow_replay_setting(&mut self, cx: &mut Context<'_, Self>) {
        self.show_in_tray();
        self.kept_since = None;
        // the old one is closed on a thread of its own: it waits for its files
        if let Some(old) = self.replay.take() {
            cx.background_executor().spawn(async move { drop(old) }).detach();
        }
        if !self.settings.replay {
            return;
        }
        let Some((monitor, area)) = self.replay_place() else { return };
        let (recorder, keep) = (self.system.recorder.clone(), self.settings.replay_length());
        let asked = self.settings.clone();
        let plan = self.plan_for(monitor, area, REPLAY_BPS);
        let plan = RecordPlan { fps: plan.fps.min(REPLAY_FPS), ..plan };
        Self::work(
            cx,
            move || recorder.keep(plan, keep),
            move |studio, replay, cx| {
                if let Some(replay) = Self::report(replay, cx) {
                    let now = &studio.settings;
                    let same = (now.replay_seconds, now.replay_area) == (asked.replay_seconds, asked.replay_area);
                    if now.replay && same {
                        studio.replay = Some(replay);
                        studio.kept_since = Some(Instant::now());
                    }
                }
                cx.emit(StudioEvent::SettingsChanged);
            },
        );
    }

    /// Saves the last moments; keeping goes on.
    pub fn save_replay(&mut self, cx: &mut Context<'_, Self>) {
        let Some(mut replay) = self.replay.take() else {
            cx.emit(StudioEvent::ReplayWanted);
            return;
        };
        let (length, path) = (self.settings.replay_length(), self.new_path("mp4"));
        let job = move || {
            let saved = replay.save(length, &path);
            (replay, saved)
        };
        Self::work(cx, job, |studio, (replay, saved), cx| {
            if studio.settings.replay && studio.replay.is_none() {
                studio.replay = Some(replay);
            }
            if let Some(report) = Self::report(saved, cx) {
                Self::tell_problems(&report, cx);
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
        let Some(guard) = Self::report(guard, cx) else { return };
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
        // the keys of this app, such as the one that ends the steps, are not part of the way to the bug
        if let Action::Shortcut(pressed) = &action {
            if Deed::ALL.into_iter().any(|deed| hotkey_text(self.settings.hotkeys.get(deed)) == *pressed) {
                return;
            }
        }
        let place = match action {
            Action::Click { at, .. } => at,
            Action::Shortcut(_) | Action::Typing => self.system.screen.pointer(),
        };
        let point = Area { left: place.0, top: place.1, width: 1, height: 1 };
        let monitors = self.system.screen.monitors();
        let Some(area) = monitors.iter().map(|m| m.area).find(|area| point.within(*area).is_some()) else { return };
        let shot = self.system.screen.capture(area);
        if let Some(shot) = Self::report(shot, cx) {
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

    /// Copies the text of the steps.
    pub fn copy_steps(&mut self, with_machine: bool, cx: &mut Context<'_, Self>) {
        let (clipboard, text, turn) =
            (self.system.clipboard.clone(), self.steps_text(with_machine), self.copies.take());
        let said = self.words().copied_text();
        Self::work(
            cx,
            move || turn.act(|| clipboard.put_text(&text)),
            move |_, copied, cx| {
                if Self::report(copied, cx).is_some() {
                    Self::answer(said, Next::Nothing, cx);
                }
            },
        );
    }

    /// Writes the text and the pictures into a folder of their own.
    pub fn save_steps(&mut self, with_machine: bool, cx: &mut Context<'_, Self>) {
        let machine = with_machine.then_some(self.places.machine.as_str());
        let text = self.steps.markdown(self.settings.language, true, machine);
        let (steps, system, folder) = (self.steps.clone(), self.system.clone(), self.new_path(""));
        let job = move || {
            for (i, step) in steps.all().iter().enumerate() {
                system.files.save_picture(&step.picture.open(), &folder.join(Steps::picture_name(i)))?;
            }
            system.library.save_text(&folder.join(library::STEPS_FILE), &text)
        };
        Self::work(cx, job, |studio, saved, cx| {
            if Self::report(saved, cx).is_some() {
                Self::answer(studio.words().steps_saved(), Next::Folder(studio.picture_folder().to_owned()), cx);
                studio.refresh_library(cx);
            }
        });
    }

    // ---- library ----

    /// What everything the app has made takes on the disk. It takes a moment.
    pub fn space(&self, cx: &Context<'_, Self>) -> Task<Space> {
        let (library, entries, folder) =
            (self.system.library.clone(), self.entries.clone(), self.video_folder().to_owned());
        cx.background_executor().spawn(async move {
            let parts = |folder: &Path| {
                let names = [SCREEN, CAMERA, MICROPHONE, SYSTEM, EVENTS];
                names.iter().map(|name| library.size(&folder.join(name))).sum::<u64>()
            };
            let mut space = Space { free: library.free(&folder), ..Space::default() };
            for entry in entries {
                let project = entry.kind == Kind::Project;
                let bytes = if project { parts(&entry.path) } else { library.size(&entry.path) };
                space.used += bytes;
                if entry.kind == Kind::Picture {
                    space.pictures += bytes;
                }
                let exported = || {
                    let text = library.read_text(&Project::file(&entry.path)).ok();
                    text.and_then(|text| Project::from_text(&text)).is_some_and(|project| project.exported)
                };
                let old = || entry.changed.elapsed().is_ok_and(|age| age > OLD);
                let heap = if project && exported() {
                    &mut space.tracks
                } else if entry.kind == Kind::Video && old() {
                    &mut space.old
                } else {
                    continue;
                };
                heap.0.push(entry.path);
                heap.1 += bytes;
            }
            space
        })
    }

    /// Gives a file another name.
    pub fn rename(&mut self, path: PathBuf, name: String, cx: &mut Context<'_, Self>) {
        let library = self.system.library.clone();
        let (known, noted, from) = (self.marked_in(&path).to_vec(), self.places.marks_of(&path), path.clone());
        let job = move || {
            let marks = if known.is_empty() { read_marks(&*library, &noted) } else { known };
            library.rename(&path, &name).map(|path| (path, marks))
        };
        Self::work(cx, job, |studio, renamed, cx| {
            if let Some((path, marks)) = Self::report(renamed, cx) {
                cx.emit(StudioEvent::Renamed { from, to: path.clone() });
                studio.keep_marks(&path, marks, cx);
            }
            studio.refresh_library(cx);
        });
    }

    fn folders(&self) -> [PathBuf; 3] {
        [self.picture_folder().to_owned(), self.video_folder().to_owned(), self.places.aside.clone()]
    }

    pub fn refresh_library(&mut self, cx: &mut Context<'_, Self>) {
        let folders = self.folders();
        let library = self.system.library.clone();
        Self::work(
            cx,
            move || library.all(&folders),
            |studio, entries, cx| {
                studio.entries = entries;
                // what is on its way to the bin is not shown again
                let leaving: Vec<&PathBuf> = studio.leaving.iter().flat_map(|(paths, _)| paths).collect();
                studio.entries.retain(|entry| !leaving.contains(&&entry.path));
                cx.emit(StudioEvent::LibraryChanged);
            },
        );
    }

    /// Makes videos of the recordings that a crash has cut off. Only at the start of the app: later such a file may be the
    /// recording that runs. One with nothing in it goes to the bin.
    fn rescue_cut_off(&mut self, cx: &mut Context<'_, Self>) {
        let system = self.system.clone();
        let folder = self.video_folder().to_owned();
        let job = move || -> PortResult<Vec<PathBuf>> {
            let mut rescued = Vec::new();
            for cut_off in system.library.cut_off(&folder) {
                if let Some(folder) =
                    cut_off.parent().filter(|_| cut_off.ends_with(format!("{}{SCREEN}", library::UNFINISHED)))
                {
                    match rescue_project(&system, &cut_off, folder) {
                        Ok(()) => rescued.push(folder.to_owned()),
                        Err(error) => {
                            tracing::warn!("a recording could not be rescued: {error}");
                            system.files.discard(folder)?;
                        }
                    }
                    continue;
                }
                let name = cut_off.file_stem().unwrap_or_default().to_string_lossy();
                let to = system.library.free_path(&folder, name.trim_start_matches(library::UNFINISHED), "mp4");
                match system.films.copy(&[&cut_off], &to) {
                    Ok(_) => {
                        rescued.push(to);
                        system.library.remove(&cut_off)?;
                    }
                    Err(error) => {
                        tracing::warn!("a video could not be rescued: {error}");
                        system.files.discard(&cut_off)?;
                    }
                }
            }
            Ok(rescued)
        };
        Self::work(cx, job, |studio, rescued, cx| {
            studio.rescued = Self::report(rescued, cx).unwrap_or_default();
            if let Some(last) = studio.rescued.last().cloned() {
                // the card tells of one; the others are marked in the library
                cx.emit(StudioEvent::Rescued(last));
                studio.refresh_library(cx);
            }
            studio.throw_away_outdated(cx);
        });
    }

    /// What was drawn and not saved when the app was cut off waits in the library.
    fn rescue_drawings(&self, cx: &mut Context<'_, Self>) {
        let (system, folder) = (self.system.clone(), self.places.aside.clone());
        let job = move || safety::rescue(&system, &folder);
        Self::work(cx, job, |studio, count, cx| {
            if count > 0 {
                Self::answer(studio.words().last_is_in_the_library(), Next::Nothing, cx);
                studio.refresh_library(cx);
            }
        });
    }

    /// For a drawing that is opened now.
    #[must_use]
    pub fn safety(&self) -> safety::Safety {
        safety::Safety::new(self.system.clone(), &self.places.aside)
    }

    #[must_use]
    pub const fn ends(&self) -> bool {
        self.ends
    }

    /// Where the main window was left, in pixels of the desktop.
    pub fn keep_home(&mut self, area: Area, cx: &mut Context<'_, Self>) {
        let now = Some(area.into());
        if self.settings.home_at != now {
            self.settings.home_at = now;
            self.save_settings(cx);
        }
    }

    /// Moves the files of the app that are older than the settings allow to the bin.
    fn throw_away_outdated(&mut self, cx: &mut Context<'_, Self>) {
        let (days, system, folders) = (self.settings.keep_days, self.system.clone(), self.folders());
        let job = move || {
            let old = library::outdated(&system.library.all(&folders), days, SystemTime::now());
            old.iter().try_for_each(|path| system.files.discard(path))
        };
        Self::work(cx, job, |studio, gone, cx| {
            Self::report(gone, cx);
            studio.refresh_library(cx);
        });
    }

    /// Copies one entry: a picture as a picture, anything else as a file.
    pub fn copy_entry(&mut self, entry: &Entry, cx: &mut Context<'_, Self>) {
        let (system, path, kind, turn) = (self.system.clone(), entry.path.clone(), entry.kind, self.copies.take());
        let job = move || {
            if kind == Kind::Picture {
                let picture = system.files.load_picture(&path)?;
                turn.act(|| system.clipboard.put_picture(&picture))
            } else {
                turn.act(|| system.clipboard.put_files(&[path]))
            }
        };
        Self::work(cx, job, |studio, copied, cx| {
            if Self::report(copied, cx).is_some() {
                Self::answer(studio.words().copied_files(1), Next::Nothing, cx);
            }
        });
    }

    /// Copies files as they are. `then` hears whether it worked.
    pub fn copy_files(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(bool, &mut Context<'_, Self>) + 'static,
    ) {
        let (system, count, turn) = (self.system.clone(), paths.len(), self.copies.take());
        Self::work(
            cx,
            move || {
                let paths = for_everybody(&*system.files, &paths)?;
                turn.act(|| system.clipboard.put_files(&paths))
            },
            move |studio, copied, cx| {
                let copied = Self::report(copied, cx).is_some();
                if copied {
                    Self::answer(studio.words().copied_files(count), Next::Nothing, cx);
                }
                then(copied, cx);
            },
        );
    }

    /// Copies entries: one as [`Self::copy_entry`] does, several as files.
    pub fn copy_entries(&mut self, entries: &[Entry], cx: &mut Context<'_, Self>) {
        if let [entry] = entries {
            self.copy_entry(entry, cx);
            return;
        }
        self.copy_files(entries.iter().map(|entry| entry.path.clone()).collect(), cx, |_, _| {});
    }

    /// Lets the person drop files into another program. Call it while the mouse button is held.
    pub fn drag_out(&mut self, paths: Vec<PathBuf>, picture: Option<Arc<Bitmap>>, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.dragging, true) {
            return;
        }
        let files = self.system.files.clone();
        cx.spawn(async move |this, cx| {
            // outside of any update: the windows are drawn while this waits
            let dropped = for_everybody(&*files, &paths).and_then(|paths| files.drag_out(&paths, picture.as_deref()));
            let _ = this.update(cx, |studio, cx| {
                studio.dragging = false;
                if Self::report(dropped, cx) == Some(true) {
                    cx.emit(StudioEvent::Dropped(paths));
                }
            });
        })
        .detach();
    }

    /// Takes files out of the library. They go to the bin of the system when the time to take them back is over.
    pub fn discard(&mut self, paths: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        self.entries.retain(|entry| !paths.contains(&entry.path));
        let count = paths.len();
        let going = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TAKE_BACK).await;
            let _ = this.update(cx, |studio, cx| {
                // the oldest goes first; this ends the task that runs here
                let (paths, _task) = studio.leaving.remove(0);
                studio.throw_away(paths, cx);
            });
        });
        self.leaving.push((paths, going));
        cx.emit(StudioEvent::LibraryChanged);
        Self::answer(self.words().thrown_away(count), Next::Undo, cx);
    }
    /// The same with a key, where no button goes to show that it worked.
    pub fn take_back_said(&mut self, cx: &mut Context<'_, Self>) {
        if !self.leaving.is_empty() {
            self.take_back(cx);
            Self::answer(self.words().put_back(), Next::Nothing, cx);
        }
    }

    /// Takes back what was thrown away last.
    pub fn take_back(&mut self, cx: &mut Context<'_, Self>) {
        if self.leaving.pop().is_some() {
            self.refresh_library(cx);
        }
    }

    fn throw_away(&self, paths: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        let files = self.system.files.clone();
        Self::work(
            cx,
            move || paths.iter().try_for_each(|path| files.discard(path)),
            |studio, gone, cx| {
                Self::report(gone, cx);
                studio.refresh_library(cx);
            },
        );
    }

    /// The app ends: what waits to go to the bin goes now.
    pub fn finish_leaving(&mut self) {
        self.ends = true;
        let files = self.system.files.clone();
        let paths: Vec<PathBuf> = self.leaving.drain(..).flat_map(|(paths, _)| paths).collect();
        // on a thread of its own: the system talks to the windows of the thread that asks, and those are busy now
        let going = std::thread::spawn(move || paths.iter().for_each(|path| drop(files.discard(path))));
        let _ = going.join();
    }

    /// Opens the folder of a file, with the file chosen in it.
    pub fn reveal(&mut self, path: &Path, cx: &mut Context<'_, Self>) {
        let (files, path) = (self.system.files.clone(), path.to_owned());
        Self::work(
            cx,
            move || files.reveal(&path),
            |_, shown, cx| {
                Self::report(shown, cx);
            },
        );
    }

    /// Opens a folder of the app, which is made when nothing was ever put into it.
    pub fn open_folder(&mut self, folder: &Path, cx: &mut Context<'_, Self>) {
        let (system, folder) = (self.system.clone(), folder.to_owned());
        let job = move || system.library.make_folder(&folder).map(|()| system.files.show(&folder));
        Self::work(cx, job, |studio, opened, cx| match opened {
            Ok(shown) => drop(Self::report(shown, cx)),
            Err(error) => {
                tracing::warn!("the folder cannot be opened: {error}");
                cx.emit(StudioEvent::Notice(Notice::Gone(studio.words().folder_is_gone().to_owned())));
            }
        });
    }

    /// Opens a file with its program, or a folder.
    pub fn show(&mut self, path: &Path, cx: &mut Context<'_, Self>) {
        // another program has to start; the windows do not wait for it
        let (files, path) = (self.system.files.clone(), path.to_owned());
        let job = move || {
            tracing::info!("open a file or a folder with its program");
            files.show(&path)
        };
        Self::work(cx, job, |_, shown, cx| {
            Self::report(shown, cx);
        });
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
        let kept = |settings: &Settings| (settings.replay, settings.replay_seconds, settings.replay_area);
        let replay = kept(now) != kept(&before);
        let folder = (&now.picture_folder, &now.video_folder) != (&before.picture_folder, &before.video_folder);
        let (login, days) = (now.open_at_login != before.open_at_login, now.keep_days != before.keep_days);
        self.switch_extras(before.extras(), cx);
        let (keys, microphone) = (self.settings.keys_style(), self.chosen_microphone());
        if let Some(take) = self.recording.take.as_mut() {
            if keys != before.keys_style() {
                take.style_keys(keys);
            }
            if self.settings.microphone_id != before.microphone_id {
                take.change_microphone(microphone);
            }
            if self.settings.fps != before.fps {
                take.change_rate(self.settings.fps);
            }
        }
        self.show_menus(cx);
        if login {
            let set = self.shell.set_open_at_login(self.settings.open_at_login);
            Self::report(set, cx);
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

    /// The recording that runs hears what is wanted now.
    fn tell_extras(&mut self, cx: &mut Context<'_, Self>) {
        let extras = self.wanted_extras();
        if let Some(take) = self.recording.take.as_mut() {
            take.switch(extras);
            cx.emit(StudioEvent::RecordingChanged);
        }
    }

    fn wanted_extras(&self) -> Extras {
        let extras = self.settings.extras();
        Extras { system_sound: extras.system_sound && !self.is_app_quiet(), ..extras }
    }

    /// A switch on the main window also acts on the recording that runs.
    fn switch_extras(&mut self, before: Extras, cx: &mut Context<'_, Self>) {
        if self.settings.extras() != before {
            self.tell_extras(cx);
            if self.settings.webcam != before.webcam {
                self.follow_face(cx);
            }
        }
    }

    /// Hands the hotkeys to the system. Print Screen goes back to it when no hotkey needs the key any more.
    fn set_hotkeys(&mut self, cx: &mut Context<'_, Self>) {
        self.refused = self.shell.set_hotkeys(&self.settings.hotkeys);
        self.hear_ring(cx);
        let needed = self.settings.hotkeys.need_print_screen();
        if self.settings.took_print_screen && !needed && self.shell.take_print_screen(false).is_ok() {
            self.settings.took_print_screen = false;
        }
        self.print_screen_is_held = needed && self.shell.has_print_screen_itself();
    }

    /// The person wants Print Screen for this app and not for the snipping tool of the system, or gives it back.
    pub fn take_print_screen(&mut self, take: bool, cx: &mut Context<'_, Self>) {
        match self.shell.take_print_screen(take) {
            Ok(()) => self.settings.took_print_screen = take,
            Err(error) => cx.emit(StudioEvent::Notice(Notice::Failed(error.to_string()))),
        }
        self.set_hotkeys(cx);
        self.save_settings(cx);
        cx.emit(StudioEvent::SettingsChanged);
    }

    /// Whether a hotkey waits for Print Screen, which the system keeps for itself.
    #[must_use]
    pub fn print_screen_is_held(&self) -> bool {
        self.print_screen_is_held
    }

    /// Gives a deed new keys. The deed that already has them is returned, and then nothing changes.
    pub fn set_hotkey(&mut self, deed: Deed, keys: String, cx: &mut Context<'_, Self>) -> Result<(), Deed> {
        self.settings.hotkeys.set(deed, keys)?;
        self.set_hotkeys(cx);
        self.show_menus(cx);
        self.save_settings(cx);
        cx.emit(StudioEvent::SettingsChanged);
        if !self.refused.contains(&deed) && !self.print_screen_is_held && !self.settings.hotkeys.get(deed).is_empty() {
            let keys = hotkey_text(self.settings.hotkeys.get(deed));
            Self::answer(self.words().keys_changed(&keys, deed), Next::Nothing, cx);
        }
        Ok(())
    }

    /// Every hotkey as it was when the app was new.
    pub fn reset_hotkeys(&mut self, cx: &mut Context<'_, Self>) {
        self.settings.hotkeys = Hotkeys::default();
        self.set_hotkeys(cx);
        self.show_menus(cx);
        self.save_settings(cx);
        cx.emit(StudioEvent::SettingsChanged);
    }

    #[must_use]
    pub fn is_typing_hotkey(&self) -> bool {
        self.typing_hotkey
    }

    pub fn set_typing_hotkey(&mut self, typing: bool, cx: &mut Context<'_, Self>) {
        if self.typing_hotkey != typing {
            self.typing_hotkey = typing;
            self.shell.rest_hotkeys(typing);
            self.hear_ring(cx);
        }
    }

    /// Listens for the keys of the ring, as the settings have them now. Not while new keys are typed: they may be the same.
    fn hear_ring(&mut self, cx: &mut Context<'_, Self>) {
        self.ring_ear = None;
        self.refused.retain(|deed| *deed != Deed::Ring);
        let keys = self.settings.hotkeys.ring.clone();
        if self.settings.ring.calls == 0 && keys == Hotkeys::default().ring && !self.system.ring.suits(&keys) {
            // better none than keys that do something else on every keyboard of that country
            self.settings.hotkeys.ring.clear();
        }
        let keys = self.settings.hotkeys.ring.clone();
        let keys = if self.settings.ring.on { keys } else { String::new() };
        let side = self.settings.ring.side_button;
        if self.typing_hotkey || keys.is_empty() && !side || !self.system.ring.hears() {
            return;
        }
        let (told, mut becks) = futures_channel::mpsc::unbounded();
        let ear = self.system.ring.listen(
            &keys,
            side,
            Box::new(move |beck| {
                let _ = told.unbounded_send(beck);
            }),
        );
        match ear {
            Ok(ear) => {
                let following = cx.spawn(async move |this, cx| {
                    while let Some(beck) = futures_util::StreamExt::next(&mut becks).await {
                        if this.update(cx, |_, cx| cx.emit(StudioEvent::Beck(beck))).is_err() {
                            break;
                        }
                    }
                });
                self.ring_ear = Some((ear, following));
            }
            Err(error) => {
                tracing::warn!("the ring cannot be called: {error}");
                self.refused.push(Deed::Ring);
            }
        }
    }

    /// Whether the menu of the tray has the ring, and the line on the edge.
    fn calls_in_tray(&self) -> (bool, bool) {
        let ring = &self.settings.ring;
        let called = ring.on && !self.settings.hotkeys.ring.is_empty() || ring.side_button;
        (called && self.system.ring.hears(), self.system.own_windows.waits_unseen())
    }

    /// Calls the ring for somebody who pressed none of its keys.
    fn call_ring(&self) {
        if let Some((ear, _)) = &self.ring_ear {
            ear.call();
        }
    }

    /// Whether its keys call the ring.
    pub fn call_ring_by_keys(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        self.change_settings(|settings| settings.ring.on = on, cx);
    }

    /// Whether the ring can be called with its keys.
    #[must_use]
    pub fn hears_ring(&self) -> bool {
        self.ring_ear.is_some()
    }

    /// The ring is gone, and its keys belong to the others again.
    pub fn rest_ring(&self) {
        if let Some((ear, _)) = &self.ring_ear {
            ear.rest();
        }
    }

    fn save_settings(&mut self, cx: &mut Context<'_, Self>) {
        if let Err(error) = self.system.settings.save(&self.settings, &self.places.settings) {
            cx.emit(StudioEvent::Notice(Notice::Failed(error.to_string())));
        }
    }

    // ---- calls from outside, and helpers ----

    /// The app was called from outside: with files to open, or only to the front.
    pub fn take_handed(&mut self, cx: &mut Context<'_, Self>) {
        let (library, place) = (self.system.library.clone(), self.places.handed.clone());
        let job = move || {
            let text = library.read_text(&place).unwrap_or_default();
            if !text.is_empty() {
                let _ = library.remove(&place);
            }
            text.lines().map(PathBuf::from).collect::<Vec<_>>()
        };
        Self::work(cx, job, |_, files, cx| {
            cx.emit(if files.is_empty() { StudioEvent::OpenRequested } else { StudioEvent::FilesHanded(files) });
        });
    }

    fn poll(&mut self, cx: &mut Context<'_, Self>) {
        while let Some((held, key)) = self.shell.typed_key() {
            cx.emit(StudioEvent::KeyTyped(held, key));
        }
        while let Some(call) = self.shell.next_call() {
            tracing::info!(?call, "called");
            match call {
                Call::Deed(deed) => self.perform(deed, cx),
                Call::Open => self.take_handed(cx),
                Call::Library => cx.emit(StudioEvent::LibraryRequested),
                Call::Settings => cx.emit(StudioEvent::SettingsRequested),
                Call::Shortcuts => cx.emit(StudioEvent::ShortcutsRequested),
                Call::EditPicture => cx.emit(StudioEvent::EditPictureRequested),
                Call::EditVideo => cx.emit(StudioEvent::EditVideoRequested),
                Call::Folder => {
                    let folder = self.video_folder().to_owned();
                    self.show(&folder, cx);
                }
                Call::Logs => {
                    let folder = self.places.logs.clone();
                    self.show(&folder, cx);
                }
                // what was recorded so far is lost by both, so it is asked first
                Call::StartAgain => cx.emit(StudioEvent::LossRequested { again: true }),
                Call::EdgeLine => self.change_settings(|settings| settings.ring.edge.on = !settings.ring.edge.on, cx),
                Call::ThrowAway => cx.emit(StudioEvent::LossRequested { again: false }),
                Call::Quit => cx.emit(StudioEvent::QuitRequested),
                Call::Escape => self.escape(cx),
            }
        }
        let now = Instant::now();
        let effect = self.recording.session.tick(now);
        self.keep_own_windows_out();
        // the browser is still opening, or the person looks for the tab
        if self.waits_for_tab() {
            self.recording.session.hold_at_the_start(now);
        }
        let session = &self.recording.session;
        let seconds = (session.countdown(now), session.recorded(now).map(|length| length.as_secs()));
        if effect != Effect::Nothing {
            self.follow(effect, cx);
        } else if seconds != self.told {
            if seconds.0.is_some() {
                self.cue(Cue::Tick);
            }
            self.show_in_tray();
            cx.emit(StudioEvent::RecordingChanged);
        }
        self.told = seconds;
        self.follow_escape();
        self.look_after_camera(cx);
        let kept = self.kept();
        if std::mem::replace(&mut self.told_kept, kept) != kept {
            cx.emit(StudioEvent::RecordingChanged);
        }
        if self.recording.take.as_ref().is_some_and(|take| take.has_ended()) {
            cx.emit(StudioEvent::Notice(Notice::Failed(self.words().recording_ended().to_owned())));
            self.stop_recording(cx);
        }
        self.look_after_recording(now, cx);
    }

    /// Warns while there is time to do something, and ends a recording before its disk is so full that it could not be saved.
    fn look_after_recording(&mut self, now: Instant, cx: &mut Context<'_, Self>) {
        let Some(health) = self.recording.take.as_ref().map(|take| take.health()) else { return };
        let disk = health::disk(health.free, health.bytes);
        if disk == Disk::Full {
            cx.emit(StudioEvent::Notice(Notice::Failed(self.words().stopped_for_disk().to_owned())));
            self.stop_recording(cx);
            return;
        }
        let slow = self.recording.watch.is_slow(now, health);
        let warning = match disk {
            Disk::Scarce => Some(Warning::DiskScarce),
            _ if health.hidden => Some(Warning::AppHidden),
            _ if health.unheard && (self.settings.keys || self.settings.clicks) => Some(Warning::Unheard),
            _ => slow.then_some(Warning::TooSlow),
        };
        if std::mem::replace(&mut self.recording.warning, warning) != warning {
            cx.emit(StudioEvent::RecordingChanged);
        }
    }

    /// What is wrong with the running recording now.
    pub fn warning(&self) -> Option<Warning> {
        self.recording.warning
    }

    /// Does what a hotkey stands for.
    pub fn perform(&mut self, deed: Deed, cx: &mut Context<'_, Self>) {
        if self.typing_hotkey {
            return;
        }
        match deed {
            // its keys are heard apart; this is the menu of the tray
            Deed::Ring => self.call_ring(),
            Deed::Picture => self.begin(Purpose::Picture, cx),
            Deed::Video if !self.recording.session.is_idle() => self.stop_recording(cx),
            Deed::Video if self.recording.plan.is_some() => self.start_recording(cx),
            Deed::Video => self.begin(Purpose::Video, cx),
            Deed::Replay => self.save_replay(cx),
            Deed::LastRegion => self.capture_last_region(cx),
            Deed::HideKeys => self.change_settings(|settings| settings.keys = !settings.keys, cx),
            Deed::Pause => self.toggle_pause(cx),
            Deed::Draw => self.set_drawing(!self.recording.draws, cx),
            Deed::Mark => self.mark_moment(cx),
            Deed::Open => cx.emit(StudioEvent::OpenRequested),
            Deed::Steps => {
                // the window first: without it nobody sees that every press is written down
                cx.emit(StudioEvent::StepsRequested);
                if self.records_steps() {
                    self.stop_steps(cx);
                } else {
                    self.record_steps(cx);
                }
            }
        }
    }

    /// A new file in the folder of its kind, named the way the settings say. Steps, a folder of their own, have no
    /// extension and stand with the pictures.
    fn new_path(&self, extension: &str) -> PathBuf {
        self.new_path_in(None, extension)
    }

    /// The same in another folder, when one was chosen.
    fn new_path_in(&self, folder: Option<&Path>, extension: &str) -> PathBuf {
        let time = crate::clock::stamp();
        let name = match (self.settings.naming, &self.front) {
            (Naming::WindowAndTime, Some(front)) => {
                format!("{} {time}", front.chars().take(LONGEST_TITLE).collect::<String>())
            }
            _ => time,
        };
        self.path_named(folder, &name, extension)
    }

    /// A file of this name that is not there yet, or of the name with a number behind it.
    fn path_named(&self, folder: Option<&Path>, name: &str, extension: &str) -> PathBuf {
        let videos = matches!(extension, "mp4" | "gif");
        let folder = folder.unwrap_or(if videos { self.video_folder() } else { self.picture_folder() });
        let library = &self.system.library;
        let mut path = library.free_path(folder, name, extension);
        let mut number = 2;
        // two pictures in one second: the first one may not be on the disk yet
        while !self.promised.borrow_mut().insert(path.clone()) {
            path = library.free_path(folder, &format!("{name} {number}"), extension);
            number += 1;
        }
        path
    }

    /// The value, or `None` after telling the person what went wrong.
    fn report<T>(result: PortResult<T>, cx: &mut Context<'_, Self>) -> Option<T> {
        result.map_err(|error| cx.emit(StudioEvent::Notice(Notice::Failed(error.to_string())))).ok()
    }

    /// Tells the person that something did not work.
    pub fn tell(text: String, cx: &mut Context<'_, Self>) {
        cx.emit(StudioEvent::Notice(Notice::Failed(text)));
    }

    /// Says in the window at hand that something went well.
    pub fn answer(text: impl Into<String>, next: Next, cx: &mut Context<'_, Self>) {
        cx.emit(StudioEvent::Notice(Notice::Done(Answer { text: text.into(), next })));
    }

    /// Runs `job` away from the interface and hands its result back to the studio.
    fn work<T: Send + 'static>(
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

/// A drawing with its layers, or any other picture to draw on.
fn read_work(files: &dyn Files, path: &Path) -> PortResult<Work> {
    if library::is_layered(path) {
        files.load_layers(path)
    } else {
        files.load_picture(path).map(Work::of_picture)
    }
}

/// Completes the screen of a recording that was cut off, and says what it is, so that it can be edited.
fn rescue_project(system: &System, cut_off: &Path, folder: &Path) -> PortResult<()> {
    let screen = folder.join(SCREEN);
    let length = system.films.copy(&[cut_off], &screen)?;
    system.library.remove(cut_off)?;
    let film = system.films.open(&screen)?;
    let project = Project::new(film.width, film.height, 30, arrodes_core::project::millis(length));
    system.library.save_text(&Project::file(folder), &project.to_text())
}

/// The folder the person has chosen, else the proposed one.
fn chosen<'a>(own: &'a Path, proposed: &'a Path) -> &'a Path {
    if own.as_os_str().is_empty() {
        proposed
    } else {
        own
    }
}

#[cfg(test)]
pub mod tests;
