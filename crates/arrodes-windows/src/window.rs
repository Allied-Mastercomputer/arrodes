//! What the app asks for its own windows.

use std::sync::{Mutex, MutexGuard, PoisonError};

use arrodes_core::area::Area;
use arrodes_core::port::OwnWindows;
use windows::core::BOOL;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetClientRect, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetSystemMetrics, GetWindow,
    GetWindowLongPtrW, GetWindowRect, IsWindow, IsWindowVisible, PostMessageW, SetLayeredWindowAttributes,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, SystemParametersInfoW, GWL_EXSTYLE, GWL_STYLE,
    GW_HWNDPREV, HTCAPTION, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, SC_MOVE, SM_REMOTESESSION,
    SPI_GETCLIENTAREAANIMATION, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_LBUTTONUP,
    WM_SYSCOMMAND, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME,
};

/// A place left of and above the window: -1, -1 as the two halves of the number.
pub const OUTSIDE: LPARAM = LPARAM(0xFFFF_FFFF);

/// The app goes on when Windows refuses something, but whoever looks for a fault has to see it.
fn tell_refusal(window: HWND, asked: &str, answer: windows::core::Result<()>) {
    if let Err(error) = answer {
        tracing::warn!(window = window.0 as isize, asked, %error, "Windows refused");
    }
}

/// Where a window and its content are now. The system keeps a border left of, right of and under the content, even around a
/// window that shows none.
fn window_and_content(window: HWND) -> Option<(Area, Area)> {
    let (mut outer, mut inner, mut corner) = (RECT::default(), RECT::default(), POINT::default());
    // SAFETY: the pointers live for the calls; a wrong handle makes them fail.
    unsafe {
        GetWindowRect(window, &raw mut outer).ok()?;
        GetClientRect(window, &raw mut inner).ok()?;
        ClientToScreen(window, &raw mut corner).ok().ok()?;
    }
    let content = Area::between((corner.x, corner.y), (corner.x + inner.right, corner.y + inner.bottom));
    Some((Area::between((outer.left, outer.top), (outer.right, outer.bottom)), content))
}

/// The place of the whole window when its content is to fill `area`.
fn around(window: HWND, area: Area) -> Area {
    if is_bare(window) {
        return area;
    }
    window_and_content(window).map_or(area, |(outer, content)| area.with_border(outer, content))
}

/// Whether `stand_bare` took the borders from the window. They may be there until it is placed the next time.
fn is_bare(window: HWND) -> bool {
    // SAFETY: the call only reads.
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the styles are the lower 32 bits")]
    let style = style as u32;
    style & WS_POPUP.0 != 0 && style & WS_CAPTION.0 == 0
}

/// The windows that are kept on top. They never lift themselves over one another.
static FRONT: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Whether a window that is not kept on top itself lies over a part of this one.
fn is_covered(window: isize) -> bool {
    let mut front = FRONT.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: the call only reads.
    front.retain(|other| unsafe { IsWindow(Some(HWND(*other as *mut _))) }.as_bool());
    if !front.contains(&window) {
        front.push(window);
        return true;
    }
    let mut above = HWND(window as *mut _);
    let Some((place, _)) = window_and_content(above) else { return false };
    // SAFETY: the calls only read, and a window that is gone ends the walk.
    while let Ok(next) = unsafe { GetWindow(above, GW_HWNDPREV) } {
        above = next;
        let over = || window_and_content(next).is_some_and(|(other, _)| other.within(place).is_some());
        // SAFETY: the call only reads.
        if !front.contains(&(next.0 as isize)) && unsafe { IsWindowVisible(next) }.as_bool() && over() {
            return true;
        }
    }
    false
}

/// The windows that do not belong into what this app makes. Windows leaves a window out of every picture of any program or of
/// none, so they are left out only as long as this app takes a picture or records.
struct KeptOut {
    windows: Vec<isize>,
    records: bool,
    /// How many pictures are being taken now.
    pictures: u32,
}

static KEPT_OUT: Mutex<KeptOut> = Mutex::new(KeptOut { windows: Vec::new(), records: false, pictures: 0 });

