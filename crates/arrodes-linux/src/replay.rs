//! The last moments, kept by the splitting muxer of `GStreamer` as a row of short files of which the oldest goes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use arrodes_core::port::{PortError, PortResult, Replay, Report};
use gstreamer as gst;
use gstreamer::prelude::*;

use crate::media::Fault;
use crate::record::Capture;

/// How long one part is.
const PART: Duration = Duration::from_secs(5);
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

/// The folder of the parts, which goes with its owner.
pub struct Rolling {
    folder: PathBuf,
    keep: Duration,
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
        Ok(Self { folder, keep })
    }

    /// Tells the muxer where to write and how many parts to hold: enough for what is kept, and the one being written.
    pub fn set_up(&self, mux: &gst::Element) -> Result<(), Fault> {
        let pattern = self.folder.join("%06d.mp4");
        mux.set_property("location", pattern.to_str().ok_or_else(|| Fault::of("the path is not text"))?);
        mux.set_property("max-size-time", u64::try_from(PART.as_nanos()).unwrap_or(u64::MAX));
        mux.set_property(
            "max-files",
            u32::try_from(self.keep.as_secs().div_ceil(PART.as_secs()) + 2).unwrap_or(u32::MAX),
        );
        Ok(())
    }

    pub fn running(self, capture: Capture) -> Running {
        Running { capture, rolling: self }
    }

    /// The parts, the oldest first.
    fn parts(&self) -> Vec<PathBuf> {
        let mut parts: Vec<PathBuf> =
            std::fs::read_dir(&self.folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        parts.sort();
        parts
    }
}

pub struct Running {
    /// Stopped first: the capture ends before its folder goes.
    capture: Capture,
    rolling: Rolling,
}

impl Replay for Running {
    fn save(&mut self, length: Duration, to: &Path) -> PortResult<Report> {
        let failed = |e: Fault| PortError::failed("replay", e);
        let mux = self.capture.mux.as_ref().ok_or_else(|| failed(Fault::of("nothing is kept")))?;
        let before = self.rolling.parts().len();
        let newest = self.rolling.parts().pop();
        // closes the part being written, so that the last seconds are in a whole file
        mux.emit_by_name::<()>("split-now", &[]);
        let asked = Instant::now();
        while self.rolling.parts().pop() == newest && asked.elapsed() < SPLIT {
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut parts = self.rolling.parts();
        // the one just begun has nothing in it yet
        if parts.len() > 1 && (parts.len() > before || parts.last() != newest.as_ref()) {
            parts.pop();
        }
        let wanted = usize::try_from(length.as_secs().div_ceil(PART.as_secs())).unwrap_or(usize::MAX);
        let from = parts.len().saturating_sub(wanted.max(1));
        let parts: Vec<&Path> = parts[from..].iter().map(PathBuf::as_path).collect();
        let written = crate::media::copy(&parts, to).map_err(|fault| {
            let _ = std::fs::remove_file(to);
            failed(fault)
        })?;
        Ok(Report { path: to.to_owned(), length: written, marks: Vec::new(), problems: Vec::new() })
    }
}
