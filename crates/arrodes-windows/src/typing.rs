//! The keys no window is told of, heard while a new hotkey is typed: Windows says nothing of a press of Print Screen to a window,
//! and the interface knows no keys for sound and the like. Many keyboards have all of them behind Fn.

use std::cell::{Cell, RefCell};
use std::sync::mpsc;
use std::thread::JoinHandle;

use arrodes_core::port::{PortError, PortResult};
use arrodes_core::settings::Held;
use windows::core::w;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Registry::{
    RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_BROWSER_FAVORITES, VK_BROWSER_HOME, VK_BROWSER_SEARCH, VK_CANCEL, VK_CONTROL,
    VK_LAUNCH_APP1, VK_LAUNCH_APP2, VK_LAUNCH_MAIL, VK_LAUNCH_MEDIA_SELECT, VK_LWIN, VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP, VK_MENU, VK_PAUSE, VK_RWIN, VK_SCROLL, VK_SHIFT,
    VK_SNAPSHOT, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, PostThreadMessageW,
    SendMessageTimeoutW, SetWindowsHookExW, UnhookWindowsHookEx, HWND_BROADCAST, KBDLLHOOKSTRUCT, MSG,
    SMTO_ABORTIFHUNG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SETTINGCHANGE, WM_SYSKEYDOWN,
};

/// Each of these keys, by the name the hotkeys of the settings know. Pause together with Ctrl is a key of its own.
const KEYS: [(VIRTUAL_KEY, &str); 18] = [
    (VK_SNAPSHOT, "printscreen"),
    (VK_PAUSE, "pause"),
    (VK_CANCEL, "pause"),
    (VK_SCROLL, "scrolllock"),
    (VK_VOLUME_MUTE, "mute"),
    (VK_VOLUME_DOWN, "volumedown"),
    (VK_VOLUME_UP, "volumeup"),
    (VK_MEDIA_PLAY_PAUSE, "playpause"),
    (VK_MEDIA_STOP, "stopmedia"),
    (VK_MEDIA_NEXT_TRACK, "nexttrack"),
    (VK_MEDIA_PREV_TRACK, "previoustrack"),
    (VK_LAUNCH_MAIL, "mail"),
    (VK_LAUNCH_MEDIA_SELECT, "player"),
    (VK_LAUNCH_APP1, "computer"),
    (VK_LAUNCH_APP2, "calculator"),
    (VK_BROWSER_HOME, "browserhome"),
    (VK_BROWSER_SEARCH, "browsersearch"),
    (VK_BROWSER_FAVORITES, "browserfavorites"),
];

/// The first Windows 11. From there on Print Screen belongs to the snipping tool of the system unless the person says otherwise.
const FIRST_TO_KEEP_IT: u32 = 22000;

thread_local! {
    /// The hook is a plain function and cannot carry anything, so the way to the interface stands here.
    static TELL: RefCell<Option<mpsc::Sender<Typed>>> = const { RefCell::new(None) };
    static WANTED: Cell<Wanted> = const { Cell::new(Wanted::NewHotkey) };
    /// Print Screen was kept from the system, and is not let go of yet.
    static KEPT: Cell<bool> = const { Cell::new(false) };
}

/// A key, and what was held with it.
pub type Typed = (Held, &'static str);

/// Which keys are heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// All of them, while a window of this app has the keyboard.
    NewHotkey,
    /// Print Screen alone, in every program. Windows can go on opening its snipping tool until the next sign-in although its setting
    /// says otherwise, so the key is taken before it comes there.
    PrintScreen,
}

/// Listens for as long as it lives.
pub struct Typing {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    typed: mpsc::Receiver<Typed>,
}

impl Typing {
    pub fn listen(wanted: Wanted) -> PortResult<Self> {
        let failed = |e: String| PortError::Failed { what: "keys", why: e };
        let (tell, typed) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            TELL.set(Some(tell));
            WANTED.set(wanted);
            // SAFETY: the hook lives on this thread, which runs the message loop it needs, and is removed before it ends.
            unsafe {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
                let _ = ready.send(hook.as_ref().map(|_| GetCurrentThreadId()).map_err(Clone::clone));
                let Ok(hook) = hook else { return };
                let mut message = MSG::default();
                while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
            }
        });
        let thread_id = started
            .recv()
            .map_err(|_| failed("the listener ended early".into()))?
            .map_err(|e: windows::core::Error| failed(e.to_string()))?;
        Ok(Self { thread_id, thread: Some(thread), typed })
    }

    pub fn next(&self) -> Option<Typed> {
        self.typed.try_recv().ok()
    }
}

