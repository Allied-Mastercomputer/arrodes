//! What recording, replay and finished videos share of `GStreamer`: building pipelines, reading pictures and joining files.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arrodes_core::bitmap::Bitmap;
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_pbutils::Discoverer;
use gstreamer_video as gst_video;
use gstreamer_video::prelude::*;

/// Why `GStreamer` or a device did not do what was asked, in its own words.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct Fault(String);

impl Fault {
    pub fn of(why: impl std::fmt::Display) -> Self {
        Self(why.to_string())
    }
}

fn told(error: impl std::fmt::Display) -> Fault {
    Fault::of(error)
}

pub fn clock(time: Duration) -> gst::ClockTime {
    gst::ClockTime::from_nseconds(u64::try_from(time.as_nanos()).unwrap_or(u64::MAX - 1))
}

/// A pipeline that stops and lets go of its devices when it is dropped.
pub struct Line(pub gst::Pipeline);

impl Line {
    pub fn new(description: &str) -> Result<Self, Fault> {
        let element = gst::parse::launch(description).map_err(told)?;
        element.downcast::<gst::Pipeline>().map(Self).map_err(|_| Fault::of("not a pipeline"))
    }

    pub fn element(&self, name: &str) -> Result<gst::Element, Fault> {
        self.0.by_name(name).ok_or_else(|| Fault::of(format_args!("no element {name}")))
    }

    pub fn sink(&self, name: &str) -> Result<gst_app::AppSink, Fault> {
        self.element(name)?.downcast().map_err(|_| Fault::of(format_args!("{name} is not an appsink")))
    }

    pub fn source(&self, name: &str) -> Result<gst_app::AppSrc, Fault> {
        self.element(name)?.downcast().map_err(|_| Fault::of(format_args!("{name} is not an appsrc")))
    }

    /// A text of an element is set on it, never written into the description.
    pub fn set(&self, name: &str, property: &str, value: &str) -> Result<(), Fault> {
        self.element(name)?.set_property(property, value);
        Ok(())
    }

    /// Paths are set on the element, never written into the description: no quoting can go wrong.
    pub fn at(&self, name: &str, path: &Path) -> Result<(), Fault> {
        let text = path.to_str().ok_or_else(|| Fault::of("the path is not text"))?;
        self.element(name)?.set_property("location", text);
        Ok(())
    }

    pub fn state(&self, state: gst::State) -> Result<(), Fault> {
        self.0.set_state(state).map(drop).map_err(|e| self.fault().unwrap_or_else(|| told(e)))
    }

    /// What has gone wrong, if something has.
    pub fn fault(&self) -> Option<Fault> {
        let message = self.0.bus()?.pop_filtered(&[gst::MessageType::Error])?;
        match message.view() {
            gst::MessageView::Error(error) => Some(Fault::of(error.error())),
            _ => None,
        }
    }

    /// What has gone wrong and the name of the element it came from.
    pub fn fault_of(&self) -> Option<(String, Fault)> {
        let message = self.0.bus()?.pop_filtered(&[gst::MessageType::Error])?;
        let from = message.src().map_or_else(String::new, |source| source.name().to_string());
        match message.view() {
            gst::MessageView::Error(error) => Some((from, Fault::of(error.error()))),
            _ => None,
        }
    }

    /// Waits until everything has passed through, at most `patience`.
    pub fn wait_for_end(&self, patience: Duration) -> Result<(), Fault> {
        let bus = self.0.bus().ok_or_else(|| Fault::of("no bus"))?;
        let kinds = [gst::MessageType::Eos, gst::MessageType::Error];
        match bus.timed_pop_filtered(clock(patience), &kinds).as_ref().map(|message| message.view()) {
            Some(gst::MessageView::Eos(_)) => Ok(()),
            Some(gst::MessageView::Error(error)) => Err(Fault::of(error.error())),
            _ => Err(Fault::of("it does not come to an end")),
        }
    }

