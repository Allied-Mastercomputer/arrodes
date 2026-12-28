//! The keyboard layout the system types with, asked of the compositor: it hands its own table of keys to whoever asks for
//! the keyboard, also to a program without a window. Asking for it this way is what other programs that show pressed keys
//! on Wayland do.

use std::fs::File;
use std::os::unix::fs::FileExt;

use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_keyboard, wl_registry, wl_seat};
use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle, WEnum};
use xkbcommon::xkb;

/// The table as text, once it has come.
#[derive(Default)]
struct Asked(Option<String>);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Asked {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Asked: ignore wl_seat::WlSeat);

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Asked {
    fn event(
        asked: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wl_keyboard::Event::Keymap { format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), fd, size } = event
        else {
            return;
        };
        let mut bytes = vec![0; size as usize];
        if File::from(fd).read_exact_at(&mut bytes, 0).is_ok() {
            // it ends with a zero
            bytes.pop_if(|last| *last == 0);
            asked.0 = String::from_utf8(bytes).ok();
        }
    }
}

fn text() -> Option<String> {
    let connection = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Asked>(&connection).ok()?;
    let seat: wl_seat::WlSeat = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
    seat.get_keyboard(&queue.handle(), ());
    let mut asked = Asked::default();
    queue.roundtrip(&mut asked).ok()?;
    asked.0
}

/// The table of the compositor; where it gives none, the one the environment names.
pub fn current() -> Option<xkb::Keymap> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    text()
        .and_then(|text| {
            xkb::Keymap::new_from_string(&context, text, xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS)
        })
        .or_else(|| xkb::Keymap::new_from_names(&context, "", "", "", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS))
}
