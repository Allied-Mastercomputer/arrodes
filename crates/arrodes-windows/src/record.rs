//! Records a part of one monitor. A frame goes through the layers, which draw clicks, keys and the webcam into it, and then
//! into a [`Sink`], which writes it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use arrodes_common::Folders;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::health::Health;
use arrodes_core::library::UNFINISHED;
use arrodes_core::pace::Pace;
use arrodes_core::paint::flip_rows;
use arrodes_core::port::{
    Extras, Host, Lettering, Letters, PortError, PortResult, RecordPlan, Recorder, Replay, Report, Take,
};
use arrodes_core::repository::LibraryRepository;
use arrodes_core::settings::KeysPlace;
use arrodes_core::typed::Typed;
use windows::core::Error;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_ALLCHILDREN, RDW_FRAME, RDW_INVALIDATE};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, IsIconic, IsWindow, WindowFromPoint, GA_ROOTOWNER,
};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, GraphicsCaptureItemType,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

use crate::encoder::{Encoder, Pixels, VideoWriter};
use crate::hide::Hidden;
use crate::input::{Heard, Input};
use crate::media::{self, Layout};
use crate::replay::Rolling;
use crate::screen::{frame_of, process_of};
use crate::sound::{Sound, ASLEEP};
use crate::transcoder::Transcoder;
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
/// A still screen sends no pictures. After so many beats without one, the last is written again at every beat: the video keeps
/// its rate and goes on with the sound. A picture that is only a little late still finds its place free.
const STILL: u32 = 3;
/// How often it is looked for the first picture, and how many times: five seconds together.
const LOOK: Duration = Duration::from_millis(20);
const FIRST_LOOKS: u32 = 250;
/// How often it is looked whether Windows has ended the capture.
const WATCH: Duration = Duration::from_millis(100);
/// The rest before a capture is begun again: a graphics driver that was reset needs it.
const REST: Duration = Duration::from_secs(1);
/// A capture that Windows ended is begun again so many times.
const TRIES: u32 = 3;
/// After running so long, a capture that ends has all its tries again.
const STEADY: Duration = Duration::from_secs(60);
/// How often the disk is looked at.
const DISK: Duration = Duration::from_secs(2);
/// How often it is looked at whether the recorded app can be seen.
const SIGHT: Duration = Duration::from_millis(250);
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
    /// The first way to write a video that this machine does not refuse. None of the others needs the graphics card.
    pub fn encoder(self, path: &Path, layout: Layout) -> Result<Box<dyn VideoWriter>, Error> {
        for hardware in [true, false] {
            match Encoder::new(self, path, layout, hardware) {
                Ok(encoder) => return Ok(Box::new(encoder)),
                Err(error) => arrodes_core::log::note(format_args!(
                    "the encoder cannot be used, with the graphics card allowed {hardware}: {error}"
                )),
            }
        }
        Ok(Box::new(Transcoder::new(self, path, false)?))
    }
}

/// One file. When its encoder gives up on the way, as after a reset of the driver of the graphics card, the other one goes on in a
/// second file.
struct SingleFile {
    encoder: Option<Box<dyn VideoWriter>>,
    format: Format,
    path: PathBuf,
    /// The file it went on in.
    second: Option<PathBuf>,
}

/// The name of the file in which a recording goes on.
fn second_of(path: &Path) -> PathBuf {
    path.with_extension("2.mp4")
}

impl SingleFile {
    fn new(format: Format, path: PathBuf) -> Result<Self, Error> {
        let encoder = format.encoder(&path, Layout::Fragments)?;
        Ok(Self { encoder: Some(encoder), format, path, second: None })
    }

    /// Once: an encoder that fails again has another reason, such as the disk.
    fn go_on(&mut self, fault: Error) -> Result<(), Error> {
        if self.second.is_some() {
            return Err(fault);
        }
        arrodes_core::log::note(format_args!("the encoder gave up, another one goes on: {fault}"));
        let second = second_of(&self.path);
        self.encoder = Some(Box::new(Transcoder::new(self.format, &second, false)?));
        self.second = Some(second);
        Ok(())
    }
}

