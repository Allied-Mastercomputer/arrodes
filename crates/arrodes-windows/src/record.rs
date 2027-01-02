//! Records a part of one monitor. A frame goes through the layers, which draw clicks, keys and the webcam into it, and then
//! into a [`Sink`], which writes it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arrodes_common::mixer::{Heard, Mixer, Stamp};
use arrodes_common::Folders;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::Face;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::health::Health;
use arrodes_core::library::UNFINISHED;
use arrodes_core::pace::{between, Pace};
use arrodes_core::paint::flip_rows;
use arrodes_core::pieces::{pieces, Piece};
use arrodes_core::port::{Extras, Host, PortError, PortResult, RecordPlan, Recorder, Replay, Report, Screen, Take};
use arrodes_core::project::{Project, SCREEN};
use arrodes_core::repository::LibraryRepository;
use arrodes_core::settings::KeysStyle;
use arrodes_core::sound::{mix, outside_pause};
use arrodes_core::sprite::Sprite;
use windows::core::Error;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    MonitorFromPoint, RedrawWindow, MONITOR_DEFAULTTONULL, RDW_ALLCHILDREN, RDW_FRAME, RDW_INVALIDATE,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetForegroundWindow, IsIconic, IsWindow, WindowFromPoint, GA_ROOTOWNER,
};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, GraphicsCaptureItemType,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

use crate::awake::Awake;
use crate::encoder::{Encoder, Pixels, VideoWriter};
use crate::fetch::Fetch;
use crate::hide::Hidden;
use crate::input::{self, Input};
use crate::media::{self, Layout};
use crate::raw::Tracks;
use crate::replay::Rolling;
use crate::rights::front_is_out_of_reach;
use crate::screen::{frame_of, process_of, Arrow, Desktop};
use crate::sound::{Sound, ASLEEP};
use crate::transcoder::Transcoder;

/// A still screen sends no pictures. After so long without one, the last is written again: the video goes on with the sound.
/// Oftener would only keep the machine busy.
const STILL: Duration = Duration::from_millis(100);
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
/// How long the first picture waits for the part of every monitor. One that sends nothing leaves its part black.
const EVERY_PART: Duration = Duration::from_secs(1);
/// How long the last frame waits for room at the end.
const LAST_FRAME: Duration = Duration::from_secs(1);
/// Windows counts time in steps of 100 nanoseconds.
pub const TICKS_PER_SECOND: u64 = 10_000_000;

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
    /// Whether there is a track of sound. One that never gets any keeps Windows from completing the file.
    pub sound: bool,
}

