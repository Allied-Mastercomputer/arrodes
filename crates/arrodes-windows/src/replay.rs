//! The last moments, kept as a row of short files of which the oldest is always thrown away.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use arrodes_core::port::{PortError, PortResult};
use windows_capture::encoder::{VideoEncoder, VideoEncoderError};

use crate::films;
use crate::record::{Format, Sink};

/// How long one part is, in ticks of 100 nanoseconds.
const PART: i64 = 5 * 10_000_000;

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A finished part, or one whose file is still being closed.
struct Part {
    path: PathBuf,
    length: Duration,
    closing: Option<JoinHandle<Result<(), VideoEncoderError>>>,
}

/// The finished parts, oldest first. The folder goes with the last owner.
#[derive(Clone)]
pub struct Parts(Arc<Kept>);

struct Kept {
    folder: PathBuf,
    parts: Mutex<VecDeque<Part>>,
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Parts {
    fn all(&self) -> MutexGuard<'_, VecDeque<Part>> {
        self.0.parts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes the last `length` into one file and returns how long it became.
    pub fn join(&self, length: Duration, to: &Path) -> PortResult<Duration> {
        let mut parts = self.all();
        let mut wanted = Vec::new();
        let mut have = Duration::ZERO;
        for part in parts.iter_mut().rev() {
            if have >= length {
                break;
            }
            let closed = part.closing.take().map_or(Ok(()), |closing| closing.join().unwrap_or(Ok(())));
            closed.map_err(|e| PortError::failed("replay", e))?;
            have += part.length;
            wanted.insert(0, part.path.clone());
        }
        if wanted.is_empty() {
            return Err(PortError::failed("replay", "nothing is kept yet"));
        }
        films::join(&wanted, have.saturating_sub(length), to)?;
        Ok(have.min(length))
    }
}

/// Writes part after part.
pub struct Rolling {
    kept: Parts,
    keep: Duration,
    format: Option<Format>,
    open: Option<Open>,
}

struct Open {
    encoder: VideoEncoder,
    path: PathBuf,
    first: i64,
    last: i64,
}

impl Rolling {
    pub fn new(keep: Duration) -> std::io::Result<Self> {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("arrodes-replay-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let kept = Parts(Arc::new(Kept { folder, parts: Mutex::default() }));
        Ok(Self { kept, keep, format: None, open: None })
    }

    pub fn parts(&self) -> Parts {
        self.kept.clone()
    }

    pub fn with_format(self, format: Format) -> Self {
        Self { format: Some(format), ..self }
    }

    /// Hands the open part to a thread that closes its file, and throws away what is too old.
    fn next_part(&mut self) {
        let Some(open) = self.open.take() else { return };
        let length = Duration::from_nanos((open.last - open.first).unsigned_abs() * 100);
        let closing = std::thread::spawn(move || open.encoder.finish());
        let mut parts = self.kept.all();
        parts.push_back(Part { path: open.path, length, closing: Some(closing) });
        let mut total: Duration = parts.iter().map(|part| part.length).sum();
        while let Some(oldest) =
            parts.front().map(|part| part.length).filter(|oldest| total.saturating_sub(*oldest) >= self.keep)
        {
            total -= oldest;
            if let Some(mut part) = parts.pop_front() {
                if let Some(closing) = part.closing.take() {
                    let _ = closing.join();
                }
                let _ = std::fs::remove_file(part.path);
            }
        }
    }
}

impl Sink for Rolling {
    fn frame(&mut self, pixels: &[u8], at: i64) -> Result<(), VideoEncoderError> {
        if self.open.as_ref().is_some_and(|open| at - open.first >= PART) {
            self.next_part();
        }
        if self.open.is_none() {
            let Some(format) = self.format else { return Ok(()) };
            let path = self.kept.0.folder.join(format!("{at:020}.mp4"));
            self.open = Some(Open { encoder: format.encoder(&path)?, path, first: at, last: at });
        }
        self.open.as_mut().map_or(Ok(()), |open| {
            open.last = at;
            open.encoder.send_frame_buffer(pixels, at)
        })
    }

    fn sound(&mut self, bytes: &[u8]) -> Result<(), VideoEncoderError> {
        self.open.as_mut().map_or(Ok(()), |open| open.encoder.send_audio_buffer(bytes, 0))
    }

    fn close(&mut self) -> Result<(), VideoEncoderError> {
        self.next_part();
        Ok(())
    }
}
