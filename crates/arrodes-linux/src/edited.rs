//! Reads the parts of an edited recording and writes the finished video. Each picture is put together by the cutter that
//! every system shares.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use arrodes_common::cutter::{compose, finished_size, Events, MadeFace, Seen};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::export::{ExportPlan, Format, GIF_FPS};
use arrodes_core::gifs::GifFile;
use arrodes_core::port::{PortError, PortResult};
use arrodes_core::project::{self, Clip, Edit, Project, Stretch, CAMERA, MICROPHONE};
use arrodes_core::stretch::Stretcher;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use crate::media::{self, clock, Fault, Line};

/// Samples a second of each of the two channels.
const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// Bytes of one moment of sound: 16 bits for each channel.
const MOMENT: usize = CHANNELS * 2;
/// So many moments are read at once for a clip with another speed: a tenth of a second.
const PIECE: usize = RATE as usize / 10;
/// A GIF with a larger picture gets too large to send.
const GIF_HEIGHT: u32 = 480;
/// Half a millisecond later than a moment: pictures begin at thirds of a millisecond and cuts at whole ones, so that a moment
/// never falls together with the change of a picture, where a hair decides which one is seen.
const AFTER: Duration = Duration::from_micros(500);
/// Further ahead than this it is quicker to jump than to read all that lies between.
const JUMP: Duration = Duration::from_secs(3);
/// How long a single piece of a file may take.
const PATIENCE: gst::ClockTime = gst::ClockTime::from_seconds(10);
/// How long the end of the finished file may take.
const END: Duration = Duration::from_secs(600);

fn failed(why: impl std::fmt::Display) -> PortError {
    PortError::failed("video", why)
}

/// Reads one stream of a file into the raw form that `branch` asks for, piece by piece.
struct Reading {
    line: Line,
    sink: gst_app::AppSink,
}

impl Reading {
    fn open(path: &Path, branch: &str) -> Result<Self, Fault> {
        let line =
            Line::new(&format!("uridecodebin name=in in. ! {branch} ! appsink name=out sync=false max-buffers=4"))?;
        let uri = gst::glib::filename_to_uri(path, None).map_err(Fault::of)?;
        line.element("in")?.set_property("uri", uri.as_str());
        let sink = line.sink("out")?;
        line.state(gst::State::Playing)?;
        Ok(Self { line, sink })
    }

    /// The next piece and when it begins in the file; `None` at the end.
    fn next(&self) -> Result<Option<(Duration, gst::Sample)>, Fault> {
        let Some(sample) = self.sink.try_pull_sample(PATIENCE) else {
            return match self.line.fault() {
                Some(fault) => Err(fault),
                None => Ok(None),
            };
        };
        let began = sample.buffer().and_then(gst::BufferRef::pts).unwrap_or(gst::ClockTime::ZERO);
        let segment = sample.segment().and_then(|segment| segment.downcast_ref::<gst::ClockTime>());
        let at = segment.and_then(|segment| segment.to_stream_time(began)).unwrap_or(began);
        Ok(Some((Duration::from_nanos(at.nseconds()), sample)))
    }

    fn jump(&self, to: Duration) -> Result<(), Fault> {
        self.line.settle()?;
        self.line.0.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, clock(to)).map_err(Fault::of)
    }
}

/// Reads the pictures of a video one after the other.
struct Pictures {
    reading: Reading,
    now: Option<(Duration, Bitmap)>,
    /// The one after it: until its time has come, the one before is seen.
    next: Option<(Duration, Bitmap)>,
    ended: bool,
}

impl Pictures {
    fn open(path: &Path) -> Result<Self, Fault> {
        let reading = Reading::open(path, "videoconvert ! video/x-raw,format=BGRx")?;
        Ok(Self { reading, now: None, next: None, ended: false })
    }

    fn read(&mut self) -> Result<Option<(Duration, Bitmap)>, Fault> {
        let Some((at, sample)) = self.reading.next()? else {
            self.ended = true;
            return Ok(None);
        };
        Ok(media::picture(&sample).map(|picture| (at, picture)))
    }

    /// The picture that is seen at a time, and when it begins. After the last one it stays that one.
    fn at(&mut self, wanted: Duration) -> Result<Option<(Duration, &Bitmap)>, Fault> {
        let known = self.now.as_ref().map(|(at, _)| *at);
        if known.is_some_and(|known| wanted < known || wanted > known + JUMP) {
            self.reading.jump(wanted)?;
            (self.now, self.next, self.ended) = (None, None, false);
        }
        loop {
            if self.next.is_none() && !self.ended {
                self.next = self.read()?;
            }
            let due = self.next.as_ref().is_some_and(|(at, _)| *at <= wanted || self.now.is_none());
            if due {
                self.now = self.next.take();
            } else if self.next.is_some() || self.ended {
                return Ok(self.now.as_ref().map(|(at, picture)| (*at, picture)));
            }
        }
    }
}

