//! The keys of the ring. The system tells of the call, as of every hotkey, but on a thread of its own, so that nothing stands in the
//! way. Only from then on, and until the ring is gone, the keyboard and the mouse are listened to; the mouse always, if its side button
//! calls as well.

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
    GetAsyncKeyState, GetKeyboardLayout, MapVirtualKeyW, RegisterHotKey, SendInput, UnregisterHotKey,
    HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_LCONTROL, VK_LEFT,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetForegroundWindow, GetMessageW, KillTimer, PostThreadMessageW, SetTimer,
    SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_APP, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

/// The only hotkey of its thread.
const CALL: i32 = 1;
/// Told to the thread: the ring is gone.
const REST: u32 = WM_APP + 1;
/// Told to the thread by its own hook, which has to be quick: the side button went down, is held, or was only clicked.
const WAIT: u32 = WM_APP + 2;
const HELD: u32 = WM_APP + 3;
const CLICKED: u32 = WM_APP + 4;
/// Told to the thread: call the ring, though no key was pressed.
const CALLED: u32 = WM_APP + 5;
/// How long the side button is held before it calls, in milliseconds. A shorter press stays what it was for the program below.
const HOLD: u32 = 150;
/// Moving as far as this while it is down calls sooner; less than that is a hand that trembles.
const TREMBLE: i32 = 8;
/// Stands in the clicks that are given back, so that they are not taken again.
const GIVEN_BACK: usize = 0x4152_524f;
/// A key that no keyboard has and no program knows.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xff);
/// How often it is looked whether the keys are still held. The hooks tell it sooner, but not while a program with more rights is in
/// front, and Windows takes them away from a machine that is too busy.
const LOOK: u32 = 15;
/// The same for a ring that stays: whether another program came to the front, or the mouse was pressed where no hook was
/// told of it.
const WATCH: u32 = 30;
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
    /// The key that calls, and those held with it; 0 when only the mouse calls.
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
    /// The window that was in front when the ring was called.
    front: isize,
    side: Side,
}

/// The side button of the mouse.
#[derive(Default)]
struct Side {
    /// Listens for as long as it may call.
    hook: Option<HHOOK>,
    /// Went down and may become a call: which of the two, and where.
    waits: Option<(u32, (i32, i32))>,
    /// It called, and is still down.
    called: bool,
    clock: usize,
}

pub struct HookEars;

impl RingEars for HookEars {
    fn listen(&self, keys: &str, side: bool, tell: Box<dyn Fn(Beck) + Send>) -> PortResult<Box<dyn RingEar>> {
        let failed = |why: String| PortError::Failed { what: "the keys of the ring", why };
        let key = if keys.is_empty() {
            None
        } else {
            let hotkey: HotKey =
                keys.parse().map_err(|e: global_hotkey::hotkey::HotKeyParseError| failed(e.to_string()))?;
            let key = key_of(hotkey.key).ok_or_else(|| failed(format!("{keys} is not known")))?;
            Some((key, hotkey.mods))
        };
        let (ready, started) = mpsc::channel();
        let thread = std::thread::spawn(move || listen(key, side, tell, &ready));
        let thread_id = started
            .recv()
            .map_err(|_| failed("the listener ended early".into()))?
            .map_err(|e: windows::core::Error| failed(e.to_string()))?;
        Ok(Box::new(Listening { thread_id, thread: Some(thread) }))
    }

    fn suits(&self, keys: &str) -> bool {
        const JAPANESE: usize = 0x11;
        // SAFETY: the call only reads the layout of this thread.
        let layout = unsafe { GetKeyboardLayout(0) };
        // there these keys turn the input method on and off
        keys != "alt+Backquote" || layout.0 as usize & 0x3ff != JAPANESE
    }
}

