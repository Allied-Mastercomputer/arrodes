//! Records a monitor or a window that the person picks in the dialog of the desktop. The frames of `PipeWire` go to one
//! thread, which draws keys and the webcam into the newest one at a steady rate and hands it to the encoder with a time
//! of its own.
//!
//! Stamping the frames here, and not taking the times of the portal, avoids the faults others report with its streams:
//! a time that stands still or is zero after a pause, and a still screen that sends no frames. A pause keeps the
//! pipeline running and leaves the paused time out of both picture and sound.

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::os::fd::{AsFd, IntoRawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arrodes_common::mixer::{Heard as Seen, Mixer, Stamp};
use arrodes_common::Folders;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::Face;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::health::Health;
use arrodes_core::library::UNFINISHED;
use arrodes_core::port::{Extras, PortError, PortResult, RecordPlan, Recorder, Replay, Report, Take};
use arrodes_core::project::{self, Event, Happening, Project};
use arrodes_core::repository::LibraryRepository;
use arrodes_core::settings::KeysStyle;
use arrodes_core::typed::Typed;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use crate::input::{Heard, Input};
use crate::media::{self, Fault, Line};
use crate::portal::{self, Cast};
use crate::replay::Rolling;
use crate::sound;

/// How long the first picture may take once the person has chosen.
const FIRST: Duration = Duration::from_secs(5);
/// A still screen is written again after so long: oftener would only keep the machine busy.
const STILL: Duration = Duration::from_millis(100);
/// How often the disk is looked at.
const DISK: Duration = Duration::from_secs(2);
/// How long the end of a file may take.
const END: Duration = Duration::from_secs(30);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The problems of a recording, each kept once however often it comes back.
#[derive(Clone, Default)]
struct Problems(Arc<Mutex<Vec<String>>>);

impl Problems {
    fn note(&self, problem: impl Into<String>) {
        let (problem, mut all) = (problem.into(), lock(&self.0));
        if !all.contains(&problem) {
            arrodes_core::log::note(&problem);
            all.push(problem);
        }
    }
}

/// A microphone by its name in the sound server; `None` is the usual one.
struct Chosen(Option<String>);

/// What the interface switches while the recording runs, and what the recording tells back.
struct Shared {
    extras: Mutex<Extras>,
    paused: AtomicBool,
    /// When the pause that goes on began.
    since: Mutex<Option<Instant>>,
    stop: AtomicBool,
    ended: AtomicBool,
    /// Nanoseconds left out of the video so far: the time before its first picture, and the pauses.
    skipped: AtomicU64,
    /// Whether the first picture is in the video; sound before it is left out.
    begun: AtomicBool,
    /// How many pictures a second are written from now on.
    fps: AtomicU32,
    /// The microphone the person has just chosen.
    microphone: Mutex<Option<Chosen>>,
    /// The microphone gives nothing, as after it was unplugged.
    voice_lost: AtomicBool,
    due: AtomicU64,
    lost: AtomicU64,
    /// The time the video has reached, in nanoseconds.
    time: AtomicU64,
    /// Lays the drawing, the face and the keys over the video.
    mixer: Mutex<Mixer>,
    face: Mutex<Option<Face>>,
    /// The moments the person marked.
    marks: Mutex<Vec<Duration>>,
    /// Where what happens is written, for a recording that is edited.
    events: Mutex<Option<File>>,
}

impl Shared {
    fn now(&self) -> Duration {
        Duration::from_nanos(self.time.load(Ordering::Relaxed))
    }

    /// Begins or ends a pause. How long it was is counted before anything passes again: sound that came through in between
    /// would still carry the times of before the pause.
    fn pause(&self, paused: bool) {
        let mut since = lock(&self.since);
        match (paused, *since) {
            (true, None) => {
                *since = Some(Instant::now());
                self.paused.store(true, Ordering::Relaxed);
                lock(&self.mixer).forget();
            }
            (false, Some(began)) => {
                // a pause before the first picture is left out with all else before it
                if self.begun.load(Ordering::Relaxed) {
                    let out = u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX);
                    self.skipped.fetch_add(out, Ordering::Relaxed);
                }
                *since = None;
                self.paused.store(false, Ordering::Relaxed);
            }
            _ => {}
        }
    }

    fn happened(&self, what: Happening) {
        if self.paused.load(Ordering::Relaxed) {
            return;
        }
        if let Some(file) = lock(&self.events).as_mut() {
            let event = Event { at: project::millis(self.now()), what };
            // a line that cannot be written is lost alone
            let written = serde_json::to_string(&event).map(|line| writeln!(file, "{line}"));
            if let Ok(Err(error)) = written {
                arrodes_core::log::note(format_args!("an event is not kept: {error}"));
            }
        }
    }
}

