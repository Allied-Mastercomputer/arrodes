//! What a system has to provide. The app holds these as trait objects, so another system is another set of
//! implementations and nothing else changes.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::area::Area;
use crate::bitmap::Bitmap;
use crate::camera::{Cameras, Face};
use crate::capability::Capabilities;
use crate::cue::Cue;
use crate::drawing::scene::Writer;
use crate::drawing::work::Work;
use crate::export::ExportPlan;
use crate::health::Health;
use crate::part::Part;
use crate::project::Project;
use crate::repository::{LibraryRepository, SettingsRepository};
use crate::ring::RingEars;
use crate::settings::{Appearance, Deed, Held, Hotkeys, KeysLook, KeysPlace, KeysStyle, Language};
use crate::steps::Action;

/// Why the system could not do what was asked.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PortError {
    #[error("the area is empty or not on a monitor")]
    EmptyArea,
    #[error("this system cannot do that")]
    Unsupported,
    #[error("no tab was chosen")]
    NoTab,
    #[error("the disk is full")]
    NoRoom,
    #[error("{what}: {why}")]
    Failed { what: &'static str, why: String },
}

impl PortError {
    pub fn failed(what: &'static str, why: impl std::fmt::Display) -> Self {
        Self::Failed { what, why: why.to_string() }
    }
}

pub type PortResult<T> = Result<T, PortError>;

/// One monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// The system's number for it, the same the interface uses.
    pub id: u64,
    pub area: Area,
    /// 1.0 for 100%, 1.5 for 150%.
    pub scale: f32,
    pub primary: bool,
}

/// A moment of the desktop.
#[derive(Debug, Clone)]
pub struct Shot {
    /// Where the picture was, in desktop pixels.
    pub area: Area,
    pub picture: Bitmap,
    /// The same place with the pointer drawn in, and where it goes in the picture.
    pub pointer: Option<(Bitmap, (i32, i32))>,
}

/// A window of another program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// The number the system has for the window.
    pub window: u64,
    pub process: u32,
    pub title: String,
    pub area: Area,
}

/// A browser that can share one of its tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Browser {
    pub name: &'static str,
    pub program: PathBuf,
    /// The titles of its windows, the one in front first; none when it is installed and not open.
    pub windows: Vec<String>,
}

/// What of a program is recorded: its window, or a part of it. Whatever covers it or wherever it is moved, only this is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host {
    pub window: u64,
    pub process: u32,
    /// Where the window was when it was chosen.
    pub frame: Area,
    pub part: Part,
    /// Of what the machine plays, only the sound of this program.
    pub own_sound: bool,
}

/// Something that is seen on the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Seen {
    Monitor(u64),
    Window(u64),
}

/// Looks at the desktop.
pub trait Screen: Send + Sync {
    /// The monitors from left to right.
    fn monitors(&self) -> Vec<Monitor>;
    /// The part of a monitor that is not taken by a bar of the system.
    fn free(&self, monitor: &Monitor) -> Area {
        monitor.area
    }
    /// The windows a person can see, the front one first.
    fn windows(&self) -> Vec<Area>;
    /// The same windows with what is known of them.
    fn programs(&self) -> Vec<Program>;
    fn capture(&self, area: Area) -> PortResult<Shot>;
    /// Where the pointer is.
    fn pointer(&self) -> (i32, i32);
    /// The title of the window in front, unless it is one of the app.
    fn front_title(&self) -> Option<String>;
    /// A small picture of it, at most as large as asked, also of a window that is covered. `None` when it shows nothing now, as one
    /// that is minimised, or when the system does not allow it. It takes a moment: never from the thread of the interface.
    fn preview(&self, what: Seen, size: (u32, u32)) -> Option<Bitmap>;
    /// Brings the window of another program to the front.
    fn bring_forward(&self, _: u64) {}
}

/// Puts things where the person can paste them.
pub trait Clipboard: Send + Sync {
    fn put_picture(&self, picture: &Bitmap) -> PortResult<()>;
    fn put_files(&self, paths: &[PathBuf]) -> PortResult<()>;
    fn put_text(&self, text: &str) -> PortResult<()>;
    /// The picture that is there; `None` when there is something else.
    fn picture(&self) -> PortResult<Option<Bitmap>>;
    /// A number that is another one as soon as anybody has copied something; `None` where the system keeps none. It is only
    /// read, and waits for nobody.
    fn turn(&self) -> Option<u32> {
        None
    }
}

