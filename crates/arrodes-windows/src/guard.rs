//! Remembers when the encoder of the graphics card has taken the whole program down.
//!
//! A fault in a graphics driver ends the program without a word, and it would do so again at every recording. So a note lies on
//! the disk while that encoder works. One that is still there at the next start tells of such an end.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

/// After so many ends in a row that encoder is left alone. A single one may have been the task manager.
const TOO_MANY: u32 = 2;

/// After this time it is tried once more: the driver may be a newer one, and it may have been power cuts after all.
const FORGIVEN: Duration = Duration::from_hours(30 * 24);

/// Encoders of the graphics card that work now.
static AT_WORK: Mutex<u32> = Mutex::new(0);

fn note() -> PathBuf {
    std::env::temp_dir().join("arrodes-encoder-at-work")
}

/// How often it has ended the program before this start.
fn ends() -> u32 {
    static ENDS: OnceLock<u32> = OnceLock::new();
    *ENDS.get_or_init(|| {
        let ends = std::fs::read_to_string(note()).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0);
        let age = std::fs::metadata(note()).and_then(|about| about.modified()).ok().and_then(|at| at.elapsed().ok());
        still_counted(ends, age.unwrap_or_default())
    })
}

/// What is left of so many ends after this time: one chance, and not a clean sheet.
fn still_counted(ends: u32, age: Duration) -> u32 {
    if age >= FORGIVEN {
        ends.min(TOO_MANY - 1)
    } else {
        ends
    }
}

/// Whether the encoder of the graphics card has shown that it cannot be trusted on this machine.
pub fn is_dangerous() -> bool {
    ends() >= TOO_MANY
}

/// Lives as long as an encoder of the graphics card.
pub struct Guard(());

impl Guard {
    pub fn new() -> Self {
        let ends = ends();
        let mut at_work = AT_WORK.lock().unwrap_or_else(PoisonError::into_inner);
        if *at_work == 0 {
            // without the note nothing is remembered, and that is all
            let _ = std::fs::write(note(), (ends + 1).to_string());
        }
        *at_work += 1;
        Self(())
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut at_work = AT_WORK.lock().unwrap_or_else(PoisonError::into_inner);
        *at_work = at_work.saturating_sub(1);
        if *at_work == 0 {
            let _ = std::fs::remove_file(note());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_encoder_that_failed_gets_one_more_chance_after_a_month() {
        let day = Duration::from_hours(24);
        assert_eq!(still_counted(5, day), 5);
        assert_eq!(still_counted(5, day * 31), TOO_MANY - 1);
        assert_eq!(still_counted(0, day * 31), 0);
    }
}