impl Format {
    /// The first way to write a video that this machine does not refuse. None of the others needs the graphics card.
    pub fn encoder(self, path: &Path, layout: Layout) -> Result<Box<dyn VideoWriter>, Error> {
        for hardware in [true, false] {
            match Encoder::new(self, path, layout, hardware) {
                Ok(encoder) => return Ok(Box::new(encoder)),
                Err(error) => {
                    tracing::warn!("the encoder cannot be used, with the graphics card allowed {hardware}: {error}");
                }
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
        tracing::warn!("the encoder gave up, another one goes on: {fault}");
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
        self.encoder.take().map_or(Ok(()), VideoWriter::finish)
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
    /// How long the pictures were on their way from the graphics card, and how long they were drawn on, all together.
    fetched: Duration,
    drawn: Duration,
}

impl Counts {
    /// A line every five seconds.
    fn tell(&mut self, now: Duration) {
        if self.told.is_none_or(|told| now.saturating_sub(told) >= Duration::from_secs(5)) {
            self.told = Some(now);
            let (Self { came, written, left_out, .. }, held) = (&*self, memory() / (1024 * 1024));
            let each = |all: Duration, of: u64| all.as_millis() / u128::from(of.max(1));
            tracing::info!(
                "recording {} s: {came} frames came, {written} written, {left_out} left out, {held} MB, {} ms to fetch one, \
                 {} ms to draw it",
                now.as_secs(),
                each(self.fetched, *came),
                each(self.drawn, *written)
            );
        }
    }
}

/// Everything a frame passes through.
struct Pipeline {
    plan: RecordPlan,
    arrived: Arc<Letters>,
    /// Lays the face, the drawing, the keys and the clicks over the picture. In a recording that is edited afterwards nothing is laid
    /// over it.
    mixer: Mixer,
    ground: SharedGround,
    /// The other parts of a recording that is edited afterwards.
    tracks: Option<Tracks>,
    /// The moments the person marked, in ticks.
    marks: Vec<i64>,
    sink: Box<dyn Sink>,
    extras: Extras,
    /// The hotkeys of the app, which are not shown.
    own_keys: Vec<String>,
    /// The last frame as it came from the screen, and what was drawn into it.
    screen: Option<Vec<u8>>,
    /// The monitors whose part of the picture has not come yet, when there are several.
    missing: Vec<usize>,
    drawn: Stamp,
    /// The pointer over a recorded app, which is drawn here: Windows would draw it into the app also while it is over another window.
    arrow: Arrow,
    /// How the pointer looked in the last frame, and where.
    pointed: Option<(isize, (i32, i32))>,
    /// Whether `screen` is newer than what was written.
    fresh: bool,
    /// When the screen showed it.
    shown: Instant,
    pace: Pace,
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
    /// When the last pause ended.
    resumed: Option<Instant>,
    /// When the recording was stopped. What comes later is not part of it.
    stopped: Option<Instant>,
    skipped: Duration,
    /// When the sound came last. It comes all the time, also as silence.
    beat: Instant,
}

impl Pipeline {
    /// A moment of the video. It starts at the first frame and stands still during a pause.
    fn moment(&mut self, at: Instant) -> Duration {
        let begun = *self.begun.get_or_insert(at);
        at.saturating_duration_since(begun).saturating_sub(self.skipped)
    }

    /// The moment the newest picture belongs to. One that was one too many is asked for again until another comes: should none come, it
    /// gets a later place.
    fn newest(&self) -> Instant {
        let now = Instant::now();
        let waited = now.checked_sub(self.pace.step() * 3 / 2).unwrap_or(now);
        if self.fresh {
            self.shown.max(waited)
        } else {
            now
        }
    }

    /// Takes over the pictures that came since the last time. Also in a pause: what the screen shows then is what the video goes on
    /// with.
    fn collect(&mut self) {
        let arrived = std::mem::take(&mut *lock(&self.arrived.lie));
        self.counts.fetched = Duration::from_micros(self.arrived.fetching.load(Ordering::Relaxed));
        for Arrived { piece, pixels, shown } in arrived {
            self.counts.came += 1;
            self.shown = shown;
            if let Some((number, piece)) = piece {
                self.part(number, &piece, pixels);
            } else {
                (self.screen, self.fresh) = (Some(pixels), true);
            }
        }
    }

    /// Collects what came, and draws it when it is time.
    fn go_on(&mut self) -> Result<(), Error> {
        self.collect();
        if self.broken || !self.may_begin() {
            return Ok(());
        }
        self.draw_when_due().inspect_err(|_| self.broken = true)
    }

    /// The part of the picture that one of several monitors shows.
    fn part(&mut self, number: usize, piece: &Piece, pixels: Vec<u8>) {
        let area = self.plan.area;
        let known = self.screen.take().and_then(|pixels| Bitmap::new(area.width, area.height, pixels));
        let mut whole = known.unwrap_or_else(|| Bitmap::filled(area.width, area.height, [0, 0, 0, 255]));
        if let Some(part) = Bitmap::new(piece.part.width, piece.part.height, pixels) {
            whole.put(&part, piece.at.0, piece.at.1);
        }
        self.missing.retain(|other| *other != number);
        (self.screen, self.fresh) = (Some(whole.into_bgra()), true);
    }

    /// Whether every monitor has sent its part, or was waited for long enough.
    fn may_begin(&self) -> bool {
        self.screen.is_some() && (self.missing.is_empty() || self.born.elapsed() >= EVERY_PART)
    }

    /// Writes the newest frame when its time has come and there is something new on it.
    fn draw_when_due(&mut self) -> Result<(), Error> {
        if self.tracks.is_some() {
            self.note_pointer();
        }
        if self.tracks.is_none() && self.fresh {
            // the pointer in the newest picture, so that the mark of a click does not run ahead of it
            let mut place = POINT::default();
            // SAFETY: the pointer lives for the call.
            if unsafe { GetCursorPos(&raw mut place) }.is_ok() {
                self.mixer.point((place.x, place.y));
            }
        }
        // nothing is laid over the parts that are edited afterwards
        let seen = if self.tracks.is_some() { Stamp::default() } else { self.mixer.stamp(self.extras) };
        let arrow = self.arrow_over_app();
        let pointed = arrow.as_ref().map(|(look, _, place)| (*look, *place));
        let new = self.fresh || seen != self.drawn || pointed != self.pointed;
        if self.paused.is_some() || !new {
            return Ok(());
        }
        let moment = self.moment(self.newest());
        let Some(place) = self.pace.place(moment) else { return Ok(()) };
        if !self.sink.has_room() {
            // the frame stays the newest one and is written when the encoder has room again
            self.counts.left_out += 1;
            self.tell_health();
            self.pace.taken(place);
            return Ok(());
        }
        let (area, begun) = (self.plan.area, Instant::now());
        let Some(mut frame) = self.screen.clone().and_then(|pixels| Bitmap::new(area.width, area.height, pixels))
        else {
            return Ok(());
        };
        if self.tracks.is_none() {
            let ground = *lock(&self.ground);
            self.mixer.mix(&mut frame, self.extras, |place| ground.to_picture(place));
        }
        let mut pixels = frame.into_bgra();
        if let Some((_, sprite, place)) = arrow {
            sprite.lay(&mut pixels, area.width, place);
        }
        flip_rows(&mut pixels, area.width);
        (self.fresh, self.drawn, self.pointed) = (false, seen, pointed);
        self.counts.drawn += begun.elapsed();
        self.write(Arc::new(pixels), place)
    }

    /// The pointer and its place in the picture of a recorded app, while it is over that app.
    fn arrow_over_app(&mut self) -> Option<(isize, Arc<Sprite>, (i32, i32))> {
        let app = self.plan.app.filter(|_| self.extras.pointer)?;
        let mut place = POINT::default();
        // SAFETY: the calls only read, and the pointer lives for its call. A menu is a window of its own, so the process is asked for.
        let over = unsafe { GetCursorPos(&raw mut place).is_ok() && process_of(WindowFromPoint(place)) == app.process };
        let (look, sprite, corner) = self.arrow.now().filter(|_| over)?;
        let ground = *lock(&self.ground);
        let at = ground.to_picture((place.x, place.y))?;
        // only the pointer itself has to be inside: its picture may reach over the edge
        Some((look, sprite, (at.0 + corner.0 - place.x, at.1 + corner.1 - place.y)))
    }

    /// The time of the video now; `None` before it has begun and in a pause.
    fn running(&self) -> Option<i64> {
        let begun = self.begun.filter(|_| self.paused.is_none() && self.last.is_some())?;
        Some(ticks(begun.elapsed().saturating_sub(self.skipped)))
    }

    fn note_pointer(&mut self) {
        let now = self.running();
        let Some(tracks) = self.tracks.as_mut() else { return };
        tracks.tick(now);
        let mut place = POINT::default();
        // SAFETY: the pointer lives for the call.
        let known = unsafe { GetCursorPos(&raw mut place) }.is_ok();
        let there = lock(&self.ground).to_picture((place.x, place.y)).filter(|_| known);
        if let Some((now, place)) = now.zip(there) {
            tracks.pointer(now, place);
        }
    }

    /// `at` is when it was done, which is a little earlier than now.
    fn hear(&mut self, at: Instant, heard: input::Heard) {
        // what is typed in a pause, such as a password, is not for the video, also not in the first moment after it
        if self.paused.is_some() || self.resumed.is_some_and(|resumed| at < resumed) {
            return;
        }
        if matches!(&heard, input::Heard::Keys { press, .. } if !self.extras.keys || self.own_keys.contains(&press.text))
        {
            return;
        }
        let now = self.running();
        if let (Some(tracks), Some(now)) = (self.tracks.as_mut(), now) {
            match &heard {
                input::Heard::Keys { press, .. } if self.mixer.takes(press) => {
                    tracks.keys(now, press);
                }
                input::Heard::Keys { .. } => {}
                input::Heard::Down(place) => {
                    if let Some(place) = lock(&self.ground).to_picture(*place) {
                        tracks.press(now, place);
                    }
                }
                input::Heard::Up => tracks.release(now),
            }
        }
        self.mixer.hear(match heard {
            input::Heard::Keys { press, .. } => Heard::Keys(press),
            input::Heard::Down(place) => Heard::Down(place),
            input::Heard::Up => Heard::Up,
        });
    }

    fn mark(&mut self) {
        let Some(now) = self.running() else { return };
        self.marks.push(now);
        if let Some(tracks) = self.tracks.as_mut() {
            tracks.mark(now);
        }
    }

    fn show_face(&mut self, face: Option<Face>) {
        if let Some(tracks) = self.tracks.as_mut() {
            tracks.show_face(face);
        } else {
            self.mixer.show_face(face);
        }
    }

    fn tell_health(&self) {
        let mut health = lock(&self.health);
        (health.due, health.lost) = (self.counts.written + self.counts.left_out, self.counts.left_out);
    }

    fn write(&mut self, pixels: Pixels, place: u64) -> Result<(), Error> {
        self.pace.taken(place);
        // two frames never share a time: the encoder refuses that
        let at = self.last.as_ref().map_or(0, |(_, _, last)| last + 1).max(ticks(self.pace.moment(place)));
        self.sink.frame(pixels.clone(), at)?;
        self.counts.written += 1;
        self.tell_health();
        self.last = Some((pixels, Instant::now(), at));
        Ok(())
    }

    fn sound(&mut self, microphone: &[f32], system: &[f32], samples: usize) -> Result<(), Error> {
        let gap = std::mem::replace(&mut self.beat, Instant::now()).elapsed();
        if gap > ASLEEP && self.paused.is_none() {
            tracing::info!("the machine was away for {} s; the recording leaves it out", gap.as_secs());
            self.skipped += gap;
        }
        // sound before the first picture would shift everything after it
        if self.last.is_none() {
            return Ok(());
        }
        // a piece in which a pause begins or ends is cut there, so that the sound stays with the pictures
        let ago = |moment: Option<Instant>| moment.map(|moment| moment.elapsed());
        let kept = outside_pause(samples, gap, ago(self.paused), ago(self.resumed));
        let cut = |sound: &[f32]| {
            let end = kept.end.min(sound.len());
            sound.get(kept.start.min(end)..end).unwrap_or_default().to_vec()
        };
        let (microphone, system, samples) = (&cut(microphone)[..], &cut(system)[..], kept.len());
        if samples == 0 {
            return Ok(());
        }
        if let Some(tracks) = self.tracks.as_mut() {
            tracks.sound(&mix(microphone, &[], samples), &mix(&[], system, samples))?;
            // the picture's file has a track of sound too, which stays silent
            self.sink.sound(&mix(&[], &[], samples))?;
        } else {
            self.sink.sound(&mix(microphone, system, samples))?;
        }
        if self.paused.is_some() || self.stopped.is_some() {
            return Ok(());
        }
        self.counts.tell(self.born.elapsed());
        self.draw_when_due()?;
        self.repeat_when_still()
    }

    fn repeat_when_still(&mut self) -> Result<(), Error> {
        let still = self.last.as_ref().is_some_and(|(_, seen, _)| seen.elapsed() >= STILL);
        if still {
            self.hold()
        } else {
            Ok(())
        }
    }

    /// Writes the last frame again when there is a place for it.
    fn hold(&mut self) -> Result<(), Error> {
        let Some(pixels) = self.last.as_ref().map(|(pixels, ..)| pixels.clone()) else { return Ok(()) };
        let moment = self.moment(self.stopped.unwrap_or_else(Instant::now));
        match self.pace.place(moment) {
            Some(place) if self.sink.has_room() => self.write(pixels, place),
            _ => Ok(()),
        }
    }

    fn pause(&mut self, paused: bool) {
        match (paused, self.paused) {
            (true, None) => {
                self.paused = Some(Instant::now());
                self.mixer.forget();
            }
            (false, Some(since)) => {
                self.skipped += since.elapsed();
                (self.paused, self.resumed) = (None, Some(Instant::now()));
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
            self.hold()?;
        }
        self.sink.close()
    }
}

type Shared = Arc<Mutex<Pipeline>>;
type Failure = Box<dyn std::error::Error + Send + Sync>;

/// A picture on its way to the pipeline, whole or the piece of one monitor.
struct Arrived {
    piece: Option<(usize, Piece)>,
    pixels: Vec<u8>,
    /// When the screen showed it.
    shown: Instant,
}

/// When the screen showed a picture. Windows tells it by its own clock.
fn shown_at(frame: &Frame<'_>) -> Instant {
    let (now, mut count, mut second) = (Instant::now(), 0, 0);
    // SAFETY: the pointers live for the calls.
    let known = unsafe { QueryPerformanceCounter(&raw mut count).and(QueryPerformanceFrequency(&raw mut second)) };
    let ago = frame.timestamp().ok().filter(|_| known.is_ok() && second > 0).and_then(|shown| {
        let clock = i128::from(count) * i128::from(TICKS_PER_SECOND) / i128::from(second);
        u64::try_from(clock - i128::from(shown.Duration)).ok()
    });
    now.checked_sub(Duration::from_nanos(ago.unwrap_or(0).saturating_mul(100)).min(STILL)).unwrap_or(now)
}

/// The newest picture of each monitor. Windows has one picture at a time for whoever records, and gives the next one to nobody while
/// that is held: it is laid down here at once, however busy the pipeline is with the one before.
#[derive(Default)]
struct Letters {
    lie: Mutex<Vec<Arrived>>,
    /// Wakes the one who draws.
    came: Condvar,
    /// The file cannot be written any more, so no more pictures are wanted.
    over: AtomicBool,
    /// Microseconds that were spent on bringing them here.
    fetching: AtomicU64,
}

/// What a capture is told when it begins.
#[derive(Clone)]
struct Flags {
    pipeline: Shared,
    ground: SharedGround,
    /// The monitor that is captured and its number; `None` for an app.
    piece: Option<(usize, Piece)>,
}

/// Receives the frames of Windows and hands them to the pipeline.
struct Handler {
    arrived: Arc<Letters>,
    area: Area,
    piece: Option<(usize, Piece)>,
    app: Option<Host>,
    ground: SharedGround,
    fetch: Fetch,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Flags;
    type Error = Failure;

    fn new(context: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let Flags { pipeline, ground, piece } = context.flags;
        let (area, app, arrived) = {
            let pipeline = lock(&pipeline);
            (pipeline.plan.area, pipeline.plan.app, pipeline.arrived.clone())
        };
        Ok(Self { arrived, area, piece, app, ground, fetch: Fetch::default() })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame<'_>, _: InternalCaptureControl) -> Result<(), Self::Error> {
        if self.arrived.over.load(Ordering::Relaxed) {
            return Err("the video cannot be written any more".into());
        }
        if let Some(app) = self.app {
            return self.app_frame(app, frame);
        }
        let Some((number, piece)) = self.piece else { return Ok(()) };
        let seen = piece.part;
        // a monitor that was unplugged sends black at the end: the last picture of it stays instead
        if !is_on_a_monitor(self.area, &piece) {
            return Ok(());
        }
        let shown = shown_at(frame);
        let pixels = self.bring(frame, seen)?;
        let whole = (seen.width, seen.height) == (self.area.width, self.area.height);
        self.arrive((!whole).then_some((number, piece)), pixels, shown);
        Ok(())
    }
}

impl Handler {
    fn bring(&mut self, frame: &Frame<'_>, part: Area) -> Result<Vec<u8>, Error> {
        let begun = Instant::now();
        let wanted = (part.left.unsigned_abs(), part.top.unsigned_abs(), part.width, part.height);
        let pixels = self.fetch.part(frame, wanted);
        let took = u64::try_from(begun.elapsed().as_micros()).unwrap_or_default();
        self.arrived.fetching.fetch_add(took, Ordering::Relaxed);
        pixels
    }

    /// Lays a picture down for the one who draws, and goes back to Windows for the next.
    fn arrive(&self, piece: Option<(usize, Piece)>, pixels: Vec<u8>, shown: Instant) {
        let mut lie = lock(&self.arrived.lie);
        lie.retain(|other| other.piece.map(|(number, _)| number) != piece.map(|(number, _)| number));
        lie.push(Arrived { piece, pixels, shown });
        self.arrived.came.notify_one();
    }

    /// Takes the wanted part out of the picture of a window. The video keeps its size: a part that has another one by now is
    /// drawn as large as it fits, in the middle.
    fn app_frame(&mut self, app: Host, frame: &Frame<'_>) -> Result<(), Failure> {
        if is_minimised(app) {
            return Ok(());
        }
        let mut part = app.part.in_window((frame.width(), frame.height()));
        // a video has even sides: the odd row of a window is left out, where it would cost far more to draw all of it smaller
        if part.width.wrapping_sub(self.area.width) <= 1 && part.height.wrapping_sub(self.area.height) <= 1 {
            (part.width, part.height) = (self.area.width, self.area.height);
        }
        if part.width == 0 || part.height == 0 {
            return Ok(());
        }
        let moment = shown_at(frame);
        let pixels = self.bring(frame, part)?;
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
        self.arrive(None, pixels, moment);
        Ok(())
    }
}

/// Whether there still is a monitor where this piece of the picture comes from.
fn is_on_a_monitor(picture: Area, piece: &Piece) -> bool {
    let middle = |start: i32, at: i32, long: u32| start + at + long.cast_signed() / 2;
    let x = middle(picture.left, piece.at.0, piece.part.width);
    let y = middle(picture.top, piece.at.1, piece.part.height);
    // SAFETY: a plain call.
    !unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) }.is_invalid()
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
fn concerns(app: Option<Host>, heard: &input::Heard) -> bool {
    let Some(app) = app else { return true };
    // SAFETY: the calls only read.
    unsafe {
        match *heard {
            input::Heard::Keys { .. } => GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) == handle(app),
            // a menu is a window of its own, so the process is asked for
            input::Heard::Down((x, y)) => process_of(WindowFromPoint(POINT { x, y })) == app.process,
            input::Heard::Up => true,
        }
    }
}

/// Hands what the person does to the pipeline. On a thread of its own: the pipeline is busy for as long as a picture is made, and
/// Windows holds back every key and every move of the mouse on this machine until its listener has answered. One that answers
/// too late is removed, and nobody is told.
fn listen(app: Option<Host>, pipeline: Weak<Mutex<Pipeline>>) -> PortResult<Input> {
    let (tell, told) = mpsc::channel::<(Instant, input::Heard)>();
    let input = Input::listen(move |event| {
        // asked at once: a moment later another app may be in front
        if concerns(app, &event) {
            let _ = tell.send((Instant::now(), event));
        }
    })?;
    // it ends with the listener, which holds the other end
    std::thread::spawn(move || {
        for (at, event) in told {
            let Some(pipeline) = pipeline.upgrade() else { return };
            lock(&pipeline).hear(at, event);
        }
    });
    Ok(input)
}

type Control = CaptureControl<Handler, Failure>;

/// The connection to Windows, which is made again when it breaks. The file, the sound and the hooks do not notice.
#[derive(Default)]
struct Line {
    /// `None` while there is no capture.
    control: Option<Control>,
    /// It was cut on purpose, to be connected again at once.
    cut: bool,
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
        let (ended, cut) = {
            let mut line = lock(&shared);
            if line.over {
                return;
            }
            if line.control.as_ref().is_some_and(|control| !control.is_finished()) {
                continue;
            }
            (line.control.take(), std::mem::take(&mut line.cut))
        };
        if let Some(Err(error)) = ended.map(Control::stop) {
            tracing::warn!("Windows ended the capture: {error}");
            problems.note(error.to_string());
        }
        if since.elapsed() >= STEADY {
            tries = 0;
        }
        if tries == TRIES && !cut || app.is_some_and(|app| !is_there(app)) {
            lock(&shared).over = true;
            return;
        }
        // not held while resting: whoever stops must not wait
        drop(shared);
        if !cut {
            tries += 1;
            std::thread::sleep(REST);
        }
        let Some(shared) = line.upgrade() else { return };
        let mut line = lock(&shared);
        if line.over {
            return;
        }
        since = Instant::now();
        match again() {
            Ok(control) => {
                tracing::info!("the capture runs again, try {tries}");
                line.control = Some(control);
            }
            Err(error) => tracing::warn!("the capture cannot run again, try {tries}: {error}"),
        }
    }
}

/// Writes what is new over a still screen, such as the face, at the rate of the video. The sound comes too seldom for that.
struct Beat {
    over: Arc<AtomicBool>,
    work: Option<JoinHandle<()>>,
}

impl Beat {
    fn start(pipeline: Weak<Mutex<Pipeline>>, arrived: Arc<Letters>, fps: u32) -> Self {
        // twice as often as pictures are due, so that none waits for long
        let every = Duration::from_secs(1) / (fps.max(1) * 2);
        let over = Arc::new(AtomicBool::new(false));
        let ended = over.clone();
        let work = std::thread::spawn(move || {
            while !ended.load(Ordering::Relaxed) {
                // a new picture is drawn at once; the rest, such as the time of the keys and the camera, is looked after in between
                drop(arrived.came.wait_timeout_while(lock(&arrived.lie), every, |lie| lie.is_empty()));
                let Some(shared) = pipeline.upgrade() else { return };
                // the fault itself is remembered in the pipeline, and told at its end
                if lock(&shared).go_on().is_err() {
                    arrived.over.store(true, Ordering::Relaxed);
                }
            }
        });
        Self { over, work: Some(work) }
    }
}

impl Drop for Beat {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        if let Some(work) = self.work.take() {
            let _ = work.join();
        }
    }
}