impl Sink for SingleFile {
    fn frame(&mut self, pixels: Pixels, at: i64) -> Result<(), Error> {
        let Some(encoder) = self.encoder.as_mut() else { return Ok(()) };
        let Err(fault) = encoder.frame(pixels.clone(), at) else { return Ok(()) };
        self.go_on(fault)?;
        self.encoder.as_mut().map_or(Ok(()), |encoder| encoder.frame(pixels, at))
    }

    fn has_room(&self) -> bool {
        self.encoder.as_ref().is_none_or(|encoder| encoder.has_room())
    }

    fn sound(&mut self, bytes: &[u8]) -> Result<(), Error> {
        // a picture notices the fault as well, and goes on
        self.encoder.as_mut().map_or(Ok(()), |encoder| encoder.sound(bytes).or(Ok(())))
    }

    fn close(&mut self) -> Result<(), Error> {
        self.encoder.take().map_or(Ok(()), |encoder| encoder.finish())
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

/// Where on the desktop the recorded thing is, and where in the picture it is drawn. The two move apart when an app is moved.
#[derive(Debug, Clone, Copy)]
struct Ground {
    desktop: Area,
    picture: Area,
}

impl Ground {
    /// A place of the desktop as a place in the picture.
    fn to_picture(self, (x, y): (i32, i32)) -> Option<(i32, i32)> {
        Area { left: x, top: y, width: 1, height: 1 }.within(self.desktop)?;
        let along = |at: i32, from: i32, long: u32, to: i32, shown: u32| {
            let way = i64::from(at - from) * i64::from(shown) / i64::from(long.max(1));
            to + i32::try_from(way).unwrap_or_default()
        };
        let (desktop, picture) = (self.desktop, self.picture);
        Some((
            along(x, desktop.left, desktop.width, picture.left, picture.width),
            along(y, desktop.top, desktop.height, picture.top, picture.height),
        ))
    }
}

type SharedGround = Arc<Mutex<Ground>>;

struct Clicks {
    hands: Arc<Mutex<Hands>>,
    ground: SharedGround,
    scale: f32,
}

impl Layer for Clicks {
    fn draw(&mut self, frame: &mut Bitmap, extras: Extras) {
        let hands = lock(&self.hands);
        let shown = hands.click.filter(|(_, at)| extras.clicks && (hands.held || at.elapsed() < CLICK_STAYS));
        if let Some(place) = shown.and_then(|(place, _)| lock(&self.ground).to_picture(place)) {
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
    /// The last picture is being repeated.
    still: bool,
    counts: Counts,
    health: Arc<Mutex<Health>>,
    /// The last frame as it was written, when it was written, and its time in the video.
    last: Option<(Pixels, Instant, i64)>,
    begun: Option<Instant>,
    /// The file cannot be written any more, so no new capture would help.
    broken: bool,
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
        self.draw_when_due().inspect_err(|_| self.broken = true)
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
            self.tell_health();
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
        (self.fresh, self.drawn, self.still) = (false, seen, false);
        self.pace.written(now);
        self.write(Arc::new(pixels))
    }

    fn tell_health(&self) {
        let mut health = lock(&self.health);
        (health.due, health.lost) = (self.counts.written + self.counts.left_out, self.counts.left_out);
    }

    fn write(&mut self, pixels: Pixels) -> Result<(), Error> {
        // two frames never share a time: the encoder refuses that
        let at = self.last.as_ref().map_or(0, |(_, _, last)| last + 1).max(self.now());
        self.sink.frame(pixels.clone(), at)?;
        self.counts.written += 1;
        self.tell_health();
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
        self.repeat_when_still()
    }

    fn repeat_when_still(&mut self) -> Result<(), Error> {
        let (now, wait) = (self.born.elapsed(), Duration::from_secs(1) / self.plan.fps.max(1) * STILL);
        let silent = self.last.as_ref().is_some_and(|(_, seen, _)| seen.elapsed() >= wait);
        if !(self.still || silent) || !self.pace.is_due(now) || !self.sink.has_room() {
            return Ok(());
        }
        self.still = true;
        self.pace.written(now);
        self.hold(Duration::ZERO)
    }

    /// Writes the last frame again when it is older than `age`.
    fn hold(&mut self, age: Duration) -> Result<(), Error> {
        match self.last.take() {
            Some((pixels, seen, at)) if seen.elapsed() >= age && self.sink.has_room() => {
                // kept also when it cannot be written: that a picture came is known by it
                self.last = Some((pixels.clone(), seen, at));
                self.write(pixels)
            }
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
    app: Option<Host>,
    ground: SharedGround,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = (Shared, SharedGround);
    type Error = Failure;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let (pipeline, ground) = context.flags;
        let (area, screen, app) = {
            let plan = &lock(&pipeline).plan;
            (plan.area, plan.monitor.area, plan.app)
        };
        Ok(Self { pipeline, area, screen, app, ground })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame<'_>, _: InternalCaptureControl) -> Result<(), Self::Error> {
        if let Some(app) = self.app {
            return self.app_frame(app, frame);
        }
        let (left, top) = (self.area.left.abs_diff(self.screen.left), self.area.top.abs_diff(self.screen.top));
        let part = frame.buffer_crop(left, top, left + self.area.width, top + self.area.height)?;
        let mut spare = Vec::new();
        let pixels = part.as_nopadding_buffer(&mut spare).to_vec();
        lock(&self.pipeline).frame(pixels)?;
        Ok(())
    }
}

impl Handler {
    /// Takes the wanted part out of the picture of a window. The video keeps its size: a part that has another one by now is
    /// drawn as large as it fits, in the middle.
    fn app_frame(&self, app: Host, frame: &mut Frame<'_>) -> Result<(), Failure> {
        if is_minimised(app) {
            return Ok(());
        }
        let part = app.part.in_window((frame.width(), frame.height()));
        let (left, top) = (part.left.unsigned_abs(), part.top.unsigned_abs());
        if part.width == 0 || part.height == 0 {
            return Ok(());
        }
        let pixels = {
            let cut = frame.buffer_crop(left, top, left + part.width, top + part.height)?;
            let mut spare = Vec::new();
            cut.as_nopadding_buffer(&mut spare).to_vec()
        };
        let (width, height) = (self.area.width, self.area.height);
        let (pixels, shown) = if (part.width, part.height) == (width, height) {
            (pixels, Area { left: 0, top: 0, width, height })
        } else {
            let Some(seen) = Bitmap::new(part.width, part.height, pixels) else { return Ok(()) };
            let seen = seen.fitted(width, height);
            let middle = |all: u32, one: u32| (all - one).cast_signed() / 2;
            let (left, top) = (middle(width, seen.width()), middle(height, seen.height()));
            let mut picture = Bitmap::filled(width, height, [0, 0, 0, 255]);
            picture.put(&seen, left, top);
            (picture.into_bgra(), Area { left, top, width: seen.width(), height: seen.height() })
        };
        if let Some(window) = frame_of(handle(app)) {
            let desktop = Area { left: window.left + part.left, top: window.top + part.top, ..part };
            *lock(&self.ground) = Ground { desktop, picture: shown };
        }
        lock(&self.pipeline).frame(pixels)?;
        Ok(())
    }
}

/// Asks an app to draw itself once. Windows only sends a picture when something changes, and an app that stands still would have
/// none at all.
fn redraw(app: Host) {
    // SAFETY: the call only posts the wish; a window that is gone makes it fail.
    let _ = unsafe { RedrawWindow(Some(handle(app)), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN) };
}

fn handle(app: Host) -> HWND {
    HWND(app.window as *mut _)
}

fn is_there(app: Host) -> bool {
    // SAFETY: the call only reads.
    unsafe { IsWindow(Some(handle(app))) }.as_bool()
}

fn is_minimised(app: Host) -> bool {
    // SAFETY: the call only reads; a window that is gone is not minimised.
    unsafe { IsIconic(handle(app)) }.as_bool()
}

/// Whether what was heard belongs to the recorded app. What is typed or clicked in another one stays out of the video.
fn concerns(app: Option<Host>, heard: &Heard) -> bool {
    let Some(app) = app else { return true };
    // SAFETY: the calls only read.
    unsafe {
        match *heard {
            Heard::Keys { .. } => GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) == handle(app),
            // a menu is a window of its own, so the process is asked for
            Heard::Down((x, y)) => process_of(WindowFromPoint(POINT { x, y })) == app.process,
            Heard::Up => true,
        }
    }
}

type Control = CaptureControl<Handler, Failure>;

/// The connection to Windows, which is made again when it breaks. The file, the sound and the hooks do not notice.
#[derive(Default)]
struct Line {
    /// `None` while there is no capture.
    control: Option<Control>,
    /// The person stopped, or it cannot be made again.
    over: bool,
}

/// Begins the capture anew whenever Windows ends it, as after a reset of the graphics driver. Meanwhile the last picture stays,
/// and the sound goes on. An app that was closed has really ended.
fn keep_alive(
    line: &Weak<Mutex<Line>>,
    app: Option<Host>,
    problems: &Problems,
    again: impl Fn() -> PortResult<Control>,
) {
    let (mut tries, mut since) = (0, Instant::now());
    loop {
        std::thread::sleep(WATCH);
        let Some(shared) = line.upgrade() else { return };
        let ended = {
            let mut line = lock(&shared);
            if line.over {
                return;
            }
            if line.control.as_ref().is_some_and(|control| !control.is_finished()) {
                continue;
            }
            line.control.take()
        };
        if let Some(Err(error)) = ended.map(Control::stop) {
            arrodes_core::log::note(format_args!("Windows ended the capture: {error}"));
            problems.note(error.to_string());
        }
        if since.elapsed() >= STEADY {
            tries = 0;
        }
        if tries == TRIES || app.is_some_and(|app| !is_there(app)) {
            lock(&shared).over = true;
            return;
        }
        tries += 1;
        // not held while resting: whoever stops must not wait
        drop(shared);
        std::thread::sleep(REST);
        let Some(shared) = line.upgrade() else { return };
        let mut line = lock(&shared);
        if line.over {
            return;
        }
        since = Instant::now();
        match again() {
            Ok(control) => {
                arrodes_core::log::note(format_args!("the capture runs again, try {tries}"));
                line.control = Some(control);
            }
            Err(error) => arrodes_core::log::note(format_args!("the capture cannot run again, try {tries}: {error}")),
        }
    }
}

/// A running capture: the frames, the sound and the hooks. Both a recording and a replay are one of these.
pub struct Capture {
    line: Arc<Mutex<Line>>,
    pipeline: Shared,
    sound: Option<Sound>,
    input: Option<Input>,
    problems: Problems,
    health: Arc<Mutex<Health>>,
}

/// How a capture ended.
struct Ended {
    length: Duration,
    problems: Vec<String>,
    /// Nothing was written.
    empty: bool,
    /// How many pictures Windows sent.
    came: u64,
    /// The encoder failed; what it wrote before can still be read.
    fault: Option<Error>,
}

impl Capture {
    fn start(
        mut plan: RecordPlan,
        letters: Arc<dyn Letters>,
        sink: impl FnOnce(&RecordPlan, Format) -> Result<Box<dyn Sink>, Error>,
    ) -> PortResult<Self> {
        let app = plan.app;
        plan.area = match app {
            Some(_) => plan.area.even(),
            None => plan.area.within(plan.monitor.area).ok_or(PortError::EmptyArea)?.even(),
        };
        if plan.area.width == 0 || plan.area.height == 0 {
            return Err(PortError::EmptyArea);
        }
        let (problems, health) = (Problems::default(), Arc::<Mutex<Health>>::default());
        let hands = Arc::new(Mutex::new(Hands::default()));
        let (heard, heard_hands) = (hands.clone(), hands.clone());
        let input = Input::listen(move |event| {
            if concerns(app, &event) {
                lock(&heard).hear(event);
            }
        })?;
        let (area, scale) = (plan.area, plan.monitor.scale);
        let picture = Area { left: 0, top: 0, ..area };
        let ground = Arc::new(Mutex::new(Ground { desktop: area, picture }));
        let layers: Vec<Box<dyn Layer>> = vec![
            Box::new(Face { camera: None, problems: problems.clone() }),
            Box::new(Clicks { hands: hands.clone(), ground: ground.clone(), scale }),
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
            still: false,
            counts: Counts::default(),
            health: health.clone(),
            last: None,
            begun: None,
            broken: false,
            born: Instant::now(),
            paused: None,
            skipped: Duration::ZERO,
            beat: Instant::now(),
        }));
        arrodes_core::log::note(format_args!("begin {} x {}, {fps} fps, {extras:?}", area.width, area.height));
        // weak: the thread that begins again must not hold the file open
        let held = Arc::downgrade(&pipeline);
        let connect = move || {
            let Some(pipeline) = held.upgrade().filter(|pipeline| !lock(pipeline).broken) else {
                return Err(PortError::failed("video file", "it cannot be written any more"));
            };
            let flags = (pipeline, ground.clone());
            match app {
                Some(app) => begin(windows_capture::window::Window::from_raw_hwnd(handle(app).0), fps, menus(), flags),
                None => {
                    let monitor = windows_capture::monitor::Monitor::from_raw_hmonitor(monitor.id as *mut _);
                    begin(monitor, fps, SecondaryWindowSettings::Default, flags)
                }
            }
        };
        let line = Arc::new(Mutex::new(Line { control: Some(connect()?), over: false }));
        let (watched, told) = (Arc::downgrade(&line), problems.clone());
        std::thread::spawn(move || keep_alive(&watched, app, &told, connect));
        let (mixed, lost, failed) = (pipeline.clone(), problems.clone(), problems.clone());
        let sound = Sound::start(
            extras.microphone,
            extras.system_sound,
            app.filter(|app| app.own_sound).map(|app| app.process),
            move |bytes| {
                if let Err(error) = lock(&mixed).sound(bytes) {
                    lost.note(format!("sound was lost: {error}"));
                }
            },
            move |problem| failed.note(problem),
        );
        Ok(Self { line, pipeline, sound: Some(sound), input: Some(input), problems, health })
    }

    /// Whether no picture will come any more.
    /// While a new capture is being made nobody waits for it: it is not over.
    fn is_over(&self) -> bool {
        self.line.try_lock().is_ok_and(|line| line.over)
    }

    /// Waits for the first picture. `false` when the capture is over before one came, or a screen sent none.
    /// An app may have nothing to show for now, as when it is minimised: that is told while recording.
    fn begins(&self, app: Option<Host>) -> bool {
        for look in 0..FIRST_LOOKS {
            if lock(&self.pipeline).counts.came > 0 {
                return true;
            }
            if self.is_over() {
                return false;
            }
            if let Some(app) = app.filter(|_| look % 15 == 10) {
                redraw(app);
            }
            std::thread::sleep(LOOK);
        }
        arrodes_core::log::note("no picture has come yet");
        app.is_some()
    }

    fn stop(mut self) -> Ended {
        drop(self.sound.take());
        drop(self.input.take());
        let control = {
            let mut line = lock(&self.line);
            line.over = true;
            line.control.take()
        };
        if let Some(Err(error)) = control.map(Control::stop) {
            self.problems.note(error.to_string());
        }
        let mut pipeline = lock(&self.pipeline);
        pipeline.counts.told = None;
        let age = pipeline.born.elapsed();
        pipeline.counts.tell(age);
        let empty = pipeline.last.is_none();
        let fault = pipeline.close().err();
        let ticks = pipeline.last.as_ref().map_or(0, |(_, _, at)| at.unsigned_abs());
        let length = Duration::from_nanos(ticks * (1_000_000_000 / TICKS_PER_SECOND));
        Ended { length, problems: self.problems.take(), empty, came: pipeline.counts.came, fault }
    }
}

fn begin<T: TryInto<GraphicsCaptureItemType> + Send + 'static>(
    item: T,
    fps: u32,
    others: SecondaryWindowSettings,
    flags: (Shared, SharedGround),
) -> PortResult<CaptureControl<Handler, Failure>> {
    let settings = Settings::new(
        item,
        CursorCaptureSettings::WithCursor,
        border(),
        others,
        pace(fps),
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        flags,
    );
    Handler::start_free_threaded(settings).map_err(|e| {
        let why = e.to_string();
        if why.contains("0x80070005") {
            let hint =
                "Windows does not let this app record the screen; look at the privacy settings and the virus scanner";
            return PortError::failed("screen capture", hint);
        }
        PortError::failed("screen capture", why)
    })
}

