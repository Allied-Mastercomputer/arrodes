//! Pictures on disk, the file explorer and the recycle bin.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use arrodes_core::bitmap::Bitmap;
use arrodes_core::paint::flip_rows;
use arrodes_core::port::{Files, PortError, PortResult};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, CLSID_DragDropHelper, IDragSourceHelper, ILCreateFromPathW, ILFree,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHFileOperationW, ShellExecuteW, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_SILENT, FO_DELETE, SHDRAGIMAGE, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// The name the shell has for a file. It is freed with this value.
struct ShellName(*mut ITEMIDLIST);

impl Drop for ShellName {
    fn drop(&mut self) {
        // SAFETY: the name comes from `ILCreateFromPathW` and is freed once.
        unsafe { ILFree(Some(self.0)) };
    }
}

/// Puts a small picture beside the pointer for as long as `files` are dragged.
///
/// # Safety
/// COM has to be started on this thread.
unsafe fn show_dragged(files: &IDataObject, picture: &Bitmap) -> windows::core::Result<()> {
    let (width, height) = (picture.width().cast_signed(), picture.height().cast_signed());
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or_default(),
            biWidth: width,
            biHeight: height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // a bitmap of Windows starts with its lowest row
    let mut pixels = picture.bgra().to_vec();
    flip_rows(&mut pixels, picture.width());
    let mut bits = std::ptr::null_mut();
    // SAFETY: the bitmap has room for width × height × 4 bytes. The helper owns it once it has taken it; else it is deleted
    // here.
    unsafe {
        let bitmap = CreateDIBSection(None, &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
        let image = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: width, cy: height },
            ptOffset: POINT { x: width / 2, y: height / 2 },
            hbmpDragImage: bitmap,
            crColorKey: COLORREF(u32::MAX),
        };
        CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)
            .and_then(|helper| helper.InitializeFromBitmap(&raw const image, files))
            .inspect_err(|_| {
                let _ = DeleteObject(bitmap.into());
            })
    }
}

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

    fn drag_out(&self, paths: &[PathBuf], picture: Option<&Bitmap>) -> PortResult<()> {
        // SAFETY: each text is alive for its call; a file that is gone gives no name.
        let names = paths.iter().map(|path| ShellName(unsafe { ILCreateFromPathW(&HSTRING::from(path.as_path())) }));
        let names: Vec<ShellName> = names.filter(|name| !name.0.is_null()).collect();
        if names.is_empty() {
            return Err(PortError::EmptyArea);
        }
        let list: Vec<*const ITEMIDLIST> = names.iter().map(|name| name.0.cast_const()).collect();
        // SAFETY: the names live until the end of this function. The interface has started OLE on this thread.
        unsafe {
            SHCreateShellItemArrayFromIDLists(&list)
                .and_then(|items| items.BindToHandler::<_, IDataObject>(None, &BHID_DataObject))
                .and_then(|files| {
                    if let Some(picture) = picture {
                        // without it the files still go; only the pointer has nothing beside it
                        let _ = show_dragged(&files, picture);
                    }
                    SHDoDragDrop(None, &files, None::<&IDropSource>, DROPEFFECT_COPY)
                })
        }
        .map(|_| ())
        .map_err(|e| PortError::failed("drag", e))
    }
}
