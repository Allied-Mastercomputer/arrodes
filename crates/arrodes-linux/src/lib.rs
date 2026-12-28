//! The Linux backend: one adapter for each port of the core, for a Wayland desktop. Empty on other systems.
//!
//! Screen, recording and hotkeys go through the desktop portals, pictures and sound through `GStreamer`.
#![cfg(target_os = "linux")]

mod browsers;
mod camera;
mod clip;
mod edited;
mod files;
mod films;
mod input;
mod keymap;
mod media;
mod player;
mod portal;
mod record;
mod replay;
mod screen;
mod shell;
mod sound;
mod speaker;
mod watch;
mod window;

pub use shell::{FirstCopy, LinuxShell};

use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;

use arrodes_common::easel::Pen;
use arrodes_common::{Folders, SettingsFile, TabRecorder};
use arrodes_core::capability::{Capabilities, Support};
use arrodes_core::port::System;
use wayland_client::Connection;

/// The connection to the compositor. It is also asked when `WAYLAND_DISPLAY` is taken away, which is done to have the
/// windows drawn through `XWayland`: screens and keys are still told by the compositor, at its usual socket.
fn compositor() -> Option<Connection> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Connection::connect_to_env().ok();
    }
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    Connection::from_socket(UnixStream::connect(runtime.join("wayland-0")).ok()?).ok()
}

/// Where the settings are kept, and the folders proposed for pictures and for videos.
#[must_use]
pub fn folders() -> (PathBuf, PathBuf, PathBuf) {
    let home = std::env::var_os("HOME").map_or_else(std::env::temp_dir, PathBuf::from);
    let set = |name| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let settings = set("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("arrodes").join("settings.toml");
    let listed = std::fs::read_to_string(settings.ancestors().nth(2).unwrap_or(&home).join("user-dirs.dirs"));
    let listed = listed.unwrap_or_default();
    let made =
        |key: &str, plain: &str| user_folder(&listed, key, &home).unwrap_or_else(|| home.join(plain)).join("Arrodes");
    (settings, made("XDG_PICTURES_DIR", "Pictures"), made("XDG_VIDEOS_DIR", "Videos"))
}

/// A folder of `user-dirs.dirs`, where the desktop keeps the folders under the names of its language.
fn user_folder(listed: &str, key: &str, home: &std::path::Path) -> Option<PathBuf> {
    let value = listed.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))?.trim_matches('"');
    match value.strip_prefix("$HOME/") {
        Some(rest) if !rest.is_empty() => Some(home.join(rest)),
        _ => Some(PathBuf::from(value)).filter(|path| path.is_absolute() && path != home),
    }
}

/// One line about this machine, for a bug report.
#[must_use]
pub fn machine() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|line| line.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"');
    let read = |name| std::env::var(name).unwrap_or_default();
    format!("{name} ({} {})", read("XDG_CURRENT_DESKTOP"), read("XDG_SESSION_TYPE"))
}

/// Writes into the log how much memory the app holds after its start, and from time to time later.
pub fn log_memory() {
    std::thread::spawn(|| {
        for wait in [1, 9, 50].into_iter().chain(std::iter::repeat(600)) {
            std::thread::sleep(std::time::Duration::from_secs(wait));
            let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            let held = status.lines().find_map(|line| line.strip_prefix("VmRSS:")).unwrap_or("?").trim();
            arrodes_core::log::note(format_args!("memory: {held}"));
        }
    });
}

/// Everything a Linux desktop provides.
#[must_use]
pub fn system() -> System {
    portal::register();
    if let Err(error) = gstreamer::init() {
        arrodes_core::log::note(format_args!("GStreamer cannot start: {error}"));
    }
    replay::forget_old();
    let writer = Arc::new(Pen::new("sans-serif", []));
    let (browsers, films, library) = (
        Arc::new(browsers::InstalledBrowsers),
        Arc::new(films::Gstreamer { writer: writer.clone() }),
        Arc::new(Folders),
    );
    System {
        capabilities: Capabilities {
            // Wayland shows no app the windows of another: the person picks one in the dialog of the portal instead
            window_capture: Support::Unavailable,
            app_menus: Support::Unavailable,
            system_audio: Support::Ready,
            global_hotkeys: Support::Ready,
            input_overlay: if input::is_allowed() { Support::Ready } else { Support::NeedsPermission },
            // no program is told where the pointer is, nor may it put its windows where it wants them
            pointer_places: Support::Unavailable,
            own_windows: Support::Unavailable,
            tab_capture: Support::Ready,
            screen_drawing: Support::Unavailable,
        },
        screen: Arc::new(screen::Desktop),
        cameras: Arc::new(camera::V4lCameras),
        clipboard: Arc::new(clip::SystemClipboard::default()),
        recorder: Arc::new(record::LinuxRecorder::new(writer.clone())),
        writer,
        microphone: Arc::new(sound::DefaultMicrophone),
        tabs: Arc::new(TabRecorder::new(browsers.clone(), films.clone(), library.clone())),
        browsers,
        films,
        library,
        settings: Arc::new(SettingsFile),
        watcher: Arc::new(watch::DeviceWatcher),
        files: Arc::new(files::Desktop),
        own_windows: Arc::new(window::AppWindows),
        speaker: Arc::new(speaker::SystemSpeaker),
    }
}
