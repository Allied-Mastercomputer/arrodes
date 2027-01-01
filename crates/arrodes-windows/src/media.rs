//! The parts of Media Foundation that writing and copying videos share.

use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::{Error, Result, GUID, HSTRING, PWSTR};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaType, IMFSinkWriter, IMFSourceReader, MFCreateAttributes, MFCreateMediaType,
    MFCreateSinkWriterFromURL, MFCreateSourceReaderFromURL, MFMediaType_Audio, MFMediaType_Video, MFStartup, MFTEnumEx,
    MFT_FRIENDLY_NAME_Attribute, MFTranscodeContainerType_FMPEG4, MFTranscodeContainerType_MPEG4, MFVideoFormat_H264,
    MFSTARTUP_FULL, MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
    MFT_REGISTER_TYPE_INFO, MF_LOW_LATENCY, MF_MPEG4SINK_MIN_FRAGMENT_DURATION, MF_MT_MAJOR_TYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_DISABLE_THROTTLING, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_TRANSCODE_CONTAINERTYPE, MF_VERSION,
};
use windows::Win32::System::Com::CoTaskMemFree;

use crate::guard::is_dangerous;

/// Windows counts time in steps of 100 nanoseconds.
const TICKS_PER_SECOND: u64 = 10_000_000;
/// A crash costs about so much of the end of a recording.
const FRAGMENT: u64 = 2 * TICKS_PER_SECOND;

/// How a file is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The usual one. It can only be read once it was completed.
    Whole,
    /// In fragments, each complete in itself: what was written can be read whatever happens to the program.
    Fragments,
}

/// Starts Media Foundation, once for the program.
pub fn ready() -> Result<()> {
    static STARTED: OnceLock<Result<()>> = OnceLock::new();
    // SAFETY: it may be called from any thread; it is never shut down, as the program needs it to its end.
    STARTED.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }).clone()
}

/// Two numbers in one, as a size or a rate is written.
pub fn pair(one: u32, other: u32) -> u64 {
    u64::from(one) << 32 | u64::from(other)
}

/// They come before a reader or a writer, so they start Media Foundation: a reader may be the first to need it.
pub fn attributes() -> Result<IMFAttributes> {
    ready()?;
    let mut made = None;
    // SAFETY: the pointer lives for the call.
    unsafe { MFCreateAttributes(&raw mut made, 4) }?;
    made.ok_or_else(Error::empty)
}

/// A media type of one of the two kinds.
pub fn media_type(major: &GUID) -> Result<IMFMediaType> {
    ready()?;
    // SAFETY: the constants live for the program.
    unsafe {
        let made = MFCreateMediaType()?;
        made.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
        Ok(made)
    }
}

/// How a writer takes what it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// It holds back whoever writes faster than it can encode.
    Encoding,
    /// It takes everything at once. Held back, a copy of a video with few pictures would never end: the writer waits for the next
    /// picture, which comes only behind the sound it does not take.
    Copying,
}

pub fn writer(path: &Path, layout: Layout, hardware: bool, pace: Pace) -> Result<IMFSinkWriter> {
    let wishes = attributes()?;
    let container = match layout {
        Layout::Whole => &MFTranscodeContainerType_MPEG4,
        Layout::Fragments => &MFTranscodeContainerType_FMPEG4,
    };
    // SAFETY: the constants live for the program, the path for the call.
    unsafe {
        wishes.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, container)?;
        wishes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hardware.into())?;
        wishes.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, (pace == Pace::Copying).into())?;
        if pace == Pace::Encoding && !hardware {
            // the encoder of Windows else keeps a row of pictures for each core: half a gigabyte on twelve of them, before the first
            // one has come. It is as quick without, and the pictures are no worse
            wishes.SetUINT32(&MF_LOW_LATENCY, 1)?;
        }
        if layout == Layout::Fragments {
            // older versions of Windows do not know it and choose the length themselves
            wishes.SetUINT64(&MF_MPEG4SINK_MIN_FRAGMENT_DURATION, FRAGMENT)?;
        }
        MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &wishes)
    }
}

/// Whether the encoder in the graphics card may be used for pictures of this size. That of Intel reads past the end of a picture
/// whose width is no multiple of 16, and takes the whole program down with it. That of AMD is known to fail in many ways, and
/// one that has ended this program before is not asked again.
pub fn hardware_may(width: u32, height: u32) -> bool {
    /// The most blocks of 16 x 16 points that it takes.
    const MOST_BLOCKS: u32 = 36_864;
    let fits = width.is_multiple_of(16)
        && width.max(height) <= 4096
        && width.div_ceil(16) * height.div_ceil(16) <= MOST_BLOCKS;
    let name = encoder_name();
    !is_dangerous() && !name.contains("AMD") && (fits || !name.contains("Intel"))
}

/// Asked once: the graphics card stays the same.
fn encoder_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let name = first_encoder().unwrap_or_default();
        tracing::info!("the encoder of the graphics card: {name}, dangerous: {}", is_dangerous());
        name
    })
}

