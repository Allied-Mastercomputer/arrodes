//! Hotkeys, the tray icon and the one running copy of the app.

use std::time::{Duration, Instant};

use arrodes_common::tray::{self, Bar};
use arrodes_core::port::{Call, PortError, PortResult, Shell, TrayLine, TrayMenus, TrayState, IN_TRAY, POLL};
use arrodes_core::settings::{Deed, Held, Hotkeys};
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::core::{w, HSTRING, PCSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

use crate::typing::{self, Typing, Wanted};

/// How often it is looked whether the taskbar became dark or light.
const LOOKED_AT: Duration = Duration::from_secs(2);
/// How long the pressed line of a menu takes to fade. It would be in the picture of the screen until then.
const FADES: Duration = Duration::from_millis(400);

/// The menus of the tray, and what their entries call.
struct Menus {
    waiting: Menu,
    recording: Menu,
    /// The line of the recording that tells how long it runs.
    title: Option<MenuItem>,
    calls: Vec<(MenuId, Call)>,
}

impl Menus {
    fn new(menus: &TrayMenus) -> PortResult<Self> {
        let mut made = Self { waiting: Menu::new(), recording: Menu::new(), title: None, calls: Vec::new() };
        for (menu, lines) in [(&made.waiting, &menus.waiting), (&made.recording, &menus.recording)] {
            for line in lines {
                let added = match line {
                    TrayLine::Between => menu.append(&PredefinedMenuItem::separator()),
                    TrayLine::Title(text) => {
                        let item = MenuItem::new(text, false, None);
                        let added = menu.append(&item);
                        made.title = Some(item);
                        added
                    }
                    TrayLine::Entry { text, keys, call } => {
                        // what stands behind a tab is set to the right, as the keys are in every menu of the system
                        let text = if keys.is_empty() { text.clone() } else { format!("{text}\t{keys}") };
                        let item = MenuItem::new(text, true, None);
                        made.calls.push((item.id().clone(), *call));
                        menu.append(&item)
                    }
                    TrayLine::Flag { text, on, call } => {
                        let item = CheckMenuItem::new(text, true, *on, None);
                        made.calls.push((item.id().clone(), *call));
                        menu.append(&item)
                    }
                };
                added.map_err(|e| PortError::failed("tray", e))?;
            }
        }
        Ok(made)
    }

    fn of(&self, state: TrayState) -> Menu {
        if state == TrayState::Recording {
            self.recording.clone()
        } else {
            self.waiting.clone()
        }
    }
}

/// Hotkeys and tray of Windows. Made on the thread of the interface, whose message loop they need.
pub struct WindowsShell {
    manager: GlobalHotKeyManager,
    hotkeys: Vec<(HotKey, Deed)>,
    /// While Escape is asked for.
    escape: Option<HotKey>,
    /// While a new hotkey is typed.
    typing: Option<Typing>,
    /// While a deed has Print Screen, and which one.
    print_screen: Option<(Typing, Deed)>,
    tray: Option<(TrayIcon, Menus)>,
    /// What was pressed in the menu, and when the menu is gone.
    waits: Option<(Instant, Call)>,
    state: TrayState,
    /// The taskbar the icon was made for, and when that was last looked at.
    bar: (Bar, Instant),
    first: FirstCopy,
}

impl WindowsShell {
    pub fn new(first: FirstCopy) -> PortResult<Self> {
        follow_dark_menus();
        let manager = GlobalHotKeyManager::new().map_err(|e| PortError::failed("hotkeys", e))?;
        Ok(Self {
            manager,
            hotkeys: Vec::new(),
            escape: None,
            typing: None,
            print_screen: None,
            tray: None,
            waits: None,
            state: TrayState::default(),
            bar: (bar(), Instant::now()),
            first,
        })
    }

    fn show_icon(&self) {
        if let (Some((tray, _)), Ok(icon)) = (&self.tray, icon(self.state, self.bar.0)) {
            let _ = tray.set_icon(Some(icon));
        }
    }

    /// The taskbar can change between dark and light while the app runs.
    fn follow_bar(&mut self) {
        if self.bar.1.elapsed() < LOOKED_AT {
            return;
        }
        let was = std::mem::replace(&mut self.bar, (bar(), Instant::now())).0;
        if was != self.bar.0 {
            self.show_icon();
        }
    }

    /// Print Screen is taken before the system, when it was taken from its snipping tool.
    fn hear_print_screen(&mut self) {
        self.print_screen = None;
        let alone = |hotkey: &HotKey| hotkey.key == Code::PrintScreen && hotkey.mods.is_empty();
        let deed = self.hotkeys.iter().find(|(hotkey, _)| alone(hotkey)).map(|(_, deed)| *deed);
        let Some(deed) = deed.filter(|_| !typing::has_print_screen_itself()) else { return };
        match Typing::listen(Wanted::PrintScreen) {
            Ok(ear) => self.print_screen = Some((ear, deed)),
            Err(error) => tracing::warn!("Print Screen is only heard when Windows lets it through: {error}"),
        }
    }

    fn menu_call(&self, event: &MenuEvent) -> Option<Call> {
        let (_, menus) = self.tray.as_ref()?;
        menus.calls.iter().find(|(id, _)| id == event.id()).map(|(_, call)| *call)
    }
}

impl Shell for WindowsShell {
    fn set_hotkeys(&mut self, keys: &Hotkeys) -> Vec<Deed> {
        for (hotkey, _) in self.hotkeys.drain(..) {
            let _ = self.manager.unregister(hotkey);
        }
        let mut refused = Vec::new();
        for deed in Deed::ALL {
            // the ring is heard apart: its keys are held, and let go
            if deed == Deed::Ring || keys.get(deed).is_empty() {
                continue;
            }
            match keys.get(deed).parse::<HotKey>() {
                Ok(hotkey) if self.manager.register(hotkey).is_ok() => self.hotkeys.push((hotkey, deed)),
                _ => refused.push(deed),
            }
        }
        self.hear_print_screen();
        refused
    }

    fn rest_hotkeys(&mut self, rest: bool) {
        for (hotkey, _) in &self.hotkeys {
            // one that was just set is there already, which the system answers with an error that means nothing
            let _ = if rest { self.manager.unregister(*hotkey) } else { self.manager.register(*hotkey) };
        }
        // without it the usual keys are still heard by the window
        self.typing = rest
            .then(|| Typing::listen(Wanted::NewHotkey))
            .and_then(|typing| typing.map_err(|error| tracing::warn!("the keys are not heard: {error}")).ok());
        if rest {
            self.print_screen = None;
        } else {
            self.hear_print_screen();
        }
    }

    fn typed_key(&mut self) -> Option<(Held, &'static str)> {
        self.typing.as_ref()?.next()
    }

    fn has_print_screen_itself(&self) -> bool {
        typing::has_print_screen_itself()
    }

    fn take_print_screen(&mut self, take: bool) -> PortResult<()> {
        typing::take_print_screen(take)
    }

    fn set_menus(&mut self, menus: TrayMenus) -> PortResult<()> {
        let menus = Menus::new(&menus)?;
        if let Some((tray, old)) = &mut self.tray {
            tray.set_menu(Some(Box::new(menus.of(self.state))));
            *old = menus;
            return Ok(());
        }
        let tray = TrayIconBuilder::new()
            .with_tooltip("Arrodes")
            .with_menu(Box::new(menus.of(self.state)))
            .with_menu_on_left_click(false)
            .with_icon(icon(self.state, self.bar.0)?)
            .build()
            .map_err(|e| PortError::failed("tray", e))?;
        self.tray = Some((tray, menus));
        Ok(())
    }

    fn set_open_at_login(&mut self, open: bool) -> PortResult<()> {
        let (folder, name) = (w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), w!("Arrodes"));
        if !open {
            // SAFETY: both texts are alive for the call. An entry that is not there is what was asked for.
            let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, folder, name) };
            return Ok(());
        }
        let program = std::env::current_exe().map_err(|e| PortError::failed("start with Windows", e))?;
        let command = HSTRING::from(format!("\"{}\" {IN_TRAY}", program.display()));
        let bytes = u32::try_from((command.len() + 1) * 2).unwrap_or_default();
        // SAFETY: the texts are alive for the call, and `bytes` is the length of the command with its closing zero.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, folder, name, REG_SZ.0, Some(command.as_ptr().cast()), bytes) }
            .ok()
            .map_err(|e| PortError::failed("start with Windows", e))
    }

    fn hear_escape(&mut self, hear: bool) {
        if let Some(old) = self.escape.take() {
            let _ = self.manager.unregister(old);
        }
        if hear {
            let escape = HotKey::new(None, Code::Escape);
            self.escape = self.manager.register(escape).is_ok().then_some(escape);
        }
    }

    fn set_state(&mut self, state: TrayState) {
        if std::mem::replace(&mut self.state, state) == state {
            return;
        }
        if let Some((tray, menus)) = &self.tray {
            tray.set_menu(Some(Box::new(menus.of(state))));
        }
        self.show_icon();
    }

    fn tell_recorded(&mut self, title: &str) {
        if let Some(line) = self.tray.as_ref().and_then(|(_, menus)| menus.title.as_ref()) {
            line.set_text(title);
        }
    }

    fn next_call(&mut self) -> Option<Call> {
        self.follow_bar();
        if let Some((ear, deed)) = &self.print_screen {
            if ear.next().is_some() {
                return Some(Call::Deed(*deed));
            }
        }
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if self.escape.is_some_and(|escape| escape.id() == event.id) {
                return Some(Call::Escape);
            }
            let deed = self.hotkeys.iter().find(|(hotkey, _)| hotkey.id() == event.id).map(|(_, deed)| *deed);
            if let (Some(deed), HotKeyState::Pressed) = (deed, event.state) {
                return Some(Call::Deed(deed));
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            match self.menu_call(&event) {
                // both begin with a picture of the screen
                Some(call @ Call::Deed(Deed::Picture | Deed::Video)) if self.state == TrayState::Waiting => {
                    self.waits = Some((Instant::now() + FADES, call));
                }
                Some(call) => return Some(call),
                None => {}
            }
        }
        if let Some((_, call)) = self.waits.take_if(|(at, _)| Instant::now() >= *at) {
            return Some(call);
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                return Some(Call::Open);
            }
        }
        self.first.call()
    }
}

