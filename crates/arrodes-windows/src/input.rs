//! Listens to key presses and clicks in every application, for as long as an [`Input`] lives. What is heard goes only to
//! the listener given; nothing is written down here.

use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::sync::{mpsc, Once};
use std::thread::JoinHandle;

use arrodes_core::port::{PortError, PortResult};
use arrodes_core::typed::{Halves, Press};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, GetKeyState, GetKeyboardLayout, MapVirtualKeyW, ToUnicodeEx, MAPVK_VK_TO_VSC_EX,
    VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_NEXT, VK_NUMLOCK, VK_PACKET, VK_PAUSE, VK_PRIOR, VK_RCONTROL, VK_RIGHT,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SNAPSHOT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
};

/// Something the person did.
#[derive(Debug, Clone)]
pub enum Heard {
    /// The keys, such as `Ctrl + S`, and whether Ctrl, Alt or Win was held.
    Keys {
        press: Press,
        command: bool,
    },
    Down((i32, i32)),
    Up,
}

type Listener = Box<dyn Fn(Heard) + Send>;

thread_local! {
    /// The hooks are plain functions and cannot carry a listener, so it stands here. Each thread has hooks and a listener of
    /// its own, and no key press waits for another thread.
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
    /// Whether Caps Lock is on. Asked once and followed from then on: Windows tells it reliably only to a thread that has the keyboard.
    static CAPITALS: Cell<bool> = const { Cell::new(false) };
    /// The first half of a letter that a program sends in two.
    static HALVES: Cell<Halves> = Cell::new(Halves::default());
}

/// A running listener; dropping it stops listening.
pub struct Input {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Input {
    /// Calls `listener` for everything the person does. It must return fast: Windows waits for it.
    pub fn listen(listener: impl Fn(Heard) + Send + 'static) -> PortResult<Self> {
        let failed = |e: String| PortError::Failed { what: "keys and clicks", why: e };
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            LISTENER.set(Some(Box::new(listener)));
            // SAFETY: the call only reads the state of a key.
            CAPITALS.set(unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 == 1);
            // every key and every move of the mouse on this machine passes here, also while the encoder uses all of it
            // SAFETY: the call changes only the priority of this thread.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
            run_hooks(&ready);
        });
        let thread_id = started
            .recv()
            .map_err(|_| failed("the listener ended early".into()))?
            .map_err(|e: windows::core::Error| failed(e.to_string()))?;
        Ok(Self { thread_id, thread: Some(thread) })
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        // SAFETY: the message only ends the loop of our own thread.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run_hooks(ready: &mpsc::Sender<windows::core::Result<u32>>) {
    // SAFETY: the hooks live on this thread, which runs the message loop they need, and are removed before it ends; the
    // callbacks are plain functions.
    unsafe {
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0);
        let failed = keyboard.as_ref().err().or(mouse.as_ref().err()).cloned();
        let works = failed.is_none();
        let _ = ready.send(failed.map_or(Ok(GetCurrentThreadId()), Err));
        let mut message = MSG::default();
        while works && GetMessageW(&raw mut message, None, 0, 0).0 > 0 {}
        for hook in [keyboard, mouse].into_iter().flatten() {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
}

/// Tells the listener of the hooks of this thread.
fn tell(heard: Heard) {
    // a panic must not go through Windows, which called this: it would end the app
    let told = std::panic::catch_unwind(AssertUnwindSafe(|| {
        LISTENER.with_borrow(|listener| {
            if let Some(listener) = listener {
                listener(heard);
            }
        });
    }));
    if told.is_err() {
        tracing::warn!("a key or a click was lost");
    }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: the call only reads the state of a key.
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    state < 0
}

unsafe extern "system" fn on_key(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 && matches!(u32::try_from(what.0), Ok(WM_KEYDOWN | WM_SYSKEYDOWN)) {
        // SAFETY: for this hook and a code of 0 or more, Windows passes a KBDLLHOOKSTRUCT.
        let key = unsafe { *(data.0 as *const KBDLLHOOKSTRUCT) };
        // held down it repeats itself, and is turned only once
        if key.vkCode == u32::from(VK_CAPITAL.0) && !is_down(VK_CAPITAL) {
            CAPITALS.set(!CAPITALS.get());
        }
        let modifiers = [VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
        if !modifiers.iter().any(|m| u32::from(m.0) == key.vkCode) {
            let packet = key.vkCode == u32::from(VK_PACKET.0);
            let third = if packet { None } else { third_letter(&key) };
            let windows = is_down(VK_LWIN) || is_down(VK_RWIN);
            let (control, alt, shift) = (is_down(VK_CONTROL), is_down(VK_MENU), is_down(VK_SHIFT));
            let command = third.is_none() && (control || windows || alt);
            let held = [(control, "Ctrl"), (windows, "Win"), (alt, "Alt"), (shift, "Shift")];
            HEARD.call_once(|| tracing::info!("the first key was heard"));
            let is_whole = packet || third.is_some();
            let name = third.map_or_else(|| name_of(&key), String::from);
            let mut letters = name.chars();
            let letter = letters.next().filter(|c| c.is_alphabetic() && letters.next().is_none());
            let text = match letter {
                _ if name.is_empty() => {
                    // SAFETY: every hook passes the event on.
                    return unsafe { CallNextHookEx(None, code, what, data) };
                }
                // these letters are what they are; keys carry the name of the capital letter
                _ if is_whole => name,
                Some(letter) if !command && shift != CAPITALS.get() => letter.to_uppercase().to_string(),
                Some(letter) if !command => letter.to_lowercase().to_string(),
                _ => {
                    let held = held.into_iter().filter(|(down, _)| *down).map(|(_, name)| name.to_owned());
                    held.chain([name]).collect::<Vec<String>>().join(" + ")
                }
            };
            let (back, sent) = (key.vkCode == u32::from(VK_BACK.0), key.flags.contains(LLKHF_INJECTED));
            tell(Heard::Keys { press: Press { text, back, sent }, command });
        }
    }
    // SAFETY: every hook passes the event on.
    unsafe { CallNextHookEx(None, code, what, data) }
}

/// The third letter of a key, which `AltGr` gives, such as `@` on many keyboards. Windows tells `AltGr` as Ctrl and Alt together, so
/// without this it would look like a shortcut. `None` when the key has no such letter.
fn third_letter(key: &KBDLLHOOKSTRUCT) -> Option<char> {
    const DOWN: u8 = 0x80;
    /// The state of the keyboard stays as it is: a dead key that waits for its letter must not be used up.
    const ONLY_LOOK: u32 = 4;
    if !(is_down(VK_CONTROL) && is_down(VK_RMENU)) {
        return None;
    }
    let mut keys = [0_u8; 256];
    let shift = is_down(VK_SHIFT).then_some(VK_SHIFT);
    for held in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU].into_iter().chain(shift) {
        if let Some(state) = keys.get_mut(usize::from(held.0)) {
            *state = DOWN;
        }
    }
    let mut letters = [0_u16; 8];
    // SAFETY: the calls only read; the keys and the letters are passed with their lengths.
    let count = unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        ToUnicodeEx(key.vkCode, key.scanCode, &keys, &mut letters, ONLY_LOOK, Some(layout))
    };
    let letters = letters.get(..usize::try_from(count).ok()?)?;
    char::decode_utf16(letters.iter().copied()).next()?.ok().filter(|letter| !letter.is_control())
}

