//! The small main window.

use std::path::PathBuf;

use allied_gpui::{
    ActionTile, Button, Icon, Look, MediaTile, Note, NoteTone, OptionList, OptionRow, Segmented, Select, Styling,
    Switch, Tone, WindowFrame,
};
use arrodes_core::library::Kind;
use arrodes_core::settings::{hotkey_text, Deed, Settings, Source};
use gpui_kit::{
    div, Context, Entity, EventEmitter, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, Render, StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, cover, everywhere, keep_out, title_bar};
use super::thumbs::Thumbs;
use crate::studio::{Purpose, Studio, StudioEvent, Target};
use crate::words::Words;

/// Recent things shown.
const RECENT: usize = 3;
/// One column each, also while there are fewer.
const RECENT_COLUMNS: u16 = 3;
/// The delays offered, in seconds.
const DELAYS: [u64; 3] = [0, 3, 5];

/// A setting that is on or off.
type Field = fn(&mut Settings) -> &mut bool;

pub enum HomeEvent {
    /// The window goes first: it would stand in the way of what is captured.
    Begin(Purpose),
    /// The window is closed, and the app goes on in the tray. A window that closed itself could not tell it any more.
    Closed,
    /// A recent thing, opened as in the library.
    Open(Kind, PathBuf),
    Settings,
    Library,
    Steps,
    Replay,
}

pub struct HomeScreen {
    studio: Entity<Studio>,
    thumbs: Entity<Thumbs>,
    /// A recent thing that is pressed, and where.
    hold: Option<(PathBuf, Point<Pixels>)>,
}

impl EventEmitter<HomeEvent> for HomeScreen {}

impl HomeScreen {
    pub fn new(studio: Entity<Studio>, thumbs: Entity<Thumbs>, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        // it may still be on its way out when the picture is taken
        keep_out(window, studio.read(cx).system());
        cx.observe(&thumbs, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::LibraryChanged) {
                screen.follow(cx);
            }
            cx.notify();
        })
        .detach();
        let mut screen = Self { studio, thumbs, hold: None };
        screen.follow(cx);
        screen.studio.update(cx, Studio::check_microphone);
        screen
    }

    fn follow(&mut self, cx: &mut Context<'_, Self>) {
        let recent: Vec<_> = self.studio.read(cx).entries().iter().take(RECENT).cloned().collect();
        self.thumbs.update(cx, |thumbs, cx| thumbs.read(recent, cx));
    }

    /// A press on a recent thing that goes on takes it out of the app.
    fn follow_pointer(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let held = self.hold.take().filter(|_| event.pressed_button == Some(MouseButton::Left));
        let Some((path, from)) = held else { return };
        let way = event.position - from;
        if way.x.abs().max(way.y.abs()) < Look::of(cx).density.inset {
            self.hold = Some((path, from));
            return;
        }
        let entry = self.studio.read(cx).entries().iter().find(|entry| entry.path == path);
        let small = entry.and_then(|entry| self.thumbs.read(cx).get(entry)).and_then(|thumb| thumb.small.clone());
        self.studio.update(cx, |studio, cx| studio.drag_out(vec![path], small, cx));
    }

    /// What can be taken from the source, with its names.
    fn targets(&self, words: Words, cx: &Context<'_, Self>) -> Vec<(Target, String)> {
        let studio = self.studio.read(cx);
        match studio.settings().source {
            Source::Monitor => {
                let monitors = studio.system().screen.monitors();
                let first =
                    if monitors.len() > 1 { Some((Target::Pick, words.pick_monitor().to_owned())) } else { None };
                let named = monitors.iter().enumerate().map(|(i, m)| {
                    let size = format!("{}, {} × {}", words.monitor_number(i + 1), m.area.width, m.area.height);
                    (Target::Monitor(m.id), size)
                });
                let all = (monitors.len() > 1).then(|| (Target::Everything, words.all_monitors().to_owned()));
                first.into_iter().chain(named).chain(all).collect()
            }
            Source::Window => vec![
                (Target::Pick, words.pick_window().to_owned()),
                (Target::FrontWindow, words.front_window().to_owned()),
            ],
            Source::Region => vec![
                (Target::Pick, words.pick_when_capturing().to_owned()),
                (Target::LastRegion, words.last_region().to_owned()),
            ],
        }
    }

    fn switches(&self, words: Words, cx: &Context<'_, Self>) -> OptionList {
        let (s, mute) = (self.studio.read(cx).settings(), self.studio.read(cx).is_mute());
        let rows: [(&'static str, Icon, &'static str, &'static str, bool, Field); 6] = [
            ("mic", Icon::Microphone, words.microphone(), words.default_microphone(), s.microphone, |s| {
                &mut s.microphone
            }),
            ("sound", Icon::Sound, words.system_sound(), words.default_speaker(), s.system_sound, |s| {
                &mut s.system_sound
            }),
            ("keys", Icon::Keys, words.keys(), words.keys_where(s.keys_place), s.keys, |s| &mut s.keys),
            ("clicks", Icon::Click, words.clicks(), words.ring(), s.clicks, |s| &mut s.clicks),
            ("pointer", Icon::Pointer, words.pointer(), words.in_pictures(), s.pointer, |s| &mut s.pointer),
            ("webcam", Icon::Webcam, words.webcam(), words.lower_left(), s.webcam, |s| &mut s.webcam),
        ];
        OptionList::new(rows.map(|(id, icon, label, value, on, field)| {
            let switch = Switch::new(
                id,
                on,
                change(cx, move |screen: &mut Self, on: &bool, _, cx| {
                    let on = *on;
                    screen.studio.update(cx, |studio, cx| studio.change_settings(|s| *field(s) = on, cx));
                }),
            );
            let row = OptionRow::new(label, switch).icon(icon).value(if on { value } else { words.off() });
            if id == "mic" && mute {
                row.warning(words.no_microphone())
            } else {
                row
            }
        }))
    }

    fn recent(&self, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let entries = self.studio.read(cx).entries();
        let tiles: Vec<_> = entries
            .iter()
            .take(RECENT)
            .map(|entry| {
                let picture = self.thumbs.read(cx).get(entry).and_then(|thumb| thumb.image.clone());
                // a picture and a video of the same second have the same name
                let id = gpui_kit::SharedString::from(entry.path.to_string_lossy().into_owned());
                let (kind, path) = (entry.kind, entry.path.clone());
                let open = act(cx, move |_: &mut Self, _, cx| cx.emit(HomeEvent::Open(kind, path.clone())));
                let pressed = entry.path.clone();
                let hold = cx.listener(move |screen, event: &MouseDownEvent, _, _| {
                    screen.hold = Some((pressed.clone(), event.position));
                });
                div().min_w_0().on_mouse_down(MouseButton::Left, hold).child(MediaTile::new(
                    id,
                    cover(picture, cx),
                    entry.name.clone(),
                    open,
                ))
            })
            .collect();
        div().grid().grid_cols(RECENT_COLUMNS).gap(look.density.row_gap).children(tiles)
    }
}

