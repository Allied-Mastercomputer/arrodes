//! Finished videos: what they hold, their pictures, cutting and encoding them anew, joining them.
//!
//! Cutting is done with two pipelines: one reads and seeks, the other writes. A seek through an encoding pipeline that
//! ends in a muxer is where `GStreamer` programs commonly fail.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use arrodes_core::bitmap::{fit_into, Bitmap};
use arrodes_core::drawing::scene::Writer;
use arrodes_core::export::{seen_rate, Cut, ExportPlan, Format, Quality};
use arrodes_core::gifs::GifFile;
use arrodes_core::port::{Film, Films, PortError, PortResult};
use arrodes_core::project::{self, Project};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use crate::edited;
use crate::media::{self, clock, Fault, Line};
use crate::player;

/// A very long video is not read through only to know its rate.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long a whole export may take.
const EXPORT: Duration = Duration::from_secs(3600);

fn failed(why: impl std::fmt::Display) -> PortError {
    PortError::failed("video file", why)
}

/// A pipeline that reads `from`, with its decoder named `in`.
fn reader(from: &Path, branches: &str) -> Result<Line, Fault> {
    let line = Line::new(&format!("uridecodebin name=in {branches}"))?;
    let uri = gst::glib::filename_to_uri(from, None).map_err(Fault::of)?;
    line.element("in")?.set_property("uri", uri.as_str());
    Ok(line)
}

/// Brings the reader to the part of the cut.
fn seek(line: &Line, cut: Cut) -> Result<(), Fault> {
    line.state(gst::State::Paused)?;
    line.settle()?;
    let flags = gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE;
    line.0.seek(1.0, flags, gst::SeekType::Set, clock(cut.from), gst::SeekType::Set, clock(cut.to)).map_err(Fault::of)
}

/// Hands the samples of the cut to `to`, their times counted from its beginning.
fn forward(from: &gst_app::AppSink, to: gst_app::AppSrc, begin: gst::ClockTime) {
    let callbacks = gst_app::AppSinkCallbacks::builder().new_sample(move |sink| {
        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
        let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else { return Ok(gst::FlowSuccess::Ok) };
        let mut buffer = buffer.copy();
        let time = buffer.pts().map(|time| time.saturating_sub(begin));
        buffer.make_mut().set_pts(time);
        if to.caps().is_none() {
            to.set_caps(Some(&caps.to_owned()));
        }
        to.push_buffer(buffer)
    });
    from.set_callbacks(callbacks.build());
}

/// The size of the video: at most as high as asked, its sides in proportion and even.
fn size_of(width: u32, height: u32, max_height: u32) -> (u32, u32) {
    let (width, height) =
        if height > max_height { fit_into((width, height), (u32::MAX / 2, max_height)) } else { (width, height) };
    (width & !1, height & !1)
}

/// The raw pictures of a video at a size and rate.
fn pictures_at(size: (u32, u32), fps: u32) -> String {
    format!(
        "in. ! queue ! videoconvert ! videorate ! videoscale ! video/x-raw,format=BGRx,width={},height={},framerate={fps}/1,pixel-aspect-ratio=1/1 ! appsink name=video sync=false max-buffers=4",
        size.0, size.1
    )
}

fn write_mp4(from: &Path, cut: Cut, quality: Quality, to: &Path) -> Result<(), Fault> {
    let (_, width, height, sound) = media::about(from)?;
    let size = size_of(width, height, quality.max_height);
    let sound = sound && quality.audio_bps > 0;
    let audio_read = if sound {
        " in. ! queue ! audioconvert ! audioresample ! audio/x-raw,format=F32LE,rate=48000,channels=2,layout=interleaved ! appsink name=audio sync=false max-buffers=16"
    } else {
        ""
    };
    let read = reader(from, &format!("{}{audio_read}", pictures_at(size, quality.fps)))?;
    let encoder = media::video_encoder(size.0, size.1, quality.fps, quality.video_bps)?;
    let audio_write = if sound {
        format!(" appsrc name=audio format=time block=true ! audioconvert ! {} ! queue ! mux.", media::audio_encoder()?)
    } else {
        String::new()
    };
    let out = Line::new(&format!(
        "mp4mux name=mux faststart=true ! filesink name=file appsrc name=video format=time block=true max-bytes=64000000 ! {encoder} ! queue ! mux.{audio_write}"
    ))?;
    out.at("file", to)?;
    let video = out.source("video")?;
    let audio = if sound { Some(out.source("audio")?) } else { None };
    out.state(gst::State::Playing)?;
    seek(&read, cut)?;
    forward(&read.sink("video")?, video.clone(), clock(cut.from));
    if let Some(audio) = &audio {
        forward(&read.sink("audio")?, audio.clone(), clock(cut.from));
    }
    read.state(gst::State::Playing)?;
    read.wait_for_end(EXPORT)?;
    let _ = video.end_of_stream();
    if let Some(audio) = &audio {
        let _ = audio.end_of_stream();
    }
    out.wait_for_end(EXPORT)
}

