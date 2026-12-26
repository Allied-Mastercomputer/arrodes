//! The monitors of the desktop.

use arrodes_core::area::Area;
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

/// One monitor.
#[derive(Debug, Clone, Copy)]
pub struct Monitor {
    /// The system's handle, the same number the interface uses as the display id.
    pub handle: isize,
    pub area: Area,
    /// 1.0 for 100%, 1.5 for 150%.
    pub scale: f32,
    pub primary: bool,
}

/// The monitors from left to right.
#[must_use]
pub fn all() -> Vec<Monitor> {
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: `collect` runs only during this call and gets the pointer to `handles`, which outlives it.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize)) };
    let mut monitors: Vec<Monitor> = handles.into_iter().filter_map(describe).collect();
    monitors.sort_by_key(|m| (m.area.left, m.area.top));
    monitors
}

/// The whole desktop: the smallest rectangle around every monitor.
#[must_use]
pub fn desktop(monitors: &[Monitor]) -> Option<Area> {
    let left = monitors.iter().map(|m| m.area.left).min()?;
    let top = monitors.iter().map(|m| m.area.top).min()?;
    let right = monitors.iter().map(|m| m.area.left.saturating_add_unsigned(m.area.width)).max()?;
    let bottom = monitors.iter().map(|m| m.area.top.saturating_add_unsigned(m.area.height)).max()?;
    Some(Area::between((left, top), (right, bottom)))
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    // SAFETY: `all` passes a pointer to its own vector and waits for the enumeration to end.
    unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
    true.into()
}

fn describe(handle: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFO { cbSize: u32::try_from(size_of::<MONITORINFO>()).ok()?, ..Default::default() };
    // SAFETY: `info` is a MONITORINFO with its size filled in.
    unsafe { GetMonitorInfoW(handle, &raw mut info) }.ok().ok()?;
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: both pointers are valid for the call; on failure the value stays at 96, which is 100%.
    let _ = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut dpi_y) };
    let r = info.rcMonitor;
    Some(Monitor {
        handle: handle.0 as isize,
        area: Area::between((r.left, r.top), (r.right, r.bottom)),
        scale: f32::from(u16::try_from(dpi).ok()?) / 96.0,
        primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}