/// Menus and dialogs are windows of their own. Newer versions of Windows can show them with the window they belong to.
fn menus() -> SecondaryWindowSettings {
    if GraphicsCaptureApi::is_secondary_windows_supported().unwrap_or(false) {
        SecondaryWindowSettings::Include
    } else {
        SecondaryWindowSettings::Default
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
        // half of it: a picture that comes a little early would be refused, and the next one is a whole refresh away; the pace
        // of the video is kept later
        MinimumUpdateIntervalSettings::Custom(Duration::from_secs(1) / (2 * fps.max(1)))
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
        crate::hide::bring_back_lost();
        Self { letters }
    }

    /// Begins, and comes back when there are pictures.
    fn begin(&self, plan: &RecordPlan, writing: &Path) -> PortResult<Capture> {
        let at = writing.to_owned();
        let sink = move |_: &RecordPlan, format| Ok(Box::new(SingleFile::new(format, at)?) as Box<dyn Sink>);
        let capture = Capture::start(plan.clone(), self.letters.clone(), sink)?;
        if capture.begins(plan.app) {
            return Ok(capture);
        }
        let why = capture.stop().problems.join(". ");
        arrodes_core::log::note(format_args!("Windows sent no first picture: {why}"));
        Err(PortError::failed("screen capture", format!("Windows sent no picture. {why}")))
    }
}

