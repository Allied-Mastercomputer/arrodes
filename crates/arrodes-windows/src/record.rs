//! Records a part of one monitor. A frame goes through the layers, which draw clicks, keys and the webcam into it, and then
//! into a [`Sink`], which writes it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::library::UNFINISHED;
use arrodes_core::pace::Pace;
use arrodes_core::paint::flip_rows;
use arrodes_core::port::{
    Extras, Lettering, Letters, PortError, PortResult, RecordPlan, Recorder, Replay, Report, Take,
};
use arrodes_core::settings::KeysPlace;
use arrodes_core::typed::Typed;
use windows::core::Error;
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};

use crate::encoder::{Encoder, Pixels};
use crate::input::{Heard, Input};
use crate::replay::Rolling;
use crate::sound::{Sound, ASLEEP};
use crate::webcam::Webcam;

/// Marks that end up inside the video, the same in every theme: blue, green, red, alpha.
const CLICK_FILL: [u8; 4] = [40, 190, 245, 100];
const CLICK_LINE: [u8; 4] = [0, 163, 245, 230];
const KEYS_GROUND: [u8; 4] = [28, 25, 21, 230];
const KEYS_TEXT: [u8; 4] = [255; 4];
/// How long keys stay on the picture after the press.
const KEYS_STAY: Duration = Duration::from_millis(1500);
/// How long the mark of a click stays after the button is up.
const CLICK_STAYS: Duration = Duration::from_millis(350);
/// A still screen sends no pictures; after this long the last one is written again, so the video goes on with the sound.
const STILL: Duration = Duration::from_millis(500);
/// How long the last frame waits for room at the end.
const LAST_FRAME: Duration = Duration::from_secs(1);
/// Windows counts time in steps of 100 nanoseconds.
const TICKS_PER_SECOND: u64 = 10_000_000;

fn ticks(time: Duration) -> i64 {
    i64::try_from(time.as_nanos() / 100).unwrap_or(i64::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The problems of a recording, each kept once however often it comes back.
#[derive(Clone, Default)]
pub struct Problems(Arc<Mutex<Vec<String>>>);

impl Problems {
    pub fn note(&self, problem: impl Into<String>) {
        let (problem, mut all) = (problem.into(), lock(&self.0));
        if !all.contains(&problem) {
            all.push(problem);
        }
    }

    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.0))
    }
}

/// Where finished frames and sound go.
pub trait Sink: Send {
    /// A frame with its rows from bottom to top, `at` ticks after the first one.
    fn frame(&mut self, pixels: Pixels, at: i64) -> Result<(), Error>;
    /// Whether a frame would be taken now. The encoder may be busy with the ones before.
    fn has_room(&self) -> bool;
    fn sound(&mut self, bytes: &[u8]) -> Result<(), Error>;
    /// Ends the file and waits until it is complete.
    fn close(&mut self) -> Result<(), Error>;
}

/// The format of the video.
#[derive(Debug, Clone, Copy)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub video_bps: u32,
}

impl Format {
    pub fn encoder(self, path: &Path) -> Result<Encoder, Error> {
        Encoder::new(self, path)
    }
}

/// One file.
struct SingleFile(Option<Encoder>);

impl Sink for SingleFile {
    fn frame(&mut self, pixels: Pixels, at: i64) -> Result<(), Error> {
        self.0.as_mut().map_or(Ok(()), |encoder| encoder.frame(pixels, at))
    }

    fn has_room(&self) -> bool {
        self.0.as_ref().is_none_or(Encoder::has_room)
    }

    fn sound(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.0.as_mut().map_or(Ok(()), |encoder| encoder.sound(bytes))
    }

    fn close(&mut self) -> Result<(), Error> {
        self.0.take().map_or(Ok(()), Encoder::finish)
    }
}

/// Draws something into every frame.
trait Layer: Send {
    fn draw(&mut self, frame: &mut Bitmap, extras: Extras);
}

/// What the person did last, told by the hooks and read by the layers.
#[derive(Default)]
struct Hands {
    /// Counts what was heard.
    count: u64,
    keys: Option<(String, Instant)>,
    typed: Typed,
    click: Option<((i32, i32), Instant)>,
    held: bool,
}

impl Hands {
    /// What of it is on the picture now. When this changes, the picture is drawn again, also while the screen stands still.
    fn seen(&self) -> (u64, bool, bool) {
        let keys = self.keys.as_ref().is_some_and(|(_, at)| at.elapsed() < KEYS_STAY);
        let click = self.click.is_some_and(|(_, at)| self.held || at.elapsed() < CLICK_STAYS);
        (self.count, keys, click)
    }

