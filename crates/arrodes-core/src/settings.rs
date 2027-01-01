//! What the person has set, kept in a TOML file. A missing or unknown entry takes its default, so an older or newer file
//! still opens.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::area::Area;
use crate::camera::{CameraMode, Control, FaceLook, Flicker};
use crate::export::usual_rate;
use crate::port::Extras;
use crate::ring::RingSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Vietnamese,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    /// Whatever the system is set to.
    System,
}

/// How large pressed keys are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeysSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl KeysSize {
    /// How many times as large as the middle one.
    #[must_use]
    pub fn factor(self) -> f64 {
        match self {
            Self::Small => 0.7,
            Self::Medium => 1.0,
            Self::Large => 1.5,
        }
    }
}

/// Everything about how pressed keys are shown, in a video that is recorded and in one that is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeysStyle {
    pub place: KeysPlace,
    /// Their middle in thousandths of the video, when they were dragged. It counts more than the place.
    pub at: Option<(u32, u32)>,
    pub look: KeysLook,
    pub size: KeysSize,
    /// In percent of the middle size, when they were made larger or smaller by hand. It counts more than the size.
    pub percent: Option<u32>,
    /// Seconds they stay after the last press.
    pub seconds: u64,
    /// Also letters that are typed, and not shortcuts alone.
    pub typed: bool,
}

impl KeysStyle {
    /// The smallest and the largest they can be made by hand, in percent.
    pub const PERCENT: (u32, u32) = (50, 300);

    /// How many times as large as the middle size.
    #[must_use]
    pub fn factor(self) -> f64 {
        self.percent.map_or_else(|| self.size.factor(), |percent| f64::from(percent) / 100.0)
    }

    /// The size after some steps, each a tenth of the middle size.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "some hundred percent at most")]
    pub fn resized(self, steps: i32) -> u32 {
        let percent = (self.factor() * 100.0).round() as u32;
        percent.saturating_add_signed(steps * 10).clamp(Self::PERCENT.0, Self::PERCENT.1)
    }
}

/// Where pressed keys are shown in a video, along its lower edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeysPlace {
    #[default]
    Center,
    Left,
    Right,
}

/// How pressed keys look in a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeysLook {
    /// On a dark plate, the last key filled.
    #[default]
    Filled,
    /// Each key as a cap of its own, without a plate.
    Caps,
    /// Words on a dark plate, and nothing around the keys.
    Plate,
}

/// What a new file is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Naming {
    #[default]
    Time,
    /// The title of the window that was in front, then the time.
    WindowAndTime,
}

/// What is captured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Monitor,
    Window,
    /// One tab of a browser. Only a video can be made of it.
    Tab,
    Region,
}

/// What the hotkeys do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Deed {
    /// Calls the ring of actions around the pointer.
    Ring,
    Picture,
    Video,
    Replay,
    LastRegion,
    HideKeys,
    /// Pauses the recording or goes on with it.
    Pause,
    /// Draws on the screen while it is recorded.
    Draw,
    /// Marks this moment of the recording.
    Mark,
    /// Records what is done step by step, or ends that.
    Steps,
    /// Brings the main window to the front, also out of the tray.
    Open,
}

impl Deed {
    pub const ALL: [Self; 11] = [
        Self::Ring,
        Self::Picture,
        Self::Video,
        Self::Replay,
        Self::LastRegion,
        Self::HideKeys,
        Self::Pause,
        Self::Draw,
        Self::Mark,
        Self::Steps,
        Self::Open,
    ];
}

/// The hotkeys, written as `ctrl+shift+Digit1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub ring: String,
    pub picture: String,
    pub video: String,
    pub replay: String,
    pub last_region: String,
    pub hide_keys: String,
    /// Empty at first, as are the next ones: they are wanted by few.
    pub pause: String,
    pub draw: String,
    pub mark: String,
    pub steps: String,
    pub open: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        let digit = |n: u8| format!("ctrl+shift+Digit{n}");
        Self {
            // the key below Escape, whatever is written on it
            ring: "alt+Backquote".to_owned(),
            picture: digit(1),
            video: digit(2),
            replay: digit(3),
            last_region: digit(4),
            hide_keys: digit(5),
            pause: String::new(),
            draw: String::new(),
            mark: String::new(),
            steps: String::new(),
            open: digit(6),
        }
    }
}

