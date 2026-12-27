//! Remembers when the encoder of the graphics card has taken the whole program down.
//!
//! A fault in a graphics driver ends the program without a word, and it would do so again at every recording. So a note lies on
//! the disk while that encoder works. One that is still there at the next start tells of such an end.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

/// After so many ends in a row that encoder is left alone. A single one may have been the task manager.
const TOO_MANY: u32 = 2;

/// Encoders of the graphics card that work now.
static AT_WORK: Mutex<u32> = Mutex::new(0);

fn note() -> PathBuf {
    std::env::temp_dir().join("arrodes-encoder-at-work")
}

/// How often it has ended the program before this start.
fn ends() -> u32 {
    static ENDS: OnceLock<u32> = OnceLock::new();
    *ENDS.get_or_init(|| std::fs::read_to_string(note()).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0))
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