impl Render for HomeScreen {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let studio = self.studio.read(cx);
        let (words, settings, target) = (studio.words(), studio.settings().clone(), studio.target());
        let sources = [Source::Monitor, Source::Window, Source::Region];
        let source = sources.iter().position(|source| *source == settings.source).unwrap_or_default();
        let targets = self.targets(words, cx);
        let chosen = targets.iter().position(|(one, _)| *one == target).unwrap_or_default();
        let kinds: Vec<Target> = targets.iter().map(|(one, _)| *one).collect();
        let delay = DELAYS.iter().position(|delay| *delay == settings.delay).unwrap_or_default();
        let keys = |deed| hotkey_text(settings.hotkeys.get(deed));
        let heading = |text: &'static str| div().text(&look.text.label_13_strong).child(text);
        let gear = Button::new("settings", words.settings())
            .icon_only(Icon::Gear)
            .tone(Tone::Ghost)
            .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Settings)));
        let title = title_bar("Arrodes", act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Closed)), cx)
            .action(gear)
            .minimize(|window, _| window.minimize_window());
        let picks = div()
            .flex()
            .items_center()
            .gap(d.row_gap)
            .child(div().flex_1().min_w_0().child(Select::new(
                "target",
                targets.into_iter().map(|(_, name)| name),
                chosen,
                change(cx, move |screen: &mut Self, chosen: &usize, _, cx| {
                    let target = kinds[*chosen];
                    screen.studio.update(cx, |studio, cx| studio.set_target(target, cx));
                }),
            )))
            .child(div().flex_none().w(look.part.field_narrow).child(Select::new(
                "delay",
                DELAYS.map(|delay| if delay == 0 { words.no_delay().to_owned() } else { words.after(delay) }),
                delay,
                change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                    let delay = DELAYS[*chosen];
                    screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.delay = delay, cx));
                }),
            )));
        let actions = div()
            .flex()
            .gap(d.row_gap)
            .child(
                ActionTile::new(
                    "capture",
                    Icon::Camera,
                    words.capture(),
                    keys(Deed::Picture),
                    act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Begin(Purpose::Picture))),
                )
                .primary(),
            )
            .child(
                ActionTile::new(
                    "record",
                    Icon::Record,
                    words.record(),
                    keys(Deed::Video),
                    act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Begin(Purpose::Video))),
                )
                .live(),
            );
        let unsaved = studio.is_unsaved();
        // a hotkey that does nothing is told where the person looks for it
        let taken: Vec<String> = studio
            .refused_hotkeys()
            .iter()
            .filter(|deed| matches!(deed, Deed::Picture | Deed::Video))
            .map(|deed| keys(*deed))
            .collect();
        let taken = (!taken.is_empty()).then(|| words.keys_are_taken(&taken.join(", ")));
        let more = div()
            .flex()
            .gap(d.row_gap)
            .child(
                Button::new("steps", words.record_steps())
                    .tone(Tone::Secondary)
                    .wide()
                    .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Steps))),
            )
            .child(
                Button::new(
                    "replay",
                    if settings.replay { words.save_last_moments() } else { words.keep_last_moments() },
                )
                .tone(Tone::Secondary)
                .wide()
                .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Replay))),
            );
        let library = Button::new("library", words.open_library())
            .tone(Tone::Link)
            .on_click(act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Library)));
        WindowFrame::new().child(everywhere(change(cx, Self::follow_pointer))).child(title).child(
            div()
                .flex()
                .flex_col()
                .gap(d.section_gap)
                .p(d.panel_padding)
                .id("home")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    Segmented::new(
                        "source",
                        [words.monitor(), words.window(), words.region()],
                        source,
                        change(cx, move |screen: &mut Self, chosen: &usize, _, cx| {
                            let source = sources[*chosen];
                            screen.studio.update(cx, |studio, cx| studio.set_source(source, cx));
                        }),
                    )
                    .fill(),
                )
                .child(picks)
                .child(actions)
                .children(taken.map(|text| Note::new(text).tone(NoteTone::Warning)))
                .children(unsaved.then(|| Note::new(words.last_not_saved()).tone(NoteTone::Warning)))
                .child(more)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(d.row_gap)
                        .child(heading(words.include()))
                        .child(self.switches(words, cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(d.row_gap)
                        .child(
                            div().flex().items_center().justify_between().child(heading(words.recent())).child(library),
                        )
                        .child(self.recent(cx)),
                ),
        )
    }
}
