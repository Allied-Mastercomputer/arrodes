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
mod source;
mod speaker;
mod stream;
mod watch;
mod window;
mod x11;

pub use shell::{FirstCopy, LinuxShell};

use std::ffi::OsString;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use arrodes_common::easel::Pen;
use arrodes_common::{Folders, SettingsFile, TabRecorder};
use arrodes_core::capability::{Capabilities, Support};
use arrodes_core::port::{OwnWindows, System};
use arrodes_core::ring::NoEars;
use wayland_client::Connection;

/// The name of the compositor, once the windows go through `XWayland`.
static COMPOSITOR: OnceLock<OsString> = OnceLock::new();

/// Has the windows drawn through `XWayland`, where they can stand on the monitor they are meant for and over the others.
/// The interface goes there when `WAYLAND_DISPLAY` is not set. With `ARRODES_WAYLAND` set, or without `XWayland`, all
/// stays as it is. It has to come before anything else of the app, as long as nothing else reads the environment.
pub fn choose_windows() {
    let Some(name) = std::env::var_os("WAYLAND_DISPLAY") else { return };
    if std::env::var_os("ARRODES_WAYLAND").is_none() && x11::XWindows::open().is_some() {
        let _ = COMPOSITOR.set(name);
        std::env::remove_var("WAYLAND_DISPLAY");
    }
}

/// What `WAYLAND_DISPLAY` was, for the programs the app starts.
fn compositor_name() -> Option<&'static OsString> {
    COMPOSITOR.get()
}

/// The connection to the compositor, which tells of screens and keys wherever the windows go.
fn compositor() -> Option<Connection> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Connection::connect_to_env().ok();
    }
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let socket = runtime.join(compositor_name().map_or_else(|| "wayland-0".into(), PathBuf::from));
    Connection::from_socket(UnixStream::connect(socket).ok()?).ok()
}

/// The windows can be placed only where they go through `XWayland`.
fn own_windows() -> Arc<dyn OwnWindows> {
    let placed = std::env::var_os("WAYLAND_DISPLAY").is_none().then(x11::XWindows::open).flatten();
    placed.map_or_else(|| Arc::new(window::AppWindows) as Arc<dyn OwnWindows>, |windows| Arc::new(windows))
}

/// Where the log is kept.
#[must_use]
pub fn logs() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(std::env::temp_dir, PathBuf::from);
    let set = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
    set.unwrap_or_else(|| home.join(".local").join("state")).join("arrodes").join("logs")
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
    let (points, keys) = (portal::tells_pointer(), input::is_allowed());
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
            wide_regions: if portal::takes_several() { Support::Ready } else { Support::Unavailable },
            app_menus: Support::Unavailable,
            system_audio: Support::Ready,
            global_hotkeys: Support::Ready,
            input_overlay: if keys { Support::Ready } else { Support::NeedsPermission },
            // only a screen cast tells where the pointer is, and only the input devices when it is pressed
            pointer_places: if points { Support::Ready } else { Support::Unavailable },
            click_places: match (points, keys) {
                (true, true) => Support::Ready,
                (true, false) => Support::NeedsPermission,
                (false, _) => Support::Unavailable,
            },
            // the pictures of the portal are without the pointer
            pointer_pictures: Support::Unavailable,
            // no program can keep its windows out of a recording
            own_windows: Support::Unavailable,
            tab_capture: Support::Ready,
            screen_drawing: Support::Unavailable,
        },
        screen: Arc::new(screen::Desktop),
        cameras: Arc::new(camera::V4lCameras),
        clipboard: Arc::new(clip::SystemClipboard::default()),
        recorder: Arc::new(record::LinuxRecorder::new(writer.clone())),
        writer: writer.clone(),
        microphone: Arc::new(sound::DefaultMicrophone),
        tabs: Arc::new(TabRecorder::new(browsers.clone(), films.clone(), library.clone())),
        browsers,
        films,
        library,
        settings: Arc::new(SettingsFile),
        watcher: Arc::new(watch::DeviceWatcher),
        files: Arc::new(files::Desktop { writer }),
        own_windows: own_windows(),
        ring: Arc::new(NoEars),
        speaker: Arc::new(speaker::SystemSpeaker),
    }
}
