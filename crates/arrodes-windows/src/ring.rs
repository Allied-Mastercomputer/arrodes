//! The keys of the ring. The system tells of the call, as of every hotkey, but on a thread of its own, so that nothing stands in the
//! way. Only from then on, and until the ring is gone, the keyboard and the mouse are listened to.

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Instant;

use arrodes_core::port::{PortError, PortResult};
use arrodes_core::ring::{Beck, RingEar, RingEars, RingKey};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, RegisterHotKey, SendInput, UnregisterHotKey, HOT_KEY_MODIFIERS, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VSC_TO_VK_EX, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LCONTROL, VK_LEFT, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetMessageW, KillTimer, PostThreadMessageW, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP, WM_HOTKEY,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_TIMER,
    WM_XBUTTONDOWN,
};

/// The only hotkey of its thread.
const CALL: i32 = 1;
/// Told to the thread: the ring is gone.
const REST: u32 = WM_APP + 1;
/// A key that no keyboard has and no program knows.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xff);
/// How often it is looked whether the keys are still held. The hooks tell it sooner, but not while a program with more rights is in
/// front, and Windows takes them away from a machine that is too busy.
const LOOK: u32 = 15;
/// The keys of the ring as hotkeys, for a program whose keys no hook is told of. Windows then only passes those on that are pressed
/// together with Alt, so they work as long as the call is held. They follow after [`CALL`].
const ASIDE: i32 = 100;
const ASIDE_KEYS: [VIRTUAL_KEY; 14] = [
    VIRTUAL_KEY(0x31),
    VIRTUAL_KEY(0x32),
    VIRTUAL_KEY(0x33),
    VIRTUAL_KEY(0x34),
    VIRTUAL_KEY(0x35),
    VIRTUAL_KEY(0x36),
    VIRTUAL_KEY(0x37),
    VIRTUAL_KEY(0x38),
    VK_RIGHT,
    VK_DOWN,
    VK_LEFT,
    VK_UP,
    VK_RETURN,
    VK_ESCAPE,
];

thread_local! {
    /// The hooks are plain functions and cannot carry anything, so what they know stands here.
    static EAR: RefCell<Option<Ear>> = const { RefCell::new(None) };
}

struct Ear {
    tell: Box<dyn Fn(Beck) + Send>,
    /// The key that calls, and those held with it.
    key: u32,
    with: Modifiers,
    held: bool,
    open: bool,
    /// Keys that were taken for the ring and are still down. Their repeats and their release are kept from the others too.
    kept: Vec<u32>,
    hooks: Vec<HHOOK>,
    /// The keys are hotkeys for now.
    aside: bool,
    /// Looks whether the keys are held.
    clock: usize,
}

pub struct HookEars;

impl RingEars for HookEars {
    fn listen(&self, keys: &str, tell: Box<dyn Fn(Beck) + Send>) -> PortResult<Box<dyn RingEar>> {
        let failed = |why: String| PortError::Failed { what: "the keys of the ring", why };
        let hotkey: HotKey =
            keys.parse().map_err(|e: global_hotkey::hotkey::HotKeyParseError| failed(e.to_string()))?;
        let key = key_of(hotkey.key).ok_or_else(|| failed(format!("{keys} is not known")))?;
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || listen(key, hotkey.mods, tell, &ready));
        let thread_id = started
            .recv()
            .map_err(|_| failed("the listener ended early".into()))?
            .map_err(|e: windows::core::Error| failed(e.to_string()))?;
        Ok(Box::new(Listening { thread_id, thread: Some(thread) }))
    }
}