impl Hotkeys {
    #[must_use]
    pub fn get(&self, deed: Deed) -> &str {
        match deed {
            Deed::Ring => &self.ring,
            Deed::Picture => &self.picture,
            Deed::Video => &self.video,
            Deed::Replay => &self.replay,
            Deed::LastRegion => &self.last_region,
            Deed::HideKeys => &self.hide_keys,
            Deed::Pause => &self.pause,
            Deed::Draw => &self.draw,
            Deed::Mark => &self.mark,
            Deed::Steps => &self.steps,
            Deed::Open => &self.open,
        }
    }

    /// Whether Print Screen alone is one of them.
    #[must_use]
    pub fn need_print_screen(&self) -> bool {
        Deed::ALL.into_iter().any(|deed| self.get(deed).eq_ignore_ascii_case(PRINT_SCREEN))
    }

    /// Sets a hotkey, unless another deed already has it: then that deed is returned and nothing changes.
    pub fn set(&mut self, deed: Deed, keys: String) -> Result<(), Deed> {
        if let Some(taken) =
            Deed::ALL.into_iter().find(|d| *d != deed && !keys.is_empty() && self.get(*d).eq_ignore_ascii_case(&keys))
        {
            return Err(taken);
        }
        *match deed {
            Deed::Ring => &mut self.ring,
            Deed::Picture => &mut self.picture,
            Deed::Video => &mut self.video,
            Deed::Replay => &mut self.replay,
            Deed::LastRegion => &mut self.last_region,
            Deed::HideKeys => &mut self.hide_keys,
            Deed::Pause => &mut self.pause,
            Deed::Draw => &mut self.draw,
            Deed::Mark => &mut self.mark,
            Deed::Steps => &mut self.steps,
            Deed::Open => &mut self.open,
        } = keys;
        Ok(())
    }
}

/// The way a hotkey is written in the settings, from the key that was pressed; `None` for one that cannot be a hotkey: a
/// letter alone would be lost to every other program.
#[must_use]
pub fn hotkey_from(held: Held, key: &str) -> Option<String> {
    let key = match key {
        // the names some systems have for them
        "print" => "printscreen",
        "scroll_lock" => "scrolllock",
        // a system may tell what the key writes together with Shift
        key if held.shift => SHIFTED.iter().find(|(written, _)| *written == key).map_or(key, |(_, plain)| *plain),
        key => key,
    };
    let alone = ALONE.iter().find(|(name, ..)| *name == key);
    let mut letters = key.chars();
    let code = match (letters.next()?, letters.as_str()) {
        (c, "") if c.is_ascii_digit() => format!("Digit{c}"),
        (c, "") if c.is_ascii_alphabetic() => format!("Key{}", c.to_ascii_uppercase()),
        ('f' | 'F', number) if number.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => format!("F{number}"),
        _ => alone.or_else(|| NAMED.iter().find(|(name, ..)| *name == key))?.1.to_owned(),
    };
    if !(held.control || held.alt || held.system || code.starts_with('F') && code.len() <= 3 || alone.is_some()) {
        return None;
    }
    let mut parts: Vec<&str> = held.parts().collect();
    parts.push(&code);
    Some(parts.join("+"))
}

/// What the system itself does with keys a person may want for something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemUse {
    WindowMenu,
    NextApp,
    CloseApp,
}

/// Whether the system needs these keys, written as the settings write them, for something everybody uses.
#[must_use]
pub fn system_use(keys: &str) -> Option<SystemUse> {
    match keys {
        "alt+Space" => Some(SystemUse::WindowMenu),
        "alt+Tab" | "alt+Escape" => Some(SystemUse::NextApp),
        "alt+F4" => Some(SystemUse::CloseApp),
        _ => None,
    }
}

/// The other keys that can be a hotkey: as the interface names them, as the system does, and as a person reads them.
const NAMED: [(&str, &str, &str); 22] = [
    ("space", "Space", "Space"),
    ("insert", "Insert", "Insert"),
    ("home", "Home", "Home"),
    ("end", "End", "End"),
    ("pageup", "PageUp", "Page Up"),
    ("pagedown", "PageDown", "Page Down"),
    ("up", "ArrowUp", "↑"),
    ("down", "ArrowDown", "↓"),
    ("left", "ArrowLeft", "←"),
    ("right", "ArrowRight", "→"),
    ("enter", "Enter", "Enter"),
    ("-", "Minus", "-"),
    ("=", "Equal", "="),
    ("[", "BracketLeft", "["),
    ("]", "BracketRight", "]"),
    ("\\", "Backslash", "\\"),
    (";", "Semicolon", ";"),
    ("'", "Quote", "'"),
    (",", "Comma", ","),
    (".", "Period", "."),
    ("/", "Slash", "/"),
    ("`", "Backquote", "`"),
];

