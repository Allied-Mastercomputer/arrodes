//! Pictures on disk, the file explorer and the recycle bin.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrodes_common::layers;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::drawing::work::Work;
use arrodes_core::library::{is_layered, is_unsaved};
use arrodes_core::paint::flip_rows;
use arrodes_core::port::{Files, NameAsk, PortError, PortResult};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, ERROR_CANCELLED, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDataObject, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY, DROPEFFECT_NONE};
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetCapture;
use windows::Win32::UI::Shell::Common::{COMDLG_FILTERSPEC, ITEMIDLIST};
use windows::Win32::UI::Shell::{
    BHID_DataObject, CLSID_DragDropHelper, FileSaveDialog, IDragSourceHelper, IFileSaveDialog, ILCreateFromPathW,
    ILFree, IShellItem, SHChangeNotify, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
    SHFileOperationW, SHOpenFolderAndSelectItems, ShellExecuteExW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT,
    FOF_WANTNUKEWARNING, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FO_DELETE, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC,
    SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHDRAGIMAGE, SHELLEXECUTEINFOW, SHFILEOPSTRUCTW, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetForegroundWindow, GetWindowThreadProcessId, SendMessageW, ASFW_ANY, SW_SHOWNORMAL,
    WM_LBUTTONUP,
};

use crate::window::OUTSIDE;

/// Asks the shell on a thread of its own, and waits for it. The shell needs a thread that is set up for it and handles
/// messages while it works: the thread of the interface would be entered a second time, and one that is shared would stay
/// set up this way for whoever gets it next.
fn ask_shell<T: Send>(ask: impl FnOnce() -> PortResult<T> + Send) -> PortResult<T> {
    std::thread::scope(|scope| {
        let asking = scope.spawn(|| {
            // SAFETY: what is started here is ended on the same thread, and nothing of it outlives the call between.
            let started = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
            let answer = ask();
            if started {
                // SAFETY: as above.
                unsafe { CoUninitialize() };
            }
            answer
        });
        asking.join().unwrap_or_else(|_| Err(PortError::failed("shell", "it gave no answer")))
    })
}

/// The dialog of the system for a new file.
fn name_dialog(ask: &NameAsk) -> windows::core::Result<Option<PathBuf>> {
    let names: Vec<(HSTRING, HSTRING)> = ask
        .kinds
        .iter()
        .map(|(name, ending)| (HSTRING::from(format!("{name} (*.{ending})")), HSTRING::from(format!("*.{ending}"))))
        .collect();
    let kinds: Vec<COMDLG_FILTERSPEC> = names
        .iter()
        .map(|(name, ending)| COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(ending.as_ptr()) })
        .collect();
    // SAFETY: every text lives until the dialog is gone, and the name the shell makes is given back to it.
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetFileTypes(&kinds)?;
        if let Some((_, ending)) = ask.kinds.first() {
            dialog.SetDefaultExtension(&HSTRING::from(*ending))?;
        }
        dialog.SetFileName(&HSTRING::from(ask.name.as_str()))?;
        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(ask.folder.as_path()), None)
        {
            dialog.SetFolder(&folder)?;
        }
        dialog.SetOptions(dialog.GetOptions()? | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM)?;
        // the window that asks stays behind it, and takes no press meanwhile
        let (front, mut process) = (GetForegroundWindow(), 0);
        GetWindowThreadProcessId(front, Some(&raw mut process));
        match dialog.Show((process == GetCurrentProcessId()).then_some(front)) {
            Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let chosen = path.to_hstring().to_os_string();
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(Some(PathBuf::from(chosen)))
    }
}

/// Moves a file or a folder to the recycle bin.
fn throw_away(path: &Path) -> PortResult<()> {
    // the list of names ends with an empty one, so there are two zeros
    let names: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut wish = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(names.as_ptr()),
        fFlags: u16::try_from((FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_SILENT).0)
            .unwrap_or_default(),
        ..Default::default()
    };
    // SAFETY: `names` is alive for the call and ends with two zeros.
    match unsafe { SHFileOperationW(&raw mut wish) } {
        // a drive without a bin would lose it for good: Windows asks first, and the person said no
        0 if wish.fAnyOperationsAborted.as_bool() => Err(PortError::failed("recycle bin", "it was kept")),
        0 => Ok(()),
        code => Err(PortError::failed("recycle bin", format!("error {code}"))),
    }
}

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
pub struct Explorer {
    pub writer: Arc<dyn Writer>,
}

