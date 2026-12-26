//! What the app asks for its own windows.

use arrodes_core::area::Area;
use arrodes_core::port::OwnWindows;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_NOACTIVATE,
    SWP_NOZORDER, WDA_EXCLUDEFROMCAPTURE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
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

    fn let_clicks_through(&self, window: isize, through: bool) {
        let window = HWND(window as *mut _);
        #[allow(clippy::cast_possible_wrap, reason = "the style bits lie far below the sign")]
        let styles = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0 as isize;
        // SAFETY: the calls change style bits of a window of this process; a wrong handle makes them fail.
        unsafe {
            let now = GetWindowLongPtrW(window, GWL_EXSTYLE);
            SetWindowLongPtrW(window, GWL_EXSTYLE, if through { now | styles } else { now & !styles });
        }
    }
}
