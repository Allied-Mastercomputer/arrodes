//! The short sounds of the app.

use std::time::Duration;

use arrodes_core::cue::Cue;
use arrodes_core::port::Speaker;
use gstreamer as gst;
use gstreamer::prelude::*;

use crate::media::{Fault, Line};

pub struct SystemSpeaker;

fn play(cue: Cue) -> Result<(), Fault> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
    let file = folder.join(format!("arrodes-{cue:?}.wav"));
    if !file.exists() {
        std::fs::write(&file, cue.wav()).map_err(Fault::of)?;
    }
    let uri = gst::glib::filename_to_uri(&file, None).map_err(Fault::of)?;
    let line = Line::new("playbin name=play")?;
    // a playbin alone is its own pipeline
    line.0.set_property("uri", uri.as_str());
    line.state(gst::State::Playing)?;
    line.wait_for_end(Duration::from_secs(5))
}

impl Speaker for SystemSpeaker {
    fn play(&self, cue: Cue, wait: bool) {
        let sound = std::thread::spawn(move || {
            if let Err(fault) = play(cue) {
                arrodes_core::log::note(format_args!("a sound cannot be played: {fault}"));
            }
        });
        if wait {
            let _ = sound.join();
        }
    }
}
