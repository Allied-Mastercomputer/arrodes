//! Reads, cuts, joins and converts finished videos with what Windows brings along.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use arrodes_common::fragments::trim;
use arrodes_core::bitmap::{fit_into, Bitmap};
use arrodes_core::drawing::scene::Writer;
use arrodes_core::export::{seen_rate, Cut, ExportPlan, Format, Quality, GIF_FPS};
use arrodes_core::gifs::GifFile;
use arrodes_core::port::{Film, Films, PortError, PortResult};
use arrodes_core::project::Project;
use windows::core::{Result, HSTRING};
use windows::Foundation::TimeSpan;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
use windows::Media::Editing::{MediaClip, MediaComposition, MediaTrimmingPreference, VideoFramePrecision};
use windows::Media::MediaProperties::{MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::{MediaTranscoder, TranscodeFailureReason};
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};

use windows_collections::IIterable;

use crate::cameras::to_bitmap;
use crate::edited;
use crate::media::hardware_may;

/// A GIF with a larger picture gets too large to send.
const GIF_HEIGHT: u32 = 480;
/// A very long video is not read through only to know its rate.
const PATIENCE: Duration = Duration::from_secs(5);

/// The media functions of Windows.
pub struct MediaFoundation {
    /// Writes the keys into an edited video.
    pub writer: Arc<dyn Writer>,
}

impl Films for MediaFoundation {
    fn play(&self, folder: &Path, project: &Project, from: Duration) -> Box<dyn Send> {
        Box::new(crate::player::play(folder, project, arrodes_core::project::millis(from)))
    }

    fn open(&self, path: &Path) -> PortResult<Film> {
        clip(path).and_then(|clip| film(&clip)).map_err(failed)
    }

    fn rate(&self, path: &Path) -> Option<u32> {
        let times = crate::media::times(path, PATIENCE).inspect_err(|error| {
            arrodes_core::log::note(format_args!("the rate of a video is not known: {error}"));
        });
        seen_rate(&times.ok()??)
    }

    fn pictures(&self, path: &Path, moments: &[Duration], height: u32) -> PortResult<Vec<Bitmap>> {
        let reader = Reader::open(path, height).map_err(failed)?;
        reader.pictures(moments).map_err(failed)
    }

    fn copy(&self, parts: &[&Path], to: &Path) -> PortResult<Duration> {
        for part in parts {
            // one that was cut off ends in the middle of something, and would be refused as a whole
            if !trim(part).map_err(|error| PortError::failed("video file", error))? {
                return Err(PortError::failed("video file", "it ended before anything was in it"));
            }
        }
        let length = crate::media::copy(parts, to).map_err(|e| {
            let _ = std::fs::remove_file(to);
            failed(e)
        })?;
        Ok(Duration::from_nanos(length.unsigned_abs() * 100))
    }

    fn export(&self, from: &Path, plan: &ExportPlan, to: &Path) -> PortResult<()> {
        match plan.format {
            Format::Mp4 => write_mp4(from, plan.cut, plan.quality, to).map_err(failed)?,
            Format::Gif => return write_gif(from, plan.cut, plan.quality, to),
        }
        .map_or(Ok(()), |reason| Err(PortError::failed("video", format!("cannot be converted ({})", reason.0))))
    }

    fn edited_picture(&self, folder: &Path, project: &Project, at: Duration, height: u32) -> PortResult<Bitmap> {
        edited::picture(folder, project, at, height, &*self.writer)
    }

    fn export_edited(
        &self,
        folder: &Path,
        project: &Project,
        plan: &ExportPlan,
        to: &Path,
        told: &dyn Fn(f32) -> bool,
    ) -> PortResult<()> {
        edited::export(folder, project, plan, to, told, &*self.writer)
    }

    fn loudness(&self, path: &Path, count: usize) -> PortResult<Vec<f32>> {
        edited::loudness(path, count)
    }
}

fn failed(error: windows::core::Error) -> PortError {
    PortError::failed("video", error)
}

fn span(time: Duration) -> TimeSpan {
    TimeSpan { Duration: i64::try_from(time.as_nanos() / 100).unwrap_or(i64::MAX) }
}

fn clip(path: &Path) -> Result<MediaClip> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    MediaClip::CreateFromFileAsync(&file)?.join()
}

fn film(clip: &MediaClip) -> Result<Film> {
    let picture = clip.GetVideoEncodingProperties()?;
    let length = Duration::from_nanos(clip.OriginalDuration()?.Duration.unsigned_abs() * 100);
    Ok(Film { length, width: picture.Width()?, height: picture.Height()? })
}

/// A new, empty file for Windows to write into; an old one of that name is replaced.
pub fn target(path: &Path) -> Result<StorageFile> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default();
    StorageFolder::GetFolderFromPathAsync(&HSTRING::from(folder))?
        .join()?
        .CreateFileAsync(&HSTRING::from(name), CreationCollisionOption::ReplaceExisting)?
        .join()
}

/// Reads single pictures of a video.
struct Reader {
    film: MediaComposition,
    size: (u32, u32),
    length: Duration,
}

