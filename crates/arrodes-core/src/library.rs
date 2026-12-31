//! What the files of the person are called and mean. Where they are kept is a matter of [`crate::repository`].

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Picture,
    Video,
    /// A folder with the pictures and the text of steps.
    Steps,
    /// A folder with the parts of a recording that is edited.
    Project,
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

/// Begins the name of a video that is still being written. One that is left after a crash holds what was recorded until then.
pub const UNFINISHED: &str = ".unfinished ";

/// A name as the files of every system can have it; `None` when nothing is left of it.
#[must_use]
pub fn clean_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control() && !"\\/:*?\"<>|".contains(*c)).collect();
    let mut name = name.trim().trim_end_matches(['.', ' ']).to_owned();
    // Windows has devices with these names and makes no file that is called like one, whatever its ending
    let first = name.split('.').next().unwrap_or_default().trim().to_ascii_uppercase();
    let numbered = |device: &str| first.strip_prefix(device).is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']));
    if ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) || numbered("COM") || numbered("LPT") {
        name.insert(0, '_');
    }
    (!name.is_empty() && !name.starts_with('.')).then_some(name)
}

/// Whether a file with this name is a video that is still being written, or was when the app was ended by force.
#[must_use]
pub fn is_unfinished(name: &str) -> bool {
    name.starts_with(UNFINISHED)
}

/// The endings of the files that can be opened to be changed. What the system cannot read is told when it is opened.
pub const VIDEOS: [&str; 8] = ["mp4", "mov", "avi", "mkv", "webm", "wmv", "m4v", "flv"];
pub const PICTURES: [&str; 9] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", LAYERS];

/// The ending of a drawing that can be changed again.
pub const LAYERS: &str = "arrodes";

/// Ends the name of a drawing that was put aside before the person saved or copied it. It is kept with its layers.
pub const UNSAVED: &str = ".unsaved";

/// Whether a file holds a drawing that nobody saved yet.
#[must_use]
pub fn is_unsaved(path: &Path) -> bool {
    is_layered(path) && path.file_stem().is_some_and(|name| name.to_string_lossy().ends_with(UNSAVED))
}

/// Whether a file is a drawing with its layers.
#[must_use]
pub fn is_layered(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(LAYERS))
}

/// What a file is by the ending of its name; `None` for one the app has nothing to do with.
#[must_use]
pub fn kind_of_file(path: &Path) -> Option<Kind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | LAYERS => Some(Kind::Picture),
        "mp4" | "gif" => Some(Kind::Video),
        _ => None,
    }
}

/// Whether a file is a moving picture without sound. It is made to be sent, and any program shows it; it is not cut again.
#[must_use]
pub fn is_gif(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("gif"))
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
        // a recording that is still to be edited is a video to whoever looks for it
        let kind = if entry.kind == Kind::Project { Kind::Video } else { entry.kind };
        self.kind.is_none_or(|wanted| wanted == kind)
            && entry.name.to_lowercase().contains(&self.text.trim().to_lowercase())
    }
}

/// The order of the library: the newest first.
#[must_use]
pub fn by_age(a: &Entry, b: &Entry) -> Ordering {
    b.changed.cmp(&a.changed).then_with(|| b.name.cmp(&a.name))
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

/// The name of a file without what no system allows in one; from the second one on with its number. Steps have no ending.
#[must_use]
pub fn file_name(name: &str, number: u32, extension: &str) -> String {
    let safe: String =
        name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c }).collect();
    let number = if number > 1 { format!(" {number}") } else { String::new() };
    let ending = if extension.is_empty() { String::new() } else { format!(".{extension}") };
    format!("{}{number}{ending}", safe.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_known_by_its_ending() {
        assert_eq!(kind_of_file(Path::new("Lỗi.PNG")), Some(Kind::Picture));
        assert_eq!(kind_of_file(Path::new("Lỗi.arrodes")), Some(Kind::Picture));
        assert_eq!(kind_of_file(Path::new("notes.txt")), None);
        assert!(is_unsaved(Path::new("2026-12-26 14.05.09.unsaved.arrodes")));
        assert!(!is_unsaved(Path::new("2026-12-26 14.05.09.arrodes")) && !is_unsaved(Path::new("a.unsaved.png")));
        assert!(is_unfinished(".unfinished 2026-12-26 14.05.09.mp4"));
    }

    #[test]
    fn a_name_is_made_fit_for_every_system() {
        assert_eq!(clean_name("con.report").as_deref(), Some("_con.report"));
        assert_eq!(clean_name("COM3").as_deref(), Some("_COM3"));
        assert_eq!(clean_name("Contact. ").as_deref(), Some("Contact"));
        assert_eq!(clean_name("com30").as_deref(), Some("com30"));
        assert_eq!(file_name("a:b/c ", 1, "png"), "a-b-c.png");
        assert_eq!(file_name("Quay", 2, "mp4"), "Quay 2.mp4");
        assert_eq!(file_name("Đặt hàng", 1, ""), "Đặt hàng");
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
}
