//! The Arrodes desktop app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(
    not(any(windows, target_os = "linux")),
    allow(dead_code, reason = "no other system has a backend yet, so nothing starts there")
)]

mod brand;
mod clock;
#[cfg_attr(
    not(any(windows, target_os = "linux")),
    allow(unused_imports, reason = "only a system with a backend opens the desk")
)]
mod screens;
mod studio;
mod words;

#[cfg(target_os = "linux")]
use arrodes_linux as backend;
#[cfg(target_os = "linux")]
use arrodes_linux::LinuxShell as SystemShell;
#[cfg(windows)]
use arrodes_windows as backend;
#[cfg(windows)]
use arrodes_windows::WindowsShell as SystemShell;

#[cfg(any(windows, target_os = "linux"))]
fn main() {
    use arrodes_core::port::IN_TRAY;
    use gpui_kit::{AppContext, Entity, Global, QuitMode};

    /// Keeps the windows and the studio for as long as the app runs, also while no window is open.
    struct Running(#[allow(dead_code, reason = "held, not read")] Entity<screens::Desk>);

    impl Global for Running {}

    #[cfg(target_os = "linux")]
    backend::choose_windows();
    // before the first copy is called, so that it finds them
    let handed = arrodes_common::handed::leave(
        &arrodes_common::handed::place(&backend::logs()),
        std::env::args().skip(1).filter(|argument| argument != IN_TRAY),
    );
    // a second copy only calls the first one to the front
    let Some(first) = backend::FirstCopy::claim() else { return };
    arrodes_common::log::start(&backend::logs(), env!("CARGO_PKG_VERSION"));
    let in_tray = std::env::args().any(|argument| argument == IN_TRAY);
    gpui_kit::application().with_assets(brand::Assets).run(move |cx| {
        cx.set_quit_mode(QuitMode::Explicit);
        cx.on_app_quit(|_| async { arrodes_common::log::end() }).detach();
        if let Err(error) = allied_gpui::init(cx) {
            // the letters of the system stand in for those of the design
            tracing::error!(%error, "the letters of the design cannot be used");
        }
        let (settings, pictures, videos) = backend::folders();
        #[cfg(windows)]
        backend::stand_firm();
        backend::log_memory();
        let (logs, machine) = (backend::logs(), backend::machine());
        let places = studio::Places {
            settings,
            pictures,
            videos,
            aside: logs.with_file_name("unsaved"),
            handed: arrodes_common::handed::place(&logs),
            logs,
            machine,
        };
        tracing::info!(machine = places.machine, in_tray, "the machine");
        match SystemShell::new(first) {
            Ok(shell) => {
                let system = backend::system();
                let studio = cx.new(|cx| studio::Studio::new(system, Box::new(shell), places, cx));
                let desk = cx.new(|cx| {
                    let mut desk = screens::Desk::new(studio, cx);
                    if handed {
                        desk.open_handed(cx);
                    } else if !in_tray {
                        desk.open_first(cx);
                    }
                    desk
                });
                cx.set_global(Running(desk));
            }
            Err(error) => {
                tracing::error!(%error, "the app cannot start: no hotkeys and no tray");
                cx.quit();
            }
        }
    });
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("Arrodes runs on Windows and Linux.");
    std::process::exit(1);
}
