//! Listens to key presses and clicks in every application, for as long as an [`Input`] lives. What is heard goes only to
//! the listener given; nothing is written down here.

use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::sync::{mpsc, Once};
use std::thread::JoinHandle;

use arrodes_core::port::{PortError, PortResult};
use arrodes_core::typed::Press;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_PACKET, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
    LLKHF_EXTENDED, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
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
        arrodes_core::log::note("a key or a click was lost");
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
        let modifiers = [VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
        if !modifiers.iter().any(|m| u32::from(m.0) == key.vkCode) {
            let command = [VK_CONTROL, VK_LWIN, VK_MENU].into_iter().any(is_down);
            let held = [(VK_CONTROL, "Ctrl"), (VK_LWIN, "Win"), (VK_MENU, "Alt"), (VK_SHIFT, "Shift")];
            let shift = is_down(VK_SHIFT);
            HEARD.call_once(|| arrodes_core::log::note("the first key was heard"));
            let name = name_of(&key);
            let mut letters = name.chars();
            let letter = letters.next().filter(|c| c.is_alphabetic() && letters.next().is_none());
            let text = match letter {
                _ if name.is_empty() => {
                    // SAFETY: every hook passes the event on.
                    return unsafe { CallNextHookEx(None, code, what, data) };
                }
                // sent letters are what they are; keys carry the name of the capital letter
                Some(_) if key.vkCode == u32::from(VK_PACKET.0) => name,
                Some(letter) if !command && shift => letter.to_uppercase().to_string(),
                Some(letter) if !command => letter.to_lowercase().to_string(),
                _ => {
                    let held = held.into_iter().filter(|(k, _)| is_down(*k)).map(|(_, name)| name.to_owned());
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

/// Says once that keys arrive, never which.
static HEARD: Once = Once::new();

fn name_of(key: &KBDLLHOOKSTRUCT) -> String {
    if key.vkCode == u32::from(VK_PACKET.0) {
        // programs for writing Vietnamese and other languages send letters instead of keys
        return u16::try_from(key.scanCode)
            .ok()
            .and_then(|letter| String::from_utf16(&[letter]).ok())
            .unwrap_or_default();
    }
    let extended = u32::from(key.flags.contains(LLKHF_EXTENDED));
    let place = (key.scanCode << 16) | (extended << 24);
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
