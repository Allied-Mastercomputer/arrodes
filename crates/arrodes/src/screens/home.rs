//! The small main window: what is made, of what, and what goes with it. One large button begins.

use allied_gpui::{
    Button, ButtonSize, Chip, ChipGroup, ChoiceTile, Icon, Look, Note, NoteTone, OptionList, OptionRow, Segmented,
    Styling, Switch, Tone, WindowBar, WindowFrame,
};
use arrodes_core::settings::{hotkey_text, Deed, Settings, Source};
use gpui_kit::{
    div, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, keep_out, title_bar};
use crate::studio::{Purpose, Studio};
use crate::words::Words;

/// The delays offered before a picture, in seconds.
const DELAYS: [u64; 3] = [0, 3, 5];
/// The count before a recording, in seconds.
const COUNT: u64 = 3;

/// A setting that is on or off.
type Field = fn(&mut Settings) -> &mut bool;
/// What a press at the foot of the window asks for.
type Go = fn() -> HomeEvent;

pub enum HomeEvent {
    /// The window goes first: it would stand in the way of what is captured.
    Begin(Purpose),
    /// The window is closed, and the app goes on in the tray. A window that closed itself could not tell it any more.
    Closed,
    Settings,
    Library,
    Steps,
    Replay,
    Join,
}

pub struct HomeScreen {
    studio: Entity<Studio>,
    purpose: Purpose,
    /// How many windows of other programs are open. Counted when the person comes to this window, not at every drawing.
    apps: usize,
}

impl EventEmitter<HomeEvent> for HomeScreen {}

impl HomeScreen {
    pub fn new(studio: Entity<Studio>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        // it may still be on its way out when the picture is taken
        keep_out(window, studio.read(cx).system());
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |screen, window, cx| {
            if window.is_window_active() {
                screen.look_around(cx);
            }
        })
        .detach();
        let mut screen = Self { studio, purpose: Purpose::Video, apps: 0 };
        screen.look_around(cx);
        screen.studio.update(cx, Studio::check_microphone);
        screen
    }

    fn look_around(&mut self, cx: &mut Context<'_, Self>) {
        self.apps = self.studio.read(cx).system().screen.programs().len();
        cx.notify();
    }

    fn set(&self, f: impl FnOnce(&mut Settings), cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| studio.change_settings(f, cx));
    }

    fn sources(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let studio = self.studio.read(cx);
        let monitors = studio.system().screen.monitors();
        let screens = match monitors.as_slice() {
            [only] => words.size(only.area.width, only.area.height),
            many => words.connected(many.len()),
        };
        let chosen = studio.settings().source;
        let tiles = [
            (Source::Monitor, Icon::Screen, words.monitor(), screens),
            (Source::Window, Icon::Window, words.app(), words.open_apps(self.apps)),
            (Source::Region, Icon::Region, words.region(), words.drag_a_box().to_owned()),
        ];
        div().flex().gap(Look::of(cx).density.row_gap).children(tiles.map(|(source, icon, label, detail)| {
            let choose = act(cx, move |screen: &mut Self, _, cx| {
                screen.studio.update(cx, |studio, cx| studio.set_source(source, cx));
            });
            ChoiceTile::new(label, icon, label, detail, choose).selected(source == chosen)
        }))
    }

    fn switch(id: &'static str, on: bool, field: Field, cx: &Context<'_, Self>) -> Switch {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.set(|settings| *field(settings) = on, cx);
        });
        Switch::new(id, on, flip)
    }

    fn chip(icon: Icon, label: &'static str, on: bool, field: Field, cx: &Context<'_, Self>) -> Chip {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.set(|settings| *field(settings) = on, cx);
        });
        Chip::new(label, label, on, flip).icon(icon)
    }

    /// What goes into a video beside the picture.
    fn with_a_video(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let s = studio.settings();
        let microphone =
            OptionRow::new(words.microphone(), Self::switch("mic", s.microphone, |s| &mut s.microphone, cx))
                .icon(Icon::Microphone);
        let microphone = if studio.is_mute() {
            microphone.warning(words.no_microphone())
        } else {
            microphone.detail(words.default_microphone())
        };
        let rows = [
            OptionRow::new(words.webcam(), Self::switch("webcam", s.webcam, |s| &mut s.webcam, cx)).icon(Icon::Video),
            microphone,
            OptionRow::new(words.system_sound(), Self::switch("sound", s.system_sound, |s| &mut s.system_sound, cx))
                .icon(Icon::Sound)
                .detail(words.default_speaker()),
        ];
        let count = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            let delay = if *on { COUNT } else { 0 };
            screen.set(|settings| settings.delay = delay, cx);
        });
        let chips = [
            Self::chip(Icon::Keys, words.keys(), s.keys, |s| &mut s.keys, cx),
            Self::chip(Icon::Click, words.clicks_short(), s.clicks, |s| &mut s.clicks, cx),
            Self::chip(Icon::Pointer, words.pointer_short(), s.pointer, |s| &mut s.pointer, cx),
            Chip::new("count", words.count_down(), s.delay > 0, count).icon(Icon::Timer),
        ];
        div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .child(div().text(&look.text.label_13_strong).child(words.record_with()))
            .child(OptionList::new(rows))
            .child(div().flex().flex_wrap().gap(look.density.inline_gap).children(chips))
    }

    fn with_a_picture(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let s = self.studio.read(cx).settings();
        let delay = DELAYS.iter().position(|delay| *delay == s.delay).unwrap_or_default();
        let delays = ChipGroup::new(
            "delay",
            DELAYS.map(|delay| if delay == 0 { words.none().to_owned() } else { words.seconds(delay) }),
            delay,
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                let delay = DELAYS[*chosen];
                screen.set(|settings| settings.delay = delay, cx);
            }),
        );
        let pointer = Self::switch("pointer", s.pointer, |s| &mut s.pointer, cx);
        let detail = if s.pointer { words.in_the_picture() } else { words.not_in_the_picture() };
        let rows = [
            OptionRow::new(words.pointer(), pointer).icon(Icon::Pointer).detail(detail),
            OptionRow::new(words.delay(), delays).icon(Icon::Timer),
        ];
        div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .child(div().text(&look.text.label_13_strong).child(words.on_the_picture()))
            .child(OptionList::new(rows))
    }

    /// What does not work, told where the person is about to use it.
    fn troubles(&self, words: Words, cx: &Context<'_, Self>) -> impl Iterator<Item = Note> {
        let studio = self.studio.read(cx);
        let taken: Vec<String> = studio
            .refused_hotkeys()
            .iter()
            .filter(|deed| matches!(deed, Deed::Picture | Deed::Video))
            .map(|deed| hotkey_text(studio.settings().hotkeys.get(*deed)))
            .collect();
        let taken = (!taken.is_empty()).then(|| words.keys_are_taken(&taken.join(", ")));
        let unsaved = studio.is_unsaved().then(|| words.last_not_saved().to_owned());
        taken.into_iter().chain(unsaved).map(|text| Note::new(text).tone(NoteTone::Warning))
    }

    fn foot(words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let places: [(&str, Icon, &str, Go); 4] = [
            ("steps", Icon::Steps, words.steps(), || HomeEvent::Steps),
            ("moments", Icon::History, words.last_moments(), || HomeEvent::Replay),
            ("join", Icon::Merge, words.join(), || HomeEvent::Join),
            ("library", Icon::Images, words.library(), || HomeEvent::Library),
        ];
        WindowBar::bottom().children(places.map(|(id, icon, label, event)| {
            let go = act(cx, move |_: &mut Self, _, cx| cx.emit(event()));
            let button = Button::new(id, label).icon(icon).tone(Tone::Ghost).size(ButtonSize::Small).on_click(go);
            div().flex().flex_1().justify_center().child(button)
        }))
    }
}