/// Menus of the system are light in a program that does not say that it knows the dark ones. Windows has no documented call
/// for this; its own programs use these two, which have kept their numbers since version 1903. Without them the menu stays
/// light.
fn follow_dark_menus() {
    /// Follow what the person has set for Windows.
    const ALLOW_DARK: i32 = 1;
    type SetMode = unsafe extern "system" fn(i32) -> i32;
    type Flush = unsafe extern "system" fn();
    // SAFETY: the functions are looked up by the numbers and called with the types they have in every version that has them.
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let numbered = |number: usize| GetProcAddress(library, PCSTR(number as *const u8));
        if let (Some(set_mode), Some(flush)) = (numbered(135), numbered(136)) {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, SetMode>(set_mode)(ALLOW_DARK);
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Flush>(flush)();
        }
    }
}

/// The picture for the bar the tray is on now.
fn icon(state: TrayState, bar: Bar) -> PortResult<Icon> {
    // SAFETY: the call only reads.
    let side = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let picture = tray::picture(state, bar, side.unsigned_abs())?;
    let (width, height) = picture.dimensions();
    Icon::from_rgba(picture.into_raw(), width, height).map_err(|e| PortError::failed("tray", e))
}

/// The taskbar has its own choice of dark or light, apart from the one for programs. It is dark where nothing was ever chosen.
fn bar() -> Bar {
    let (mut light, mut bytes) = (0_u32, 4_u32);
    // SAFETY: `light` has room for the number that is asked for, and `bytes` tells how much room that is.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&raw mut bytes),
        )
    };
    if read.is_ok() && light != 0 {
        Bar::Light
    } else {
        Bar::Dark
    }
}