/// A running capture: the frames, the sound and the hooks. Both a recording and a replay are one of these.
pub struct Capture {
    /// One for each monitor, or the one of an app.
    lines: Vec<Arc<Mutex<Line>>>,
    /// How many pictures a second Windows is asked for.
    rate: Arc<AtomicU32>,
    pipeline: Shared,
    app: Option<Host>,
    beat: Option<Beat>,
    sound: Option<Sound>,
    /// Only while keys or clicks are wanted.
    input: Option<Input>,
    problems: Problems,
    health: Arc<Mutex<Health>>,
}

/// How a capture ended.
struct Ended {
    length: Duration,
    problems: Vec<String>,
    marks: Vec<Duration>,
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
        writer: Arc<dyn Writer>,
        sink: impl FnOnce(&RecordPlan, Format) -> Result<Box<dyn Sink>, Error>,
    ) -> PortResult<Self> {
        let app = plan.app;
        plan.area = plan.area.even();
        let parts = if app.is_some() { Vec::new() } else { pieces(plan.area, &Desktop.monitors()) };
        if plan.area.width == 0 || plan.area.height == 0 || app.is_none() && parts.is_empty() {
            return Err(PortError::EmptyArea);
        }
        let (problems, health) = (Problems::default(), Arc::<Mutex<Health>>::default());
        let (area, scale) = (plan.area, plan.monitor.scale);
        let picture = Area { left: 0, top: 0, ..area };
        let ground = Arc::new(Mutex::new(Ground { desktop: area, picture }));
        let mixer = Mixer::new(writer, scale, plan.keys_place, plan.keys_look);
        let format =
            Format { width: area.width, height: area.height, fps: plan.fps, video_bps: plan.video_bps, sound: true };
        let sink = sink(&plan, format).map_err(|e| PortError::failed("video file", e))?;
        let (extras, fps, chosen) = (plan.extras, plan.fps, plan.microphone.clone());
        let own_keys = plan.own_keys.clone();
        let pipeline: Shared = Arc::new(Mutex::new(Pipeline {
            plan,
            arrived: Arc::default(),
            mixer,
            ground: ground.clone(),
            tracks: None,
            marks: Vec::new(),
            sink,
            extras,
            own_keys,
            screen: None,
            missing: (0..parts.len()).filter(|_| parts.len() > 1).collect(),
            drawn: Stamp::default(),
            arrow: Arrow::default(),
            pointed: None,
            fresh: false,
            shown: Instant::now(),
            pace: Pace::new(fps),
            counts: Counts::default(),
            health: health.clone(),
            last: None,
            begun: None,
            broken: false,
            born: Instant::now(),
            paused: None,
            resumed: None,
            stopped: None,
            skipped: Duration::ZERO,
            beat: Instant::now(),
        }));
        tracing::info!("begin {} x {}, {fps} fps, {extras:?}", area.width, area.height);
        let rate = Arc::new(AtomicU32::new(fps));
        let targets: Vec<_> =
            if app.is_some() { vec![None] } else { parts.into_iter().enumerate().map(Some).collect() };
        let mut lines = Vec::new();
        for piece in targets {
            // weak: the thread that begins again must not hold the file open
            let (held, ground, asked) = (Arc::downgrade(&pipeline), ground.clone(), rate.clone());
            let connect = move || {
                let Some(pipeline) = held.upgrade().filter(|pipeline| !lock(pipeline).broken) else {
                    return Err(PortError::failed("video file", "it cannot be written any more"));
                };
                connect(
                    app,
                    Flags { pipeline, ground: ground.clone(), piece },
                    asked.load(Ordering::Relaxed),
                    extras.pointer,
                )
            };
            let control = connect().inspect_err(|_| end(&lines, &problems))?;
            let line = Arc::new(Mutex::new(Line { control: Some(control), cut: false, over: false }));
            let (watched, told) = (Arc::downgrade(&line), problems.clone());
            std::thread::spawn(move || keep_alive(&watched, app, &told, connect));
            lines.push(line);
        }
        let (heard, lost, failed) = (pipeline.clone(), problems.clone(), problems.clone());
        let sound = Sound::start(
            (extras.microphone, chosen),
            extras.system_sound,
            app.filter(|app| app.own_sound).map(|app| app.process),
            move |microphone, system, samples| {
                if let Err(error) = lock(&heard).sound(microphone, system, samples) {
                    lost.note(format!("sound was lost: {error}"));
                }
            },
            move |problem| failed.note(problem),
        );
        let arrived = lock(&pipeline).arrived.clone();
        let beat = Some(Beat::start(Arc::downgrade(&pipeline), arrived, fps));
        let mut capture = Self { lines, rate, pipeline, app, beat, sound: Some(sound), input: None, problems, health };
        capture.follow_input();
        Ok(capture)
    }

    /// Listens to keys and clicks for as long as something of them is wanted, and not a moment longer. A recording that is edited
    /// afterwards always wants the clicks. Without them the recording goes on, and the person is told.
    fn follow_input(&mut self) {
        let wanted = {
            let pipeline = lock(&self.pipeline);
            pipeline.tracks.is_some() || pipeline.extras.keys || pipeline.extras.clicks
        };
        if !wanted {
            self.input = None;
        } else if self.input.is_none() {
            match listen(self.app, Arc::downgrade(&self.pipeline)) {
                Ok(input) => self.input = Some(input),
                Err(error) => self.problems.note(error.to_string()),
            }
        }
    }

    /// Fewer pictures are taken from what comes. For more of them Windows has to be asked anew: the line is cut, and whoever
    /// keeps it alive connects it again.
    fn change_rate(&self, fps: u32) {
        lock(&self.pipeline).pace = Pace::new(fps);
        if self.rate.fetch_max(fps, Ordering::Relaxed) >= fps {
            return;
        }
        for line in &self.lines {
            let control = {
                let mut line = lock(line);
                line.cut = true;
                line.control.take()
            };
            std::thread::spawn(move || {
                if let Some(Err(error)) = control.map(Control::stop) {
                    tracing::warn!("the capture ended badly for another rate: {error}");
                }
            });
        }
    }

    /// Whether no picture will come any more, from no monitor: the part of one that was unplugged stays as it was.
    /// While a new capture is being made nobody waits for it: it is not over.
    fn is_over(&self) -> bool {
        self.lines.iter().all(|line| line.try_lock().is_ok_and(|line| line.over))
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
        tracing::info!("no picture has come yet");
        app.is_some()
    }

    fn stop(mut self) -> Ended {
        drop(self.beat.take());
        {
            let mut pipeline = lock(&self.pipeline);
            // a fault is remembered there, and told below
            let _ = pipeline.go_on();
            // to end the sound and the captures takes a moment, which would be seen as a picture that stands still
            pipeline.stopped = Some(Instant::now());
        }
        drop(self.sound.take());
        drop(self.input.take());
        end(&self.lines, &self.problems);
        let mut pipeline = lock(&self.pipeline);
        pipeline.counts.told = None;
        let age = pipeline.born.elapsed();
        pipeline.counts.tell(age);
        let empty = pipeline.last.is_none();
        let fault = pipeline.close().err();
        if let Some(tracks) = pipeline.tracks.take() {
            for problem in tracks.close() {
                self.problems.note(problem);
            }
        }
        let marks = pipeline.marks.iter().map(|at| Duration::from_nanos(at.unsigned_abs() * 100)).collect();
        let ticks = pipeline.last.as_ref().map_or(0, |(_, _, at)| at.unsigned_abs());
        let length = Duration::from_nanos(ticks * (1_000_000_000 / TICKS_PER_SECOND));
        Ended { length, problems: self.problems.take(), marks, empty, came: pipeline.counts.came, fault }
    }
}

