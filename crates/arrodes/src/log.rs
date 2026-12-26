//! What the app did and how long it took, in a file beside the settings. It says nothing about what is on the screen.

use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

static LOG: OnceLock<(Instant, Mutex<std::fs::File>)> = OnceLock::new();

/// Starts a new file. Without it, notes go nowhere.
pub fn start(beside: &Path) {
    let folder = beside.parent().unwrap_or(beside);
    let file = std::fs::create_dir_all(folder).and_then(|()| std::fs::File::create(folder.join("log.txt")));
    if let Ok(file) = file {
        let _ = LOG.set((Instant::now(), Mutex::new(file)));
    }
}

/// Writes a line with the milliseconds since the start.
pub fn note(what: impl std::fmt::Display) {
    if let Some((start, file)) = LOG.get() {
        let _ =
            writeln!(file.lock().unwrap_or_else(PoisonError::into_inner), "{:>8} {what}", start.elapsed().as_millis());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_go_to_the_file_beside_the_settings() {
        let folder = std::env::temp_dir().join(format!("arrodes-log-{}", std::process::id()));
        start(&folder.join("settings.toml"));
        note("something");
        assert!(std::fs::read_to_string(folder.join("log.txt")).unwrap().contains("something"));
    }
}
