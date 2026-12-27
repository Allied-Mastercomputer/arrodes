//! The second way to write a video, for machines on which the first one fails: it asks more of the machine, and its file can
//! only be read once it is completed. The encoder asks for the next frame when it is ready for it; only a
//! few wait for that, so a slow machine gets a video with fewer frames and never runs out of memory.

use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

use arrodes_core::queue::Queue;
use windows::core::{Error, Interface, Result};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Core::{
    AudioStreamDescriptor, MediaStreamSample, MediaStreamSource, MediaStreamSourceSampleRequest,
    MediaStreamSourceSampleRequestedEventArgs, MediaStreamSourceStartingEventArgs, VideoStreamDescriptor,
};
use windows::Media::MediaProperties::{
    AudioEncodingProperties, MediaEncodingProfile, MediaEncodingSubtypes, VideoEncodingProperties, VideoEncodingQuality,
};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Storage::FileAccessMode;
use windows::System::Threading::{ThreadPool, WorkItemHandler};
use windows::Win32::Foundation::E_FAIL;

use crate::encoder::{Pixels, VideoWriter};
use crate::films::target;
use crate::record::Format;
use crate::sound::{CHANNELS, RATE};

/// Frames that wait for the encoder. Each is a whole screen.
const FRAMES: usize = 3;
/// Pieces of sound that wait: ten seconds, which is less than one frame.
const SOUNDS: usize = 500;
/// Bytes of one moment of sound: 16 bits for each channel.
const BLOCK: u32 = CHANNELS * 2;
/// Windows counts time in steps of 100 nanoseconds.
const TICKS_PER_SECOND: u64 = 10_000_000;
const SOUND_BPS: u32 = 96_000;

struct Piece<T> {
    bytes: T,
    at: i64,
    length: Option<i64>,
}

type Row<T> = Arc<Queue<Piece<T>>>;

/// One file that is being written.
pub struct Transcoder {
    frames: Row<Pixels>,
    sounds: Row<Vec<u8>>,
    /// `None` once its outcome was told.
    work: Option<JoinHandle<Result<()>>>,
    /// Why it has failed. It is told every time: whoever closes the file must not take it for a whole one.
    fault: Option<Error>,
    first: Option<i64>,
    /// Moments of sound that were handed in, also those that found no room: the sound keeps its place in the video.
    heard: u64,
}