    /// Waits until the pipeline has reached the state that was asked for.
    pub fn settle(&self) -> Result<(), Fault> {
        let (changed, ..) = self.0.state(gst::ClockTime::from_seconds(10));
        changed.map(drop).map_err(|e| self.fault().unwrap_or_else(|| told(e)))
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

/// The picture of a sample in `BGRx`, without the padding of its rows.
pub fn picture(sample: &gst::Sample) -> Option<Bitmap> {
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer()?, &info).ok()?;
    let (width, height) = (info.width(), info.height());
    let (row, stride) = (width as usize * 4, usize::try_from(frame.plane_stride()[0]).ok()?);
    let data = frame.plane_data(0).ok()?;
    let mut pixels = Vec::with_capacity(row * height as usize);
    for line in data.chunks(stride).take(height as usize) {
        pixels.extend_from_slice(line.get(..row)?);
    }
    // the fourth byte of BGRx says nothing
    pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
    Bitmap::new(width, height, pixels)
}

/// The caps of raw frames as the layers draw them.
pub fn raw_caps(width: u32, height: u32, fps: u32) -> gst::Caps {
    let side = |side: u32| i32::try_from(side).unwrap_or(i32::MAX);
    gst::Caps::builder("video/x-raw")
        .field("format", "BGRx")
        .field("width", side(width))
        .field("height", side(height))
        .field("framerate", gst::Fraction::new(side(fps), 1))
        .build()
}

fn works(description: &str) -> bool {
    Line::new(description)
        .and_then(|line| line.state(gst::State::Playing).and_then(|()| line.wait_for_end(Duration::from_secs(5))))
        .is_ok()
}

/// The first H.264 encoder that does encode on this machine: being installed does not say that the graphics card can.
/// The encoders of the card come first, then the ones that use the processor.
pub fn video_encoder(width: u32, height: u32, fps: u32, bps: u64) -> Result<String, Fault> {
    let (kbps, key) = ((bps / 1000).max(100), fps.max(1) * 2);
    // told, so that no player has to guess the colours; a video this small is read as older television by every player
    let colours = if height > 576 { ",colorimetry=bt709" } else { "" };
    let ways = [
        ("vah264enc", format!("video/x-raw,format=NV12{colours} ! vah264enc bitrate={kbps} key-int-max={key}")),
        ("vah264lpenc", format!("video/x-raw,format=NV12{colours} ! vah264lpenc bitrate={kbps} key-int-max={key}")),
        ("nvh264enc", format!("video/x-raw,format=NV12{colours} ! nvh264enc bitrate={kbps} gop-size={key}")),
        ("x264enc", format!("video/x-raw,format=I420{colours} ! x264enc bitrate={kbps} key-int-max={key} speed-preset=veryfast tune=zerolatency")),
        ("openh264enc", format!("video/x-raw,format=I420{colours} ! openh264enc bitrate={bps} gop-size={key}")),
    ];
    ways.into_iter()
        .filter(|(name, _)| gst::ElementFactory::find(name).is_some())
        .find(|(_, encoder)| {
            works(&format!(
                "videotestsrc num-buffers=3 ! video/x-raw,width={width},height={height} ! videoconvert ! {encoder} ! fakesink"
            ))
        })
        .map(|(_, encoder)| format!("videoconvert ! {encoder} ! h264parse"))
        .ok_or_else(|| Fault::of("no H.264 encoder; install the GStreamer \"ugly\" or \"bad\" plugins"))
}

pub fn audio_encoder() -> Result<&'static str, Fault> {
    [
        ("avenc_aac", "avenc_aac bitrate=128000 ! aacparse"),
        ("voaacenc", "voaacenc bitrate=128000 ! aacparse"),
        ("opusenc", "opusenc ! opusparse"),
    ]
    .into_iter()
    .find(|(name, _)| gst::ElementFactory::find(name).is_some())
    .map(|(_, encoder)| encoder)
    .ok_or_else(|| Fault::of("no audio encoder"))
}

/// What a video file holds: its length, its size and whether it has sound.
pub fn about(path: &Path) -> Result<(Duration, u32, u32, bool), Fault> {
    let uri = gst::glib::filename_to_uri(path, None).map_err(told)?;
    let found = Discoverer::new(gst::ClockTime::from_seconds(20)).and_then(|d| d.discover_uri(&uri)).map_err(told)?;
    let video = found.video_streams().into_iter().next().ok_or_else(|| Fault::of("there is no video in the file"))?;
    let length = found.duration().map_or(Duration::ZERO, |time| Duration::from_nanos(time.nseconds()));
    Ok((length, video.width(), video.height(), !found.audio_streams().is_empty()))
}

