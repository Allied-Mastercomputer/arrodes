//! The microphone and what the machine plays, through the sound server of the desktop (`PipeWire` or `PulseAudio`).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use arrodes_core::port::{Loudness, Microphone};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use crate::media::Line;

/// The source of `GStreamer` for both: the microphone, and what a speaker plays.
pub const MICROPHONE: &str = "pulsesrc";
pub const SYSTEM: &str = "pulsesrc";
/// The device that hears what the usual speaker plays.
pub const MONITOR: &str = "@DEFAULT_MONITOR@";

/// Why a source cannot be heard. `None` as the device asks for the one the system uses.
pub fn problem_of(source: &str, device: Option<&str>) -> Option<String> {
    Line::new(&format!("{source} name=from ! fakesink"))
        .and_then(|line| {
            if let Some(device) = device {
                line.set("from", "device", device)?;
            }
            line.state(gst::State::Playing)?;
            line.settle()
        })
        .err()
        .map(|fault| fault.to_string())
}

pub struct DefaultMicrophone;

impl Microphone for DefaultMicrophone {
    fn problem(&self, id: Option<&str>) -> Option<String> {
        // one that was unplugged is no reason for silence: the usual one is taken then
        if id.is_some_and(|id| problem_of(MICROPHONE, Some(id)).is_none()) {
            return None;
        }
        problem_of(MICROPHONE, None)
    }

    fn all(&self) -> Vec<(String, String)> {
        let monitor = gst::DeviceMonitor::new();
        monitor.add_filter(Some("Audio/Source"), None);
        if monitor.start().is_err() {
            return Vec::new();
        }
        let found = monitor
            .devices()
            .into_iter()
            .filter_map(|device| {
                // the name of the node is what the source of the sound server is given
                let id = device.properties().and_then(|about| about.get::<String>("node.name").ok()).or_else(|| {
                    let source = device.create_element(None).ok()?;
                    source.find_property("device")?;
                    source.property::<Option<String>>("device")
                })?;
                // what a speaker plays is not a microphone
                (!id.ends_with(".monitor")).then(|| (id, device.display_name().to_string()))
            })
            .collect();
        monitor.stop();
        found
    }

    fn listen(&self, id: Option<&str>) -> Option<Box<dyn Loudness>> {
        let chosen = id.filter(|id| problem_of(MICROPHONE, Some(id)).is_none());
        let line = Line::new(&format!(
            "{MICROPHONE} name=from ! audioconvert ! audio/x-raw,format=S16LE,channels=1 ! appsink name=heard sync=false max-buffers=4 drop=true"
        ))
        .ok()?;
        if let Some(chosen) = chosen {
            line.set("from", "device", chosen).ok()?;
        }
        let loudest = Arc::new(AtomicU32::new(0));
        let heard = loudest.clone();
        let callbacks = gst_app::AppSinkCallbacks::builder().new_sample(move |sink| {
            let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
            if let Some(bytes) = sample.buffer().and_then(|buffer| buffer.map_readable().ok()) {
                let peak = bytes.as_chunks::<2>().0.iter().map(|two| i16::from_le_bytes(*two).unsigned_abs()).max();
                heard.fetch_max(peak.unwrap_or_default().into(), Ordering::Relaxed);
            }
            Ok(gst::FlowSuccess::Ok)
        });
        line.sink("heard").ok()?.set_callbacks(callbacks.build());
        line.state(gst::State::Playing).ok()?;
        Some(Box::new(Listening { _line: line, loudest }))
    }
}

/// A microphone that is only listened to. Dropping it closes the microphone.
struct Listening {
    _line: Line,
    /// The loudest sample since it was asked last.
    loudest: Arc<AtomicU32>,
}

impl Loudness for Listening {
    #[allow(clippy::cast_precision_loss, reason = "a sample of 16 bits")]
    fn now(&self) -> f32 {
        (self.loudest.swap(0, Ordering::Relaxed) as f32 / f32::from(i16::MAX)).min(1.0)
    }
}