struct Listening {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl RingEar for Listening {
    fn call(&self) {
        // SAFETY: the message only reaches our own thread.
        let _ = unsafe { PostThreadMessageW(self.thread_id, CALLED, WPARAM(0), LPARAM(0)) };
    }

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
    keys: Option<(VIRTUAL_KEY, Modifiers)>,
    side: bool,
    tell: Box<dyn Fn(Beck) + Send>,
    ready: &mpsc::Sender<windows::core::Result<u32>>,
) {
    let (key, with) = keys.unwrap_or_default();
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
        front: 0,
        side: Side::default(),
    }));
    // SAFETY: the hotkey and the hooks belong to this thread, which runs the message loop they need, and go before it ends.
    unsafe {
        // the hand waits for it, also while the encoder uses all of the machine
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let registered = if keys.is_some() { RegisterHotKey(None, CALL, held, key.0.into()) } else { Ok(()) };
        if side && registered.is_ok() {
            match SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) {
                Ok(hook) => {
                    with_ear(|ear| ear.side.hook = Some(hook));
                }
                Err(error) => tracing::warn!("the side button does not call: {error}"),
            }
        }
        let works = registered.is_ok();
        let _ = ready.send(registered.map(|()| GetCurrentThreadId()));
        let mut message = MSG::default();
        while works && GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
            match message.message {
                WM_HOTKEY if message.wParam.0 == CALL as usize => called(Some(key), pointer()),
                WM_HOTKEY => pressed_aside(message.wParam.0),
                WAIT => {
                    let clock = SetTimer(None, 0, HOLD, None);
                    kill(with_ear(|ear| std::mem::replace(&mut ear.side.clock, clock)).unwrap_or_default());
                }
                HELD => called_by_side(),
                CALLED => {
                    called(None, pointer());
                    // nothing is held, so it is as if its keys were only pressed
                    let_go();
                }
                CLICKED => {
                    kill(with_ear(|ear| std::mem::take(&mut ear.side.clock)).unwrap_or_default());
                    click_side(u32::try_from(message.wParam.0).unwrap_or_default());
                }
                WM_TIMER if with_ear(|ear| ear.side.clock) == Some(message.wParam.0) => called_by_side(),
                WM_TIMER => {
                    if with_ear(|ear| ear.held) == Some(true) {
                        if !is_down(key) {
                            let_go();
                        }
                    } else {
                        watch();
                    }
                }
                REST => {
                    stop_clock();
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
        if let Some(hook) = with_ear(|ear| ear.side.hook.take()).flatten() {
            let _ = UnhookWindowsHookEx(hook);
        }
        kill(with_ear(|ear| std::mem::take(&mut ear.side.clock)).unwrap_or_default());
        let _ = UnregisterHotKey(None, CALL);
    }
}

fn with_ear<T>(change: impl FnOnce(&mut Ear) -> T) -> Option<T> {
    EAR.with_borrow_mut(|ear| ear.as_mut().map(change))
}

/// The side button is held for long enough, or was pulled along.
fn called_by_side() {
    kill(with_ear(|ear| std::mem::take(&mut ear.side.clock)).unwrap_or_default());
    let from = with_ear(|ear| {
        let (_, from) = ear.side.waits.take()?;
        ear.side.called = true;
        Some(from)
    });
    if let Some(from) = from.flatten() {
        called(None, from);
    }
}

