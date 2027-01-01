//! Writes one video file with the encoder of Windows. Pictures and sound go to it on a thread each, because it holds back
//! whoever runs ahead of the other. Only a few pictures wait, so a slow machine gets a video with fewer of them and never runs
//! out of memory.

use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

use arrodes_core::queue::Queue;
use windows::core::{Error, Result};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Media::MediaFoundation::{
    eAVEncCommonRateControlMode_UnconstrainedVBR, CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVLowLatencyMode, IMFAttributes, IMFMediaType, IMFSample, IMFSinkWriter, MFAudioFormat_AAC,
    MFAudioFormat_PCM, MFCreateMemoryBuffer, MFCreateSample, MFMediaType_Audio, MFMediaType_Video,
    MFNominalRange_16_235, MFVideoFormat_H264, MFVideoFormat_RGB32, MFVideoInterlace_Progressive,
    MFVideoPrimaries_BT709, MFVideoTransFunc_709, MFVideoTransferMatrix_BT709, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES,
    MF_MT_YUV_MATRIX,
};

use crate::guard::Guard;
use crate::media::{hardware_may, media_type, pair, writer, Layout, Pace};
use crate::record::Format;
use crate::sound::{CHANNELS, RATE};

/// Up to so many lines Windows takes the colours of the older television, BT.601, and reads them back wrongly as soon as the file
/// tells anything about them. So nothing is told, and every player takes the older ones for a video this small.
const SMALL: u32 = 576;
/// Pictures that wait for the encoder. Each is a whole screen.
const FRAMES: usize = 3;
/// Pieces of sound that wait: ten seconds, which is less than one picture.
const SOUNDS: usize = 500;
/// Bytes of one moment of sound: 16 bits for each channel.
const BLOCK: u32 = CHANNELS * 2;
/// Sound takes so much before it is made smaller.
pub const BYTES_PER_SECOND: u64 = (RATE * BLOCK) as u64;
/// Windows counts time in steps of 100 nanoseconds.
const TICKS_PER_SECOND: u64 = 10_000_000;
/// One of the few rates the encoder of Windows takes: 96 kbit.
const SOUND_BYTES_PER_SECOND: u32 = 12_000;

/// A picture, bottom row first. It is shared and not copied: the last one may be written again.
pub type Pixels = Arc<Vec<u8>>;

struct Piece<T> {
    bytes: T,
    at: i64,
    length: i64,
}

type Row<T> = Arc<Queue<Piece<T>>>;

/// The writer of Windows, shared by the two threads.
#[derive(Clone)]
struct Writer(IMFSinkWriter);

/// SAFETY: the sink writer belongs to no apartment, and Windows lets each stream be written from a thread of its own. It is
/// completed only after both threads have ended.
unsafe impl Send for Writer {}

impl Writer {
    fn write(&self, stream: u32, bytes: &[u8], at: i64, length: i64) -> Result<()> {
        let sample = sample(bytes, at, length)?;
        // SAFETY: the sample lives for the call.
        unsafe { self.0.WriteSample(stream, &sample) }
    }

    /// Writes a row to its end. When that fails, both rows are closed: nobody asks for more, and both sides have to know.
    fn drain<T>(&self, stream: u32, row: &Queue<Piece<T>>, give_up: impl Fn()) -> Result<()>
    where
        T: Deref<Target: AsRef<[u8]>>,
    {
        while let Some(piece) = row.take() {
            self.write(stream, (*piece.bytes).as_ref(), piece.at, piece.length).inspect_err(|_| give_up())?;
        }
        // the other stream is no longer held back by this one
        // SAFETY: a plain call.
        unsafe { self.0.NotifyEndOfSegment(stream) }
    }

    fn complete(&self) -> Result<()> {
        // SAFETY: a plain call; both threads have ended.
        unsafe { self.0.Finalize() }
    }
}

/// Something that makes a video file out of pictures and sound.
pub trait VideoWriter: Send {
    /// Whether a picture would be taken now. Also true when it has failed, so that the next call tells it.
    fn has_room(&self) -> bool;
    /// A picture at a time in ticks. The first one begins the video. Without room it is left out.
    fn frame(&mut self, pixels: Pixels, at: i64) -> Result<()>;
    fn sound(&mut self, bytes: &[u8]) -> Result<()>;
    /// Writes what still waits and completes the file.
    fn finish(self: Box<Self>) -> Result<()>;
}

