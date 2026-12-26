//! What the app did and how long it took, in a file beside the settings. It says nothing about what is on the screen.

use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

static LOG: OnceLock<(Instant, Mutex<std::fs::File>)> = OnceLock::new();

/// Starts a new file, and keeps the one of the last run: that is where a crash is told. Without it, notes go nowhere.
pub fn start(beside: &Path) {
    let folder = beside.parent().unwrap_or(beside);
    let _ = std::fs::rename(folder.join("log.txt"), folder.join("log-before.txt"));
    let file = std::fs::create_dir_all(folder).and_then(|()| std::fs::File::create(folder.join("log.txt")));
    if let Ok(file) = file {
        let _ = LOG.set((Instant::now(), Mutex::new(file)));
    }
    // without a console a crash would leave no word
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        note(format_args!("crash: {panic}"));
        before(panic);
    }));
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
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("log.txt"), "the last run").unwrap();
        start(&folder.join("settings.toml"));
        assert_eq!(std::fs::read_to_string(folder.join("log-before.txt")).unwrap(), "the last run");
        note("something");
        let _ = std::thread::spawn(|| panic!("a crash of the test")).join();
        let log = std::fs::read_to_string(folder.join("log.txt")).unwrap();
        assert!(log.contains("something") && log.contains("crash: ") && log.contains("a crash of the test"));
    }
}