/// What can be switched while a recording runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct Extras {
    pub microphone: bool,
    pub system_sound: bool,
    pub keys: bool,
    pub clicks: bool,
    pub webcam: bool,
    /// A ring around the pointer, all the time.
    pub halo: bool,
    /// The pointer itself. Where the system draws it, it stays as it was when the recording began.
    pub pointer: bool,
}

/// What to record.
#[derive(Debug, Clone)]
pub struct RecordPlan {
    pub monitor: Monitor,
    /// In desktop pixels. Where wide regions are recorded it may reach beyond the monitor, which is then the one with most of it.
    pub area: Area,
    /// The program that is recorded instead of the screen.
    pub app: Option<Host>,
    pub path: PathBuf,
    pub fps: u32,
    pub video_bps: u32,
    pub extras: Extras,
    pub keys_place: KeysPlace,
    pub keys_look: KeysLook,
    /// The hotkeys of the app, as [`hotkey_text`](crate::settings::hotkey_text) writes them. They steer the recording and are no part of what
    /// it shows.
    pub own_keys: Vec<String>,
    /// The microphone that is heard; `None` for the one the system uses.
    pub microphone: Option<String>,
    /// The colours of the app, for what is shown elsewhere while it records, as the page that asks for a tab.
    pub theme: String,
    pub appearance: Appearance,
    pub language: Language,
}

/// What a finished recording was like.
#[derive(Debug, Clone)]
pub struct Report {
    pub path: PathBuf,
    pub length: Duration,
    /// The moments the person marked.
    pub marks: Vec<Duration>,
    /// Sources that failed on the way; the recording went on without them.
    pub problems: Vec<String>,
}

/// A recording that is running.
pub trait Take: Send {
    fn pause(&mut self, paused: bool);
    fn switch(&mut self, extras: Extras);
    /// Whether it ended by itself, for example because its monitor was unplugged.
    fn has_ended(&self) -> bool;
    /// Puts the recorded app out of sight, where it goes on, or brings it back as it was. The end of the recording does so too.
    fn hide_app(&mut self, hide: bool) -> PortResult<()>;
    /// What was drawn on the screen, laid over every picture of the video from now on. As large as the video; its colours are
    /// multiplied by how much they cover. `None` when there is nothing.
    fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>);
    /// The person marks this moment. In a video that is made at once, the moments are told in the report.
    fn mark(&mut self);
    /// The face from now on; `None` for a video without one.
    fn show_face(&mut self, face: Option<Face>);
    /// The keys that are in the video now, as they are written there.
    fn keys(&self) -> Option<String> {
        None
    }
    /// How the keys are shown from now on.
    fn style_keys(&mut self, _: KeysStyle) {}
    /// Goes on with another microphone; `None` is the one the system uses.
    fn change_microphone(&mut self, _: Option<String>) {}
    /// Goes on with so many pictures a second.
    fn change_rate(&mut self, _: u32) {}
    /// A small picture of what is recorded now, when it is not seen on the screen, and the number of the source it comes from.
    fn look(&self) -> Option<(u64, Arc<Bitmap>)> {
        None
    }
    /// How it is doing. It is asked often and answers at once.
    fn health(&self) -> Health;
    fn finish(self: Box<Self>) -> PortResult<Report>;
}

/// Keeps the last moments, ready to be saved.
pub trait Replay: Send {
    /// Writes the last `length` to `to`; keeping goes on.
    fn save(&mut self, length: Duration, to: &Path) -> PortResult<Report>;
}

