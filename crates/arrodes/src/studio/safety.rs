//! Keeps a copy of a drawing while it is worked on, so that it is still there after a crash, a kill or a power cut.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use arrodes_core::drawing::work::Work;
use arrodes_core::library::{LAYERS, UNFINISHED, UNSAVED};
use arrodes_core::port::{PortResult, System};

/// How long after a change the copy is made. What is drawn meanwhile is in it too.
pub const SOON: Duration = Duration::from_secs(4);

#[derive(Default)]
struct Kept {
    last: Option<PathBuf>,
    count: u32,
    /// The drawing was closed by the person: nothing is written any more.
    over: bool,
}

/// The copy of one drawing. It is written anew each time and the one before goes after that, so a crash in the middle leaves one that
/// can be read.
#[derive(Clone)]
pub struct Safety {
    system: System,
    folder: PathBuf,
    name: String,
    kept: Arc<Mutex<Kept>>,
}

impl Safety {
    pub fn new(system: System, folder: &Path) -> Self {
        let name = crate::clock::stamp();
        Self { system, folder: folder.to_owned(), name, kept: Arc::default() }
    }

    /// Writes the drawing as it is now. It takes a moment.
    pub fn keep(&self, work: &Work) -> PortResult<()> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.over {
            return Ok(());
        }
        kept.count += 1;
        let name = format!("{UNFINISHED}{} {}{UNSAVED}", self.name, kept.count);
        let path = self.system.library.free_path(&self.folder, &name, LAYERS);
        // never on the thread of the interface: whoever keeps a drawing does it in the background
        let files = self.system.files.clone();
        files.save_layers(work, &path)?;
        if let Some(before) = kept.last.replace(path) {
            self.system.library.remove(&before)?;
        }
        Ok(())
    }

    /// The copy is needed no longer: the drawing has a file, or the person let it go. `over`: for good.
    pub fn forget(&self, over: bool) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.over |= over;
        if let Some(Err(error)) = kept.last.take().map(|path| self.system.library.remove(&path)) {
            tracing::warn!("the copy of a drawing stays: {error}");
        }
    }
}

/// Gives the copies that a crash has left the names of drawings that wait to be saved. How many there are comes back.
pub fn rescue(system: &System, folder: &Path) -> usize {
    let whole = |path: &PathBuf| {
        let reads = system.files.load_layers(path).is_ok();
        if !reads {
            tracing::warn!("the copy of a drawing is not whole");
            let _ = system.library.remove(path);
        }
        reads
    };
    let named = |path: PathBuf| {
        let name = path.file_stem()?.to_string_lossy().trim_start_matches(UNFINISHED).to_owned();
        system
            .library
            .rename(&path, &name)
            .inspect_err(|error| tracing::warn!("a drawing is not rescued: {error}"))
            .ok()
    };
    system.library.cut_off(folder).into_iter().filter(whole).filter_map(named).count()
}
