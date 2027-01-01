//! What is kept between two runs of the app, seen from the inside. Nothing here says where or how it is kept.

use std::path::{Path, PathBuf};

use crate::library::Entry;
use crate::port::PortResult;
use crate::settings::{Settings, SettingsError};

/// The pictures, videos and steps of the person. The calls may wait for a disk: never from the thread of the interface.
pub trait LibraryRepository: Send + Sync {
    /// Everything in several folders, the newest first. A folder that is not there yet is empty.
    fn all(&self, folders: &[PathBuf]) -> Vec<Entry>;
    /// The videos that a crash has cut off.
    fn cut_off(&self, folder: &Path) -> Vec<PathBuf>;
    /// A path that is not taken: `name.kind`, else `name 2.kind` and so on.
    fn free_path(&self, folder: &Path, name: &str, extension: &str) -> PathBuf;
    /// Makes a folder that is not there yet.
    fn make_folder(&self, folder: &Path) -> PortResult<()>;
    /// The text of a file.
    fn read_text(&self, path: &Path) -> PortResult<String>;
    /// Writes a text file and the folders above it.
    fn save_text(&self, path: &Path, text: &str) -> PortResult<()>;
    /// Removes a file for good. What the person has made goes to the bin instead: [`crate::port::Files::discard`].
    fn remove(&self, path: &Path) -> PortResult<()>;
    /// Gives a file or a folder another name in the same folder; the ending stays. Never over another one. Tells its new path.
    fn rename(&self, path: &Path, name: &str) -> PortResult<PathBuf>;
    /// Copies a folder with the files in it. Nothing may be at the new place yet.
    ///
    /// # Errors
    /// When the disk is full, or something cannot be read; what was copied until then is gone again.
    fn copy_folder(&self, from: &Path, to: &Path) -> PortResult<()>;
    /// The size of a file; zero for one that is not there.
    fn size(&self, path: &Path) -> u64;
    /// How many files a folder holds.
    fn count(&self, folder: &Path) -> usize;
    /// What is free on the disk of a folder. `None` when the system does not say.
    fn free(&self, folder: &Path) -> Option<u64>;
}

/// The settings.
pub trait SettingsRepository: Send + Sync {
    /// The usual ones when none were kept yet.
    ///
    /// # Errors
    /// When what is there cannot be read; it is left as it is.
    fn load(&self, place: &Path) -> Result<Settings, SettingsError>;
    /// # Errors
    /// When they cannot be written; the old ones are still there then.
    fn save(&self, settings: &Settings, place: &Path) -> Result<(), SettingsError>;
    /// Puts settings that cannot be read beside, before new ones take their place.
    fn keep_broken(&self, place: &Path);
}
