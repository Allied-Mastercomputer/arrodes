//! Shows in up to three steps how the ring is used. Doing it leads on, and nothing is taken meanwhile.

use std::rc::Rc;

use allied_gpui::{Button, ButtonSize, FloatingCard, Icon, Kbd, Look, Progress, ProgressTone, Styling, Tone};
use arrodes_core::port::Monitor;
use arrodes_core::settings::{hotkey_text, Deed, Hotkeys};
use gpui_kit::{
    div, AnyElement, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    Window,
};

use super::card::{follow_stack, Cornered};
use super::edge::{caps, caps_and};
use super::place::physical;
use super::support::{act, keep_out, Floating};
use crate::studio::Studio;

/// What a person learns to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skill {
    Flick,
    Number,
    Edge,
}

pub enum LessonEvent {
    Closed,
    /// Other keys are wanted for the ring.
    Keys,
}

pub struct LessonCard {
    studio: Entity<Studio>,
    monitor: Monitor,
    floating: Rc<Floating>,
    /// Only what can be done on this system, and as it is set now.
    skills: Vec<Skill>,
    at: usize,
}

impl EventEmitter<LessonEvent> for LessonCard {}

impl Cornered for LessonCard {
    fn floating(&self) -> &Rc<Floating> {
        &self.floating
    }
}

/// What can be learnt with these settings.
pub fn skills(studio: &Studio) -> Vec<Skill> {
    let ring = &studio.settings().ring;
    let keys = studio.hears_ring() && ring.on && !studio.settings().hotkeys.ring.is_empty();
    let edge = ring.edge.on && studio.system().own_windows.waits_unseen();
    let keys = [Skill::Flick, Skill::Number].into_iter().filter(move |_| keys);
    keys.chain(edge.then_some(Skill::Edge)).collect()
}

impl LessonCard {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let floating = Floating::in_corner(&system, monitor, cx);
        follow_stack(cx);
        let skills = skills(studio.read(cx));
        Self { studio, monitor, floating, skills, at: 0 }
    }

    /// Whether something is still to be tried; what is chosen in the ring is not done then.
    pub fn goes_on(&self) -> bool {
        self.at < self.skills.len()
    }

    pub fn learn(&mut self, skill: Skill, cx: &mut Context<'_, Self>) {
        if self.skills.get(self.at) == Some(&skill) {
            self.at += 1;
            cx.notify();
        }
    }

    fn step(&self, skill: Skill, cx: &Context<'_, Self>) -> FloatingCard {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, settings) = (studio.words(), studio.settings());
        let keys = hotkey_text(settings.hotkeys.get(Deed::Ring));
        let usual = settings.hotkeys.ring == Hotkeys::default().ring;
        let (title, text, shown) = match skill {
            Skill::Flick => {
                let text = if usual { words.flick_with_usual_keys().to_owned() } else { words.flick_with_keys(&keys) };
                (words.hold_flick_and_let_go(), text, Some(caps(&keys, &look)))
            }
            Skill::Number => {
                let number = caps_and(&keys, words.then(), &look).child(Kbd("2".into()));
                (words.or_with_no_mouse(), words.press_the_number().to_owned(), Some(number))
            }
            Skill::Edge => (
                words.forgot_the_keys(),
                words.find_the_line(settings.ring.edge.side, settings.ring.edge.presses),
                None,
            ),
        };
        let skip = act(cx, |card: &mut Self, _, cx| {
            card.at += 1;
            cx.notify();
        });
        let other = act(cx, |_: &mut Self, _, cx| cx.emit(LessonEvent::Keys));
        #[allow(clippy::cast_precision_loss, reason = "three at most")]
        let share = (self.at + 1) as f32 / self.skills.len().max(1) as f32;
        let note = words.step_of(self.at + 1, self.skills.len());
        let rows = div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .children(shown)
            .child(Progress(share, ProgressTone::Accent))
            .child(div().text(&look.text.label_12).text_color(look.color.text_secondary).child(note));
        FloatingCard::new(title, text)
            .child(rows)
            .action(Button::new("skip", words.skip()).size(ButtonSize::Small).tone(Tone::Ghost).on_click(skip))
            .action(
                Button::new("other-keys", words.other_keys())
                    .icon(Icon::Gear)
                    .size(ButtonSize::Small)
                    .tone(Tone::Secondary)
                    .on_click(other),
            )
    }

    fn end(&self, cx: &Context<'_, Self>) -> FloatingCard {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let words = studio.words();
        let keys = hotkey_text(studio.settings().hotkeys.get(Deed::Ring));
        let called =
            (studio.hears_ring() && !keys.is_empty()).then(|| caps_and(&keys, words.calls_it_anywhere(), &look));
        let again = act(cx, |card: &mut Self, _, cx| {
            card.at = 0;
            cx.notify();
        });
        FloatingCard::new(words.you_know_the_ring(), words.see_this_again())
            .children(called.map(IntoElement::into_any_element))
            .action(
                Button::new("lesson-done", words.done())
                    .icon(Icon::Check)
                    .size(ButtonSize::Small)
                    .tone(Tone::Accent)
                    .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(LessonEvent::Closed))),
            )
            .action(
                Button::new("once-more", words.once_more())
                    .icon(Icon::Undo2)
                    .size(ButtonSize::Small)
                    .tone(Tone::Secondary)
                    .on_click(again),
            )
    }
}

impl Render for LessonCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let card: AnyElement = match self.skills.get(self.at) {
            Some(skill) => self.step(*skill, cx).framed().into_any_element(),
            None => self.end(cx).framed().into_any_element(),
        };
        let gap = physical(&self.monitor, look.density.card_padding);
        let content = div().child(div().id("lesson").p(look.border.default).child(card));
        self.floating.hold_in_corner(content, gap)
    }
}