/// Ends the captures for good.
fn end(lines: &[Arc<Mutex<Line>>], problems: &Problems) {
    for line in lines {
        let control = {
            let mut line = lock(line);
            line.over = true;
            line.control.take()
        };
        if let Some(Err(error)) = control.map(Control::stop) {
            problems.note(error.to_string());
        }
    }
}

/// Asks Windows for the pictures of the app, or of the monitor that is named.
fn connect(app: Option<Host>, flags: Flags, fps: u32, pointer: bool) -> PortResult<Control> {
    if let Some(app) = app {
        let window = windows_capture::window::Window::from_raw_hwnd(handle(app).0);
        let refresh = window.monitor().map_or(0, |monitor| monitor.refresh_rate().unwrap_or(0));
        return begin(window, (fps, refresh), (menus(), CursorCaptureSettings::WithoutCursor), flags);
    }
    let Some((_, piece)) = flags.piece else { return Err(PortError::EmptyArea) };
    let monitor = windows_capture::monitor::Monitor::from_raw_hmonitor(piece.monitor.id as *mut _);
    let refresh = monitor.refresh_rate().unwrap_or(0);
    let pointer = if pointer { CursorCaptureSettings::WithCursor } else { CursorCaptureSettings::WithoutCursor };
    begin(monitor, (fps, refresh), (SecondaryWindowSettings::Default, pointer), flags)
}

