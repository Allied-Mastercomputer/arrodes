//! What the app asks for its own windows.

use arrodes_core::area::Area;
use arrodes_core::port::OwnWindows;
use windows::core::BOOL;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, PostMessageW, SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowLongPtrW,
    SetWindowPos, GWL_EXSTYLE, HTCAPTION, LWA_ALPHA, SC_MOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
    WDA_EXCLUDEFROMCAPTURE, WM_SYSCOMMAND, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
};

/// The windows of this process.
pub struct AppWindows;

impl OwnWindows for AppWindows {
    /// On a Windows older than version 2004 this has no effect, and the window is seen in recordings.
    fn hide_from_capture(&self, window: isize) {
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe { SetWindowDisplayAffinity(HWND(window as *mut _), WDA_EXCLUDEFROMCAPTURE) };
    }

    fn place(&self, window: isize, area: Area) {
        let (width, height) = (area.width.cast_signed(), area.height.cast_signed());
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe {
            let window = HWND(window as *mut _);
            SetWindowPos(window, None, area.left, area.top, width, height, SWP_NOACTIVATE | SWP_NOZORDER)
        };
    }

    fn resize(&self, window: isize, width: u32, height: u32) {
        let (width, height) = (width.cast_signed(), height.cast_signed());
        // SAFETY: a wrong handle only makes the call fail.
        let _ = unsafe {
            let window = HWND(window as *mut _);
            SetWindowPos(window, None, 0, 0, width, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE)
        };
    }

    fn start_move(&self, window: isize) {
        // the command Windows gives itself when a title bar is dragged
        let command = WPARAM((SC_MOVE | HTCAPTION) as usize);
        // SAFETY: the message is only posted; a wrong handle makes the call fail.
        unsafe {
            let _ = ReleaseCapture();
            let _ = PostMessageW(Some(HWND(window as *mut _)), WM_SYSCOMMAND, command, LPARAM(0));
        }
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