    fn hear(&mut self, heard: Heard) {
        let now = Instant::now();
        self.count += 1;
        match heard {
            Heard::Keys { press, .. } => {
                self.typed.press(&press, now);
                self.keys = Some((self.typed.shown().to_owned(), now));
            }
            Heard::Down(place) => (self.click, self.held) = (Some((place, now)), true),
            Heard::Up => {
                self.held = false;
                self.click = self.click.map(|(place, _)| (place, now));
            }
        }
    }
}

struct Clicks {
    hands: Arc<Mutex<Hands>>,
    area: Area,
    scale: f32,
}

impl Layer for Clicks {
    fn draw(&mut self, frame: &mut Bitmap, extras: Extras) {
        let hands = lock(&self.hands);
        let shown = hands.click.filter(|(_, at)| extras.clicks && (hands.held || at.elapsed() < CLICK_STAYS));
        if let Some(((x, y), _)) = shown {
            let place = (x - self.area.left, y - self.area.top);
            frame.picture().ring(place, scaled(26, self.scale), CLICK_FILL, CLICK_LINE, scaled(3, self.scale));
        }
    }
}

struct Keys {
    hands: Arc<Mutex<Hands>>,
    letters: Arc<dyn Letters>,
    scale: f32,
    place: KeysPlace,
    /// The last text and its shape: the same keys are on many frames.
    drawn: Option<(String, Option<Lettering>)>,
}

impl Layer for Keys {
    fn draw(&mut self, frame: &mut Bitmap, extras: Extras) {
        let text = lock(&self.hands)
            .keys
            .as_ref()
            .filter(|(_, at)| extras.keys && at.elapsed() < KEYS_STAY)
            .map(|(text, _)| text.clone());
        if self.drawn.as_ref().map(|(text, _)| text) != text.as_ref() {
            self.drawn = text.map(|text| {
                let shape = self.letters.draw(&text, scaled(22, self.scale));
                (text, shape)
            });
        }
        let Some((_, Some(shape))) = &self.drawn else { return };
        let (Ok(width), Ok(height)) = (i32::try_from(shape.width), i32::try_from(shape.height)) else { return };
        let (pad_x, pad_y) = (scaled(18, self.scale), scaled(10, self.scale));
        let (space, margin) = (frame.width().cast_signed(), pad_x + scaled(24, self.scale));
        let left = match self.place {
            KeysPlace::Center => (space - width) / 2,
            KeysPlace::Left => margin,
            KeysPlace::Right => space - width - margin,
        };
        let top = frame.height().cast_signed() - height - pad_y - scaled(36, self.scale);
        let mut picture = frame.picture();
        picture.fill(left - pad_x, top - pad_y, width + 2 * pad_x, height + 2 * pad_y, KEYS_GROUND);
        picture.stamp(left, top, shape.width, &shape.cover, KEYS_TEXT);
    }
}

/// The webcam in the lower left corner.
struct Face {
    camera: Option<Webcam>,
    problems: Problems,
}

impl Layer for Face {
    fn draw(&mut self, frame: &mut Bitmap, extras: Extras) {
        if !extras.webcam {
            self.camera = None;
            return;
        }
        let problems = self.problems.clone();
        let camera = self.camera.get_or_insert_with(|| Webcam::open(move |problem| problems.note(problem)));
        if let Some(small) = camera.fitted(frame.width() / 5, frame.height() / 4) {
            let margin = frame.height().cast_signed() / 40;
            frame.put(&small, margin, frame.height().cast_signed() - small.height().cast_signed() - margin);
        }
    }
}

fn scaled(size: i32, scale: f32) -> i32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "a few hundred pixels at most")]
    let pixels = (size as f32 * scale).round() as i32;
    pixels
}

/// The memory this program holds, in bytes.
pub fn memory() -> u64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS_EX>()).unwrap_or_default();
    // SAFETY: the pointer and the size describe `counters`; the longer form of the structure is allowed here.
    let _ = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), size) };
    counters.PrivateUsage as u64
}

/// What became of the frames, for the log.
#[derive(Default)]
struct Counts {
    came: u64,
    written: u64,
    left_out: u64,
    told: Option<Duration>,
}

impl Counts {
    /// A line every five seconds.
    fn tell(&mut self, now: Duration) {
        if self.told.is_none_or(|told| now.saturating_sub(told) >= Duration::from_secs(5)) {
            self.told = Some(now);
            let (Self { came, written, left_out, .. }, held) = (&*self, memory() / (1024 * 1024));
            arrodes_core::log::note(format_args!(
                "recording {} s: {came} frames came, {written} written, {left_out} left out, {held} MB",
                now.as_secs()
            ));
        }
    }
}

