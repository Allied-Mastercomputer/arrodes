//! The files of the person in the folders they chose. A folder is the whole truth: nothing is kept beside it that could disagree.

use std::path::{Path, PathBuf};

use arrodes_core::library::{
    by_age, clean_name, file_name, is_unfinished, is_unsaved, kind_of_file, Entry, Kind, STEPS_FILE, UNFINISHED,
    UNSAVED,
};
use arrodes_core::port::{PortError, PortResult};
use arrodes_core::project::{Project, SCREEN};
use arrodes_core::repository::LibraryRepository;

pub struct Folders;

fn files_in(folder: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path())
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// What a folder is by the file it holds.
fn folder_kind(folder: &Path) -> Option<Kind> {
    if folder.join(STEPS_FILE).is_file() {
        Some(Kind::Steps)
    } else {
        Project::file(folder).is_file().then_some(Kind::Project)
    }
}

/// A recording that was to be edited and was cut off: its screen was still being written, and nothing says what it is.
fn cut_off_in(folder: &Path) -> Option<PathBuf> {
    let screen = folder.join(format!("{UNFINISHED}{SCREEN}"));
    (screen.is_file() && !Project::file(folder).is_file()).then_some(screen)
}

fn read(path: PathBuf) -> Option<Entry> {
    let about = std::fs::metadata(&path).ok()?;
    // an empty file is one that could not be written
    if is_unfinished(&name_of(&path)) || about.is_file() && about.len() == 0 {
        return None;
    }
    let kind = if about.is_dir() { folder_kind(&path)? } else { kind_of_file(&path)? };
    let mut name = path.file_stem()?.to_string_lossy().into_owned();
    if is_unsaved(&path) {
        name.truncate(name.len() - UNSAVED.len());
    }
    Some(Entry { kind, name, changed: about.modified().ok()?, path })
}

fn failed(error: std::io::Error) -> PortError {
    PortError::failed("file", error)
}

impl LibraryRepository for Folders {
    fn all(&self, folders: &[PathBuf]) -> Vec<Entry> {
        let mut seen: Vec<&PathBuf> = Vec::new();
        for folder in folders {
            if !seen.contains(&folder) {
                seen.push(folder);
            }
        }
        let mut entries: Vec<Entry> = seen.into_iter().flat_map(|folder| files_in(folder)).filter_map(read).collect();
        entries.sort_by(by_age);
        entries
    }

    fn cut_off(&self, folder: &Path) -> Vec<PathBuf> {
        files_in(folder)
            .filter_map(
                |path| if path.is_dir() { cut_off_in(&path) } else { is_unfinished(&name_of(&path)).then_some(path) },
            )
            .collect()
    }

    fn free_path(&self, folder: &Path, name: &str, extension: &str) -> PathBuf {
        let first = folder.join(file_name(name, 1, extension));
        let mut others = (2..=u32::MAX).map(|number| folder.join(file_name(name, number, extension)));
        if first.exists() {
            others.find(|path| !path.exists()).unwrap_or(first)
        } else {
            first
        }
    }

    fn save_text(&self, path: &Path, text: &str) -> PortResult<()> {
        path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, text)).map_err(failed)
    }

    fn make_folder(&self, folder: &Path) -> PortResult<()> {
        std::fs::create_dir_all(folder).map_err(failed)
    }

    fn read_text(&self, path: &Path) -> PortResult<String> {
        std::fs::read_to_string(path).map_err(failed)
    }

    fn remove(&self, path: &Path) -> PortResult<()> {
        std::fs::remove_file(path).map_err(failed)
    }

    fn rename(&self, path: &Path, name: &str) -> PortResult<PathBuf> {
        let Some(name) = clean_name(name) else {
            return Err(failed(std::io::ErrorKind::InvalidFilename.into()));
        };
        // a dot in the name of a folder is no ending
        let ending = path.extension().filter(|_| path.is_file()).map(|ending| format!(".{}", ending.to_string_lossy()));
        let to = path.with_file_name(name + &ending.unwrap_or_default());
        if to == path {
            return Ok(to);
        }
        if to.exists() {
            return Err(failed(std::io::ErrorKind::AlreadyExists.into()));
        }
        std::fs::rename(path, &to).map_err(failed)?;
        Ok(to)
    }

    fn copy_folder(&self, from: &Path, to: &Path) -> PortResult<()> {
        std::fs::create_dir(to).map_err(failed)?;
        let copied = std::fs::read_dir(from).and_then(|files| {
            for file in files {
                let file = file?;
                if file.file_type()?.is_file() {
                    std::fs::copy(file.path(), to.join(file.file_name()))?;
                }
            }
            Ok(())
        });
        copied.map_err(|error| {
            // half a recording would stand in the library as a whole one
            let _ = std::fs::remove_dir_all(to);
            failed(error)
        })
    }

    fn size(&self, path: &Path) -> u64 {
        std::fs::metadata(path).map_or(0, |about| about.len())
    }

    fn count(&self, folder: &Path) -> usize {
        files_in(folder).count()
    }

    fn free(&self, folder: &Path) -> Option<u64> {
        let there = folder.ancestors().find(|folder| folder.is_dir())?;
        fs4::available_space(there).ok()
    }
}

#[cfg(test)]
mod tests {
    use arrodes_core::library::Filter;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("arrodes-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("Đặt hàng")).unwrap();
        for file in ["Lỗi giỏ hàng.png", "Quay.mp4", "notes.txt", "Đặt hàng/steps.md", ".unfinished Dở.mp4"]
        {
            std::fs::write(folder.join(file), "x").unwrap();
        }
        folder
    }

    #[test]
    fn only_what_the_app_makes_is_listed() {
        let folder = folder("list");
        let twice = [folder.clone(), folder.clone()];
        let mut names: Vec<String> = Folders.all(&twice).into_iter().map(|e| e.name).collect();
        names.sort();
        assert_eq!(names, ["Lỗi giỏ hàng", "Quay", "Đặt hàng"]);
        assert_eq!(Folders.cut_off(&folder), [folder.join(".unfinished Dở.mp4")]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_new_name_keeps_the_ending_and_never_covers_another_file() {
        let folder = folder("rename");
        let renamed = Folders.rename(&folder.join("Quay.mp4"), " Quay: lần 2 ").unwrap();
        assert_eq!(renamed, folder.join("Quay lần 2.mp4"));
        std::fs::write(folder.join("Khác.mp4"), "y").unwrap();
        assert!(Folders.rename(&renamed, "Khác").is_err());
        assert!(Folders.rename(&renamed, " / ").is_err());
        assert_eq!(Folders.rename(&folder.join("Đặt hàng"), "Bước 1.2").unwrap(), folder.join("Bước 1.2"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_filter_takes_a_kind_and_a_part_of_the_name() {
        let folder = folder("filter");
        let filter = Filter { kind: Some(Kind::Picture), text: " GIỎ ".into() };
        let all = Folders.all(std::slice::from_ref(&folder));
        let found: Vec<&Entry> = all.iter().filter(|entry| filter.takes(entry)).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Picture);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_new_file_never_takes_the_place_of_another() {
        let folder = folder("free");
        assert_eq!(Folders.free_path(&folder, "Quay", "mp4"), folder.join("Quay 2.mp4"));
        assert_eq!(Folders.free_path(&folder, "a:b/c", "png"), folder.join("a-b-c.png"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_room_on_a_disk_is_known_before_its_folder_is_made() {
        assert!(Folders.free(&std::env::temp_dir().join("arrodes-not-there/yet")).is_some_and(|free| free > 0));
    }
}