/// One file that is being written.
pub struct Encoder {
    frames: Row<Pixels>,
    sounds: Row<Vec<u8>>,
    /// `None` once its outcome was told.
    work: Option<JoinHandle<Result<()>>>,
    /// Why it has failed. It is told every time: whoever closes the file must not take it for a whole one.
    fault: Option<Error>,
    first: Option<i64>,
    /// How long one picture is seen at the wanted rate.
    step: i64,
    /// Moments of sound that were handed in, also those that found no room: the sound keeps its place in the video.
    heard: u64,
}

impl Encoder {
    /// `hardware` allows the encoder of the graphics card.
    pub fn new(format: Format, path: &Path, layout: Layout, hardware: bool) -> Result<Self> {
        Self::make(format, path, (layout, hardware), None)
    }

    /// For a file whose size was told before: the encoder keeps to the bits it is given. By itself that of a graphics card spends what
    /// it likes.
    pub fn sparing(format: Format, path: &Path, hardware: bool) -> Result<Self> {
        let wishes = crate::media::attributes()?;
        // SAFETY: the constants live for the program.
        unsafe {
            wishes.SetUINT32(
                &CODECAPI_AVEncCommonRateControlMode,
                eAVEncCommonRateControlMode_UnconstrainedVBR.0.cast_unsigned(),
            )?;
            wishes.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, format.video_bps)?;
        }
        Self::make(format, path, (Layout::Whole, hardware), Some(&wishes))
    }

    fn make(
        format: Format,
        path: &Path,
        (layout, hardware): (Layout, bool),
        wishes: Option<&IMFAttributes>,
    ) -> Result<Self> {
        let hardware = hardware && hardware_may(format.width, format.height);
        let guard = hardware.then(Guard::new);
        let writer = Writer(writer(path, layout, hardware, Pace::Encoding)?);
        // SAFETY: the types live for the calls.
        let (picture, sound) = unsafe {
            let picture = writer.0.AddStream(&picture_type(format, true)?)?;
            let sound = if format.sound { Some(writer.0.AddStream(&sound_type(true)?)?) } else { None };
            // both are asked: which of the two counts differs between versions of Windows
            let wishes = wishes.cloned().map_or_else(crate::media::attributes, Ok)?;
            if !hardware {
                wishes.SetUINT32(&CODECAPI_AVLowLatencyMode, 1)?;
            }
            writer.0.SetInputMediaType(picture, &picture_type(format, false)?, &wishes)?;
            if let Some(sound) = sound {
                writer.0.SetInputMediaType(sound, &sound_type(false)?, None)?;
            }
            writer.0.BeginWriting()?;
            (picture, sound)
        };
        let (frames, sounds) = (Row::new(Queue::new(FRAMES)), Row::new(Queue::new(SOUNDS)));
        let (all_frames, all_sounds) = (frames.clone(), sounds.clone());
        let work = std::thread::spawn(move || {
            let give_up = || {
                all_frames.close();
                all_sounds.close();
            };
            let beside = writer.clone();
            let (pictures, heard) = std::thread::scope(|both| {
                let hearing = both.spawn(|| {
                    // the whole of it, and not its field alone, may go to another thread
                    let beside = beside;
                    sound.map_or(Ok(()), |sound| beside.drain(sound, &all_sounds, give_up))
                });
                (writer.drain(picture, &all_frames, give_up), hearing.join())
            });
            // also after a fault: what was written before it can then be read
            let completed = writer.complete();
            // the encoder goes first: it is still at work while it is taken down
            drop(writer);
            drop(guard);
            pictures?;
            heard.unwrap_or_else(|_| Err(Error::new(E_FAIL, "the sound has crashed")))?;
            completed
        });
        let step = i64::try_from(TICKS_PER_SECOND / u64::from(format.fps.max(1))).unwrap_or(i64::MAX);
        Ok(Self { frames, sounds, work: Some(work), fault: None, first: None, step, heard: 0 })
    }

    /// Whether sound would be taken now, for one that must not lose any.
    pub fn has_sound_room(&self) -> bool {
        self.sounds.has_room() || self.sounds.is_closed()
    }

    fn close(&self) {
        self.frames.close();
        self.sounds.close();
    }

    /// Tells why the encoder has ended when nobody asked it to.
    fn check(&mut self) -> Result<()> {
        if self.frames.is_closed() {
            self.outcome()?;
            return Err(self.fault.insert(Error::new(E_FAIL, "the encoder has ended")).clone());
        }
        Ok(())
    }

    fn outcome(&mut self) -> Result<()> {
        if let Some(work) = self.work.take() {
            let ended = work.join().unwrap_or_else(|_| Err(Error::new(E_FAIL, "the encoder has crashed")));
            self.fault = ended.err();
        }
        self.fault.clone().map_or(Ok(()), Err)
    }
}