/// Everything a frame passes through.
struct Pipeline {
    plan: RecordPlan,
    layers: Vec<Box<dyn Layer>>,
    sink: Box<dyn Sink>,
    extras: Extras,
    hands: Arc<Mutex<Hands>>,
    /// The last frame as it came from the screen, and what was drawn into it.
    screen: Option<Vec<u8>>,
    drawn: (u64, bool, bool),
    /// Whether `screen` is newer than what was written.
    fresh: bool,
    pace: Pace,
    counts: Counts,
    /// The last frame as it was written, when it was written, and its time in the video.
    last: Option<(Pixels, Instant, i64)>,
    begun: Option<Instant>,
    born: Instant,
    /// When the pause began, and how long earlier pauses were.
    paused: Option<Instant>,
    skipped: Duration,
    /// When the sound came last. It comes all the time, also as silence.
    beat: Instant,
}

impl Pipeline {
    /// Now, as a time in the video. It starts at the first frame and stands still during a pause.
    fn now(&mut self) -> i64 {
        let begun = *self.begun.get_or_insert_with(Instant::now);
        ticks(begun.elapsed().saturating_sub(self.skipped))
    }

    fn frame(&mut self, pixels: Vec<u8>) -> Result<(), Error> {
        // also in a pause: what the screen shows then is what the video goes on with
        self.counts.came += 1;
        (self.screen, self.fresh) = (Some(pixels), true);
        self.draw_when_due()
    }

    /// Writes the newest frame when its time has come and there is something new on it.
    fn draw_when_due(&mut self) -> Result<(), Error> {
        let (now, seen) = (self.born.elapsed(), lock(&self.hands).seen());
        if self.paused.is_some() || !(self.fresh || seen != self.drawn) || !self.pace.is_due(now) {
            return Ok(());
        }
        if !self.sink.has_room() {
            // the frame stays the newest one and is written when the encoder has room again
            self.counts.left_out += 1;
            self.pace.written(now);
            return Ok(());
        }
        let area = self.plan.area;
        let Some(mut frame) = self.screen.clone().and_then(|pixels| Bitmap::new(area.width, area.height, pixels))
        else {
            return Ok(());
        };
        for layer in &mut self.layers {
            layer.draw(&mut frame, self.extras);
        }
        let mut pixels = frame.into_bgra();
        flip_rows(&mut pixels, area.width);
        (self.fresh, self.drawn) = (false, seen);
        self.pace.written(now);
        self.write(Arc::new(pixels))
    }

    fn write(&mut self, pixels: Pixels) -> Result<(), Error> {
        // two frames never share a time: the encoder refuses that
        let at = self.last.as_ref().map_or(0, |(_, _, last)| last + 1).max(self.now());
        self.sink.frame(pixels.clone(), at)?;
        self.counts.written += 1;
        self.last = Some((pixels, Instant::now(), at));
        Ok(())
    }

    fn sound(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let gap = std::mem::replace(&mut self.beat, Instant::now()).elapsed();
        if gap > ASLEEP && self.paused.is_none() {
            arrodes_core::log::note(format_args!(
                "the machine was away for {} s; the recording leaves it out",
                gap.as_secs()
            ));
            self.skipped += gap;
        }
        // sound before the first picture would shift everything after it
        if self.paused.is_some() || self.last.is_none() {
            return Ok(());
        }
        self.sink.sound(bytes)?;
        self.counts.tell(self.born.elapsed());
        self.draw_when_due()?;
        self.hold(STILL)
    }

    /// Writes the last frame again when it is older than `age`.
    fn hold(&mut self, age: Duration) -> Result<(), Error> {
        match self.last.take() {
            Some((pixels, seen, _)) if seen.elapsed() >= age && self.sink.has_room() => self.write(pixels),
            last => {
                self.last = last;
                Ok(())
            }
        }
    }

    fn pause(&mut self, paused: bool) {
        match (paused, self.paused) {
            (true, None) => self.paused = Some(Instant::now()),
            (false, Some(since)) => {
                self.skipped += since.elapsed();
                self.paused = None;
            }
            _ => {}
        }
    }

    fn close(&mut self) -> Result<(), Error> {
        if self.paused.is_none() {
            // the last frame gives the video its length, so it is worth a moment
            let until = Instant::now() + LAST_FRAME;
            while !self.sink.has_room() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.hold(Duration::ZERO)?;
        }
        self.sink.close()
    }
}