/// The stream of the portal, from which the newest frame is taken.
struct Source {
    line: Line,
    newest: Arc<Mutex<Option<Bitmap>>>,
    /// How many frames have come: a still screen sends none.
    frames: Arc<AtomicU64>,
    /// Held, not read: the stream lasts as long as the session of the portal.
    _cast: Cast,
}

impl Source {
    fn open(cast: Cast) -> Result<Self, Fault> {
        let fd = cast.remote.as_fd().try_clone_to_owned().map_err(Fault::of)?.into_raw_fd();
        let line = Line::new(&format!(
            "pipewiresrc fd={fd} path={} do-timestamp=true always-copy=true ! videoconvert ! video/x-raw,format=BGRx ! appsink name=frames max-buffers=1 drop=true sync=false",
            cast.node
        ))?;
        let newest = Arc::<Mutex<Option<Bitmap>>>::default();
        let keep = newest.clone();
        let frames = Arc::<AtomicU64>::default();
        let came = frames.clone();
        let callbacks = gst_app::AppSinkCallbacks::builder().new_sample(move |sink| {
            let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
            if let Some(frame) = media::picture(&sample) {
                *lock(&keep) = Some(frame);
                came.fetch_add(1, Ordering::Relaxed);
            }
            Ok(gst::FlowSuccess::Ok)
        });
        line.sink("frames")?.set_callbacks(callbacks.build());
        line.state(gst::State::Playing)?;
        Ok(Self { line, newest, frames, _cast: cast })
    }

    fn first(&self) -> Result<(u32, u32), Fault> {
        let begun = Instant::now();
        while begun.elapsed() < FIRST {
            if let Some(frame) = lock(&self.newest).as_ref() {
                return Ok((frame.width(), frame.height()));
            }
            if let Some(fault) = self.line.fault() {
                return Err(fault);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(Fault::of("the desktop sent no picture"))
    }

    /// Whether the desktop has ended the cast, as when the person stops sharing.
    fn is_over(&self) -> bool {
        self.line.0.bus().and_then(|bus| bus.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos])).is_some()
    }
}

/// Which part of a frame is the video. A region is given in desktop pixels of the monitor of the plan.
fn part_of(plan: &RecordPlan, frame: (u32, u32)) -> Option<Area> {
    let whole = Area { left: 0, top: 0, width: frame.0, height: frame.1 };
    let monitor = plan.monitor.area;
    if plan.area == monitor || plan.app.is_some() {
        return Some(whole.even());
    }
    let along = |at: i64, shown: u32, long: u32| at * i64::from(shown) / i64::from(long.max(1));
    let left = along(i64::from(plan.area.left - monitor.left), frame.0, monitor.width);
    let top = along(i64::from(plan.area.top - monitor.top), frame.1, monitor.height);
    let width = along(i64::from(plan.area.width), frame.0, monitor.width);
    let height = along(i64::from(plan.area.height), frame.1, monitor.height);
    Area {
        left: i32::try_from(left).ok()?,
        top: i32::try_from(top).ok()?,
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
    }
    .within(whole)
    .map(Area::even)
    .filter(|part| part.width > 0 && part.height > 0)
}

/// Where the encoded video goes.
pub enum Target<'a> {
    /// One file, in fragments, so that it can be read up to where it was cut off.
    File(&'a Path),
    /// Short files of which the newest are kept.
    Parts(&'a Rolling),
    /// A folder of parts that are edited later: the picture without anything drawn into it, and each sound by itself.
    /// The second path is that of the picture until it is whole.
    Folder(&'a Path, &'a Path),
}

/// A muxer that writes an MP4 in fragments to the file of the sink named `name`.
fn fragments(mux: &str, name: &str) -> String {
    format!("mp4mux name={mux} fragment-duration=1000 ! filesink name={name}")
}

/// A sound card that has just opened its microphone gives a voltage that is off and settles for a second or two, which is
/// heard as a loud thump. A filter that lets nothing below the range of hearing through takes it out.
fn steady(name: &str) -> &'static str {
    if name == "microphone" {
        "audiocheblimit name=steady mode=high-pass cutoff=40 ! audioconvert ! "
    } else {
        ""
    }
}

