//! The one window in which pictures and videos are edited: a tab for each open file, and the way to a new one always in sight.

use std::path::PathBuf;
use std::sync::Arc;

use allied_gpui::{
    Button, ButtonSize, FileTab, FileTabMenu, FileTabTone, FileTabs, Icon, Look, Menu, MenuItem, MenuSeparator,
    MenuTitle, Note, NoteTone, OptionList, OptionRow, Question, Tone, WindowFrame,
};
use arrodes_common::easel::render;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::work::Work;
use arrodes_core::settings::Source;
use gpui_kit::{
    deferred, div, AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, PathPromptOptions, Pixels, Render, RenderImage,
    StatefulInteractiveElement, Styled, Subscription, Window,
};

use super::draw::{DrawEvent, DrawScreen, Place};
use super::editor::{EditorEvent, EditorScreen};
use super::support::{act, title_bar, Titled};
use crate::studio::{Export, Purpose, Studio, StudioEvent};
use crate::words::Words;

/// A file that is to be opened in a tab of its own.
pub enum NewFile {
    Picture {
        /// By which the desk knows it.
        number: u64,
        work: Box<Work>,
        file: Option<PathBuf>,
        /// The panel for several pictures is open.
        join: bool,
        /// It was just taken, and is in no file yet.
        unsaved: bool,
    },
    /// The folder of a recording that is edited.
    Video(PathBuf),
}

/// What the person wants that is not done in this window.
pub enum FilesEvent {
    /// Something is taken or recorded, and opened here. Without a source it is the one that was used last.
    Begin(Purpose, Option<Source>),
    /// What happens to the picture with this number.
    Draw(u64, Box<DrawEvent>),
    NewSheet,
    Pasted(Box<Bitmap>),
    /// A picture is put on a sheet of its own, to stand beside others.
    Together(Box<Bitmap>),
    Open(PathBuf),
    Watch(PathBuf),
    /// Nothing is open any more, or nobody wants it.
    Closed,
}

#[derive(Clone)]
enum View {
    Picture(u64, Entity<DrawScreen>),
    Video(Entity<EditorScreen>),
}

struct Opened {
    view: View,
    _follow: [Subscription; 2],
}

/// What hangs below the row of tabs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Unfolded {
    New,
    All,
    Tab { index: usize, across: Pixels },
}

pub struct FilesScreen {
    studio: Entity<Studio>,
    files: Vec<Opened>,
    /// The files of the tabs that were closed, the last one at the end.
    closed: Vec<PathBuf>,
    chosen: usize,
    open: Option<Unfolded>,
    /// The person is asked what becomes of the pictures that are not saved.
    asks: bool,
    /// Another tab was chosen, and the keys go to it.
    turned: bool,
    /// Pictures of tabs that are not seen any more; the window has to forget them.
    gone: Vec<Arc<RenderImage>>,
    /// Has the keys while the person is asked about all files.
    focus: FocusHandle,
}

impl EventEmitter<FilesEvent> for FilesScreen {}

impl View {
    /// Another tab is seen, or this one is closed for good. Gives what the window has to forget.
    fn rest(&self, closed: bool, cx: &mut App) -> Vec<Arc<RenderImage>> {
        match self {
            Self::Picture(_, screen) => screen.update(cx, |screen, _| screen.rest()),
            Self::Video(screen) => screen.update(cx, |screen, cx| {
                screen.rest(cx);
                if closed {
                    screen.let_pictures_go()
                } else {
                    Vec::new()
                }
            }),
        }
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Picture(_, screen) => screen.read(cx).focus_handle(),
            Self::Video(screen) => screen.read(cx).focus_handle(),
        }
    }

    /// The file it can be opened from again; none for a drawing that was never saved.
    fn path(&self, cx: &App) -> Option<PathBuf> {
        match self {
            Self::Picture(_, screen) => screen.read(cx).file().cloned(),
            Self::Video(screen) => Some(screen.read(cx).folder().to_owned()),
        }
    }

    fn is_changed(&self, cx: &App) -> bool {
        matches!(self, Self::Picture(_, screen) if screen.read(cx).is_changed())
    }

    fn name(&self, words: Words, cx: &App) -> String {
        match self {
            Self::Picture(_, screen) => screen.read(cx).name(words),
            Self::Video(screen) => screen.read(cx).name(),
        }
    }

    fn icon(&self) -> Icon {
        match self {
            Self::Picture(..) => Icon::Image,
            Self::Video(_) => Icon::VideoCamera,
        }
    }

    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Picture(one, _), Self::Picture(other, _)) => one == other,
            (Self::Video(one), Self::Video(other)) => one == other,
            _ => false,
        }
    }
}