/// A name that no other version has, so that a copy can ask whether the one that runs is like itself.
const VERSION: &str = concat!("Local\\Arrodes.Version.", env!("CARGO_PKG_VERSION"));

/// So long another version has to end when it is asked to. It asks the person first when something would be lost by it.
const PARTING: Duration = Duration::from_secs(8);

/// An event of Windows with a name, which every copy of the app can find.
struct Named(HANDLE);

impl Named {
    /// The event, and whether another copy had it before.
    fn make(name: &str) -> Option<(Self, bool)> {
        let name = HSTRING::from(name);
        // SAFETY: the name is alive for the call; the handle is closed when its owner goes.
        unsafe {
            let event = Self(CreateEventW(None, false, false, &name).ok()?);
            Some((event, GetLastError() == ERROR_ALREADY_EXISTS))
        }
    }

    fn is_there(name: &str) -> bool {
        Self::make(name).is_some_and(|(_, before)| before)
    }

    fn set(&self) {
        // SAFETY: the handle is open as long as its owner lives.
        let _ = unsafe { SetEvent(self.0) };
    }

    fn was_set(&self) -> bool {
        // SAFETY: the handle is open as long as its owner lives; a wait of 0 returns at once.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for Named {
    fn drop(&mut self) {
        // SAFETY: the owner goes, and nobody else has this handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Held by the one running copy of the app. A second copy calls the first one and ends; one of another version takes its place.
pub struct FirstCopy {
    opened: Named,
    replaced: Named,
    _version: Option<Named>,
}

impl FirstCopy {
    const OPEN: &str = "Local\\Arrodes.Open";
    const REPLACE: &str = "Local\\Arrodes.Replace";

    /// `None` when the app runs already; that copy has been called to the front.
    #[must_use]
    pub fn claim() -> Option<Self> {
        if let Some(first) = Self::first() {
            return Some(first);
        }
        // a version from before this was known hears nothing, and is only called
        if !Named::is_there(VERSION) && Named::is_there(Self::REPLACE) {
            if let Some((replace, _)) = Named::make(Self::REPLACE) {
                replace.set();
            }
            let asked = Instant::now();
            while asked.elapsed() < PARTING {
                std::thread::sleep(POLL);
                if let Some(first) = Self::first() {
                    return Some(first);
                }
            }
        }
        if let Some((open, _)) = Named::make(Self::OPEN) {
            open.set();
        }
        None
    }

    fn first() -> Option<Self> {
        let (opened, before) = Named::make(Self::OPEN)?;
        if before {
            return None;
        }
        let (replaced, _) = Named::make(Self::REPLACE)?;
        Some(Self { opened, replaced, _version: Named::make(VERSION).map(|(version, _)| version) })
    }

    /// What another copy that was started asks of this one.
    fn call(&self) -> Option<Call> {
        if self.replaced.was_set() {
            return Some(Call::Quit);
        }
        self.opened.was_set().then_some(Call::Open)
    }
}
