//! The clipboard: what was just made can be pasted at once.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use arboard::{Clipboard as Board, ImageData};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::library::{is_layered, kind_of_file, Kind};
use arrodes_core::port::{Clipboard, PortError, PortResult};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

/// The clipboard of Windows.
pub struct SystemClipboard;

/// Another program may hold the clipboard for a moment, so it is tried for about a second.
fn with<T>(put: impl Fn(&mut Board) -> Result<T, arboard::Error>) -> PortResult<T> {
    let mut tries = 10;
    loop {
        match Board::new().and_then(|mut board| put(&mut board)) {
            Err(arboard::Error::ClipboardOccupied) if tries > 0 => {
                tries -= 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done.map_err(|e| PortError::failed("clipboard", e)),
        }
    }
}

impl Clipboard for SystemClipboard {
    fn put_picture(&self, picture: &Bitmap) -> PortResult<()> {
        let (width, height) = (picture.width() as usize, picture.height() as usize);
        with(|board| board.set_image(ImageData { width, height, bytes: Cow::Owned(picture.rgba()) }))
    }

    /// As copying the files in the file explorer does: a chat takes them as an upload.
    fn put_files(&self, paths: &[PathBuf]) -> PortResult<()> {
        with(|board| board.set().file_list(paths))
    }

    fn put_text(&self, text: &str) -> PortResult<()> {
        with(|board| board.set_text(text))
    }

    fn turn(&self) -> Option<u32> {
        // SAFETY: the call only reads.
        Some(unsafe { GetClipboardSequenceNumber() })
    }

    fn picture(&self) -> PortResult<Option<Bitmap>> {
        let picture = with(|board| match board.get_image() {
            Ok(image) => {
                let (width, height) = (u32::try_from(image.width), u32::try_from(image.height));
                let size = width.ok().zip(height.ok());
                Ok(size.and_then(|(width, height)| Bitmap::from_rgba(width, height, image.bytes.into_owned())))
            }
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error),
        });
        // a program may offer a picture nobody else can read, and the file explorer offers the file
        if let Err(error) = &picture {
            tracing::warn!("the picture of the clipboard cannot be read: {error}");
        }
        if let Ok(Some(picture)) = picture {
            return Ok(Some(picture));
        }
        let files = with(|board| match board.get().file_list() {
            Ok(files) => Ok(files),
            Err(arboard::Error::ContentNotAvailable) => Ok(Vec::new()),
            Err(error) => Err(error),
        })?;
        let mut pictures = files.iter().filter(|path| kind_of_file(path) == Some(Kind::Picture) && !is_layered(path));
        Ok(pictures.find_map(|path| load(path).ok()))
    }
}

fn load(path: &Path) -> Result<Bitmap, image::ImageError> {
    let picture = image::open(path)?.into_rgba8();
    let (width, height) = picture.dimensions();
    Ok(Bitmap::from_rgba(width, height, picture.into_raw()).unwrap_or_else(|| Bitmap::filled(1, 1, [0; 4])))
}
