//! The clipboard: what was just captured can be pasted at once.

use std::borrow::Cow;
use std::path::Path;

use crate::still::Shot;
use crate::Error;

/// Puts the picture itself on the clipboard.
pub fn picture(shot: &Shot) -> Result<(), Error> {
    let bytes = Cow::Owned(shot.rgba());
    let picture = arboard::ImageData { width: shot.area.width as usize, height: shot.area.height as usize, bytes };
    arboard::Clipboard::new()?.set_image(picture)?;
    Ok(())
}

/// Puts a file on the clipboard, as copying it in the file explorer does.
pub fn file(path: &Path) -> Result<(), Error> {
    arboard::Clipboard::new()?.set().file_list(&[path])?;
    Ok(())
}
