//! The settings.

use std::path::{Path, PathBuf};

use allied_gpui::{
    Button, ButtonSize, Icon, Kbd, Look, MediaTile, Note, NoteTone, OptionList, OptionRow, Progress, ProgressTone,
    SampleWords, Segmented, Select, ShortcutList, ShortcutRow, Styling, Switch, Tabs, ThemeSample, Tone,
};
use am_tokens::window::THEMES;
use am_tokens::Shade;
use arrodes_core::camera::FaceShape;
use arrodes_core::export::RATES;
use arrodes_core::settings::{
    hotkey_from, hotkey_text, system_use, AfterPicture, Appearance, Deed, Held, KeysLook, KeysPlace, KeysSize,
    Language, Naming, Settings, PRINT_SCREEN,
};
use gpui_kit::{
    div, prelude::FluentBuilder, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ModifiersChangedEvent, ParentElement, PathPromptOptions, Render,
    StatefulInteractiveElement, Styled, Window, WindowAppearance,
};

use super::support::{act, change, hint, place};
use crate::studio::{Space, Studio, StudioEvent};
use crate::words::Words;

mod ring;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Recording,
    Camera,
    Ring,
    Hotkeys,
    Files,
}

const PAGES: [Page; 7] =
    [Page::General, Page::Look, Page::Recording, Page::Camera, Page::Ring, Page::Hotkeys, Page::Files];
/// How many letters side by side still leave room for the name of the setting; each choice takes the room of a few more.
const ROOM: usize = 64;
const AROUND: usize = 4;

pub enum PreferencesEvent {
    /// Set the camera up.
    Camera,
    /// Show how the ring is used.
    Lesson,
}

pub struct PreferencesScreen {
    studio: Entity<Studio>,
    page: Page,
    /// The deed whose new keys are awaited.
    typing: Option<Deed>,
    /// The deed that already has the keys which were just typed for another one.
    taken: Option<(Deed, Deed)>,
    /// What was just pressed cannot be a hotkey.
    unfit: bool,
    /// Ctrl, Alt and the others that are held while a hotkey is typed.
    held: Held,
    ring: ring::RingPage,
    /// What the files take; `None` while it is counted.
    space: Option<Space>,
    /// What takes the room is shown one by one.
    spread: bool,
    /// The cameras and microphones, each with its name in the system and the one a person reads.
    cameras: Vec<(String, String)>,
    microphones: Vec<(String, String)>,
    focus: FocusHandle,
}

impl EventEmitter<PreferencesEvent> for PreferencesScreen {}

