//! What the app asks of its own windows.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};

/// Keeps a window of the app out of every picture and recording. On a Windows older than version 2004 this fails and the
/// window stays visible in them. `handle` is the number of the window.
pub fn hide_from_capture(handle: isize) -> bool {
    // SAFETY: a wrong handle only makes the call fail.
    unsafe { SetWindowDisplayAffinity(HWND(handle as *mut _), WDA_EXCLUDEFROMCAPTURE) }.is_ok()
}
