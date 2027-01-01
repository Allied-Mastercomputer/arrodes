//! The page that makes the video of an edited recording: what the file will be at the right, and how it looks beside it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{
    Button, Icon, Look, Note, NoteTone, OptionList, OptionRow, PanelSide, Styling, Tone, ToolButton, Toolbar,
    ToolbarStatus, WindowBar, WindowPanel,
};
use arrodes_core::export::{Choice, Format};
use arrodes_core::port::POLL;
use gpui_kit::{div, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Task};

use super::{time, EditorEvent, EditorScreen, Film};
use crate::screens::file_side::{ask_folder, file_side, making, Makes};
use crate::screens::support::act;
use crate::studio::{Export, Studio};
use crate::words::Words;

/// A choice that stands for so long is tried. Somebody who goes through all of them waits for none.
const CHOSEN: Duration = POLL.saturating_mul(10);

/// Pieces of the video are being written. It ends when this is dropped.
pub(super) struct Trial {
    wanted: Arc<AtomicBool>,
    _work: Task<()>,
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Relaxed);
    }
}

impl Makes for EditorScreen {
    fn studio(&self) -> &Entity<Studio> {
        &self.studio
    }

    fn make(&mut self, cx: &mut Context<'_, Self>) {
        let plan = self.exporting.as_ref().and_then(Choice::plan);
        let project = self.film.as_ref().map(|film| film.project.clone());
        if let Some((plan, project)) = plan.zip(project) {
            let (folder, into) = (self.folder.clone(), self.into.clone());
            self.sent = true;
            // both would only make each other slower
            self.trial = None;
            self.studio.update(cx, |studio, cx| studio.export_edited(folder, project, plan, into.as_deref(), cx));
        }
        cx.notify();
    }

    fn set_folder(&mut self, folder: PathBuf, cx: &mut Context<'_, Self>) {
        self.into = Some(folder);
        cx.notify();
    }

    fn watch(&mut self, file: PathBuf, cx: &mut Context<'_, Self>) {
        cx.emit(EditorEvent::Watch(file));
    }
}

