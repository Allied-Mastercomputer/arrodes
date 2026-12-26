//! The clipboard: what was just made can be pasted at once.

use std::borrow::Cow;
use std::path::PathBuf;
use std::time::Duration;

use arboard::{Clipboard as Board, ImageData};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Clipboard, PortError, PortResult};

/// The clipboard of Windows.
pub struct SystemClipboard;

/// Another program may hold the clipboard for a moment, so it is tried for about a second.
fn with(put: impl Fn(&mut Board) -> Result<(), arboard::Error>) -> PortResult<()> {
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
}
