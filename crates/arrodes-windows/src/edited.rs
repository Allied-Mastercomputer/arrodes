//! Reads the parts of an edited recording and writes the finished video.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use arrodes_common::cutter::{compose, finished_size, Events, MadeFace, Seen};
use arrodes_core::bitmap::{fit_into, row_length, Bitmap};
use arrodes_core::drawing::scene::Writer;
use arrodes_core::export::{from_samples, samples, Cut, ExportPlan, Format as Kind, Quality, Written, GIF_FPS};
use arrodes_core::gifs::GifFile;
use arrodes_core::paint::flip_rows;
use arrodes_core::port::{Film, PortError, PortResult};
use arrodes_core::project::{Edit, Project, CAMERA, MICROPHONE};
use arrodes_core::stretch::Stretcher;
use windows::core::{Error, Interface, Result, GUID, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFSample, IMFSourceReader, MFAudioFormat_PCM, MFCreateSourceReaderFromURL, MFMediaType_Audio,
    MFMediaType_Video, MFSampleExtension_CleanPoint, MFVideoFormat_RGB32, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_FRAME_SIZE, MF_MT_SUBTYPE, MF_PD_DURATION,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

use crate::encoder::{Encoder, VideoWriter};
use crate::media::{attributes, media_type, Layout};
use crate::record::{Format, TICKS_PER_SECOND};
use crate::sound::{CHANNELS, RATE};

/// A GIF with a larger picture gets too large to send.
const GIF_HEIGHT: u32 = 480;
const TICKS_PER_MILLI: i64 = 10_000;
/// Half a millisecond later than a moment: pictures begin at thirds of a millisecond and cuts at whole ones, so that a moment
/// never falls together with the change of a picture, where a hair decides which one is seen.
const AFTER: i64 = TICKS_PER_MILLI / 2;
/// Bytes of one moment of sound: 16 bits for each channel.
const MOMENT: usize = CHANNELS as usize * 2;
/// So many moments are read at once for a clip with another speed: a tenth of a second.
const PIECE: usize = RATE as usize / 10;
/// Further ahead than this it is quicker to jump than to read all that lies between.
const JUMP: i64 = 3 * TICKS_PER_SECOND.cast_signed();

fn failed(error: Error) -> PortError {
    PortError::failed("video", error)
}

fn reader(path: &Path, picture: bool) -> Result<IMFSourceReader> {
    let wishes = attributes()?;
    let first = if picture { MF_SOURCE_READER_FIRST_VIDEO_STREAM } else { MF_SOURCE_READER_FIRST_AUDIO_STREAM };
    let first = first.0.cast_unsigned();
    // SAFETY: the constants live for the program, everything else for the calls.
    unsafe {
        wishes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &wishes)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false)?;
        reader.SetStreamSelection(first, true)?;
        let kind = media_type(if picture { &MFMediaType_Video } else { &MFMediaType_Audio })?;
        if picture {
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        } else {
            kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
            kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
        }
        reader.SetCurrentMediaType(first, None, &kind)?;
        Ok(reader)
    }
}

/// The next piece of the one stream that is read, and when it begins; `None` at the end.
fn next(reader: &IMFSourceReader) -> Result<Option<(i64, IMFSample)>> {
    loop {
        let (mut flags, mut at, mut sample) = (0, 0, None);
        let any = MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned();
        // SAFETY: the pointers live for the call.
        unsafe { reader.ReadSample(any, 0, None, Some(&raw mut flags), Some(&raw mut at), Some(&raw mut sample)) }?;
        if let Some(sample) = sample {
            return Ok(Some((at, sample)));
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
            return Ok(None);
        }
    }
}

fn jump(reader: &IMFSourceReader, at: i64) -> Result<()> {
    let place = PROPVARIANT::from(at);
    // SAFETY: both live for the call.
    unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &raw const place) }
}

/// A picture as it came from the reader. Most are only passed on the way to another one, so its pixels are copied once it is looked at.
struct Frame {
    at: i64,
    sample: IMFSample,
    picture: Option<Bitmap>,
}