struct Listening {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl RingEar for Listening {
    fn rest(&self) {
        // SAFETY: the message only reaches our own thread.
        let _ = unsafe { PostThreadMessageW(self.thread_id, REST, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        // SAFETY: the message only ends the loop of our own thread.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(
    key: VIRTUAL_KEY,
    with: Modifiers,
    tell: Box<dyn Fn(Beck) + Send>,
    ready: &mpsc::Sender<windows::core::Result<u32>>,
) {
    let mut held = HOT_KEY_MODIFIERS(MOD_NOREPEAT.0);
    for (modifier, name) in [
        (Modifiers::ALT, MOD_ALT),
        (Modifiers::CONTROL, MOD_CONTROL),
        (Modifiers::SHIFT, MOD_SHIFT),
        (Modifiers::META, MOD_WIN),
    ] {
        if with.contains(modifier) {
            held |= name;
        }
    }
    EAR.set(Some(Ear {
        tell,
        key: key.0.into(),
        with,
        held: false,
        open: false,
        kept: Vec::new(),
        hooks: Vec::new(),
        aside: false,
        clock: 0,
    }));
    // SAFETY: the hotkey and the hooks belong to this thread, which runs the message loop they need, and go before it ends.
    unsafe {
        // the hand waits for it, also while the encoder uses all of the machine
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let registered = RegisterHotKey(None, CALL, held, key.0.into());
        let works = registered.is_ok();
        let _ = ready.send(registered.map(|()| GetCurrentThreadId()));
        let mut message = MSG::default();
        while works && GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
            match message.message {
                WM_HOTKEY if message.wParam.0 == CALL as usize => called(key),
                WM_HOTKEY => pressed_aside(message.wParam.0),
                WM_TIMER => {
                    if !is_down(key) {
                        let_go();
                    }
                }
                REST => {
                    with_ear(|ear| ear.open = false);
                    set_aside(false);
                    unhook_when_done();
                }
                _ => {}
            }
        }
        with_ear(|ear| {
            (ear.open, ear.held) = (false, false);
            ear.kept.clear();
        });
        set_aside(false);
        stop_clock();
        unhook_when_done();
        let _ = UnregisterHotKey(None, CALL);
    }
}

fn with_ear<T>(change: impl FnOnce(&mut Ear) -> T) -> Option<T> {
    EAR.with_borrow_mut(|ear| ear.as_mut().map(change))
}

/// The pointer first: the flick counts from where it is now.
fn called(key: VIRTUAL_KEY) {
    let (at, since) = (pointer(), Instant::now());
    let beyond = crate::rights::front_is_out_of_reach();
    with_ear(|ear| {
        (ear.held, ear.open) = (true, true);
        (ear.tell)(Beck::Called { at, since, beyond });
    });
    press_nothing();
    with_ear(|ear| {
        if ear.hooks.is_empty() {
            // SAFETY: both are removed by this thread, and the callbacks are plain functions.
            let hooks = unsafe {
                [
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0),
                    SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0),
                ]
            };
            for hook in hooks {
                match hook {
                    Ok(hook) => ear.hooks.push(hook),
                    Err(error) => tracing::warn!("the ring hears less than it should: {error}"),
                }
            }
        }
    });
    tracing::debug!(beyond, "the ring is called");
    if beyond {
        set_aside(true);
    }
    // a very quick hand has let go before anybody listened
    if !is_down(key) {
        let_go();
        return;
    }
    // SAFETY: a timer without a window belongs to this thread, and its messages come to the loop above.
    let clock = unsafe { SetTimer(None, 0, LOOK, None) };
    let old = with_ear(|ear| std::mem::replace(&mut ear.clock, clock));
    kill(old.unwrap_or_default());
}

fn kill(clock: usize) {
    if clock != 0 {
        // SAFETY: the timer was set by this thread.
        let _ = unsafe { KillTimer(None, clock) };
    }
}

fn stop_clock() {
    kill(with_ear(|ear| std::mem::take(&mut ear.clock)).unwrap_or_default());
}

/// Takes the keys of the ring as hotkeys, or gives them back.
fn set_aside(take: bool) {
    if with_ear(|ear| std::mem::replace(&mut ear.aside, take)) == Some(take) {
        return;
    }
    for (i, key) in ASIDE_KEYS.into_iter().enumerate() {
        let id = ASIDE + i32::try_from(i).unwrap_or_default();
        // SAFETY: the hotkeys belong to this thread. One that somebody else has stays with them.
        let _ = unsafe {
            if take {
                RegisterHotKey(None, id, MOD_NOREPEAT | MOD_ALT, key.0.into())
            } else {
                UnregisterHotKey(None, id)
            }
        };
    }
}

fn pressed_aside(id: usize) {
    let at = id.checked_sub(ASIDE as usize);
    let Some(meaning) = at.and_then(|at| ASIDE_KEYS.get(at)).and_then(|key| meaning(key.0.into())) else { return };
    with_ear(|ear| {
        if ear.open {
            (ear.tell)(Beck::Key(meaning));
        }
    });
}

fn let_go() {
    stop_clock();
    let (at, since) = (pointer(), Instant::now());
    with_ear(|ear| {
        if std::mem::take(&mut ear.held) {
            (ear.tell)(Beck::LetGo { at, since });
        }
    });
}

/// The hooks stay until no key is down any more that was taken for the ring.
fn unhook_when_done() {
    let hooks =
        with_ear(|ear| if ear.open || !ear.kept.is_empty() { Vec::new() } else { std::mem::take(&mut ear.hooks) });
    for hook in hooks.unwrap_or_default() {
        // SAFETY: the hook was set by this thread, and is removed once.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

/// A program opens its menu when Alt goes down and up with nothing between, and the key of the ring is never told to it. So
/// something is pressed between.
fn press_nothing() {
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: NOTHING, dwFlags: flags, ..KEYBDINPUT::default() } },
    };
    let both = [input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)];
    // SAFETY: the inputs live for the call, and the size is that of one.
    unsafe { SendInput(&both, i32::try_from(size_of::<INPUT>()).unwrap_or_default()) };
}

