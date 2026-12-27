//! Plays the sound of an edited recording from a moment on, the way it will be in the video, while its pictures are shown.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use arrodes_core::project::Project;
use gstreamer as gst;

use crate::edited::{sound_buffer, sound_caps, Mix};
use crate::media::{Fault, Line};

/// One piece that is handed to the speaker, in moments: a tenth of a second.
const PIECE: usize = 4800;

/// The sound that plays; it ends when this is dropped.
pub struct Playing(Arc<AtomicBool>);

impl Drop for Playing {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// `from` is a time of the video, in milliseconds. A machine without a speaker plays nothing, and the pictures go on.
pub fn play(folder: &Path, project: &Project, from: u64) -> Playing {
    let stop = Arc::new(AtomicBool::new(false));
    let (folder, project, stopped): (PathBuf, Project, _) = (folder.to_owned(), project.clone(), stop.clone());
    std::thread::spawn(move || {
        if let Err(error) = run(&folder, &project, from, &stopped) {
            arrodes_core::log::note(format_args!("the sound of the editor: {error}"));
        }
    });
    Playing(stop)
}

fn run(folder: &Path, project: &Project, from: u64, stop: &AtomicBool) -> Result<(), Fault> {
    let mut mix = Mix::open(folder, project);
    if mix.is_silent() {
        return Ok(());
    }
    mix.begin_at(from)?;
    // only a fifth of a second lies ahead, so that it stops at once
    let line =
        Line::new("appsrc name=sound format=time max-bytes=38400 ! audioconvert ! audioresample ! autoaudiosink")?;
    let sound = line.source("sound")?;
    sound.set_caps(Some(&sound_caps()));
    line.state(gst::State::Playing)?;
    let mut sent = 0;
    while !stop.load(Ordering::Relaxed) && !mix.is_over() {
        if let Some(fault) = line.fault() {
            return Err(fault);
        }
        if sound.current_level_bytes() >= sound.max_bytes() {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        sound.push_buffer(sound_buffer(mix.take(PIECE)?, sent)).map_err(Fault::of)?;
        sent += PIECE;
    }
    if !stop.load(Ordering::Relaxed) {
        let _ = sound.end_of_stream();
        line.wait_for_end(Duration::from_secs(2))?;
    }
    Ok(())
}
