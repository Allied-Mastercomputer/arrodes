//! The steps to reproduce a bug: recorded while the person works, put into words, copied into a ticket.

use std::sync::Arc;

use allied_gpui::{
    Button, ButtonSize, Chip, EmptyState, Icon, Look, MediaPlaceholder, PanelSide, StepRow, Tone, WindowBar,
    WindowFrame, WindowPanel, WindowStage,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, img, prelude::FluentBuilder, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, RenderImage, StatefulInteractiveElement, Styled, StyledImage, Subscription, Window,
};

use super::support::{act, change, hint, title_bar, to_image, Titled};
use crate::studio::{Studio, StudioEvent};

/// Pixels of the picture of a step on the screen: enough for a window at 200%.
const SHOWN: u32 = 1200;

struct Row {
    field: Entity<InputState>,
    _follow: Subscription,
}

pub struct StepsScreen {
    studio: Entity<Studio>,
    rows: Vec<Row>,
    chosen: usize,
    /// The picture of the chosen step. Only one is in memory: a hundred screens would fill it.
    shown: Option<(usize, Arc<RenderImage>)>,
    machine: bool,
    copied: bool,
}

impl StepsScreen {
    pub fn new(studio: Entity<Studio>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe_in(&studio, window, |screen, _, event: &StudioEvent, window, cx| {
            if matches!(event, StudioEvent::StepsChanged) {
                screen.follow(window, cx);
            }
        })
        .detach();
        // nobody could stop them without this window
        cx.on_release(|screen, cx| screen.studio.update(cx, Studio::stop_steps)).detach();
        let mut screen = Self { studio, rows: Vec::new(), chosen: 0, shown: None, machine: true, copied: false };
        screen.follow(window, cx);
        screen
    }

    /// Adds a row for each new step. Rows that are there stay, so the cursor stays in its field.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let steps: Vec<_> = {
            let steps = self.studio.read(cx).steps().all();
            self.rows.truncate(steps.len());
            steps[self.rows.len()..].iter().map(|step| step.sentence.clone()).collect()
        };
        let grew = !steps.is_empty();
        for sentence in steps {
            let field = cx.new(|cx| InputState::new(window, cx).default_value(sentence));
            let follow = cx.subscribe_in(&field, window, |screen, field, event: &InputEvent, _, cx| {
                let Some(index) = screen.rows.iter().position(|row| row.field == *field) else { return };
                match event {
                    InputEvent::Change => {
                        let sentence = field.read(cx).value().to_string();
                        screen.studio.update(cx, |studio, cx| {
                            studio.edit_steps(|steps| steps.rename(index, sentence), cx);
                        });
                        screen.copied = false;
                    }
                    InputEvent::Focus => screen.chosen = index,
                    _ => {}
                }
                cx.notify();
            });
            self.rows.push(Row { field, _follow: follow });
        }
        if grew {
            self.chosen = self.rows.len().saturating_sub(1);
            self.copied = false;
        }
        self.chosen = self.chosen.min(self.rows.len().saturating_sub(1));
        cx.notify();
    }

    /// Makes the picture of the chosen step, and gives the memory of the one before back.
    fn show_chosen(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.shown.as_ref().is_some_and(|(index, _)| *index == self.chosen && *index < self.rows.len()) {
            return;
        }
        if let Some((_, old)) = self.shown.take() {
            cx.drop_image(old, Some(window));
        }
        let picture = self.studio.read(cx).steps().all().get(self.chosen).map(|step| step.picture.open());
        self.shown = picture.map(|picture| (self.chosen, to_image(&picture.fitted(SHOWN, SHOWN))));
    }

    fn remove(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        // the row goes first: `follow` only cuts at the end
        self.rows.remove(index);
        self.shown = None;
        if index <= self.chosen {
            self.chosen = self.chosen.saturating_sub(1);
        }
        self.copied = false;
        self.studio.update(cx, |studio, cx| studio.edit_steps(|steps| steps.remove(index), cx));
        cx.notify();
    }
}

impl Titled for StepsScreen {
    fn title(&self, cx: &App) -> String {
        self.studio.read(cx).words().record_steps().to_owned()
    }