/// When each picture of an MP4 is seen, in their order. They are not decoded, so it is about as quick as reading the file;
/// after `patience` it is given up.
pub fn times(path: &Path, patience: Duration) -> Result<Option<Vec<Duration>>, Fault> {
    let begun = Instant::now();
    let read =
        Line::new("filesrc name=file ! qtdemux name=demux demux.video_0 ! queue ! appsink name=video sync=false")?;
    read.at("file", path)?;
    let sink = read.sink("video")?;
    read.state(gst::State::Playing)?;
    let mut times = Vec::new();
    loop {
        let left = patience.saturating_sub(begun.elapsed());
        if left.is_zero() {
            return Ok(None);
        }
        // a file that is no MP4 ends with an error and never brings a picture
        if let Some(sample) = sink.try_pull_sample(clock(left.min(Duration::from_millis(200)))) {
            let time = sample.buffer().and_then(gst::BufferRef::pts);
            times.extend(time.map(|time| Duration::from_nanos(time.nseconds())));
        } else if sink.is_eos() {
            break;
        } else if let Some(fault) = read.fault() {
            return Err(fault);
        }
    }
    // some encoders write them in another order than they are seen in
    times.sort_unstable();
    Ok(Some(times))
}

/// Hands every sample of `from` to `to`, its times moved by `offset` nanoseconds; `end` follows the latest end.
fn pass_on(from: &gst_app::AppSink, to: gst_app::AppSrc, offset: u64, end: Arc<AtomicU64>) {
    let callbacks = gst_app::AppSinkCallbacks::builder().new_sample(move |sink| {
        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
        let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else { return Ok(gst::FlowSuccess::Ok) };
        let mut buffer = buffer.copy();
        let moved = gst::ClockTime::from_nseconds(offset);
        {
            let buffer = buffer.make_mut();
            buffer.set_pts(buffer.pts().map(|time| time + moved));
            buffer.set_dts(buffer.dts().map(|time| time + moved));
            if let Some(time) = buffer.pts() {
                let length = buffer.duration().unwrap_or(gst::ClockTime::ZERO);
                end.fetch_max((time + length).nseconds(), Ordering::Relaxed);
            }
        }
        if to.caps().is_none() {
            to.set_caps(Some(&caps.to_owned()));
        }
        to.push_buffer(buffer)
    });
    from.set_callbacks(callbacks.build());
}

/// Copies videos of the same format one after the other into one plain MP4, without encoding them again. One that was
/// cut off is copied up to where it ends. Tells how long the copy is.
pub fn copy(parts: &[&Path], to: &Path) -> Result<Duration, Fault> {
    // a file that was cut off can end in the middle of a picture; one that is whole is not touched
    for part in parts {
        if let Err(error) = arrodes_common::fragments::trim(part) {
            arrodes_core::log::note(format_args!("{} is taken as it is: {error}", part.display()));
        }
    }
    let known: Vec<(PathBuf, bool)> =
        parts.iter().filter_map(|part| about(part).ok().map(|(.., sound)| (part.to_path_buf(), sound))).collect();
    if known.is_empty() {
        return Err(Fault::of("nothing of it can be read"));
    }
    let sound = known.iter().all(|(_, sound)| *sound);
    let audio_in =
        if sound { " appsrc name=audio format=time block=true max-bytes=4000000 ! queue ! mux.audio_%u" } else { "" };
    // every stream names its pad: a source that has no caps yet would take whichever is free
    let out = Line::new(&format!(
        "appsrc name=video format=time block=true max-bytes=32000000 ! queue ! mux.video_%u mp4mux name=mux faststart=true ! filesink name=file{audio_in}"
    ))?;
    out.at("file", to)?;
    let (video, audio) = (out.source("video")?, if sound { Some(out.source("audio")?) } else { None });
    out.state(gst::State::Playing)?;
    let end = Arc::new(AtomicU64::new(0));
    for (part, _) in &known {
        let audio_out = if sound { " demux.audio_0 ! queue ! appsink name=audio sync=false" } else { "" };
        let read = Line::new(&format!(
            "filesrc name=file ! qtdemux name=demux demux.video_0 ! queue ! h264parse ! video/x-h264,stream-format=avc,alignment=au ! appsink name=video sync=false{audio_out}"
        ))?;
        read.at("file", part)?;
        let offset = end.load(Ordering::Relaxed);
        pass_on(&read.sink("video")?, video.clone(), offset, end.clone());
        if let Some(audio) = &audio {
            pass_on(&read.sink("audio")?, audio.clone(), offset, end.clone());
        }
        read.state(gst::State::Playing)?;
        // a file that was cut off ends with an error: what came before it is there
        if let Err(fault) = read.wait_for_end(Duration::from_secs(600)) {
            arrodes_core::log::note(format_args!("a part of the video ends early: {fault}"));
        }
    }
    let _ = video.end_of_stream();
    if let Some(audio) = &audio {
        let _ = audio.end_of_stream();
    }
    out.wait_for_end(Duration::from_secs(120))?;
    Ok(Duration::from_nanos(end.load(Ordering::Relaxed)))
}