/// Records the screen.
pub trait Recorder: Send + Sync {
    fn start(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>>;
    /// Records to be edited: the path of the plan is a new folder, and its parts are named in [`crate::project`]. Nothing is drawn
    /// into the picture, neither keys nor clicks nor the face; they are parts of their own. The report tells the folder.
    fn start_to_edit(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>>;
    /// Keeps the last `keep` of `plan`; its path is not used.
    fn keep(&self, plan: RecordPlan, keep: Duration) -> PortResult<Box<dyn Replay>>;
}

/// The microphone of the machine.
pub trait Microphone: Send + Sync {
    /// Why it cannot be heard: none is plugged in, or the system keeps it from the app. It may take a moment. `None` asks for the
    /// one the system uses.
    fn problem(&self, id: Option<&str>) -> Option<String>;
    /// All that are plugged in, each with its name in the system and the one a person reads. It may take a moment.
    fn all(&self) -> Vec<(String, String)>;
    /// Listens until what is returned is dropped, and tells how loud it is, from 0 to 1. `None` when that cannot be told.
    fn listen(&self, _: Option<&str>) -> Option<Box<dyn Loudness>> {
        None
    }
}

/// A microphone that is listened to, and not recorded.
pub trait Loudness: Send {
    /// The loudest since it was asked last, from 0 to 1.
    fn now(&self) -> f32;
}

/// The browsers that can share one of their tabs.
pub trait Browsers: Send + Sync {
    /// Those that are open, the one used last first, and then those that are only installed.
    fn all(&self) -> Vec<Browser>;
    /// Opens an address in a new tab.
    fn open(&self, browser: &Browser, address: &str) -> PortResult<()>;
}

/// Records one tab of a browser, which asks the person for it. The recording begins with that choice.
pub trait TabRecording: Send + Sync {
    fn start(&self, browser: &Browser, plan: RecordPlan) -> PortResult<Box<dyn Take>>;
}

/// What a video file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Film {
    pub length: Duration,
    pub width: u32,
    pub height: u32,
}

/// Reads and writes finished videos. The calls take long: never from the thread of the interface.
pub trait Films: Send + Sync {
    fn open(&self, path: &Path) -> PortResult<Film>;
    /// The rate a video was recorded at, one of [`crate::export::RATES`]; `None` when that cannot be told. It may read all of it.
    fn rate(&self, _path: &Path) -> Option<u32> {
        None
    }
    /// The pictures at the given moments, each at most `height` pixels high.
    fn pictures(&self, path: &Path, moments: &[Duration], height: u32) -> PortResult<Vec<Bitmap>>;
    fn export(&self, from: &Path, plan: &ExportPlan, to: &Path) -> PortResult<()>;
    /// One picture of an edited recording as it will be, at most `height` pixels high. `at` is a time of the video.
    fn edited_picture(&self, folder: &Path, project: &Project, at: Duration, height: u32) -> PortResult<Bitmap>;
    /// Makes the video of an edited recording. `told` hears how far it is, from 0 to 1, and stops it by answering `false`.
    fn export_edited(
        &self,
        folder: &Path,
        project: &Project,
        plan: &ExportPlan,
        to: &Path,
        told: &dyn Fn(f32) -> bool,
    ) -> PortResult<()>;
    /// How many bytes that video takes, learned by writing pieces of it. It takes some seconds, and ends early when `goes_on` says no.
    fn weigh_edited(
        &self,
        _folder: &Path,
        _project: &Project,
        _plan: &ExportPlan,
        _goes_on: &dyn Fn() -> bool,
    ) -> PortResult<u64> {
        Err(PortError::Unsupported)
    }
    /// Plays the sound of an edited recording from a moment of the video on, until what is returned is dropped.
    fn play(&self, folder: &Path, project: &Project, from: Duration) -> Box<dyn Send>;
    /// How loud a part of a recording is, in `count` pieces from 0 to 1.
    fn loudness(&self, path: &Path, count: usize) -> PortResult<Vec<f32>>;
    /// Copies videos of the same format one after the other into one that every program can read, without encoding them again.
    /// One that was cut off is copied up to where it ends. Tells how long the copy is.
    fn copy(&self, parts: &[&Path], to: &Path) -> PortResult<Duration>;
}

/// Tells what the person does in other applications, for as long as the returned guard lives.
pub trait Watcher: Send + Sync {
    fn watch(&self, tell: Box<dyn Fn(Action) + Send>) -> PortResult<Box<dyn Send>>;
}

/// Reads and writes pictures, opens folders, moves files to the bin.
pub trait Files: Send + Sync {
    fn save_picture(&self, picture: &Bitmap, path: &Path) -> PortResult<()>;
    /// Also of a drawing with layers: as it looks when it is finished.
    fn load_picture(&self, path: &Path) -> PortResult<Bitmap>;
    /// A drawing whose marks can all be moved again when it is opened.
    fn save_layers(&self, _work: &Work, _path: &Path) -> PortResult<()> {
        Err(PortError::Unsupported)
    }
    fn load_layers(&self, _path: &Path) -> PortResult<Work> {
        Err(PortError::Unsupported)
    }
    fn show(&self, path: &Path) -> PortResult<()>;
    /// Opens the folder of a file with the file chosen in it.
    fn reveal(&self, path: &Path) -> PortResult<()>;
    fn discard(&self, path: &Path) -> PortResult<()>;
    /// Drags files out of the app until the mouse button goes up; another program takes them as an upload. It needs the
    /// thread of the interface and holds it, while the windows go on being drawn.
    /// `picture` goes along with the pointer.
    /// Whether another program has taken them.
    fn drag_out(&self, paths: &[PathBuf], picture: Option<&Bitmap>) -> PortResult<bool>;
    /// Asks the person where a file goes and what kind it is, over the window in front; `None` when they think better of it. It
    /// takes as long as they do.
    fn ask_name(&self, _ask: &NameAsk) -> PortResult<Option<PathBuf>> {
        Err(PortError::Unsupported)
    }
    /// Opens the settings of the system in which the camera is allowed or kept from apps.
    fn open_camera_privacy(&self) -> PortResult<()> {
        Err(PortError::Unsupported)
    }
}

/// A question for the name of a new file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameAsk {
    pub folder: PathBuf,
    /// Without its ending.
    pub name: String,
    /// The kinds of file, each as a person calls it and with its ending; the first one is offered.
    pub kinds: Vec<(String, &'static str)>,
}

/// What reaches the app from outside its windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// A hotkey was pressed.
    Deed(Deed),
    /// The tray icon was clicked, or the app was started a second time.
    Open,
    Library,
    Settings,
    /// The sheet with all keys.
    Shortcuts,
    EditPicture,
    EditVideo,
    /// The folder with the videos.
    Folder,
    /// The folder with the log of the app.
    Logs,
    StartAgain,
    ThrowAway,
    /// The line on the edge of the screen is there, or is not.
    EdgeLine,
    Quit,
    /// Escape was pressed while it was asked for with [`Shell::hear_escape`].
    Escape,
}

