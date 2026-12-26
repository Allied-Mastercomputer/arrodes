//! Records a part of one monitor into an MP4 file, with sound, keys and clicks.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use arrodes_core::area::Area;
use arrodes_core::paint::{flip_rows, Picture};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::{
    AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder, VideoSettingsSubType,
};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};

use crate::input::{self, Input};
use crate::label::{self, Label};
use crate::monitor::Monitor;
use crate::sound::{Sound, CHANNELS, RATE};
use crate::Error;

/// Marks that end up inside the video: the same in every theme.
const CLICK_FILL: [u8; 4] = [40, 190, 245, 100];
const CLICK_LINE: [u8; 4] = [0, 163, 245, 230];
const KEYS_GROUND: [u8; 4] = [28, 25, 21, 230];
const KEYS_TEXT: [u8; 4] = [255, 255, 255, 255];

/// What to record and what to add to it.
#[derive(Debug, Clone)]
pub struct Plan {
    pub monitor: Monitor,
    /// In desktop pixels; it is cut to the monitor.
    pub area: Area,
    pub path: PathBuf,
    pub fps: u32,
    pub video_bps: u32,
    pub microphone: bool,
    pub system_sound: bool,
    pub keys: bool,
    pub clicks: bool,
}

/// What a finished recording was like.
#[derive(Debug, Clone)]
pub struct Report {
    pub path: PathBuf,
    pub length: Duration,
    pub frames: u64,
    /// Sources that failed while the recording went on.
    pub problems: Vec<String>,
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

struct Recorder {
    plan: Plan,
    encoder: Option<VideoEncoder>,
    picture: Vec<u8>,
    keys: Option<(String, Option<Label>)>,
    frames: u64,
    last: Option<(i64, Instant)>,
}

impl GraphicsCaptureApiHandler for Recorder {
    type Flags = Plan;
    type Error = Failure;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let plan = context.flags;
        let video = VideoSettingsBuilder::new(plan.area.width, plan.area.height)
            .sub_type(VideoSettingsSubType::H264)
            .bitrate(plan.video_bps)
            .frame_rate(plan.fps);
        let sound = AudioSettingsBuilder::new()
            .sample_rate(RATE)
            .channel_count(CHANNELS)
            .bit_per_sample(16)
            .bitrate(96_000)
            .disabled(!(plan.microphone || plan.system_sound));
        let encoder = VideoEncoder::new(video, sound, ContainerSettingsBuilder::new(), &plan.path)?;
        Ok(Self { plan, encoder: Some(encoder), picture: Vec::new(), keys: None, frames: 0, last: None })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame<'_>, _: InternalCaptureControl) -> Result<(), Self::Error> {
        let at = frame.timestamp()?.Duration;
        let (area, screen) = (self.plan.area, self.plan.monitor.area);
        let (left, top) = (area.left.abs_diff(screen.left), area.top.abs_diff(screen.top));
        let part = frame.buffer_crop(left, top, left + area.width, top + area.height)?;
        let mut spare = Vec::new();
        self.picture.clear();
        self.picture.extend_from_slice(part.as_nopadding_buffer(&mut spare));
        self.add_marks();
        flip_rows(&mut self.picture, area.width);
        if let Some(encoder) = self.encoder.as_mut() {
            encoder.send_frame_buffer(&self.picture, at)?;
            self.frames += 1;
            self.last = Some((at, Instant::now()));
        }
        Ok(())
    }
}

impl Recorder {
    fn add_marks(&mut self) {
        let area = self.plan.area;
        let scale = |size: f32| {
            #[allow(clippy::cast_possible_truncation, reason = "a few hundred pixels at most")]
            let pixels = (size * self.plan.monitor.scale) as i32;
            pixels
        };
        let Some(mut picture) = Picture::new(&mut self.picture, area.width, area.height) else { return };
        if self.plan.clicks {
            if let Some((x, y)) = input::click() {
                picture.ring((x - area.left, y - area.top), scale(26.0), CLICK_FILL, CLICK_LINE, scale(3.0));
            }
        }
        let keys = self.plan.keys.then(input::keys).flatten();
        if self.keys.as_ref().map(|(text, _)| text) != keys.as_ref() {
            self.keys = keys.map(|text| {
                let label = label::draw(&text, scale(22.0));
                (text, label)
            });
        }
        if let Some((_, Some(label))) = &self.keys {
            let (Ok(width), Ok(height)) = (i32::try_from(label.width), i32::try_from(label.height)) else { return };
            let (pad_x, pad_y) = (scale(18.0), scale(10.0));
            let left = (area.width.cast_signed() - width) / 2;
            let top = area.height.cast_signed() - height - pad_y - scale(36.0);
            picture.fill(left - pad_x, top - pad_y, width + 2 * pad_x, height + 2 * pad_y, KEYS_GROUND);
            picture.stamp(left, top, label.width, &label.cover, KEYS_TEXT);
        }
    }