/// What the keys of digits and signs write together with Shift, and what they write without.
const SHIFTED: [(&str, &str); 21] = [
    ("!", "1"),
    ("@", "2"),
    ("#", "3"),
    ("$", "4"),
    ("%", "5"),
    ("^", "6"),
    ("&", "7"),
    ("*", "8"),
    ("(", "9"),
    (")", "0"),
    ("_", "-"),
    ("+", "="),
    ("{", "["),
    ("}", "]"),
    ("|", "\\"),
    (":", ";"),
    ("\"", "'"),
    ("<", ","),
    (">", "."),
    ("?", "/"),
    ("~", "`"),
];

/// Keys that write nothing, so that each can be a hotkey by itself. Many keyboards have them only behind Fn: what arrives then is
/// the key itself, and Fn is never heard of.
const ALONE: [(&str, &str, &str); 17] = [
    ("printscreen", "PrintScreen", "Print Screen"),
    ("pause", "Pause", "Pause"),
    ("scrolllock", "ScrollLock", "Scroll Lock"),
    ("mute", "AudioVolumeMute", "Mute"),
    ("volumedown", "AudioVolumeDown", "Volume Down"),
    ("volumeup", "AudioVolumeUp", "Volume Up"),
    ("playpause", "MediaPlayPause", "Play"),
    ("stopmedia", "MediaStop", "Stop"),
    ("nexttrack", "MediaTrackNext", "Next Track"),
    ("previoustrack", "MediaTrackPrevious", "Previous Track"),
    ("mail", "LaunchMail", "Mail"),
    ("player", "MediaSelect", "Player"),
    ("computer", "LaunchApp1", "Computer"),
    ("calculator", "LaunchApp2", "Calculator"),
    ("browserhome", "BrowserHome", "Browser Home"),
    ("browsersearch", "BrowserSearch", "Browser Search"),
    ("browserfavorites", "BrowserFavorites", "Browser Favorites"),
];

/// The hotkey that some systems keep for a snipping tool of their own.
pub const PRINT_SCREEN: &str = "PrintScreen";

/// The keys held together with another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a key of its own")]
pub struct Held {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub system: bool,
}

impl Held {
    fn parts(self) -> impl Iterator<Item = &'static str> {
        [(self.control, "ctrl"), (self.alt, "alt"), (self.shift, "shift"), (self.system, "super")]
            .into_iter()
            .filter_map(|(on, name)| on.then_some(name))
    }

    /// What is held, as a person reads it; empty for nothing.
    #[must_use]
    pub fn text(self) -> String {
        hotkey_text(&self.parts().collect::<Vec<_>>().join("+"))
    }
}

/// What this keyboard writes on the key below Escape.
static BELOW_ESCAPE: OnceLock<String> = OnceLock::new();

/// Told once at the start, by the system.
pub fn name_key_below_escape(name: String) {
    let _ = BELOW_ESCAPE.set(name);
}

/// A hotkey as a person reads it: `Ctrl + Shift + 1`; empty for one that is not set.
#[must_use]
pub fn hotkey_text(keys: &str) -> String {
    let name = |part: &str| match part {
        "ctrl" => "Ctrl".to_owned(),
        "alt" => "Alt".to_owned(),
        "shift" => "Shift".to_owned(),
        "super" => "Win".to_owned(),
        "Backquote" => BELOW_ESCAPE.get().map_or("`", String::as_str).to_owned(),
        key => NAMED.iter().chain(&ALONE).find(|(_, code, _)| *code == key).map_or_else(
            || key.trim_start_matches("Digit").trim_start_matches("Key").to_owned(),
            |(.., name)| (*name).to_owned(),
        ),
    };
    keys.split('+').map(name).collect::<Vec<_>>().join(" + ")
}

/// A region on the desktop, as it is written to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}

impl From<Area> for Region {
    fn from(a: Area) -> Self {
        Self { left: a.left, top: a.top, width: a.width, height: a.height }
    }
}

impl From<Region> for Area {
    fn from(r: Region) -> Self {
        Self { left: r.left, top: r.top, width: r.width, height: r.height }
    }
}

/// What follows a picture that was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AfterPicture {
    /// The tools stand at the picture, and nothing is kept before the person says so.
    #[default]
    Tools,
    /// It is only copied.
    Copy,
    /// It is saved, and a card shows it.
    Save,
}