/// The moments of sound up to a time.
fn moments(time: Duration) -> usize {
    usize::try_from(time.as_micros() * u128::from(RATE) / 1_000_000).unwrap_or(usize::MAX)
}

/// Reads sound as samples of 16 bits, left and right.
struct Sounds {
    reading: Reading,
    /// Bytes that were read and not taken yet.
    waiting: Vec<u8>,
    ended: bool,
}

impl Sounds {
    fn open(path: &Path) -> Result<Self, Fault> {
        let branch = format!(
            "audioconvert ! audioresample ! audio/x-raw,format=S16LE,rate={RATE},channels={CHANNELS},layout=interleaved"
        );
        Ok(Self { reading: Reading::open(path, &branch)?, waiting: Vec::new(), ended: false })
    }

    fn read(&mut self) -> Result<Option<Duration>, Fault> {
        let Some((at, sample)) = self.reading.next()? else {
            self.ended = true;
            return Ok(None);
        };
        if let Some(bytes) = sample.buffer().and_then(|buffer| buffer.map_readable().ok()) {
            self.waiting.extend_from_slice(&bytes);
        }
        Ok(Some(at))
    }

    /// Goes to a time of the recording.
    fn go_to(&mut self, wanted: Duration) -> Result<(), Fault> {
        self.reading.jump(wanted)?;
        (self.waiting, self.ended) = (Vec::new(), false);
        // the reader may begin at a piece before it
        if let Some(at) = self.read()? {
            let skip = moments(wanted.saturating_sub(at)) * MOMENT;
            self.waiting.drain(..skip.min(self.waiting.len()));
        }
        Ok(())
    }

    /// So many moments of sound; silence behind the end.
    fn take(&mut self, count: usize) -> Result<Vec<i16>, Fault> {
        let wanted = count * MOMENT;
        while self.waiting.len() < wanted && !self.ended {
            self.read()?;
        }
        let rest = self.waiting.split_off(wanted.min(self.waiting.len()));
        let mut bytes = std::mem::replace(&mut self.waiting, rest);
        bytes.resize(wanted, 0);
        Ok(bytes.as_chunks::<2>().0.iter().map(|sample| i16::from_le_bytes(*sample)).collect())
    }
}

/// A time of the recording.
#[derive(Clone, Copy)]
struct Moment {
    /// In milliseconds.
    source: u64,
    /// The same exactly, for the choice of the picture.
    exact: Duration,
}

impl Moment {
    /// What is seen at a time of the finished video; `None` behind its end.
    fn seen_at(edit: &Edit, at: Duration) -> Option<Self> {
        let millis = project::millis(at);
        let (clip, source) = edit.source_at(millis)?;
        let rest = at.saturating_sub(Duration::from_millis(millis)).mul_f64(edit.clips[clip].speed.max(0.0));
        Some(Self { source, exact: Duration::from_millis(source) + rest + AFTER })
    }
}

/// All parts of one recording, open.
struct Parts {
    folder: PathBuf,
    size: (u32, u32),
    screen: Pictures,
    camera: Option<Pictures>,
    face: MadeFace,
    events: Events,
}

impl Parts {
    fn open(folder: &Path, project: &Project) -> Result<Self, Fault> {
        let (camera, screen) = (folder.join(CAMERA), project.screen(folder));
        let (_, width, height, _) = media::about(&screen)?;
        Ok(Self {
            folder: folder.to_owned(),
            size: (width, height),
            screen: Pictures::open(&screen)?,
            // a recording without its face is still worth to be edited
            camera: camera.is_file().then(|| Pictures::open(&camera)).and_then(|camera| {
                camera
                    .inspect_err(|fault| {
                        arrodes_core::log::note(format_args!("the camera's part is unreadable: {fault}"));
                    })
                    .ok()
            }),
            face: MadeFace::default(),
            events: Events::read(folder),
        })
    }

    fn picture(
        &mut self,
        project: &Project,
        moment: Moment,
        size: (u32, u32),
        writer: &dyn Writer,
    ) -> Result<Option<Bitmap>, Fault> {
        let Moment { source, exact: at } = moment;
        let camera = match &mut self.camera {
            Some(camera) => camera.at(at)?,
            None => None,
        };
        let camera = camera.map(|(began, picture)| Seen {
            picture,
            number: i64::try_from(began.as_nanos()).unwrap_or(i64::MAX),
            made: &mut self.face,
        });
        let Some((_, screen)) = self.screen.at(at)? else { return Ok(None) };
        Ok(Some(compose(screen, camera, &self.events, (&project.edit, project.scale), source, size, writer)))
    }
}

