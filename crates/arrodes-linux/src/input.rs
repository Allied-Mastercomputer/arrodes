//! Key presses and mouse buttons of every program, read from the input devices of the kernel. Wayland has no other way,
//! and it needs the right to read `/dev/input` (the `input` group). Nothing is written down here.
//!
//! Reading the devices follows the capture helper of `OpenScreen` (MIT, see THIRD-PARTY-NOTICES.md). The devices tell
//! which keys were pressed, not which letters they make: the names are those of a US keyboard.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use arrodes_core::port::{PortError, PortResult};
use arrodes_core::typed::Press;
use evdev::{Device, EventSummary, KeyCode};

/// How often the devices are looked at.
const LOOK: Duration = Duration::from_millis(10);

/// Something the person did.
#[derive(Debug, Clone)]
pub enum Heard {
    /// The keys, such as `Ctrl + S`, and whether Ctrl, Alt or the system key was held.
    Keys { press: Press, command: bool },
    /// A mouse button went down. Where, the devices do not tell.
    Down,
}

fn devices() -> impl Iterator<Item = Device> {
    evdev::enumerate().map(|(_, device)| device).filter(|device| {
        device.supported_keys().is_some_and(|keys| keys.contains(KeyCode::KEY_A) || keys.contains(KeyCode::BTN_LEFT))
    })
}

pub fn is_allowed() -> bool {
    devices().next().is_some()
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a key of its own")]
struct Held {
    control: bool,
    alt: bool,
    shift: bool,
    system: bool,
}

impl Held {
    /// Takes a key that is only held along; `false` for every other key.
    fn take(&mut self, key: KeyCode, down: bool) -> bool {
        match key {
            KeyCode::KEY_LEFTCTRL | KeyCode::KEY_RIGHTCTRL => self.control = down,
            KeyCode::KEY_LEFTALT | KeyCode::KEY_RIGHTALT => self.alt = down,
            KeyCode::KEY_LEFTSHIFT | KeyCode::KEY_RIGHTSHIFT => self.shift = down,
            KeyCode::KEY_LEFTMETA | KeyCode::KEY_RIGHTMETA => self.system = down,
            _ => return false,
        }
        true
    }

    fn press(&self, key: KeyCode) -> Heard {
        let name = format!("{key:?}");
        let name = name.strip_prefix("KEY_").unwrap_or(&name);
        let command = self.control || self.alt || self.system;
        let symbol = match name {
            "SPACE" => Some(" "),
            "MINUS" => Some("-"),
            "EQUAL" => Some("="),
            "COMMA" => Some(","),
            "DOT" => Some("."),
            "SLASH" => Some("/"),
            "SEMICOLON" => Some(";"),
            "APOSTROPHE" => Some("'"),
            _ => None,
        };
        let text = match symbol {
            Some(symbol) => symbol.to_owned(),
            None if name.len() == 1 && (self.shift || command) => name.to_owned(),
            None if name.len() == 1 => name.to_lowercase(),
            None => {
                let mut letters = name.chars();
                letters.next().into_iter().chain(letters.flat_map(char::to_lowercase)).collect()
            }
        };
        let held = [
            (self.control, "Ctrl"),
            (self.system, "Super"),
            (self.alt, "Alt"),
            (self.shift && (command || text.len() > 1), "Shift"),
        ];
        let mut keys: Vec<&str> = held.into_iter().filter_map(|(held, name)| held.then_some(name)).collect();
        keys.push(&text);
        let press = Press { text: keys.join(" + "), back: key == KeyCode::KEY_BACKSPACE, sent: false };
        Heard::Keys { press, command }
    }
}

/// A running listener; dropping it stops listening.
pub struct Input(Arc<AtomicBool>);

impl Input {
    pub fn listen(listener: impl Fn(Heard) + Send + 'static) -> PortResult<Self> {
        let mut all: Vec<Device> = devices().filter(|device| device.set_nonblocking(true).is_ok()).collect();
        if all.is_empty() {
            return Err(PortError::failed(
                "keys and clicks",
                "the input devices may not be read; join the \"input\" group",
            ));
        }
        let running = Arc::new(AtomicBool::new(true));
        let still = running.clone();
        std::thread::spawn(move || {
            let mut held = Held::default();
            while still.load(Ordering::Relaxed) {
                for device in &mut all {
                    // nothing to read is an error too
                    let Ok(events) = device.fetch_events() else { continue };
                    for event in events {
                        let EventSummary::Key(_, key, value) = event.destructure() else { continue };
                        // 0 is up, 1 is down, 2 is a repeat
                        if held.take(key, value != 0) || value == 0 {
                            continue;
                        }
                        if [KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT].contains(&key) {
                            listener(Heard::Down);
                        } else if !format!("{key:?}").starts_with("BTN_") {
                            listener(held.press(key));
                        }
                    }
                }
                std::thread::sleep(LOOK);
            }
        });
        Ok(Self(running))
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}