impl EditorScreen {
    /// What the video starts with: the recording as it is, or what fits when the person wants that.
    pub(super) fn wanted(&self, cx: &Context<'_, Self>) -> Option<Choice> {
        let film = self.film.as_ref()?;
        let studio = self.studio.read(cx);
        let settings = studio.settings();
        let length = arrodes_core::project::time(self.length());
        let mut choice = Choice::new(length, Self::kept(film), settings.limit(), settings.fit_limit, film.project.fps);
        choice.cap_rate(film.project.fps);
        if settings.gif {
            choice.format = Format::Gif;
        }
        // parts that were cut out take their share with them, and so does what is outside of the frame
        let kept = u128::from(self.length()) * 1000 / u128::from(film.project.length.max(1));
        let share = film.project.edit.cut.map_or(1.0, |cut| cut.width * cut.height);
        let part = |bytes: u64| {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "about how many bytes"
            )]
            let part = (bytes as f64 * share) as u64;
            part
        };
        choice.weighs(part(u64::try_from(u128::from(film.bytes) * kept / 1000).unwrap_or(u64::MAX)));
        Some(choice)
    }

    /// The size of what is kept of the picture.
    fn kept(film: &Film) -> (u32, u32) {
        let part = film.project.edit.cut.map_or((1.0, 1.0), |cut| (cut.width, cut.height));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the size of a picture")]
        let of = |whole: u32, part: f64| (f64::from(whole) * part) as u32;
        (of(film.project.width, part.0), of(film.project.height, part.1))
    }

    #[cfg(test)]
    pub fn told_size(&self) -> Option<u64> {
        self.exporting.as_ref()?.size()
    }

    /// What is told at first is reckoned from the recording. What was done to it since, and how the encoder takes it, only a trial tells.
    pub(super) fn try_size(&mut self, cx: &mut Context<'_, Self>) {
        self.trial = None;
        let Some(plan) = self.exporting.as_ref().and_then(Choice::untried) else { return };
        let Some(project) = self.film.as_ref().map(|film| film.project.clone()) else { return };
        let studio = self.studio.read(cx);
        // a recording needs the machine more
        if studio.is_exporting() || !studio.session().is_idle() {
            return;
        }
        let (films, folder) = (studio.system().films.clone(), self.folder.clone());
        let wanted = Arc::new(AtomicBool::new(true));
        let goes_on = wanted.clone();
        let work = cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(CHOSEN).await;
            let job = cx.background_executor().spawn(async move {
                films.weigh_edited(&folder, &project, &plan, &|| goes_on.load(Ordering::Relaxed))
            });
            let bytes = match job.await {
                Ok(bytes) => bytes,
                Err(error) => {
                    tracing::debug!("the size of the video stays reckoned: {error}");
                    return;
                }
            };
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                let Some(choice) = screen.exporting.as_mut() else { return };
                tracing::debug!(told = ?choice.size(), tried = bytes, "the size of the video");
                choice.was_tried(&plan, bytes);
                cx.notify();
                // too large for the limit, it is made to fit, and that is another file; not from within its own work
                let screen = cx.weak_entity();
                cx.defer(move |cx| drop(screen.update(cx, Self::try_size)));
            });
        });
        self.trial = Some(Trial { wanted, _work: work });
    }

    fn set_choice(&mut self, set: &dyn Fn(&mut Choice), cx: &mut Context<'_, Self>) {
        let Some(choice) = self.exporting.as_mut() else { return };
        let fit = choice.fit;
        set(choice);
        if fit != choice.fit {
            let fit = choice.fit;
            self.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.fit_limit = fit, cx));
        }
        self.try_size(cx);
        cx.notify();
    }

    pub(super) fn leave_export(&mut self, cx: &mut Context<'_, Self>) {
        (self.exporting, self.trial) = (None, None);
        self.studio.update(cx, Studio::forget_export);
        cx.notify();
    }

    pub(super) fn export_head(words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let back = act(cx, |screen: &mut Self, _, cx| screen.leave_export(cx));
        let back = Button::new("back", words.back_to_editing()).icon(Icon::ArrowLeft).tone(Tone::Ghost).on_click(back);
        WindowBar::top().child(back)
    }

    /// To look at it once more before it is made.
    pub(super) fn watch_bar(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let playing = self.playing.is_some();
        let (icon, name) = if playing { (Icon::Pause, words.pause()) } else { (Icon::Play, words.play()) };
        let first = act(cx, |screen: &mut Self, _, cx| screen.seek(0, cx));
        let play = act(cx, |screen: &mut Self, _, cx| screen.toggle_play(cx));
        let last = act(cx, |screen: &mut Self, _, cx| screen.seek(u64::MAX, cx));
        Toolbar::new()
            .child(ToolButton::new("first", Icon::SkipBack, words.to_the_start(), first))
            .child(ToolButton::new("play", icon, name, play))
            .child(ToolButton::new("last", Icon::SkipForward, words.to_the_end(), last))
            .child(ToolbarStatus {
                live: playing,
                value: time(self.at).into(),
                detail: words.of_length(&time(self.length())).into(),
            })
    }

    pub(super) fn export_side(&self, choice: &Choice, words: Words, cx: &Context<'_, Self>) -> WindowPanel {
        let look = Look::of(cx);
        let export = self.studio.read(cx).exporting(&self.folder).cloned();
        let rows = export.map_or_else(|| self.before(choice, words, cx), |export: Export| making(&export, words, cx));
        let column = div().flex().flex_col().flex_1().min_h_0().gap(look.density.section_gap).children(rows);
        WindowPanel::new(PanelSide::End).child(div().text(&look.text.heading_16).child(words.the_file())).child(column)
    }

    /// The choices, where the file goes, and the button that makes it.
    fn before(&self, choice: &Choice, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let mut rows = file_side(choice, Self::set_choice, words, cx);
        let studio = self.studio.read(cx);
        let folder = self.into.as_deref().unwrap_or(studio.video_folder());
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let other = Button::new("into", words.change_it())
            .tone(Tone::Ghost)
            .on_click(act(cx, |_: &mut Self, _, cx| ask_folder(false, cx)));
        let row = OptionRow::new(name, other).icon(Icon::Folder).path(folder.display().to_string());
        let gif = choice.format == Format::Gif;
        let name = if gif { words.export_the_gif() } else { words.export_the_video() };
        let begin = act(cx, |screen: &mut Self, _, cx| screen.make(cx));
        rows.push(div().flex_1().into_any_element());
        rows.push(OptionList::new([row]).into_any_element());
        if studio.is_exporting() {
            rows.push(Note::new(words.another_is_exported()).tone(NoteTone::Info).into_any_element());
        }
        rows.push(
            Button::new("make", name)
                .icon(Icon::Download)
                .tone(Tone::Accent)
                .disabled(choice.plan().is_none() || studio.is_exporting())
                .on_click(begin)
                .into_any_element(),
        );
        rows
    }
}
