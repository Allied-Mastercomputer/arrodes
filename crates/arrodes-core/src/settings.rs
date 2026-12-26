//! What the person has set, kept in a TOML file. A missing or unknown entry takes its default, so an older or newer file
//! still opens.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::area::Area;
use crate::markup::{Ink, Weight};
use crate::port::Extras;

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

/// Where pressed keys are shown in a video, along its lower edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeysPlace {
    #[default]
    Center,
    Left,
    Right,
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
    Monitor,
    Window,
    #[default]
    Region,
}

/// What the hotkeys do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Deed {
    Picture,
    Video,
    Replay,
    LastRegion,
    HideKeys,
}

impl Deed {
    pub const ALL: [Self; 5] = [Self::Picture, Self::Video, Self::Replay, Self::LastRegion, Self::HideKeys];
}

/// The hotkeys, written as `ctrl+shift+Digit1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub picture: String,
    pub video: String,
    pub replay: String,
    pub last_region: String,
    pub hide_keys: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        let digit = |n: u8| format!("ctrl+shift+Digit{n}");
        Self { picture: digit(1), video: digit(2), replay: digit(3), last_region: digit(4), hide_keys: digit(5) }
    }
}

impl Hotkeys {
    #[must_use]
    pub fn get(&self, deed: Deed) -> &str {
        match deed {
            Deed::Picture => &self.picture,
            Deed::Video => &self.video,
            Deed::Replay => &self.replay,
            Deed::LastRegion => &self.last_region,
            Deed::HideKeys => &self.hide_keys,
        }
    }

    /// Sets a hotkey, unless another deed already has it: then that deed is returned and nothing changes.
    pub fn set(&mut self, deed: Deed, keys: String) -> Result<(), Deed> {
        if let Some(taken) = Deed::ALL.into_iter().find(|d| *d != deed && self.get(*d).eq_ignore_ascii_case(&keys)) {
            return Err(taken);
        }
        *match deed {
            Deed::Picture => &mut self.picture,
            Deed::Video => &mut self.video,
            Deed::Replay => &mut self.replay,
            Deed::LastRegion => &mut self.last_region,
            Deed::HideKeys => &mut self.hide_keys,
        } = keys;
        Ok(())
    }
}

/// The way a hotkey is written in the settings, from the key that was pressed; `None` for one that cannot be a hotkey: a
/// letter alone would be lost to every other program.
#[must_use]
pub fn hotkey_from(held: Held, key: &str) -> Option<String> {
    let mut letters = key.chars();
    let code = match (letters.next()?, letters.as_str()) {
        (c, "") if c.is_ascii_digit() => format!("Digit{c}"),
        (c, "") if c.is_ascii_alphabetic() => format!("Key{}", c.to_ascii_uppercase()),
        ('f' | 'F', number) if number.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => format!("F{number}"),
        _ => return None,
    };
    if !(held.control || held.alt || held.system || code.starts_with('F') && code.len() <= 3) {
        return None;
    }
    let parts = [(held.control, "ctrl"), (held.alt, "alt"), (held.shift, "shift"), (held.system, "super")];
    let held = parts.into_iter().filter(|(on, _)| *on).map(|(_, name)| name);
    Some(held.chain([code.as_str()]).collect::<Vec<_>>().join("+"))
}

/// The keys held together with another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a key of its own")]
pub struct Held {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub system: bool,
}

/// A hotkey as a person reads it: `Ctrl + Shift + 1`.
#[must_use]
pub fn hotkey_text(keys: &str) -> String {
    let name = |part: &str| match part {
        "ctrl" => "Ctrl".to_owned(),
        "alt" => "Alt".to_owned(),
        "shift" => "Shift".to_owned(),
        "super" => "Win".to_owned(),
        key => key.trim_start_matches("Digit").trim_start_matches("Key").to_owned(),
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a switch of its own on the main window")]
pub struct Settings {
    pub language: Language,
    pub appearance: Appearance,
    pub source: Source,
    pub microphone: bool,
    pub system_sound: bool,
    pub keys: bool,
    pub clicks: bool,
    pub pointer: bool,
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
    pub ink: Ink,
    pub weight: Weight,
    /// Seconds the card after a picture stays; zero for until it is closed.
    pub card_seconds: u64,
    pub keys_place: KeysPlace,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_region: Option<Region>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            appearance: Appearance::default(),
            source: Source::default(),
            microphone: true,
            system_sound: true,
            keys: true,
            clicks: true,
            pointer: true,
            webcam: false,
            delay: 0,
            knows_tray: false,
            fps: 30,
            limit_mb: 20,
            fit_limit: true,
            replay: false,
            replay_area: None,
            replay_seconds: 30,
            ink: Ink::default(),
            weight: Weight::default(),
            card_seconds: 8,
            keys_place: KeysPlace::default(),
            picture_folder: PathBuf::new(),
            video_folder: PathBuf::new(),
            naming: Naming::default(),
            keep_days: 0,
            open_at_login: false,
            sounds: true,
            hotkeys: Hotkeys::default(),
            last_region: None,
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
    /// The settings in `path`, or the defaults when there is no such file yet.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|source| SettingsError::Read { path: path.to_owned(), source }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(SettingsError::File { path: path.to_owned(), source }),
        }
    }

    /// Writes a new file and puts it in place of the old one, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let text = toml::to_string_pretty(self)?;
        let new = path.with_extension("new");
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&new, text))
            .and_then(|()| std::fs::rename(&new, path));
        written.map_err(|source| SettingsError::File { path: path.to_owned(), source })
    }

    #[must_use]
    pub fn extras(&self) -> Extras {
        Extras {
            microphone: self.microphone,
            system_sound: self.system_sound,
            keys: self.keys,
            clicks: self.clicks,
            webcam: self.webcam,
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
        assert_eq!(hotkey_from(held, "enter"), None);
    }

    #[test]
    fn two_deeds_never_share_a_hotkey() {
        let mut keys = Hotkeys::default();
        assert_eq!(keys.set(Deed::Video, "CTRL+SHIFT+digit1".into()), Err(Deed::Picture));
        assert_eq!(keys.set(Deed::Video, "ctrl+alt+KeyR".into()), Ok(()));
        assert_eq!(keys.get(Deed::Video), "ctrl+alt+KeyR");
    }
}