/// How long the microphone is silent after it is opened: the filter still passes the first jump of that voltage.
const OPENING: gst::ClockTime = gst::ClockTime::from_mseconds(100);

/// Silences what comes first out of the filter of the microphone. It is made silent and not left out, so that sound and
/// picture stay in step.
fn hush(line: &Line) {
    let Some(pad) = line.0.by_name("steady").and_then(|element| element.static_pad("src")) else { return };
    let first = Mutex::new(None);
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        let Some(buffer) = info.buffer_mut() else { return gst::PadProbeReturn::Ok };
        let Some(time) = buffer.pts() else { return gst::PadProbeReturn::Ok };
        if time < *lock(&first).get_or_insert(time) + OPENING {
            if let Ok(mut samples) = buffer.make_mut().map_writable() {
                samples.fill(0);
            }
        }
        gst::PadProbeReturn::Ok
    });
}

/// Leaves a pause out of the sound that passes the element `name`.
fn skip_pauses(line: &Line, name: &str, shared: &Arc<Shared>) {
    if let Some(pad) = line.0.by_name(name).and_then(|element| element.static_pad("src")) {
        let shared = shared.clone();
        pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            if shared.paused.load(Ordering::Relaxed) || !shared.begun.load(Ordering::Relaxed) {
                return gst::PadProbeReturn::Drop;
            }
            if let Some(buffer) = info.buffer_mut() {
                let skipped = gst::ClockTime::from_nseconds(shared.skipped.load(Ordering::Relaxed));
                let buffer = buffer.make_mut();
                buffer.set_pts(buffer.pts().map(|time| time.saturating_sub(skipped)));
            }
            gst::PadProbeReturn::Ok
        });
    }
}

/// The encoder with its sound, fed by the thread that draws.
struct Sink {
    line: Line,
    video: gst_app::AppSrc,
}

impl Sink {
    fn open(
        plan: &RecordPlan,
        size: (u32, u32),
        target: &Target<'_>,
        shared: &Arc<Shared>,
        problems: &Problems,
    ) -> Result<Self, Fault> {
        let encoder = media::video_encoder(size.0, size.1, plan.fps, u64::from(plan.video_bps))?;
        let (mux, video_pad) = match target {
            Target::File(_) | Target::Folder(..) => (fragments("mux", "file"), "mux."),
            Target::Parts(_) => {
                ("splitmuxsink name=mux muxer-factory=mp4mux send-keyframe-requests=true".to_owned(), "mux.video")
            }
        };
        let mut description = format!(
            "{mux} appsrc name=video is-live=true format=time ! queue max-size-buffers=4 leaky=downstream ! {encoder} ! {video_pad}"
        );
        let mut sounds = Vec::new();
        let chosen = plan.microphone.as_deref().filter(|id| sound::problem_of(sound::MICROPHONE, Some(id)).is_none());
        for (name, source, device) in
            [("microphone", sound::MICROPHONE, chosen), ("system", sound::SYSTEM, Some(sound::MONITOR))]
        {
            match sound::problem_of(source, device) {
                None => sounds.push((name, source, device)),
                Some(why) => problems.note(format!("{name} sound cannot be recorded: {why}")),
            }
        }
        let raw = "audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2";
        if !sounds.is_empty() {
            let audio = media::audio_encoder()?;
            if let Target::Folder(..) = target {
                for (name, source, _) in &sounds {
                    let file = fragments(&format!("mux_{name}"), &format!("file_{name}"));
                    let steady = steady(name);
                    // writing to a text cannot fail
                    let _ = write!(
                        description,
                        " {file} {source} name=from_{name} ! {raw} ! {steady}identity name=timed_{name} ! {audio} ! queue ! mux_{name}."
                    );
                }
            } else {
                let pad = if matches!(target, Target::Parts(_)) { "mux.audio_%u" } else { "mux." };
                let _ = write!(
                    description,
                    " audiomixer name=mix ! audioconvert ! identity name=timed ! {audio} ! queue ! {pad}"
                );
                for (name, source, _) in &sounds {
                    let steady = steady(name);
                    let _ = write!(
                        description,
                        " {source} name=from_{name} ! {raw} ! {steady}volume name={name} ! queue ! mix."
                    );
                }
            }
        }
        let line = Line::new(&description)?;
        for (name, _, device) in &sounds {
            if let Some(device) = device {
                line.set(&format!("from_{name}"), "device", device)?;
            }
        }
        match target {
            Target::File(path) => line.at("file", path)?,
            Target::Parts(rolling) => rolling.set_up(&line, &line.element("mux")?)?,
            Target::Folder(folder, screen) => {
                line.at("file", screen)?;
                for (name, ..) in &sounds {
                    let part = if *name == "microphone" { project::MICROPHONE } else { project::SYSTEM };
                    line.at(&format!("file_{name}"), &folder.join(part))?;
                    skip_pauses(&line, &format!("timed_{name}"), shared);
                }
            }
        }
        hush(&line);
        skip_pauses(&line, "timed", shared);
        let video = line.source("video")?;
        video.set_caps(Some(&media::raw_caps(size.0, size.1, plan.fps)));
        line.state(gst::State::Playing)?;
        Ok(Self { line, video })
    }

