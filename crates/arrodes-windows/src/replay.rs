//! The last moments, kept as a row of short files of which the oldest is always thrown away.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use arrodes_core::port::{PortError, PortResult};
use windows::core::Error;

use crate::encoder::{Pixels, VideoWriter};
use crate::media::Layout;
use crate::record::{Format, Sink};

/// How long one part is, in ticks of 100 nanoseconds.
const PART: i64 = 5 * 10_000_000;

/// Begins the names of the folders for parts.
const FOLDER: &str = "arrodes-replay-";

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A finished part, or one whose file is still being closed.
struct Part {
    path: PathBuf,
    length: Duration,
    closing: Option<JoinHandle<Result<(), Error>>>,
}

/// The finished parts, oldest first. The folder goes with the last owner.
#[derive(Clone)]
pub struct Parts(Arc<Kept>);

struct Kept {
    folder: PathBuf,
    parts: Mutex<VecDeque<Part>>,
    /// While parts are being joined none is thrown away.
    joining: AtomicBool,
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
        self.0.joining.store(true, Ordering::Release);
        let joined = self.join_newest(length, to);
        self.0.joining.store(false, Ordering::Release);
        joined
    }

    /// The list is only locked for a moment each time: the recording goes on meanwhile and adds to it.
    fn join_newest(&self, length: Duration, to: &Path) -> PortResult<Duration> {
        let newest: Vec<_> =
            self.all().iter_mut().rev().map(|part| (part.path.clone(), part.length, part.closing.take())).collect();
        let mut wanted = Vec::new();
        let mut have = Duration::ZERO;
        for (path, part, closing) in newest {
            let whole = closing.is_none_or(|closing| matches!(closing.join(), Ok(Ok(()))));
            if !whole {
                // it costs its seconds, not the whole, and the next time nobody asks for it again
                arrodes_core::log::note("a part of the last moments could not be written");
                self.all().retain(|part| part.path != path);
                let _ = std::fs::remove_file(path);
            } else if have < length {
                have += part;
                wanted.insert(0, path);
            }
        }
        if wanted.is_empty() {
            return Err(PortError::failed("replay", "nothing is kept yet"));
        }
        // from the beginning of a part, where a picture stands by itself: nothing has to be encoded again
        let parts: Vec<&Path> = wanted.iter().map(PathBuf::as_path).collect();
        let written = crate::media::copy(&parts, to).map_err(|e| {
            let _ = std::fs::remove_file(to);
            PortError::failed("replay", e)
        })?;
        Ok(Duration::from_nanos(written.unsigned_abs() * 100))
    }
}

/// Throws away what an earlier run of the app could not, because it was ended by force. Only one copy runs at a time.
pub fn forget_old() {
    let old = std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten();
    for folder in old.filter(|entry| entry.file_name().to_string_lossy().starts_with(FOLDER)) {
        let _ = std::fs::remove_dir_all(folder.path());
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
    encoder: Box<dyn VideoWriter>,
    path: PathBuf,
    first: i64,
    last: i64,
}

impl Rolling {
    pub fn new(keep: Duration) -> std::io::Result<Self> {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("{FOLDER}{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let kept = Parts(Arc::new(Kept { folder, parts: Mutex::default(), joining: AtomicBool::new(false) }));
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
        if self.kept.0.joining.load(Ordering::Acquire) {
            return;
        }
        let mut total: Duration = parts.iter().map(|part| part.length).sum();
        while let Some(oldest) =
            parts.front().map(|part| part.length).filter(|oldest| total.saturating_sub(*oldest) >= self.keep)
        {
            total -= oldest;
            if let Some(mut part) = parts.pop_front() {
                // the recording does not wait for a file that nobody wants any more
                std::thread::spawn(move || {
                    let _ = part.closing.take().map(JoinHandle::join);
                    let _ = std::fs::remove_file(part.path);
                });
            }
        }
    }
}

impl Sink for Rolling {
    fn has_room(&self) -> bool {
        self.open.as_ref().is_none_or(|open| open.encoder.has_room())
    }

    fn frame(&mut self, pixels: Pixels, at: i64) -> Result<(), Error> {
        if self.open.as_ref().is_some_and(|open| at - open.first >= PART) {
            self.next_part();
        }
        if self.open.is_none() {
            let Some(format) = self.format else { return Ok(()) };
            let path = self.kept.0.folder.join(format!("{at:020}.mp4"));
            self.open = Some(Open { encoder: format.encoder(&path, Layout::Whole)?, path, first: at, last: at });
        }
        self.open.as_mut().map_or(Ok(()), |open| {
            open.last = at;
            open.encoder.frame(pixels, at)
        })
    }

    fn sound(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.open.as_mut().map_or(Ok(()), |open| open.encoder.sound(bytes))
    }

    fn close(&mut self) -> Result<(), Error> {
        self.next_part();
        Ok(())
    }
}
