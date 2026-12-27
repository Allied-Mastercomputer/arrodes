//! The Arrodes desktop app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code, reason = "no other system has a backend yet, so nothing starts there"))]

mod brand;
mod clock;
#[cfg_attr(not(windows), allow(unused_imports, reason = "only the Windows start opens the desk"))]
mod screens;
mod studio;
mod words;

#[cfg(windows)]
fn main() {
    use arrodes_core::port::IN_TRAY;
    use gpui_kit::{AppContext, Entity, Global, QuitMode};

    /// Keeps the windows and the studio for as long as the app runs, also while no window is open.
    struct Running(#[allow(dead_code, reason = "held, not read")] Entity<screens::Desk>);

    impl Global for Running {}

    // a second copy only calls the first one to the front
    let Some(first) = arrodes_windows::FirstCopy::claim() else { return };
    let in_tray = std::env::args().any(|argument| argument == IN_TRAY);
    gpui_kit::application().with_assets(brand::Assets).run(move |cx| {
        cx.set_quit_mode(QuitMode::Explicit);
        if let Err(error) = allied_gpui::init(cx) {
            // the letters of the system stand in for those of the design
            eprintln!("Arrodes: {error}");
        }
        let (settings, pictures, videos) = arrodes_windows::folders();
        arrodes_core::log::start(&settings);
        arrodes_core::log::note(concat!("Arrodes ", env!("CARGO_PKG_VERSION")));
        arrodes_windows::stand_firm();
        arrodes_windows::log_memory();
        let places = studio::Places { settings, pictures, videos, machine: arrodes_windows::machine() };
        match arrodes_windows::WindowsShell::new(first) {
            Ok(shell) => {
                let system = arrodes_windows::system();
                let studio = cx.new(|cx| studio::Studio::new(system, Box::new(shell), places, cx));
                let desk = cx.new(|cx| {
                    let mut desk = screens::Desk::new(studio, cx);
                    if !in_tray {
                        desk.open_first(cx);
                    }
                    desk
                });
                cx.set_global(Running(desk));
            }
            Err(error) => {
                eprintln!("Arrodes: {error}");
                cx.quit();
            }
        }
    });
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Arrodes runs on Windows; Linux comes next.");
    std::process::exit(1);
}