    fn switch(&self, extras: Extras) {
        for (name, on) in [("microphone", extras.microphone), ("system", extras.system_sound)] {
            if let Some(volume) = self.line.0.by_name(name) {
                volume.set_property("mute", !on);
            }
        }
    }

    /// Goes on with another microphone, after a gap of a moment. `None` is the one the system uses.
    fn listen_to(&self, device: Option<&str>) -> bool {
        let Some(source) = self.line.0.by_name("from_microphone") else { return false };
        let _ = source.set_state(gst::State::Null);
        source.set_property("device", device);
        source.sync_state_with_parent().is_ok()
    }

    fn close(&self) -> Result<(), Fault> {
        self.line.0.send_event(gst::event::Eos::new());
        self.line.wait_for_end(END)
    }
}

/// The camera of a recording that is edited, in a file of its own with the times of the screen.
struct FaceFile {
    line: Line,
    video: gst_app::AppSrc,
    size: (u32, u32),
    fps: u32,
}

impl FaceFile {
    fn open(path: &Path, size: (u32, u32), fps: u32) -> Result<Self, Fault> {
        let bps = u64::from(arrodes_core::health::bits_per_second(size.0, size.1, fps));
        let encoder = media::video_encoder(size.0, size.1, fps, bps)?;
        let line = Line::new(&format!(
            "{} appsrc name=video is-live=true format=time ! queue max-size-buffers=4 leaky=downstream ! {encoder} ! mux.",
            fragments("mux", "file")
        ))?;
        line.at("file", path)?;
        let video = line.source("video")?;
        video.set_caps(Some(&media::raw_caps(size.0, size.1, fps)));
        line.state(gst::State::Playing)?;
        Ok(Self { line, video, size, fps })
    }

    fn push(&self, picture: &Bitmap, time: gst::ClockTime) -> Result<(), Fault> {
        // an encoder takes even sides, and the camera keeps the size it began with
        let picture = if (picture.width(), picture.height()) == self.size {
            picture.bgra().to_vec()
        } else {
            picture.scaled(self.size.0, self.size.1).into_bgra()
        };
        push(&self.video, picture, time, Duration::from_secs(1) / self.fps.max(1))
    }

    fn close(&self) -> Result<(), Fault> {
        self.line.0.send_event(gst::event::Eos::new());
        self.line.wait_for_end(END)
    }
}

fn push(to: &gst_app::AppSrc, pixels: Vec<u8>, time: gst::ClockTime, length: Duration) -> Result<(), Fault> {
    let mut buffer = gst::Buffer::from_mut_slice(pixels);
    if let Some(buffer) = buffer.get_mut() {
        buffer.set_pts(time);
        buffer.set_duration(media::clock(length));
    }
    to.push_buffer(buffer).map(drop).map_err(Fault::of)
}