fn write_gif(from: &Path, cut: Cut, quality: Quality, to: &Path) -> Result<(), Fault> {
    let (_, width, height, _) = media::about(from)?;
    let size = size_of(width, height, quality.max_height);
    let fps = quality.fps.clamp(1, 30);
    let read = reader(from, &pictures_at(size, fps))?;
    let file = BufWriter::new(File::create(to).map_err(Fault::of)?);
    let gif = Arc::new(Mutex::new(Some(GifFile::new(file, size).map_err(Fault::of)?)));
    let writing = gif.clone();
    let time = Duration::from_secs(1) / fps;
    let callbacks = gst_app::AppSinkCallbacks::builder().new_sample(move |sink| {
        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
        let mut gif = writing.lock().unwrap_or_else(PoisonError::into_inner);
        if let (Some(gif), Some(picture)) = (gif.as_mut(), media::picture(&sample)) {
            gif.add(&picture, time).map_err(|_| gst::FlowError::Error)?;
        }
        Ok(gst::FlowSuccess::Ok)
    });
    seek(&read, cut)?;
    read.sink("video")?.set_callbacks(callbacks.build());
    read.state(gst::State::Playing)?;
    read.wait_for_end(EXPORT)?;
    let gif = gif.lock().unwrap_or_else(PoisonError::into_inner).take();
    gif.map_or(Ok(()), |gif| gif.finish().map_err(Fault::of))
}

pub struct Gstreamer {
    /// Writes the keys into an edited video.
    pub writer: Arc<dyn Writer>,
}

impl Films for Gstreamer {
    fn open(&self, path: &Path) -> PortResult<Film> {
        let (length, width, height, _) = media::about(path).map_err(failed)?;
        Ok(Film { length, width, height })
    }

    fn rate(&self, path: &Path) -> Option<u32> {
        let times = media::times(path, PATIENCE).inspect_err(|fault| {
            arrodes_core::log::note(format_args!("the rate of a video is not known: {fault}"));
        });
        seen_rate(&times.ok()??)
    }

    fn pictures(&self, path: &Path, moments: &[Duration], height: u32) -> PortResult<Vec<Bitmap>> {
        let (length, width, full, _) = media::about(path).map_err(failed)?;
        let size = size_of(width, full, height);
        let read = reader(
            path,
            &format!(
                "in. ! videoconvert ! videoscale ! video/x-raw,format=BGRx,width={},height={},pixel-aspect-ratio=1/1 ! appsink name=video sync=false max-buffers=1",
                size.0, size.1
            ),
        )
        .map_err(failed)?;
        let sink = read.sink("video").map_err(failed)?;
        read.state(gst::State::Paused).map_err(failed)?;
        read.settle().map_err(failed)?;
        moments
            .iter()
            .map(|moment| {
                // the end of a video has no picture any more
                let at = (*moment).min(length.saturating_sub(Duration::from_millis(100)));
                read.0.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, clock(at)).map_err(failed)?;
                read.settle().map_err(failed)?;
                let sample = sink.pull_preroll().map_err(failed)?;
                media::picture(&sample).ok_or_else(|| failed("a picture cannot be read"))
            })
            .collect()
    }

    fn export(&self, from: &Path, plan: &ExportPlan, to: &Path) -> PortResult<()> {
        let (length, ..) = media::about(from).map_err(failed)?;
        let cut = plan.cut.inside(length);
        let written = match plan.format {
            Format::Mp4 => write_mp4(from, cut, plan.quality, to),
            Format::Gif => write_gif(from, cut, plan.quality, to),
        };
        written.map_err(|why| {
            let _ = std::fs::remove_file(to);
            failed(why)
        })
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

    fn play(&self, folder: &Path, project: &Project, from: Duration) -> Box<dyn Send> {
        Box::new(player::play(folder, project, project::millis(from)))
    }

    fn loudness(&self, path: &Path, count: usize) -> PortResult<Vec<f32>> {
        edited::loudness(path, count)
    }

    fn copy(&self, parts: &[&Path], to: &Path) -> PortResult<Duration> {
        media::copy(parts, to).map_err(failed)
    }
}
