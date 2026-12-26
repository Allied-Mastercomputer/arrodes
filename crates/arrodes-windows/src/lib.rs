//! The Windows backend: one adapter for each port of the core. Empty on other systems.
#![cfg(windows)]
#![allow(unsafe_code, reason = "the Windows API is unsafe to call; each block says why it is sound")]

mod clip;
mod files;
mod films;
mod input;
mod letters;
mod record;
mod replay;
mod screen;
mod sound;
mod watch;
mod webcam;

pub mod window;

use std::sync::Arc;

use arrodes_core::capability::{Capabilities, Support};
use arrodes_core::port::System;

/// Everything Windows provides.
#[must_use]
pub fn system() -> System {
    let letters = Arc::new(letters::GdiLetters);
    System {
        capabilities: Capabilities {
            window_capture: Support::Ready,
            system_audio: Support::Ready,
            global_hotkeys: Support::Ready,
            input_overlay: Support::Ready,
        },
        screen: Arc::new(screen::Desktop),
        clipboard: Arc::new(clip::SystemClipboard),
        recorder: Arc::new(record::WindowsRecorder::new(letters.clone())),
        letters,
        films: Arc::new(films::MediaFoundation),
        watcher: Arc::new(watch::HookWatcher),
        files: Arc::new(files::Explorer),
    }
}
