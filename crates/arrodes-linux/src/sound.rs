//! The microphone and what the machine plays, through the sound server of the desktop (`PipeWire` or `PulseAudio`).

use arrodes_core::port::Microphone;
use gstreamer as gst;
use gstreamer::prelude::*;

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
                // the name the sound server knows it by is the one its source is given
                let source = device.create_element(None).ok()?;
                source.find_property("device")?;
                let id = source.property::<Option<String>>("device")?;
                // what a speaker plays is not a microphone
                (!id.ends_with(".monitor")).then(|| (id, device.display_name().to_string()))
            })
            .collect();
        monitor.stop();
        found
    }
}
