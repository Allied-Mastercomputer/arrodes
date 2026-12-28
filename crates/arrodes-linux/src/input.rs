//! Key presses and mouse buttons of every program, read from the input devices of the kernel. Wayland has no other way,
//! and it needs the right to read `/dev/input` (the `input` group). Nothing is written down here.
//!
//! Reading the devices follows the capture helper of `OpenScreen` (MIT, see THIRD-PARTY-NOTICES.md). The devices tell
//! which keys were pressed, not which letters they make: that is asked of `xkbcommon`, with the layout the desktop is set
//! to when listening begins.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use arrodes_core::port::{PortError, PortResult};
use arrodes_core::typed::Press;
use evdev::{Device, EventSummary, KeyCode, LedCode};
use xkbcommon::xkb;

/// The codes of `xkbcommon` are those of the kernel, this much higher.
const XKB_OFFSET: u16 = 8;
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

/// The layout in use and its variant, from what the desktop says are the input sources last used and all of them.
fn layout() -> (String, String) {
    let sources = |key: &str| {
        let told = Command::new("gsettings").args(["get", "org.gnome.desktop.input-sources", key]).output().ok()?;
        first_layout(&String::from_utf8_lossy(&told.stdout))
    };
    sources("mru-sources").or_else(|| sources("sources")).unwrap_or_default()
}

/// The first keyboard layout in a list such as `[('ibus', 'Unikey'), ('xkb', 'us+intl')]`.
fn first_layout(sources: &str) -> Option<(String, String)> {
    let name = sources.split("('xkb', '").nth(1)?.split('\'').next()?;
    let (layout, variant) = name.split_once('+').unwrap_or((name, ""));
    Some((layout.to_owned(), variant.to_owned()))
}

fn code(key: KeyCode) -> xkb::Keycode {
    xkb::Keycode::new(u32::from(key.code() + XKB_OFFSET))
}

/// Which keys are held and locked, and what they make together with the layout.
struct Keyboard {
    state: xkb::State,
    /// Never told of a key: it says what a key makes on its own.
    plain: xkb::State,
}