impl KeptOut {
    fn lock() -> MutexGuard<'static, Self> {
        KEPT_OUT.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// On a Windows older than version 2004 this has no effect, and the windows are seen in recordings.
    fn apply(&mut self) {
        // SAFETY: the call only reads.
        self.windows.retain(|window| unsafe { IsWindow(Some(HWND(*window as *mut _))) }.as_bool());
        // whoever looks from afar sees a recording of the screen, and could not see or press these windows at all
        if is_seen_from_afar() {
            return;
        }
        let how = if self.records || self.pictures > 0 { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        for window in &self.windows {
            let window = HWND(*window as *mut _);
            // SAFETY: a wrong handle only makes the call fail.
            tell_refusal(window, "keep it out of pictures", unsafe { SetWindowDisplayAffinity(window, how) });
        }
    }
}

/// Whether the person looks at this machine from another one.
fn is_seen_from_afar() -> bool {
    // SAFETY: a plain call.
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// Whether the window was named as one that does not belong into pictures.
pub fn is_kept_out(window: HWND) -> bool {
    KeptOut::lock().windows.contains(&(window.0 as isize))
}

/// While it lives, the windows of the app are not in a picture that is taken.
pub struct OutOfThePicture;

impl OutOfThePicture {
    pub fn now() -> Self {
        let mut kept = KeptOut::lock();
        kept.pictures += 1;
        let already = kept.records || kept.pictures > 1;
        if !already {
            kept.apply();
        }
        drop(kept);
        if !already {
            // the screen shows the change with its next picture, and a window that was just closed is gone with it as well
            for _ in 0..2 {
                // SAFETY: a plain call that waits for the next picture of the screen.
                let _ = unsafe { DwmFlush() };
            }
        }
        Self
    }
}

impl Drop for OutOfThePicture {
    fn drop(&mut self) {
        let mut kept = KeptOut::lock();
        kept.pictures = kept.pictures.saturating_sub(1);
        if !kept.records && kept.pictures == 0 {
            kept.apply();
        }
    }
}

/// The windows of this process.
pub struct AppWindows;

impl OwnWindows for AppWindows {
    fn hide_from_capture(&self, window: isize) {
        let mut kept = KeptOut::lock();
        kept.windows.push(window);
        kept.apply();
    }

    fn set_recorded(&self, records: bool) {
        let mut kept = KeptOut::lock();
        kept.records = records;
        kept.apply();
    }

    fn place(&self, window: isize, area: Area) {
        let window = HWND(window as *mut _);
        // a second time when the border changed on the way, as on a monitor with another scale
        for _ in 0..2 {
            let whole = around(window, area);
            let (width, height) = (whole.width.cast_signed(), whole.height.cast_signed());
            let how = SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED;
            // SAFETY: a wrong handle only makes the call fail.
            let answer = unsafe { SetWindowPos(window, None, whole.left, whole.top, width, height, how) };
            tell_refusal(window, "place it", answer);
            let now = window_and_content(window);
            tracing::trace!(window = window.0 as isize, wanted = ?area, ?now, "window placed");
            if now.is_none_or(|(_, content)| content == area) {
                break;
            }
        }
    }

    fn resize(&self, window: isize, width: u32, height: u32) {
        let window = HWND(window as *mut _);
        let whole = around(window, Area { left: 0, top: 0, width, height });
        let (width, height) = (whole.width.cast_signed(), whole.height.cast_signed());
        let how = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_FRAMECHANGED;
        // SAFETY: a wrong handle only makes the call fail.
        tell_refusal(window, "resize it", unsafe { SetWindowPos(window, None, 0, 0, width, height, how) });
    }

    fn reshape(&self, window: isize, by: (i32, i32), width: u32, height: u32) {
        match self.content(window) {
            Some(now) if by != (0, 0) => {
                self.place(window, Area { left: now.left + by.0, top: now.top + by.1, width, height });
            }
            _ => self.resize(window, width, height),
        }
    }

    fn content(&self, window: isize) -> Option<Area> {
        window_and_content(HWND(window as *mut _)).map(|(_, content)| content)
    }

    fn show_quietly(&self, window: isize, area: Area) {
        // measured and put right while nobody sees it: a window that is shown first would jump
        self.place(window, area);
        let window = HWND(window as *mut _);
        let how = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE;
        // SAFETY: a wrong handle only makes the call fail.
        tell_refusal(window, "show it", unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, how) });
    }

    fn wants_motion(&self) -> bool {
        let mut wanted = BOOL::from(true);
        // SAFETY: for this question Windows writes a BOOL to the pointer, which lives for the call.
        let _ = unsafe {
            let answer = Some((&raw mut wanted).cast());
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, answer, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
        };
        wanted.as_bool()
    }

    fn start_move(&self, window: isize) {
        // the command Windows gives itself when a title bar is dragged
        let command = WPARAM((SC_MOVE | HTCAPTION) as usize);
        // SAFETY: the message is only posted; a wrong handle makes the call fail.
        unsafe {
            let _ = ReleaseCapture();
            let window = Some(HWND(window as *mut _));
            // Windows keeps the end of the press to itself while it moves the window. The interface is told of it here, or it
            // would wait for it and take no other press; the place lies outside, so nothing is clicked
            let _ = PostMessageW(window, WM_LBUTTONUP, WPARAM(0), OUTSIDE);
            let _ = PostMessageW(window, WM_SYSCOMMAND, command, LPARAM(0));
        }
    }

    fn shade_title_bar(&self, window: isize, dark: bool) {
        let dark = BOOL::from(dark);
        let size = u32::try_from(size_of::<BOOL>()).unwrap_or_default();
        // SAFETY: the pointer and the size describe `dark`, which lives for the call. An older Windows refuses it.
        let _ = unsafe {
            let dark = (&raw const dark).cast();
            DwmSetWindowAttribute(HWND(window as *mut _), DWMWA_USE_IMMERSIVE_DARK_MODE, dark, size)
        };
    }