type Shared = Arc<Mutex<Pipeline>>;
type Failure = Box<dyn std::error::Error + Send + Sync>;

/// Receives the frames of Windows and hands them to the pipeline.
struct Handler {
    pipeline: Shared,
    area: Area,
    screen: Area,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Shared;
    type Error = Failure;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let pipeline = context.flags;
        let (area, screen) = {
            let plan = &lock(&pipeline).plan;
            (plan.area, plan.monitor.area)
        };
        Ok(Self { pipeline, area, screen })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame<'_>, _: InternalCaptureControl) -> Result<(), Self::Error> {
        let (left, top) = (self.area.left.abs_diff(self.screen.left), self.area.top.abs_diff(self.screen.top));
        let part = frame.buffer_crop(left, top, left + self.area.width, top + self.area.height)?;
        let mut spare = Vec::new();
        let pixels = part.as_nopadding_buffer(&mut spare).to_vec();
        lock(&self.pipeline).frame(pixels)?;
        Ok(())
    }
}

/// A running capture: the frames, the sound and the hooks. Both a recording and a replay are one of these.
pub struct Capture {
    control: CaptureControl<Handler, Failure>,
    pipeline: Shared,
    sound: Option<Sound>,
    input: Option<Input>,
    problems: Problems,
}

impl Capture {
    fn start(
        mut plan: RecordPlan,
        letters: Arc<dyn Letters>,
        sink: impl FnOnce(&RecordPlan, Format) -> Result<Box<dyn Sink>, Error>,
    ) -> PortResult<Self> {
        plan.area = plan.area.within(plan.monitor.area).ok_or(PortError::EmptyArea)?.even();
        if plan.area.width == 0 || plan.area.height == 0 {
            return Err(PortError::EmptyArea);
        }
        let problems = Problems::default();
        let hands = Arc::new(Mutex::new(Hands::default()));
        let (heard, heard_hands) = (hands.clone(), hands.clone());
        let input = Input::listen(move |event| lock(&heard).hear(event))?;
        let (area, scale) = (plan.area, plan.monitor.scale);
        let layers: Vec<Box<dyn Layer>> = vec![
            Box::new(Face { camera: None, problems: problems.clone() }),
            Box::new(Clicks { hands: hands.clone(), area, scale }),
            Box::new(Keys { hands, letters, scale, place: plan.keys_place, drawn: None }),
        ];
        let format = Format { width: area.width, height: area.height, fps: plan.fps, video_bps: plan.video_bps };
        let sink = sink(&plan, format).map_err(|e| PortError::failed("video file", e))?;
        let (extras, monitor, fps) = (plan.extras, plan.monitor, plan.fps);
        let pipeline: Shared = Arc::new(Mutex::new(Pipeline {
            plan,
            layers,
            sink,
            extras,
            hands: heard_hands,
            screen: None,
            drawn: (0, false, false),
            fresh: false,
            pace: Pace::new(fps),
            counts: Counts::default(),
            last: None,
            begun: None,
            born: Instant::now(),
            paused: None,
            skipped: Duration::ZERO,
            beat: Instant::now(),
        }));
        arrodes_core::log::note(format_args!("begin {} x {}, {fps} fps, {extras:?}", area.width, area.height));
        let settings = Settings::new(
            windows_capture::monitor::Monitor::from_raw_hmonitor(monitor.id as *mut _),
            CursorCaptureSettings::WithCursor,
            border(),
            SecondaryWindowSettings::Default,
            pace(fps),
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            pipeline.clone(),
        );
        let control = Handler::start_free_threaded(settings).map_err(|e| PortError::failed("screen capture", e))?;
        let (mixed, lost, failed) = (pipeline.clone(), problems.clone(), problems.clone());
        let sound = Sound::start(
            extras.microphone,
            extras.system_sound,
            move |bytes| {
                if let Err(error) = lock(&mixed).sound(bytes) {
                    lost.note(format!("sound was lost: {error}"));
                }
            },
            move |problem| failed.note(problem),
        );
        Ok(Self { control, pipeline, sound: Some(sound), input: Some(input), problems })
    }