impl Recorder for WindowsRecorder {
    fn start(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        let app = plan.app;
        if let Some(folder) = plan.path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| PortError::failed("folder", e))?;
        }
        let path = plan.path.clone();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let writing = path.with_file_name(format!("{UNFINISHED}{name}"));
        match self.begin(&plan, &writing) {
            Ok(capture) => {
                let sight = Arc::<Mutex<Sight>>::default();
                look_after(Arc::downgrade(&capture.health), writing.clone(), app, sight.clone());
                Ok(Box::new(WindowsTake { capture, app, sight, writing, path }))
            }
            Err(error) => {
                let _ = std::fs::remove_file(&writing);
                Err(error)
            }
        }
    }

    fn keep(&self, plan: RecordPlan, keep: Duration) -> PortResult<Box<dyn Replay>> {
        let rolling = Rolling::new(keep).map_err(|e| PortError::failed("folder", e))?;
        let parts = rolling.parts();
        let capture =
            Capture::start(plan, self.letters.clone(), move |_, format| Ok(Box::new(rolling.with_format(format))))?;
        Ok(Box::new(WindowsReplay { capture: Some(capture), parts }))
    }
}

/// Whether the recorded app is to be out of sight, and how it stood before when it is.
#[derive(Default)]
struct Sight {
    away: bool,
    ended: bool,
    /// Whether it had the keyboard at the last look. One that is put away may keep it for a while, and is not called back by that.
    was_in_front: bool,
    hidden: Option<Hidden>,
}

