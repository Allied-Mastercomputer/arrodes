//! Turns a line of text into a shape, with the letters of the interface.

use std::sync::Once;

use arrodes_core::port::{Lettering, Letters};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GdiFlush, SelectObject,
    SetBkMode, SetTextColor, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CALCRECT, DT_NOPREFIX, DT_SINGLELINE, FW_SEMIBOLD, OUT_DEFAULT_PRECIS, TRANSPARENT,
};

/// Letters drawn by Windows.
pub struct GdiLetters;

impl Letters for GdiLetters {
    fn draw(&self, text: &str, size: i32) -> Option<Lettering> {
        draw(text, size)
    }
}

/// Says once that letters are drawn, and once that it went well: a fault between the two is a fault of this file.
static BEGUN: Once = Once::new();
static DRAWN: Once = Once::new();

fn draw(text: &str, size: i32) -> Option<Lettering> {
    if text.trim().is_empty() || size <= 0 {
        return None;
    }
    BEGUN.call_once(|| arrodes_core::log::note("letters are drawn for the first time"));
    let mut letters: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: every handle is released before the block ends; the pixels are read after GdiFlush and before the bitmap that
    // owns them is deleted, and it holds width × height × 4 bytes.
    unsafe {
        let canvas = CreateCompatibleDC(None);
        if canvas.is_invalid() {
            return None;
        }
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            FW_SEMIBOLD.0.cast_signed(),
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_font = SelectObject(canvas, font.into());
        let mut space = RECT::default();
        DrawTextW(canvas, &mut letters, &raw mut space, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or_default(),
                biWidth: space.right,
                biHeight: -space.bottom,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = if space.right > 0 && space.bottom > 0 {
            CreateDIBSection(None, &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0).ok()
        } else {
            None
        };
        let label = bitmap.map(|bitmap| {
            let (width, height) = (space.right.unsigned_abs() as usize, space.bottom.unsigned_abs() as usize);
            let old_bitmap = SelectObject(canvas, bitmap.into());
            SetBkMode(canvas, TRANSPARENT);
            SetTextColor(canvas, COLORREF(0x00FF_FFFF));
            DrawTextW(canvas, &mut letters, &raw mut space, DT_SINGLELINE | DT_NOPREFIX);
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), width * height * 4);
            let cover = pixels.as_chunks::<4>().0.iter().map(|p| p[1]).collect();
            SelectObject(canvas, old_bitmap);
            let _ = DeleteObject(bitmap.into());
            Lettering { width, height, cover }
        });
        SelectObject(canvas, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(canvas);
        DRAWN.call_once(|| arrodes_core::log::note("letters were drawn"));
        label
    }
}
