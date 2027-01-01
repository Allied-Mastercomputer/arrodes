//! The Windows backend: one adapter for each port of the core. Empty on other systems.
#![cfg(windows)]
#![allow(unsafe_code, reason = "the Windows API is unsafe to call; each block says why it is sound")]

mod awake;
mod browsers;
mod cameras;
mod clip;
mod edited;
mod encoder;
mod fall;
mod fetch;
mod files;
mod films;
mod guard;
mod hide;
mod input;
mod media;
mod player;
mod raw;
mod record;
mod replay;
mod rights;
mod ring;
mod screen;
mod shell;
mod sound;
mod speaker;
mod transcoder;
mod typing;
mod watch;

mod window;

pub use fall::stand_firm;
pub use shell::{FirstCopy, WindowsShell};

use std::path::PathBuf;
use std::sync::Arc;

use arrodes_common::easel::Pen;
use arrodes_common::{Folders, SettingsFile, TabRecorder};
use arrodes_core::capability::{Capabilities, Support};
use arrodes_core::port::System;
use windows::core::GUID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// Where the settings are kept, and the folders proposed for pictures and for videos.
#[must_use]
pub fn folders() -> (PathBuf, PathBuf, PathBuf) {
    let folder = |name| std::env::var_os(name).map_or_else(std::env::temp_dir, PathBuf::from);
    let home = folder("USERPROFILE");
    // the file explorer may show another folder under this name, such as one that is kept in the cloud
    let made = |kind: &str, known| {
        let plain = home.join(kind).join("Arrodes");
        // what is there already is not left behind
        if plain.is_dir() {
            plain
        } else {
            known_folder(known).map_or(plain, |folder| folder.join("Arrodes"))
        }
    };
    let settings = folder("APPDATA").join("Arrodes").join("settings.toml");
    (settings, made("Pictures", &FOLDERID_Pictures), made("Videos", &FOLDERID_Videos))
}

/// Where the log is kept: on this machine, and not in what Windows carries along to others.
#[must_use]
pub fn logs() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("Arrodes").join("logs")
}

/// Where Windows keeps a folder of the person.
fn known_folder(which: &GUID) -> Option<PathBuf> {
    // SAFETY: the text Windows hands out is read once and then given back.
    unsafe {
        let text = SHGetKnownFolderPath(which, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.as_ptr().cast_const().cast()));
        path
    }
}

/// One line about this machine, for a bug report.
#[must_use]
pub fn machine() -> String {
    let version = windows::System::Profile::AnalyticsInfo::VersionInfo()
        .and_then(|info| info.DeviceFamilyVersion())
        .ok()
        .and_then(|text| text.to_string().parse::<u64>().ok())
        .map_or(0, |number| number >> 16 & 0xffff);
    // Windows 11 still calls itself version 10; its builds begin at 22000
    let name = if version >= 22_000 { "Windows 11" } else { "Windows 10" };
    format!("{name} ({version})")
}

/// Writes into the log how much memory the app holds after its start, and from time to time later.
pub fn log_memory() {
    std::thread::spawn(|| {
        for wait in [1, 9, 50].into_iter().chain(std::iter::repeat(600)) {
            std::thread::sleep(std::time::Duration::from_secs(wait));
            tracing::info!("memory: {} MB", record::memory() / 1_048_576);
        }
    });
}

/// Everything Windows provides.
#[must_use]
pub fn system() -> System {
    let writer = Arc::new(Pen::new("Segoe UI", []));
    let (browsers, films, library) = (
        Arc::new(browsers::InstalledBrowsers),
        Arc::new(films::MediaFoundation { writer: writer.clone() }),
        Arc::new(Folders),
    );
    if let Some(name) = ring::name_below_escape() {
        arrodes_core::settings::name_key_below_escape(name);
    }
    System {
        capabilities: Capabilities {
            window_capture: Support::Ready,
            wide_regions: Support::Ready,
            app_menus: if record::shows_menus() { Support::Ready } else { Support::Unavailable },
            system_audio: Support::Ready,
            global_hotkeys: Support::Ready,
            input_overlay: Support::Ready,
            pointer_places: Support::Ready,
            click_places: Support::Ready,
            pointer_pictures: Support::Ready,
            own_windows: Support::Ready,
            tab_capture: Support::Ready,
            screen_drawing: Support::Ready,
        },
        screen: Arc::new(screen::Desktop),
        cameras: Arc::new(cameras::WindowsCameras),
        clipboard: Arc::new(clip::SystemClipboard),
        recorder: Arc::new(record::WindowsRecorder::new(writer.clone())),
        writer: writer.clone(),
        microphone: Arc::new(sound::DefaultMicrophone),
        tabs: Arc::new(TabRecorder::new(browsers.clone(), films.clone(), library.clone())),
        browsers,
        films,
        library,
        settings: Arc::new(SettingsFile),
        watcher: Arc::new(watch::HookWatcher),
        files: Arc::new(files::Explorer { writer }),
        own_windows: Arc::new(window::AppWindows),
        ring: Arc::new(ring::HookEars),
        speaker: Arc::new(speaker::SystemSpeaker),
    }
}
