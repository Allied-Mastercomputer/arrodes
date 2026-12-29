//! Questions that have to be answered before something goes on: before a recording that would miss something, after one that did
//! not begin, and before the app ends.

use std::rc::Rc;

use allied_gpui::{Button, Checkbox, Icon, Look, NoteTone, Question, Tone};
use arrodes_core::area::Area;
use arrodes_core::port::{Browser, Monitor};
use gpui_kit::{
    div, prelude::FluentBuilder, Context, Entity, EventEmitter, IntoElement, ParentElement, Render, Styled, Window,
};

use super::support::{act, change, keep_out, Floating};
use crate::studio::{Choice, Purpose, Studio};

/// A recording that is about to begin.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// From the source that is set.
    Begin(Purpose),
    Record(Choice),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// The app is to end while something is recorded.
    Recording,
    /// The app is to end while a video is made.
    Exporting,
    NoMicrophone(Start),
    /// How much is free, as a person reads it, and for how many minutes that is enough.
    LittleRoom(Start, String, u64),
    /// The title of a window that is gone.
    AppGone(String),
    NoTab(Browser),
    /// Why it did not begin.
    NotStarted(String),
    /// What was recorded for so many seconds is to go, and with `again` a new recording takes its place.
    Loss {
        again: bool,
        seconds: u64,
    },
}

/// Whether it goes on; the safe answer is no.
pub struct Answered(pub bool);

pub struct AskScreen {
    studio: Entity<Studio>,
    monitor: Monitor,
    ask: Ask,
    floating: Rc<Floating>,
}

impl EventEmitter<Answered> for AskScreen {}

impl AskScreen {
    pub fn new(
        studio: Entity<Studio>,
        monitor: Monitor,
        ask: Ask,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let floating = Floating::new(&system, monitor);
        Self { studio, monitor, ask, floating }
    }
}

impl Render for AskScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, asks) = (studio.words(), studio.settings().asks_voice);
        let (icon, title, detail, no, yes) = match &self.ask {
            Ask::Recording => (
                Icon::Record,
                words.still_recording_now().to_owned(),
                words.still_recording_detail().to_owned(),
                words.go_on(),
                words.stop_keep_quit(),
            ),
            Ask::Exporting => (
                Icon::Download,
                words.export_runs().to_owned(),
                words.export_runs_detail().to_owned(),
                words.let_it_finish(),
                words.stop_it(),
            ),
            Ask::NoMicrophone(_) => (
                Icon::Microphone,
                words.no_microphone_now().to_owned(),
                words.no_voice_in_video().to_owned(),
                words.choose_one(),
                words.record_without_it(),
            ),
            Ask::LittleRoom(_, free, minutes) => (
                Icon::Disk,
                words.little_room(free),
                words.room_for(*minutes),
                words.free_some_space(),
                words.record_anyway(),
            ),
            Ask::AppGone(name) => (
                Icon::Window,
                words.app_not_open().to_owned(),
                words.was_closed(name),
                words.cancel(),
                words.choose_another(),
            ),
            Ask::NoTab(_) => (
                Icon::PanelTop,
                words.no_tab_chosen().to_owned(),
                words.no_tab_detail().to_owned(),
                words.cancel(),
                words.ask_again(),
            ),
            Ask::Loss { again: true, .. } => (
                Icon::RotateCcw,
                words.start_again_now().to_owned(),
                words.start_again_detail().to_owned(),
                words.keep_recording(),
                words.start_again(),
            ),
            Ask::Loss { again: false, seconds } => (
                Icon::Trash,
                words.throw_it_away().to_owned(),
                words.seconds_are_gone(*seconds),
                words.keep_recording(),
                words.throw_away_recording(),
            ),
            Ask::NotStarted(why) => {
                (Icon::Fault, words.could_not_start().to_owned(), why.clone(), words.copy_details(), words.try_again())
            }
        };
        let answer = |goes_on: bool| act(cx, move |_: &mut Self, _, cx| cx.emit(Answered(goes_on)));
        let last = if matches!(self.ask, Ask::Exporting | Ask::Loss { .. }) { Tone::Danger } else { Tone::Accent };
        let tone = if matches!(self.ask, Ask::NotStarted(_)) { NoteTone::Danger } else { NoteTone::Warning };
        let never = matches!(self.ask, Ask::NoMicrophone(_)).then(|| {
            let flip = change(cx, |screen: &mut Self, on: &bool, _, cx| {
                let on = *on;
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.asks_voice = !on, cx));
            });
            Checkbox::new("never", words.do_not_ask_again(), !asks, flip)
        });
        let question = Question::new(icon, title, detail)
            .tone(tone)
            .when_some(never, ParentElement::child)
            .answer(Button::new("no", no).tone(Tone::Secondary).on_click(answer(false)))
            .answer(Button::new("yes", yes).tone(last).on_click(answer(true)));
        let monitor = self.monitor.area;
        self.floating.hold(div().p(look.border.default).child(question), move |content, _| {
            let middle = |start: i32, whole: u32, long: u32| start + (whole.cast_signed() - long.cast_signed()) / 2;
            Area {
                left: middle(monitor.left, monitor.width, content.width),
                top: middle(monitor.top, monitor.height, content.height),
                ..content
            }
        })
    }
}
