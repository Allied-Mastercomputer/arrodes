//! A finished recording: watch it, trim it, make it fit, send it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{
    Button, ButtonSize, ChipGroup, Icon, Look, Note, NoteTone, OptionList, OptionRow, PanelSide, Segmented, Styling,
    Switch, Toast, Tone, ToolButton, Toolbar, TrimStrip, WindowBar, WindowFrame, WindowPanel, WindowStage,
};
use arrodes_core::export::{Choice, Format, GIF_FPS, RATES};
use gpui_kit::{
    div, img, prelude::FluentBuilder, App, Context, Entity, EventEmitter, IntoElement, ObjectFit, ParentElement,
    Render, RenderImage, Styled, StyledImage, Window,
};

use super::support::{act, change, hint, title_bar, to_image, Titled};
use crate::studio::Studio;

/// Pictures on the strip, and how high they are read: enough for a monitor at 200%.
const STRIP: u32 = 8;
const HEIGHT: u32 = 720;
/// Steps of the strip in a second: a tenth is about as fine as a hand can drag.
const STEPS: u32 = 10;
/// From here on a GIF is hard to make and harder to send.
const LONG_GIF: Duration = Duration::from_secs(20);
const HEIGHTS: [u32; 2] = [1080, 720];

/// A length as people write it: `2:24`.
pub fn clock(length: Duration) -> String {
    let seconds = length.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn to_step(time: Duration) -> u32 {
    u32::try_from(time.as_millis() * u128::from(STEPS) / 1000).unwrap_or(u32::MAX)
}

fn to_time(step: u32) -> Duration {
    Duration::from_secs(u64::from(step)) / STEPS
}

pub enum DoneEvent {
    RecordAnother,
}

#[allow(clippy::struct_excessive_bools, reason = "each is a state of its own in the window")]
pub struct DoneScreen {
    studio: Entity<Studio>,
    path: PathBuf,
    choice: Option<Choice>,
    strip: Vec<Arc<RenderImage>>,
    /// Whether what is on the clipboard is what the window shows.
    copied: bool,
    /// Whether the video can be sent as it is, without being written again.
    as_it_is: bool,
    /// Whether something was changed that is not written yet.
    touched: bool,
    writing: bool,
    unreadable: bool,
    /// How large and how fine it is, is shown.
    sizes: bool,
}

impl EventEmitter<DoneEvent> for DoneScreen {}

impl DoneScreen {
    pub fn new(studio: Entity<Studio>, path: PathBuf, cx: &mut Context<'_, Self>) -> Self {
        let screen = cx.weak_entity();
        let reading = path.clone();
        let size = studio.read(cx).system().library.size(&path);
        studio.update(cx, |studio, cx| {
            let gif = studio.settings().gif;
            let (limit, fit, fps) = (studio.settings().limit(), studio.settings().fit_limit, studio.settings().fps);
            studio.read_film(reading, STRIP, HEIGHT, cx, move |_, read, cx| {
                let _ = screen.update(cx, |screen, cx| {
                    if let Some((film, pictures)) = read {
                        // the video as it is would be refused, so it has to be made smaller first
                        screen.as_it_is = !fit || size <= limit;
                        let mut choice = Choice::new(film.length, (film.width, film.height), limit, fit, fps);
                        if gif {
                            choice.format = Format::Gif;
                        }
                        screen.choice = Some(choice);
                        screen.strip = pictures.iter().map(to_image).collect();
                    } else {
                        screen.unreadable = true;
                    }
                    cx.notify();
                });
            });
        });
        Self {
            studio,
            path,
            choice: None,
            strip: Vec::new(),
            copied: false,
            as_it_is: true,
            touched: false,
            writing: false,
            unreadable: false,
            sizes: false,
        }
    }

    fn choose(&mut self, f: impl FnOnce(&mut Choice), cx: &mut Context<'_, Self>) {
        if let Some(choice) = self.choice.as_mut() {
            f(choice);
            (self.copied, self.as_it_is, self.touched) = (false, false, true);
            cx.notify();
        }
    }

    /// Writes the video the way it is set, and copies it. One that was not changed is only copied.
    fn write(&mut self, cx: &mut Context<'_, Self>) {
        if self.as_it_is {
            let (screen, paths) = (cx.weak_entity(), vec![self.path.clone()]);
            self.studio.update(cx, |studio, cx| {
                studio.copy_files(paths, cx, move |copied, cx| {
                    let _ = screen.update(cx, |screen, cx| {
                        // it may have been changed meanwhile
                        screen.copied = copied && screen.as_it_is;
                        cx.notify();
                    });
                });
            });
            return;
        }
        let Some(plan) = self.choice.as_ref().and_then(Choice::plan).filter(|_| !self.writing) else { return };
        self.writing = true;
        let (screen, path) = (cx.weak_entity(), self.path.clone());
        self.studio.update(cx, |studio, cx| {
            studio.export(path, plan, cx, move |_, written, cx| {
                let _ = screen.update(cx, |screen, cx| {
                    (screen.writing, screen.copied) = (false, written.is_some());
                    screen.touched &= written.is_none();
                    cx.notify();
                });
            });
        });
        cx.notify();
    }

    /// The first picture, with the button that plays the video right on it.
    fn picture(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let words = self.studio.read(cx).words();
        let play = act(cx, |screen: &mut Self, _, cx| {
            let path = screen.path.clone();
            screen.studio.update(cx, |studio, cx| studio.show(&path, cx));
        });
        let play = Toolbar::new().child(ToolButton::new("play", Icon::Play, words.play(), play));
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .children(self.strip.first().map(|picture| img(picture.clone()).size_full().object_fit(ObjectFit::Contain)))
            .child(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(play))
    }

    fn trim(&self, choice: &Choice, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let (cut, length) = (choice.cut(), choice.length);
        let (pictures, height) = (self.strip.clone(), look.part.timeline_clip);
        let media = move |corner| {
            let last = pictures.len().saturating_sub(1);
            let pictures = pictures.into_iter().enumerate().map(|(i, picture)| {
                let picture = img(picture).size_full().object_fit(ObjectFit::Cover);
                let picture = picture.when(i == 0, |p| p.rounded_l(corner)).when(i == last, |p| p.rounded_r(corner));
                div().flex_1().min_w_0().h_full().child(picture)
            });
            div().flex().flex_none().w_full().h(height).overflow_hidden().children(pictures).into_any_element()
        };
        let strip = TrimStrip::new(
            "trim",
            media,
            to_step(length).max(1),
            (to_step(cut.from), to_step(cut.to)),
            change(cx, |screen: &mut Self, (from, to): &(u32, u32), _, cx| {
                let (from, to) = (to_time(*from), to_time(*to));
                screen.choose(
                    |choice| {
                        // the end first: a start behind the old end would be held back by it
                        choice.cut_to(to);
                        choice.cut_from(from);
                    },
                    cx,
                );
            }),
        )
        .marks(self.studio.read(cx).marked_in(&self.path).iter().map(|at| to_step(*at)));
        let marked: Vec<String> = self.studio.read(cx).marked_in(&self.path).iter().map(|at| clock(*at)).collect();
        let marked = (!marked.is_empty()).then(|| hint(words.marked_moments(&marked.join(", ")), cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(d.row_gap)
            .p(d.panel_padding)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(d.row_gap)
                    .child(div().text(&look.text.label_13_strong).child(words.trim_hint()))
                    .children(marked)
                    .child(div().flex_1())
                    .child(hint(clock(cut.length()), cx)),
            )
            // as high as its pictures: a column would press it together
            .child(div().flex_none().w_full().child(strip))
    }

    fn quality(&self, choice: &Choice, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let (video, limit) = (choice.format == Format::Mp4, choice.limit / 1_000_000);
        let quality = choice.quality();
        let size = match (video, choice.size()) {
            (false, _) => "GIF".to_owned(),
            (true, Some(bytes)) => words.about_size(bytes),
            (true, None) => words.does_not_fit().to_owned(),
        };
        let detail = match quality {
            Some(quality) if video => words.quality(quality.max_height, quality.fps),
            _ if video => words.too_long().to_owned(),
            _ => words.gif_detail().to_owned(),
        };
        // what the limit chose may be none of the options; then none is marked, and the line above tells it
        let position = |all: &[u32], one: Option<u32>| all.iter().position(|v| Some(*v) == one);
        let fit = Switch::new(
            "fit",
            choice.fit,
            change(cx, |screen: &mut Self, on: &bool, _, cx| {
                screen.choose(|choice| choice.fit = *on, cx);
                screen.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.fit_limit = *on, cx));
            }),
        );
        let heights = Segmented::new(
            "height",
            HEIGHTS.map(|height| format!("{height}p")),
            position(&HEIGHTS, quality.map(|q| q.max_height)),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.choose(|choice| choice.set_height(HEIGHTS[*chosen]), cx);
            }),
        );
        let rates = Segmented::new(
            "rate",
            RATES.map(|rate| rate.to_string()),
            position(&RATES, quality.map(|q| q.fps)),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.choose(|choice| choice.set_fps(RATES[*chosen]), cx);
            }),
        );
        let named = |name: &'static str, control: Segmented| {
            div().flex().flex_col().gap(d.row_gap).child(hint(name, cx)).child(control.fill().disabled(choice.fit))
        };
        WindowPanel::new(PanelSide::End)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(d.inline_gap)
                    .child(div().text(&look.text.heading_24).child(size))
                    .child(hint(detail, cx))
                    .children((!video).then(|| hint(words.gif_rate(GIF_FPS), cx))),
            )
            .when(!video && choice.cut().length() > LONG_GIF, |side| {
                side.child(Note::new(words.long_gif()).tone(NoteTone::Warning))
            })
            .when(video, |side| {
                side.when(choice.is_over_limit(), |side| {
                    side.child(Note::new(words.too_large(limit)).tone(NoteTone::Warning))
                })
                .child(OptionList::new([OptionRow::new(words.fit_limit(), fit).detail(words.fit_hint(limit))]))
                .child(named(words.picture_height(), heights))
                .child(named(words.frames_per_second(), rates))
            })
    }
}

