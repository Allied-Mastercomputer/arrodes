//! What the trial did, on the screen and in a file the tester can send back.

use std::fmt::Display;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Lines kept on the screen.
const SHOWN: usize = 18;

pub struct Journal {
    folder: PathBuf,
    file: Option<File>,
    lines: Vec<String>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Journal {
    pub fn open() -> Self {
        let folder = super::folder();
        let made = std::fs::create_dir_all(&folder).and_then(|()| File::create(folder.join("arrodes-log.txt")));
        let mut journal = Self { folder, file: None, lines: Vec::new() };
        match made {
            Ok(file) => journal.file = Some(file),
            Err(error) => journal.say(format!("LỖI không ghi được log: {error}")),
        }
        journal
    }

    pub fn say(&mut self, line: impl Into<String>) {
        let line = line.into();
        if let Some(file) = self.file.as_mut() {
            let _ = writeln!(file, "{} {line}", now());
        }
        self.lines.push(line);
    }

    /// The value, or `None` after writing down which step failed and why.
    pub fn check<T, E: Display>(&mut self, step: &str, result: Result<T, E>) -> Option<T> {
        result.map_err(|error| self.say(format!("LỖI {step}: {error}"))).ok()
    }

    /// The newest lines, oldest first.
    pub fn recent(&self) -> impl Iterator<Item = &str> {
        self.lines[self.lines.len().saturating_sub(SHOWN)..].iter().map(String::as_str)
    }

    /// A new file name in the trial's folder.
    pub fn file(&self, kind: &str) -> PathBuf {
        self.folder.join(format!("arrodes-{}.{kind}", now()))
    }
}