/// The thread that draws: at every beat of the video it writes the newest frame, also when the screen stands still.
struct Drawer {
    source: Source,
    sink: Sink,
    /// The folder of a recording that is edited; nothing is drawn into its picture.
    folder: Option<PathBuf>,
    face_file: Option<FaceFile>,
    shared: Arc<Shared>,
    problems: Problems,
    part: Area,
    size: (u32, u32),
    fps: u32,
    /// What the picture written last was made of, and when.
    written: Option<(u64, Stamp, Instant)>,
}

impl Drawer {
    /// Returns the length of the video.
    fn run(mut self) -> Result<Duration, Fault> {
        let born = self.sink.line.0.current_running_time();
        let mut next = Instant::now();
        let mut last = gst::ClockTime::ZERO;
        while !self.shared.stop.load(Ordering::Relaxed) {
            self.fps = self.shared.fps.load(Ordering::Relaxed).max(1);
            let beat = Duration::from_secs(1) / self.fps;
            next += beat;
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            // after the machine slept the beats are not made up
            if next.elapsed() > Duration::from_secs(1) {
                next = Instant::now();
            }
            if self.source.is_over() {
                self.shared.ended.store(true, Ordering::Relaxed);
                break;
            }
            if let Some((from, fault)) = self.sink.line.fault_of() {
                // a microphone that goes away does not end the recording: the usual one is taken
                if from != "from_microphone" {
                    self.shared.ended.store(true, Ordering::Relaxed);
                    return Err(fault);
                }
                self.problems.note(format!("microphone: {fault}"));
                let taken = self.sink.listen_to(None);
                self.shared.voice_lost.store(!taken, Ordering::Relaxed);
            }
            if let Some(Chosen(chosen)) = lock(&self.shared.microphone).take() {
                let taken = self.sink.listen_to(chosen.as_deref());
                self.shared.voice_lost.store(!taken, Ordering::Relaxed);
            }
            let extras = *lock(&self.shared.extras);
            self.sink.switch(extras);
            if self.shared.paused.load(Ordering::Relaxed) {
                continue;
            }
            let seen = (self.source.frames.load(Ordering::Relaxed), lock(&self.shared.mixer).stamp(extras));
            let still = self.written.is_some_and(|(frames, stamp, at)| (frames, stamp) == seen && at.elapsed() < STILL);
            // the camera of a recording that is edited moves in a file of its own, over a screen that may stand still
            if still && (self.folder.is_none() || lock(&self.shared.face).is_none()) {
                continue;
            }
            let Some(mut frame) = self.frame() else { continue };
            self.written = Some((seen.0, seen.1, Instant::now()));
            // the parts that are edited afterwards have nothing laid over them
            if self.folder.is_none() {
                // Wayland tells no place of the pointer, so no click has one
                lock(&self.shared.mixer).mix(&mut frame, extras, |_| None);
            }
            self.shared.due.fetch_add(1, Ordering::Relaxed);
            // the encoder is more than a few frames behind: the queue will drop one
            if self.sink.video.current_level_bytes() > u64::from(self.size.0) * u64::from(self.size.1) * 8 {
                self.shared.lost.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let Some(now) = self.sink.line.0.current_running_time().or(born) else { continue };
            let skipped = gst::ClockTime::from_nseconds(self.shared.skipped.load(Ordering::Relaxed));
            let time = if self.shared.begun.load(Ordering::Relaxed) {
                now.saturating_sub(skipped).max(last + gst::ClockTime::from_nseconds(1))
            } else {
                // the video, its sound and what happens begin with the first picture
                self.shared.skipped.store(now.nseconds(), Ordering::Relaxed);
                self.shared.begun.store(true, Ordering::Relaxed);
                gst::ClockTime::ZERO
            };
            push(&self.sink.video, frame.into_bgra(), time, beat)?;
            self.shared.time.store(time.nseconds(), Ordering::Relaxed);
            self.keep_face(time);
            last = time;
        }
        self.sink.close()?;
        if let Some(Err(fault)) = self.face_file.take().map(|file| file.close()) {
            self.problems.note(format!("the camera's video is not complete: {fault}"));
        }
        Ok(Duration::from_nanos(last.nseconds()))
    }

    /// The wanted part of the newest frame, in the size of the video. A window that changed its size is drawn as large as
    /// it fits, in the middle.
    fn frame(&self) -> Option<Bitmap> {
        let newest = lock(&self.source.newest);
        let frame = newest.as_ref()?;
        if (frame.width(), frame.height()) == (self.size.0, self.size.1) {
            return Some(frame.clone());
        }
        let part = self.part.within(frame.bounds()).and_then(|part| frame.crop(part))?;
        if (part.width(), part.height()) == self.size {
            return Some(part);
        }
        let part = part.fitted(self.size.0, self.size.1);
        let mut picture = Bitmap::filled(self.size.0, self.size.1, [0, 0, 0, 255]);
        let middle = |all: u32, one: u32| (all.saturating_sub(one) / 2).cast_signed();
        picture.put(&part, middle(self.size.0, part.width()), middle(self.size.1, part.height()));
        Some(picture)
    }

    /// Writes the camera of a recording that is edited into its own file, begun with its first picture.
    fn keep_face(&mut self, time: gst::ClockTime) {
        let Some(folder) = &self.folder else { return };
        let newest = lock(&self.shared.face).as_ref().and_then(|face| face.camera.newest());
        let Some((_, picture)) = newest else { return };
        if self.face_file.is_none() {
            let size = (picture.width() & !1, picture.height() & !1);
            // a camera that comes late is seen from the beginning with its first picture
            let opened = FaceFile::open(&folder.join(project::CAMERA), size, self.fps).and_then(|file| {
                if time > gst::ClockTime::ZERO {
                    file.push(&picture, gst::ClockTime::ZERO)?;
                }
                Ok(file)
            });
            match opened {
                Ok(file) => self.face_file = Some(file),
                Err(fault) => return self.problems.note(format!("the camera cannot be recorded: {fault}")),
            }
        }
        if let Some(Err(fault)) = self.face_file.as_ref().map(|file| file.push(&picture, time)) {
            self.problems.note(format!("the camera cannot be recorded: {fault}"));
        }
    }
}

/// Hands the keys that are pressed to the video and to its list of what was done.
fn listen(shared: Arc<Shared>) -> PortResult<Input> {
    let typed = Mutex::new(Typed::default());
    Input::listen(move |event| {
        // nothing typed during a pause or while keys are not wanted may show up later: it may be a password
        if shared.paused.load(Ordering::Relaxed) || !lock(&shared.extras).keys {
            return;
        }
        if let Heard::Keys { press, .. } = event {
            if lock(&shared.mixer).takes(&press) {
                let mut typed = lock(&typed);
                typed.press(&press, Instant::now());
                shared.happened(Happening::Keys { shown: typed.shown().to_owned() });
            }
            lock(&shared.mixer).hear(Seen::Keys(press));
        }
    })
}

/// A running capture: the frames, the sound and the keys. Both a recording and a replay are one of these.
pub struct Capture {
    /// The size of the video.
    size: (u32, u32),
    shared: Arc<Shared>,
    drawer: Option<JoinHandle<Result<Duration, Fault>>>,
    input: Option<Input>,
    problems: Problems,
    /// The muxer, which a replay asks to begin a new file.
    pub mux: Option<gst::Element>,
}

impl Capture {
    fn start(plan: &RecordPlan, writer: Arc<dyn Writer>, target: &Target<'_>) -> PortResult<Self> {
        let failed = |e: Fault| PortError::failed("screen capture", e);
        let cast = portal::cast()?;
        let expected = (plan.monitor.area.left, plan.monitor.area.top);
        let elsewhere = cast.position.is_some_and(|at| (at == (0, 0)) != (expected == (0, 0)));
        let source = Source::open(cast).map_err(failed)?;
        let frame = source.first().map_err(failed)?;
        let part = part_of(plan, frame).ok_or(PortError::EmptyArea)?;
        let size = (part.width, part.height);
        let problems = Problems::default();
        if elsewhere && plan.area != plan.monitor.area {
            problems.note("another screen was chosen than the one of the region");
        }
        let shared = Arc::new(Shared {
            extras: Mutex::new(plan.extras),
            paused: AtomicBool::new(false),
            since: Mutex::default(),
            stop: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            skipped: AtomicU64::new(0),
            begun: AtomicBool::new(false),
            fps: AtomicU32::new(plan.fps),
            microphone: Mutex::default(),
            voice_lost: AtomicBool::new(false),
            due: AtomicU64::new(0),
            lost: AtomicU64::new(0),
            time: AtomicU64::new(0),
            mixer: Mutex::new(Mixer::new(writer, plan.monitor.scale, plan.keys_place, plan.keys_look)),
            face: Mutex::default(),
            marks: Mutex::default(),
            events: Mutex::default(),
        });
        let folder = match target {
            Target::Folder(folder, _) => Some(folder.to_path_buf()),
            _ => None,
        };
        if let Some(folder) = &folder {
            let events = File::create(folder.join(project::EVENTS)).map_err(|e| PortError::failed("folder", e))?;
            *lock(&shared.events) = Some(events);
        }
        let sink =
            Sink::open(plan, size, target, &shared, &problems).map_err(|e| PortError::failed("video file", e))?;
        let mux = sink.line.0.by_name("mux");
        let drawer = Drawer {
            source,
            sink,
            folder,
            face_file: None,
            shared: shared.clone(),
            problems: problems.clone(),
            part,
            size,
            fps: plan.fps,
            written: None,
        };
        arrodes_core::log::note(format_args!("begin {} x {}, {} fps, {:?}", size.0, size.1, plan.fps, plan.extras));
        let drawer = Some(std::thread::spawn(move || drawer.run()));
        let mut capture = Self { size, shared, drawer, input: None, problems, mux };
        capture.follow_input();
        Ok(capture)
    }