/// Looks after the recorded app and the disk for as long as the recording runs. On a thread of its own: a slow disk or an app that
/// hangs must not hold up a picture or the interface.
fn look_after(health: Weak<Mutex<Health>>, file: PathBuf, app: Option<Host>, sight: Arc<Mutex<Sight>>) {
    std::thread::spawn(move || {
        let mut disk_seen: Option<Instant> = None;
        while let Some(health) = health.upgrade() {
            if let Some(app) = app {
                let unseen = follow_sight(app, &mut lock(&sight));
                lock(&health).hidden = unseen;
            }
            if disk_seen.is_none_or(|seen| seen.elapsed() >= DISK) {
                disk_seen = Some(Instant::now());
                let bytes = std::fs::metadata(&file).map_or(0, |about| about.len());
                let free = file.parent().and_then(|folder| Folders.free(folder));
                let mut health = lock(&health);
                (health.bytes, health.free) = (bytes, free);
            }
            drop(health);
            std::thread::sleep(SIGHT);
        }
    });
}

/// Puts the app away or brings it back, as wanted. Whether it cannot be seen by the recording either.
fn follow_sight(app: Host, sight: &mut Sight) -> bool {
    if sight.ended {
        return false;
    }
    let in_front = is_in_front(app);
    let before = std::mem::replace(&mut sight.was_in_front, in_front);
    let called = in_front && !before;
    // one that the person minimises goes on out of sight; one that is called back from the taskbar is wanted again
    if is_minimised(app) {
        sight.away = true;
        // it was minimised once more since it was put away
        if let Some(hidden) = sight.hidden.as_ref() {
            return hidden.put_away_again(app).is_err();
        }
    } else if sight.hidden.is_some() && called {
        sight.away = false;
    }
    match (sight.away, sight.hidden.is_some()) {
        (true, false) => match Hidden::hide(app) {
            Ok(hidden) => sight.hidden = Some(hidden),
            Err(error) => {
                arrodes_core::log::note(format_args!("the app cannot be put away: {error}"));
                sight.away = false;
            }
        },
        (false, true) => sight.hidden = None,
        _ => {}
    }
    is_minimised(app)
}

