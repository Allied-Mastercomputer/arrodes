//! The main window: every thing the app does has its place at the left, and what is chosen fills the rest.

use std::path::{Path, PathBuf};

use allied_gpui::{
    Button, ButtonSize, ChoiceTile, EmptyState, Icon, Kbd, Look, MediaTile, Note, NoteTone, OptionList, OptionRow,
    Radio, Segmented, Styling, Switch, Tone, WindowBar, WindowFrame, WindowNav, WindowPlace,
};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::export::RATES;
use arrodes_core::library::{kind_of_file, Entry, Kind};
use arrodes_core::settings::{hotkey_text, Deed, Settings, Source};
use gpui_kit::{
    div, AnyElement, App, AppContext, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, PathPromptOptions, Render, StatefulInteractiveElement, Styled, Window,
};

use super::library::{about, LibraryEvent, LibraryScreen};
use super::moments::MomentsScreen;
use super::preferences::{Page, PreferencesEvent, PreferencesScreen};
use super::support::{act, change, cover, hint, keep_out, title_bar, Titled};
use super::thumbs::Thumbs;
use crate::studio::{Purpose, Studio, StudioEvent};
use crate::words::Words;

/// The delays offered before a picture, in seconds.
const DELAYS: [u64; 3] = [0, 3, 5];
/// The count before a recording, in seconds.
const COUNT: u64 = 3;
/// How many files that were made last stand under the ways to open one, and how many side by side.
const RECENT: usize = 6;
const COLUMNS: u16 = 3;

/// A setting that is on or off.
type Field = fn(&mut Settings) -> &mut bool;

pub enum HomeEvent {
    /// Choose a screen, an app or a tab to record.
    Choose(Source),
    /// Set the camera up.
    Camera,
    /// Show how the ring is used.
    Lesson,
    /// The sheet with all keys.
    Shortcuts,
    /// The window goes first: it would stand in the way of what is captured.
    Begin(Purpose),
    /// The window is closed, and the app goes on in the tray. A window that closed itself could not tell it any more.
    Closed,
    /// The window for the steps, which records the first one at once.
    Steps,
    /// The steps that were recorded before.
    ShowSteps,
    /// The marks for a picture, the strip for a video, the folder for steps.
    Open(Kind, PathBuf),
    /// Several pictures on one sheet.
    Together(Vec<PathBuf>),
    /// A picture that was copied somewhere.
    Pasted(Box<Bitmap>),
    NewSheet,
    EditVideo(PathBuf),
}

/// What is shown beside the places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Video,
    Picture,
    Steps,
    Moments,
    EditPicture,
    EditVideo,
    Library,
    /// A sheet of its own, so what is shown here stays.
    Shortcuts,
    Settings,
}

const PLACES: [Place; 9] = [
    Place::Video,
    Place::Picture,
    Place::Steps,
    Place::Moments,
    Place::EditPicture,
    Place::EditVideo,
    Place::Library,
    Place::Shortcuts,
    Place::Settings,
];

impl Place {
    fn icon(self) -> Icon {
        match self {
            Self::Video => Icon::Record,
            Self::Picture => Icon::Camera,
            Self::Steps => Icon::Steps,
            Self::Moments => Icon::History,
            Self::EditPicture => Icon::Pen,
            Self::EditVideo => Icon::Cut,
            Self::Library => Icon::Images,
            Self::Shortcuts => Icon::Keys,
            Self::Settings => Icon::Gear,
        }
    }

    fn name(self, words: Words) -> &'static str {
        match self {
            Self::Video => words.record_video(),
            Self::Picture => words.take_picture(),
            Self::Steps => words.record_steps(),
            Self::Moments => words.last_moments(),
            Self::EditPicture => words.edit_a_picture(),
            Self::EditVideo => words.edit_a_video(),
            Self::Library => words.library(),
            Self::Shortcuts => words.hotkeys(),
            Self::Settings => words.settings(),
        }
    }
}

