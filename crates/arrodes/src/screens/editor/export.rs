//! Making the video of an edited recording: how, how large it becomes, and how far it is.

use std::time::Duration;

use allied_gpui::{
    Button, ButtonSize, ChipGroup, FloatingCard, Icon, Look, Progress, ProgressTone, Styling, Tone, WindowBar,
};
use arrodes_core::bitmap::fit_into;
use arrodes_core::export::{usual_rate, Cut, ExportPlan, Format, Quality, GIF_FPS, RATES};
use gpui_kit::{div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled};

use super::{EditorEvent, EditorScreen};
use crate::screens::support::{act, change, hint};
use crate::studio::Export;
use crate::words::Words;

/// How many bits are spent on a picture, beside the usual number.
const SPENT: [f64; 3] = [0.55, 1.0, 1.7];

/// What the person wants the video to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    gif: bool,
    /// As recorded, 1080 and 720 lines.
    size: usize,
    /// Pictures a second.
    rate: u32,
    quality: usize,
}

impl Default for Wanted {
    fn default() -> Self {
        Self { gif: false, size: 0, rate: 30, quality: 1 }
    }
}

impl Wanted {
    fn plan(self, recorded: (u32, u32), length: Duration, has_sound: bool) -> ExportPlan {
        let height = [recorded.1, 1080, 720][self.size].min(recorded.1);
        let size = fit_into(recorded, (u32::MAX, height));
        let usual = Quality::by_hand(size, self.rate, has_sound && !self.gif);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "some millions of bits"
        )]
        let video_bps = (usual.video_bps as f64 * SPENT[self.quality]) as u64;
        ExportPlan {
            cut: Cut { from: Duration::ZERO, to: length },
            format: if self.gif { Format::Gif } else { Format::Mp4 },
            quality: Quality { video_bps, max_height: height, ..usual },
        }
    }
}

/// A size as a person reads it.
fn megabytes(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "it is rounded to a tenth of a megabyte")]
    let size = bytes as f64 / 1_000_000.0;
    if size < 10.0 {
        format!("{size:.1} MB")
    } else {
        format!("{size:.0} MB")
    }
}

impl EditorScreen {
    /// What an export starts with: the recording as it is.
    pub(super) fn wanted(&self) -> Wanted {
        let rate = self.film.as_ref().map_or(30, |film| usual_rate(film.project.fps));
        Wanted { rate, ..Wanted::default() }
    }

    fn plan(&self, wanted: Wanted) -> Option<ExportPlan> {
        let film = self.film.as_ref()?;
        let sound = !film.microphone.is_empty() || !film.system.is_empty();
        let part = film.project.edit.cut.map_or((1.0, 1.0), |cut| (cut.width, cut.height));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the size of a picture")]
        let of = |whole: u32, part: f64| (f64::from(whole) * part) as u32;
        let size = (of(film.project.width, part.0), of(film.project.height, part.1));
        Some(wanted.plan(size, arrodes_core::project::time(self.length()), sound))
    }

    pub(super) fn foot(&self, words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let open = act(cx, |screen: &mut Self, _, cx| {
            screen.exporting = Some(screen.wanted());
            cx.notify();
        });
        let busy = matches!(self.studio.read(cx).exporting(), Some(Export::Running { .. }));
        let export = Button::new("export", words.export())
            .icon(Icon::Download)
            .tone(Tone::Accent)
            .size(ButtonSize::Large)
            .disabled(busy || self.film.is_none());
        WindowBar::bottom().child(hint(words.saved_as_you_go(), cx)).end(export.on_click(open))
    }

    /// The choices before the export, or how far it is.
    pub(super) fn export_card(&self, words: Words, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let look = Look::of(cx);
        let card = match (self.exporting, self.studio.read(cx).exporting().cloned()) {
            (Some(wanted), _) => self.choices(wanted, words, cx).into_any_element(),
            (None, Some(export)) => Self::progress(&export, words, cx).into_any_element(),
            (None, None) => return None,
        };
        let place = div()
            .absolute()
            .right_0()
            .bottom_0()
            .p(look.density.card_padding)
            .pb(look.part.shell_header + look.density.card_padding);
        Some(place.child(div().occlude().child(card)).into_any_element())
    }