/// The name of the encoder that Windows takes when the graphics card has one.
fn first_encoder() -> Result<String> {
    ready()?;
    let wanted = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    // SAFETY: Windows makes a list of `count` entries, which are taken out of it before it is given back.
    unsafe {
        let which = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
        MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, which, None, Some(&raw const wanted), &raw mut list, &raw mut count)?;
        let found: Vec<IMFActivate> = (0..count as usize).filter_map(|i| (*list.add(i)).take()).collect();
        CoTaskMemFree(Some(list.cast_const().cast()));
        let Some(first) = found.first() else { return Ok(String::new()) };
        let (mut text, mut length) = (PWSTR::null(), 0);
        first.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &raw mut text, &raw mut length)?;
        let name = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        Ok(name)
    }
}

/// Copies videos of the same format one after the other into a file with the usual layout. Nothing is encoded again, so it is
/// quick and loses nothing. A file that a crash has cut off is copied up to where it ends. Tells how long the copy is, in ticks.
pub fn copy(parts: &[&Path], to: &Path) -> Result<i64> {
    ready()?;
    let mut end = 0;
    let mut open: Option<(IMFSinkWriter, Vec<Option<u32>>)> = None;
    for part in parts {
        // SAFETY: the path lives for the call.
        let reader = unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(*part), None) }?;
        let streams = streams_of(&reader)?;
        let (writer, places) = match &mut open {
            Some(open) => open,
            None => open.insert(writer_for(&streams, to)?),
        };
        end = append(&reader, writer, places, end)?;
    }
    let Some((writer, _)) = open else { return Err(Error::empty()) };
    // SAFETY: a plain call.
    unsafe { writer.Finalize() }?;
    Ok(end)
}

/// When each picture of a video is seen, in their order. They are not decoded, so it is about as quick as reading the file; after
/// `patience` it is given up.
pub fn times(path: &Path, patience: Duration) -> Result<Option<Vec<Duration>>> {
    ready()?;
    let (begun, first) = (Instant::now(), MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned());
    // SAFETY: the path lives for the call.
    let reader = unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path), None) }?;
    // SAFETY: plain calls. Only the pictures are read.
    unsafe {
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false)?;
        reader.SetStreamSelection(first, true)?;
    }
    let mut times = Vec::new();
    loop {
        if begun.elapsed() > patience {
            return Ok(None);
        }
        let (mut flags, mut at, mut sample) = (0, 0, None);
        // SAFETY: the pointers live for the call.
        unsafe {
            reader.ReadSample(first, 0, None, Some(&raw mut flags), Some(&raw mut at), Some(&raw mut sample))?;
        }
        if sample.is_some() {
            times.push(Duration::from_nanos(at.unsigned_abs() * 100));
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
            break;
        }
    }
    // some encoders write them in another order than they are seen in
    times.sort_unstable();
    Ok(Some(times))
}

/// The format of each stream of a video, and `None` for one that is neither picture nor sound.
fn streams_of(reader: &IMFSourceReader) -> Result<Vec<Option<IMFMediaType>>> {
    let mut streams = Vec::new();
    // SAFETY: plain calls; a number that no stream has ends the loop.
    unsafe {
        while let Ok(kind) = reader.GetNativeMediaType(number(streams.len()), 0) {
            let major = kind.GetMajorType()?;
            let wanted = major == MFMediaType_Video || major == MFMediaType_Audio;
            reader.SetStreamSelection(number(streams.len()), wanted)?;
            streams.push(wanted.then_some(kind));
        }
    }
    Ok(streams)
}

fn number(place: usize) -> u32 {
    u32::try_from(place).unwrap_or(u32::MAX)
}

fn writer_for(streams: &[Option<IMFMediaType>], to: &Path) -> Result<(IMFSinkWriter, Vec<Option<u32>>)> {
    let writer = writer(to, Layout::Whole, true, Pace::Copying)?;
    let mut places = Vec::new();
    // SAFETY: the types live for the calls.
    unsafe {
        for kind in streams {
            let Some(kind) = kind else {
                places.push(None);
                continue;
            };
            let place = writer.AddStream(kind)?;
            writer.SetInputMediaType(place, kind, None)?;
            places.push(Some(place));
        }
        writer.BeginWriting()?;
    }
    Ok((writer, places))
}

/// Writes everything of `reader` behind `begin` and tells where it ends.
fn append(reader: &IMFSourceReader, writer: &IMFSinkWriter, places: &[Option<u32>], begin: i64) -> Result<i64> {
    let (mut open, mut end) = (places.iter().flatten().count(), begin);
    while open > 0 {
        let (mut stream, mut flags, mut at, mut sample) = (0, 0, 0, None);
        let read = {
            let (stream, flags) = (Some(&raw mut stream), Some(&raw mut flags));
            let any = MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned();
            // SAFETY: the pointers live for the call.
            unsafe { reader.ReadSample(any, 0, stream, flags, Some(&raw mut at), Some(&raw mut sample)) }
        };
        if let Err(error) = read {
            // the end of a file that was cut off; what came before it is whole
            if end == begin {
                return Err(error);
            }
            break;
        }
        let place = places.get(stream as usize).copied().flatten();
        if let (Some(sample), Some(place)) = (sample, place) {
            // SAFETY: the sample lives for the calls.
            unsafe {
                sample.SetSampleTime(begin + at)?;
                writer.WriteSample(place, &sample)?;
                end = end.max(begin + at + sample.GetSampleDuration().unwrap_or(0));
            }
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
            open -= 1;
        }
    }
    Ok(end)
}