impl Transcoder {
    /// `hardware` allows the encoder of the graphics card.
    pub fn new(format: Format, path: &Path, hardware: bool) -> Result<Self> {
        let raw =
            VideoEncodingProperties::CreateUncompressed(&MediaEncodingSubtypes::Bgra8()?, format.width, format.height)?;
        let picture = VideoStreamDescriptor::Create(&raw)?;
        let source = if format.sound {
            let sound = AudioStreamDescriptor::Create(&AudioEncodingProperties::CreatePcm(RATE, CHANNELS, 16)?)?;
            MediaStreamSource::CreateFromDescriptors(&picture, &sound)?
        } else {
            MediaStreamSource::CreateFromDescriptor(&picture)?
        };
        source.SetBufferTime(TimeSpan::default())?;
        source.Starting(&TypedEventHandler::<MediaStreamSource, MediaStreamSourceStartingEventArgs>::new(
            |_, starting| starting.ok()?.Request()?.SetActualStartPosition(TimeSpan::default()),
        ))?;
        let (frames, sounds) = (Row::new(Queue::new(FRAMES)), Row::new(Queue::new(SOUNDS)));
        let (next_frame, next_sound) = (frames.clone(), sounds.clone());
        source.SampleRequested(
            &TypedEventHandler::<MediaStreamSource, MediaStreamSourceSampleRequestedEventArgs>::new(move |_, asked| {
                let request = asked.ok()?.Request()?;
                if request.StreamDescriptor()?.cast::<AudioStreamDescriptor>().is_ok() {
                    answer(request, next_sound.clone())
                } else {
                    answer(request, next_frame.clone())
                }
            }),
        )?;

        let transcoder = MediaTranscoder::new()?;
        transcoder.SetHardwareAccelerationEnabled(hardware)?;
        let file = target(path)?.OpenAsync(FileAccessMode::ReadWrite)?.join()?;
        let ready = transcoder.PrepareMediaStreamSourceTranscodeAsync(&source, &file, &profile(format)?)?.join()?;
        if !ready.CanTranscode()? {
            return Err(Error::new(E_FAIL, format!("the encoder refuses the format ({})", ready.FailureReason()?.0)));
        }
        let (all_frames, all_sounds) = (frames.clone(), sounds.clone());
        let work = std::thread::spawn(move || {
            let written = ready.TranscodeAsync().and_then(|writing| writing.join());
            // nobody asks for more, also when it failed; both sides have to know
            all_frames.close();
            all_sounds.close();
            // they have to live until here; the file is held by what was prepared
            drop((transcoder, source));
            written
        });
        Ok(Self { frames, sounds, work: Some(work), fault: None, first: None, heard: 0 })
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

impl VideoWriter for Transcoder {
    fn has_room(&self) -> bool {
        self.frames.has_room() || self.frames.is_closed()
    }

    fn frame(&mut self, pixels: Pixels, at: i64) -> Result<()> {
        self.check()?;
        let first = *self.first.get_or_insert(at);
        self.frames.offer(Piece { bytes: pixels, at: at - first, length: None });
        Ok(())
    }

    fn sound(&mut self, bytes: &[u8]) -> Result<()> {
        self.check()?;
        let moments = u64::try_from(bytes.len()).unwrap_or_default() / u64::from(BLOCK);
        let ticks = |moments: u64| i64::try_from(moments * TICKS_PER_SECOND / u64::from(RATE)).unwrap_or(i64::MAX);
        let (at, length) = (ticks(self.heard), Some(ticks(moments)));
        self.sounds.offer(Piece { bytes: bytes.to_vec(), at, length });
        self.heard += moments;
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<()> {
        self.close();
        self.outcome()
    }
}

impl Drop for Transcoder {
    fn drop(&mut self) {
        self.close();
    }
}

/// Gives the encoder the next piece once there is one. It waits on a thread of the system: the one that asks also asks for
/// the other stream.
fn answer<T>(request: MediaStreamSourceSampleRequest, row: Row<T>) -> Result<()>
where
    T: Deref<Target: AsRef<[u8]>> + Send + 'static,
{
    let later = request.GetDeferral()?;
    ThreadPool::RunAsync(&WorkItemHandler::new(move |_| {
        // the encoder waits for the answer in any case, so a piece that cannot be handed over ends the stream
        let sample = row.take().and_then(|piece| sample(&piece).ok());
        let given = request.SetSample(sample.as_ref());
        later.Complete()?;
        given
    }))?;
    Ok(())
}

fn sample<T: Deref<Target: AsRef<[u8]>>>(piece: &Piece<T>) -> Result<MediaStreamSample> {
    let bytes = CryptographicBuffer::CreateFromByteArray((*piece.bytes).as_ref())?;
    let sample = MediaStreamSample::CreateFromBuffer(&bytes, TimeSpan { Duration: piece.at })?;
    if let Some(length) = piece.length {
        sample.SetDuration(TimeSpan { Duration: length })?;
    }
    Ok(sample)
}

fn profile(format: Format) -> Result<MediaEncodingProfile> {
    let profile = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?;
    let video = profile.Video()?;
    video.SetWidth(format.width)?;
    video.SetHeight(format.height)?;
    video.SetBitrate(format.video_bps)?;
    let rate = video.FrameRate()?;
    rate.SetNumerator(format.fps)?;
    rate.SetDenominator(1)?;
    if format.sound {
        profile.SetAudio(&AudioEncodingProperties::CreateAac(RATE, CHANNELS, SOUND_BPS)?)?;
    } else {
        profile.SetAudio(None)?;
    }
    Ok(profile)
}
