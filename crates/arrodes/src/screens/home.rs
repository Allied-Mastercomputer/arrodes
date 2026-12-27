//! The small main window: what is made, of what, and what goes with it. One large button begins.

use allied_gpui::{
    Button, ButtonSize, Chip, ChipGroup, ChoiceTile, Icon, Look, Note, NoteTone, OptionList, OptionRow, Segmented,
    Select, Styling, Switch, Tone, WindowBar, WindowFrame,
};
use arrodes_core::settings::{hotkey_text, Deed, Settings, Source};
use gpui_kit::{
    div, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, hint, keep_out, title_bar};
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
    /// Choose a screen, an app or a tab to record.
    Choose(Source),
    /// Set the camera up.
    Camera,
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
    /// The name of the camera that is used; `None` when there is none.
    camera: Option<String>,
    /// The microphones: each with its name in the system and the one a person reads.
    microphones: Vec<(String, String)>,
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
        let mut screen = Self { studio, purpose: Purpose::Video, apps: 0, camera: None, microphones: Vec::new() };
        screen.look_around(cx);
        screen.studio.update(cx, Studio::check_microphone);
        screen
    }

    fn look_around(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        self.apps = studio.system().screen.programs().len();
        let (cameras, chosen) = (studio.system().cameras.clone(), studio.settings().camera.clone());
        let microphone = studio.system().microphone.clone();
        // asking for the cameras may take a moment
        let job = cx.background_executor().spawn(async move { (cameras.all(), microphone.all()) });
        cx.spawn(async move |screen, cx| {
            let (cameras, microphones) = job.await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                screen.microphones = microphones;
                let used = cameras.iter().find(|camera| camera.id == chosen).or(cameras.first());
                screen.camera = used.map(|camera| camera.name.clone());
                cx.notify();
            });
        })
        .detach();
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
        let can = studio.system().capabilities;
        let mut tiles = vec![(Source::Monitor, Icon::Screen, words.monitor(), screens)];
        // what the system cannot do is not offered
        if can.window_capture.is_ready() {
            tiles.push((Source::Window, Icon::Window, words.app(), words.open_apps(self.apps)));
        }
        if self.purpose == Purpose::Video && can.tab_capture.is_ready() {
            tiles.push((Source::Tab, Icon::Globe, words.tab(), words.a_browser_tab().to_owned()));
        }
        tiles.push((Source::Region, Icon::Region, words.region(), words.drag_a_box().to_owned()));
        let (video, screens) = (self.purpose == Purpose::Video, monitors.len());
        div().flex().gap(Look::of(cx).density.row_gap).children(tiles.into_iter().map(
            |(source, icon, label, detail)| {
                let choose = act(cx, move |screen: &mut Self, _, cx| {
                    screen.studio.update(cx, |studio, cx| studio.set_source(source, cx));
                    // there is something to choose from, so it is shown at once
                    if video && (source != Source::Region && (source != Source::Monitor || screens > 1)) {
                        cx.emit(HomeEvent::Choose(source));
                    }
                });
                ChoiceTile::new(label, icon, label, detail, choose).selected(source == chosen)
            },
        ))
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
        let switch = Self::switch("mic", s.microphone, |s| &mut s.microphone, cx);
        // one is not worth a choice
        let choice = (self.microphones.len() > 1).then(|| {
            let ids: Vec<String> =
                std::iter::once(String::new()).chain(self.microphones.iter().map(|(id, _)| id.clone())).collect();
            let names: Vec<String> = std::iter::once(words.default_microphone().to_owned())
                .chain(self.microphones.iter().map(|(_, name)| name.clone()))
                .collect();
            let chosen = ids.iter().position(|id| *id == s.microphone_id).unwrap_or_default();
            let choose = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
                let id = ids[*to].clone();
                screen.studio.update(cx, |studio, cx| studio.choose_microphone(id, cx));
            });
            div().w(look.part.column_label).child(Select::new("microphone", names, chosen, choose))
        });
        let several = choice.is_some();
        let control = div().flex().items_center().gap(look.density.inline_gap).children(choice).child(switch);
        let microphone = OptionRow::new(words.microphone(), control).icon(Icon::Microphone);
        let microphone = if studio.is_mute() {
            microphone.warning(words.no_microphone())
        } else if several {
            microphone
        } else {
            microphone.detail(words.default_microphone())
        };
        let gear = Button::new("camera", words.set_up_camera())
            .icon_only(Icon::Gear)
            .tone(Tone::Ghost)
            .size(ButtonSize::Small)
            .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Camera)));
        let camera = div().flex().items_center().gap(look.density.inline_gap).child(gear).child(Self::switch(
            "webcam",
            s.webcam,
            |s| &mut s.webcam,
            cx,
        ));
        let rows = [
            OptionRow::new(words.webcam(), camera).icon(Icon::Webcam).detail(self.camera_name(words)),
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
            .child(self.manner(words, cx))
            .child(div().text(&look.text.label_13_strong).child(words.record_with()))
            .child(OptionList::new(rows))
            .child(div().flex().flex_wrap().gap(look.density.inline_gap).children(chips))
    }

    /// A video at once, or its parts to be edited first.
    fn manner(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let edit = self.studio.read(cx).settings().edit_first;
        let choose = change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
            let edit = *chosen == 1;
            screen.set(|settings| settings.edit_first = edit, cx);
        });
        let look = Look::of(cx);
        div()
            .flex()
            .items_center()
            .gap(look.density.row_gap)
            .child(ChipGroup::new("manner", [words.quick_video(), words.edit_first()], usize::from(edit), choose))
            .child(hint(if edit { words.edit_first_hint() } else { words.quick_video_hint() }, cx))
    }

    /// The camera that is used.
    fn camera_name(&self, words: Words) -> String {
        self.camera.clone().unwrap_or_else(|| words.no_camera().to_owned())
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
        let begin = act(cx, |screen: &mut Self, _, cx| {
            let studio = screen.studio.read(cx);
            let source = studio.settings().source;
            let several = studio.system().screen.monitors().len() > 1;
            let listed = matches!(source, Source::Window | Source::Tab) || source == Source::Monitor && several;
            cx.emit(if screen.purpose == Purpose::Video && listed {
                HomeEvent::Choose(source)
            } else {
                HomeEvent::Begin(screen.purpose)
            });
        });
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
                    .children(self.troubles(words, cx)),
            )
            // outside of what is scrolled: the one button that matters is always seen
            .child(div().px(d.card_padding).pb(d.card_padding).child(begin))
            .child(Self::foot(words, cx))
    }
}
