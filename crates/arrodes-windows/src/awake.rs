//! Keeps the machine and its screen awake while something is recorded: nobody may touch the mouse for as long as a recording runs, and
//! a screen that goes dark ends up in the video.

use std::sync::mpsc;

use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};

/// Awake for as long as this lives.
pub struct Awake(#[allow(dead_code, reason = "it is only dropped")] mpsc::Sender<()>);

impl Awake {
    /// Windows keeps the wish with the thread that has it, so a thread of its own waits here until the recording is over.
    pub fn hold() -> Self {
        let (over, waits) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            // SAFETY: the calls only tell what this thread needs.
            let before = unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) };
            if before.0 == 0 {
                arrodes_core::log::note("the machine may go to sleep while it is recorded");
            }
            let _ = waits.recv();
            // SAFETY: as above.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        });
        Self(over)
    }
}
