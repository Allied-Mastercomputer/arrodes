//! Puts the window of another program out of sight without stopping it. A window that is minimised, wholly covered or wholly
//! outside the screens is no longer drawn: by Windows, or by the program itself, as browsers do. So one point of it stays on the
//! desktop, above all others.

use std::path::PathBuf;

use arrodes_core::area::Area;
use arrodes_core::port::{Host, PortError, PortResult};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, IsIconic, IsWindow, IsZoomed,
    SetWindowPlacement, SetWindowPos, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST, SHOW_WINDOW_CMD, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWMINIMIZED, SW_SHOWNOACTIVATE, WINDOWPLACEMENT,
    WINDOWPLACEMENT_FLAGS, WS_EX_TOPMOST,
};

use crate::screen::{frame_of, process_of};

/// A window that was put away, and how it stood before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Before {
    window: isize,
    process: u32,
    flags: u32,
    show: i32,
    normal: [i32; 4],
    topmost: bool,
}

/// Where it is written down for as long as a window is away: whoever comes after a crash can bring it back.
fn note() -> PathBuf {
    std::env::temp_dir().join("arrodes-hidden-window")
}

impl Before {
    fn of(app: Host) -> PortResult<Self> {
        let window = HWND(app.window as *mut _);
        let mut placement = WINDOWPLACEMENT { length: length(), ..Default::default() };
        // SAFETY: the structure has its length filled in and lives for the call.
        unsafe { GetWindowPlacement(window, &raw mut placement) }.map_err(|e| PortError::failed("app", e))?;
        let normal = placement.rcNormalPosition;
        // SAFETY: the call only reads.
        let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
        Ok(Self {
            window: window.0 as isize,
            process: app.process,
            flags: placement.flags.0,
            show: placement.showCmd.cast_signed(),
            normal: [normal.left, normal.top, normal.right, normal.bottom],
            topmost: style & WS_EX_TOPMOST.0.cast_signed() as isize != 0,
        })
    }

    fn to_text(self) -> String {
        let [left, top, right, bottom] = self.normal;
        let (window, process, flags, show, topmost) = (self.window, self.process, self.flags, self.show, self.topmost);
        format!("{window} {process} {flags} {show} {left} {top} {right} {bottom} {}", i32::from(topmost))
    }

    fn from_text(text: &str) -> Option<Self> {
        let numbers: Vec<i64> = text.split_whitespace().map_while(|number| number.parse().ok()).collect();
        let [window, process, flags, show, left, top, right, bottom, topmost] = *numbers.as_slice() else {
            return None;
        };
        let side = |number: i64| i32::try_from(number).ok();
        Some(Self {
            window: isize::try_from(window).ok()?,
            process: u32::try_from(process).ok()?,
            flags: u32::try_from(flags).ok()?,
            show: side(show)?,
            normal: [side(left)?, side(top)?, side(right)?, side(bottom)?],
            topmost: topmost != 0,
        })
    }

    /// Whether the number still stands for the same window. Windows gives the numbers of closed windows to new ones.
    fn is_there(self) -> bool {
        let window = HWND(self.window as *mut _);
        // SAFETY: the call only reads.
        unsafe { IsWindow(Some(window)) }.as_bool() && process_of(window) == self.process
    }

    fn bring_back(self) {
        if !self.is_there() {
            return;
        }
        let window = HWND(self.window as *mut _);
        let [left, top, right, bottom] = self.normal;
        // one that was minimised comes back to be seen
        let show = if self.show == SW_SHOWMINIMIZED.0 { SW_SHOWNOACTIVATE.0 } else { self.show };
        let placement = WINDOWPLACEMENT {
            length: length(),
            flags: WINDOWPLACEMENT_FLAGS(self.flags),
            showCmd: SHOW_WINDOW_CMD(show).0.cast_unsigned(),
            rcNormalPosition: RECT { left, top, right, bottom },
            ptMinPosition: POINT { x: -1, y: -1 },
            ptMaxPosition: POINT { x: -1, y: -1 },
        };
        let above = if self.topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        // SAFETY: the structure lives for the call; a window that has gone makes the calls fail.
        unsafe {
            let _ = SetWindowPos(window, Some(above), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetWindowPlacement(window, &raw const placement);
        }
    }
}

fn length() -> u32 {
    u32::try_from(size_of::<WINDOWPLACEMENT>()).unwrap_or_default()
}

/// A window that is out of sight; dropping this brings it back exactly as it was.
pub struct Hidden(Before);

impl Hidden {
    pub fn hide(app: Host) -> PortResult<Self> {
        let before = Before::of(app)?;
        // first this: from here on it can be brought back whatever happens
        std::fs::write(note(), before.to_text()).map_err(|e| PortError::failed("app", e))?;
        let hidden = Self(before);
        hidden.put_away_again(app)?;
        Ok(hidden)
    }

    /// Moves it out of sight, also once more when it was minimised since.
    pub fn put_away_again(&self, app: Host) -> PortResult<()> {
        let window = HWND(app.window as *mut _);
        let failed = |e| PortError::failed("app", e);
        // SAFETY: the calls only read.
        let (minimised, maximised) = unsafe { (IsIconic(window).as_bool(), IsZoomed(window).as_bool()) };
        if minimised || maximised {
            // a maximised window cannot stand elsewhere, so it becomes a usual one of the same size
            let size = if maximised { rect_of(window) } else { None };
            let [left, top, right, bottom] = self.0.normal;
            let normal = size.unwrap_or(RECT { left, top, right, bottom });
            let placement = WINDOWPLACEMENT {
                length: length(),
                showCmd: SW_SHOWNOACTIVATE.0.cast_unsigned(),
                rcNormalPosition: normal,
                ..Default::default()
            };
            // SAFETY: the structure lives for the call.
            unsafe { SetWindowPlacement(window, &raw const placement) }.map_err(failed)?;
        }
        let whole = rect_of(window).ok_or_else(|| PortError::failed("app", "its window has gone"))?;
        let seen = frame_of(window).unwrap_or(Area::between((whole.left, whole.top), (whole.right, whole.bottom)));
        // SAFETY: plain calls.
        let corner = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN)) };
        // its last point, lower right, stays on the first point of the desktop
        let left = whole.left + corner.0 + 1 - seen.left.saturating_add_unsigned(seen.width);
        let top = whole.top + corner.1 + 1 - seen.top.saturating_add_unsigned(seen.height);
        // SAFETY: a wrong handle, or a window of an administrator, only makes the call fail.
        unsafe { SetWindowPos(window, Some(HWND_TOPMOST), left, top, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE) }
            .map_err(failed)?;
        Ok(())
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        self.0.bring_back();
        let _ = std::fs::remove_file(note());
    }
}

fn rect_of(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: the pointer lives for the call.
    unsafe { GetWindowRect(window, &raw mut rect) }.ok()?;
    Some(rect)
}

/// Brings a window back that an earlier run of the app could not, because it was ended by force.
pub fn bring_back_lost() {
    let Ok(text) = std::fs::read_to_string(note()) else { return };
    if let Some(before) = Before::from_text(&text) {
        arrodes_core::log::note("a hidden window is brought back");
        before.bring_back();
    }
    let _ = std::fs::remove_file(note());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_a_window_stood_survives_being_written_down() {
        let before = Before {
            window: 0x00A1_0B2C,
            process: 4120,
            flags: 2,
            show: 3,
            normal: [-1900, 40, -700, 900],
            topmost: true,
        };
        assert_eq!(Before::from_text(&before.to_text()), Some(before));
        assert_eq!(Before::from_text("12 half"), None);
    }
}