pub struct HomeScreen {
    studio: Entity<Studio>,
    thumbs: Entity<Thumbs>,
    place: Place,
    library: Entity<LibraryScreen>,
    preferences: Entity<PreferencesScreen>,
    moments: Entity<MomentsScreen>,
    /// How many windows of other programs are open. Counted when the person comes to this window, not at every drawing.
    apps: usize,
    /// The name of the camera that is used; `None` when there is none.
    camera: Option<String>,
    /// The name of the microphone that was chosen; `None` for the one of the system.
    microphone: Option<String>,
    focus: FocusHandle,
}

impl EventEmitter<HomeEvent> for HomeScreen {}

impl HomeScreen {
    pub fn new(
        studio: Entity<Studio>,
        thumbs: Entity<Thumbs>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        // it may still be on its way out when the picture is taken
        keep_out(window, studio.read(cx).system());
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        cx.observe(&thumbs, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::LibraryChanged) {
                screen.read_recent(cx);
            }
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(window, |screen, window, cx| {
            if window.is_window_active() {
                screen.look_around(cx);
            } else {
                // the hotkeys rest while a new one is typed, and are wanted again in other programs
                screen.preferences.update(cx, PreferencesScreen::leave);
            }
        })
        .detach();
        let library = cx.new(|cx| LibraryScreen::new(studio.clone(), thumbs.clone(), window, cx));
        cx.subscribe(&library, |screen: &mut Self, _, event: &LibraryEvent, cx| match event {
            LibraryEvent::Make(kind) => screen.go(
                match kind {
                    Kind::Picture => Place::Picture,
                    Kind::Steps => Place::Steps,
                    Kind::Video | Kind::Project => Place::Video,
                },
                cx,
            ),
            LibraryEvent::Together(paths) => cx.emit(HomeEvent::Together(paths.clone())),
            LibraryEvent::Open(kind, path) => cx.emit(HomeEvent::Open(*kind, path.clone())),
            LibraryEvent::Edit(kind, path) => cx.emit(match kind {
                Kind::Video | Kind::Project => HomeEvent::EditVideo(path.clone()),
                Kind::Picture | Kind::Steps => HomeEvent::Open(*kind, path.clone()),
            }),
        })
        .detach();
        let preferences = cx.new(|cx| PreferencesScreen::new(studio.clone(), Page::General, cx));
        cx.subscribe(&preferences, |_, _, event: &PreferencesEvent, cx| {
            cx.emit(match event {
                PreferencesEvent::Camera => HomeEvent::Camera,
                PreferencesEvent::Lesson => HomeEvent::Lesson,
            });
        })
        .detach();
        let moments = cx.new(|cx| MomentsScreen::new(studio.clone(), cx));
        let focus = cx.focus_handle();
        let mut screen = Self {
            studio,
            thumbs,
            place,
            library,
            preferences,
            moments,
            apps: 0,
            camera: None,
            microphone: None,
            focus,
        };
        screen.look_around(cx);
        screen.read_recent(cx);
        screen.studio.update(cx, Studio::check_microphone);
        screen.take_keys(window, cx);
        screen
    }

    #[must_use]
    pub fn stands_at(&self) -> Place {
        self.place
    }

    #[cfg(test)]
    pub fn chosen_names(&self, cx: &App) -> Vec<String> {
        self.library.read(cx).chosen_names(cx)
    }

    /// Shows another place, as from the tray.
    pub fn go(&mut self, place: Place, cx: &mut Context<'_, Self>) {
        if self.place == Place::Settings && place != Place::Settings {
            // keys that are awaited there would swallow those of the rest
            self.preferences.update(cx, PreferencesScreen::leave);
        }
        self.place = place;
        cx.notify();
    }

    pub fn settings(&mut self, page: Page, cx: &mut Context<'_, Self>) {
        self.preferences.update(cx, |screen, cx| screen.show(page, cx));
        self.go(Place::Settings, cx);
    }

    /// The keys go to what is shown.
    fn take_keys(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focus = match self.place {
            Place::Library => self.library.read(cx).focus_handle(),
            Place::Settings => self.preferences.read(cx).focus_handle(),
            _ => self.focus.clone(),
        };
        window.focus(&focus, cx);
    }