impl Reader {
    fn open(path: &Path, height: u32) -> Result<Self> {
        let clip = clip(path)?;
        let about = film(&clip)?;
        let film = MediaComposition::new()?;
        film.Clips()?.Append(&clip)?;
        Ok(Self { film, size: fit_into((about.width, about.height), (u32::MAX, height)), length: about.length })
    }

    fn pictures(&self, moments: &[Duration]) -> Result<Vec<Bitmap>> {
        // there is no picture at the very end
        let last = self.length.saturating_sub(Duration::from_millis(1));
        let moments: Vec<TimeSpan> = moments.iter().map(|moment| span((*moment).min(last))).collect();
        let (width, height) = (self.size.0.cast_signed(), self.size.1.cast_signed());
        let all = self.film.GetThumbnailsAsync(
            &IIterable::<TimeSpan>::from(moments),
            width,
            height,
            VideoFramePrecision::NearestFrame,
        )?;
        let empty = || Bitmap::filled(self.size.0, self.size.1, [0, 0, 0, 255]);
        all.join()?
            .into_iter()
            .map(|stream| {
                let picture = BitmapDecoder::CreateAsync(&stream)?
                    .join()?
                    .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?
                    .join()?;
                Ok(to_bitmap(&picture)?.unwrap_or_else(empty))
            })
            .collect()
    }
}

/// A reason when Windows says beforehand that it cannot do it.
fn write_mp4(from: &Path, cut: Cut, quality: Quality, to: &Path) -> Result<Option<TranscodeFailureReason>> {
    let about = film(&clip(from)?)?;
    let (width, height) = fit_into((about.width, about.height), (u32::MAX, quality.max_height));
    let profile = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::HD1080p)?;
    let video = profile.Video()?;
    video.SetWidth(width & !1)?;
    video.SetHeight(height & !1)?;
    video.SetBitrate(u32::try_from(quality.video_bps).unwrap_or(u32::MAX))?;
    let rate = video.FrameRate()?;
    rate.SetNumerator(quality.fps)?;
    rate.SetDenominator(1)?;
    if quality.audio_bps == 0 {
        profile.SetAudio(None)?;
    } else {
        profile.Audio()?.SetBitrate(u32::try_from(quality.audio_bps).unwrap_or(u32::MAX))?;
    }
    let work = MediaTranscoder::new()?;
    work.SetHardwareAccelerationEnabled(hardware_may(width & !1, height & !1))?;
    work.SetAlwaysReencode(true)?;
    work.SetTrimStartTime(span(cut.from))?;
    // zero means the end of the video
    work.SetTrimStopTime(if cut.to < about.length { span(cut.to) } else { TimeSpan::default() })?;
    let source = StorageFile::GetFileFromPathAsync(&HSTRING::from(from))?.join()?;
    let ready = work.PrepareFileTranscodeAsync(&source, &target(to)?, &profile)?.join()?;
    if !ready.CanTranscode()? {
        return Ok(Some(ready.FailureReason()?));
    }
    ready.TranscodeAsync()?.join()?;
    Ok(None)
}

/// Pictures that are asked for together: one after the other takes many times as long.
const AT_ONCE: usize = 12;

fn write_gif(from: &Path, cut: Cut, quality: Quality, to: &Path) -> PortResult<()> {
    let bad = |e: gif::EncodingError| PortError::failed("gif", e);
    let reader = Reader::open(from, quality.max_height.min(GIF_HEIGHT)).map_err(failed)?;
    let pause = Duration::from_secs(1) / quality.fps.clamp(1, GIF_FPS);
    let file = File::create(to).map_err(|e| PortError::failed("gif", e))?;
    let mut gif = GifFile::new(BufWriter::new(file), reader.size).map_err(bad)?;
    let mut moments = std::iter::successors(Some(cut.from), |last| Some(*last + pause)).take_while(|m| *m < cut.to);
    loop {
        let some: Vec<Duration> = moments.by_ref().take(AT_ONCE).collect();
        if some.is_empty() {
            return gif.finish().map_err(bad);
        }
        for picture in reader.pictures(&some).map_err(failed)? {
            gif.add(&picture, pause).map_err(bad)?;
        }
    }
}

/// Puts videos of the same format one after the other, without the first `skip`.
pub fn join(parts: &[PathBuf], skip: Duration, to: &Path) -> PortResult<()> {
    let work = || -> Result<TranscodeFailureReason> {
        let film = MediaComposition::new()?;
        let mut skip = skip;
        for part in parts {
            let clip = clip(part)?;
            let length = Duration::from_nanos(clip.OriginalDuration()?.Duration.unsigned_abs() * 100);
            let here = skip.min(length.saturating_sub(Duration::from_millis(100)));
            clip.SetTrimTimeFromStart(span(here))?;
            skip = skip.saturating_sub(here);
            film.Clips()?.Append(&clip)?;
        }
        let profile = film.CreateDefaultEncodingProfile()?;
        film.RenderToFileWithProfileAsync(&target(to)?, MediaTrimmingPreference::Precise, &profile)?.join()
    };
    match work().map_err(failed)? {
        TranscodeFailureReason::None => Ok(()),
        reason => Err(PortError::failed("replay", format!("cannot be joined ({})", reason.0))),
    }
}
