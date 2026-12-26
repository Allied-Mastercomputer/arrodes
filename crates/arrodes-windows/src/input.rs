//! Listens to key presses and clicks in every application, to draw them into a recording. It runs only while an
//! [`Input`] is alive, keeps nothing but the last keys and the last click, and writes nothing down.

use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyNameTextW, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
    LLKHF_EXTENDED, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
};

use crate::Error;

/// How long keys stay on the picture after the press.
const KEYS_STAY: Duration = Duration::from_millis(1500);
/// How long the mark of a click stays after the button is up.
const CLICK_STAYS: Duration = Duration::from_millis(350);

struct Last {
    keys: Option<(String, Instant)>,
    click: Option<((i32, i32), Instant)>,
    held: bool,
}

static LAST: Mutex<Last> = Mutex::new(Last { keys: None, click: None, held: false });

fn last() -> MutexGuard<'static, Last> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The keys to show now, such as `Ctrl + S`.
#[must_use]
pub fn keys() -> Option<String> {
    last().keys.as_ref().filter(|(_, at)| at.elapsed() < KEYS_STAY).map(|(keys, _)| keys.clone())
}

/// Where to mark a click now, in desktop pixels.
#[must_use]
pub fn click() -> Option<(i32, i32)> {
    let last = last();
    last.click.filter(|(_, at)| last.held || at.elapsed() < CLICK_STAYS).map(|(place, _)| place)
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: the call only reads the state of a key.
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    state < 0
}

/// Whether Esc is held down now, whichever window has the focus.
#[must_use]
pub fn escape_is_down() -> bool {
    is_down(VK_ESCAPE)
}

/// The running listener; dropping it stops listening.
pub struct Input {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Input {
    pub fn listen() -> Result<Self, Error> {
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            // SAFETY: the hooks live on this thread, which runs the message loop they need, and are removed before it
            // ends; the callbacks are plain functions.
            unsafe {
                let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0);
                let failed = keyboard.as_ref().err().or(mouse.as_ref().err()).cloned();
                let _ = ready.send(failed.map_or(Ok(GetCurrentThreadId()), Err));
                let mut message = MSG::default();
                if keyboard.is_ok() && mouse.is_ok() {
                    while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {}
                }
                for hook in [keyboard, mouse].into_iter().flatten() {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
        });
        let thread_id = started.recv().map_err(|_| Error::Capture("the key listener ended early".into()))??;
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
        *last() = Last { keys: None, click: None, held: false };
    }
}

unsafe extern "system" fn on_key(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 && matches!(u32::try_from(what.0), Ok(WM_KEYDOWN | WM_SYSKEYDOWN)) {
        // SAFETY: for this hook and a code of 0 or more, Windows passes a KBDLLHOOKSTRUCT.
        let key = unsafe { *(data.0 as *const KBDLLHOOKSTRUCT) };
        let modifiers = [VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
        if !modifiers.iter().any(|m| u32::from(m.0) == key.vkCode) {
            let held = [(VK_CONTROL, "Ctrl"), (VK_LWIN, "Win"), (VK_MENU, "Alt"), (VK_SHIFT, "Shift")];
            let mut parts: Vec<String> =
                held.into_iter().filter(|(k, _)| is_down(*k)).map(|(_, name)| name.to_owned()).collect();
            parts.push(name_of(&key));
            last().keys = Some((parts.join(" + "), Instant::now()));
        }
    }
    // SAFETY: every hook passes the event on.
    unsafe { CallNextHookEx(None, code, what, data) }
}

fn name_of(key: &KBDLLHOOKSTRUCT) -> String {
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
                let mut last = last();
                last.click = Some(((place.x, place.y), Instant::now()));
                last.held = true;
            }
            Ok(WM_LBUTTONUP | WM_RBUTTONUP) => {
                let mut last = last();
                last.held = false;
                if let Some((_, at)) = last.click.as_mut() {
                    *at = Instant::now();
                }
            }
            _ => {}
        }
    }
    // SAFETY: every hook passes the event on.
    unsafe { CallNextHookEx(None, code, what, data) }
}