    fn look_around(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        self.apps = studio.system().screen.programs().len();
        let (cameras, chosen) = (studio.system().cameras.clone(), studio.settings().camera.clone());
        let (microphone, own) = (studio.system().microphone.clone(), studio.settings().microphone_id.clone());
        // asking for the cameras may take a moment
        let job = cx.background_executor().spawn(async move { (cameras.all(), microphone.all()) });
        cx.spawn(async move |screen, cx| {
            let (cameras, microphones) = job.await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                screen.microphone = microphones.into_iter().find(|(id, _)| *id == own).map(|(_, name)| name);
                let used = cameras.iter().find(|camera| camera.id == chosen).or(cameras.first());
                screen.camera = used.map(|camera| camera.name.clone());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// What was made last of a kind.
    fn recent(&self, wanted: fn(Kind) -> bool, cx: &App) -> Vec<Entry> {
        let entries = self.studio.read(cx).entries().iter();
        entries.filter(|entry| wanted(entry.kind)).take(RECENT).cloned().collect()
    }

    fn read_recent(&self, cx: &mut Context<'_, Self>) {
        let mut recent = self.recent(is_picture, cx);
        recent.extend(self.recent(is_video, cx));
        self.thumbs.update(cx, |thumbs, cx| thumbs.read(recent, cx));
    }

    fn set(&self, f: impl FnOnce(&mut Settings), cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| studio.change_settings(f, cx));
    }

    // ---- the parts of the places ----

    /// A place with its name, what is in it, and the bar under it.
    fn place(
        name: &'static str,
        content: impl IntoIterator<Item = AnyElement>,
        foot: Option<WindowBar>,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let look = Look::of(cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id("home")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(look.density.section_gap)
                    .p(look.density.card_padding)
                    .child(div().text(&look.text.heading_20).child(name))
                    .children(content),
            )
            // outside of what is scrolled: the one button that matters is always seen
            .children(foot)
            .into_any_element()
    }

    fn section(name: &'static str, content: impl IntoElement, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(look.density.row_gap)
            .child(div().text(&look.text.label_13_strong).child(name))
            .child(content)
            .into_any_element()
    }

    /// The hotkey that does the same from any app.
    fn keys(&self, deed: Deed, cx: &Context<'_, Self>) -> AnyElement {
        let text = hotkey_text(self.studio.read(cx).settings().hotkeys.get(deed));
        let keys: Vec<Kbd> =
            text.split(" + ").filter(|key| !key.is_empty()).map(|key| Kbd(key.to_owned().into())).collect();
        div().flex().gap(Look::of(cx).density.inset_tight).children(keys).into_any_element()
    }

    /// The kinds of things that can be captured. Which one is asked by the button that starts, when everything else is set.
    fn sources(&self, video: bool, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let studio = self.studio.read(cx);
        let monitors = studio.system().screen.monitors();
        let screens = match monitors.as_slice() {
            [only] => words.size(only.area.width, only.area.height),
            many => words.connected(many.len()),
        };
        let chosen = self.source(cx);
        let can = studio.system().capabilities;
        let mut tiles = vec![(Source::Monitor, Icon::Screen, words.monitor(), screens)];
        // what the system cannot do is not offered
        if can.window_capture.is_ready() {
            tiles.push((Source::Window, Icon::Window, words.app(), words.open_apps(self.apps)));
        }
        if video && can.tab_capture.is_ready() {
            tiles.push((Source::Tab, Icon::PanelTop, words.tab(), words.in_a_browser().to_owned()));
        }
        tiles.push((Source::Region, Icon::Region, words.region(), words.drag_a_box().to_owned()));
        let tiles = tiles.into_iter().map(|(source, icon, label, detail)| {
            let choose = act(cx, move |screen: &mut Self, _, cx| {
                let purpose = if video { Purpose::Video } else { Purpose::Picture };
                screen.studio.update(cx, |studio, cx| studio.set_source(purpose, source, cx));
            });
            ChoiceTile::new(label, icon, label, detail, choose).selected(source == chosen)
        });
        div().flex().gap(Look::of(cx).density.row_gap).children(tiles).into_any_element()
    }

    fn source(&self, cx: &App) -> Source {
        let purpose = if self.place == Place::Picture { Purpose::Picture } else { Purpose::Video };
        self.studio.read(cx).source_of(purpose)
    }

    fn switch(id: &'static str, on: bool, field: Field, cx: &Context<'_, Self>) -> Switch {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.set(|settings| *field(settings) = on, cx);
        });
        Switch::new(id, on, flip)
    }