/// The recording that is edited now stays open: opening it for every picture would make the preview crawl.
static OPEN: Mutex<Option<Parts>> = Mutex::new(None);

pub fn picture(folder: &Path, project: &Project, at: Duration, height: u32, writer: &dyn Writer) -> PortResult<Bitmap> {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    if open.as_ref().is_none_or(|parts| parts.folder != folder) {
        *open = Some(Parts::open(folder, project).map_err(failed)?);
    }
    let Some(parts) = open.as_mut() else { return Err(PortError::EmptyArea) };
    let millis = project::millis(at).min(project.edit.length().saturating_sub(1));
    let moment = Moment::seen_at(&project.edit, Duration::from_millis(millis));
    let moment = moment.unwrap_or(Moment { source: 0, exact: AFTER });
    let size = finished_size(parts.size, &project.edit, height);
    parts.picture(project, moment, size, writer).map_err(failed)?.ok_or(PortError::EmptyArea)
}

/// How long a clip is heard, in moments.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "moments of a video"
)]
fn length_of(clip: &Clip) -> usize {
    (clip.source.length() as f64 / clip.speed.max(0.01) * f64::from(RATE) / 1000.0) as usize
}

/// The sound of the finished video, piece by piece.
pub struct Mix<'a> {
    project: &'a Project,
    /// Each with how loud it is, in hundredths.
    parts: Vec<(Sounds, i32)>,
    clip: usize,
    /// Moments of the clip that are still to come; `None` before it was begun.
    left: Option<usize>,
    /// For a clip with another speed, and how many recorded moments of it have not been read.
    stretcher: Option<Stretcher>,
    recorded: usize,
}

impl<'a> Mix<'a> {
    pub fn open(folder: &Path, project: &'a Project) -> Self {
        let edit = &project.edit;
        let part = |sounds: PathBuf, loud: u32| {
            let sounds = Some(sounds).filter(|path| loud > 0 && path.is_file())?;
            Some((Sounds::open(&sounds).ok()?, i32::try_from(loud).ok()?))
        };
        let parts = [part(folder.join(MICROPHONE), edit.microphone), part(project.system(folder), edit.system)];
        let parts = parts.into_iter().flatten().collect();
        Self { project, parts, clip: 0, left: None, stretcher: None, recorded: 0 }
    }

    /// Goes to the beginning of a clip, or of what is left of it. How many moments are heard of it comes back.
    fn begin(&mut self, clip: Clip) -> Result<usize, Fault> {
        for (sounds, _) in &mut self.parts {
            sounds.go_to(Duration::from_millis(clip.source.from))?;
        }
        let length = length_of(&clip);
        #[allow(clippy::float_cmp, reason = "it was set to exactly this")]
        let changed = clip.speed != 1.0;
        self.stretcher = changed.then(|| Stretcher::new(RATE, clip.speed, length));
        self.recorded = length_of(&Clip { speed: 1.0, ..clip });
        Ok(length)
    }

    /// The next moments as they were recorded, all parts together.
    fn mixed(&mut self, count: usize) -> Result<Vec<i16>, Fault> {
        let mut mixed = vec![0_i32; count * CHANNELS];
        for (sounds, loud) in &mut self.parts {
            for (sum, sample) in mixed.iter_mut().zip(sounds.take(count)?) {
                *sum += i32::from(sample) * *loud / 100;
            }
        }
        let limits = (i32::from(i16::MIN), i32::from(i16::MAX));
        Ok(mixed.into_iter().map(|sum| i16::try_from(sum.clamp(limits.0, limits.1)).unwrap_or_default()).collect())
    }

    /// The next moments at the speed of the clip, as high as they were recorded.
    fn heard(&mut self, count: usize) -> Result<Vec<i16>, Fault> {
        let Some(mut stretcher) = self.stretcher.take() else { return self.mixed(count) };
        while stretcher.ready() < count && self.recorded > 0 {
            let next = self.recorded.min(PIECE);
            stretcher.push(&self.mixed(next)?);
            self.recorded -= next;
            if self.recorded == 0 {
                stretcher.finish();
            }
        }
        let samples = stretcher.take(count);
        self.stretcher = Some(stretcher);
        Ok(samples)
    }

    pub fn is_silent(&self) -> bool {
        self.parts.is_empty()
    }

