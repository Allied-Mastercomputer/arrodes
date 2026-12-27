//! The clipboard. A library picks the way: the data control protocol where the compositor has it (KDE, wlroots), and
//! `XWayland` where it does not (GNOME), which hands the content on to Wayland programs without the app having the focus.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use arboard::{Clipboard as Board, ImageData};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Clipboard, PortError, PortResult};

/// Kept open: on X11 what was copied is served by its owner for as long as it lives.
#[derive(Default)]
pub struct SystemClipboard(Mutex<Option<Board>>);

impl SystemClipboard {
    fn with<T>(&self, put: impl FnOnce(&mut Board) -> Result<T, arboard::Error>) -> PortResult<T> {
        let failed = |e: arboard::Error| PortError::failed("clipboard", e);
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let board = match &mut *held {
            Some(board) => board,
            None => held.insert(Board::new().map_err(failed)?),
        };
        put(board).map_err(failed)
    }
}

impl Clipboard for SystemClipboard {
    fn put_picture(&self, picture: &Bitmap) -> PortResult<()> {
        let data = ImageData {
            width: picture.width() as usize,
            height: picture.height() as usize,
            bytes: Cow::Owned(picture.rgba()),
        };
        self.with(|board| board.set_image(data))
    }

    fn put_files(&self, paths: &[PathBuf]) -> PortResult<()> {
        self.with(|board| board.set().file_list(paths))
    }

    fn put_text(&self, text: &str) -> PortResult<()> {
        self.with(|board| board.set_text(text))
    }

    fn picture(&self) -> PortResult<Option<Bitmap>> {
        self.with(|board| match board.get_image() {
            Ok(image) => {
                let size = u32::try_from(image.width).ok().zip(u32::try_from(image.height).ok());
                Ok(size.and_then(|(width, height)| Bitmap::from_rgba(width, height, image.bytes.into_owned())))
            }
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error),
        })
    }
}