/// Reads the pictures of a video one after the other.
struct Pictures {
    reader: IMFSourceReader,
    size: (u32, u32),
    now: Option<Frame>,
    /// The one after it: until its time has come, the one before is seen.
    next: Option<Frame>,
    ended: bool,
}

/// SAFETY: the reader belongs to no apartment and is used by one thread at a time.
unsafe impl Send for Pictures {}

impl Pictures {
    fn open(path: &Path) -> Result<Self> {
        let reader = reader(path, true)?;
        // SAFETY: the pointers live for the call.
        let size = unsafe {
            let kind = reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned())?;
            kind.GetUINT64(&MF_MT_FRAME_SIZE)?
        };
        Ok(Self { reader, size: halves(size), now: None, next: None, ended: false })
    }

    fn read(&mut self) -> Result<Option<Frame>> {
        let frame = next(&self.reader)?.map(|(at, sample)| Frame { at, sample, picture: None });
        self.ended = frame.is_none();
        Ok(frame)
    }

    /// The picture that is seen at a time, in ticks, and when it begins. After the last one it stays that one.
    fn at(&mut self, wanted: i64) -> Result<Option<(i64, &Bitmap)>> {
        let known = self.now.as_ref().map(|frame| frame.at);
        if known.is_some_and(|known| wanted < known || wanted > known + JUMP) {
            jump(&self.reader, wanted)?;
            (self.now, self.next, self.ended) = (None, None, false);
        }
        loop {
            if self.next.is_none() && !self.ended {
                self.next = self.read()?;
            }
            let due = self.next.as_ref().is_some_and(|frame| frame.at <= wanted || self.now.is_none());
            if due {
                self.now = self.next.take();
            } else if self.next.is_some() || self.ended {
                let Some(frame) = self.now.as_mut() else { return Ok(None) };
                if frame.picture.is_none() {
                    frame.picture = picture_of(&frame.sample, self.size)?;
                }
                return Ok(frame.picture.as_ref().map(|picture| (frame.at, picture)));
            }
        }
    }
}

/// How long a video is, and how large. Only its head is read.
pub fn about(path: &Path) -> Result<Film> {
    let first = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    crate::media::ready()?;
    // SAFETY: the pointers live for the calls.
    let (length, size) = unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
        let whole = MF_SOURCE_READER_MEDIASOURCE.0.cast_unsigned();
        let length = reader.GetPresentationAttribute(whole, &MF_PD_DURATION)?;
        (u64::try_from(&length)?, reader.GetNativeMediaType(first, 0)?.GetUINT64(&MF_MT_FRAME_SIZE)?)
    };
    let (width, height) = halves(size);
    Ok(Film { length: Duration::from_nanos(length * 100), width, height })
}

/// A width in the upper half of a number, and a height in the lower one.
#[allow(clippy::cast_possible_truncation, reason = "each half is a number of its own")]
const fn halves(size: u64) -> (u32, u32) {
    ((size >> 32) as u32, size as u32)
}

/// Single pictures of a video, not larger than asked for. They are found quickest in the order of their time.
pub struct Stills {
    pictures: Pictures,
    size: (u32, u32),
}

impl Stills {
    pub fn open(path: &Path, height: u32) -> Result<Self> {
        let pictures = Pictures::open(path)?;
        let size = fit_into(pictures.size, (u32::MAX, height));
        Ok(Self { pictures, size })
    }

    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// What is seen at a moment; after the end the last picture.
    pub fn at(&mut self, moment: Duration) -> Result<Bitmap> {
        let (width, height) = self.size;
        let wanted = i64::try_from(moment.as_nanos() / 100).unwrap_or(i64::MAX);
        let seen = self.pictures.at(wanted.saturating_add(AFTER))?;
        Ok(seen.map_or_else(
            || Bitmap::filled(width, height, [0, 0, 0, 255]),
            |(_, picture)| picture.stretched(width, height),
        ))
    }
}

