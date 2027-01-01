//! Looks at the desktop: monitors, windows and screenshots.

use std::sync::Arc;

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Monitor, PortError, PortResult, Program, Screen, Seen, Shot};
use arrodes_core::sprite::Sprite;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplayMonitors, GdiFlush, GetDC,
    GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, EnumWindows, GetClassNameW, GetCursorInfo, GetCursorPos, GetForegroundWindow, GetIconInfo, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindow, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HICON,
    ICONINFO, MONITORINFOF_PRIMARY, PW_RENDERFULLCONTENT, SW_RESTORE, WINDOW_EX_STYLE, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

use crate::window::{is_kept_out, OutOfThePicture};

/// A window smaller than this is a helper of some program, not something a person picks.
const SMALLEST_WINDOW: u32 = 40;

/// The kinds of windows Windows itself is made of: the taskbar on the first and on the other monitors, what opens above it, and
/// the desktop with its icons. To a person they are the screen, and not something that stands on it.
const OF_THE_SYSTEM: [&str; 6] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "Progman",
    "WorkerW",
];

/// The desktop of the person who is signed in.
pub struct Desktop;

impl Screen for Desktop {
    fn monitors(&self) -> Vec<Monitor> {
        let mut handles: Vec<HMONITOR> = Vec::new();
        // SAFETY: `collect_monitor` runs only during this call and gets the pointer to `handles`, which outlives it.
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect_monitor), pointer_to(&mut handles)) };
        let mut monitors: Vec<Monitor> = handles.into_iter().filter_map(describe).collect();
        monitors.sort_by_key(|m| (m.area.left, m.area.top));
        monitors
    }

    fn windows(&self) -> Vec<Area> {
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: as in `monitors`.
        let _ = unsafe { EnumWindows(Some(collect_window), pointer_to(&mut handles)) };
        handles.into_iter().filter_map(visible_frame).collect()
    }

    fn programs(&self) -> Vec<Program> {
        let mut handles: Vec<HWND> = Vec::new();
        // SAFETY: as in `monitors`.
        let _ = unsafe { EnumWindows(Some(collect_window), pointer_to(&mut handles)) };
        let about = |window: HWND| {
            let (area, title) = (visible_frame(window)?, title_of(window));
            let is_app = !title.is_empty() && !is_tool(window) && !is_part(window);
            is_app.then(|| Program { window: window.0 as u64, process: process_of(window), title, area })
        };
        handles.into_iter().filter_map(about).collect()
    }

    fn capture(&self, area: Area) -> PortResult<Shot> {
        let canvas = Canvas::new(area)?;
        let without_own = OutOfThePicture::now();
        canvas.copy_screen()?;
        drop(without_own);
        let whole = Area { left: 0, top: 0, ..area };
        let picture = canvas.read(whole);
        let pointer = canvas.draw_pointer().and_then(|place| {
            let seen = place.within(picture.bounds())?;
            Some((canvas.read(seen), (seen.left, seen.top)))
        });
        Ok(Shot { area, picture, pointer })
    }

    fn bring_forward(&self, window: u64) {
        let window = HWND(window as *mut _);
        // SAFETY: a wrong handle only makes the calls fail.
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
    }

    fn free(&self, monitor: &Monitor) -> Area {
        let middle = POINT {
            x: monitor.area.left + monitor.area.width.cast_signed() / 2,
            y: monitor.area.top + monitor.area.height.cast_signed() / 2,
        };
        let size = u32::try_from(size_of::<MONITORINFO>()).unwrap_or_default();
        let mut info = MONITORINFO { cbSize: size, ..MONITORINFO::default() };
        // SAFETY: the pointer lives for the call, and the size in it is right.
        let known = unsafe { GetMonitorInfoW(MonitorFromPoint(middle, MONITOR_DEFAULTTONEAREST), &raw mut info) };
        if !known.as_bool() {
            return monitor.area;
        }
        let work = info.rcWork;
        Area::between((work.left, work.top), (work.right, work.bottom))
    }

    fn preview(&self, what: Seen, size: (u32, u32)) -> Option<Bitmap> {
        let picture = match what {
            Seen::Monitor(id) => {
                let monitor = self.monitors().into_iter().find(|monitor| monitor.id == id)?;
                self.capture(monitor.area).ok()?.picture
            }
            Seen::Window(id) => picture_of(HWND(id as *mut _))?,
        };
        Some(picture.fitted(size.0, size.1))
    }

    fn front_title(&self) -> Option<String> {
        // SAFETY: the calls only read.
        let (window, own) = unsafe { (GetForegroundWindow(), GetCurrentProcessId()) };
        if is_kept_out(window) {
            // the main window waits for the picking screen, and the person means the program behind it
            let mut handles: Vec<HWND> = Vec::new();
            // SAFETY: as in `monitors`.
            let _ = unsafe { EnumWindows(Some(collect_window), pointer_to(&mut handles)) };
            let behind = handles.into_iter().find(|window| visible_frame(*window).is_some());
            return behind.map(title_of).filter(|title| !title.is_empty());
        }
        let title = title_of(window);
        (process_of(window) != own && !title.is_empty()).then_some(title)
    }

    fn pointer(&self) -> (i32, i32) {
        let mut place = POINT::default();
        // SAFETY: the pointer is valid for the call; on failure the place stays at zero.
        let _ = unsafe { GetCursorPos(&raw mut place) };
        (place.x, place.y)
    }
}

