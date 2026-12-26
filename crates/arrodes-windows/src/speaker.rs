//! Plays the short sounds of the app.

use std::collections::HashMap;
use std::sync::OnceLock;

use arrodes_core::cue::Cue;
use arrodes_core::port::Speaker;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

/// The speakers of the person, with their volume.
pub struct SystemSpeaker;

/// The sounds are made once and stay: Windows reads them while they play.
fn sounds() -> &'static HashMap<Cue, Vec<u8>> {
    static SOUNDS: OnceLock<HashMap<Cue, Vec<u8>>> = OnceLock::new();
    SOUNDS.get_or_init(|| Cue::ALL.into_iter().map(|cue| (cue, cue.wav())).collect())
}

impl Speaker for SystemSpeaker {
    fn play(&self, cue: Cue, wait: bool) {
        let Some(sound) = sounds().get(&cue) else { return };
        let how = SND_MEMORY | SND_NODEFAULT | if wait { SND_SYNC } else { SND_ASYNC };
        // SAFETY: with SND_MEMORY the pointer is read as the bytes of a WAV file, which live as long as the program.
        let _ = unsafe { PlaySoundW(PCWSTR(sound.as_ptr().cast()), None, how) };
    }
}