    /// Shows the last picture until now: a still screen sends no new one, and the video must not end before the sound.
    fn hold_last(&mut self) -> Result<(), Error> {
        if let (Some((at, seen)), Some(encoder)) = (self.last, self.encoder.as_mut()) {
            let waited = i64::try_from(seen.elapsed().as_nanos() / 100).unwrap_or_default();
            encoder.send_frame_buffer(&self.picture, at + waited)?;
        }
        Ok(())
    }
}

/// A recording that is running.
pub struct Recording {
    control: CaptureControl<Recorder, Failure>,
    sound: Option<Sound>,
    input: Option<Input>,
    path: PathBuf,
    begun: Instant,
    problems: Arc<Mutex<Vec<String>>>,
}

impl Recording {
    pub fn start(mut plan: Plan) -> Result<Self, Error> {
        plan.area = plan.area.within(plan.monitor.area).ok_or(Error::EmptyArea)?.even();
        if plan.area.width == 0 || plan.area.height == 0 {
            return Err(Error::EmptyArea);
        }
        let problems = Arc::new(Mutex::new(Vec::new()));
        let input = if plan.keys || plan.clicks { Some(Input::listen()?) } else { None };
        let border = if GraphicsCaptureApi::is_border_settings_supported().unwrap_or(false) {
            DrawBorderSettings::WithoutBorder
        } else {
            DrawBorderSettings::Default
        };
        let pace = if GraphicsCaptureApi::is_minimum_update_interval_supported().unwrap_or(false) {
            MinimumUpdateIntervalSettings::Custom(Duration::from_secs(1) / plan.fps.max(1))
        } else {
            MinimumUpdateIntervalSettings::Default
        };
        let monitor = windows_capture::monitor::Monitor::from_raw_hmonitor(plan.monitor.handle as *mut _);
        let (path, microphone, system_sound) = (plan.path.clone(), plan.microphone, plan.system_sound);
        let settings = Settings::new(
            monitor,
            CursorCaptureSettings::WithCursor,
            border,
            SecondaryWindowSettings::Default,
            pace,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            plan,
        );
        let control = Recorder::start_free_threaded(settings).map_err(|e| Error::Capture(e.to_string()))?;
        let sound = (microphone || system_sound).then(|| {
            let recorder = control.callback();
            let (lost, failed) = (problems.clone(), problems.clone());
            let out = move |bytes: &[u8]| {
                if let Some(encoder) = recorder.lock().encoder.as_mut() {
                    if let Err(error) = encoder.send_audio_buffer(bytes, 0) {
                        note(&lost, format!("sound was lost: {error}"));
                    }
                }
            };
            Sound::start(microphone, system_sound, out, move |problem| note(&failed, problem))
        });
        Ok(Self { control, sound, input, path, begun: Instant::now(), problems })
    }

    #[must_use]
    pub fn length(&self) -> Duration {
        self.begun.elapsed()
    }

    /// Whether the recording ended by itself, for example because its monitor was unplugged.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.control.is_finished()
    }

    /// Ends the recording and closes the file, also when the capture has failed on the way.
    pub fn stop(self) -> Result<Report, Error> {
        let length = self.begun.elapsed();
        if let Some(sound) = self.sound {
            sound.stop();
        }
        drop(self.input);
        let recorder = self.control.callback();
        if let Err(error) = self.control.stop() {
            note(&self.problems, error.to_string());
        }
        let mut recorder = recorder.lock();
        recorder.hold_last()?;
        if let Some(encoder) = recorder.encoder.take() {
            encoder.finish()?;
        }
        let problems = std::mem::take(&mut *self.problems.lock().unwrap_or_else(PoisonError::into_inner));
        Ok(Report { path: self.path, length, frames: recorder.frames, problems })
    }
}

/// Keeps a problem once, however often it comes back.
fn note(problems: &Mutex<Vec<String>>, problem: String) {
    let mut problems = problems.lock().unwrap_or_else(PoisonError::into_inner);
    if !problems.contains(&problem) {
        problems.push(problem);
    }
}