    /// Listens to the keys for as long as they are shown, and not a moment longer. Without the right to, the recording goes
    /// on and the person is told.
    fn follow_input(&mut self) {
        if !lock(&self.shared.extras).keys {
            self.input = None;
        } else if self.input.is_none() {
            match listen(self.shared.clone()) {
                Ok(input) => self.input = Some(input),
                Err(error) => self.problems.note(error.to_string()),
            }
        }
    }

    /// Stops and completes the file; tells how long the video is and what went wrong on the way.
    fn stop(&mut self) -> (Result<Duration, Fault>, Vec<String>) {
        drop(self.input.take());
        self.shared.stop.store(true, Ordering::Relaxed);
        let ended = self.drawer.take().map_or(Ok(Duration::ZERO), |drawer| {
            drawer.join().unwrap_or_else(|_| Err(Fault::of("the recording broke off")))
        });
        (ended, std::mem::take(&mut *lock(&self.problems.0)))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if self.drawer.is_some() {
            let _ = self.stop();
        }
    }
}

/// Records with the portal and `GStreamer`.
pub struct LinuxRecorder {
    writer: Arc<dyn Writer>,
}

impl LinuxRecorder {
    pub fn new(writer: Arc<dyn Writer>) -> Self {
        Self { writer }
    }