/// Says once that keys arrive, never which.
static HEARD: Once = Once::new();

/// Where a key is, and whether it is one of those that were added to the first keyboards. Windows looks up some of the added ones
/// as the keys of the number pad that do the same, and they would be named after those.
fn place_of(key: u32, looked_up: u32) -> (u32, bool) {
    const ADDED: [VIRTUAL_KEY; 11] =
        [VK_PRIOR, VK_NEXT, VK_END, VK_HOME, VK_LEFT, VK_UP, VK_RIGHT, VK_DOWN, VK_INSERT, VK_DELETE, VK_NUMLOCK];
    let is = |other: VIRTUAL_KEY| key == u32::from(other.0);
    if is(VK_PAUSE) {
        (0x45, false)
    } else if is(VK_SNAPSHOT) {
        (0x37, true)
    } else {
        (looked_up & 0xFF, looked_up >> 8 == 0xE0 || ADDED.into_iter().any(is))
    }
}

fn name_of(key: &KBDLLHOOKSTRUCT) -> String {
    if key.vkCode == u32::from(VK_PACKET.0) {
        // programs for writing Vietnamese and other languages send letters instead of keys
        let mut halves = HALVES.get();
        let letter = u16::try_from(key.scanCode).ok().and_then(|half| halves.take(half));
        HALVES.set(halves);
        return letter.map_or_default(String::from);
    }
    // programs that send keys often leave out where the key is
    let (code, extended) = if key.scanCode == 0 {
        // SAFETY: the call only looks the key up.
        place_of(key.vkCode, unsafe { MapVirtualKeyW(key.vkCode, MAPVK_VK_TO_VSC_EX) })
    } else {
        (key.scanCode, key.flags.contains(LLKHF_EXTENDED))
    };
    let place = (code << 16) | (u32::from(extended) << 24);
    let mut name = [0_u16; 32];
    // SAFETY: the buffer is passed as a slice with its length.
    let length = unsafe { GetKeyNameTextW(place.cast_signed(), &mut name) };
    String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or_default().min(name.len())])
}

unsafe extern "system" fn on_mouse(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        match u32::try_from(what.0) {
            Ok(WM_LBUTTONDOWN | WM_RBUTTONDOWN) => {
                // SAFETY: for this hook and a code of 0 or more, Windows passes an MSLLHOOKSTRUCT.
                let place = unsafe { (*(data.0 as *const MSLLHOOKSTRUCT)).pt };
                tell(Heard::Down((place.x, place.y)));
            }
            Ok(WM_LBUTTONUP | WM_RBUTTONUP) => tell(Heard::Up),
            _ => {}
        }
    }
    // SAFETY: every hook passes the event on.
    unsafe { CallNextHookEx(None, code, what, data) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_without_its_place_is_not_taken_for_one_of_the_number_pad() {
        let place = |key: VIRTUAL_KEY, looked_up| place_of(u32::from(key.0), looked_up);
        assert_eq!(place(VK_HOME, 0x47), (0x47, true));
        assert_eq!(place(VK_DELETE, 0x53), (0x53, true));
        assert_eq!(place(VK_PAUSE, 0xE11D), (0x45, false), "it would be named Ctrl");
        assert_eq!(place(VK_SNAPSHOT, 0x54), (0x37, true));
        assert_eq!(place_of(0x5B, 0xE05B), (0x5B, true), "the Windows key");
        assert_eq!(place_of(0x41, 0x1E), (0x1E, false));
    }
}