impl VideoWriter for Encoder {
    fn has_room(&self) -> bool {
        self.frames.has_room() || self.frames.is_closed()
    }

    fn frame(&mut self, pixels: Pixels, at: i64) -> Result<()> {
        self.check()?;
        let first = *self.first.get_or_insert(at);
        self.frames.offer(Piece { bytes: pixels, at: at - first, length: self.step });
        Ok(())
    }

    fn sound(&mut self, bytes: &[u8]) -> Result<()> {
        self.check()?;
        let moments = u64::try_from(bytes.len()).unwrap_or_default() / u64::from(BLOCK);
        let ticks = |moments: u64| i64::try_from(moments * TICKS_PER_SECOND / u64::from(RATE)).unwrap_or(i64::MAX);
        self.sounds.offer(Piece { bytes: bytes.to_vec(), at: ticks(self.heard), length: ticks(moments) });
        self.heard += moments;
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<()> {
        self.close();
        self.outcome()
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        self.close();
    }
}

/// A file with sound and nothing else.
pub struct SoundFile {
    writer: Writer,
    stream: u32,
    /// Moments that were written.
    heard: u64,
}

impl SoundFile {
    pub fn new(path: &Path) -> Result<Self> {
        let writer = Writer(writer(path, Layout::Fragments, false, Pace::Encoding)?);
        // SAFETY: the types live for the calls.
        let stream = unsafe {
            let stream = writer.0.AddStream(&sound_type(true)?)?;
            writer.0.SetInputMediaType(stream, &sound_type(false)?, None)?;
            writer.0.BeginWriting()?;
            stream
        };
        Ok(Self { writer, stream, heard: 0 })
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let moments = u64::try_from(bytes.len()).unwrap_or_default() / u64::from(BLOCK);
        let ticks = |moments: u64| i64::try_from(moments * TICKS_PER_SECOND / u64::from(RATE)).unwrap_or(i64::MAX);
        self.writer.write(self.stream, bytes, ticks(self.heard), ticks(moments))?;
        self.heard += moments;
        Ok(())
    }

    pub fn finish(self) -> Result<()> {
        self.writer.complete()
    }
}

fn sample(bytes: &[u8], at: i64, length: i64) -> Result<IMFSample> {
    let size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    // SAFETY: the buffer was made with room for `size` bytes and is locked while they are copied.
    unsafe {
        let buffer = MFCreateMemoryBuffer(size)?;
        let mut room = std::ptr::null_mut();
        buffer.Lock(&raw mut room, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), room, size as usize);
        buffer.Unlock()?;
        buffer.SetCurrentLength(size)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(at)?;
        sample.SetSampleDuration(length)?;
        Ok(sample)
    }
}

/// The pictures in the file, or as they are handed in.
fn picture_type(format: Format, in_file: bool) -> Result<IMFMediaType> {
    let kind = media_type(&MFMediaType_Video)?;
    // SAFETY: the constants live for the program.
    unsafe {
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0.cast_unsigned())?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(format.width, format.height))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(format.fps.max(1), 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        if in_file {
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            kind.SetUINT32(&MF_MT_AVG_BITRATE, format.video_bps)?;
            if format.height > SMALL {
                // told, so that no player has to guess the colours
                kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0.cast_unsigned())?;
                kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0.cast_unsigned())?;
                kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0.cast_unsigned())?;
                kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0.cast_unsigned())?;
            }
        } else {
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            // the rows stand from bottom to top, which is told by a negative length
            let row = (format.width * 4).cast_signed();
            kind.SetUINT32(&MF_MT_DEFAULT_STRIDE, (-row).cast_unsigned())?;
        }
    }
    Ok(kind)
}

/// The sound in the file, or as it is handed in.
fn sound_type(in_file: bool) -> Result<IMFMediaType> {
    let kind = media_type(&MFMediaType_Audio)?;
    let (coding, bytes) =
        if in_file { (&MFAudioFormat_AAC, SOUND_BYTES_PER_SECOND) } else { (&MFAudioFormat_PCM, RATE * BLOCK) };
    // SAFETY: the constants live for the program.
    unsafe {
        kind.SetGUID(&MF_MT_SUBTYPE, coding)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS)?;
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes)?;
        if !in_file {
            kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, BLOCK)?;
        }
    }
    Ok(kind)
}
