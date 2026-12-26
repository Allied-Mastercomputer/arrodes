//! The files the person has made. The folder itself is the library: nothing is kept beside it that could disagree.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Video,
    /// A folder with the pictures and the text of steps.
    Steps,
}

/// The text file that makes a folder a set of steps.
pub const STEPS_FILE: &str = "steps.md";

/// One file or set of steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    pub name: String,
    pub changed: SystemTime,
}

/// Begins the name of a video that is still being written. One that is left after a crash can never be opened.
pub const UNFINISHED: &str = ".unfinished ";

/// The videos in a folder that a crash has cut off.
#[must_use]
pub fn unfinished(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    files.filter(|file| file.file_name().to_string_lossy().starts_with(UNFINISHED)).map(|file| file.path()).collect()
}

impl Entry {
    fn read(path: PathBuf) -> Option<Self> {
        let about = std::fs::metadata(&path).ok()?;
        let name = path.file_name()?.to_string_lossy();
        // an empty file is one that could not be written
        if name.starts_with(UNFINISHED) || about.is_file() && about.len() == 0 {
            return None;
        }
        let kind = kind_of(&path)?;
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
        let name = path.file_stem()?.to_string_lossy().into_owned();
        Some(Self { path, kind, name, changed })
    }
}

fn kind_of(path: &Path) -> Option<Kind> {
    if path.is_dir() {
        return path.join(STEPS_FILE).is_file().then_some(Kind::Steps);
    }
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" => Some(Kind::Picture),
        "mp4" | "gif" => Some(Kind::Video),
        _ => None,
    }
}

/// What to show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub kind: Option<Kind>,
    /// Part of a name; upper and lower case are the same.
    pub text: String,
}

impl Filter {
    #[must_use]
    pub fn takes(&self, entry: &Entry) -> bool {
        self.kind.is_none_or(|kind| kind == entry.kind)
            && entry.name.to_lowercase().contains(&self.text.trim().to_lowercase())
    }
}

/// Everything in `folder`, the newest first. A folder that is not there yet is empty.
#[must_use]
pub fn scan(folder: &Path) -> Vec<Entry> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut entries: Vec<Entry> = files.filter_map(|file| Entry::read(file.path())).collect();
    entries.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| b.name.cmp(&a.name)));
    entries
}

/// Everything in several folders, the newest first. A folder named twice is read once.
#[must_use]
pub fn scan_all(folders: &[PathBuf]) -> Vec<Entry> {
    let mut seen: Vec<&PathBuf> = Vec::new();
    let mut entries = Vec::new();
    for folder in folders {
        if !seen.contains(&folder) {
            seen.push(folder);
            entries.extend(scan(folder));
        }
    }
    entries.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| b.name.cmp(&a.name)));
    entries
}

/// Whether the app gave this name: it ends with a time such as `2026-12-26 14.05.09`, maybe with a number behind it.
/// The person may keep other pictures in the same folder, and those are never thrown away.
#[must_use]
pub fn is_own_name(name: &str) -> bool {
    let fits = |text: &str| {
        text.len() == STAMP.len()
            && text.bytes().zip(STAMP.bytes()).all(|(c, p)| if p == b'0' { c.is_ascii_digit() } else { c == p })
    };
    let ends_with_stamp =
        |text: &str| text.len().checked_sub(STAMP.len()).and_then(|at| text.get(at..)).is_some_and(fits);
    ends_with_stamp(name)
        || name
            .rsplit_once(' ')
            .is_some_and(|(before, number)| number.bytes().all(|c| c.is_ascii_digit()) && ends_with_stamp(before))
}

/// The form of a time in a name; a zero stands for any digit.
const STAMP: &str = "0000-00-00 00.00.00";

/// The files of the app that are older than `days`; none when `days` is zero.
#[must_use]
pub fn outdated(entries: &[Entry], days: u32, now: SystemTime) -> Vec<PathBuf> {
    let age = Duration::from_secs(u64::from(days) * 24 * 60 * 60);
    let old = |entry: &&Entry| now.duration_since(entry.changed).is_ok_and(|passed| passed > age);
    let own = |entry: &&Entry| days > 0 && is_own_name(&entry.name);
    entries.iter().filter(own).filter(old).map(|entry| entry.path.clone()).collect()
}

/// A path in `folder` that is not taken: `name.kind`, else `name 2.kind` and so on.
#[must_use]
pub fn free_path(folder: &Path, name: &str, extension: &str) -> PathBuf {
    let safe: String =
        name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c }).collect();
    let file = |suffix: &str| {
        let base = format!("{}{suffix}", safe.trim());
        folder.join(if extension.is_empty() { base } else { format!("{base}.{extension}") })
    };
    let first = file("");
    if !first.exists() {
        return first;
    }
    (2..=u32::MAX).map(|n| file(&format!(" {n}"))).find(|path| !path.exists()).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("arrodes-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("Đặt hàng")).unwrap();
        for file in ["Lỗi giỏ hàng.png", "Quay.mp4", "notes.txt", "Đặt hàng/steps.md"] {
            std::fs::write(folder.join(file), "x").unwrap();
        }
        folder
    }

    #[test]
    fn only_what_the_app_makes_is_listed() {
        let folder = folder("list");
        let mut names: Vec<String> = scan(&folder).into_iter().map(|e| e.name).collect();
        names.sort();
        assert_eq!(names, ["Lỗi giỏ hàng", "Quay", "Đặt hàng"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_filter_takes_a_kind_and_a_part_of_the_name() {
        let folder = folder("filter");
        let filter = Filter { kind: Some(Kind::Picture), text: " GIỎ ".into() };
        let found: Vec<Entry> = scan(&folder).into_iter().filter(|e| filter.takes(e)).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Picture);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_old_files_of_the_app_are_outdated() {
        let day = Duration::from_hours(24);
        let now = SystemTime::UNIX_EPOCH + 100 * day;
        let entry = |name: &str, age: u32| Entry {
            path: name.into(),
            kind: Kind::Picture,
            name: name.into(),
            changed: now - age * day,
        };
        let entries = [
            entry("2026-12-26 14.05.09", 40),
            entry("Giỏ hàng 2026-12-26 14.05.09 2", 40),
            entry("2026-12-26 14.05.10", 10),
            entry("Ảnh cưới", 90),
        ];
        let gone: Vec<PathBuf> = vec!["2026-12-26 14.05.09".into(), "Giỏ hàng 2026-12-26 14.05.09 2".into()];
        assert_eq!(outdated(&entries, 30, now), gone);
        assert_eq!(outdated(&entries, 0, now), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_new_file_never_takes_the_place_of_another() {
        let folder = folder("free");
        assert_eq!(free_path(&folder, "Quay", "mp4"), folder.join("Quay 2.mp4"));
        assert_eq!(free_path(&folder, "a:b/c", "png"), folder.join("a-b-c.png"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
