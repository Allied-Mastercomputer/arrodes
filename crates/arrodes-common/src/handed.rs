//! Files the app is started with, as by a double press on one. A copy that runs already is only called, so the names wait in a file
//! until it has read them.

use std::fmt::Write;
use std::path::{Path, PathBuf};

/// Where the names wait, beside the other folders of the app.
#[must_use]
pub fn place(logs: &Path) -> PathBuf {
    logs.with_file_name("to-open.txt")
}

/// Leaves the files among these arguments for the copy that runs. False when there are none, or they cannot be left.
#[must_use]
pub fn leave(place: &Path, arguments: impl Iterator<Item = String>) -> bool {
    let files = arguments.filter_map(|argument| std::path::absolute(argument).ok()).filter(|file| file.exists());
    let mut text = String::new();
    for file in files {
        let _ = writeln!(text, "{}", file.display());
    }
    if text.is_empty() {
        return false;
    }
    let folder = place.parent().map_or(Ok(()), std::fs::create_dir_all);
    folder.and_then(|()| std::fs::write(place, text)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_that_are_there_are_left() {
        let folder = std::env::temp_dir().join(format!("arrodes-handed-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (file, place) = (folder.join("bug.arrodes"), place(&folder.join("logs")));
        std::fs::write(&file, "x").unwrap();
        assert!(!leave(&place, ["--tray".to_owned()].into_iter()) && !place.exists());
        assert!(leave(&place, ["--tray".to_owned(), file.display().to_string()].into_iter()));
        assert_eq!(std::fs::read_to_string(&place).unwrap().trim(), file.display().to_string());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