fn pointer() -> (i32, i32) {
    let mut place = POINT::default();
    // SAFETY: the pointer is valid for the call; on failure the place stays at zero.
    let _ = unsafe { GetCursorPos(&raw mut place) };
    (place.x, place.y)
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: the call only reads the state of a key.
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    state < 0
}

/// Which key of the keyboard it is. Letters, digits and the keys with a name are the same everywhere; the others are found by their
/// place, since each country writes something else on them.
fn key_of(code: Code) -> Option<VIRTUAL_KEY> {
    let name = code.to_string();
    let after = |start: &str| name.strip_prefix(start).filter(|rest| !rest.is_empty()).map(str::to_owned);
    if let Some(letter) = after("Key").or_else(|| after("Digit")) {
        return letter.bytes().next().map(|letter| VIRTUAL_KEY(letter.into()));
    }
    if let Some(number) = after("F").and_then(|number| number.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)) {
        // F1 and those after it follow each other
        return Some(VIRTUAL_KEY(0x6f + number));
    }
    let place: u32 = match code {
        Code::Backquote => 0x29,
        Code::Minus => 0x0c,
        Code::Equal => 0x0d,
        Code::BracketLeft => 0x1a,
        Code::BracketRight => 0x1b,
        Code::Semicolon => 0x27,
        Code::Quote => 0x28,
        Code::Backslash => 0x2b,
        Code::Comma => 0x33,
        Code::Period => 0x34,
        Code::Slash => 0x35,
        Code::Insert => 0xe052,
        Code::Home => 0xe047,
        Code::End => 0xe04f,
        Code::PageUp => 0xe049,
        Code::PageDown => 0xe051,
        Code::Space => return Some(VK_SPACE),
        Code::Enter => return Some(VK_RETURN),
        Code::ArrowUp => return Some(VK_UP),
        Code::ArrowDown => return Some(VK_DOWN),
        Code::ArrowLeft => return Some(VK_LEFT),
        Code::ArrowRight => return Some(VK_RIGHT),
        _ => return None,
    };
    // SAFETY: the call only reads the layout of the keyboard.
    let key = unsafe { MapVirtualKeyW(place, MAPVK_VSC_TO_VK_EX) };
    u16::try_from(key).ok().filter(|key| *key != 0).map(VIRTUAL_KEY)
}

