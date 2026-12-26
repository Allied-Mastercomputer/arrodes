//! The Windows backend: one adapter for each port of the core. Empty on other systems.
#![cfg(windows)]
#![allow(unsafe_code, reason = "the Windows API is unsafe to call; each block says why it is sound")]

mod clip;
mod files;
mod films;
mod input;
mod letters;
mod record;
mod replay;
mod screen;
mod shell;
mod sound;
mod watch;
mod webcam;

mod window;

pub use shell::{FirstCopy, WindowsShell};

use std::path::PathBuf;
use std::sync::Arc;

use arrodes_core::capability::{Capabilities, Support};
use arrodes_core::port::System;

/// Where the settings are kept, and the folders proposed for pictures and for videos.
#[must_use]
pub fn folders() -> (PathBuf, PathBuf, PathBuf) {
    let folder = |name| std::env::var_os(name).map_or_else(std::env::temp_dir, PathBuf::from);
    let home = folder("USERPROFILE");
    let made = |kind| home.join(kind).join("Arrodes");
    (folder("APPDATA").join("Arrodes").join("settings.toml"), made("Pictures"), made("Videos"))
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

/// Everything Windows provides.
#[must_use]
pub fn system() -> System {
    let letters = Arc::new(letters::GdiLetters);
    System {
        capabilities: Capabilities {
            window_capture: Support::Ready,
            system_audio: Support::Ready,
            global_hotkeys: Support::Ready,
            input_overlay: Support::Ready,
        },
        screen: Arc::new(screen::Desktop),
        clipboard: Arc::new(clip::SystemClipboard),
        recorder: Arc::new(record::WindowsRecorder::new(letters.clone())),
        letters,
        films: Arc::new(films::MediaFoundation),
        watcher: Arc::new(watch::HookWatcher),
        files: Arc::new(files::Explorer),
        own_windows: Arc::new(window::AppWindows),
    }
}