    fn stand_still(&self, window: isize) {
        let still = BOOL::from(true);
        let size = u32::try_from(size_of::<BOOL>()).unwrap_or_default();
        // SAFETY: the pointer and the size describe `still`, which lives for the call.
        let _ = unsafe {
            let still = (&raw const still).cast();
            DwmSetWindowAttribute(HWND(window as *mut _), DWMWA_TRANSITIONS_FORCEDISABLED, still, size)
        };
    }

    fn stand_bare(&self, window: isize) {
        let window = HWND(window as *mut _);
        #[allow(clippy::cast_possible_wrap, reason = "the style bits are the lower 32")]
        let (frame, plain, tool) =
            ((WS_CAPTION | WS_SYSMENU | WS_THICKFRAME).0 as isize, WS_POPUP.0 as isize, WS_EX_TOOLWINDOW.0 as isize);
        // SAFETY: the calls change style bits of a window of this process; a wrong handle makes them fail.
        unsafe {
            // a real window keeps its title bar
            if GetWindowLongPtrW(window, GWL_EXSTYLE) & tool != 0 {
                let now = GetWindowLongPtrW(window, GWL_STYLE);
                SetWindowLongPtrW(window, GWL_STYLE, (now & !frame) | plain);
            }
        }
    }

    fn bring_forward(&self, window: isize) {
        let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        for band in [HWND_TOPMOST, HWND_NOTOPMOST] {
            // Windows keeps the window of the program that is used above one that only asks to be the first. Through the band of those
            // that stay on top and back again it lands above all ordinary ones.
            // SAFETY: a wrong handle only makes the call fail.
            let _ = unsafe { SetWindowPos(HWND(window as *mut _), Some(band), 0, 0, 0, 0, how) };
        }
    }

    fn put_on_top(&self, window: isize) {
        // asked again and again: two windows that both want it would else lift themselves over each other, and flicker
        if !is_covered(window) {
            return;
        }
        let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING;
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe { SetWindowPos(HWND(window as *mut _), Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
    }

    fn veil(&self, window: isize, veiled: bool) {
        let veiled = BOOL::from(veiled);
        let size = u32::try_from(size_of::<BOOL>()).unwrap_or_default();
        let window = HWND(window as *mut _);
        // SAFETY: the pointer and the size describe `veiled`, which lives for the call; a wrong handle makes it fail.
        let answer = unsafe { DwmSetWindowAttribute(window, DWMWA_CLOAK, (&raw const veiled).cast(), size) };
        tell_refusal(window, "veil it", answer);
        let (whole, content) = window_and_content(window).unzip();
        tracing::debug!(window = window.0 as isize, veiled = veiled.as_bool(), ?whole, ?content, "veil");
    }

    fn waits_unseen(&self) -> bool {
        true
    }

    fn screen_is_filled(&self) -> bool {
        // SAFETY: the calls only read; each pointer lives for its call.
        unsafe {
            let front = GetForegroundWindow();
            if front.is_invalid() || front == GetShellWindow() || front == GetDesktopWindow() {
                return false;
            }
            // the desktop itself is as large as the screen
            let mut class = [0_u16; 16];
            let length = usize::try_from(GetClassNameW(front, &mut class)).unwrap_or_default();
            if String::from_utf16_lossy(&class[..length]) == "WorkerW" {
                return false;
            }
            let (mut place, mut screen) = (
                RECT::default(),
                MONITORINFO {
                    cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or_default(),
                    ..MONITORINFO::default()
                },
            );
            let monitor = MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST);
            GetWindowRect(front, &raw mut place).is_ok()
                && GetMonitorInfoW(monitor, &raw mut screen).as_bool()
                && place == screen.rcMonitor
        }
    }

    fn stays_out_of_pictures(&self) -> bool {
        !is_seen_from_afar()
    }

    fn let_clicks_through(&self, window: isize, through: bool) {
        let window = HWND(window as *mut _);
        #[allow(clippy::cast_possible_wrap, reason = "the style bits lie far below the sign")]
        let styles = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize;
        // never active: a click on it would lift it over the bar
        #[allow(clippy::cast_possible_wrap, reason = "the style bits lie far below the sign")]
        let quiet = WS_EX_NOACTIVATE.0 as isize;
        // SAFETY: the calls change style bits of a window of this process; a wrong handle makes them fail.
        unsafe {
            let now = GetWindowLongPtrW(window, GWL_EXSTYLE) | quiet;
            SetWindowLongPtrW(window, GWL_EXSTYLE, if through { now | styles } else { now & !styles });
            if through {
                // a layered window is not drawn before it is told how clear it is
                let _ = SetLayeredWindowAttributes(window, COLORREF(0), u8::MAX, LWA_ALPHA);
            }
        }
    }
}