impl PreferencesScreen {
    pub fn new(studio: Entity<Studio>, page: Page, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| match event {
            StudioEvent::SettingsChanged => cx.notify(),
            StudioEvent::KeyTyped(held, key) => screen.typed(*held, key, cx),
            _ => {}
        })
        .detach();
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::LibraryChanged) {
                screen.count_space(cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        cx.on_release(|screen, cx| screen.studio.update(cx, |studio, cx| studio.set_typing_hotkey(false, cx))).detach();
        let system = studio.read(cx).system().clone();
        // asking what is plugged in may take a moment
        let job = cx.background_executor().spawn(async move {
            let cameras = system.cameras.all().into_iter().map(|camera| (camera.id, camera.name)).collect();
            (cameras, system.microphone.all())
        });
        cx.spawn(async move |screen, cx| {
            let (cameras, microphones) = job.await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                (screen.cameras, screen.microphones) = (cameras, microphones);
                cx.notify();
            });
        })
        .detach();
        let screen = Self {
            studio,
            page,
            typing: None,
            taken: None,
            unfit: false,
            held: Held::default(),
            ring: ring::RingPage::default(),
            space: None,
            spread: false,
            cameras: Vec::new(),
            microphones: Vec::new(),
            focus,
        };
        screen.count_space(cx);
        screen
    }

    fn count_space(&self, cx: &mut Context<'_, Self>) {
        let job = self.studio.update(cx, |studio, cx| studio.space(cx));
        cx.spawn(async move |screen, cx| {
            let space = job.await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                screen.space = Some(space);
                cx.notify();
            });
        })
        .detach();
    }

    fn set(&self, change: impl FnOnce(&mut Settings), cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| studio.change_settings(change, cx));
    }

    fn await_keys(&mut self, deed: Option<Deed>, cx: &mut Context<'_, Self>) {
        (self.typing, self.unfit, self.held, self.ring.wrong) = (deed, false, Held::default(), None);
        self.studio.update(cx, |studio, cx| studio.set_typing_hotkey(deed.is_some(), cx));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<'_, Self>) {
        if self.typing.is_some() {
            // the system would do with them what it always does, such as closing the window
            cx.stop_propagation();
        }
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        // a digit with Shift may come as the sign it writes, and then without the Shift
        let shift = held.shift || window.modifiers().shift;
        let held = Held { control: held.control, alt: held.alt, shift, system: held.platform };
        self.typed(held, key, cx);
    }

    /// Ctrl and the others are seen as soon as they are held.
    fn holds(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<'_, Self>) {
        if self.typing.is_some() {
            let held = event.modifiers;
            self.held = Held { control: held.control, alt: held.alt, shift: held.shift, system: held.platform };
            cx.notify();
        }
    }

    /// A key for the hotkey that is awaited.
    fn typed(&mut self, held: Held, key: &str, cx: &mut Context<'_, Self>) {
        let Some(deed) = self.typing else { return };
        if key == "escape" {
            self.await_keys(None, cx);
            return;
        }
        let clears = held == Held::default() && ["delete", "backspace"].contains(&key);
        let keys = if clears { Some(String::new()) } else { hotkey_from(held, key) };
        let Some(keys) = keys else {
            // Ctrl, Alt and the others come one after the other; only a whole press that does not do is worth a word
            self.unfit = !["control", "alt", "shift", "platform", "function"].contains(&key);
            if self.unfit && deed == Deed::Ring {
                self.ring.wrong = Some(self.studio.read(cx).words().hold_something_with_it().to_owned());
            }
            cx.notify();
            return;
        };
        if deed == Deed::Ring && !keys.is_empty() {
            // the keys go on being awaited until some do
            self.ring.wrong = self.why_not_the_ring(held, &keys, cx);
            if self.ring.wrong.is_some() {
                cx.notify();
                return;
            }
        }
        let set = self.studio.update(cx, |studio, cx| studio.set_hotkey(deed, keys, cx));
        self.taken = set.err().map(|other| (deed, other));
        self.await_keys(None, cx);
    }

    /// What speaks against these keys for the ring. It is held, so a key alone will not do.
    fn why_not_the_ring(&self, held: Held, keys: &str, cx: &App) -> Option<String> {
        let studio = self.studio.read(cx);
        let (words, text) = (studio.words(), hotkey_text(keys));
        if !(held.control || held.alt || held.shift) {
            return Some(words.hold_something_with_it().to_owned());
        }
        if let Some(what) = system_use(keys) {
            return Some(words.keys_are(&text, words.system_use(what)));
        }
        let others = Deed::ALL.into_iter().filter(|deed| *deed != Deed::Ring);
        let other = others.into_iter().find(|deed| studio.settings().hotkeys.get(*deed).eq_ignore_ascii_case(keys));
        other.map(|deed| words.keys_are(&text, words.deed_long(deed)))
    }

    /// Where the keys go that are typed for a hotkey.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Another place of the window is shown: no keys are awaited any more.
    pub fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.await_keys(None, cx);
    }

    pub fn show(&mut self, page: Page, cx: &mut Context<'_, Self>) {
        (self.page, self.spread) = (page, false);
        if page == Page::Ring {
            self.look_at_desktop(cx);
        }
        self.await_keys(None, cx);
    }

    // ---- the kinds of rows ----

    /// Rows that belong together, with what they are about above them.
    fn group(
        title: Option<&'static str>,
        rows: impl IntoIterator<Item = OptionRow>,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let look = Look::of(cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(look.density.row_gap)
            .children(title.map(|title| div().text(&look.text.label_13_strong).child(title)))
            .child(OptionList::new(rows))
            .into_any_element()
    }

    /// One of a few: side by side when there is room for all of them, else in a list that opens.
    fn one_of(
        id: &'static str,
        names: Vec<String>,
        chosen: usize,
        set: impl Fn(&mut Self, usize, &mut Context<'_, Self>) + 'static,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let choose = change(cx, move |screen: &mut Self, chosen: &usize, _, cx| set(screen, *chosen, cx));
        if names.iter().map(|name| name.chars().count() + AROUND).sum::<usize>() <= ROOM {
            return Segmented::new(id, names, chosen, choose).into_any_element();
        }
        let width = Look::of(cx).part.field_width;
        div().w(width).child(Select::new(id, names, chosen, choose)).into_any_element()
    }

    /// A row that offers the values of one setting.
    fn choice<T: Copy + PartialEq + 'static>(
        id: &'static str,
        label: &'static str,
        options: &[(T, String)],
        now: T,
        set: fn(&mut Settings, T),
        cx: &Context<'_, Self>,
    ) -> OptionRow {
        let values: Vec<T> = options.iter().map(|(value, _)| *value).collect();
        let chosen = values.iter().position(|value| *value == now).unwrap_or_default();
        let names = options.iter().map(|(_, name)| name.clone()).collect();
        let pick = move |screen: &mut Self, chosen: usize, cx: &mut Context<'_, Self>| {
            let value = values[chosen];
            screen.set(|settings| set(settings, value), cx);
        };
        OptionRow::new(label, Self::one_of(id, names, chosen, pick, cx))
    }

    fn folder(
        id: &'static str,
        words: Words,
        label: &'static str,
        now: &Path,
        set: fn(&mut Settings, PathBuf),
        cx: &Context<'_, Self>,
    ) -> OptionRow {
        let choose = act(cx, move |_: &mut Self, _, cx| {
            let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
            let answer = cx.prompt_for_paths(options);
            cx.spawn(async move |screen, cx| {
                let Ok(Ok(Some(mut paths))) = answer.await else { return };
                let Some(path) = paths.pop() else { return };
                let _ = screen.update(cx, |screen, cx| screen.set(|settings| set(settings, path), cx));
            })
            .detach();
        });
        let button = Button::new(id, words.change_it()).tone(Tone::Secondary).size(ButtonSize::Small).on_click(choose);
        let (place, shown) = (now.to_owned(), if id == "videos" { "open-videos" } else { "open-pictures" });
        let open = act(cx, move |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| studio.open_folder(&place, cx));
        });
        let open = Button::new(shown, words.open_it()).tone(Tone::Ghost).size(ButtonSize::Small).on_click(open);
        let buttons = div()
            .flex()
            .items_center()
            .gap(Look::of(cx).density.inline_gap)
            .child(div().debug_selector(|| shown.to_owned()).child(open))
            .child(div().debug_selector(|| id.to_owned()).child(button));
        OptionRow::new(label, buttons).path(now.to_string_lossy().into_owned())
    }

    /// A row with a switch.
    fn flag(
        id: &'static str,
        label: &'static str,
        on: bool,
        set: fn(&mut Settings, bool),
        cx: &Context<'_, Self>,
    ) -> OptionRow {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.set(|settings| set(settings, on), cx);
        });
        OptionRow::new(label, Switch::new(id, on, flip))
    }

    // ---- the pages ----

    fn general(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let s = self.studio.read(cx).settings();
        let app = [
            Self::choice(
                "language",
                words.language(),
                &[(Language::English, "English".to_owned()), (Language::Vietnamese, "Tiếng Việt".to_owned())],
                s.language,
                |s, v| s.language = v,
                cx,
            )
            .icon(Icon::Globe),
            Self::flag("open-at-login", words.open_at_login(), s.open_at_login, |s, v| s.open_at_login = v, cx)
                .icon(Icon::Send)
                .detail(words.open_at_login_hint()),
        ];
        let after = [
            Self::choice(
                "closing",
                words.closing_the_window(),
                &[(false, words.hides_to_tray().to_owned()), (true, words.quits().to_owned())],
                s.close_quits,
                |s, v| s.close_quits = v,
                cx,
            )
            .icon(Icon::Close),
            Self::choice(
                "after-picture",
                words.after_a_picture(),
                &[
                    (AfterPicture::Save, words.after_card().to_owned()),
                    (AfterPicture::Tools, words.after_tools().to_owned()),
                    (AfterPicture::Copy, words.after_copy().to_owned()),
                ],
                s.after_picture,
                |s, v| s.after_picture = v,
                cx,
            )
            .icon(Icon::Camera),
            Self::choice(
                "after-recording",
                words.after_a_recording(),
                &[(true, words.after_card().to_owned()), (false, words.after_open().to_owned())],
                s.card_after_video,
                |s, v| s.card_after_video = v,
                cx,
            )
            .icon(Icon::Record),
        ];
        let told = [
            Self::choice(
                "card",
                words.quick_card(),
                &[(8, words.seconds(8)), (15, words.seconds(15)), (0, words.until_closed().to_owned())],
                s.card_seconds,
                |s, v| s.card_seconds = v,
                cx,
            )
            .icon(Icon::Timer),
            Self::flag("sounds", words.sounds(), s.sounds, |s, v| s.sounds = v, cx)
                .icon(Icon::Sound)
                .detail(words.sounds_hint()),
        ];
        vec![Self::group(None, app, cx), Self::group(None, after, cx), Self::group(None, told, cx)]
    }

    /// The colours of the whole app: every theme the design system has.
    fn look(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let s = self.studio.read(cx).settings();
        let shade = Self::choice(
            "appearance",
            words.appearance(),
            &[
                (Appearance::System, words.follow_system().to_owned()),
                (Appearance::Light, words.light().to_owned()),
                (Appearance::Dark, words.dark().to_owned()),
            ],
            s.appearance,
            |s, v| s.appearance = v,
            cx,
        )
        .icon(Icon::SunDim)
        .detail(words.appearance_hint());
        vec![Self::group(Some(words.light_or_dark()), [shade], cx), self.themes(words, cx).into_any_element()]
    }

    /// Every theme with a small sample drawn in its own colours.
    fn themes(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let settings = self.studio.read(cx).settings();
        let shade = match settings.appearance {
            Appearance::Light => Shade::Light,
            Appearance::Dark => Shade::Dark,
            Appearance::System => match cx.window_appearance() {
                WindowAppearance::Light | WindowAppearance::VibrantLight => Shade::Light,
                WindowAppearance::Dark | WindowAppearance::VibrantDark => Shade::Dark,
            },
        };
        let now = settings.theme.clone();
        let tiles = THEMES.iter().map(|theme| {
            let sample = move |corner| {
                let words = SampleWords {
                    title: words.record().into(),
                    detail: words.webcam().into(),
                    on: words.on().into(),
                    live: "0:42".into(),
                };
                ThemeSample::new(theme, shade, words, corner).into_any_element()
            };
            let name = theme.name;
            let pick = act(cx, move |screen: &mut Self, _, cx| {
                screen.set(|settings| name.clone_into(&mut settings.theme), cx);
            });
            MediaTile::new(name, sample, theme_name(name), pick).selected(now == name)
        });
        let tiles: Vec<_> = tiles.collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(d.row_gap)
            .child(div().text(&look.text.label_13_strong).child(words.theme()))
            .child(div().grid().grid_cols(4).gap(d.section_gap).children(tiles))
    }

    fn recording(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let s = self.studio.read(cx).settings();
        let begins = [
            Self::choice(
                "manner",
                words.start_with(),
                &[(false, words.quick_video().to_owned()), (true, words.edit_first().to_owned())],
                s.edit_first,
                |s, v| s.edit_first = v,
                cx,
            )
            .detail(words.start_with_hint()),
            Self::choice(
                "fps",
                words.frames_per_second(),
                &RATES.map(|rate| (rate, rate.to_string())),
                s.fps,
                |s, v| s.fps = v,
                cx,
            )
            .detail(words.smoother_and_larger()),
            Self::choice(
                "delay",
                words.count_before(),
                &[(0, words.none().to_owned()), (3, words.seconds(3)), (5, words.seconds(5))],
                s.delay,
                |s, v| s.delay = v,
                cx,
            )
            .detail(words.count_before_hint()),
        ];
        // what needs to know where the pointer is is offered only where the system tells it
        let studio = self.studio.read(cx);
        let points = [
            studio.can_point().then(|| Self::flag("pointer", words.pointer(), s.pointer, |s, v| s.pointer = v, cx)),
            studio.can_click().then(|| {
                Self::flag("clicks", words.clicks_short(), s.clicks, |s, v| s.clicks = v, cx)
                    .detail(words.clicks_hint())
            }),
            studio
                .can_halo()
                .then(|| Self::flag("halo", words.halo(), s.halo, |s, v| s.halo = v, cx).detail(words.halo_hint())),
        ];
        let keys = Self::flag("keys", words.pressed_keys(), s.keys, |s, v| s.keys = v, cx)
            .detail(words.keys_off_for_passwords());
        let shown = points.into_iter().flatten().chain([keys]);
        let megabytes = [10, 20, 50].map(|n| (n, format!("{n} MB")));
        let other = [
            Self::flag("fades", words.marks_fade(), s.ink_fades, |s, v| s.ink_fades = v, cx),
            Self::choice("limit", words.limit_of_fit(), &megabytes, s.limit_mb, |s, v| s.limit_mb = v, cx)
                .detail(words.limit_hint()),
        ];
        vec![
            Self::group(Some(words.recording()), begins, cx),
            Self::group(Some(words.shown_in_the_video()), shown, cx),
            Self::group(Some(words.drawing_and_files()), other, cx),
        ]
    }

    fn devices(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        const SHAPES: [FaceShape; 3] = [FaceShape::Round, FaceShape::Square, FaceShape::Wide];
        let s = self.studio.read(cx).settings();
        let (ids, names): (Vec<String>, Vec<String>) = self.cameras.iter().cloned().unzip();
        let used = ids.iter().position(|id| *id == s.camera).unwrap_or_default();
        let chosen = if s.webcam { used } else { ids.len() };
        let names = names.into_iter().chain([words.none().to_owned()]).collect();
        let camera = move |screen: &mut Self, to: usize, cx: &mut Context<'_, Self>| {
            let id = ids.get(to).cloned();
            screen.studio.update(cx, |studio, cx| {
                studio.change_settings(|settings| settings.webcam = id.is_some(), cx);
                if let Some(id) = id {
                    studio.choose_camera(id, cx);
                }
            });
        };
        let camera = OptionRow::new(words.webcam(), Self::one_of("camera", names, chosen, camera, cx));
        let shape = move |screen: &mut Self, to: usize, cx: &mut Context<'_, Self>| {
            screen.studio.update(cx, |studio, cx| studio.change_face(|face| face.look.shape = SHAPES[to], cx));
        };
        let shapes = [words.round(), words.square(), words.wide()].map(str::to_owned).to_vec();
        let now = SHAPES.iter().position(|shape| *shape == s.face.look.shape).unwrap_or_default();
        let shape = OptionRow::new(words.shape(), Self::one_of("shape", shapes, now, shape, cx));
        let flip = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.studio.update(cx, |studio, cx| studio.change_face(|face| face.look.mirrored = on, cx));
        });
        let mirror = OptionRow::new(words.mirror(), Switch::new("mirrored", s.face.look.mirrored, flip));
        let open = Button::new("set-up", words.set_up_camera()).tone(Tone::Secondary).size(ButtonSize::Small);
        let details = act(cx, |_: &mut Self, _, cx| cx.emit(PreferencesEvent::Camera));
        let more = OptionRow::new(words.camera_details(), open.on_click(details));
        let ids: Vec<String> =
            std::iter::once(String::new()).chain(self.microphones.iter().map(|(id, _)| id.clone())).collect();
        let names = std::iter::once(words.default_microphone().to_owned())
            .chain(self.microphones.iter().map(|(_, name)| name.clone()))
            .collect();
        let now = ids.iter().position(|id| *id == s.microphone_id).unwrap_or_default();
        let microphone = move |screen: &mut Self, to: usize, cx: &mut Context<'_, Self>| {
            let id = ids[to].clone();
            screen.studio.update(cx, |studio, cx| studio.choose_microphone(id, cx));
        };
        let microphone = OptionRow::new(words.microphone(), Self::one_of("microphone", names, now, microphone, cx));
        Self::group(
            Some(words.webcam()),
            [
                camera.icon(Icon::VideoCamera),
                shape.icon(Icon::Round),
                mirror.icon(Icon::Mirror).detail(words.mirrored_hint()),
                more.icon(Icon::Gear).detail(words.camera_details_hint()),
                microphone.icon(Icon::Microphone),
            ],
            cx,
        )
    }

    fn camera_and_keys(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let s = self.studio.read(cx).settings();
        let keys = [
            Self::choice(
                "keys-which",
                words.which_keys(),
                &[(false, words.only_shortcuts().to_owned()), (true, words.everything_typed().to_owned())],
                s.keys_typed,
                |s, v| s.keys_typed = v,
                cx,
            )
            .icon(Icon::Keys),
            Self::choice(
                "keys-size",
                words.size_of_it(),
                &[
                    (KeysSize::Small, words.small().to_owned()),
                    (KeysSize::Medium, words.medium().to_owned()),
                    (KeysSize::Large, words.large().to_owned()),
                ],
                s.keys_size,
                |s, v| (s.keys_size, s.keys_percent) = (v, None),
                cx,
            )
            .icon(Icon::Resize),
            Self::choice(
                "keys-stay",
                words.keys_stay(),
                &[1, 2, 3].map(|n| (n, words.seconds(n))),
                s.keys_seconds,
                |s, v| s.keys_seconds = v,
                cx,
            )
            .icon(Icon::Timer),
            Self::choice(
                "keys-look",
                words.look(),
                &[
                    (KeysLook::Filled, words.keys_filled().to_owned()),
                    (KeysLook::Caps, words.keys_caps().to_owned()),
                    (KeysLook::Plate, words.keys_plate().to_owned()),
                ],
                s.keys_look,
                |s, v| s.keys_look = v,
                cx,
            )
            .icon(Icon::Palette),
            Self::choice(
                "keys-place",
                words.place(),
                &[
                    (KeysPlace::Left, words.bottom_left().to_owned()),
                    (KeysPlace::Center, words.bottom_center().to_owned()),
                    (KeysPlace::Right, words.bottom_right().to_owned()),
                ],
                s.keys_place,
                |s, v| (s.keys_place, s.keys_at) = (v, None),
                cx,
            )
            .icon(Icon::LayoutGrid),
        ];
        vec![self.devices(words, cx), Self::group(Some(words.pressed_keys()), keys, cx)]
    }

    fn hotkeys(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let look = Look::of(cx);
        let d = &look.density;
        let studio = self.studio.read(cx);
        let refused = studio.refused_hotkeys();
        let rows = Deed::ALL.into_iter().map(|deed| {
            let typing = self.typing == Some(deed);
            let keys = studio.settings().hotkeys.get(deed);
            let await_keys = act(cx, move |screen: &mut Self, window, cx| {
                screen.taken = None;
                screen.await_keys((!typing).then_some(deed), cx);
                window.focus(&screen.focus, cx);
            });
            let text = hotkey_text(keys);
            let caps = |text: &str| -> Vec<AnyElement> {
                text.split(" + ").map(|key| Kbd(key.to_owned().into()).into_any_element()).collect()
            };
            let shown: Vec<AnyElement> = match (typing, keys.is_empty()) {
                (true, _) if self.held != Held::default() => caps(&self.held.text()),
                (true, _) => vec![hint(words.press_new_keys(), cx).into_any_element()],
                (false, true) => vec![hint(words.not_set(), cx).into_any_element()],
                (false, false) => caps(&text),
            };
            let name = if keys.is_empty() { words.deed_long(deed).to_owned() } else { text.clone() };
            let control = div()
                .id(words.deed_long(deed))
                .debug_selector(move || name.clone())
                .flex()
                .items_center()
                .justify_end()
                .gap(d.inline_gap)
                .min_w(look.part.column_label)
                .cursor_pointer()
                .on_click(move |_, window, cx| await_keys(window, cx))
                // who presses something else has given it up, and the hotkeys work again
                .when(typing, |s| s.on_mouse_down_out(cx.listener(|screen, _, _, cx| screen.await_keys(None, cx))))
                .children(shown);
            let held = studio.print_screen_is_held() && keys == PRINT_SCREEN && !typing;
            let row = OptionRow::new(words.deed_long(deed), control);
            if deed == Deed::Ring {
                return match &self.ring.wrong {
                    _ if !studio.system().ring.hears() => row.detail(words.no_keys_from_afar()).disabled(true),
                    Some(wrong) if typing => row.warning(wrong.clone()),
                    _ if refused.contains(&deed) => row.warning(words.ring_keys_are_taken(&text)),
                    _ => row,
                };
            }
            match self.taken {
                Some((wanted, other)) if wanted == deed => row.warning(words.keys_belong_to(other)),
                _ if typing && self.unfit => row.warning(words.keys_unfit()),
                _ if held => row.warning(words.print_screen_is_held()),
                _ if refused.contains(&deed) => row.warning(words.hotkey_taken()),
                _ => row,
            }
        });
        let rows = OptionList::new(rows.collect::<Vec<_>>());
        let first = act(cx, |screen: &mut Self, _, cx| {
            screen.taken = None;
            screen.await_keys(None, cx);
            screen.studio.update(cx, Studio::reset_hotkeys);
        });
        let title = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text(&look.text.label_13_strong).child(words.in_any_app()))
            .child(Button::new("as-at-first", words.as_at_first()).tone(Tone::Link).on_click(first));
        let mut parts = vec![hint(words.click_hotkey(), cx).into_any_element()];
        parts.extend(self.print_screen(words, cx).map(IntoElement::into_any_element));
        parts.push(div().flex().flex_col().flex_none().gap(d.row_gap).child(title).child(rows).into_any_element());
        if studio.system().ring.hears() {
            let show = act(cx, |_: &mut Self, _, cx| cx.emit(PreferencesEvent::Lesson));
            let run = ShortcutRow::new(words.run_one()).gesture(words.flick_and_let_go()).detail(words.or_its_number());
            let away = ShortcutRow::new(words.put_it_away()).keys(["Esc"]);
            let list = ShortcutList::new(words.in_the_ring(), [run, away]);
            let show = Button::new("show-the-ring", words.show_me_how()).tone(Tone::Link).on_click(show);
            parts.push(div().flex_none().child(list.action(show)).into_any_element());
        }
        parts
    }

    /// Who has Print Screen, once a hotkey needs it: the system until the person takes the key, then this app until it is given back.
    fn print_screen(&self, words: Words, cx: &Context<'_, Self>) -> Option<Note> {
        let studio = self.studio.read(cx);
        let (held, mine) = (studio.print_screen_is_held(), studio.settings().took_print_screen);
        let press = |id: &'static str, name: &'static str, take: bool| {
            let act = act(cx, move |screen: &mut Self, _, cx| {
                screen.studio.update(cx, |studio, cx| studio.take_print_screen(take, cx));
            });
            Button::new(id, name).size(ButtonSize::Small).tone(Tone::Secondary).on_click(act)
        };
        if held {
            let take = press("take-print-screen", words.take_print_screen(), true);
            return Some(Note::new(words.system_has_print_screen()).tone(NoteTone::Warning).action(take));
        }
        let back = || press("give-print-screen", words.give_print_screen(), false);
        mine.then(|| Note::new(words.print_screen_is_ours()).action(back()))
    }

    fn files(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let studio = self.studio.read(cx);
        let s = studio.settings();
        let names =
            [(Naming::Time, words.name_time().to_owned()), (Naming::WindowAndTime, words.name_window().to_owned())];
        let places = [
            Self::folder("videos", words, words.videos(), studio.video_folder(), |s, path| s.video_folder = path, cx)
                .icon(Icon::Folder),
            Self::folder(
                "pictures",
                words,
                words.pictures(),
                studio.picture_folder(),
                |s, path| s.picture_folder = path,
                cx,
            )
            .icon(Icon::Camera),
            Self::choice("naming", words.file_names(), &names, s.naming, |s, v| s.naming = v, cx)
                .icon(Icon::Text)
                .detail(match s.naming {
                    Naming::Time => crate::clock::stamp(),
                    Naming::WindowAndTime => format!("{} {}", words.a_window_name(), crate::clock::stamp()),
                }),
        ];
        let kinds = [
            Self::choice(
                "video-kind",
                words.video(),
                &[(false, "MP4".to_owned()), (true, "GIF".to_owned())],
                s.gif,
                |s, v| s.gif = v,
                cx,
            )
            .icon(Icon::Record),
            Self::choice(
                "picture-kind",
                words.picture(),
                &[(false, "PNG".to_owned()), (true, "JPEG".to_owned())],
                s.jpeg,
                |s, v| s.jpeg = v,
                cx,
            )
            .icon(Icon::Camera),
        ];
        let space = self.space.clone().unwrap_or_default();
        let free = space.free.map_or_else(|| "?".to_owned(), gigabytes);
        let used = match &self.space {
            Some(space) => words.used_and_free(&gigabytes(space.used), &free),
            None => words.counting_space().to_owned(),
        };
        let spread = act(cx, |screen: &mut Self, _, cx| {
            screen.spread = true;
            cx.notify();
        });
        let spread = Button::new("look-at-space", words.look_at_it())
            .tone(Tone::Secondary)
            .size(ButtonSize::Small)
            .on_click(spread);
        let used = OptionRow::new(words.used_by_files(), spread).icon(Icon::Disk).detail(used);
        if self.spread {
            // in the place of the page: below it, nobody would see that something has come
            let back = act(cx, |screen: &mut Self, _, cx| screen.show(Page::Files, cx));
            let back = Button::new("back", words.files()).icon(Icon::Undo2).tone(Tone::Ghost).on_click(back);
            let back = div().flex().flex_none().child(back).into_any_element();
            return std::iter::once(back).chain(self.space_page(&space, &free, words, cx)).collect();
        }
        vec![Self::group(None, places, cx), Self::group(None, kinds, cx), Self::group(None, [used], cx)]
    }

    /// What the files take one by one, and what can go.
    fn space_page(&self, space: &Space, free: &str, words: Words, cx: &Context<'_, Self>) -> [AnyElement; 3] {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let s = studio.settings();
        let heap = |id: &'static str, name: &'static str, (paths, bytes): &(Vec<PathBuf>, u64)| {
            let (count, paths) = (paths.len(), paths.clone());
            let delete = act(cx, move |screen: &mut Self, _, cx| {
                let paths = paths.clone();
                screen.studio.update(cx, |studio, cx| studio.discard(paths, cx));
            });
            let button = Button::new(id, words.delete())
                .icon(Icon::Trash)
                .tone(Tone::Secondary)
                .size(ButtonSize::Small)
                .disabled(count == 0)
                .on_click(delete);
            (OptionRow::new(name, button), words.files_and_size(count, &gigabytes(*bytes)))
        };
        let (tracks, taken) = heap("tracks", words.tracks_of_exported(), &space.tracks);
        let (old, old_size) = heap("old-videos", words.old_videos(), &space.old);
        let folder = studio.picture_folder().to_owned();
        let show = act(cx, move |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| studio.show(&folder, cx));
        });
        let show = Button::new("show-files", words.show_files())
            .icon(Icon::Folder)
            .tone(Tone::Secondary)
            .size(ButtonSize::Small)
            .on_click(show);
        #[allow(clippy::cast_precision_loss, reason = "a bar needs no more than its rough length")]
        let part = space.used as f32 / space.free.map_or(space.used, |free| free + space.used).max(1) as f32;
        let tone = if part > 0.9 { ProgressTone::Warning } else { ProgressTone::Success };
        let room = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(look.density.row_gap)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text(&look.text.heading_16).child(words.used_by_recordings(&gigabytes(space.used))))
                    .child(hint(words.still_free(free), cx)),
            )
            .child(Progress(part, tone))
            .into_any_element();
        let days = [(0, words.never().to_owned()), (30, words.after_days(30)), (90, words.after_days(90))];
        let goes = [
            tracks.icon(Icon::Cut).detail(format!("{taken}. {}", words.tracks_hint())),
            old.icon(Icon::Record).detail(old_size),
            OptionRow::new(words.pictures(), show).icon(Icon::Camera).detail(gigabytes(space.pictures)),
        ];
        let alone = [
            Self::flag("tracks-go", words.tracks_go(), s.tracks_go, |s, v| s.tracks_go = v, cx)
                .icon(Icon::Timer)
                .detail(words.tracks_go_hint()),
            Self::choice("keep", words.throw_away(), &days, s.keep_days, |s, v| s.keep_days = v, cx)
                .icon(Icon::Trash)
                .detail(words.throw_away_hint()),
        ];
        [room, Self::group(None, goes, cx), Self::group(Some(words.by_itself()), alone, cx)]
    }
}