    fn take(
        &self,
        plan: &RecordPlan,
        target: &Target<'_>,
        writing: PathBuf,
        edited: bool,
    ) -> PortResult<Box<dyn Take>> {
        let capture = Capture::start(plan, self.writer.clone(), target)?;
        let fps = plan.fps;
        Ok(Box::new(LinuxTake { fps, edited, capture, writing, path: plan.path.clone(), disk: Mutex::default() }))
    }
}

/// The name a file has until it is whole.
fn unfinished(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{UNFINISHED}{name}"))
}

impl Recorder for LinuxRecorder {
    fn start(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        if let Some(folder) = plan.path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| PortError::failed("folder", e))?;
        }
        let writing = unfinished(&plan.path);
        self.take(&plan, &Target::File(&writing), writing.clone(), false).inspect_err(|_| {
            let _ = std::fs::remove_file(&writing);
        })
    }

    fn start_to_edit(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        std::fs::create_dir_all(&plan.path).map_err(|e| PortError::failed("folder", e))?;
        let writing = unfinished(&plan.path.join(project::SCREEN));
        self.take(&plan, &Target::Folder(&plan.path, &writing), writing.clone(), true).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&plan.path);
        })
    }

    fn keep(&self, plan: RecordPlan, keep: Duration) -> PortResult<Box<dyn Replay>> {
        let rolling = Rolling::new(keep).map_err(|e| PortError::failed("folder", e))?;
        let capture = Capture::start(&plan, self.writer.clone(), &Target::Parts(&rolling))?;
        Ok(Box::new(rolling.running(capture)))
    }
}

/// The size of the file and what is free beside it, and when they were looked up.
type Looked = Option<(Instant, u64, Option<u64>)>;