impl Titled for DoneScreen {
    fn title(&self, _: &App) -> String {
        self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn closing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.touched {
            let words = self.studio.read(cx).words();
            let toast = Toast::new(Icon::Alert, words.drop_changes());
            toast.action(words.close_anyway(), |window, _| window.remove_window()).show(window, cx);
        } else {
            window.remove_window();
        }
    }
}

impl Render for DoneScreen {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let another = Button::new("another", words.record_another())
            .icon(Icon::Record)
            .tone(Tone::Secondary)
            .size(ButtonSize::Large)
            .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(DoneEvent::RecordAnother)));
        let title = title_bar(self, window, cx);
        let ready = self.choice.as_ref().is_some_and(|choice| choice.plan().is_some()) && !self.writing;
        let copy = if self.writing {
            words.writing()
        } else if self.copied {
            words.copied()
        } else if self.as_it_is {
            words.copy_the_video()
        } else {
            words.copy_and_save()
        };
        let body = self.choice.map(|choice| {
            let long = choice.format == Format::Gif && choice.cut().length() > LONG_GIF;
            let large = choice.format == Format::Mp4 && choice.is_over_limit();
            let open = self.sizes || long || large || choice.plan().is_none();
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(WindowStage::new(self.picture(cx)))
                        .child(self.trim(&choice, cx)),
                )
                // what does not fit is told with the way to make it fit
                .children(open.then(|| self.quality(&choice, cx)))
        });
        let formats = self.choice.map(|choice| {
            let kind = ChipGroup::new(
                "format",
                ["MP4", "GIF"],
                usize::from(choice.format == Format::Gif),
                change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                    screen.choose(|choice| choice.format = [Format::Mp4, Format::Gif][*chosen], cx);
                }),
            );
            let sizes = act(cx, |screen: &mut Self, _, cx| {
                screen.sizes = !screen.sizes;
                cx.notify();
            });
            let sizes = Button::new("sizes", words.video_size())
                .icon_only(Icon::Gear)
                .tone(Tone::Ghost)
                .size(ButtonSize::Small)
                .on_click(sizes);
            let note = match (choice.format, choice.quality(), choice.size()) {
                (Format::Mp4, Some(quality), Some(bytes)) => words.video_facts(quality.max_height, quality.fps, bytes),
                (Format::Mp4, ..) => words.does_not_fit().to_owned(),
                _ => words.gif_no_sound().to_owned(),
            };
            div().flex().items_center().gap(d.row_gap).child(kind).child(hint(note, cx)).child(sizes)
        });
        let bar = WindowBar::bottom()
            .children(formats)
            .end(another)
            .end(
                Button::new("folder", words.folder())
                    .icon(Icon::Folder)
                    .tone(Tone::Secondary)
                    .size(ButtonSize::Large)
                    .on_click(act(cx, |screen: &mut Self, _, cx| {
                        screen.studio.update(cx, |studio, cx| {
                            let folder = studio.video_folder().to_owned();
                            studio.show(&folder, cx);
                        });
                    })),
            )
            .end(
                Button::new("copy", copy)
                    .size(ButtonSize::Large)
                    .tone(Tone::Accent)
                    .icon(Icon::Copy)
                    .disabled(!ready)
                    .on_click(act(cx, |screen: &mut Self, _, cx| screen.write(cx))),
            );
        WindowFrame::new()
            .children(title)
            .map(|frame| match body {
                Some(body) => frame.child(body),
                None => {
                    frame.child(div().flex().flex_1().items_center().justify_center().child(hint(
                        if self.unreadable { words.unreadable_video() } else { words.reading_video() },
                        cx,
                    )))
                }
            })
            .child(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_reads_as_minutes_and_seconds() {
        assert_eq!(clock(Duration::from_secs(144)), "2:24");
        assert_eq!(clock(Duration::from_secs(9)), "0:09");
    }

    #[test]
    fn the_strip_counts_tenths_of_a_second() {
        assert_eq!(to_step(Duration::from_secs(12) + Duration::from_secs(1) / 2), 125);
        assert_eq!(to_time(125), Duration::from_secs(12) + Duration::from_secs(1) / 2);
    }
}