/// The flick counts from `at`. Without a key it is the mouse that called, and its hook tells when it is let go.
fn called(key: Option<VIRTUAL_KEY>, at: (i32, i32)) {
    let since = Instant::now();
    let beyond = crate::rights::front_is_out_of_reach();
    with_ear(|ear| {
        (ear.held, ear.open, ear.front) = (true, true, front());
        (ear.tell)(Beck::Called { at, since, beyond });
    });
    if key.is_some() {
        press_nothing();
    }
    with_ear(|ear| {
        if ear.hooks.is_empty() {
            let mouse = ear.side.hook.is_none();
            // SAFETY: both are removed by this thread, and the callbacks are plain functions.
            let hooks = unsafe {
                [
                    Some(SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0)),
                    mouse.then(|| SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0)),
                ]
            };
            for hook in hooks.into_iter().flatten() {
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
    let Some(key) = key else { return };
    // a very quick hand has let go before anybody listened
    if !is_down(key) {
        let_go();
        return;
    }
    start_clock(LOOK);
}

fn start_clock(every: u32) {
    // SAFETY: a timer without a window belongs to this thread, and its messages come to the loop above.
    let clock = unsafe { SetTimer(None, 0, every, None) };
    let old = with_ear(|ear| std::mem::replace(&mut ear.clock, clock));
    kill(old.unwrap_or_default());
}

fn front() -> isize {
    // SAFETY: the call only reads.
    unsafe { GetForegroundWindow() }.0 as isize
}

/// Whether a button of the mouse is down, or was since this was asked last: a click may be over sooner than it is looked.
fn was_clicked() -> bool {
    // every button is asked, or the next question would hear of an old click
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().fold(false, |any, button| {
        // SAFETY: the call only reads the state of a key.
        let state = unsafe { GetAsyncKeyState(i32::from(button.0)) };
        any || state != 0
    })
}

/// The ring stays, and its keys are not held any more.
fn watch() {
    let pressed = was_clicked();
    let (now, at) = (front(), pointer());
    with_ear(|ear| {
        if !ear.open {
        } else if now != ear.front {
            (ear.tell)(Beck::Left);
        } else if pressed {
            (ear.tell)(Beck::Pressed(at));
        }
    });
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
    if with_ear(|ear| ear.open) == Some(true) {
        // what was clicked before is not meant
        was_clicked();
        start_clock(WATCH);
    }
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

/// The side button was not meant for the ring: the program below gets its click after all.
fn click_side(button: u32) {
    let input = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { mouseData: button, dwFlags: flags, dwExtraInfo: GIVEN_BACK, ..MOUSEINPUT::default() },
        },
    };
    let both = [input(MOUSEEVENTF_XDOWN), input(MOUSEEVENTF_XUP)];
    // SAFETY: the inputs live for the call, and the size is that of one.
    unsafe { SendInput(&both, i32::try_from(size_of::<INPUT>()).unwrap_or_default()) };
}

/// What becomes of the side button. True when no program is to hear of it.
fn takes_side(what: u32, event: &MSLLHOOKSTRUCT) -> bool {
    let (button, place) = (event.mouseData >> 16, (event.pt.x, event.pt.y));
    // SAFETY: the message only reaches our own thread, which is this one.
    let tell = |message, button: u32| unsafe {
        let _ = PostThreadMessageW(GetCurrentThreadId(), message, WPARAM(button as usize), LPARAM(0));
    };
    match what {
        WM_MOUSEMOVE => {
            let pulled = with_ear(|ear| {
                ear.side.waits.is_some_and(|(_, from)| (place.0 - from.0).abs().max((place.1 - from.1).abs()) > TREMBLE)
            });
            if pulled == Some(true) {
                tell(HELD, 0);
            }
            false
        }
        WM_XBUTTONDOWN => {
            let waits = with_ear(|ear| {
                let may = ear.side.hook.is_some() && !ear.open && event.dwExtraInfo != GIVEN_BACK;
                if may {
                    ear.side.waits = Some((button, place));
                }
                may
            });
            if waits == Some(true) {
                tell(WAIT, 0);
            }
            waits == Some(true)
        }
        WM_XBUTTONUP if event.dwExtraInfo != GIVEN_BACK => {
            let clicked = with_ear(|ear| ear.side.waits.take_if(|(which, _)| *which == button)).flatten();
            if clicked.is_some() {
                tell(CLICKED, button);
                return true;
            }
            let called = with_ear(|ear| std::mem::take(&mut ear.side.called)) == Some(true);
            if called {
                let_go();
            }
            called
        }
        _ => false,
    }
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

/// What the keyboard writes on the key below Escape, which is another sign in each country.
pub fn name_below_escape() -> Option<String> {
    let key = key_of(Code::Backquote)?;
    // SAFETY: the call only reads the layout of the keyboard. The highest bit says that the sign waits for a letter.
    let sign = unsafe { MapVirtualKeyW(key.0.into(), MAPVK_VK_TO_CHAR) } & 0xffff;
    char::from_u32(sign).filter(|sign| !sign.is_control() && !sign.is_whitespace()).map(String::from)
}

/// Whether this key has to stay down for as long as the ring is held.
fn holds(ear: &Ear, key: u32) -> bool {
    let one_of = |keys: [VIRTUAL_KEY; 3]| keys.iter().any(|other| u32::from(other.0) == key);
    ear.key != 0 && key == ear.key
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
        let event = unsafe { *(data.0 as *const MSLLHOOKSTRUCT) };
        if takes_side(u32::try_from(what.0).unwrap_or_default(), &event) {
            return LRESULT(1);
        }
        let place = (event.pt.x, event.pt.y);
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