    /// Begins at a time of the video, in milliseconds.
    pub fn begin_at(&mut self, at: u64) -> Result<(), Fault> {
        let edit = &self.project.edit;
        let Some((clip, source)) = edit.source_at(at) else {
            self.clip = edit.clips.len();
            return Ok(());
        };
        let whole = edit.clips[clip];
        let rest = Clip { source: Stretch { from: source, ..whole.source }, ..whole };
        (self.clip, self.left) = (clip, Some(self.begin(rest)?));
        Ok(())
    }

    /// Whether the video has ended.
    pub fn is_over(&self) -> bool {
        self.clip >= self.project.edit.clips.len()
    }

    /// The next `count` moments.
    pub fn take(&mut self, count: usize) -> Result<Vec<u8>, Fault> {
        let mut bytes = Vec::with_capacity(count * MOMENT);
        while bytes.len() < count * MOMENT {
            let wanted = count - bytes.len() / MOMENT;
            let Some(clip) = self.project.edit.clips.get(self.clip).copied() else {
                bytes.resize(count * MOMENT, 0);
                break;
            };
            let left = match self.left {
                Some(left) => left,
                None => self.begin(clip)?,
            };
            let now = wanted.min(left);
            if self.parts.is_empty() {
                bytes.resize(bytes.len() + now * MOMENT, 0);
            } else {
                bytes.extend(self.heard(now)?.into_iter().flat_map(i16::to_le_bytes));
            }
            self.left = Some(left - now);
            if left == now {
                (self.clip, self.left) = (self.clip + 1, None);
            }
        }
        Ok(bytes)
    }
}

/// What the raw sound of a [`Mix`] is.
pub fn sound_caps() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "S16LE")
        .field("rate", i32::try_from(RATE).unwrap_or(i32::MAX))
        .field("channels", i32::try_from(CHANNELS).unwrap_or(i32::MAX))
        .field("layout", "interleaved")
        .build()
}

/// The buffer of a piece of sound that begins after `before` moments.
pub fn sound_buffer(bytes: Vec<u8>, before: usize) -> gst::Buffer {
    let time = |moments: usize| Duration::from_micros(moments as u64 * 1_000_000 / u64::from(RATE));
    let length = time(bytes.len() / MOMENT);
    let mut buffer = gst::Buffer::from_mut_slice(bytes);
    if let Some(buffer) = buffer.get_mut() {
        buffer.set_pts(clock(time(before)));
        buffer.set_duration(clock(length));
    }
    buffer
}

/// The times of the pictures of the finished video between the two ends that are kept.
fn times(project: &Project, plan: &ExportPlan, fps: u32) -> Vec<Duration> {
    let end = project::millis(plan.cut.to).min(project.edit.length());
    let start = project::millis(plan.cut.from).min(end);
    let count = (end - start) * u64::from(fps) / 1000;
    // whole milliseconds would show some pictures twice and leave out others
    let time = |i: u64| Duration::from_millis(start) + Duration::from_nanos(i * 1_000_000_000 / u64::from(fps));
    (0..count.max(1)).map(time).collect()
}

/// `told` hears how far it is and stops it with `false`.
pub fn export(
    folder: &Path,
    project: &Project,
    plan: &ExportPlan,
    to: &Path,
    told: &dyn Fn(f32) -> bool,
    writer: &dyn Writer,
) -> PortResult<()> {
    let mut parts = Parts::open(folder, project).map_err(failed)?;
    let written = match plan.format {
        Format::Gif => export_gif(&mut parts, project, plan, to, told, writer),
        Format::Mp4 => export_mp4(&mut parts, project, plan, to, told, writer),
    };
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(to);
    })
}

#[allow(clippy::cast_precision_loss, reason = "only shown")]
fn goes_on(told: &dyn Fn(f32) -> bool, done: usize, all: usize) -> PortResult<()> {
    if told(done as f32 / all as f32) {
        Ok(())
    } else {
        Err(failed("stopped"))
    }
}

