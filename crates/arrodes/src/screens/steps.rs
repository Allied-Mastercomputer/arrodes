//! The steps to reproduce a bug: recorded while the person works, put into words, copied into a ticket.

use std::sync::Arc;

use allied_gpui::{Button, Checkbox, EmptyState, Icon, Look, StepRow, Styling, Tone, WindowBar, WindowFrame};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, img, prelude::FluentBuilder, AppContext, Context, Entity, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, RenderImage, StatefulInteractiveElement, Styled, StyledImage, Subscription, Window,
};

use super::support::{act, change, hint, title_bar, to_image};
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

impl Render for StepsScreen {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.show_chosen(window, cx);
        let look = Look::of(cx);
        let (c, d) = (&look.color, &look.density);
        let studio = self.studio.read(cx);
        let (words, recording) = (studio.words(), studio.records_steps());
        let text = studio.steps_text(self.machine);
        let caption = studio.steps().all().get(self.chosen).map_or_else(String::new, |step| step.sentence.clone());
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
        let list = div()
            .id("steps")
            .flex()
            .flex_col()
            .flex_none()
            .w(look.part.centre_min)
            .gap(d.inline_gap)
            .p(d.inset_wide)
            .overflow_y_scroll()
            .border_r(look.border.default)
            .border_color(c.line_subtle)
            .children(rows)
            .when(empty, |list| {
                list.child(EmptyState { title: words.no_steps().into(), hint: words.no_steps_hint().into() })
            })
            .child(div().p(d.inset).child(hint(words.steps_hint(), cx)));
        let shown = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(d.stack_gap)
            .p(d.panel_padding)
            .bg(c.surface_sunken)
            .children(self.shown.clone().map(|(_, image)| {
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(look.radius.control_lg)
                    .bg(c.surface_active)
                    .child(img(image).size_full().object_fit(ObjectFit::Contain))
            }))
            .child(div().flex_none().text(&look.text.heading_14).child(caption))
            .child(
                div()
                    .id("markdown")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(d.inset_wide)
                    .rounded(look.radius.control_lg)
                    .border(look.border.default)
                    .border_color(c.line_subtle)
                    .bg(c.surface_ground)
                    .text(&look.text.label_12_mono)
                    .text_color(c.text_secondary)
                    .child(text),
            );
        let record = if recording {
            Button::new("record", words.stop()).icon(Icon::Stop)
        } else {
            Button::new("record", if empty { words.begin() } else { words.keep_recording_steps() }).icon(Icon::Record)
        };
        let bar = WindowBar::bottom()
            .child(record.tone(Tone::Danger).on_click(act(cx, move |screen: &mut Self, _, cx| {
                screen.studio.update(cx, |studio, cx| {
                    if recording {
                        studio.stop_steps(cx);
                    } else {
                        studio.record_steps(cx);
                    }
                });
            })))
            .child(Checkbox::new(
                "machine",
                words.with_machine(),
                self.machine,
                change(cx, |screen: &mut Self, on: &bool, _, cx| {
                    (screen.machine, screen.copied) = (*on, false);
                    cx.notify();
                }),
            ))
            .end(Button::new("clear", words.clear_steps()).tone(Tone::Ghost).disabled(empty || recording).on_click(
                act(cx, |screen: &mut Self, _, cx| {
                    screen.rows.clear();
                    screen.studio.update(cx, Studio::clear_steps);
                }),
            ))
            .end(
                Button::new("save", words.save_folder())
                    .icon(Icon::Download)
                    .tone(Tone::Secondary)
                    .disabled(empty)
                    .on_click(act(cx, |screen: &mut Self, _, cx| {
                        let machine = screen.machine;
                        screen.studio.update(cx, |studio, cx| studio.save_steps(machine, cx));
                    })),
            )
            .end(
                Button::new("copy", if self.copied { words.copied() } else { words.copy_markdown() })
                    .icon(Icon::Copy)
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
        let title = title_bar(words.record_steps(), |window, _| window.remove_window(), cx);
        WindowFrame::new().child(title).child(div().flex().flex_1().min_h_0().child(list).child(shown)).child(bar)
    }
}
