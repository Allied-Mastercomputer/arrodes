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
use windows::Media::Editing::{MediaClip, MediaComposition, MediaTrimmingPreference};
use windows::Media::MediaProperties::{MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::{MediaTranscoder, TranscodeFailureReason};
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};

use crate::edited::{self, Stills};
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
        edited::about(path).map_err(failed)
    }

    fn rate(&self, path: &Path) -> Option<u32> {
        let times = crate::media::times(path, PATIENCE).inspect_err(|error| {
            tracing::warn!("the rate of a video is not known: {error}");
        });
        seen_rate(&times.ok()??)
    }

    fn pictures(&self, path: &Path, moments: &[Duration], height: u32) -> PortResult<Vec<Bitmap>> {
        let mut stills = Stills::open(path, height).map_err(failed)?;
        moments.iter().map(|moment| stills.at(*moment).map_err(failed)).collect()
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

/// A new, empty file for Windows to write into; an old one of that name is replaced.
pub fn target(path: &Path) -> Result<StorageFile> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().unwrap_or_default();
    StorageFolder::GetFolderFromPathAsync(&HSTRING::from(folder))?
        .join()?
        .CreateFileAsync(&HSTRING::from(name), CreationCollisionOption::ReplaceExisting)?
        .join()
}

/// A reason when Windows says beforehand that it cannot do it.
fn write_mp4(from: &Path, cut: Cut, quality: Quality, to: &Path) -> Result<Option<TranscodeFailureReason>> {
    let about = edited::about(from)?;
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

fn write_gif(from: &Path, cut: Cut, quality: Quality, to: &Path) -> PortResult<()> {
    let bad = |e: gif::EncodingError| PortError::failed("gif", e);
    let mut stills = Stills::open(from, quality.max_height.min(GIF_HEIGHT)).map_err(failed)?;
    let pause = Duration::from_secs(1) / quality.fps.clamp(1, GIF_FPS);
    let file = File::create(to).map_err(|e| PortError::failed("gif", e))?;
    let mut gif = GifFile::new(BufWriter::new(file), stills.size()).map_err(bad)?;
    let moments = std::iter::successors(Some(cut.from), |last| Some(*last + pause)).take_while(|m| *m < cut.to);
    for moment in moments {
        gif.add(&stills.at(moment).map_err(failed)?, pause).map_err(bad)?;
    }
    gif.finish().map_err(bad)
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