fn export_mp4(
    parts: &mut Parts,
    project: &Project,
    plan: &ExportPlan,
    to: &Path,
    told: &dyn Fn(f32) -> bool,
    writer: &dyn Writer,
) -> PortResult<()> {
    let fps = plan.quality.fps.clamp(1, 60);
    let size = finished_size(parts.size, &project.edit, plan.quality.max_height);
    let mut mix = Mix::open(&parts.folder, project);
    let sound = plan.quality.audio_bps > 0 && !mix.is_silent();
    let encoder = media::video_encoder(size.0, size.1, fps, plan.quality.video_bps).map_err(failed)?;
    let waiting = "queue max-size-buffers=0 max-size-bytes=0 max-size-time=5000000000";
    let audio_in = if sound {
        let audio = media::audio_encoder().map_err(failed)?;
        format!(
            " appsrc name=audio format=time block=true max-bytes=4000000 ! audioconvert ! {audio} ! {waiting} ! mux."
        )
    } else {
        String::new()
    };
    let out = Line::new(&format!(
        "mp4mux name=mux faststart=true ! filesink name=file appsrc name=video format=time block=true max-bytes=64000000 ! {encoder} ! {waiting} ! mux.{audio_in}"
    ))
    .map_err(failed)?;
    out.at("file", to).map_err(failed)?;
    let video = out.source("video").map_err(failed)?;
    video.set_caps(Some(&media::raw_caps(size.0, size.1, fps)));
    let audio = if sound { Some(out.source("audio").map_err(failed)?) } else { None };
    if let Some(audio) = &audio {
        audio.set_caps(Some(&sound_caps()));
    }
    out.state(gst::State::Playing).map_err(failed)?;
    mix.begin_at(project::millis(plan.cut.from)).map_err(failed)?;
    let times = times(project, plan, fps);
    let piece = RATE as usize / 10;
    let beat = Duration::from_secs(1) / fps;
    let mut heard = 0;
    for (i, at) in times.iter().enumerate() {
        goes_on(told, i, times.len())?;
        if let Some(fault) = out.fault() {
            return Err(failed(fault));
        }
        let Some(moment) = Moment::seen_at(&project.edit, *at) else { break };
        let Some(picture) = parts.picture(project, moment, size, writer).map_err(failed)? else { continue };
        let mut buffer = gst::Buffer::from_mut_slice(picture.into_bgra());
        if let Some(buffer) = buffer.get_mut() {
            buffer.set_pts(clock(beat * u32::try_from(i).unwrap_or(u32::MAX)));
            buffer.set_duration(clock(beat));
        }
        video.push_buffer(buffer).map_err(failed)?;
        // the sound stays a little ahead of the picture
        while let Some(audio) = audio.as_ref().filter(|_| heard * piece * fps as usize <= i * RATE as usize) {
            let bytes = mix.take(piece).map_err(failed)?;
            audio.push_buffer(sound_buffer(bytes, heard * piece)).map_err(failed)?;
            heard += 1;
        }
    }
    let _ = video.end_of_stream();
    if let Some(audio) = &audio {
        let _ = audio.end_of_stream();
    }
    out.wait_for_end(END).map_err(failed)
}

fn export_gif(
    parts: &mut Parts,
    project: &Project,
    plan: &ExportPlan,
    to: &Path,
    told: &dyn Fn(f32) -> bool,
    writer: &dyn Writer,
) -> PortResult<()> {
    let bad = |e: gif::EncodingError| PortError::failed("gif", e);
    let fps = plan.quality.fps.clamp(1, GIF_FPS);
    let size = finished_size(parts.size, &project.edit, plan.quality.max_height.min(GIF_HEIGHT));
    let file = File::create(to).map_err(|e| PortError::failed("gif", e))?;
    let mut gif = GifFile::new(BufWriter::new(file), size).map_err(bad)?;
    let times = times(project, plan, fps);
    for (i, at) in times.iter().enumerate() {
        goes_on(told, i, times.len())?;
        let Some(moment) = Moment::seen_at(&project.edit, *at) else { break };
        if let Some(picture) = parts.picture(project, moment, size, writer).map_err(failed)? {
            gif.add(&picture, Duration::from_secs(1) / fps).map_err(bad)?;
        }
    }
    gif.finish().map_err(bad)
}

/// How loud a file of sound is, in `count` pieces from 0 to 1.
pub fn loudness(path: &Path, count: usize) -> PortResult<Vec<f32>> {
    let mut sounds = Sounds::open(path).map_err(failed)?;
    // a peak for every hundredth of a second
    let (piece, mut peaks) = (RATE as usize / 100, Vec::new());
    while !sounds.ended || !sounds.waiting.is_empty() {
        let peak = sounds.take(piece).map_err(failed)?.into_iter().map(i16::unsigned_abs).max().unwrap_or_default();
        peaks.push(f32::from(peak) / f32::from(i16::MAX));
    }
    if peaks.is_empty() || count == 0 {
        return Err(failed("there is no sound"));
    }
    let part = |i: usize| (i * peaks.len() / count).min(peaks.len() - 1);
    Ok((0..count).map(|i| peaks[part(i)..part(i + 1).max(part(i) + 1)].iter().copied().fold(0.0, f32::max)).collect())
}