    fn closing(&mut self, window: &mut Window, _: &mut Context<'_, Self>) {
        window.remove_window();
    }
}

impl Render for StepsScreen {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.show_chosen(window, cx);
        let look = Look::of(cx);
        let d = &look.density;
        let studio = self.studio.read(cx);
        let (words, recording) = (studio.words(), studio.records_steps());
        let rows: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                StepRow::new(i + 1, &row.field, words.step_words(), words.remove_step())
                    .selected(i == self.chosen)
                    .on_select(act(cx, move |screen: &mut Self, _, cx| {
                        screen.chosen = i;
                        cx.notify();
                    }))
                    .on_remove(act(cx, move |screen: &mut Self, _, cx| screen.remove(i, cx)))
            })
            .collect();
        let empty = rows.is_empty();
        let clear = Button::new("clear", words.clear_steps())
            .icon(Icon::Trash)
            .tone(Tone::Ghost)
            .disabled(empty || recording)
            .on_click(act(cx, |screen: &mut Self, _, cx| {
                screen.rows.clear();
                screen.studio.update(cx, Studio::clear_steps);
            }));
        let steps = div()
            .id("steps")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(d.inline_gap)
            .children(rows)
            .when(empty, |list| {
                list.child(EmptyState { title: words.no_steps().into(), hint: words.no_steps_hint().into() })
            })
            .children((empty || recording).then(|| div().p(d.inset).child(hint(words.steps_hint(), cx))));
        let list = WindowPanel::new(PanelSide::Start).child(steps).child(div().flex_none().child(clear));
        let picture = match self.shown.clone() {
            Some((_, image)) => img(image).size_full().object_fit(ObjectFit::Contain).into_any_element(),
            None => MediaPlaceholder(Icon::Steps).into_any_element(),
        };
        let shown = WindowStage::new(picture);
        let record = if recording {
            Button::new("record", words.stop()).icon(Icon::Stop)
        } else {
            Button::new("record", if empty { words.begin() } else { words.keep_recording_steps() }).icon(Icon::Record)
        };
        // the first press is what the window is for; more steps are only an offer
        let tone = if recording || empty { Tone::Danger } else { Tone::Secondary };
        let record = record.tone(tone).size(ButtonSize::Large).on_click(act(cx, move |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| {
                if recording {
                    studio.stop_steps(cx);
                } else {
                    studio.record_steps(cx);
                }
            });
        }));
        let bar = WindowBar::bottom()
            .child(
                Chip::new(
                    "machine",
                    words.with_machine(),
                    self.machine,
                    change(cx, |screen: &mut Self, on: &bool, _, cx| {
                        (screen.machine, screen.copied) = (*on, false);
                        cx.notify();
                    }),
                )
                .icon(Icon::Info),
            )
            .end(record)
            .end(
                Button::new("save", words.save())
                    .icon(Icon::Download)
                    .tone(Tone::Secondary)
                    .size(ButtonSize::Large)
                    .disabled(empty)
                    .on_click(act(cx, |screen: &mut Self, _, cx| {
                        let machine = screen.machine;
                        screen.studio.update(cx, |studio, cx| studio.save_steps(machine, cx));
                    })),
            )
            .end(
                Button::new("copy", if self.copied { words.copied() } else { words.copy_markdown() })
                    .icon(Icon::Copy)
                    .tone(Tone::Accent)
                    .size(ButtonSize::Large)
                    .disabled(empty)
                    .on_click(act(cx, |screen: &mut Self, _, cx| {
                        let machine = screen.machine;
                        let this = cx.weak_entity();
                        screen.studio.update(cx, |studio, cx| {
                            studio.copy_steps(machine, cx, move |copied, cx| {
                                let _ = this.update(cx, |screen, cx| {
                                    screen.copied = copied;
                                    cx.notify();
                                });
                            });
                        });
                    })),
            );
        WindowFrame::new()
            .children(title_bar(self, window, cx))
            .child(div().flex().flex_1().min_h_0().child(list).child(shown))
            .child(bar)
    }
}