/// Of what a recorded app is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppSound {
    #[default]
    ThisApp,
    Everything,
    Off,
}

/// What was set for one camera.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraTuning {
    /// `None` is automatic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<CameraMode>,
    /// By the name of what is set. One that is left to the camera is not here.
    pub values: BTreeMap<String, i32>,
    pub flicker: Flicker,
}

impl CameraTuning {
    /// The name of a control in the file.
    #[must_use]
    pub fn key(control: Control) -> String {
        format!("{control:?}").to_lowercase()
    }
}

/// The face in a video, wherever it is recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FaceSettings {
    #[serde(flatten)]
    pub look: FaceLook,
    /// How wide it is, in thousandths of the width of the video.
    pub width: u32,
    /// Its middle, in thousandths of the width and the height of the video.
    pub across: u32,
    pub down: u32,
    /// Whether it stands again where it was dragged to.
    pub remember: bool,
}

impl Default for FaceSettings {
    fn default() -> Self {
        Self { look: FaceLook::default(), width: 160, across: 110, down: 830, remember: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a switch of its own on the main window")]
pub struct Settings {
    pub language: Language,
    pub appearance: Appearance,
    /// The name of the colours, as the design system calls them.
    pub theme: String,
    /// What a video is made of.
    pub source: Source,
    /// What a picture is taken of. It is remembered apart: somebody who records the whole screen still snips a part of it.
    pub picture_source: Source,
    /// Records the parts apart, to be edited before a video is made of them.
    pub edit_first: bool,
    pub after_picture: AfterPicture,
    pub app_sound: AppSound,
    /// The camera that is used; empty for the first one.
    pub camera: String,
    pub cameras: BTreeMap<String, CameraTuning>,
    pub face: FaceSettings,
    /// The microphone that is used; empty for that of the system.
    pub microphone_id: String,
    /// Marks that are drawn on the screen while it is recorded go by themselves.
    pub ink_fades: bool,
    /// The bar of a recording is shown small.
    pub small_bar: bool,
    /// It stands upright at the side of the screen.
    pub upright_bar: bool,
    /// Whether the person has seen the first start.
    pub welcomed: bool,
    pub microphone: bool,
    pub system_sound: bool,
    pub keys: bool,
    pub clicks: bool,
    /// In videos.
    pub pointer: bool,
    /// The same in pictures, where it mostly covers something.
    pub picture_pointer: bool,
    pub webcam: bool,
    /// Seconds before a picture is taken, for menus that close when the pointer leaves.
    pub delay: u64,
    /// Whether the person knows that the app goes on in the tray when its window is closed.
    pub knows_tray: bool,
    pub fps: u32,
    /// The upload limit a fitted video stays under, in megabytes.
    pub limit_mb: u64,
    pub fit_limit: bool,
    /// Whether the last moments are always kept, and how many seconds.
    pub replay: bool,
    pub replay_seconds: u64,
    /// What of the desktop is kept: a monitor or a part of one. The main monitor when nothing was chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay_area: Option<Region>,
    /// Seconds the card after a picture stays; zero for until it is closed.
    pub card_seconds: u64,
    pub keys_place: KeysPlace,
    /// Where the person dragged them: their middle, in thousandths of the video. It counts more than the place above.
    pub keys_at: Option<(u32, u32)>,
    pub keys_look: KeysLook,
    pub keys_size: KeysSize,
    /// In percent, once they were made larger or smaller by hand.
    pub keys_percent: Option<u32>,
    /// Seconds pressed keys stay in the video.
    pub keys_seconds: u64,
    /// Typed letters are shown too, and not shortcuts alone.
    pub keys_typed: bool,
    /// A ring goes along with the pointer all the time.
    pub halo: bool,
    /// Closing the main window ends the app, which else goes on in the tray.
    pub close_quits: bool,
    /// A finished video is told by a small card, and not opened at once.
    pub card_after_video: bool,
    /// Pictures are saved as JPEG.
    pub jpeg: bool,
    /// Videos are offered as GIF first.
    pub gif: bool,
    /// The parts of an edited recording go to the bin once a video was made of them.
    pub tracks_go: bool,
    /// It is asked before a recording for which the microphone cannot be heard.
    pub asks_voice: bool,
    /// Where pictures and steps go; empty for the folder the system proposes.
    pub picture_folder: PathBuf,
    /// Where videos go; empty for the folder the system proposes.
    pub video_folder: PathBuf,
    pub naming: Naming,
    /// Days after which files of the app go to the bin; zero for never.
    pub keep_days: u32,
    /// Whether the app starts with the system, in the tray.
    pub open_at_login: bool,
    /// Whether taking a picture and recording can be heard.
    pub sounds: bool,
    pub hotkeys: Hotkeys,
    pub ring: RingSettings,
    /// Print Screen was taken from the system with the word of the person, and is given back when no hotkey needs it.
    pub took_print_screen: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_region: Option<Region>,
    /// Where the content of the main window was when it was closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_at: Option<Region>,
    /// What was recorded last, to be recorded once more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_recorded: Option<Region>,
}

/// What of the settings can be read. A value that means nothing to this version costs only itself, and not everything the person has
/// ever set.
fn readable(table: toml::Table) -> toml::Table {
    let reads = |table: toml::Table| table.try_into::<Settings>().is_ok();
    let one = |key: &str, value: toml::Value| toml::Table::from_iter([(key.to_owned(), value)]);
    let mut kept = toml::Table::new();
    for (key, value) in table {
        if reads(one(&key, value.clone())) {
            kept.insert(key, value);
        } else if let toml::Value::Table(inner) = value {
            let inner = inner.into_iter().filter(|(name, value)| reads(one(&key, one(name, value.clone()).into())));
            kept.insert(key.clone(), inner.collect::<toml::Table>().into());
        }
    }
    kept
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            appearance: Appearance::default(),
            theme: "github".to_owned(),
            source: Source::default(),
            picture_source: Source::Region,
            edit_first: false,
            after_picture: AfterPicture::default(),
            app_sound: AppSound::default(),
            camera: String::new(),
            cameras: BTreeMap::new(),
            face: FaceSettings::default(),
            microphone_id: String::new(),
            ink_fades: false,
            small_bar: false,
            upright_bar: false,
            welcomed: false,
            microphone: true,
            system_sound: true,
            keys: true,
            clicks: true,
            pointer: true,
            picture_pointer: false,
            webcam: false,
            delay: 0,
            knows_tray: false,
            fps: 30,
            limit_mb: 20,
            fit_limit: true,
            replay: false,
            replay_area: None,
            replay_seconds: 30,
            card_seconds: 8,
            keys_place: KeysPlace::default(),
            keys_at: None,
            keys_look: KeysLook::default(),
            keys_size: KeysSize::default(),
            keys_percent: None,
            keys_seconds: 2,
            keys_typed: true,
            halo: false,
            close_quits: false,
            card_after_video: false,
            jpeg: false,
            gif: false,
            tracks_go: false,
            asks_voice: true,
            picture_folder: PathBuf::new(),
            video_folder: PathBuf::new(),
            naming: Naming::default(),
            keep_days: 0,
            open_at_login: false,
            sounds: true,
            hotkeys: Hotkeys::default(),
            ring: RingSettings::default(),
            took_print_screen: false,
            last_region: None,
            home_at: None,
            last_recorded: None,
        }
    }
}

/// Why the settings could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{path}: {source}")]
    File { path: PathBuf, source: std::io::Error },
    #[error("{path}: {source}")]
    Read { path: PathBuf, source: toml::de::Error },
    #[error("the settings cannot be written: {0}")]
    Write(#[from] toml::ser::Error),
}

impl Settings {
    /// Reads them from a text; what it does not name is as usual.
    ///
    /// # Errors
    /// When it is not such a text.
    pub fn from_text(text: &str) -> Result<Self, toml::de::Error> {
        let settings: Self = match toml::from_str(text) {
            Ok(settings) => settings,
            Err(_) => readable(toml::from_str(text)?).try_into()?,
        };
        // it may be from a version that offered other rates
        Ok(Self { fps: usual_rate(settings.fps), ..settings })
    }