    /// What goes into a video beside the picture.
    fn record_with(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let s = studio.settings();
        let switch = Self::switch("mic", s.microphone, |s| &mut s.microphone, cx);
        let microphone = OptionRow::new(words.microphone(), switch).icon(Icon::Microphone);
        let microphone = if studio.is_mute() {
            microphone.warning(words.no_microphone())
        } else {
            microphone.detail(self.microphone.clone().unwrap_or_else(|| words.default_microphone().to_owned()))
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
        let name = self.camera.clone().unwrap_or_else(|| words.no_camera().to_owned());
        let rates = Segmented::new(
            "fps",
            RATES.map(|rate| rate.to_string()),
            RATES.iter().position(|rate| *rate == s.fps),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                let fps = RATES[*chosen];
                screen.set(|settings| settings.fps = fps, cx);
            }),
        );
        let rows = [
            OptionRow::new(words.webcam(), camera).icon(Icon::VideoCamera).detail(name),
            microphone,
            OptionRow::new(words.system_sound(), Self::switch("sound", s.system_sound, |s| &mut s.system_sound, cx))
                .icon(Icon::Sound)
                .detail(words.default_speaker()),
            OptionRow::new(words.frame_rate(), rates).icon(Icon::FastForward).detail(words.per_second()),
        ];
        Self::section(words.record_with(), OptionList::new(rows), cx)
    }

    /// What is seen in a video beside what was on the screen.
    fn show_in_it(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let studio = self.studio.read(cx);
        let s = studio.settings();
        let mut rows = vec![OptionRow::new(words.pressed_keys(), Self::switch("keys", s.keys, |s| &mut s.keys, cx))
            .icon(Icon::Keys)
            .detail(words.as_they_are_typed())];
        if studio.can_click() {
            rows.push(
                OptionRow::new(words.clicks_short(), Self::switch("clicks", s.clicks, |s| &mut s.clicks, cx))
                    .icon(Icon::Click)
                    .detail(words.a_ring_at_each()),
            );
        }
        if studio.can_point() {
            rows.push(
                OptionRow::new(words.pointer_short(), Self::switch("pointer", s.pointer, |s| &mut s.pointer, cx))
                    .icon(Icon::Pointer)
                    .detail(if s.halo { words.with_a_ring() } else { words.as_it_is() }),
            );
        }
        let count = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            let delay = if *on { COUNT } else { 0 };
            screen.set(|settings| settings.delay = delay, cx);
        });
        let count = OptionRow::new(words.count_down(), Switch::new("count", s.delay > 0, count));
        rows.push(count.icon(Icon::Timer).detail(words.before_it_starts()));
        Self::section(words.show_in_the_video(), OptionList::new(rows), cx)
    }

    /// A video at once, or its parts to be edited first. A browser gives one finished video, so there are no parts of a tab.
    fn what_you_get(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let tab = self.source(cx) == Source::Tab;
        let now = self.studio.read(cx).settings().edit_first && !tab;
        let choose = |edit: bool| {
            act(cx, move |screen: &mut Self, _, cx| {
                screen.set(|settings| settings.edit_first = edit, cx);
            })
        };
        // all of the line can be pressed, and not only the small mark at its end
        let way = |edit: bool, id: &'static str, name: &'static str| {
            OptionRow::new(name, Radio::new(id, edit == now, choose(edit)).disabled(edit && tab)).on_press(choose(edit))
        };
        let later = if tab { words.not_with_a_tab() } else { words.edit_first_hint() };
        let rows = [
            way(false, "quick", words.quick_video()).icon(Icon::Send).detail(words.quick_video_hint()),
            way(true, "edit-first", words.edit_first()).icon(Icon::Cut).detail(later).disabled(tab),
        ];
        Self::section(words.what_you_get(), OptionList::new(rows), cx)
    }

    /// What does not work, told where the person is about to use it.
    fn troubles(&self, deed: Deed, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let studio = self.studio.read(cx);
        let mut notes = Vec::new();
        if studio.refused_hotkeys().contains(&deed) {
            let keys = hotkey_text(studio.settings().hotkeys.get(deed));
            let change = act(cx, |screen: &mut Self, window, cx| {
                screen.settings(Page::Hotkeys, cx);
                screen.take_keys(window, cx);
            });
            let other = Button::new("other-keys", words.other_keys()).size(ButtonSize::Small).tone(Tone::Secondary);
            let note = Note::new(words.keys_are_taken(&keys)).tone(NoteTone::Warning);
            notes.push(note.action(other.on_click(change)));
        }
        if studio.is_unsaved() {
            notes.push(Note::new(words.last_not_saved()).tone(NoteTone::Warning));
        }
        notes.into_iter().map(IntoElement::into_any_element).collect()
    }

    // ---- the places ----

    fn video(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        let columns = div()
            .flex()
            .items_start()
            .gap(look.density.section_gap)
            .child(self.record_with(words, cx))
            .child(self.show_in_it(words, cx));
        let mut content = self.troubles(Deed::Video, words, cx);
        content.push(self.sources(true, words, cx));
        content.push(columns.into_any_element());
        content.push(self.what_you_get(words, cx));
        let monitors = self.studio.read(cx).system().screen.monitors();
        let next = match (self.source(cx), monitors.as_slice()) {
            (Source::Monitor, [only]) => words.size(only.area.width, only.area.height),
            (Source::Monitor, _) => words.choose_the_screen_next().to_owned(),
            (Source::Window, _) => words.choose_the_app_next().to_owned(),
            (Source::Tab, _) => words.choose_the_tab_next().to_owned(),
            (Source::Region, _) => words.drag_a_box_next().to_owned(),
        };
        let start = act(cx, |screen: &mut Self, _, cx| {
            let source = screen.source(cx);
            let several = screen.studio.read(cx).system().screen.monitors().len() > 1;
            let listed = matches!(source, Source::Window | Source::Tab) || source == Source::Monitor && several;
            cx.emit(if listed { HomeEvent::Choose(source) } else { HomeEvent::Begin(Purpose::Video) });
        });
        let start = Button::new("begin", words.start_recording()).icon(Icon::Record).tone(Tone::Danger).on_click(start);
        let next = words.next_at_a_rate(&next, self.studio.read(cx).settings().fps);
        let foot = WindowBar::bottom().child(hint(next, cx)).end(self.keys(Deed::Video, cx)).end(start);
        Self::place(words.record_video(), content, Some(foot), cx)
    }

    fn picture(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let studio = self.studio.read(cx);
        let s = studio.settings();
        let delays = Segmented::new(
            "delay",
            DELAYS.map(|delay| if delay == 0 { words.none().to_owned() } else { words.seconds(delay) }),
            DELAYS.iter().position(|delay| *delay == s.delay).unwrap_or_default(),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                let delay = DELAYS[*chosen];
                screen.set(|settings| settings.delay = delay, cx);
            }),
        );
        let detail = if s.picture_pointer { words.in_the_picture() } else { words.not_in_the_picture() };
        let pointer = Self::switch("pointer", s.picture_pointer, |s| &mut s.picture_pointer, cx);
        let pointer = OptionRow::new(words.pointer(), pointer);
        let rows = studio.can_point().then(|| pointer.icon(Icon::Pointer).detail(detail));
        let rows = rows.into_iter().chain([OptionRow::new(words.delay(), delays).icon(Icon::Timer)]);
        let mut content = self.troubles(Deed::Picture, words, cx);
        content.push(self.sources(false, words, cx));
        content.push(Self::section(words.on_the_picture(), OptionList::new(rows), cx));
        let take = act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Begin(Purpose::Picture)));
        let take = Button::new("begin", words.take_the_picture()).icon(Icon::Camera).tone(Tone::Accent).on_click(take);
        let foot =
            WindowBar::bottom().child(hint(words.draw_right_there(), cx)).end(self.keys(Deed::Picture, cx)).end(take);
        Self::place(words.take_picture(), content, Some(foot), cx)
    }

    /// Words in the middle, and what can be done about them.
    fn offer(title: &'static str, hint: &'static str, buttons: impl IntoIterator<Item = Button>) -> AnyElement {
        let state = buttons.into_iter().fold(EmptyState::new(title, hint), EmptyState::action);
        div().flex_none().child(state).into_any_element()
    }

    fn steps(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let start = act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::Steps));
        let start =
            Button::new("begin", words.start_with_the_first()).icon(Icon::Record).tone(Tone::Accent).on_click(start);
        // those of the last time are still there until they are cleared
        let count = self.studio.read(cx).steps().all().len();
        let there = (count > 0).then(|| {
            let show = act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::ShowSteps));
            Button::new("show", words.show_the_steps(count)).icon(Icon::Steps).tone(Tone::Secondary).on_click(show)
        });
        let buttons = std::iter::once(start).chain(there);
        let offer = Self::offer(words.every_click_a_step(), words.a_picture_and_a_line(), buttons);
        Self::place(words.record_steps(), [offer], None, cx)
    }

    fn lately(&self, wanted: fn(Kind) -> bool, words: Words, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let recent = self.recent(wanted, cx);
        if recent.is_empty() {
            return None;
        }
        let tiles = recent.into_iter().map(|entry| {
            let thumb = self.thumbs.read(cx).get(&entry);
            let picture = thumb.and_then(|thumb| thumb.image.clone());
            let (kind, path) = (entry.kind, entry.path.clone());
            let open = act(cx, move |_: &mut Self, _, cx| {
                cx.emit(if is_video(kind) {
                    HomeEvent::EditVideo(path.clone())
                } else {
                    HomeEvent::Open(kind, path.clone())
                });
            });
            let id = gpui_kit::SharedString::from(format!("recent-{}", entry.path.display()));
            let tile = MediaTile::new(id, cover(picture, cx), entry.name.clone(), open);
            let tile = tile.detail(about(&entry, thumb, false, words));
            match thumb {
                Some(thumb) => tile.tag(thumb.tag.clone()),
                None => tile,
            }
        });
        let tiles = div().grid().grid_cols(COLUMNS).gap(Look::of(cx).density.section_gap).children(tiles);
        Some(Self::section(words.lately(), tiles, cx))
    }

    fn edit_picture(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let open = act(cx, |_: &mut Self, _, cx| Self::choose_files(cx));
        let sheet = act(cx, |_: &mut Self, _, cx| cx.emit(HomeEvent::NewSheet));
        let take = act(cx, |screen: &mut Self, _, cx| screen.go(Place::Picture, cx));
        let buttons = [
            Button::new("open", words.open_a_picture()).icon(Icon::Folder).tone(Tone::Accent).on_click(open),
            Button::new("sheet", words.new_sheet()).icon(Icon::Plus).tone(Tone::Secondary).on_click(sheet),
            Button::new("take", words.take_picture()).icon(Icon::Camera).tone(Tone::Secondary).on_click(take),
        ];
        let offer = Self::offer(words.drop_a_picture(), words.or_paste_one(), buttons);
        let content = std::iter::once(offer).chain(self.lately(is_picture, words, cx));
        Self::place(words.edit_a_picture(), content, None, cx)
    }

    fn edit_video(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let open = act(cx, |_: &mut Self, _, cx| Self::choose_files(cx));
        let record = act(cx, |screen: &mut Self, _, cx| screen.go(Place::Video, cx));
        let buttons = [
            Button::new("open", words.open_the_video()).icon(Icon::Folder).tone(Tone::Accent).on_click(open),
            Button::new("record", words.record_one()).icon(Icon::Record).tone(Tone::Secondary).on_click(record),
        ];
        let offer = Self::offer(words.drop_a_video(), words.yours_or_any_other(), buttons);
        let content = std::iter::once(offer).chain(self.lately(is_video, words, cx));
        Self::place(words.edit_a_video(), content, None, cx)
    }

    // ---- files from outside ----

    fn choose_files(cx: &mut Context<'_, Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |screen, cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                let _ = screen.update(cx, |_: &mut Self, cx| Self::take_files(&paths, cx));
            }
        })
        .detach();
    }

    /// A video goes to its editor, pictures to theirs: several of them come on one sheet. What is neither is tried as a picture, so
    /// that the person is told why it cannot be read.
    fn take_files(paths: &[PathBuf], cx: &mut Context<'_, Self>) {
        let video = |path: &&PathBuf| kind_of_file(path.as_path() as &Path) == Some(Kind::Video);
        if let Some(video) = paths.iter().find(video) {
            cx.emit(HomeEvent::EditVideo(video.clone()));
            return;
        }
        match paths {
            [] => {}
            [one] => cx.emit(HomeEvent::Open(Kind::Picture, one.clone())),
            several => cx.emit(HomeEvent::Together(several.to_vec())),
        }
    }

    fn paste(&self, cx: &mut Context<'_, Self>) {
        let clipboard = self.studio.read(cx).system().clipboard.clone();
        let job = cx.background_executor().spawn(async move { clipboard.picture() });
        cx.spawn(async move |screen, cx| {
            if let Ok(Some(picture)) = job.await {
                let _ = screen.update(cx, |_: &mut Self, cx| cx.emit(HomeEvent::Pasted(Box::new(picture))));
            }
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let edits = matches!(self.place, Place::EditPicture | Place::EditVideo);
        match key {
            "v" if held.secondary(cx) && self.place == Place::EditPicture => self.paste(cx),
            "o" if held.secondary(cx) && edits => Self::choose_files(cx),
            _ => {}
        }
    }
}

fn is_picture(kind: Kind) -> bool {
    kind == Kind::Picture
}

fn is_video(kind: Kind) -> bool {
    matches!(kind, Kind::Video | Kind::Project)
}

impl Titled for HomeScreen {
    fn title(&self, _: &App) -> String {
        "Arrodes".to_owned()
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(HomeEvent::Closed);
    }
}

impl Render for HomeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let words = self.studio.read(cx).words();
        let title = title_bar(self, window, cx);
        let content = match self.place {
            Place::Video => self.video(words, cx),
            Place::Picture => self.picture(words, cx),
            Place::Steps => self.steps(words, cx),
            Place::Moments => self.moments.clone().into_any_element(),
            Place::EditPicture => self.edit_picture(words, cx),
            Place::EditVideo => self.edit_video(words, cx),
            Place::Library => self.library.clone().into_any_element(),
            Place::Shortcuts | Place::Settings => self.preferences.clone().into_any_element(),
        };
        let places = PLACES.map(|place| {
            let item = WindowPlace::new(place.name(words)).icon(place.icon());
            match place {
                Place::Video => item.heading(words.capture()),
                Place::EditPicture => item.heading(words.edit_it()),
                Place::Library => item.heading(words.keep_it()),
                Place::Shortcuts => item.at_end(),
                _ => item,
            }
        });
        let chosen = PLACES.iter().position(|place| *place == self.place).unwrap_or_default();
        let go = change(cx, |screen: &mut Self, chosen: &usize, window, cx| {
            if PLACES[*chosen] == Place::Shortcuts {
                cx.emit(HomeEvent::Shortcuts);
                return;
            }
            screen.go(PLACES[*chosen], cx);
            screen.take_keys(window, cx);
        });
        let sign = div()
            .flex()
            .items_center()
            .gap(look.density.row_gap)
            .p(look.density.inset_tight)
            .child(crate::brand::logo(look.density.region_gap * 2.0, window))
            .child(div().text(&look.text.heading_16).child("Arrodes"));
        let dropped = cx.listener(|_: &mut Self, paths: &ExternalPaths, _, cx| Self::take_files(paths.paths(), cx));
        WindowFrame::new().children(title).child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::key))
                .on_drop(dropped)
                .child(WindowNav::new(places, chosen, go).start(sign))
                .child(div().flex().flex_1().min_w_0().min_h_0().child(content)),
        )
    }
}