fn picture_of(sample: &IMFSample, (width, height): (u32, u32)) -> Result<Option<Bitmap>> {
    let row = width as usize * 4;
    let mut pixels = Vec::with_capacity(row * height as usize);
    // SAFETY: the buffer is locked while its rows are read, and Windows tells where each of them begins.
    unsafe {
        let buffer = sample.GetBufferByIndex(0)?;
        if let Ok(rows) = buffer.cast::<IMF2DBuffer>() {
            let (mut first, mut pitch) = (std::ptr::null_mut(), 0);
            rows.Lock2D(&raw mut first, &raw mut pitch)?;
            // some buffers tell the length of what is seen, and not that of the row
            if pitch.unsigned_abs() as usize == row {
                let real = row_length(buffer.GetMaxLength()? as usize, width, height);
                pitch = i32::try_from(real).unwrap_or(pitch) * pitch.signum();
            }
            for y in 0..height as usize {
                let start = first.offset(pitch as isize * y.cast_signed());
                pixels.extend_from_slice(std::slice::from_raw_parts(start, row));
            }
            rows.Unlock2D()?;
        } else {
            let whole = sample.ConvertToContiguousBuffer()?;
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            whole.Lock(&raw mut start, None, Some(&raw mut length))?;
            let bytes = std::slice::from_raw_parts(start, length as usize);
            let real = row_length(bytes.len(), width, height);
            bytes.chunks_exact(real).take(height as usize).for_each(|line| pixels.extend_from_slice(&line[..row]));
            whole.Unlock()?;
        }
    }
    // the fourth byte means nothing in this format
    pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
    Ok(Bitmap::new(width, height, pixels))
}

/// Reads sound as samples of 16 bits, left and right.
struct Sounds {
    reader: IMFSourceReader,
    /// Bytes that were read and not taken yet, and the time of the first of them in moments.
    waiting: Vec<u8>,
    at: i64,
    ended: bool,
}

/// SAFETY: as for [`Pictures`].
unsafe impl Send for Sounds {}

fn bytes_of(sample: &IMFSample) -> Result<Vec<u8>> {
    // SAFETY: the buffer is locked while it is copied.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut start, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&raw mut start, None, Some(&raw mut length))?;
        let bytes = std::slice::from_raw_parts(start, length as usize).to_vec();
        buffer.Unlock()?;
        Ok(bytes)
    }
}

fn moments(ticks: i64) -> i64 {
    // whole seconds first, so nothing runs over
    ticks * i64::from(RATE / 100) / (TICKS_PER_SECOND.cast_signed() / 100)
}

impl Sounds {
    fn open(path: &Path) -> Result<Self> {
        Ok(Self { reader: reader(path, false)?, waiting: Vec::new(), at: 0, ended: false })
    }

    /// Goes to a time of the recording, in milliseconds.
    fn go_to(&mut self, millis: u64) -> Result<()> {
        let wanted = i64::try_from(millis).unwrap_or(i64::MAX / TICKS_PER_MILLI) * TICKS_PER_MILLI;
        jump(&self.reader, wanted)?;
        (self.waiting, self.ended, self.at) = (Vec::new(), false, moments(wanted));
        // the reader begins at a piece before it
        if let Some((at, sample)) = next(&self.reader)? {
            let (begins, bytes) = (moments(at), bytes_of(&sample)?);
            let skip = usize::try_from(self.at - begins).unwrap_or_default() * MOMENT;
            self.waiting = bytes.get(skip..).unwrap_or_default().to_vec();
        } else {
            self.ended = true;
        }
        Ok(())
    }

    /// So many moments of sound; silence behind the end.
    fn take(&mut self, count: usize) -> Result<Vec<i16>> {
        let wanted = count * MOMENT;
        while self.waiting.len() < wanted && !self.ended {
            match next(&self.reader)? {
                Some((_, sample)) => self.waiting.extend(bytes_of(&sample)?),
                None => self.ended = true,
            }
        }
        let rest = self.waiting.split_off(wanted.min(self.waiting.len()));
        let mut bytes = std::mem::replace(&mut self.waiting, rest);
        bytes.resize(wanted, 0);
        Ok(bytes.as_chunks::<2>().0.iter().map(|sample| i16::from_le_bytes(*sample)).collect())
    }
}