    /// # Errors
    /// When they cannot be written as a text.
    pub fn to_text(&self) -> Result<String, SettingsError> {
        Ok(toml::to_string_pretty(self)?)
    }

    #[must_use]
    pub fn extras(&self) -> Extras {
        Extras {
            microphone: self.microphone,
            system_sound: self.system_sound,
            keys: self.keys,
            clicks: self.clicks,
            webcam: self.webcam,
            halo: self.halo,
            pointer: self.pointer,
        }
    }

    #[must_use]
    pub fn keys_style(&self) -> KeysStyle {
        KeysStyle {
            place: self.keys_place,
            at: self.keys_at,
            look: self.keys_look,
            size: self.keys_size,
            percent: self.keys_percent,
            seconds: self.keys_seconds,
            typed: self.keys_typed,
        }
    }

    #[must_use]
    pub fn limit(&self) -> u64 {
        self.limit_mb * 1_000_000
    }

    #[must_use]
    pub fn replay_length(&self) -> Duration {
        Duration::from_secs(self.replay_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bad_value_costs_only_itself() {
        let text = "fps = 24\nkeep_days = \"soon\"\ntheme = \"nord\"\nsource = \"moon\"\n[hotkeys]\nreplay = false\nvideo = \"F9\"";
        let settings = Settings::from_text(text).unwrap();
        assert_eq!((settings.fps, settings.theme.as_str(), settings.hotkeys.video.as_str()), (24, "nord", "F9"));
        let usual = Settings::default();
        assert_eq!((settings.keep_days, settings.source), (usual.keep_days, usual.source));
        assert_eq!(settings.hotkeys.replay, usual.hotkeys.replay);
        assert!(Settings::from_text("fps = [").is_err(), "this is no such text at all");
    }

    #[test]
    fn an_old_file_with_few_entries_opens() {
        let settings: Settings =
            toml::from_str("language = \"vietnamese\"\ngone = 1\n[hotkeys]\nvideo = \"F9\"").unwrap();
        assert_eq!(settings.language, Language::Vietnamese);
        assert_eq!(settings.hotkeys.video, "F9");
        assert_eq!(settings.hotkeys.picture, Hotkeys::default().picture);
        assert_eq!(settings.limit_mb, 20);
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let last_region = Some(Region { left: -5, top: 6, width: 7, height: 8 });
        let settings = Settings { last_region, webcam: true, ..Settings::default() };
        let text = toml::to_string_pretty(&settings).unwrap();
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn a_pressed_key_becomes_a_hotkey_and_can_be_read() {
        let held = Held { control: true, shift: true, ..Held::default() };
        let keys = hotkey_from(held, "k").unwrap();
        assert_eq!(keys, "ctrl+shift+KeyK");
        assert_eq!(hotkey_text(&keys), "Ctrl + Shift + K");
        assert_eq!(hotkey_text("alt+super+F9"), "Alt + Win + F9");
        assert_eq!(hotkey_from(Held::default(), "f9").as_deref(), Some("F9"));
        assert_eq!(hotkey_from(Held { shift: true, ..Held::default() }, "a"), None);
        assert_eq!(hotkey_from(Held::default(), "f1").as_deref(), Some("F1"));
        assert_eq!(
            hotkey_from(held, "pageup").map(|keys| hotkey_text(&keys)).as_deref(),
            Some("Ctrl + Shift + Page Up")
        );
        let shifted = Held { control: true, shift: true, ..Held::default() };
        assert_eq!(hotkey_from(shifted, "!").as_deref(), Some("ctrl+shift+Digit1"));
        assert_eq!(hotkey_from(shifted, "1").as_deref(), Some("ctrl+shift+Digit1"));
        assert_eq!(shifted.text(), "Ctrl + Shift");
        let print = hotkey_from(Held::default(), "printscreen").unwrap();
        assert_eq!((print.as_str(), hotkey_text(&print).as_str()), (PRINT_SCREEN, "Print Screen"));
        assert_eq!(hotkey_from(Held::default(), "print").as_deref(), Some(PRINT_SCREEN));
        assert_eq!(hotkey_from(held, "pause").map(|keys| keys.ends_with("+Pause")), Some(true));
        assert_eq!(hotkey_from(Held::default(), "space"), None, "it is needed to write");
        assert_eq!(hotkey_from(held, "tab"), None);
    }

    #[test]
    fn keys_grow_by_hand_and_stay_within_reason() {
        let style = KeysStyle { size: KeysSize::Large, ..KeysStyle::default() };
        assert_eq!(style.resized(1), 160);
        let by_hand = |percent| KeysStyle { percent: Some(percent), ..style };
        assert!((by_hand(80).factor() - 0.8).abs() < 1e-9, "what was done by hand counts");
        assert_eq!((by_hand(290).resized(5), by_hand(55).resized(-5)), (300, 50));
    }

    #[test]
    fn two_deeds_never_share_a_hotkey() {
        let mut keys = Hotkeys::default();
        assert_eq!(keys.set(Deed::Video, "CTRL+SHIFT+digit1".into()), Err(Deed::Picture));
        assert_eq!(keys.set(Deed::Video, "ctrl+alt+KeyR".into()), Ok(()));
        assert_eq!(keys.get(Deed::Video), "ctrl+alt+KeyR");
    }
}