impl Keyboard {
    /// An empty layout is the one the environment names.
    fn open(layout: &str, variant: &str) -> Option<Self> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap =
            xkb::Keymap::new_from_names(&context, "", "", layout, variant, None, xkb::KEYMAP_COMPILE_NO_FLAGS)?;
        Some(Self { state: xkb::State::new(&keymap), plain: xkb::State::new(&keymap) })
    }

    fn turn(&mut self, key: KeyCode, down: bool) {
        let way = if down { xkb::KeyDirection::Down } else { xkb::KeyDirection::Up };
        self.state.update_key(code(key), way);
    }

    fn holds(&self, modifier: &str) -> bool {
        self.state.mod_name_is_active(modifier, xkb::STATE_MODS_EFFECTIVE)
    }

    /// What a press of a key writes or does; `None` for a key that is only held along.
    fn press(&self, key: KeyCode) -> Option<Heard> {
        let held_along = ["Shift_", "Control_", "Alt_", "Super_", "Meta_", "Hyper_", "ISO_Level3", "ISO_Level5"];
        let sym = xkb::keysym_get_name(self.state.key_get_one_sym(code(key)));
        if held_along.iter().any(|start| sym.starts_with(start)) {
            return None;
        }
        let (control, alt) = (self.holds(xkb::MOD_NAME_CTRL), self.holds(xkb::MOD_NAME_ALT));
        let (system, shift) = (self.holds(xkb::MOD_NAME_LOGO), self.holds(xkb::MOD_NAME_SHIFT));
        let command = control || alt || system;
        // a shortcut is named by the key, writing by what comes out of it
        let made = if command { &self.plain } else { &self.state }.key_get_utf8(code(key));
        let printed = !made.is_empty() && !made.chars().any(char::is_control);
        let text = if printed {
            if command {
                made.to_uppercase()
            } else {
                made
            }
        } else {
            let name = format!("{key:?}");
            let name = name.strip_prefix("KEY_").unwrap_or(&name);
            let mut letters = name.chars();
            letters.next().into_iter().chain(letters.flat_map(char::to_lowercase)).collect()
        };
        let held = [(control, "Ctrl"), (system, "Super"), (alt, "Alt"), (shift && (command || !printed), "Shift")];
        let mut keys: Vec<&str> = held.into_iter().filter_map(|(held, name)| held.then_some(name)).collect();
        keys.push(&text);
        let press = Press { text: keys.join(" + "), back: key == KeyCode::KEY_BACKSPACE, sent: false };
        Some(Heard::Keys { press, command })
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
            let (layout, variant) = layout();
            // a layout that is not known to the library still leaves the one of the environment
            let Some(mut keyboard) = Keyboard::open(&layout, &variant).or_else(|| Keyboard::open("", "")) else {
                arrodes_core::log::note(format_args!("no keyboard layout: pressed keys are not shown"));
                return;
            };
            let locked = |device: &Device| device.get_led_state().is_ok_and(|lit| lit.contains(LedCode::LED_CAPSL));
            if all.iter().any(locked) {
                keyboard.turn(KeyCode::KEY_CAPSLOCK, true);
                keyboard.turn(KeyCode::KEY_CAPSLOCK, false);
            }
            while still.load(Ordering::Relaxed) {
                for device in &mut all {
                    // nothing to read is an error too
                    let Ok(events) = device.fetch_events() else { continue };
                    for event in events {
                        let EventSummary::Key(_, key, value) = event.destructure() else { continue };
                        if [KeyCode::BTN_LEFT, KeyCode::BTN_RIGHT].contains(&key) {
                            if value == 1 {
                                listener(Heard::Down);
                            }
                        } else if !format!("{key:?}").starts_with("BTN_") {
                            // 0 is up, 1 is down, 2 is a repeat; what is held is as the keys stood before this one
                            let heard = (value != 0).then(|| keyboard.press(key)).flatten();
                            if value != 2 {
                                keyboard.turn(key, value == 1);
                            }
                            if let Some(heard) = heard {
                                listener(heard);
                            }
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

#[cfg(test)]
mod tests {
    use super::{first_layout, Heard, Keyboard};
    use evdev::KeyCode;

    fn typed(layout: &str, held: &[KeyCode], key: KeyCode) -> Option<String> {
        let mut keyboard = Keyboard::open(layout, "")?;
        for held in held {
            keyboard.turn(*held, true);
        }
        keyboard.press(key).map(|heard| match heard {
            Heard::Keys { press, .. } => press.text,
            Heard::Down => String::new(),
        })
    }

    #[test]
    fn a_press_is_named_by_the_layout() {
        assert_eq!(typed("us", &[], KeyCode::KEY_A).as_deref(), Some("a"));
        assert_eq!(typed("us", &[KeyCode::KEY_LEFTSHIFT], KeyCode::KEY_1).as_deref(), Some("!"));
        assert_eq!(typed("us", &[KeyCode::KEY_LEFTCTRL], KeyCode::KEY_S).as_deref(), Some("Ctrl + S"));
        assert_eq!(typed("fr", &[], KeyCode::KEY_A).as_deref(), Some("q"));
        assert_eq!(typed("de", &[KeyCode::KEY_RIGHTALT], KeyCode::KEY_Q).as_deref(), Some("@"));
        assert_eq!(typed("us", &[], KeyCode::KEY_ENTER).as_deref(), Some("Enter"));
        assert_eq!(typed("us", &[], KeyCode::KEY_LEFTSHIFT), None);
    }

    #[test]
    fn caps_lock_makes_capitals() {
        let mut keyboard = Keyboard::open("us", "").unwrap();
        keyboard.turn(KeyCode::KEY_CAPSLOCK, true);
        keyboard.turn(KeyCode::KEY_CAPSLOCK, false);
        assert!(matches!(keyboard.press(KeyCode::KEY_A), Some(Heard::Keys { press, .. }) if press.text == "A"));
    }

    #[test]
    fn the_first_keyboard_layout_of_the_desktop_is_taken() {
        let layout = |name: &str, variant: &str| Some((name.to_owned(), variant.to_owned()));
        assert_eq!(first_layout("[('ibus', 'Unikey'), ('xkb', 'us')]"), layout("us", ""));
        assert_eq!(first_layout("[('xkb', 'us+intl')]"), layout("us", "intl"));
        assert_eq!(first_layout("@a(ss) []"), None);
    }
}
