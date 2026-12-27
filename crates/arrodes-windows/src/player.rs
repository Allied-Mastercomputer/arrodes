//! Plays the sound of an edited recording from a moment on, the way it will be in the video, while its pictures are shown.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use arrodes_core::project::Project;
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat};

use crate::edited::Mix;
use crate::sound::{CHANNELS, RATE};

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

fn run(folder: &Path, project: &Project, from: u64, stop: &AtomicBool) -> Result<(), WasapiError> {
    let _ = wasapi::initialize_mta();
    let mut mix = Mix::open(folder, project);
    mix.begin_at(from)?;
    let mut client = DeviceEnumerator::new()?.get_default_device(Direction::Render)?.get_iaudioclient()?;
    let (period, _) = client.get_device_period()?;
    let format = WaveFormat::new(16, 16, SampleType::Int, RATE as usize, CHANNELS as usize, None);
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: period };
    client.initialize_client(&format, Direction::Render, mode, None)?;
    let (event, speaker) = (client.set_get_eventhandle()?, client.get_audiorenderclient()?);
    // full before it starts, so it does not begin with a crack
    speaker.write_to_device(&mix.take(client.get_available_space_in_frames()? as usize)?, None)?;
    client.start_stream()?;
    while !stop.load(Ordering::Relaxed) && !mix.is_over() {
        if event.wait_for_event(200).is_ok() {
            let room = client.get_available_space_in_frames()? as usize;
            if room > 0 {
                speaker.write_to_device(&mix.take(room)?, None)?;
            }
        }
    }
    client.stop_stream()
}