/// Tells the system, for this person only, that drawings with their layers are opened by this program. It is told anew at every
/// save, as the program may have been moved since.
fn open_layers_here() -> std::io::Result<()> {
    let program = std::env::current_exe()?;
    let command = format!("\"{}\" \"%1\"", program.display());
    let keys = [
        (w!("Software\\Classes\\.arrodes"), "Arrodes.Drawing".to_owned()),
        (w!("Software\\Classes\\Arrodes.Drawing"), "Arrodes".to_owned()),
        (w!("Software\\Classes\\Arrodes.Drawing\\shell\\open\\command"), command),
    ];
    for (key, text) in keys {
        let text = HSTRING::from(text);
        let bytes = u32::try_from((text.len() + 1) * 2).unwrap_or_default();
        // SAFETY: the texts are alive for the call, and the length is that of the text with its closing zero.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, None, REG_SZ.0, Some(text.as_ptr().cast()), bytes) }
            .ok()
            .map_err(std::io::Error::other)?;
    }
    // SAFETY: nothing is passed; the desktop only looks at the kinds of files again.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

impl Files for Explorer {
    fn save_picture(&self, picture: &Bitmap, path: &Path) -> PortResult<()> {
        // a JPEG knows no clear places
        let jpeg = path
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("jpg") || ending.eq_ignore_ascii_case("jpeg"));
        let (pixels, kind) = if jpeg {
            let rgba = picture.rgba();
            (
                rgba.as_chunks::<4>().0.iter().flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect(),
                image::ExtendedColorType::Rgb8,
            )
        } else {
            (picture.rgba(), image::ExtendedColorType::Rgba8)
        };
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(image::ImageError::from)
            .and_then(|()| image::save_buffer(path, &pixels, picture.width(), picture.height(), kind))
            .map_err(|e| PortError::failed("picture file", e))
    }

    fn save_layers(&self, work: &Work, path: &Path) -> PortResult<()> {
        layers::save(work, path, &*self.writer)?;
        // only a file the person has put somewhere is ever pressed twice there
        if !is_unsaved(path) {
            if let Err(error) = open_layers_here() {
                tracing::warn!("a drawing is not opened by a double press on it: {error}");
            }
        }
        Ok(())
    }

    fn load_layers(&self, path: &Path) -> PortResult<Work> {
        layers::load(path)
    }

    fn load_picture(&self, path: &Path) -> PortResult<Bitmap> {
        if is_layered(path) {
            return layers::finished(path);
        }
        let picture = image::open(path).map_err(|e| PortError::failed("picture file", e))?.into_rgba8();
        let (width, height) = picture.dimensions();
        let mut pixels = picture.into_raw();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Bitmap::new(width, height, pixels).ok_or(PortError::EmptyArea)
    }

    fn open_camera_privacy(&self) -> PortResult<()> {
        self.show(Path::new("ms-settings:privacy-webcam"))
    }

    /// Opens a file with its program, a folder in the file explorer.
    fn show(&self, path: &Path) -> PortResult<()> {
        // with a separator at its end a folder is never taken for a program of the same name
        let target = if path.is_dir() { HSTRING::from(path.join("").as_path()) } else { HSTRING::from(path) };
        let open = |how: PCWSTR| {
            // SAFETY: every text is alive for the call.
            let code = unsafe {
                // the program that opens may come to the front; without this it can stay behind the other windows
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let mut wish = SHELLEXECUTEINFOW {
                    cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or_default(),
                    // this thread ends right after, so everything has to be done by then; what goes wrong is told by the app
                    fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                    lpVerb: how,
                    lpFile: PCWSTR(target.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                let _ = ShellExecuteExW(&raw mut wish);
                wish.hInstApp.0 as usize
            };
            tracing::info!("the system answers {code}");
            code
        };
        // Windows documents a value above 32 as success, and 27 and 31 as "no program is known for this kind of file"
        ask_shell(|| match open(w!("open")) {
            33.. => Ok(()),
            27 | 31 if open(w!("openas")) > 32 => Ok(()),
            code => Err(PortError::failed("open", format!("error {code}"))),
        })
    }

    fn ask_name(&self, ask: &NameAsk) -> PortResult<Option<PathBuf>> {
        ask_shell(|| name_dialog(ask).map_err(|error| PortError::failed("save dialog", error)))
    }

    fn reveal(&self, path: &Path) -> PortResult<()> {
        if !path.exists() {
            // it was moved or deleted meanwhile; its folder is still of use
            return path.parent().map_or(Err(PortError::EmptyArea), |folder| self.show(folder));
        }
        ask_shell(|| {
            // SAFETY: the text is alive for the call; the name lives until the end of this block.
            unsafe {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let name = ShellName(ILCreateFromPathW(&HSTRING::from(path)));
                if name.0.is_null() {
                    return Err(PortError::failed("open", "the file has no name in the shell"));
                }
                // a file without a list means: open its folder and choose it
                SHOpenFolderAndSelectItems(name.0, None, 0).map_err(|e| PortError::failed("open", e))
            }
        })
    }

    fn discard(&self, path: &Path) -> PortResult<()> {
        // the editor may still hold its parts open
        crate::edited::close(path);
        ask_shell(|| throw_away(path))
    }

    fn drag_out(&self, paths: &[PathBuf], picture: Option<&Bitmap>) -> PortResult<bool> {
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
                    // the drag swallows the end of the press, as moving a window does; the interface must not wait for it
                    let window = GetCapture();
                    if !window.is_invalid() {
                        SendMessageW(window, WM_LBUTTONUP, Some(WPARAM(0)), Some(OUTSIDE));
                    }
                    SHDoDragDrop(None, &files, None::<&IDropSource>, DROPEFFECT_COPY)
                })
        }
        .map(|effect| effect != DROPEFFECT_NONE)
        .map_err(|e| PortError::failed("drag", e))
    }
}
