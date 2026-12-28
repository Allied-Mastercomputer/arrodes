//! What the app asks for its own windows. Wayland lets no program place or raise its windows, hide them from a capture
//! or make clicks fall through from outside: the interface does what it can with its toolkit, the rest is not offered.

use arrodes_core::area::Area;
use arrodes_core::port::OwnWindows;

/// Whether the desktop is set to move things.
pub fn wants_motion() -> bool {
    let asked = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output();
    asked.map_or(true, |answer| !answer.stdout.starts_with(b"false"))
}

pub struct AppWindows;

impl OwnWindows for AppWindows {
    fn hide_from_capture(&self, _: isize) {}

    fn let_clicks_through(&self, _: isize, _: bool) {}

    fn place(&self, _: isize, _: Area) {}

    fn resize(&self, _: isize, _: u32, _: u32) {}

    fn show_quietly(&self, _: isize, _: Area) {}

    fn wants_motion(&self) -> bool {
        wants_motion()
    }

    fn start_move(&self, _: isize) {}

    fn stand_still(&self, _: isize) {}

    fn put_on_top(&self, _: isize) {}
}
