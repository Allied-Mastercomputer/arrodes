//! How large a file gets, learned by writing pieces of it. Every window that makes a video tells it the same way.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use arrodes_core::export::{Choice, ExportPlan};
use arrodes_core::port::POLL;
use arrodes_core::project::Project;
use gpui_kit::{Context, Task};

use super::file_side::Makes;

/// A choice that stands for so long is tried. Somebody who goes through all of them waits for none.
const CHOSEN: Duration = POLL.saturating_mul(10);

/// Pieces of the video are being written. It ends when this is dropped.
pub struct Trial {
    wanted: Arc<AtomicBool>,
    _work: Task<()>,
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Relaxed);
    }
}

/// A window that tells how large its file gets.
pub trait Tries: Makes {
    fn choice(&mut self) -> Option<&mut Choice>;
    fn trial(&mut self) -> &mut Option<Trial>;
    /// Where the recording is, what becomes of it, and how the file is written for what was chosen.
    fn work(&self, plan: ExportPlan) -> Option<(PathBuf, Project, ExportPlan)>;
}

/// What is told at first is reckoned from the recording. What was done to it since, and how the encoder takes it, only a trial tells.
pub fn try_size<V: Tries>(screen: &mut V, cx: &mut Context<'_, V>) {
    *screen.trial() = None;
    let Some(chosen) = screen.choice().and_then(|choice| choice.untried()) else { return };
    let Some((path, project, plan)) = screen.work(chosen) else { return };
    let studio = screen.studio().read(cx);
    // a recording needs the machine more
    if studio.is_exporting() || !studio.session().is_idle() {
        return;
    }
    let films = studio.system().films.clone();
    let wanted = Arc::new(AtomicBool::new(true));
    let goes_on = wanted.clone();
    let work = cx.spawn(async move |screen, cx| {
        cx.background_executor().timer(CHOSEN).await;
        let job = cx
            .background_executor()
            .spawn(async move { films.weigh_edited(&path, &project, &plan, &|| goes_on.load(Ordering::Relaxed)) });
        let learned = job.await;
        let _ = screen.update(cx, |screen: &mut V, cx| {
            let Some(choice) = screen.choice() else { return };
            match &learned {
                Ok(bytes) => {
                    tracing::debug!(told = ?choice.size(), tried = bytes, "the size of the video");
                    choice.was_tried(&chosen, *bytes);
                }
                Err(error) => tracing::debug!("the size of the video stays reckoned: {error}"),
            }
            // not from within its own work, which ends with the trial
            let screen = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = screen.update(cx, |screen: &mut V, cx| {
                    *screen.trial() = None;
                    if learned.is_ok() {
                        // too large for the limit, it is made to fit, and that is another file
                        try_size(screen, cx);
                    }
                    cx.notify();
                });
            });
        });
    });
    *screen.trial() = Some(Trial { wanted, _work: work });
}