/// One line of a menu of the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayLine {
    /// Says something and cannot be pressed.
    Title(String),
    Entry {
        text: String,
        keys: String,
        call: Call,
    },
    /// Something that is on or off.
    Flag {
        text: String,
        on: bool,
        call: Call,
    },
    Between,
}

/// What the tray offers: one menu while nothing is recorded, and another one for the recording.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayMenus {
    pub waiting: Vec<TrayLine>,
    pub recording: Vec<TrayLine>,
}

/// What the tray shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayState {
    #[default]
    Waiting,
    /// The last moments are kept, so the screen is recorded, but nothing that could be stopped or thrown away.
    Keeping,
    Recording,
}

/// Hotkeys and the tray. It belongs to the thread of the interface, and is asked every [`POLL`].
pub trait Shell {
    /// Puts these hotkeys in place of the ones before, and returns those the system refused.
    fn set_hotkeys(&mut self, keys: &Hotkeys) -> Vec<Deed>;

    /// Lets go of the hotkeys while a new one is being typed, and takes them again. A system that holds them back keeps the
    /// keys from every window, the one of the app too. Where windows get such keys all the same, there is nothing to do.
    fn rest_hotkeys(&mut self, _rest: bool) {}

    /// The next key that was pressed while the hotkeys rest and that no window is told of, such as Print Screen, by the name that
    /// [`crate::settings::hotkey_from`] knows.
    fn typed_key(&mut self) -> Option<(Held, &'static str)> {
        None
    }

    /// Whether the system opens a snipping tool of its own with Print Screen, so that a hotkey on it is never heard.
    fn has_print_screen_itself(&self) -> bool {
        false
    }

    /// Changes the setting of the system for that key: takes it for the hotkeys, or gives it back.
    fn take_print_screen(&mut self, _take: bool) -> PortResult<()> {
        Ok(())
    }

    /// Shows the tray, or gives it other menus.
    fn set_menus(&mut self, menus: TrayMenus) -> PortResult<()>;
    /// Whether the system starts the app, with `IN_TRAY`, when the person signs in.
    fn set_open_at_login(&mut self, open: bool) -> PortResult<()>;
    /// Whether Escape reaches the app from every window. Other programs miss it in the meantime.
    fn hear_escape(&mut self, hear: bool);
    /// The tray icon shows whether a recording runs.
    fn set_state(&mut self, state: TrayState);

    /// The first line of the menu for the recording says this from now on: how long it runs.
    fn tell_recorded(&mut self, _title: &str) {}
    fn next_call(&mut self) -> Option<Call>;
}

/// The argument with which the app starts in the tray, without a window.
pub const IN_TRAY: &str = "--tray";

