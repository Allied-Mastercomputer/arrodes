//! Small pictures of what is in the library, read once each and away from the interface.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use arrodes_core::bitmap::Bitmap;
use arrodes_core::library::{Entry, Kind};
use arrodes_core::port::{PortResult, System};
use arrodes_core::project::{Project, SCREEN};
use arrodes_core::steps::Steps;
use gpui_kit::{Context, RenderImage, SharedString};

use super::support::to_image;

/// Pixels of a small picture: enough for a tile on a monitor at 200%.
const WIDTH: u32 = 480;
const HEIGHT: u32 = 300;
/// Pixels of the picture beside the pointer when a file is dragged.
pub const DRAGGED: (u32, u32) = (160, 100);

/// A small picture and what is said on it.
#[derive(Clone)]
pub struct Thumb {
    /// `None` when the file cannot be read.
    pub image: Option<Arc<RenderImage>>,
    pub tag: SharedString,
    /// How large the file is; nothing for a folder.
    pub bytes: u64,
    /// It can still be edited, and no video was made of it yet.
    pub unexported: bool,
    /// Goes along with the pointer when the file is dragged.
    pub small: Option<Arc<Bitmap>>,
}

pub struct Thumbs {
    system: System,
    /// `None` while it is being read.
    known: HashMap<PathBuf, Option<Thumb>>,
    /// One is read at a time: a whole screen is in memory while its small picture is made.
    turn: Arc<Mutex<()>>,
}

impl Thumbs {
    pub fn new(system: System) -> Self {
        Self { system, known: HashMap::new(), turn: Arc::default() }
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.known.len()
    }

    pub fn get(&self, entry: &Entry) -> Option<&Thumb> {
        self.known.get(&entry.path)?.as_ref()
    }

    /// Reads what is not known yet. The view is drawn again after each one.
    pub fn read(&mut self, entries: impl IntoIterator<Item = Entry>, cx: &mut Context<'_, Self>) {
        for entry in entries {
            if self.known.contains_key(&entry.path) {
                continue;
            }
            self.known.insert(entry.path.clone(), None);
            let (system, path) = (self.system.clone(), entry.path.clone());
            let turn = self.turn.clone();
            let reading = cx.background_executor().spawn(async move {
                let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
                read(&system, &entry)
            });
            cx.spawn(async move |this, cx| {
                let thumb = reading.await;
                let _ = this.update(cx, |thumbs, cx| {
                    thumbs.known.insert(path, Some(thumb));
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

fn read(system: &System, entry: &Entry) -> Thumb {
    let extension = entry.path.extension().unwrap_or_default().to_string_lossy().to_uppercase();
    let project =
        || system.library.read_text(&Project::file(&entry.path)).ok().and_then(|text| Project::from_text(&text));
    let (picture, tag): (PortResult<Bitmap>, String) = match entry.kind {
        Kind::Picture => (system.files.load_picture(&entry.path), extension),
        Kind::Video if extension == "GIF" => (system.files.load_picture(&entry.path), extension),
        Kind::Video => {
            let first = system.films.pictures(&entry.path, &[Duration::ZERO], HEIGHT).map(|mut all| all.swap_remove(0));
            (first, system.films.open(&entry.path).map_or(extension, |film| super::done::clock(film.length)))
        }
        Kind::Project => {
            let screen = project().map_or_else(|| entry.path.join(SCREEN), |project| project.screen(&entry.path));
            let first = system.films.pictures(&screen, &[Duration::ZERO], HEIGHT).map(|mut all| all.swap_remove(0));
            (first, system.films.open(&screen).map_or(String::new(), |film| super::done::clock(film.length)))
        }
        Kind::Steps => {
            let first = system.files.load_picture(&entry.path.join(Steps::picture_name(0)));
            let files = system.library.count(&entry.path);
            (first, files.saturating_sub(1).to_string())
        }
    };
    let picture = picture.ok().map(|picture| picture.fitted(WIDTH, HEIGHT));
    let bytes = if entry.kind == Kind::Video { system.library.size(&entry.path) } else { 0 };
    let unexported = entry.kind == Kind::Project && !project().is_some_and(|project| project.exported);
    let small = picture.as_ref().map(|picture| Arc::new(picture.fitted(DRAGGED.0, DRAGGED.1)));
    Thumb { image: picture.as_ref().map(to_image), tag: tag.into(), bytes, unexported, small }
}
