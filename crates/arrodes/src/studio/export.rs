//! Makes the video of an edited recording while the person goes on with something else.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arrodes_core::export::{Choice, ExportPlan, Format};
use arrodes_core::library::{kind_of_file, Kind};
use arrodes_core::port::POLL;
use arrodes_core::project::Project;
use gpui_kit::Context;

use super::{Studio, StudioEvent};

/// How far an export is, or how it ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Export {
    /// `part` goes from 0 to 1. The time that is left is told once it can be guessed.
    Running {
        part: f32,
        left: Option<Duration>,
    },
    Done {
        path: PathBuf,
        bytes: u64,
    },
    Failed(String),
}

/// What the running export is told and tells.
#[derive(Default)]
pub(super) struct Exporting {
    pub state: Option<Export>,
    /// The recording or the video it is made of.
    of: PathBuf,
    stop: Arc<AtomicBool>,
}

/// Thousandths, as an export tells them from its own thread.
const WHOLE: f32 = 1000.0;

impl Studio {
    /// How far the video of this recording is; nothing when none is made of it.
    #[must_use]
    pub fn exporting(&self, of: &Path) -> Option<&Export> {
        self.export.state.as_ref().filter(|_| self.export.of == of)
    }

    /// The video that was made last, and of what.
    #[must_use]
    pub fn exported(&self) -> Option<(PathBuf, PathBuf)> {
        match &self.export.state {
            Some(Export::Done { path, .. }) => Some((self.export.of.clone(), path.clone())),
            _ => None,
        }
    }

    /// Whether any video is being made. There is one at a time: two would each take twice as long.
    #[must_use]
    pub fn is_exporting(&self) -> bool {
        matches!(self.export.state, Some(Export::Running { .. }))
    }

    /// Makes the video of a recording, in the folder for videos or in one that was chosen for it.
    pub fn export_edited(
        &mut self,
        folder: PathBuf,
        project: Project,
        plan: ExportPlan,
        into: Option<&Path>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.is_exporting() {
            return;
        }
        let (told, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
        let state = Some(Export::Running { part: 0.0, left: None });
        self.export = Exporting { state, of: folder.clone(), stop: stop.clone() };
        cx.emit(StudioEvent::ExportChanged);
        let ending = plan.format.extension();
        // what is made of a finished video is called like it; the window in front now has nothing to do with it
        let to = match folder.file_stem().filter(|_| kind_of_file(&folder) == Some(Kind::Video)) {
            Some(name) => self.path_named(into, &name.to_string_lossy(), ending),
            None => self.new_path_in(into, ending),
        };
        let system = self.system.clone();
        let (tell, stopped, begun) = (told.clone(), stop, Instant::now());
        let job = move || {
            let hear = |part: f32| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "thousandths")]
                tell.store((part.clamp(0.0, 1.0) * WHOLE) as u32, Ordering::Relaxed);
                !stopped.load(Ordering::Relaxed)
            };
            let made = system.films.export_edited(&folder, &project, &plan, &to, &hear);
            let stopped = stopped.load(Ordering::Relaxed);
            if stopped || made.is_err() {
                // half a file is worth nothing and would stand in the library
                let _ = system.library.remove(&to);
            }
            let bytes = system.library.size(&to);
            made.map(|()| (!stopped).then_some((to, bytes)))
        };
        Self::work(cx, job, |studio, made, cx| {
            studio.export.state = match made {
                Ok(Some((path, bytes))) => Some(Export::Done { path, bytes }),
                Ok(None) => None,
                // stopping it is no fault
                Err(_) if studio.export.stop.load(Ordering::Relaxed) => None,
                Err(error) => Some(Export::Failed(error.to_string())),
            };
            studio.refresh_library(cx);
            cx.emit(StudioEvent::ExportChanged);
        });
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(POLL * 4).await;
            let runs = this.update(cx, |studio, cx| {
                let Some(Export::Running { part, left }) = studio.export.state.as_mut() else { return false };
                #[allow(clippy::cast_precision_loss, reason = "thousandths")]
                let now = told.load(Ordering::Relaxed) as f32 / WHOLE;
                if (now - *part).abs() > f32::EPSILON {
                    *part = now;
                    // the first moments say nothing about the rest
                    let past = begun.elapsed();
                    *left = (now > 0.05).then(|| past.mul_f32((1.0 - now) / now));
                    cx.emit(StudioEvent::ExportChanged);
                }
                true
            });
            if !runs.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    /// Makes a GIF of a whole video, beside it.
    pub fn make_gif(&mut self, video: PathBuf, cx: &mut Context<'_, Self>) {
        const LEAST: u32 = 16;
        self.read_film(video.clone(), 1, LEAST, cx, move |studio, read, cx| {
            let Some((film, _)) = read else { return };
            let (size, fps) = ((film.width, film.height), studio.settings().fps);
            let mut choice = Choice::new(film.length, size, studio.settings().limit(), false, fps);
            choice.format = Format::Gif;
            let Some(plan) = choice.plan() else { return };
            let length = u64::try_from(film.length.as_millis()).unwrap_or(u64::MAX);
            let project = Project::of_video(video.clone(), size, fps, length);
            studio.export_edited(video, project, plan, None, cx);
        });
    }

    pub fn stop_export(&mut self, cx: &mut Context<'_, Self>) {
        self.export.stop.store(true, Ordering::Relaxed);
        cx.emit(StudioEvent::ExportChanged);
    }

    /// The person has seen how it ended.
    pub fn forget_export(&mut self, cx: &mut Context<'_, Self>) {
        if !self.is_exporting() {
            self.export.state = None;
            cx.emit(StudioEvent::ExportChanged);
        }
    }
}
