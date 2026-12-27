//! What a system has to provide. The app holds these as trait objects, so another system is another set of
//! implementations and nothing else changes.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::area::Area;
use crate::bitmap::Bitmap;
use crate::capability::Capabilities;
use crate::cue::Cue;
use crate::export::ExportPlan;
use crate::health::Health;
use crate::part::Part;
use crate::repository::{LibraryRepository, SettingsRepository};
use crate::settings::{Deed, Hotkeys, KeysPlace};
use crate::steps::Action;

/// Why the system could not do what was asked.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PortError {
    #[error("the area is empty or not on a monitor")]
    EmptyArea,
    #[error("this system cannot do that")]
    Unsupported,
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

/// Looks at the desktop.
pub trait Screen: Send + Sync {
    /// The monitors from left to right.
    fn monitors(&self) -> Vec<Monitor>;
    /// The windows a person can see, the front one first.
    fn windows(&self) -> Vec<Area>;
    /// The same windows with what is known of them.
    fn programs(&self) -> Vec<Program>;
    fn capture(&self, area: Area) -> PortResult<Shot>;
    /// Where the pointer is.
    fn pointer(&self) -> (i32, i32);
    /// The title of the window in front, unless it is one of the app.
    fn front_title(&self) -> Option<String>;
}

/// Puts things where the person can paste them.
pub trait Clipboard: Send + Sync {
    fn put_picture(&self, picture: &Bitmap) -> PortResult<()>;
    fn put_files(&self, paths: &[PathBuf]) -> PortResult<()>;
    fn put_text(&self, text: &str) -> PortResult<()>;
}

/// How much each pixel of a line of text is covered, from 0 to 255.
#[derive(Debug, Clone)]
pub struct Lettering {
    pub width: usize,
    pub height: usize,
    pub cover: Vec<u8>,
}

/// Turns text into a shape, so a saved picture shows the letters the screen showed.
pub trait Letters: Send + Sync {
    fn draw(&self, text: &str, size: i32) -> Option<Lettering>;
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
}

/// What to record.
#[derive(Debug, Clone)]
pub struct RecordPlan {
    pub monitor: Monitor,
    /// In desktop pixels. That of a screen is cut to the monitor.
    pub area: Area,
    /// The program that is recorded instead of the screen.
    pub app: Option<Host>,
    pub path: PathBuf,
    pub fps: u32,
    pub video_bps: u32,
    pub extras: Extras,
    pub keys_place: KeysPlace,
}

/// What a finished recording was like.
#[derive(Debug, Clone)]
pub struct Report {
    pub path: PathBuf,
    pub length: Duration,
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
    /// Keeps the last `keep` of `plan`; its path is not used.
    fn keep(&self, plan: RecordPlan, keep: Duration) -> PortResult<Box<dyn Replay>>;
}

/// The microphone of the machine.
pub trait Microphone: Send + Sync {
    /// Why the microphone cannot be heard: none is plugged in, or the system keeps it from the app. It may take a moment.
    fn problem(&self) -> Option<String>;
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
    /// The pictures at the given moments, each at most `height` pixels high.
    fn pictures(&self, path: &Path, moments: &[Duration], height: u32) -> PortResult<Vec<Bitmap>>;
    fn export(&self, from: &Path, plan: &ExportPlan, to: &Path) -> PortResult<()>;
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
    fn load_picture(&self, path: &Path) -> PortResult<Bitmap>;
    fn show(&self, path: &Path) -> PortResult<()>;
    /// Opens the folder of a file with the file chosen in it.
    fn reveal(&self, path: &Path) -> PortResult<()>;
    fn discard(&self, path: &Path) -> PortResult<()>;
    /// Drags files out of the app until the mouse button goes up; another program takes them as an upload. It needs the
    /// thread of the interface and holds it, while the windows go on being drawn.
    /// `picture` goes along with the pointer.
    /// Whether another program has taken them.
    fn drag_out(&self, paths: &[PathBuf], picture: Option<&Bitmap>) -> PortResult<bool>;
}

/// What reaches the app from outside its windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    /// A hotkey was pressed.
    Deed(Deed),
    /// The tray icon was clicked, or the app was started a second time.
    Open,
    Quit,
    /// Escape was pressed while it was asked for with [`Shell::hear_escape`].
    Escape,
}

/// The words of the tray menu.
#[derive(Debug, Clone, Copy)]
pub struct TrayWords {
    pub open: &'static str,
    pub picture: &'static str,
    pub video: &'static str,
    pub quit: &'static str,
}

/// Hotkeys and the tray. It belongs to the thread of the interface, and is asked every [`POLL`].
pub trait Shell {
    /// Puts these hotkeys in place of the ones before, and returns those the system refused.
    fn set_hotkeys(&mut self, keys: &Hotkeys) -> Vec<Deed>;
    fn set_words(&mut self, words: TrayWords) -> PortResult<()>;
    /// Whether the system starts the app, with `IN_TRAY`, when the person signs in.
    fn set_open_at_login(&mut self, open: bool) -> PortResult<()>;
    /// Whether Escape reaches the app from every window. Other programs miss it in the meantime.
    fn hear_escape(&mut self, hear: bool);
    /// The tray icon shows whether a recording runs.
    fn set_recording(&mut self, recording: bool);
    fn next_call(&mut self) -> Option<Call>;
}

/// The argument with which the app starts in the tray, without a window.
pub const IN_TRAY: &str = "--tray";

/// How often the app looks for calls and moves the countdown on. Short enough that a hotkey feels immediate.
pub const POLL: Duration = Duration::from_millis(40);

/// Plays the short sounds of the app.
pub trait Speaker: Send + Sync {
    /// `wait`: returns when the sound is over, so that a recording that begins next does not hear it.
    fn play(&self, cue: Cue, wait: bool);
}

/// What the app asks for its own windows. A window is named by the number the system has for it.
pub trait OwnWindows: Send + Sync {
    /// Keeps a window out of every picture and recording.
    fn hide_from_capture(&self, window: isize);
    /// Lets clicks fall through to whatever is behind, or takes them again.
    fn let_clicks_through(&self, window: isize, through: bool);
    /// Moves a window and gives it a size, in desktop pixels. The area is that of its content; a border of the system comes on top.
    fn place(&self, window: isize, area: Area);
    /// Gives the content of a window a size and leaves the window where it is.
    fn resize(&self, window: isize, width: u32, height: u32);
    /// Shows a window that was opened hidden, over everything, and leaves the keyboard to whoever has it.
    fn show_quietly(&self, window: isize, area: Area);
    /// Whether the person wants things to move; some have it switched off in the system.
    fn wants_motion(&self) -> bool;
    /// The window follows the pointer until the mouse button goes up. Returns at once.
    fn start_move(&self, window: isize);
    /// The window comes and goes without the animation of the system.
    fn stand_still(&self, window: isize);
    /// Puts the window over every other one, where it stands. It does not take the keyboard.
    fn put_on_top(&self, window: isize);
}

/// Everything a system provides, handed to the app once at the start.
#[derive(Clone)]
pub struct System {
    pub capabilities: Capabilities,
    pub screen: Arc<dyn Screen>,
    pub clipboard: Arc<dyn Clipboard>,
    pub letters: Arc<dyn Letters>,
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
    pub speaker: Arc<dyn Speaker>,
}