impl Drop for Typing {
    fn drop(&mut self) {
        // SAFETY: the message only ends the loop of our own thread.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: the call only reads the state of a key.
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    state < 0
}

/// Whether the person types into a window of this app.
fn is_ours() -> bool {
    let mut process = 0;
    // SAFETY: the calls only read, and `process` has room for the number.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut process));
        process == GetCurrentProcessId()
    }
}

/// Tells of Print Screen when it is pressed by itself. True for what the system is not to hear: the press, what a held key repeats, and
/// the release.
fn keeps_print_screen(key: &KBDLLHOOKSTRUCT, what: WPARAM) -> bool {
    if key.vkCode != u32::from(VK_SNAPSHOT.0) {
        return false;
    }
    if !matches!(u32::try_from(what.0), Ok(WM_KEYDOWN | WM_SYSKEYDOWN)) {
        return KEPT.replace(false);
    }
    if KEPT.get() {
        return true;
    }
    if [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(is_down) {
        return false;
    }
    KEPT.set(true);
    TELL.with_borrow(|tell| tell.as_ref().map(|tell| tell.send((Held::default(), "printscreen"))));
    true
}

unsafe extern "system" fn on_key(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook and a code of 0 or more, Windows passes a KBDLLHOOKSTRUCT.
        let key = unsafe { *(data.0 as *const KBDLLHOOKSTRUCT) };
        if WANTED.get() == Wanted::PrintScreen {
            if keeps_print_screen(&key, what) {
                return LRESULT(1);
            }
            // SAFETY: every other key goes on.
            return unsafe { CallNextHookEx(None, code, what, data) };
        }
        let known = KEYS.iter().find(|(code, _)| u32::from(code.0) == key.vkCode);
        if let Some((_, name)) = known.filter(|_| is_ours()) {
            if matches!(u32::try_from(what.0), Ok(WM_KEYDOWN | WM_SYSKEYDOWN)) {
                let held = Held {
                    control: is_down(VK_CONTROL),
                    alt: is_down(VK_MENU),
                    shift: is_down(VK_SHIFT),
                    system: is_down(VK_LWIN) || is_down(VK_RWIN),
                };
                TELL.with_borrow(|tell| tell.as_ref().map(|tell| tell.send((held, name))));
            }
            // it is meant for the hotkey, so it opens no snipping tool and changes no volume
            return LRESULT(1);
        }
    }
    // SAFETY: every other key goes on.
    unsafe { CallNextHookEx(None, code, what, data) }
}

/// Whether Print Screen opens the snipping tool of the system. As long as it does, no other program hears the key.
pub fn has_print_screen_itself() -> bool {
    let (mut on, mut bytes) = (0_u32, 4_u32);
    // SAFETY: `on` has room for the number that is asked for, and `bytes` tells how much room that is.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\Keyboard"),
            w!("PrintScreenKeyForSnippingEnabled"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut on).cast()),
            Some(&raw mut bytes),
        )
    };
    if read.is_ok() {
        return on != 0;
    }
    // nobody has touched the setting, so it is as this Windows has it at first
    let mut build = [0_u16; 32];
    let mut bytes = u32::try_from(size_of_val(&build)).unwrap_or_default();
    // SAFETY: the buffer is passed with its length in bytes.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(build.as_mut_ptr().cast()),
            Some(&raw mut bytes),
        )
    };
    let build = String::from_utf16_lossy(&build);
    read.is_ok() && build.trim_end_matches('\0').parse::<u32>().is_ok_and(|build| build >= FIRST_TO_KEEP_IT)
}

/// Takes Print Screen from the snipping tool of the system, or gives it back.
pub fn take_print_screen(take: bool) -> PortResult<()> {
    let on = u32::from(!take);
    // SAFETY: the texts are alive for the call, and `on` is a number of four bytes.
    let written = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\Keyboard"),
            w!("PrintScreenKeyForSnippingEnabled"),
            REG_DWORD.0,
            Some((&raw const on).cast()),
            4,
        )
    };
    written.ok().map_err(|e| PortError::failed("Print Screen", e))?;
    // the desktop reads the setting again when it is told
    // SAFETY: the text outlives the call, which waits a second at most for each window.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Keyboard").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            None,
        );
    }
    Ok(())
}