/// Whether a window only belongs to another one, such as a menu or the letters a program shows for its keys. Those have neither a
/// title bar nor a life of their own.
fn is_part(window: HWND) -> bool {
    let mut class = [0_u16; 40];
    // SAFETY: the calls only read.
    unsafe {
        let length = usize::try_from(GetClassNameW(window, &mut class)).unwrap_or_default();
        if String::from_utf16_lossy(&class[..length]) == "Xaml_WindowedPopupClass" {
            return true;
        }
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the style has 32 bits")]
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        owned && style & WS_CAPTION.0 != WS_CAPTION.0
    }
}

/// What a window shows, also while others cover it. `None` for one that is minimised or that draws nothing.
fn picture_of(window: HWND) -> Option<Bitmap> {
    // SAFETY: the calls only read; a window that is gone makes them fail.
    if unsafe { IsIconic(window) }.as_bool() {
        return None;
    }
    // SAFETY: the rectangle lives for the call.
    let (whole, seen) = unsafe {
        let mut rect = RECT::default();
        GetWindowRect(window, &raw mut rect).ok()?;
        (area_of(rect), frame_of(window).unwrap_or(area_of(rect)))
    };
    let canvas = Canvas::new(Area { left: 0, top: 0, ..whole }).ok()?;
    // also what the graphics card draws, as in a browser
    let full = PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT);
    // SAFETY: both live for the call.
    if !unsafe { PrintWindow(window, canvas.memory, full) }.as_bool() {
        return None;
    }
    // without the border that cannot be seen
    let part = Area { left: seen.left - whole.left, top: seen.top - whole.top, ..seen };
    let part = part.within(Area { left: 0, top: 0, ..whole })?;
    let picture = canvas.read(part);
    // a window that has not drawn yet, or that forbids it, is black
    picture.bgra().as_chunks::<4>().0.iter().any(|[b, g, r, _]| *b | *g | *r != 0).then_some(picture)
}

pub fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: the pointer lives for the call.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    process
}

fn title_of(window: HWND) -> String {
    let mut title = [0_u16; 256];
    // SAFETY: the title goes into a buffer passed with its length.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    let length = usize::try_from(length).unwrap_or_default().min(title.len());
    String::from_utf16_lossy(&title[..length]).trim().to_owned()
}

fn is_of_the_system(window: HWND) -> bool {
    let mut class = [0_u16; 64];
    // SAFETY: the name goes into a buffer passed with its length.
    let length = unsafe { GetClassNameW(window, &mut class) };
    let length = usize::try_from(length).unwrap_or_default().min(class.len());
    let class = String::from_utf16_lossy(&class[..length]);
    OF_THE_SYSTEM.contains(&class.as_str())
}

fn has_style(window: HWND, style: WINDOW_EX_STYLE) -> bool {
    // SAFETY: the call only reads; a window that is gone has no style.
    let styles = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
    styles & style.0.cast_signed() as isize != 0
}

/// A clear sheet that some program lays over the screen, and through which every click falls.
fn is_overlay(window: HWND) -> bool {
    has_style(window, WS_EX_LAYERED) && has_style(window, WS_EX_TRANSPARENT)
}