/// How often the app looks for calls and moves the countdown on. Short enough that a hotkey feels immediate.
pub const POLL: Duration = Duration::from_millis(40);
/// How often a window looks for a new picture of the camera: well below the time between two of them.
pub const GLANCE: Duration = Duration::from_millis(10);

/// Plays the short sounds of the app.
pub trait Speaker: Send + Sync {
    /// `wait`: returns when the sound is over, so that a recording that begins next does not hear it.
    fn play(&self, cue: Cue, wait: bool);
}

/// What the app asks for its own windows. A window is named by the number the system has for it.
pub trait OwnWindows: Send + Sync {
    /// Names a window that does not belong into the pictures and recordings of this app. Other programs may show it while this
    /// app makes none.
    fn hide_from_capture(&self, window: isize);
    /// Whether the screen is being recorded by this app, and the named windows have to stay out of it.
    fn set_recorded(&self, _records: bool) {}
    /// Lets clicks fall through to whatever is behind, or takes them again.
    fn let_clicks_through(&self, window: isize, through: bool);
    /// Moves a window and gives it a size, in desktop pixels. The area is that of its content; a border of the system comes on top.
    fn place(&self, window: isize, area: Area);
    /// Gives the content of a window a size and leaves the window where it is.
    fn resize(&self, window: isize, width: u32, height: u32);
    /// The same for a window that was given room before its content, or lost it: its corner goes `by` so many pixels, and the content
    /// stays where it is seen.
    fn reshape(&self, window: isize, _by: (i32, i32), width: u32, height: u32) {
        self.resize(window, width, height);
    }
    /// Where the content of a window stands now, in desktop pixels, if the system tells. Then it can be given another shape too.
    fn content(&self, _window: isize) -> Option<Area> {
        None
    }
    /// Shows a window that was opened hidden, over everything, and leaves the keyboard to whoever has it.
    fn show_quietly(&self, window: isize, area: Area);
    /// Whether the person wants things to move; some have it switched off in the system.
    fn wants_motion(&self) -> bool;
    /// The window follows the pointer until the mouse button goes up. Returns at once.
    fn start_move(&self, window: isize);
    /// The title bar the system draws is dark or light, as the app is and not as the system.
    fn shade_title_bar(&self, _window: isize, _dark: bool) {}
    /// The window comes and goes without the animation of the system.
    fn stand_still(&self, window: isize);
    /// Takes the title bar and the borders from a window that floats over the desktop. The system draws a shadow around whatever
    /// has them, also when they are not seen. The window has to be placed after this.
    fn stand_bare(&self, _window: isize) {}
    /// Puts the window over every other one, where it stands. It does not take the keyboard.
    fn put_on_top(&self, window: isize);
    /// Lets a window that was just opened be seen in front of the ordinary ones, also while the person works in another program. It
    /// does not stay above them, and does not take the keyboard.
    fn bring_forward(&self, _window: isize) {}
    /// Keeps a window from being seen, although it is shown and drawn, or lets it be seen. So it can be put in its place first.
    fn veil(&self, _window: isize, _veiled: bool) {}
    /// Whether a window can wait unseen, and be seen at a place of its own later.
    fn waits_unseen(&self) -> bool {
        false
    }
    /// Whether the program in front fills the whole screen, as a game or a film does.
    fn screen_is_filled(&self) -> bool {
        false
    }
    /// Whether a window that was named to `hide_from_capture` can stay on the screen while a picture is taken.
    fn stays_out_of_pictures(&self) -> bool {
        false
    }
}

/// Everything a system provides, handed to the app once at the start.
#[derive(Clone)]
pub struct System {
    pub capabilities: Capabilities,
    pub screen: Arc<dyn Screen>,
    pub cameras: Arc<dyn Cameras>,
    pub clipboard: Arc<dyn Clipboard>,
    /// Writes the words of a drawing and the keys in a video, on the screen and in the file alike.
    pub writer: Arc<dyn Writer>,
    pub recorder: Arc<dyn Recorder>,
    pub microphone: Arc<dyn Microphone>,
    pub browsers: Arc<dyn Browsers>,
    pub tabs: Arc<dyn TabRecording>,
    pub library: Arc<dyn LibraryRepository>,
    pub settings: Arc<dyn SettingsRepository>,
    pub films: Arc<dyn Films>,
    pub watcher: Arc<dyn Watcher>,
    pub files: Arc<dyn Files>,
    pub own_windows: Arc<dyn OwnWindows>,
    pub ring: Arc<dyn RingEars>,
    pub speaker: Arc<dyn Speaker>,
}