/// A time of the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Moment {
    /// In milliseconds.
    source: u64,
    /// The same exactly, for the choice of the picture.
    ticks: i64,
}

impl Moment {
    /// What is seen at a time of the finished video, in ticks; `None` behind its end.
    fn seen_at(edit: &Edit, at: i64) -> Option<Self> {
        let (clip, source) = edit.source_at(u64::try_from(at / TICKS_PER_MILLI).ok()?)?;
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "less than a millisecond")]
        let rest = ((at % TICKS_PER_MILLI) as f64 * edit.clips[clip].speed) as i64;
        let ticks = i64::try_from(source).unwrap_or(i64::MAX / TICKS_PER_MILLI / 2) * TICKS_PER_MILLI;
        Some(Self { source, ticks: ticks + rest + AFTER })
    }
}

/// All parts of one recording, open.
struct Parts {
    folder: PathBuf,
    screen: Pictures,
    camera: Option<Pictures>,
    face: MadeFace,
    events: Events,
}

impl Parts {
    fn open(folder: &Path, project: &Project) -> Result<Self> {
        let camera = folder.join(CAMERA);
        Ok(Self {
            folder: folder.to_owned(),
            screen: Pictures::open(&project.screen(folder))?,
            // a recording without its face is still worth to be edited
            camera: camera.is_file().then(|| Pictures::open(&camera)).and_then(|camera| {
                camera
                    .inspect_err(|error| {
                        tracing::warn!("the camera's part is unreadable: {error}");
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
    ) -> Result<Option<Bitmap>> {
        let Moment { source, ticks: at } = moment;
        let camera = match &mut self.camera {
            Some(camera) => camera.at(at)?,
            None => None,
        };
        let camera = camera.map(|(number, picture)| Seen { picture, number, made: &mut self.face });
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
    let millis = arrodes_core::project::millis(at).min(project.edit.length().saturating_sub(1));
    let ticks = i64::try_from(millis).unwrap_or(i64::MAX / TICKS_PER_MILLI) * TICKS_PER_MILLI;
    let moment = Moment::seen_at(&project.edit, ticks).unwrap_or(Moment { source: 0, ticks: AFTER });
    let size = finished_size(parts.screen.size, &project.edit, height);
    parts.picture(project, moment, size, writer).map_err(failed)?.ok_or(PortError::EmptyArea)
}

/// Lets go of the files, before they are moved or thrown away.
pub fn close(folder: &Path) {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    open.take_if(|parts| parts.folder == folder);
}

/// How long a clip is heard, in moments.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "moments of a video"
)]
fn length_of(clip: &arrodes_core::project::Clip) -> usize {
    (clip.source.length() as f64 / clip.speed.max(0.01) * f64::from(RATE) / 1000.0) as usize
}

/// The sound of the finished video, second by second.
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
    fn begin(&mut self, clip: arrodes_core::project::Clip) -> Result<usize> {
        for (sounds, _) in &mut self.parts {
            sounds.go_to(clip.source.from)?;
        }
        let length = length_of(&clip);
        #[allow(clippy::float_cmp, reason = "it was set to exactly this")]
        let changed = clip.speed != 1.0;
        self.stretcher = changed.then(|| Stretcher::new(RATE, clip.speed, length));
        self.recorded = length_of(&arrodes_core::project::Clip { speed: 1.0, ..clip });
        Ok(length)
    }

    /// The next moments as they were recorded, all parts together.
    fn mixed(&mut self, count: usize) -> Result<Vec<i16>> {
        let mut mixed = vec![0_i32; count * CHANNELS as usize];
        for (sounds, loud) in &mut self.parts {
            for (sum, sample) in mixed.iter_mut().zip(sounds.take(count)?) {
                *sum += i32::from(sample) * *loud / 100;
            }
        }
        let limits = (i32::from(i16::MIN), i32::from(i16::MAX));
        Ok(mixed.into_iter().map(|sum| i16::try_from(sum.clamp(limits.0, limits.1)).unwrap_or_default()).collect())
    }

    /// The next moments at the speed of the clip, as high as they were recorded.
    fn heard(&mut self, count: usize) -> Result<Vec<i16>> {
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

    /// Begins at a time of the video, in milliseconds.
    pub fn begin_at(&mut self, at: u64) -> Result<()> {
        let edit = &self.project.edit;
        let Some((clip, source)) = edit.source_at(at) else {
            self.clip = edit.clips.len();
            return Ok(());
        };
        let rest = arrodes_core::project::Clip {
            source: arrodes_core::project::Stretch { from: source, ..edit.clips[clip].source },
            ..edit.clips[clip]
        };
        (self.clip, self.left) = (clip, Some(self.begin(rest)?));
        Ok(())
    }

    /// Whether the video has ended.
    pub fn is_over(&self) -> bool {
        self.clip >= self.project.edit.clips.len()
    }

    /// The next `count` moments.
    pub fn take(&mut self, count: usize) -> Result<Vec<u8>> {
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

/// The times of the pictures of the finished video, in ticks, between the two ends that are kept.
fn times(project: &Project, plan: &ExportPlan, fps: u32) -> Vec<i64> {
    let millis = arrodes_core::project::millis;
    let end = millis(plan.cut.to).min(project.edit.length());
    let start = millis(plan.cut.from).min(end);
    let count = (end - start) * u64::from(fps) / 1000;
    // whole milliseconds would show some pictures twice and leave out others
    let ticks = |i: u64| start * TICKS_PER_SECOND / 1000 + i * TICKS_PER_SECOND / u64::from(fps);
    (0..count.max(1)).map(|i| i64::try_from(ticks(i)).unwrap_or(i64::MAX)).collect()
}

/// Writes a part of a finished video anew, smaller or with fewer bits.
pub fn convert(from: &Path, cut: Cut, quality: Quality, to: &Path) -> PortResult<()> {
    let film = about(from).map_err(failed)?;
    let (width, height) = fit_into((film.width, film.height), (u32::MAX, quality.max_height));
    // the encoder takes even sizes only
    let size = ((width & !1).max(2), (height & !1).max(2));
    let mut pictures = Pictures::open(from).map_err(failed)?;
    let mut sounds = if quality.audio_bps == 0 { None } else { Sounds::open(from).ok() };
    let fps = quality.fps.clamp(1, 60);
    let video_bps = u32::try_from(quality.video_bps).unwrap_or(u32::MAX);
    let format = Format { width: size.0, height: size.1, fps, video_bps, sound: sounds.is_some() };
    let open = |hardware| Encoder::sparing(format, to, hardware);
    // one that cannot be told how much to spend is better than none
    let any = || Encoder::new(format, to, Layout::Whole, false);
    let encoder = open(true).or_else(|_| open(false)).or_else(|_| any()).map_err(failed)?;
    let mut encoder = Box::new(encoder);
    let whole = Cut { from: cut.from, to: cut.to.min(film.length) }.length();
    let start = i64::try_from(cut.from.as_nanos() / 100).unwrap_or(i64::MAX);
    if let Some(sounds) = &mut sounds {
        sounds.go_to(arrodes_core::project::millis(cut.from)).map_err(failed)?;
    }
    let count = arrodes_core::project::millis(whole) * u64::from(fps) / 1000;
    let mut heard = 0;
    for i in 0..count.max(1) {
        let ticks = i64::try_from(i * TICKS_PER_SECOND / u64::from(fps)).unwrap_or(i64::MAX);
        let Some((_, picture)) = pictures.at(start + ticks + AFTER).map_err(failed)? else { continue };
        let mut pixels = picture.stretched(size.0, size.1).into_bgra();
        flip_rows(&mut pixels, size.0);
        while !encoder.has_room() {
            std::thread::sleep(Duration::from_millis(2));
        }
        encoder.frame(std::sync::Arc::new(pixels), ticks).map_err(failed)?;
        // the sound stays a little ahead of the picture
        while let Some(sounds) = sounds.as_mut().filter(|_| heard * u64::from(fps) <= i * 10) {
            let bytes: Vec<u8> = sounds.take(PIECE).map_err(failed)?.into_iter().flat_map(i16::to_le_bytes).collect();
            while !encoder.has_sound_room() {
                std::thread::sleep(Duration::from_millis(2));
            }
            encoder.sound(&bytes).map_err(failed)?;
            heard += 1;
        }
    }
    encoder.finish().map_err(failed)
}

/// A file that is gone when nobody needs it any more.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The pictures of a file as they are written there, in their order. None of them is made visible.
fn written_in(path: &Path) -> Result<Vec<Written>> {
    let first = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    // SAFETY: the constants live for the program, everything else for the calls.
    let reader = unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false)?;
        reader.SetStreamSelection(first, true)?;
        reader
    };
    let mut all = Vec::new();
    while let Some((_, sample)) = next(&reader)? {
        // SAFETY: the calls only read.
        let (bytes, whole) =
            unsafe { (sample.GetTotalLength()?, sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0)) };
        all.push(Written { bytes: u64::from(bytes), whole: whole != 0 });
    }
    Ok(all)
}

/// How many bytes the whole video takes: pieces of it are written as all of it would be.
pub fn weigh(
    folder: &Path,
    project: &Project,
    plan: &ExportPlan,
    goes_on: &dyn Fn() -> bool,
    writer: &dyn Writer,
) -> PortResult<u64> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let stopped = || PortError::failed("video", "stopped");
    let mut parts = Parts::open(folder, project).map_err(failed)?;
    let fps = plan.quality.fps.clamp(1, 60);
    let size = finished_size(parts.screen.size, &project.edit, plan.quality.max_height);
    let video_bps = u32::try_from(plan.quality.video_bps).unwrap_or(u32::MAX);
    let format = Format { width: size.0, height: size.1, fps, video_bps, sound: false };
    let name = format!("arrodes-trial-{}-{}.mp4", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let file = Passing(std::env::temp_dir().join(name));
    let open = |hardware| Encoder::sparing(format, &file.0, hardware);
    let mut encoder = Box::new(open(true).or_else(|_| open(false)).map_err(failed)?);
    let times = times(project, plan, fps);
    let pieces = samples(times.len(), fps);
    for (i, at) in pieces.iter().flat_map(|piece| &times[piece.clone()]).enumerate() {
        if !goes_on() {
            return Err(stopped());
        }
        let Some(moment) = Moment::seen_at(&project.edit, *at) else { break };
        let Some(picture) = parts.picture(project, moment, size, writer).map_err(failed)? else { continue };
        let mut pixels = picture.into_bgra();
        flip_rows(&mut pixels, size.0);
        while !encoder.has_room() {
            if !goes_on() {
                return Err(stopped());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let ticks = i64::try_from(i as u64 * TICKS_PER_SECOND / u64::from(fps)).unwrap_or(i64::MAX);
        encoder.frame(std::sync::Arc::new(pixels), ticks).map_err(failed)?;
    }
    encoder.finish().map_err(failed)?;
    let pictures = from_samples(&written_in(&file.0).map_err(failed)?, &pieces, times.len());
    let sound = plan.quality.audio_bps * times.len() as u64 / u64::from(fps) / 8;
    Ok(pictures + sound)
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
    if plan.format == Kind::Gif {
        return export_gif(&mut parts, project, plan, to, told, writer);
    }
    let fps = plan.quality.fps.clamp(1, 60);
    let size = finished_size(parts.screen.size, &project.edit, plan.quality.max_height);
    let video_bps = u32::try_from(plan.quality.video_bps).unwrap_or(u32::MAX);
    let format = Format { width: size.0, height: size.1, fps, video_bps, sound: true };
    let open = |hardware| Encoder::sparing(format, to, hardware);
    let any = || Encoder::new(format, to, Layout::Whole, false);
    let encoder = open(true).or_else(|_| open(false)).or_else(|_| any()).map_err(failed)?;
    let mut encoder = Box::new(encoder);
    let mut mix = Mix::open(folder, project);
    let times = times(project, plan, fps);
    let second = RATE as usize / 10;
    let mut heard = 0;
    for (i, at) in times.iter().enumerate() {
        #[allow(clippy::cast_precision_loss, reason = "only shown")]
        if !told(i as f32 / times.len() as f32) {
            let _ = encoder.finish();
            let _ = std::fs::remove_file(to);
            return Err(PortError::failed("video", "stopped"));
        }
        let Some(moment) = Moment::seen_at(&project.edit, *at) else { break };
        let Some(picture) = parts.picture(project, moment, size, writer).map_err(failed)? else { continue };
        let mut pixels = picture.into_bgra();
        flip_rows(&mut pixels, size.0);
        // unlike a recording nothing may be left out: it waits
        while !encoder.has_room() {
            std::thread::sleep(Duration::from_millis(2));
        }
        let ticks = i64::try_from(i as u64 * TICKS_PER_SECOND / u64::from(fps)).unwrap_or(i64::MAX);
        encoder.frame(std::sync::Arc::new(pixels), ticks).map_err(failed)?;
        // the sound stays a little ahead of the picture
        while heard * second * fps as usize <= i * RATE as usize {
            let bytes = mix.take(second).map_err(failed)?;
            while !encoder.has_sound_room() {
                std::thread::sleep(Duration::from_millis(2));
            }
            encoder.sound(&bytes).map_err(failed)?;
            heard += 1;
        }
    }
    encoder.finish().map_err(failed)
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
    let size = finished_size(parts.screen.size, &project.edit, plan.quality.max_height.min(GIF_HEIGHT));
    let file = File::create(to).map_err(|e| PortError::failed("gif", e))?;
    let mut gif = GifFile::new(BufWriter::new(file), size).map_err(bad)?;
    let times = times(project, plan, fps);
    for (i, at) in times.iter().enumerate() {
        #[allow(clippy::cast_precision_loss, reason = "only shown")]
        if !told(i as f32 / times.len() as f32) {
            drop(gif);
            let _ = std::fs::remove_file(to);
            return Err(PortError::failed("video", "stopped"));
        }
        let Some(moment) = Moment::seen_at(&project.edit, *at) else { break };
        if let Some(picture) = parts.picture(project, moment, size, writer).map_err(failed)? {
            gif.add(&picture, Duration::from_secs(1) / fps).map_err(bad)?;
        }
    }
    gif.finish().map_err(bad)
}

/// How loud a file of sound is, in `count` pieces from 0 to 1.
pub fn loudness(path: &Path, count: usize) -> PortResult<Vec<f32>> {
    let work = || -> Result<Vec<f32>> {
        let mut sounds = Sounds::open(path)?;
        // a peak for every hundredth of a second
        let (piece, mut peaks) = (RATE as usize / 100, Vec::new());
        while !sounds.ended || !sounds.waiting.is_empty() {
            let peak = sounds.take(piece)?.into_iter().map(i16::unsigned_abs).max().unwrap_or_default();
            peaks.push(f32::from(peak) / f32::from(i16::MAX));
        }
        if peaks.is_empty() || count == 0 {
            return Err(Error::new(E_FAIL, "there is no sound"));
        }
        let part = |i: usize| (i * peaks.len() / count).min(peaks.len() - 1);
        Ok((0..count)
            .map(|i| peaks[part(i)..part(i + 1).max(part(i) + 1)].iter().copied().fold(0.0, f32::max))
            .collect())
    };
    work().map_err(failed)
}

#[cfg(test)]
mod tests;