/// A helper of another window. It has no place in the taskbar either.
fn is_tool(window: HWND) -> bool {
    has_style(window, WS_EX_TOOLWINDOW) && !has_style(window, WS_EX_APPWINDOW)
}

/// Where a window is seen, without its invisible border.
pub fn frame_of(window: HWND) -> Option<Area> {
    attribute::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS).map(area_of)
}

fn pointer_to<T>(list: &mut Vec<T>) -> LPARAM {
    LPARAM(std::ptr::from_mut(list) as isize)
}

unsafe extern "system" fn collect_monitor(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    // SAFETY: `monitors` passes a pointer to its own vector and waits for the enumeration to end.
    unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(monitor) };
    true.into()
}

unsafe extern "system" fn collect_window(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `windows` passes a pointer to its own vector and waits for the enumeration to end.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn size_of_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or_default()
}

fn area_of(r: RECT) -> Area {
    Area::between((r.left, r.top), (r.right, r.bottom))
}

fn describe(handle: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFO { cbSize: size_of_u32::<MONITORINFO>(), ..Default::default() };
    // SAFETY: `info` is a MONITORINFO with its size filled in.
    unsafe { GetMonitorInfoW(handle, &raw mut info) }.ok().ok()?;
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: both pointers are valid for the call; on failure the value stays at 96, which is 100%.
    let _ = unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut dpi_y) };
    Some(Monitor {
        id: handle.0 as u64,
        area: area_of(info.rcMonitor),
        scale: f32::from(u16::try_from(dpi).ok()?) / 96.0,
        primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

fn attribute<T: Default>(window: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: the pointer and the size describe `value`, whose type is the one Windows documents for `which`.
    unsafe { DwmGetWindowAttribute(window, which, (&raw mut value).cast(), size_of_u32::<T>()) }.ok()?;
    Some(value)
}

/// The place of a window as a person sees it, without its invisible border. The app's own windows are left out, and so are those
/// of Windows itself.
fn visible_frame(window: HWND) -> Option<Area> {
    let process = process_of(window);
    // SAFETY: the calls only read the state of a window; one that is gone makes them fail.
    let shown =
        unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() && process != GetCurrentProcessId() };
    if !shown || attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|cloaked| cloaked != 0) {
        return None;
    }
    if is_of_the_system(window) || is_overlay(window) {
        return None;
    }
    let area = frame_of(window)?;
    (area.width >= SMALLEST_WINDOW && area.height >= SMALLEST_WINDOW).then_some(area)
}

/// A picture in memory that Windows can draw into; everything is released when it goes.
struct Canvas {
    area: Area,
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
}

impl Canvas {
    fn new(area: Area) -> PortResult<Self> {
        let (width, height) = (area.width.cast_signed(), area.height.cast_signed());
        if width <= 0 || height <= 0 {
            return Err(PortError::EmptyArea);
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of_u32::<BITMAPINFOHEADER>(),
                biWidth: width,
                // negative: the first row is the top one
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: the handles are kept in the canvas and released in `drop`, or here when the bitmap cannot be made.
        unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(Some(screen), &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0) {
                Ok(bitmap) => {
                    let before = SelectObject(memory, bitmap.into());
                    Ok(Self { area, screen, memory, bitmap, before, bits: bits.cast() })
                }
                Err(error) => {
                    let _ = DeleteDC(memory);
                    ReleaseDC(None, screen);
                    Err(PortError::failed("screenshot", error))
                }
            }
        }
    }

    fn copy_screen(&self) -> PortResult<()> {
        let Area { left, top, width, height } = self.area;
        let (width, height) = (width.cast_signed(), height.cast_signed());
        // SAFETY: both device contexts are alive as long as the canvas.
        unsafe { BitBlt(self.memory, 0, 0, width, height, Some(self.screen), left, top, SRCCOPY | CAPTUREBLT) }
            .map_err(|e| PortError::failed("screenshot", e))
    }