    fn stop(mut self) -> PortResult<(Duration, Vec<String>)> {
        drop(self.sound.take());
        drop(self.input.take());
        if let Err(error) = self.control.stop() {
            self.problems.note(error.to_string());
        }
        let mut pipeline = lock(&self.pipeline);
        pipeline.counts.told = None;
        let age = pipeline.born.elapsed();
        pipeline.counts.tell(age);
        let empty = pipeline.last.is_none();
        let closed = pipeline.close();
        if empty {
            // a window that is protected, or a graphics driver that gives nothing; an empty file would only look broken
            return Err(PortError::failed("screen capture", "Windows sent no picture"));
        }
        closed.map_err(|e| PortError::failed("video file", e))?;
        let ticks = pipeline.last.as_ref().map_or(0, |(_, _, at)| at.unsigned_abs());
        Ok((Duration::from_nanos(ticks * (1_000_000_000 / TICKS_PER_SECOND)), self.problems.take()))
    }
}

/// Without the yellow border, where Windows allows that.
fn border() -> DrawBorderSettings {
    if GraphicsCaptureApi::is_border_settings_supported().unwrap_or(false) {
        DrawBorderSettings::WithoutBorder
    } else {
        DrawBorderSettings::Default
    }
}

fn pace(fps: u32) -> MinimumUpdateIntervalSettings {
    if GraphicsCaptureApi::is_minimum_update_interval_supported().unwrap_or(false) {
        MinimumUpdateIntervalSettings::Custom(Duration::from_secs(1) / fps.max(1))
    } else {
        MinimumUpdateIntervalSettings::Default
    }
}

/// Records with the capture and the encoder of Windows.
pub struct WindowsRecorder {
    letters: Arc<dyn Letters>,
}

impl WindowsRecorder {
    pub fn new(letters: Arc<dyn Letters>) -> Self {
        crate::replay::forget_old();
        Self { letters }
    }
}

impl Recorder for WindowsRecorder {
    fn start(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        if let Some(folder) = plan.path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| PortError::failed("folder", e))?;
        }
        let path = plan.path.clone();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let writing = path.with_file_name(format!("{UNFINISHED}{name}"));
        let at = writing.clone();
        let started = Capture::start(plan, self.letters.clone(), move |_, format| {
            Ok(Box::new(SingleFile(Some(format.encoder(&at)?))))
        });
        match started {
            Ok(capture) => Ok(Box::new(WindowsTake { capture, writing, path })),
            Err(error) => {
                let _ = std::fs::remove_file(&writing);
                Err(error)
            }
        }
    }

    fn microphone_problem(&self) -> Option<String> {
        crate::sound::microphone_problem()
    }

    fn keep(&self, plan: RecordPlan, keep: Duration) -> PortResult<Box<dyn Replay>> {
        let rolling = Rolling::new(keep).map_err(|e| PortError::failed("folder", e))?;
        let parts = rolling.parts();
        let capture =
            Capture::start(plan, self.letters.clone(), move |_, format| Ok(Box::new(rolling.with_format(format))))?;
        Ok(Box::new(WindowsReplay { capture: Some(capture), parts }))
    }
}

struct WindowsTake {
    capture: Capture,
    /// The file until it is whole, and its name from then on.
    writing: PathBuf,
    path: PathBuf,
}

impl Take for WindowsTake {
    fn pause(&mut self, paused: bool) {
        lock(&self.capture.pipeline).pause(paused);
    }

    fn switch(&mut self, extras: Extras) {
        lock(&self.capture.pipeline).extras = extras;
        if let Some(sound) = &self.capture.sound {
            sound.switch(extras.microphone, extras.system_sound);
        }
    }

    fn has_ended(&self) -> bool {
        self.capture.control.is_finished()
    }

    fn finish(self: Box<Self>) -> PortResult<Report> {
        let (length, problems) = match self.capture.stop() {
            Ok(ended) => ended,
            Err(error) => {
                let _ = std::fs::remove_file(&self.writing);
                return Err(error);
            }
        };
        std::fs::rename(&self.writing, &self.path).map_err(|e| PortError::failed("video file", e))?;
        Ok(Report { path: self.path, length, problems })
    }
}

struct WindowsReplay {
    /// `None` only while it is being dropped.
    capture: Option<Capture>,
    parts: crate::replay::Parts,
}

impl Replay for WindowsReplay {
    fn save(&mut self, length: Duration, to: &Path) -> PortResult<Report> {
        if let Some(capture) = &self.capture {
            // closing the part that is being written makes its last seconds readable; the next frame opens a new one
            lock(&capture.pipeline).sink.close().map_err(|e| PortError::failed("replay", e))?;
        }
        let length = self.parts.join(length, to)?;
        let problems = self.capture.as_ref().map_or_else(Vec::new, |c| c.problems.take());
        Ok(Report { path: to.to_owned(), length, problems })
    }
}

impl Drop for WindowsReplay {
    fn drop(&mut self) {
        if let Some(capture) = self.capture.take() {
            let _ = capture.stop();
        }
    }
}