fn begin<T: TryInto<GraphicsCaptureItemType> + Send + 'static>(
    item: T,
    (fps, refresh): (u32, u32),
    (others, pointer): (SecondaryWindowSettings, CursorCaptureSettings),
    flags: Flags,
) -> PortResult<Control> {
    let settings = Settings::new(
        item,
        pointer,
        border(),
        others,
        pace(fps, refresh),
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
pub fn shows_menus() -> bool {
    GraphicsCaptureApi::is_secondary_windows_supported().unwrap_or(false)
}

fn menus() -> SecondaryWindowSettings {
    if shows_menus() {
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

fn pace(fps: u32, refresh: u32) -> MinimumUpdateIntervalSettings {
    if GraphicsCaptureApi::is_minimum_update_interval_supported().unwrap_or(false) {
        MinimumUpdateIntervalSettings::Custom(between(fps, refresh))
    } else {
        MinimumUpdateIntervalSettings::Default
    }
}

/// Records with the capture and the encoder of Windows.
pub struct WindowsRecorder {
    writer: Arc<dyn Writer>,
}

impl WindowsRecorder {
    pub fn new(writer: Arc<dyn Writer>) -> Self {
        crate::replay::forget_old();
        crate::hide::bring_back_lost();
        Self { writer }
    }

    /// Begins, and comes back when there are pictures.
    fn begin(&self, plan: &RecordPlan, writing: &Path, raw: bool) -> PortResult<Capture> {
        let at = writing.to_owned();
        let sink = move |_: &RecordPlan, format| Ok(Box::new(SingleFile::new(format, at)?) as Box<dyn Sink>);
        let mut capture = Capture::start(plan.clone(), self.writer.clone(), sink)?;
        if raw {
            let folder = writing.parent().unwrap_or(Path::new("."));
            let tracks = Tracks::new(folder, plan.extras.microphone, plan.extras.system_sound);
            let tracks = tracks.map_err(|e| PortError::failed("sound file", e))?;
            lock(&capture.pipeline).tracks = Some(tracks);
            capture.follow_input();
        }
        if capture.begins(plan.app) {
            return Ok(capture);
        }
        let why = capture.stop().problems.join(". ");
        tracing::warn!("Windows sent no first picture: {why}");
        Err(PortError::failed("screen capture", format!("Windows sent no picture. {why}")))
    }

    fn take(&self, plan: &RecordPlan, writing: PathBuf, path: PathBuf, raw: bool) -> PortResult<Box<dyn Take>> {
        let app = plan.app;
        match self.begin(plan, &writing, raw) {
            Ok(capture) => {
                let sight = Arc::<Mutex<Sight>>::default();
                look_after(Arc::downgrade(&capture.health), writing.clone(), app, sight.clone());
                let scale = plan.monitor.scale;
                Ok(Box::new(WindowsTake { capture, app, sight, writing, path, raw, scale, _awake: Awake::hold() }))
            }
            Err(error) => {
                let _ = std::fs::remove_file(&writing);
                Err(error)
            }
        }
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
        self.take(&plan, writing, path, false)
    }

    fn start_to_edit(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        let folder = plan.path.clone();
        std::fs::create_dir_all(&folder).map_err(|e| PortError::failed("folder", e))?;
        let taken = self.take(&plan, folder.join(format!("{UNFINISHED}{SCREEN}")), folder.join(SCREEN), true);
        if taken.is_err() {
            let _ = std::fs::remove_dir_all(&folder);
        }
        taken
    }

    fn keep(&self, plan: RecordPlan, keep: Duration) -> PortResult<Box<dyn Replay>> {
        let rolling = Rolling::new(keep).map_err(|e| PortError::failed("folder", e))?;
        let parts = rolling.parts();
        let capture =
            Capture::start(plan, self.writer.clone(), move |_, format| Ok(Box::new(rolling.with_format(format))))?;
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
        let (mut disk_seen, mut unheard): (Option<Instant>, bool) = (None, false);
        while let Some(health) = health.upgrade() {
            if let Some(app) = app {
                let unseen = follow_sight(app, &mut lock(&sight));
                lock(&health).hidden = unseen;
            }
            if std::mem::replace(&mut unheard, front_is_out_of_reach()) != unheard {
                tracing::info!(unheard, "another program came to the front; one with more rights is not heard");
                lock(&health).unheard = unheard;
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
                tracing::warn!("the app cannot be put away: {error}");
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
    /// The parts are edited afterwards.
    raw: bool,
    /// How large everything is drawn on the monitor.
    scale: f32,
    _awake: Awake,
}

/// The folder of a recording that is edited afterwards, with its project written; else the video itself.
fn made(
    path: PathBuf,
    raw: bool,
    (width, height, fps): (u32, u32, u32),
    scale: f32,
    length: Duration,
) -> PortResult<PathBuf> {
    if !raw {
        return Ok(path);
    }
    let folder = path.parent().map_or_default(Path::to_owned);
    let project = Project {
        scale: Some(f64::from(scale)),
        ..Project::new(width, height, fps, arrodes_core::project::millis(length))
    };
    let text = serde_json::to_string_pretty(&project).map_err(|e| PortError::failed("project", e))?;
    std::fs::write(Project::file(&folder), text).map_err(|e| PortError::failed("project", e))?;
    Ok(folder)
}

impl Take for WindowsTake {
    fn pause(&mut self, paused: bool) {
        lock(&self.capture.pipeline).pause(paused);
    }

    fn switch(&mut self, extras: Extras) {
        {
            let mut pipeline = lock(&self.capture.pipeline);
            pipeline.extras = extras;
            let begun = pipeline.tracks.as_mut().map(|tracks| tracks.hear(extras.microphone, extras.system_sound));
            if let Some(Err(error)) = begun {
                self.capture.problems.note(format!("sound file: {error}"));
            }
        }
        self.capture.follow_input();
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

    fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>) {
        lock(&self.capture.pipeline).mixer.draw_over(drawing);
    }

    fn mark(&mut self) {
        lock(&self.capture.pipeline).mark();
    }

    fn keys(&self) -> Option<String> {
        let pipeline = lock(&self.capture.pipeline);
        pipeline.mixer.shown_keys().filter(|_| pipeline.extras.keys).map(str::to_owned)
    }

    fn style_keys(&mut self, style: KeysStyle) {
        lock(&self.capture.pipeline).mixer.style_keys(style);
    }

    fn change_rate(&mut self, fps: u32) {
        self.capture.change_rate(fps);
    }

    fn change_microphone(&mut self, id: Option<String>) {
        if let Some(sound) = &self.capture.sound {
            sound.change_microphone(id);
        }
    }

    fn show_face(&mut self, face: Option<Face>) {
        lock(&self.capture.pipeline).show_face(face);
    }

    fn health(&self) -> Health {
        let voice_lost = self.capture.sound.as_ref().is_some_and(Sound::voice_lost);
        Health { voice_lost, ..*lock(&self.capture.health) }
    }

    fn finish(self: Box<Self>) -> PortResult<Report> {
        let Self { capture, sight, writing, path, raw, scale, .. } = *self;
        let about = {
            let plan = &lock(&capture.pipeline).plan;
            // the highest there was: it can be changed while it records
            (plan.area.width, plan.area.height, capture.rate.load(Ordering::Relaxed))
        };
        let Ended { length, mut problems, marks, empty, came, fault } = capture.stop();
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
            tracing::warn!("{why}");
            return Err(PortError::failed("screen capture", why));
        }
        let second = second_of(&writing);
        if second.is_file() {
            // two encoders have written it, so it cannot simply be copied together
            let parts = [writing.clone(), second];
            if let Err(error) = crate::films::join(&parts, Duration::ZERO, &path) {
                // the first encoder wrote nothing that can be read; the second one has the rest, and is whole
                tracing::warn!("the two parts cannot be joined: {error}");
                let _ = std::fs::remove_file(&path);
                std::fs::rename(&parts[1], &path).map_err(|e| PortError::failed("video file", e))?;
            }
            for part in parts {
                let _ = std::fs::remove_file(part);
            }
            return Ok(Report { path: made(path, raw, about, scale, length)?, length, marks, problems });
        }
        match (media::copy(&[&writing], &path), &fault) {
            (Ok(_), _) => {
                let _ = std::fs::remove_file(&writing);
            }
            (Err(error), None) => {
                // whole, only in fragments, which most programs play as well
                tracing::warn!("the video stays in fragments: {error}");
                let _ = std::fs::remove_file(&path);
                std::fs::rename(&writing, &path).map_err(|e| PortError::failed("video file", e))?;
            }
            // nothing is thrown away: the next start of the app tries it once more
            (Err(_), Some(fault)) => return Err(PortError::failed("video file", fault)),
        }
        problems.extend(fault.map(|fault| format!("the video ends early: {fault}")));
        Ok(Report { path: made(path, raw, about, scale, length)?, length, marks, problems })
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
        Ok(Report { path: to.to_owned(), length, marks: Vec::new(), problems })
    }
}

impl Drop for WindowsReplay {
    fn drop(&mut self) {
        if let Some(capture) = self.capture.take() {
            let _ = capture.stop();
        }
    }
}
