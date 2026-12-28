//! The last moments, kept by the splitting muxer of `GStreamer` as a row of short files of which the oldest goes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use arrodes_core::port::{PortError, PortResult, Replay, Report};
use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_video as gst_video;

use crate::media::{Fault, Line};
use crate::record::Capture;

/// How long one part is.
const PART: Duration = Duration::from_secs(5);
/// Parts held beyond those that are needed for what is kept: some come out short.
const SPARE: u64 = 4;
/// How long the muxer may take to begin a new file when asked.
const SPLIT: Duration = Duration::from_secs(3);
/// Begins the names of the folders for parts.
const FOLDER: &str = "arrodes-replay-";

static NEXT: AtomicU32 = AtomicU32::new(0);

/// Where parts are kept: a folder of the runtime, which is in memory.
fn base() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// Throws away what an earlier run of the app could not, because it was ended by force. Only one copy runs at a time.
pub fn forget_old() {
    let old = std::fs::read_dir(base()).into_iter().flatten().flatten();
    for folder in old.filter(|entry| entry.file_name().to_string_lossy().starts_with(FOLDER)) {
        let _ = std::fs::remove_dir_all(folder.path());
    }
}

/// The parts that are complete, the oldest first, each with how long it is.
type Closed = Arc<Mutex<Vec<(PathBuf, Duration)>>>;

fn lock(closed: &Closed) -> MutexGuard<'_, Vec<(PathBuf, Duration)>> {
    closed.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The folder of the parts, which goes with its owner.
pub struct Rolling {
    folder: PathBuf,
    keep: Duration,
    closed: Closed,
}

impl Drop for Rolling {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Rolling {
    pub fn new(keep: Duration) -> std::io::Result<Self> {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = base().join(format!("{FOLDER}{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        Ok(Self { folder, keep, closed: Closed::default() })
    }

    /// Tells the muxer where to write and how many parts to hold: enough for what is kept, and some to spare.
    pub fn set_up(&self, line: &Line, mux: &gst::Element) -> Result<(), Fault> {
        // every message is seen as it is posted: whoever looks for faults on the bus throws the others away
        if let Some(bus) = line.0.bus() {
            let closed = self.closed.clone();
            bus.set_sync_handler(move |_, message| {
                if let Some(part) = told_closed(message) {
                    let mut closed = lock(&closed);
                    // the oldest files are gone by now
                    closed.retain(|(part, _)| part.exists());
                    closed.push(part);
                }
                gst::BusSyncReply::Pass
            });
        }
        let pattern = self.folder.join("%06d.mp4");
        mux.set_property("location", pattern.to_str().ok_or_else(|| Fault::of("the path is not text"))?);
        mux.set_property("max-size-time", u64::try_from(PART.as_nanos()).unwrap_or(u64::MAX));
        mux.set_property(
            "max-files",
            u32::try_from(self.keep.as_secs().div_ceil(PART.as_secs()) + SPARE).unwrap_or(u32::MAX),
        );
        Ok(())
    }

    pub fn running(self, capture: Capture) -> Running {
        Running { capture, rolling: self }
    }
}

pub struct Running {
    /// Stopped first: the capture ends before its folder goes.
    capture: Capture,
    rolling: Rolling,
}

/// The part a message of the muxer says to be complete, and how long it is.
fn told_closed(message: &gst::Message) -> Option<(PathBuf, Duration)> {
    let told = message.structure().filter(|told| told.name() == "splitmuxsink-fragment-closed")?;
    let part = told.get::<String>("location").ok()?;
    let long = told.get::<gst::ClockTime>("fragment-duration").ok()?;
    Some((PathBuf::from(part), Duration::from_nanos(long.nseconds())))
}

impl Replay for Running {
    fn save(&mut self, length: Duration, to: &Path) -> PortResult<Report> {
        let failed = |e: Fault| PortError::failed("replay", e);
        let mux = self.capture.mux.clone().ok_or_else(|| failed(Fault::of("nothing is kept")))?;
        let before = lock(&self.rolling.closed).last().map(|(part, _)| part.clone());
        // ends the part being written after what has been filmed so far: it closes with the next picture that
        // stands for itself, which the encoder is asked for at once
        mux.emit_by_name::<()>("split-after", &[]);
        if let Some(pad) = mux.static_pad("video") {
            pad.push_event(gst_video::UpstreamForceKeyUnitEvent::builder().all_headers(true).build());
        }
        let asked = Instant::now();
        while lock(&self.rolling.closed).last().map(|(part, _)| part) == before.as_ref() && asked.elapsed() < SPLIT {
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut closed = lock(&self.rolling.closed).clone();
        closed.retain(|(part, _)| part.exists());
        // the muxer also makes short parts, so what is kept is counted by how long the parts really are
        let mut held = Duration::ZERO;
        let mut from = closed.len();
        while from > 0 && held < length {
            from -= 1;
            held += closed[from].1;
        }
        let parts: Vec<&Path> = closed[from..].iter().map(|(part, _)| part.as_path()).collect();
        let written = crate::media::copy(&parts, to).map_err(|fault| {
            let _ = std::fs::remove_file(to);
            failed(fault)
        })?;
        Ok(Report { path: to.to_owned(), length: written, marks: Vec::new(), problems: Vec::new() })
    }
}