impl Render for HomeScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let picture = self.purpose == Purpose::Picture;
        let gear = Button::new("settings", words.settings())
            .icon_only(Icon::Gear)
            .tone(Tone::Ghost)
            .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Settings)));
        let title = title_bar("Arrodes", act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Closed)), cx)
            .action(gear)
            .minimize(|window, _| window.minimize_window());
        let kinds = Segmented::new(
            "purpose",
            [words.record_video(), words.take_picture()],
            usize::from(picture),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.purpose = [Purpose::Video, Purpose::Picture][*chosen];
                cx.notify();
            }),
        )
        .fill();
        let begin = act(cx, |screen: &mut Self, _, cx| cx.emit(HomeEvent::Begin(screen.purpose)));
        let begin = if picture {
            Button::new("begin", words.take_the_picture()).icon(Icon::Camera).tone(Tone::Accent)
        } else {
            Button::new("begin", words.start_recording()).icon(Icon::Record).tone(Tone::Danger)
        }
        .size(ButtonSize::ExtraLarge)
        .wide()
        .on_click(begin);
        let extras = if picture {
            self.with_a_picture(words, cx).into_any_element()
        } else {
            self.with_a_video(words, cx).into_any_element()
        };
        WindowFrame::new()
            .child(title)
            .child(
                div()
                    .id("home")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(d.region_gap)
                    .p(d.card_padding)
                    .child(kinds)
                    .child(self.sources(words, cx))
                    .child(extras)
                    .children(self.troubles(words, cx))
                    .child(div().flex_1())
                    .child(begin),
            )
            .child(Self::foot(words, cx))
    }
}
