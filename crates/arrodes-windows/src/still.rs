//! Screenshots. The picture and the pointer are taken in one go, so a button keeps the look it has under the pointer.

use std::path::Path;

use arrodes_core::area::Area;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetIconInfo, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, HICON, ICONINFO,
};

use crate::Error;

/// A picture of a part of the desktop: rows from top to bottom, blue, green, red, alpha.
#[derive(Clone)]
pub struct Shot {
    pub area: Area,
    pub bgra: Vec<u8>,
}

/// Takes a picture of `area`, with the mouse pointer when asked.
pub fn capture(area: Area, with_pointer: bool) -> Result<Shot, Error> {
    let (width, height) = (area.width.cast_signed(), area.height.cast_signed());
    if width <= 0 || height <= 0 {
        return Err(Error::EmptyArea);
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or_default(),
            biWidth: width,
            // negative: the first row is the top one
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: every handle made here is released before the block ends, also when a call fails; the pixels are copied
    // while the bitmap that owns them is still alive, and it holds width × height × 4 bytes.
    let mut bgra = unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let picture = CreateDIBSection(Some(screen), &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0).and_then(
            |bitmap| {
                let before = SelectObject(memory, bitmap.into());
                let copied =
                    BitBlt(memory, 0, 0, width, height, Some(screen), area.left, area.top, SRCCOPY | CAPTUREBLT);
                if with_pointer {
                    draw_pointer(memory, area);
                }
                let pixels = copied.map(|()| {
                    std::slice::from_raw_parts(bits.cast::<u8>(), area.width as usize * area.height as usize * 4)
                        .to_vec()
                });
                SelectObject(memory, before);
                let _ = DeleteObject(bitmap.into());
                pixels
            },
        );
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        picture?
    };
    for pixel in bgra.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    Ok(Shot { area, bgra })
}

/// Draws the pointer where it is now. A pointer that cannot be read is left out: the picture matters more.
unsafe fn draw_pointer(target: windows::Win32::Graphics::Gdi::HDC, area: Area) {
    let mut cursor =
        CURSORINFO { cbSize: u32::try_from(size_of::<CURSORINFO>()).unwrap_or_default(), ..Default::default() };
    // SAFETY: `cursor` has its size filled in; the two bitmaps GetIconInfo makes are deleted here.
    unsafe {
        if GetCursorInfo(&raw mut cursor).is_err() || cursor.flags != CURSOR_SHOWING {
            return;
        }
        let icon = HICON(cursor.hCursor.0);
        let mut shape = ICONINFO::default();
        if GetIconInfo(icon, &raw mut shape).is_err() {
            return;
        }
        let x = cursor.ptScreenPos.x - shape.xHotspot.cast_signed() - area.left;
        let y = cursor.ptScreenPos.y - shape.yHotspot.cast_signed() - area.top;
        let _ = DrawIconEx(target, x, y, icon, 0, 0, 0, None, DI_NORMAL);
        let _ = DeleteObject(shape.hbmMask.into());
        if !shape.hbmColor.is_invalid() {
            let _ = DeleteObject(shape.hbmColor.into());
        }
    }
}

impl Shot {
    /// The part of the picture inside `area`, given in desktop pixels.
    pub fn crop(&self, area: Area) -> Result<Self, Error> {
        let area = area.within(self.area).ok_or(Error::EmptyArea)?;
        let from_x = self.area.left.abs_diff(area.left) as usize * 4;
        let from_y = self.area.top.abs_diff(area.top) as usize;
        let row = area.width as usize * 4;
        let bgra = self
            .bgra
            .chunks_exact(self.area.width as usize * 4)
            .skip(from_y)
            .take(area.height as usize)
            .flat_map(|line| line[from_x..from_x + row].iter().copied())
            .collect();
        Ok(Self { area, bgra })
    }

    /// The pixels as red, green, blue, alpha.
    #[must_use]
    pub fn rgba(&self) -> Vec<u8> {
        self.bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
    }

    pub fn save(&self, path: &Path) -> Result<(), Error> {
        image::save_buffer(path, &self.rgba(), self.area.width, self.area.height, image::ExtendedColorType::Rgba8)?;
        Ok(())
    }
}
