//! What the app asks for its own windows.

use std::sync::{Mutex, PoisonError};

use arrodes_core::area::Area;
use arrodes_core::port::OwnWindows;
use windows::core::BOOL;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect, IsWindow, IsWindowVisible,
    PostMessageW, SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    SystemParametersInfoW, GWL_EXSTYLE, GW_HWNDPREV, HTCAPTION, HWND_TOPMOST, LWA_ALPHA, SC_MOVE, SM_REMOTESESSION,
    SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WDA_EXCLUDEFROMCAPTURE, WM_LBUTTONUP, WM_SYSCOMMAND,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
};

/// A place left of and above the window: -1, -1 as the two halves of the number.
pub const OUTSIDE: LPARAM = LPARAM(0xFFFF_FFFF);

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
    window_and_content(window).map_or(area, |(outer, content)| area.with_border(outer, content))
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

/// The windows of this process.
pub struct AppWindows;

impl OwnWindows for AppWindows {
    /// On a Windows older than version 2004 this has no effect, and the window is seen in recordings.
    fn hide_from_capture(&self, window: isize) {
        // whoever looks from afar sees a recording of the screen, and could not see or press this window at all
        // SAFETY: a plain call.
        if unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0 {
            return;
        }
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe { SetWindowDisplayAffinity(HWND(window as *mut _), WDA_EXCLUDEFROMCAPTURE) };
    }

    fn place(&self, window: isize, area: Area) {
        let window = HWND(window as *mut _);
        // a second time when the border changed on the way, as on a monitor with another scale
        for _ in 0..2 {
            let whole = around(window, area);
            let (width, height) = (whole.width.cast_signed(), whole.height.cast_signed());
            // SAFETY: a wrong handle only makes the call fail.
            let _ = unsafe {
                SetWindowPos(window, None, whole.left, whole.top, width, height, SWP_NOACTIVATE | SWP_NOZORDER)
            };
            if window_and_content(window).is_none_or(|(_, content)| content == area) {
                break;
            }
        }
    }

    fn resize(&self, window: isize, width: u32, height: u32) {
        let window = HWND(window as *mut _);
        let whole = around(window, Area { left: 0, top: 0, width, height });
        let (width, height) = (whole.width.cast_signed(), whole.height.cast_signed());
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe { SetWindowPos(window, None, 0, 0, width, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE) };
    }

    fn show_quietly(&self, window: isize, area: Area) {
        let window = HWND(window as *mut _);
        let whole = around(window, area);
        let (width, height) = (whole.width.cast_signed(), whole.height.cast_signed());
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe {
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(window, Some(HWND_TOPMOST), whole.left, whole.top, width, height, how)
        };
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

    fn put_on_top(&self, window: isize) {
        // asked again and again: two windows that both want it would else lift themselves over each other, and flicker
        if !is_covered(window) {
            return;
        }
        let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING;
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe { SetWindowPos(HWND(window as *mut _), Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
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