/// A large size as a person reads it.
pub fn gigabytes(bytes: u64) -> String {
    let tenths = |unit: u64| (bytes * 10 / unit / 10, bytes * 10 / unit % 10);
    if bytes >= 1_000_000_000 {
        let (whole, tenth) = tenths(1_000_000_000);
        format!("{whole}.{tenth} GB")
    } else {
        format!("{} MB", bytes.div_ceil(1_000_000))
    }
}

/// The name of a theme as its makers write it.
fn theme_name(name: &str) -> String {
    match name {
        "github" => return "GitHub".to_owned(),
        "rose-pine" => return "Rosé Pine".to_owned(),
        _ => {}
    }
    let word = |word: &str| {
        let mut letters = word.chars();
        letters.next().map_or_default(|first| first.to_uppercase().chain(letters).collect::<String>())
    };
    name.split('-').map(word).collect::<Vec<_>>().join(" ")
}

impl Render for PreferencesScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let names = [
            words.general(),
            words.look_of_the_app(),
            words.recording(),
            words.camera_and_keys(),
            words.ring(),
            words.hotkeys(),
            words.files(),
        ];
        let page = PAGES.iter().position(|page| *page == self.page).unwrap_or_default();
        let content = match self.page {
            Page::General => self.general(words, cx),
            Page::Look => self.look(words, cx),
            Page::Recording => self.recording(words, cx),
            Page::Camera => self.camera_and_keys(words, cx),
            Page::Ring => self.ring_page(words, window, cx),
            Page::Hotkeys => self.hotkeys(words, cx),
            Page::Files => self.files(words, cx),
        };
        let pages = Tabs::new(
            "pages",
            names,
            page,
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| screen.show(PAGES[*chosen], cx)),
        );
        place()
            .id("preferences")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|screen, event: &KeyDownEvent, window, cx| screen.key(event, window, cx)))
            .on_modifiers_changed(cx.listener(|screen, event: &ModifiersChangedEvent, _, cx| screen.holds(event, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(d.section_gap)
                    .px(d.card_padding)
                    .pt(d.card_padding)
                    .child(div().text(&look.text.heading_20).child(words.settings()))
                    .child(pages),
            )
            .child(
                div()
                    .id("page")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(d.region_gap)
                    .p(d.card_padding)
                    .children(content),
            )
    }
}