fn is_in_front(app: Host) -> bool {
    // SAFETY: the call only reads.
    unsafe { GetForegroundWindow() == handle(app) }
}

struct WindowsTake {
    capture: Capture,
    app: Option<Host>,
    sight: Arc<Mutex<Sight>>,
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
        self.capture.is_over()
    }

    fn hide_app(&mut self, hide: bool) -> PortResult<()> {
        if self.app.is_none() {
            return Err(PortError::Unsupported);
        }
        lock(&self.sight).away = hide;
        Ok(())
    }

    fn health(&self) -> Health {
        *lock(&self.capture.health)
    }

    fn finish(self: Box<Self>) -> PortResult<Report> {
        let Self { capture, sight, writing, path, .. } = *self;
        let Ended { length, mut problems, empty, came, fault } = capture.stop();
        {
            let mut sight = lock(&sight);
            sight.ended = true;
            sight.hidden = None;
        }
        if empty {
            // a window that is protected, or a graphics driver that gives nothing; an empty file would only look broken
            let _ = std::fs::remove_file(&writing);
            let why = match (came, fault) {
                (0, _) => format!("Windows sent no picture. {}", problems.join(". ")),
                (_, Some(fault)) => format!("{came} pictures came and none could be written: {fault}"),
                (_, None) => format!("{came} pictures came and none could be written. {}", problems.join(". ")),
            };
            arrodes_core::log::note(&why);
            return Err(PortError::failed("screen capture", why));
        }
        let second = second_of(&writing);
        if second.is_file() {
            // two encoders have written it, so it cannot simply be copied together
            let parts = [writing.clone(), second];
            if let Err(error) = crate::films::join(&parts, Duration::ZERO, &path) {
                // the first encoder wrote nothing that can be read; the second one has the rest, and is whole
                arrodes_core::log::note(format_args!("the two parts cannot be joined: {error}"));
                let _ = std::fs::remove_file(&path);
                std::fs::rename(&parts[1], &path).map_err(|e| PortError::failed("video file", e))?;
            }
            for part in parts {
                let _ = std::fs::remove_file(part);
            }
            return Ok(Report { path: path, length, problems });
        }
        match (media::copy(&[&writing], &path), &fault) {
            (Ok(_), _) => {
                let _ = std::fs::remove_file(&writing);
            }
            (Err(error), None) => {
                // whole, only in fragments, which most programs play as well
                arrodes_core::log::note(format_args!("the video stays in fragments: {error}"));
                let _ = std::fs::remove_file(&path);
                std::fs::rename(&writing, &path).map_err(|e| PortError::failed("video file", e))?;
            }
            // nothing is thrown away: the next start of the app tries it once more
            (Err(_), Some(fault)) => return Err(PortError::failed("video file", fault)),
        }
        problems.extend(fault.map(|fault| format!("the video ends early: {fault}")));
        Ok(Report { path: path, length, problems })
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