impl FilesScreen {
    pub fn new(studio: Entity<Studio>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        // a field that goes takes the keys with it, and no shortcut would work after that
        cx.on_focus_lost(window, |files: &mut Self, window, cx| {
            let focus = match files.files.get(files.chosen) {
                Some(opened) if !files.asks => opened.view.focus(cx),
                _ => files.focus.clone(),
            };
            window.focus(&focus, cx);
        })
        .detach();
        cx.subscribe(&studio, |_, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::ExportChanged | StudioEvent::SettingsChanged) {
                cx.notify();
            }
        })
        .detach();
        Self {
            studio,
            files: Vec::new(),
            closed: Vec::new(),
            chosen: 0,
            open: None,
            asks: false,
            turned: false,
            gone: Vec::new(),
            focus: cx.focus_handle(),
        }
    }

    /// Opens a file in a new tab, or turns to the tab it has already.
    pub fn add(&mut self, new: NewFile, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(there) = self.files.iter().position(|opened| Self::shows(&opened.view, &new, cx)) {
            self.turn_to(there, cx);
            return;
        }
        let studio = self.studio.clone();
        let opened = match new {
            NewFile::Picture { number, work, file, join, unsaved } => {
                let screen = cx.new(|cx| {
                    let mut screen = DrawScreen::new(studio, *work, Place::Window, join, window, cx);
                    if let Some(file) = file {
                        screen.of_file(file);
                    }
                    if unsaved {
                        screen.is_in_no_file();
                    }
                    screen
                });
                let follow = cx.subscribe(&screen, move |files, screen, event: &DrawEvent, cx| match event {
                    DrawEvent::Close => files.drop_file(&View::Picture(number, screen), cx),
                    DrawEvent::Open(Some(path)) => cx.emit(FilesEvent::Open(path.clone())),
                    DrawEvent::Open(None) => Self::ask_for_file(cx),
                    event => cx.emit(FilesEvent::Draw(number, Box::new(event.clone()))),
                });
                Opened {
                    _follow: [follow, cx.observe(&screen, |_, _, cx| cx.notify())],
                    view: View::Picture(number, screen),
                }
            }
            NewFile::Video(folder) => {
                let screen = cx.new(|cx| EditorScreen::new(studio, folder, window, cx));
                let follow = cx.subscribe(&screen, |files, screen, event: &EditorEvent, cx| match event {
                    EditorEvent::Closed => files.drop_file(&View::Video(screen), cx),
                    EditorEvent::Watch(path) => cx.emit(FilesEvent::Watch(path.clone())),
                    EditorEvent::Open(path) => cx.emit(FilesEvent::Open(path.clone())),
                });
                Opened { _follow: [follow, cx.observe(&screen, |_, _, cx| cx.notify())], view: View::Video(screen) }
            }
        };
        // an empty sheet that nobody touched only waited for something
        let blank = matches!(self.files.get(self.chosen), Some(Opened { view: View::Picture(_, screen), .. }) if screen.read(cx).is_blank());
        if blank {
            self.files.remove(self.chosen);
        }
        self.files.push(opened);
        self.tell_names(cx);
        self.turn_to(self.files.len() - 1, cx);
    }

    /// Every drawing knows the name on its tab, under which it is saved when it has no other.
    fn tell_names(&self, cx: &mut Context<'_, Self>) {
        let (names, others) = (self.names(self.studio.read(cx).words(), cx), self.files.len() > 1);
        for (opened, name) in self.files.iter().zip(names) {
            if let View::Picture(_, screen) = &opened.view {
                screen.update(cx, |screen, _| screen.is_called(name, others));
            }
        }
    }

    fn shows(view: &View, new: &NewFile, cx: &App) -> bool {
        match (view, new) {
            (View::Picture(_, screen), NewFile::Picture { file: Some(file), .. }) => {
                screen.read(cx).file() == Some(file)
            }
            (View::Video(screen), NewFile::Video(folder)) => screen.read(cx).folder() == folder,
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn video(&self) -> Option<Entity<EditorScreen>> {
        self.files.iter().find_map(|opened| match &opened.view {
            View::Video(screen) => Some(screen.clone()),
            View::Picture(..) => None,
        })
    }

    /// The picture with this number, while it is open.
    #[must_use]
    pub fn picture(&self, number: u64) -> Option<Entity<DrawScreen>> {
        self.files.iter().find_map(|opened| match &opened.view {
            View::Picture(own, screen) if *own == number => Some(screen.clone()),
            _ => None,
        })
    }

    /// The number of each picture, and none for a video.
    #[cfg(test)]
    pub fn numbers(&self) -> Vec<Option<u64>> {
        self.files.iter().map(|o| if let View::Picture(number, _) = o.view { Some(number) } else { None }).collect()
    }

    /// Turns to a tab as a press does. Whether another one was seen before.
    #[cfg(test)]
    pub fn is_turned_to(&mut self, index: usize, cx: &mut Context<'_, Self>) -> bool {
        let other = self.chosen != index;
        if other {
            self.turn_to(index, cx);
        }
        other
    }

    #[must_use]
    pub fn shows_video(&self, folder: &std::path::Path, cx: &App) -> bool {
        self.files
            .iter()
            .any(|opened| matches!(&opened.view, View::Video(screen) if screen.read(cx).folder() == folder))
    }

    /// Turns to the picture with this number.
    pub fn show_picture(&mut self, number: u64, cx: &mut Context<'_, Self>) {
        if let Some(index) = self.files.iter().position(|o| matches!(o.view, View::Picture(own, _) if own == number)) {
            self.turn_to(index, cx);
        }
    }

    fn turn_to(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        if let Some(opened) = self.files.get(self.chosen).filter(|_| index != self.chosen) {
            self.gone.extend(opened.view.clone().rest(false, cx));
        }
        (self.chosen, self.open, self.turned) = (index.min(self.files.len().saturating_sub(1)), None, true);
        self.wake(cx);
        cx.notify();
    }

    fn drop_file(&mut self, view: &View, cx: &mut Context<'_, Self>) {
        let Some(index) = self.files.iter().position(|opened| opened.view.is(view)) else { return };
        let gone = self.files.remove(index);
        self.closed.extend(gone.view.path(cx));
        self.gone.extend(gone.view.rest(true, cx));
        if index < self.chosen || index == self.chosen && index == self.files.len() {
            self.chosen = self.chosen.saturating_sub(1);
        }
        (self.open, self.turned) = (None, true);
        self.wake(cx);
        if self.files.is_empty() {
            cx.emit(FilesEvent::Closed);
        }
        cx.notify();
    }

    /// The tab that is seen now makes its pictures.
    fn wake(&self, cx: &mut Context<'_, Self>) {
        if let Some(Opened { view: View::Video(screen), .. }) = self.files.get(self.chosen) {
            screen.update(cx, EditorScreen::wake);
        }
    }

    /// A tab was dragged to the place of another one.
    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<'_, Self>) {
        if from < self.files.len() && to < self.files.len() {
            let held = self.files.remove(from);
            self.files.insert(to, held);
            (self.chosen, self.open) = (to, None);
            self.tell_names(cx);
            cx.notify();
        }
    }

    /// The file that was closed last, as browsers do with their tabs. One that is gone by now is passed over.
    fn open_again(&mut self, cx: &mut Context<'_, Self>) {
        while let Some(path) = self.closed.pop() {
            if path.exists() {
                cx.emit(FilesEvent::Open(path));
                return;
            }
        }
    }

    /// Closes one file. A picture that is not saved is seen, and asks first.
    fn shut(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(view) = self.files.get(index).map(|opened| opened.view.clone()) else { return };
        if view.is_changed(cx) {
            self.turn_to(index, cx);
        }
        match view {
            View::Picture(_, screen) => {
                self.tell_names(cx);
                screen.update(cx, DrawScreen::close);
            }
            View::Video(screen) => screen.update(cx, EditorScreen::close),
        }
        self.open = None;
        cx.notify();
    }

    /// Closes those of which nothing is lost, apart from one that is kept.
    fn shut_saved(&mut self, but: Option<usize>, cx: &mut Context<'_, Self>) {
        self.open = None;
        let kept = but.and_then(|but| self.files.get(but)).map(|opened| opened.view.clone());
        let going: Vec<View> = self.files.iter().map(|opened| opened.view.clone()).collect();
        for view in going {
            let making = matches!(&view, View::Video(screen) if self.state(screen, cx).is_some());
            if view.is_changed(cx) || making || kept.as_ref().is_some_and(|kept| kept.is(&view)) {
                continue;
            }
            match view {
                View::Picture(_, screen) => screen.update(cx, DrawScreen::close),
                View::Video(screen) => screen.update(cx, EditorScreen::close),
            }
        }
        cx.notify();
    }

    fn unsaved(&self, cx: &App) -> Vec<Entity<DrawScreen>> {
        let pictures = self.files.iter().filter_map(|opened| match &opened.view {
            View::Picture(_, screen) if screen.read(cx).is_changed() => Some(screen.clone()),
            _ => None,
        });
        pictures.collect()
    }

    /// Everything goes. What was drawn and is in no file is lost; a video keeps itself.
    fn shut_all(&mut self, cx: &mut Context<'_, Self>) {
        self.asks = false;
        for opened in std::mem::take(&mut self.files) {
            if let View::Video(screen) = opened.view {
                screen.update(cx, EditorScreen::close);
            }
        }
        cx.emit(FilesEvent::Closed);
    }

    /// Each picture goes once it is written. One that cannot be written stays, and the window with it.
    fn save_all(&mut self, cx: &mut Context<'_, Self>) {
        self.asks = false;
        self.shut_saved(None, cx);
        for screen in self.unsaved(cx) {
            screen.update(cx, DrawScreen::save_and_close);
        }
    }

    // ---- new ones ----

    fn begin(&mut self, purpose: Purpose, source: Option<Source>, cx: &mut Context<'_, Self>) {
        self.open = None;
        if let Some(Opened { view: View::Video(screen), .. }) = self.files.get(self.chosen) {
            screen.update(cx, EditorScreen::rest);
        }
        cx.emit(FilesEvent::Begin(purpose, source));
        cx.notify();
    }

    /// What New makes: the same kind as the one that is looked at.
    fn usual(&self) -> Purpose {
        match self.files.get(self.chosen).map(|opened| &opened.view) {
            Some(View::Video(_)) => Purpose::Video,
            _ => Purpose::Picture,
        }
    }

    fn paste(&self, cx: &mut Context<'_, Self>) {
        let system = self.studio.read(cx).system().clone();
        let job = cx.background_executor().spawn(async move { system.clipboard.picture() });
        cx.spawn(async move |files, cx| {
            if let Ok(Some(picture)) = job.await {
                let _ = files.update(cx, |_, cx| cx.emit(FilesEvent::Pasted(Box::new(picture))));
            }
        })
        .detach();
    }

    fn ask_for_file(cx: &mut Context<'_, Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |files, cx| {
            let Ok(Ok(Some(paths))) = answer.await else { return };
            let _ = files.update(cx, |_, cx| paths.into_iter().for_each(|path| cx.emit(FilesEvent::Open(path))));
        })
        .detach();
    }

    /// What lies over the files goes first. The file below must not hear of the key.
    fn give_up(&mut self, event: &KeyDownEvent, cx: &mut Context<'_, Self>) {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        // before the picture takes the arrows for its marks
        let parts = matches!(
            self.files.get(self.chosen).map(|opened| &opened.view),
            Some(View::Video(screen)) if screen.read(cx).moves_parts()
        );
        if keys.alt && !keys.control && !keys.shift && !self.asks && !parts && ["left", "right"].contains(&key) {
            let to = if key == "left" { self.chosen.checked_sub(1) } else { Some(self.chosen + 1) };
            if let Some(to) = to {
                self.move_tab(self.chosen, to, cx);
            }
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "escape" && (self.asks || self.open.is_some()) {
            (self.asks, self.open, self.turned) = (false, None, true);
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<'_, Self>) {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        // the answer that loses nothing, unless a button has the keys
        if self.asks && key == "enter" && self.focus.is_focused(window) {
            self.save_all(cx);
            cx.stop_propagation();
            return;
        }
        if !(keys.control || keys.platform) || self.asks {
            return;
        }
        let count = self.files.len().max(1);
        match (key, keys.shift) {
            ("n", true) => cx.emit(FilesEvent::NewSheet),
            ("n", false) => self.begin(self.usual(), None, cx),
            ("v", true) => self.paste(cx),
            ("o", false) => Self::ask_for_file(cx),
            ("w", false) => self.shut(self.chosen, cx),
            ("t", true) => self.open_again(cx),
            ("tab", false) => self.turn_to((self.chosen + 1) % count, cx),
            ("tab", true) => self.turn_to((self.chosen + count - 1) % count, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // ---- what is seen ----

    /// How far the video of a recording is, in a word.
    fn state(&self, screen: &Entity<EditorScreen>, cx: &App) -> Option<(String, FileTabTone)> {
        let studio = self.studio.read(cx);
        let words = studio.words();
        Some(match studio.exporting(screen.read(cx).folder())? {
            Export::Running { part, .. } => (format!("{:.0} %", part * 100.0), FileTabTone::Neutral),
            Export::Done { .. } => (words.done().to_owned(), FileTabTone::Success),
            Export::Failed(_) => (words.not_made_it().to_owned(), FileTabTone::Danger),
        })
    }

    /// The names of all files. Pictures that were taken in the same minute are told apart by a number.
    fn names(&self, words: Words, cx: &App) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for opened in &self.files {
            let name = opened.view.name(words, cx);
            let mut free = name.clone();
            let mut number = 2;
            while names.contains(&free) {
                free = format!("{name} ({number})");
                number += 1;
            }
            names.push(free);
        }
        names
    }

    fn unfold(&mut self, what: Unfolded, cx: &mut Context<'_, Self>) {
        self.open = (self.open != Some(what)).then_some(what);
        cx.notify();
    }

    fn strip(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let tabs = self.files.iter().zip(self.names(words, cx)).map(|(opened, name)| {
            let tab = FileTab::new(name, opened.view.icon()).changed(opened.view.is_changed(cx));
            match &opened.view {
                View::Video(screen) => match self.state(screen, cx) {
                    Some((note, tone)) => tab.note(note, tone),
                    None => tab,
                },
                View::Picture(..) => tab,
            }
        });
        let (to, off, menu, order) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let ghost =
            |id: &'static str, name: &'static str| Button::new(id, name).tone(Tone::Ghost).size(ButtonSize::Small);
        let all = act(cx, |files: &mut Self, _, cx| files.unfold(Unfolded::All, cx));
        let crowd = Button::new("all-files", self.files.len().to_string())
            .opens()
            .tone(Tone::Ghost)
            .size(ButtonSize::Small)
            .on_click(all);
        let usual = self.usual();
        let (icon, name) = if usual == Purpose::Video {
            (Icon::Record, words.new_video())
        } else {
            (Icon::Camera, words.new_picture())
        };
        let new = act(cx, move |files: &mut Self, _, cx| files.begin(usual, None, cx));
        let ways = act(cx, |files: &mut Self, _, cx| files.unfold(Unfolded::New, cx));
        let new = Button::new("new-file", name)
            .icon(icon)
            .tone(Tone::Secondary)
            .size(ButtonSize::Small)
            .keys(["Ctrl", "N"])
            .on_click(new);
        let end = div()
            .flex()
            .items_center()
            .gap(look.density.inline_gap)
            .child(new)
            .child(ghost("other-ways", words.other_ways_to_start()).icon_only(Icon::ChevronDown).on_click(ways));
        FileTabs::new("files", tabs, self.chosen, move |index, _, cx| {
            let _ = to.update(cx, |files, cx| files.turn_to(*index, cx));
        })
        .on_close(move |index, _, cx| {
            let _ = off.update(cx, |files, cx| files.shut(*index, cx));
        })
        .on_order(move |(from, to), _, cx| {
            let _ = order.update(cx, |files, cx| files.move_tab(*from, *to, cx));
        })
        .on_menu(move |pressed: &FileTabMenu, _, cx| {
            let (index, across) = (pressed.index, pressed.at.x);
            let _ = menu.update(cx, |files, cx| {
                files.turn_to(index, cx);
                files.unfold(Unfolded::Tab { index, across }, cx);
            });
        })
        .crowd(crowd)
        .end(end)
    }

    fn ways(&self, words: Words, cx: &Context<'_, Self>) -> Menu {
        let video = self.usual() == Purpose::Video;
        let now = self.studio.read(cx).source_of(Purpose::Picture);
        let take = |id: &'static str, icon, name: &'static str, source| {
            let run = act(cx, move |files: &mut Self, _, cx| files.begin(Purpose::Picture, Some(source), cx));
            let item = MenuItem::new(id, name, run).icon(icon).checked(now == source);
            if now == source && !video {
                item.keys(["Ctrl", "N"])
            } else {
                item
            }
        };
        let record = act(cx, |files: &mut Self, _, cx| files.begin(Purpose::Video, None, cx));
        let record = MenuItem::new("new-record", words.record_a_video(), record).icon(Icon::Record);
        let sheet = act(cx, |files: &mut Self, _, cx| {
            files.open = None;
            cx.emit(FilesEvent::NewSheet);
        });
        let paste = act(cx, |files: &mut Self, _, cx| {
            files.open = None;
            files.paste(cx);
        });
        let open = act(cx, |files: &mut Self, _, cx| {
            files.open = None;
            Self::ask_for_file(cx);
        });
        Menu::new()
            .child(MenuTitle(words.take_picture().into()))
            .child(take("new-region", Icon::Region, words.region(), Source::Region))
            .child(take("new-app", Icon::Window, words.app(), Source::Window))
            .child(take("new-screen", Icon::Screen, words.monitor(), Source::Monitor))
            .child(MenuSeparator)
            .child(if video { record.keys(["Ctrl", "N"]) } else { record })
            .child(MenuSeparator)
            .child(
                MenuItem::new("new-sheet", words.an_empty_sheet(), sheet).icon(Icon::Plus).keys(["Ctrl", "Shift", "N"]),
            )
            .child(
                MenuItem::new("new-paste", words.what_was_copied(), paste)
                    .icon(Icon::Copy)
                    .keys(["Ctrl", "Shift", "V"]),
            )
            .child(MenuItem::new("new-open", words.open_a_file(), open).icon(Icon::Folder).keys(["Ctrl", "O"]))
    }

    fn every_file(&self, words: Words, cx: &Context<'_, Self>) -> Menu {
        let items = self.files.iter().zip(self.names(words, cx)).enumerate().map(|(index, (opened, name))| {
            let turn = act(cx, move |files: &mut Self, _, cx| files.turn_to(index, cx));
            let item =
                MenuItem::new(("file", index), name, turn).icon(opened.view.icon()).checked(index == self.chosen);
            let state = match &opened.view {
                View::Video(screen) => self.state(screen, cx).map(|(note, _)| note),
                View::Picture(..) => opened.view.is_changed(cx).then(|| words.not_saved().to_owned()),
            };
            match state {
                Some(state) => item.detail(state),
                None => item,
            }
        });
        let items: Vec<MenuItem> = items.collect();
        Menu::new().child(MenuTitle(words.open_files(self.files.len()).into())).children(items)
    }

    fn of_tab(&self, index: usize, words: Words, cx: &Context<'_, Self>) -> Option<Menu> {
        let view = self.files.get(index)?.view.clone();
        let mut menu = Menu::new();
        let place = match &view {
            View::Picture(_, screen) => {
                let with = |run: fn(&mut DrawScreen, &mut Context<'_, DrawScreen>)| {
                    let screen = screen.clone();
                    act(cx, move |files: &mut Self, _, cx| {
                        files.open = None;
                        screen.update(cx, run);
                        cx.notify();
                    })
                };
                let whole = screen.clone();
                let together = act(cx, move |files: &mut Self, _, cx| {
                    files.open = None;
                    let writer = files.studio.read(cx).system().writer.clone();
                    let picture = render(&whole.read(cx).drawn(), &*writer);
                    cx.emit(FilesEvent::Together(Box::new(picture)));
                });
                menu = menu
                    .child(
                        MenuItem::new("tab-save", words.save(), with(DrawScreen::save_it))
                            .icon(Icon::Download)
                            .keys(["Ctrl", "S"]),
                    )
                    .child(
                        MenuItem::new("tab-copy", words.copy(), with(DrawScreen::copy))
                            .icon(Icon::Copy)
                            .keys(["Ctrl", "C"]),
                    )
                    .child(MenuItem::new("tab-sheet", words.on_another_sheet(), together).icon(Icon::Images));
                screen.read(cx).file().cloned()
            }
            View::Video(screen) => Some(screen.read(cx).folder().to_owned()),
        };
        let shown = place.clone();
        let reveal = act(cx, move |files: &mut Self, _, cx| {
            files.open = None;
            if let Some(path) = &shown {
                files.studio.update(cx, |studio, cx| studio.reveal(path, cx));
            }
            cx.notify();
        });
        let reveal = MenuItem::new("tab-folder", words.show_in_folder(), reveal).icon(Icon::Folder);
        let close = act(cx, move |files: &mut Self, _, cx| files.shut(index, cx));
        let others = act(cx, move |files: &mut Self, _, cx| files.shut_saved(Some(index), cx));
        let saved = act(cx, |files: &mut Self, _, cx| files.shut_saved(None, cx));
        Some(
            menu.child(if place.is_some() { reveal } else { reveal.disabled() })
                .child(MenuSeparator)
                .child(MenuItem::new("tab-close", words.close_it(), close).icon(Icon::Close).keys(["Ctrl", "W"]))
                .child(MenuItem::new("tab-others", words.close_the_others(), others))
                .child(MenuItem::new("tab-saved", words.close_the_saved(), saved)),
        )
    }

    fn hanging(&self, words: Words, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let look = Look::of(cx);
        let place = div().absolute().top_full().pt(look.density.inline_gap);
        let (place, menu) = match self.open? {
            Unfolded::New => (place.right(look.density.inset), self.ways(words, cx)),
            Unfolded::All => (place.right(look.density.inset), self.every_file(words, cx)),
            Unfolded::Tab { index, across } => (place.left(across), self.of_tab(index, words, cx)?),
        };
        let away = cx.listener(|files: &mut Self, _, _, cx| {
            files.open = None;
            cx.notify();
        });
        Some(deferred(place.child(div().occlude().on_mouse_down_out(away).child(menu))).into_any_element())
    }

    fn question(&self, words: Words, window: &Window, cx: &Context<'_, Self>) -> Option<AnyElement> {
        if !self.asks {
            return None;
        }
        let look = Look::of(cx);
        let unsaved = self.files.iter().zip(self.names(words, cx)).enumerate();
        let unsaved = unsaved.filter(|(_, (opened, _))| opened.view.is_changed(cx));
        let rows: Vec<OptionRow> = unsaved
            .map(|(index, (_, name))| {
                let turn = act(cx, move |files: &mut Self, _, cx| {
                    files.asks = false;
                    files.turn_to(index, cx);
                });
                let see = Button::new(("look-at", index), words.look_at_it()).tone(Tone::Ghost).size(ButtonSize::Small);
                OptionRow::new(name, see.on_click(turn)).icon(Icon::Image)
            })
            .collect();
        let count = rows.len();
        let making = self.files.iter().find_map(|opened| match &opened.view {
            View::Video(screen) => {
                let runs =
                    matches!(self.studio.read(cx).exporting(screen.read(cx).folder()), Some(Export::Running { .. }));
                runs.then(|| Note::new(words.goes_on_exporting(&screen.read(cx).name())).tone(NoteTone::Info))
            }
            View::Picture(..) => None,
        });
        let stay = act(cx, |files: &mut Self, _, cx| {
            (files.asks, files.turned) = (false, true);
            cx.notify();
        });
        let lose = act(cx, |files: &mut Self, _, cx| files.shut_all(cx));
        let save = act(cx, |files: &mut Self, _, cx| files.save_all(cx));
        // the answers stay in sight however many there are
        let most = window.viewport_size().height / 2.0;
        let list = div().id("unsaved").max_h(most).overflow_y_scroll().child(OptionList::new(rows));
        let body = div().flex().flex_col().gap(look.density.section_gap).child(list).children(making);
        let question = Question::new(Icon::Download, words.save_so_many(count), words.what_was_drawn_is_lost())
            .tone(NoteTone::Warning)
            .child(body)
            .answer(Button::new("stay", words.cancel()).tone(Tone::Ghost).on_click(stay))
            .answer(Button::new("lose-all", words.close_without_saving()).tone(Tone::Secondary).on_click(lose))
            .answer(Button::new("save-all", words.save_all()).tone(Tone::Accent).on_click(save));
        let shell = div()
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center();
        Some(shell.bg(look.color.surface_scrim).child(question).into_any_element())
    }
}

impl Titled for FilesScreen {
    fn title(&self, cx: &App) -> String {
        match self.files.get(self.chosen).map(|opened| &opened.view) {
            Some(view @ View::Picture(..)) => {
                let name = self.names(self.studio.read(cx).words(), cx).swap_remove(self.chosen);
                // the dot tells of changes that are in no file yet
                if view.is_changed(cx) {
                    format!("• {name}")
                } else {
                    name
                }
            }
            Some(View::Video(screen)) => screen.read(cx).title(cx),
            None => "Arrodes".to_owned(),
        }
    }

    fn closing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open = None;
        match self.unsaved(cx).len() {
            0 => self.shut_all(cx),
            // the only file asks for itself
            1 if self.files.len() == 1 => self.shut(0, cx),
            _ => {
                self.asks = true;
                window.focus(&self.focus, cx);
                cx.notify();
            }
        }
    }
}

impl Render for FilesScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        let words = self.studio.read(cx).words();
        let view = self.files.get(self.chosen).map(|opened| opened.view.clone());
        if std::mem::take(&mut self.turned) {
            if let Some(view) = &view {
                let focus = view.focus(cx);
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
        }
        let title = title_bar(self, window, cx);
        let strip = div().relative().flex_none().child(self.strip(words, cx)).children(self.hanging(words, cx));
        let content = view.map(|view| match view {
            View::Picture(_, screen) => screen.into_any_element(),
            View::Video(screen) => screen.into_any_element(),
        });
        let keys = cx.listener(|files: &mut Self, event: &KeyDownEvent, window, cx| files.key(event, window, cx));
        let give_up = cx.listener(|files: &mut Self, event: &KeyDownEvent, _, cx| files.give_up(event, cx));
        let frame = WindowFrame::new()
            .children(title)
            .child(strip)
            .child(div().flex_1().min_h_0().w_full().children(content))
            .children(self.question(words, window, cx));
        div().size_full().capture_key_down(give_up).on_key_down(keys).child(frame)
    }
}