/// Whether this key has to stay down for as long as the ring is held.
fn holds(ear: &Ear, key: u32) -> bool {
    let one_of = |keys: [VIRTUAL_KEY; 3]| keys.iter().any(|other| u32::from(other.0) == key);
    key == ear.key
        || ear.with.contains(Modifiers::ALT) && one_of([VK_MENU, VK_LMENU, VK_RMENU])
        || ear.with.contains(Modifiers::CONTROL) && one_of([VK_CONTROL, VK_LCONTROL, VK_RCONTROL])
        || ear.with.contains(Modifiers::SHIFT) && one_of([VK_SHIFT, VK_LSHIFT, VK_RSHIFT])
        || ear.with.contains(Modifiers::META) && [VK_LWIN, VK_RWIN].iter().any(|other| u32::from(other.0) == key)
}

/// What a key means to the ring; the number pad counts as well.
fn meaning(key: u32) -> Option<RingKey> {
    let named = [
        (VK_RIGHT, RingKey::Forward),
        (VK_DOWN, RingKey::Forward),
        (VK_LEFT, RingKey::Back),
        (VK_UP, RingKey::Back),
        (VK_RETURN, RingKey::Enter),
        (VK_ESCAPE, RingKey::Escape),
    ];
    let number = key.checked_sub(0x30).or_else(|| key.checked_sub(0x60));
    let pad = key.checked_sub(0x60);
    [number, pad]
        .into_iter()
        .flatten()
        .find(|number| (1..=8).contains(number))
        .and_then(|number| u8::try_from(number).ok())
        .map(RingKey::Number)
        .or_else(|| named.into_iter().find(|(other, _)| u32::from(other.0) == key).map(|(_, meaning)| meaning))
}

/// Takes a key for the ring. True for one that no other program is to hear.
fn takes(key: u32, down: bool) -> bool {
    let taken = with_ear(|ear| {
        let kept = ear.kept.contains(&key);
        if !down {
            ear.kept.retain(|other| *other != key);
            return kept;
        }
        if kept {
            return true;
        }
        let Some(meaning) = meaning(key).filter(|_| ear.open) else { return false };
        ear.kept.push(key);
        (ear.tell)(Beck::Key(meaning));
        true
    });
    taken.unwrap_or(false)
}

unsafe extern "system" fn on_key(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook and a code of 0 or more, Windows passes a KBDLLHOOKSTRUCT.
        let key = unsafe { *(data.0 as *const KBDLLHOOKSTRUCT) }.vkCode;
        let down = matches!(u32::try_from(what.0), Ok(WM_KEYDOWN | WM_SYSKEYDOWN));
        if !down && with_ear(|ear| holds(ear, key)).unwrap_or(false) {
            let_go();
        }
        if takes(key, down) {
            if !down {
                unhook_when_done();
            }
            return LRESULT(1);
        }
    }
    // SAFETY: every other key goes on.
    unsafe { CallNextHookEx(None, code, what, data) }
}

unsafe extern "system" fn on_mouse(code: i32, what: WPARAM, data: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for this hook and a code of 0 or more, Windows passes an MSLLHOOKSTRUCT.
        let place = unsafe { *(data.0 as *const MSLLHOOKSTRUCT) }.pt;
        let place = (place.x, place.y);
        let beck = match u32::try_from(what.0) {
            Ok(WM_MOUSEMOVE) => Some(Beck::Moved(place)),
            Ok(WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) => Some(Beck::Pressed(place)),
            _ => None,
        };
        if let Some(beck) = beck {
            with_ear(|ear| {
                if ear.open {
                    (ear.tell)(beck);
                }
            });
        }
    }
    // SAFETY: the mouse goes on everywhere.
    unsafe { CallNextHookEx(None, code, what, data) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_of_the_ring_are_known() {
        assert_eq!(key_of(Code::Digit4), Some(VIRTUAL_KEY(0x34)));
        assert_eq!(key_of(Code::KeyQ), Some(VIRTUAL_KEY(0x51)));
        assert_eq!(key_of(Code::F12), Some(VIRTUAL_KEY(0x7b)));
        assert_eq!(key_of(Code::AudioVolumeMute), None);
        assert_eq!(meaning(0x35), Some(RingKey::Number(5)));
        assert_eq!(meaning(0x62), Some(RingKey::Number(2)), "the number pad");
        assert_eq!(meaning(0x39), None, "there are eight at most");
        assert_eq!(meaning(u32::from(VK_ESCAPE.0)), Some(RingKey::Escape));
    }
}