    /// A part of the canvas; it has to lie inside.
    fn read(&self, part: Area) -> Bitmap {
        let (width, row) = (self.area.width as usize, part.width as usize * 4);
        // SAFETY: the bitmap holds width × height × 4 bytes, and GdiFlush makes Windows finish drawing into them first.
        let pixels = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, width * self.area.height as usize * 4)
        };
        let mut bgra = Vec::with_capacity(row * part.height as usize);
        for y in 0..part.height as usize {
            let from = ((part.top.unsigned_abs() as usize + y) * width + part.left.unsigned_abs() as usize) * 4;
            bgra.extend_from_slice(&pixels[from..from + row]);
        }
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        let empty = || Bitmap::filled(part.width, part.height, [0, 0, 0, 255]);
        Bitmap::new(part.width, part.height, bgra).unwrap_or_else(empty)
    }

    /// Draws the pointer where it is now and returns the place it covers in the picture.
    fn draw_pointer(&self) -> Option<Area> {
        let mut cursor = CURSORINFO { cbSize: size_of_u32::<CURSORINFO>(), ..Default::default() };
        // SAFETY: `cursor` has its size filled in; the two bitmaps GetIconInfo makes are deleted here.
        unsafe {
            GetCursorInfo(&raw mut cursor).ok()?;
            if cursor.flags != CURSOR_SHOWING {
                return None;
            }
            let icon = HICON(cursor.hCursor.0);
            let mut shape = ICONINFO::default();
            GetIconInfo(icon, &raw mut shape).ok()?;
            let left = cursor.ptScreenPos.x - shape.xHotspot.cast_signed() - self.area.left;
            let top = cursor.ptScreenPos.y - shape.yHotspot.cast_signed() - self.area.top;
            let _ = DrawIconEx(self.memory, left, top, icon, 0, 0, 0, None, DI_NORMAL);
            let _ = DeleteObject(shape.hbmMask.into());
            if !shape.hbmColor.is_invalid() {
                let _ = DeleteObject(shape.hbmColor.into());
            }
            // the largest pointer Windows offers
            Some(Area { left, top, width: 256, height: 256 })
        }
    }
}

/// The pointer as it looks now, and where its upper left corner is on the desktop. Its picture is made anew only when it changes.
#[derive(Default)]
pub struct Arrow {
    known: Option<(isize, Arc<Sprite>, (i32, i32))>,
}

impl Arrow {
    /// The number of its look, its picture, and its place; `None` while it is hidden.
    pub fn now(&mut self) -> Option<(isize, Arc<Sprite>, (i32, i32))> {
        // as large as Windows makes it, at every size a person can choose
        const SIDE: u32 = 256;
        let mut cursor = CURSORINFO { cbSize: size_of_u32::<CURSORINFO>(), ..Default::default() };
        // SAFETY: `cursor` has its size filled in; the two bitmaps GetIconInfo makes are deleted here.
        unsafe {
            GetCursorInfo(&raw mut cursor).ok()?;
            if cursor.flags != CURSOR_SHOWING {
                return None;
            }
            let (icon, look) = (HICON(cursor.hCursor.0), cursor.hCursor.0 as isize);
            if self.known.as_ref().is_none_or(|(known, ..)| *known != look) {
                let mut shape = ICONINFO::default();
                GetIconInfo(icon, &raw mut shape).ok()?;
                let _ = DeleteObject(shape.hbmMask.into());
                if !shape.hbmColor.is_invalid() {
                    let _ = DeleteObject(shape.hbmColor.into());
                }
                let room = Area { left: 0, top: 0, width: SIDE, height: SIDE };
                let on = |ground: u8| -> Option<Bitmap> {
                    let canvas = Canvas::new(room).ok()?;
                    std::slice::from_raw_parts_mut(canvas.bits, SIDE as usize * SIDE as usize * 4).fill(ground);
                    let _ = DrawIconEx(canvas.memory, 0, 0, icon, 0, 0, 0, None, DI_NORMAL);
                    Some(canvas.read(room))
                };
                let sprite = Sprite::new(SIDE, on(0)?.bgra(), on(255)?.bgra())?;
                self.known =
                    Some((look, Arc::new(sprite), (shape.xHotspot.cast_signed(), shape.yHotspot.cast_signed())));
            }
            let (look, sprite, (x, y)) = self.known.as_ref()?;
            Some((*look, sprite.clone(), (cursor.ptScreenPos.x - x, cursor.ptScreenPos.y - y)))
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the canvas owns these handles and nothing uses them after it.
        unsafe {
            SelectObject(self.memory, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory);
            ReleaseDC(None, self.screen);
        }
    }
}
