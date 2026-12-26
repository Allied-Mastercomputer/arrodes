//! The Arrodes desktop app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code, reason = "no other system has a backend yet, so nothing starts there"))]

mod clock;
mod studio;
mod words;

#[cfg(windows)]
fn main() {
    use gpui_kit::{AppContext, Entity, Global};

    /// Keeps the studio for as long as the app runs, also while no window is open.
    struct Running(#[allow(dead_code, reason = "held, not read")] Entity<studio::Studio>);

    impl Global for Running {}

    // a second copy only calls the first one to the front
    let Some(first) = arrodes_windows::FirstCopy::claim() else { return };
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let (settings, pictures, videos) = arrodes_windows::folders();
        let places = studio::Places { settings, pictures, videos, machine: arrodes_windows::machine() };
        match arrodes_windows::WindowsShell::new(first) {
            Ok(shell) => {
                let system = arrodes_windows::system();
                let studio = cx.new(|cx| studio::Studio::new(system, Box::new(shell), places, cx));
                cx.set_global(Running(studio));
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