    fn choices(&self, wanted: Wanted, words: Words, cx: &Context<'_, Self>) -> FloatingCard {
        let look = Look::of(cx);
        let pick = |set: fn(&mut Wanted, usize)| {
            change(cx, move |screen: &mut Self, to: &usize, _, cx| {
                if let Some(wanted) = screen.exporting.as_mut() {
                    set(wanted, *to);
                }
                cx.notify();
            })
        };
        let row = |name: &'static str, control: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap(look.density.row_gap)
                .child(div().text(&look.text.label_13_strong).child(name))
                .child(control)
        };
        let size = self.plan(wanted).map(|plan| plan.quality.size(arrodes_core::project::time(self.length())));
        let formats = ChipGroup::new(
            "format",
            [words.video_mp4(), words.gif_no_sound()],
            usize::from(wanted.gif),
            pick(|w, to| w.gif = to == 1),
        );
        let sizes = ChipGroup::new(
            "export-size",
            [words.as_recorded(), "1080p", "720p"],
            wanted.size,
            pick(|w, to| w.size = to),
        );
        let rates = if wanted.gif {
            hint(words.gif_rate(GIF_FPS), cx).into_any_element()
        } else {
            let chosen = RATES.iter().position(|rate| *rate == wanted.rate).unwrap_or(usize::MAX);
            let names = RATES.map(|rate| rate.to_string());
            ChipGroup::new("rate", names, chosen, pick(|w, to| w.rate = RATES[to])).into_any_element()
        };
        let quality = ChipGroup::new(
            "quality",
            [words.smaller_file(), words.good(), words.best()],
            wanted.quality,
            pick(|w, to| w.quality = to),
        );
        let begin = act(cx, |screen: &mut Self, _, cx| {
            let plan = screen.exporting.take().and_then(|wanted| screen.plan(wanted));
            let project = screen.film.as_ref().map(|film| film.project.clone());
            if let Some((plan, project)) = plan.zip(project) {
                let folder = screen.folder.clone();
                screen.sent = true;
                screen.studio.update(cx, |studio, cx| studio.export_edited(folder, project, plan, cx));
            }
            cx.notify();
        });
        let cancel = act(cx, |screen: &mut Self, _, cx| {
            screen.exporting = None;
            cx.notify();
        });
        let mut content = div()
            .flex()
            .flex_col()
            .w_full()
            .gap(look.density.section_gap)
            .child(row(words.format(), formats.into_any_element()))
            .child(row(words.size_of_it(), sizes.into_any_element()))
            .child(row(words.frames_per_second(), rates));
        if !wanted.gif {
            // how large a GIF becomes depends on what is seen in it, so no number is told
            content =
                content.child(row(words.picture_quality(), quality.into_any_element())).children(size.map(|size| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(hint(words.file_size_about(), cx))
                        .child(div().text(&look.text.heading_20).child(megabytes(size)))
                }));
        }
        let buttons = div()
            .flex()
            .justify_end()
            .gap(look.density.row_gap)
            .child(
                Button::new("export-cancel", words.cancel())
                    .tone(Tone::Secondary)
                    .size(ButtonSize::Large)
                    .on_click(cancel),
            )
            .child(
                Button::new("export-begin", words.export())
                    .icon(Icon::Download)
                    .tone(Tone::Accent)
                    .size(ButtonSize::Large)
                    .on_click(begin),
            );
        FloatingCard::new(words.export_the_video(), "").action(content.child(buttons))
    }

    fn progress(export: &Export, words: Words, cx: &Context<'_, Self>) -> FloatingCard {
        let small = |id: &'static str, icon, name: &'static str| {
            Button::new(id, name).icon(icon).size(ButtonSize::Small).tone(Tone::Secondary)
        };
        let forget = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, crate::studio::Studio::forget_export);
        });
        match export {
            Export::Running { part, left } => {
                let detail = match left {
                    Some(left) => words.time_left(left.as_secs().max(1)),
                    None => words.you_can_close_editor().to_owned(),
                };
                let stop = act(cx, |screen: &mut Self, _, cx| {
                    screen.studio.update(cx, crate::studio::Studio::stop_export);
                });
                FloatingCard::new(words.exporting(*part), detail).action(
                    div()
                        .flex()
                        .flex_col()
                        .w_full()
                        .gap(Look::of(cx).density.row_gap)
                        .child(Progress(*part, ProgressTone::Success))
                        .child(small("stop", Icon::Close, words.cancel()).on_click(stop)),
                )
            }
            Export::Done { path, bytes } => {
                let (copied, watched, shown) = (path.clone(), path.clone(), path.clone());
                let copy = act(cx, move |screen: &mut Self, _, cx| {
                    let paths = vec![copied.clone()];
                    screen.studio.update(cx, |studio, cx| studio.copy_files(paths, cx, |_, _| {}));
                });
                let watch = act(cx, move |_: &mut Self, _, cx| cx.emit(EditorEvent::Watch(watched.clone())));
                let show = act(cx, move |screen: &mut Self, _, cx| {
                    screen.studio.update(cx, |studio, cx| studio.reveal(&shown, cx));
                });
                FloatingCard::new(words.exported(), words.exported_detail(&megabytes(*bytes)))
                    .action(small("copy", Icon::Copy, words.copy()).on_click(copy))
                    .action(small("watch", Icon::Play, words.watch()).on_click(watch))
                    .action(small("folder", Icon::Folder, words.folder()).on_click(show))
                    .on_close(words.close_card(), forget)
            }
            Export::Failed(text) => {
                let again = act(cx, |screen: &mut Self, _, cx| {
                    screen.studio.update(cx, crate::studio::Studio::forget_export);
                    screen.exporting = Some(screen.wanted());
                    cx.notify();
                });
                FloatingCard::new(words.export_stopped(), text.clone())
                    .action(small("again", Icon::RotateCcw, words.try_again()).on_click(again))
                    .on_close(words.close_card(), forget)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_recording_is_never_made_larger() {
        let wanted = Wanted { size: 1, ..Wanted::default() };
        assert_eq!(wanted.plan((800, 600), Duration::from_secs(5), true).quality.max_height, 600);
        assert_eq!(wanted.plan((2560, 1440), Duration::from_secs(5), true).quality.max_height, 1080);
    }

    #[test]
    fn a_better_quality_takes_more_room() {
        let length = Duration::from_secs(60);
        let size =
            |quality| Wanted { quality, ..Wanted::default() }.plan((1920, 1080), length, true).quality.size(length);
        assert!(size(0) < size(1) && size(1) < size(2));
    }
}
