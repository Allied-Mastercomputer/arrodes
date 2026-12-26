//! Pictures on disk, the file explorer and the recycle bin.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Files, PortError, PortResult};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::UI::Shell::{
    SHFileOperationW, ShellExecuteW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// The files as the file explorer handles them.
pub struct Explorer;

impl Files for Explorer {
    fn save_picture(&self, picture: &Bitmap, path: &Path) -> PortResult<()> {
        let kind = image::ExtendedColorType::Rgba8;
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(image::ImageError::from)
            .and_then(|()| image::save_buffer(path, &picture.rgba(), picture.width(), picture.height(), kind))
            .map_err(|e| PortError::failed("picture file", e))
    }

    fn load_picture(&self, path: &Path) -> PortResult<Bitmap> {
        let picture = image::open(path).map_err(|e| PortError::failed("picture file", e))?.into_rgba8();
        let (width, height) = picture.dimensions();
        let mut pixels = picture.into_raw();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Bitmap::new(width, height, pixels).ok_or(PortError::EmptyArea)
    }

    /// Opens a file with its program, a folder in the file explorer.
    fn show(&self, path: &Path) -> PortResult<()> {
        let target = HSTRING::from(path);
        // SAFETY: every text is alive for the call.
        let answer = unsafe { ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        // Windows documents a value above 32 as success
        if answer.0 as usize > 32 {
            Ok(())
        } else {
            Err(PortError::failed("open", format!("error {}", answer.0 as usize)))
        }
    }

    fn discard(&self, path: &Path) -> PortResult<()> {
        // the list of names ends with an empty one, so there are two zeros
        let names: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
        let mut wish = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(names.as_ptr()),
            fFlags: u16::try_from((FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT).0).unwrap_or_default(),
            ..Default::default()
        };
        // SAFETY: `names` is alive for the call and ends with two zeros.
        match unsafe { SHFileOperationW(&raw mut wish) } {
            0 => Ok(()),
            code => Err(PortError::failed("recycle bin", format!("error {code}"))),
        }
    }
}