struct LinuxTake {
    fps: u32,
    /// The path is a folder of parts, not one video.
    edited: bool,
    capture: Capture,
    writing: PathBuf,
    path: PathBuf,
    disk: Mutex<Looked>,
}

impl LinuxTake {
    /// Writes what is known of a recording that is edited.
    fn keep_project(&self, length: Duration) -> PortResult<()> {
        let (width, height) = self.capture.size;
        let project = Project::new(width, height, self.fps, project::millis(length));
        let text = serde_json::to_string(&project).map_err(|e| PortError::failed("project", e))?;
        Folders.save_text(&Project::file(&self.path), &text)
    }
}

impl Take for LinuxTake {
    fn pause(&mut self, paused: bool) {
        self.capture.shared.pause(paused);
    }

    fn switch(&mut self, extras: Extras) {
        *lock(&self.capture.shared.extras) = extras;
        self.capture.follow_input();
    }

    fn has_ended(&self) -> bool {
        self.capture.shared.ended.load(Ordering::Relaxed)
    }

    fn hide_app(&mut self, _: bool) -> PortResult<()> {
        Err(PortError::Unsupported)
    }

    fn keys(&self) -> Option<String> {
        let shown = lock(&self.capture.shared.extras).keys;
        lock(&self.capture.shared.mixer).shown_keys().filter(|_| shown).map(str::to_owned)
    }

    fn style_keys(&mut self, style: KeysStyle) {
        lock(&self.capture.shared.mixer).style_keys(style);
    }

    fn change_microphone(&mut self, id: Option<String>) {
        *lock(&self.capture.shared.microphone) = Some(Chosen(id));
    }

    fn change_rate(&mut self, fps: u32) {
        self.capture.shared.fps.store(fps, Ordering::Relaxed);
    }

    fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>) {
        lock(&self.capture.shared.mixer).draw_over(drawing);
    }

    fn mark(&mut self) {
        let shared = &self.capture.shared;
        lock(&shared.marks).push(shared.now());
        shared.happened(Happening::Mark);
    }

    fn show_face(&mut self, face: Option<Face>) {
        lock(&self.capture.shared.face).clone_from(&face);
        lock(&self.capture.shared.mixer).show_face(face);
    }

    fn health(&self) -> Health {
        let mut disk = lock(&self.disk);
        let (_, bytes, free) = *disk.take().filter(|(at, ..)| at.elapsed() < DISK).get_or_insert_with(|| {
            let free = self.writing.parent().and_then(|folder| Folders.free(folder));
            (Instant::now(), Folders.size(&self.writing), free)
        });
        *disk = Some((Instant::now(), bytes, free));
        let due = self.capture.shared.due.load(Ordering::Relaxed);
        let lost = self.capture.shared.lost.load(Ordering::Relaxed);
        let voice_lost = self.capture.shared.voice_lost.load(Ordering::Relaxed);
        Health { due, lost, bytes, free, voice_lost, ..Health::default() }
    }

    fn finish(mut self: Box<Self>) -> PortResult<Report> {
        let (ended, mut problems) = self.capture.stop();
        let marks = std::mem::take(&mut *lock(&self.capture.shared.marks));
        let length = match ended {
            Ok(length) => length,
            Err(fault) if Folders.size(&self.writing) > 0 => {
                problems.push(fault.to_string());
                Duration::ZERO
            }
            Err(fault) => {
                let _ = std::fs::remove_file(&self.writing);
                return Err(PortError::failed("video file", fault));
            }
        };
        if self.edited {
            // the parts stay in fragments, which every step of the editor reads
            std::fs::rename(&self.writing, self.path.join(project::SCREEN))
                .map_err(|e| PortError::failed("video file", e))?;
            self.keep_project(length)?;
            return Ok(Report { path: self.path.clone(), length, marks, problems });
        }
        // the fragments become a plain file that every program can read; when that fails they are the video
        let length = match media::copy(&[&self.writing], &self.path) {
            Ok(copied) => {
                let _ = std::fs::remove_file(&self.writing);
                copied
            }
            Err(fault) => {
                problems.push(fault.to_string());
                std::fs::rename(&self.writing, &self.path).map_err(|e| PortError::failed("video file", e))?;
                length
            }
        };
        Ok(Report { path: self.path.clone(), length, marks, problems })
    }
}
