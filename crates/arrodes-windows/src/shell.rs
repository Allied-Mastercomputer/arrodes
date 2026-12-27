//! Hotkeys, the tray icon and the one running copy of the app.

use arrodes_core::port::{Call, PortError, PortResult, Shell, TrayWords, IN_TRAY};
use arrodes_core::settings::{Deed, Hotkeys};
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::core::{w, HSTRING, PCSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

const ICON_SIDE: u32 = 32;

/// The tray menu entries that call something.
struct Entries {
    open: MenuItem,
    picture: MenuItem,
    video: MenuItem,
    moments: MenuItem,
    pause: MenuItem,
    library: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
}

/// Hotkeys and tray of Windows. Made on the thread of the interface, whose message loop they need.
pub struct WindowsShell {
    manager: GlobalHotKeyManager,
    hotkeys: Vec<(HotKey, Deed)>,
    /// While Escape is asked for.
    escape: Option<HotKey>,
    tray: Option<(TrayIcon, Entries)>,
    recording: bool,
    first: FirstCopy,
}

impl WindowsShell {
    pub fn new(first: FirstCopy) -> PortResult<Self> {
        follow_dark_menus();
        let manager = GlobalHotKeyManager::new().map_err(|e| PortError::failed("hotkeys", e))?;
        Ok(Self { manager, hotkeys: Vec::new(), escape: None, tray: None, recording: false, first })
    }

    fn menu_call(&self, event: &MenuEvent) -> Option<Call> {
        let (_, entries) = self.tray.as_ref()?;
        [
            (&entries.open, Call::Open),
            (&entries.picture, Call::Deed(Deed::Picture)),
            (&entries.video, Call::Deed(Deed::Video)),
            (&entries.moments, Call::Deed(Deed::Replay)),
            (&entries.pause, Call::Deed(Deed::Pause)),
            (&entries.library, Call::Library),
            (&entries.settings, Call::Settings),
            (&entries.quit, Call::Quit),
        ]
        .into_iter()
        .find_map(|(entry, call)| (entry.id() == event.id()).then_some(call))
    }
}

impl Shell for WindowsShell {
    fn set_hotkeys(&mut self, keys: &Hotkeys) -> Vec<Deed> {
        for (hotkey, _) in self.hotkeys.drain(..) {
            let _ = self.manager.unregister(hotkey);
        }
        let mut refused = Vec::new();
        for deed in Deed::ALL {
            if keys.get(deed).is_empty() {
                continue;
            }
            match keys.get(deed).parse::<HotKey>() {
                Ok(hotkey) if self.manager.register(hotkey).is_ok() => self.hotkeys.push((hotkey, deed)),
                _ => refused.push(deed),
            }
        }
        refused
    }

    fn set_words(&mut self, words: TrayWords) -> PortResult<()> {
        let entry = |text| MenuItem::new(text, true, None);
        let entries = Entries {
            open: entry(words.open),
            picture: entry(words.picture),
            video: entry(words.video),
            moments: entry(words.moments),
            pause: MenuItem::new(words.pause, self.recording, None),
            library: entry(words.library),
            settings: entry(words.settings),
            quit: entry(words.quit),
        };
        let menu = Menu::new();
        let lines = [PredefinedMenuItem::separator(), PredefinedMenuItem::separator()];
        menu.append_items(&[
            &entries.open,
            &entries.video,
            &entries.pause,
            &entries.picture,
            &entries.moments,
            &lines[0],
            &entries.library,
            &entries.settings,
            &lines[1],
            &entries.quit,
        ])
        .map_err(|e| PortError::failed("tray", e))?;
        // the old icon goes first, else both stand in the tray for a moment
        self.tray = None;
        let tray = TrayIconBuilder::new()
            .with_tooltip("Arrodes")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(icon(self.recording)?)
            .build()
            .map_err(|e| PortError::failed("tray", e))?;
        self.tray = Some((tray, entries));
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

    fn set_recording(&mut self, recording: bool) {
        if self.recording == recording {
            return;
        }
        self.recording = recording;
        if let (Some((tray, entries)), Ok(icon)) = (&self.tray, icon(recording)) {
            entries.pause.set_enabled(recording);
            let _ = tray.set_icon(Some(icon));
        }
    }

    fn next_call(&mut self) -> Option<Call> {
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
            if let Some(call) = self.menu_call(&event) {
                return Some(call);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                return Some(Call::Open);
            }
        }
        self.first.was_called().then_some(Call::Open)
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

/// A mirror: a ring on a clear ground, filled while a recording runs.
#[allow(clippy::cast_precision_loss, reason = "an icon has a few dozen pixels a side")]
fn icon(recording: bool) -> PortResult<Icon> {
    let half = ICON_SIDE as f32 / 2.0;
    let color = if recording { [217, 32, 39] } else { [205, 217, 229] };
    let mut pixels = Vec::with_capacity((ICON_SIDE * ICON_SIDE * 4) as usize);
    for y in 0..ICON_SIDE {
        for x in 0..ICON_SIDE {
            let (dx, dy) = ((x as f32 + 0.5 - half) / (half * 0.72), (y as f32 + 0.5 - half) / (half * 0.94));
            let far = dx.hypot(dy);
            let inside = far <= 1.0 && (recording || far >= 0.72);
            pixels.extend([color[0], color[1], color[2], if inside { 255 } else { 0 }]);
        }
    }
    Icon::from_rgba(pixels, ICON_SIDE, ICON_SIDE).map_err(|e| PortError::failed("tray", e))
}

/// Held by the one running copy of the app. A second copy calls the first one and ends.
pub struct FirstCopy(HANDLE);

impl FirstCopy {
    /// `None` when the app runs already; that copy has been called to the front.
    #[must_use]
    pub fn claim() -> Option<Self> {
        // SAFETY: the name is alive for the call; the handle is closed here or when the guard goes.
        unsafe {
            let event = CreateEventW(None, false, false, w!("Local\\Arrodes.Open")).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
                return None;
            }
            Some(Self(event))
        }
    }

    fn was_called(&self) -> bool {
        // SAFETY: the handle is open as long as the guard lives; a wait of 0 returns at once.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for FirstCopy {
    fn drop(&mut self) {
        // SAFETY: the guard owns the handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
