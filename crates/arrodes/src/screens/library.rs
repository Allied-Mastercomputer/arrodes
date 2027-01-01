//! Everything the person has made.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use allied_gpui::{
    Badge, BadgeTone, Button, EmptyState, Field, Icon, Look, MediaTile, Menu, MenuItem, MenuSeparator, NoteTone,
    Question, Segmented, SelectionFrame, Styling, Tone, WindowBar,
};
use arrodes_core::library::{is_gif, is_unsaved, Entry, Filter, Kind};
use gpui_kit::component::input::{InputEvent, InputState, SelectAll};
use gpui_kit::{
    canvas, div, prelude::FluentBuilder, App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window,
};

use super::preferences::gigabytes;
use super::support::{act, change, cover, hint, place};
use super::thumbs::{Thumb, Thumbs};
use crate::studio::{Studio, StudioEvent};
use crate::words::Words;

/// Tiles in one row.
const COLUMNS: u16 = 3;
/// Tiles that are shown at first, and again with every press on `Show more`.
const PAGE: usize = 60;

pub enum LibraryEvent {
    /// There is none of this kind yet: the place where one is made.
    Make(Kind),
    /// Several pictures on one sheet.
    Together(Vec<PathBuf>),
    /// To be changed, not only looked at.
    Edit(Kind, PathBuf),
    /// The marks for a picture, the strip for a video, the folder for steps.
    Open(Kind, PathBuf),
}

pub struct LibraryScreen {
    studio: Entity<Studio>,
    thumbs: Entity<Thumbs>,
    filter: Filter,
    search: Entity<InputState>,
    chosen: Vec<PathBuf>,
    /// The file that was pressed last: a row of files begins there.
    anchor: Option<PathBuf>,
    scroll: ScrollHandle,
    /// How many pages of tiles are shown.
    pages: usize,
    /// Where each tile stands in the window.
    places: Rc<RefCell<HashMap<PathBuf, Bounds<Pixels>>>>,
    /// Where the room for the tiles stands in the window.
    room: Rc<Cell<Bounds<Pixels>>>,
    hold: Option<Hold>,
    /// The menu of a file, and where in the window it was asked for.
    menu: Option<(PathBuf, Point<Pixels>)>,
    /// The file that gets a new name, and the field for it.
    naming: Option<(PathBuf, Entity<InputState>)>,
    /// Several files are to go, and it is asked first.
    deleting: bool,
    focus: FocusHandle,
}

/// What the button for changing it opens.
#[derive(Clone)]
enum LibraryEdit {
    One(Kind, PathBuf),
    Together(Vec<PathBuf>),
}

/// What a pressed mouse button has hold of.
enum Hold {
    /// A tile, pressed here: it is dragged out once the pointer has gone far enough.
    Tile(PathBuf, Point<Pixels>),
    /// The empty room: tiles are chosen by a frame drawn around them. `before` stays chosen.
    Room { from: Point<Pixels>, to: Point<Pixels>, before: Vec<PathBuf> },
}

impl EventEmitter<LibraryEvent> for LibraryScreen {}

impl LibraryScreen {
    pub fn new(
        studio: Entity<Studio>,
        thumbs: Entity<Thumbs>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        cx.observe(&thumbs, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            match event {
                StudioEvent::LibraryChanged => screen.follow(cx),
                StudioEvent::Renamed { from, to } => {
                    for path in screen.chosen.iter_mut().chain(&mut screen.anchor).filter(|path| *path == from) {
                        path.clone_from(to);
                    }
                }
                _ => {}
            }
            cx.notify();
        })
        .detach();
        let words = studio.read(cx).words();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(words.find()).clean_on_escape());
        cx.subscribe_in(&search, window, |screen: &mut Self, search, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                window.focus(&screen.focus, cx);
            }
            if matches!(event, InputEvent::Change) {
                screen.filter.text = search.read(cx).value().to_string();
                screen.pages = 1;
                screen.read_thumbs(cx);
                cx.notify();
            }
        })
        .detach();
        let mut screen = Self {
            studio,
            thumbs,
            filter: Filter::default(),
            search,
            chosen: Vec::new(),
            anchor: None,
            scroll: ScrollHandle::new(),
            pages: 1,
            places: Rc::default(),
            room: Rc::default(),
            hold: None,
            menu: None,
            naming: None,
            deleting: false,
            focus: cx.focus_handle(),
        };
        screen.follow(cx);
        screen
    }

    /// Where the keys of the tiles go.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Files that are gone are no longer chosen, and new ones get their small picture.
    fn follow(&mut self, cx: &mut Context<'_, Self>) {
        let entries = self.studio.read(cx).entries().to_vec();
        self.chosen.retain(|path| entries.iter().any(|entry| entry.path == *path));
        self.read_thumbs(cx);
    }

    /// What is shown: the newest that fit the filter, a page at a time.
    fn page(&self, cx: &App) -> Vec<Entry> {
        let entries = self.studio.read(cx).entries().iter();
        entries.filter(|entry| self.filter.takes(entry)).take(self.pages * PAGE).cloned().collect()
    }

    /// Small pictures of what is shown, and of nothing else: a full library would fill the memory.
    fn read_thumbs(&self, cx: &mut Context<'_, Self>) {
        let page = self.page(cx);
        self.thumbs.update(cx, |thumbs, cx| thumbs.read(page, cx));
    }

    fn chosen_entries(&self, cx: &App) -> Vec<Entry> {
        let entries = self.studio.read(cx).entries();
        entries.iter().filter(|entry| self.chosen.contains(&entry.path)).cloned().collect()
    }

    /// The names of what is chosen.
    #[cfg(test)]
    pub fn chosen_names(&self, cx: &App) -> Vec<String> {
        self.chosen_entries(cx).into_iter().map(|entry| entry.name).collect()
    }

    /// As in every folder: a press takes this file only, with Ctrl one more or one less, and with Shift all up to it.
    fn choose(&mut self, path: &Path, one_more: bool, all_to: bool, cx: &mut Context<'_, Self>) {
        let page = self.page(cx);
        let at = |path: &Path| page.iter().position(|entry| entry.path == path);
        if let (true, Some(from), Some(to)) = (all_to, self.anchor.as_deref().and_then(at), at(path)) {
            self.chosen = page[from.min(to)..=from.max(to)].iter().map(|entry| entry.path.clone()).collect();
            cx.notify();
            return;
        }
        match self.chosen.iter().position(|chosen| chosen == path) {
            Some(at) if one_more => drop(self.chosen.remove(at)),
            None if one_more => self.chosen.push(path.to_owned()),
            _ => self.chosen = vec![path.to_owned()],
        }
        self.anchor = Some(path.to_owned());
        cx.notify();
    }

    /// The arrows go from one file to the next, and what they come to is brought into sight.
    fn go_on(&mut self, key: &str, cx: &mut Context<'_, Self>) {
        let page = self.page(cx);
        let now = self.chosen.last().and_then(|path| page.iter().position(|entry| entry.path == *path));
        let to = match (now, key) {
            (None, _) | (_, "home") => 0,
            (_, "end") => page.len().saturating_sub(1),
            (Some(now), "left") => now.saturating_sub(1),
            (Some(now), "right") => now + 1,
            (Some(now), _) => self.in_the_next_row(&page, now, key == "down").unwrap_or(now),
        };
        let Some(entry) = page.get(to) else { return };
        let path = entry.path.clone();
        self.choose(&path, false, false, cx);
        if let Some(tile) = self.places.borrow().get(&path) {
            let (room, mut offset) = (self.room.get(), self.scroll.offset());
            if tile.bottom() > room.bottom() {
                offset.y -= tile.bottom() - room.bottom();
            } else if tile.top() < room.top() {
                offset.y += room.top() - tile.top();
            }
            self.scroll.set_offset(offset);
        }
    }

    /// The file right above or below, also when a day ends with a row that is not full.
    fn in_the_next_row(&self, page: &[Entry], now: usize, down: bool) -> Option<usize> {
        let places = self.places.borrow();
        let from = *places.get(&page[now].path)?;
        let there = page.iter().enumerate().filter_map(|(i, entry)| Some((i, *places.get(&entry.path)?)));
        let there =
            there.filter(|(_, tile)| if down { tile.top() >= from.bottom() } else { tile.bottom() <= from.top() });
        let far = |tile: &Bounds<Pixels>| {
            let way = tile.center() - from.center();
            (f32::from(way.y.abs()), f32::from(way.x.abs()))
        };
        there.min_by(|(_, a), (_, b)| far(a).partial_cmp(&far(b)).unwrap_or(Ordering::Equal)).map(|(i, _)| i)
    }

    fn tile(&self, entry: &Entry, words: Words, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let thumb = self.thumbs.read(cx).get(entry).cloned();
        let picture = thumb.as_ref().and_then(|thumb| thumb.image.clone());
        let rescued = self.studio.read(cx).is_rescued(&entry.path);
        let (path, dragged) = (entry.path.clone(), entry.path.clone());
        let id = gpui_kit::SharedString::from(entry.path.to_string_lossy().into_owned());
        let tile = MediaTile::new(
            id.clone(),
            cover(picture, cx),
            entry.name.clone(),
            act(cx, move |screen: &mut Self, window, cx| {
                let keys = window.modifiers();
                screen.choose(&path, keys.control || keys.platform, keys.shift, cx);
            }),
        )
        .detail(about(entry, thumb.as_ref(), rescued, words))
        .selected(self.chosen.contains(&entry.path));
        let unexported = thumb.as_ref().is_some_and(|thumb| thumb.unexported);
        let tile = match thumb {
            Some(thumb) if entry.kind == Kind::Steps => tile.tag(words.step_count(&thumb.tag)),
            Some(thumb) => tile.tag(thumb.tag),
            None => tile,
        };
        let tile = if rescued {
            tile.badge(Badge::new(words.rescued()).tone(BadgeTone::Warning))
        } else if unexported {
            tile.badge(Badge::new(words.not_exported()).tone(BadgeTone::Info))
        } else if is_unsaved(&entry.path) {
            tile.badge(Badge::new(words.not_saved()).tone(BadgeTone::Info))
        } else {
            tile
        };
        let places = self.places.clone();
        let (here, kind) = (entry.path.clone(), entry.kind);
        let measure = canvas(
            move |bounds, _, _| {
                places.borrow_mut().insert(here, bounds);
            },
            |_, (), _, _| {},
        );
        let asked = entry.path.clone();
        div()
            .id(gpui_kit::SharedString::from(format!("drag-{id}")))
            .relative()
            .min_w_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |screen, event: &MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        screen.hold = None;
                        let path = dragged.clone();
                        cx.emit(LibraryEvent::Open(kind, path));
                    } else {
                        screen.hold = Some(Hold::Tile(dragged.clone(), event.position));
                    }
                    // the room behind it is not what was pressed
                    cx.stop_propagation();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |screen, event: &MouseDownEvent, _, cx| {
                    if !screen.chosen.contains(&asked) {
                        screen.chosen = vec![asked.clone()];
                    }
                    screen.menu = Some((asked.clone(), event.position));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(measure.absolute().top_0().left_0().size_full())
            .child(tile)
    }

    fn follow_pointer(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.hold = None;
            return;
        }
        match &mut self.hold {
            Some(Hold::Tile(path, from)) => {
                let way = event.position - *from;
                if way.x.abs().max(way.y.abs()) < Look::of(cx).density.inset {
                    return;
                }
                let path = path.clone();
                self.hold = None;
                self.drag_out(path, cx);
            }
            Some(Hold::Room { from, to, before }) => {
                *to = event.position;
                let frame = between(*from, *to);
                let mut chosen = before.clone();
                for (path, bounds) in self.places.borrow().iter() {
                    if bounds.intersects(&frame) && !chosen.contains(path) {
                        chosen.push(path.clone());
                    }
                }
                self.chosen = chosen;
                cx.notify();
            }
            None => {}
        }
    }

    /// Everything chosen goes along when the dragged one is chosen.
    fn drag_out(&self, path: PathBuf, cx: &mut Context<'_, Self>) {
        let entry = self.studio.read(cx).entries().iter().find(|entry| entry.path == path);
        let small = entry.and_then(|entry| self.thumbs.read(cx).get(entry)).and_then(|thumb| thumb.small.clone());
        let paths = if self.chosen.contains(&path) { self.chosen.clone() } else { vec![path] };
        self.studio.update(cx, |studio, cx| studio.drag_out(paths, small, cx));
    }

    /// Several at once are asked about first.
    fn discard(&mut self, cx: &mut Context<'_, Self>) {
        if self.chosen.len() > 1 && !std::mem::replace(&mut self.deleting, true) {
            cx.notify();
            return;
        }
        self.deleting = false;
        self.discard_now(cx);
    }

    fn delete_question(&self, words: Words, cx: &Context<'_, Self>) -> Option<Question> {
        let count = self.chosen.len();
        if !self.deleting || count == 0 {
            return None;
        }
        let keep = act(cx, |screen: &mut Self, window, cx| {
            screen.deleting = false;
            window.focus(&screen.focus, cx);
            cx.notify();
        });
        let delete = act(cx, |screen: &mut Self, window, cx| {
            screen.discard(cx);
            window.focus(&screen.focus, cx);
        });
        Some(
            Question::new(Icon::Trash, words.delete_files(count), words.they_go_to_the_bin())
                .tone(NoteTone::Danger)
                .answer(Button::new("keep-files", words.cancel()).tone(Tone::Secondary).on_click(keep))
                .answer(Button::new("delete-files", words.delete()).tone(Tone::Danger).on_click(delete)),
        )
    }

    /// It can be taken back for a while.
    fn discard_now(&mut self, cx: &mut Context<'_, Self>) {
        let paths = std::mem::take(&mut self.chosen);
        if !paths.is_empty() {
            self.studio.update(cx, |studio, cx| studio.discard(paths, cx));
        }
    }

    fn copy(&mut self, cx: &mut Context<'_, Self>) {
        let chosen = self.chosen_entries(cx);
        if !chosen.is_empty() {
            self.studio.update(cx, |studio, cx| studio.copy_entries(&chosen, cx));
        }
    }

    /// Asks for a new name; the field begins with the old one.
    fn ask_name(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<'_, Self>) {
        let entries = self.studio.read(cx).entries();
        let Some(name) = entries.iter().find(|entry| entry.path == path).map(|entry| entry.name.clone()) else {
            return;
        };
        let field = cx.new(|cx| InputState::new(window, cx).default_value(name));
        cx.subscribe_in(&field, window, |screen: &mut Self, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                screen.take_name(window, cx);
            }
        })
        .detach();
        field.update(cx, |field, cx| field.focus(window, cx));
        // the first letter takes the place of the old name
        cx.on_next_frame(window, |_, window, cx| {
            // the field is drawn in this frame, and hears of it in the one after
            cx.on_next_frame(window, |_, window, cx| window.dispatch_action(Box::new(SelectAll), cx));
            cx.notify();
        });
        self.naming = Some((path, field));
        cx.notify();
    }

    fn take_name(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some((path, field)) = self.naming.take() {
            let name = field.read(cx).value().to_string();
            self.studio.update(cx, |studio, cx| studio.rename(path, name, cx));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn menu_of(&self, path: &Path, words: Words, cx: &Context<'_, Self>) -> Option<Menu> {
        let entry = self.studio.read(cx).entries().iter().find(|entry| entry.path == *path)?.clone();
        let (kind, opened, shown, named) = (entry.kind, path.to_owned(), path.to_owned(), path.to_owned());
        let open = act(cx, move |screen: &mut Self, _, cx| {
            screen.menu = None;
            cx.emit(LibraryEvent::Open(kind, opened.clone()));
            cx.notify();
        });
        let copy = act(cx, |screen: &mut Self, _, cx| {
            screen.menu = None;
            screen.copy(cx);
            cx.notify();
        });
        let rename = act(cx, move |screen: &mut Self, window, cx| {
            screen.menu = None;
            screen.ask_name(named.clone(), window, cx);
        });
        let show = act(cx, move |screen: &mut Self, _, cx| {
            screen.menu = None;
            screen.studio.update(cx, |studio, cx| studio.reveal(&shown, cx));
            cx.notify();
        });
        let bin = act(cx, |screen: &mut Self, _, cx| {
            screen.menu = None;
            screen.discard(cx);
            cx.notify();
        });
        Some(
            Menu::new()
                .child(MenuItem::new("menu-open", words.open_it(), open).icon(Icon::Play))
                .child(MenuItem::new("menu-copy", words.copy(), copy).icon(Icon::Copy).keys(["Ctrl", "C"]))
                .child(MenuItem::new("menu-rename", words.rename(), rename).icon(Icon::Pen).keys(["F2"]))
                .child(MenuItem::new("menu-show", words.show_in_folder(), show).icon(Icon::Folder))
                .child(MenuSeparator)
                .child(MenuItem::new("menu-bin", words.discard(), bin).icon(Icon::Trash).keys(["Del"]).danger()),
        )
    }

    /// The question for a new name.
    fn name_question(&self, words: Words, cx: &Context<'_, Self>) -> Option<Question> {
        let (_, field) = self.naming.as_ref()?;
        let keep = act(cx, |screen: &mut Self, window, cx| {
            screen.naming = None;
            window.focus(&screen.focus, cx);
            cx.notify();
        });
        let take = act(cx, |screen: &mut Self, window, cx| screen.take_name(window, cx));
        Some(
            Question::new(Icon::Pen, words.rename(), words.new_name())
                .child(Field::new(field, words.new_name()))
                .answer(Button::new("keep-name", words.cancel()).tone(Tone::Secondary).on_click(keep))
                .answer(Button::new("take-name", words.rename()).tone(Tone::Accent).on_click(take)),
        )
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        // what is typed into the field is meant for the name, and not for the files behind it
        if self.naming.is_some() && event.keystroke.key != "escape" {
            return;
        }
        match event.keystroke.key.as_str() {
            "a" if event.keystroke.modifiers.control => {
                let entries = self.studio.read(cx).entries();
                self.chosen = entries.iter().filter(|e| self.filter.takes(e)).map(|e| e.path.clone()).collect();
            }
            "left" | "right" | "up" | "down" | "home" | "end"
                if !self.search.read(cx).focus_handle(cx).is_focused(window) =>
            {
                // the tile that was pressed would keep its line around it
                window.focus(&self.focus, cx);
                self.go_on(event.keystroke.key.as_str(), cx);
            }
            "f" if event.keystroke.modifiers.control => {
                self.search.update(cx, |search, cx| search.focus(window, cx));
            }
            // the question has the keys: the tile that was pressed last would take Enter for itself
            "enter" if self.deleting => self.discard(cx),
            // from the search to what it found
            "enter" if self.search.read(cx).focus_handle(cx).is_focused(window) => window.focus(&self.focus, cx),
            "enter" => {
                if let [entry] = self.chosen_entries(cx).as_slice() {
                    cx.emit(LibraryEvent::Open(entry.kind, entry.path.clone()));
                }
            }
            "c" if event.keystroke.modifiers.control => self.copy(cx),
            "z" if event.keystroke.modifiers.control => self.studio.update(cx, Studio::take_back_said),
            "delete" if !self.deleting => {
                window.focus(&self.focus, cx);
                self.discard(cx);
            }
            "f2" => {
                if let [entry] = self.chosen_entries(cx).as_slice() {
                    let path = entry.path.clone();
                    self.ask_name(path, window, cx);
                }
            }
            "escape" if self.naming.is_some() => {
                self.naming = None;
                window.focus(&self.focus, cx);
            }
            "escape" if self.deleting => self.deleting = false,
            "escape" if self.menu.is_some() => self.menu = None,
            "escape" if !self.filter.text.is_empty() || self.search.read(cx).focus_handle(cx).is_focused(window) => {
                self.search.update(cx, |search, cx| search.set_value("", window, cx));
                self.filter.text.clear();
                self.read_thumbs(cx);
                window.focus(&self.focus, cx);
            }
            "escape" => self.chosen.clear(),
            _ => return,
        }
        cx.notify();
    }

    /// The frame drawn around tiles, inside the room.
    fn frame(&self) -> Option<Bounds<Pixels>> {
        let Some(Hold::Room { from, to, .. }) = &self.hold else { return None };
        let room = self.room.get();
        let frame = between(*from, *to).intersect(&room);
        (from != to).then(|| Bounds { origin: frame.origin - room.origin, ..frame })
    }
}

fn between(a: Point<Pixels>, b: Point<Pixels>) -> Bounds<Pixels> {
    Bounds::from_corners(a.min(&b), a.max(&b))
}

/// The day a file was made, the way people say it.
fn day(time: SystemTime, words: Words) -> String {
    let Ok(time) = jiff::Zoned::try_from(time) else { return String::new() };
    let (day, today) = (time.date(), jiff::Zoned::now().date());
    if day == today {
        words.today().to_owned()
    } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        words.yesterday().to_owned()
    } else {
        time.strftime("%Y-%m-%d").to_string()
    }
}

/// What is said of a file under its name; its day stands above.
pub fn about(entry: &Entry, thumb: Option<&Thumb>, rescued: bool, words: Words) -> String {
    let Ok(time) = jiff::Zoned::try_from(entry.changed) else { return String::new() };
    let clock = time.strftime("%H:%M");
    match thumb {
        _ if rescued => format!("{clock}, {}", words.cut_off_by_a_crash()),
        Some(thumb) if thumb.bytes > 0 => format!("{clock}, {}", gigabytes(thumb.bytes)),
        Some(thumb) if thumb.unexported => format!("{clock}, {}", words.open_to_edit()),
        _ => clock.to_string(),
    }
}

impl LibraryScreen {
    /// Why nothing is seen, and what helps.
    fn nothing(&self, first: bool, words: Words, cx: &Context<'_, Self>) -> EmptyState {
        let make = |kind: Kind| act(cx, move |_: &mut Self, _, cx| cx.emit(LibraryEvent::Make(kind)));
        if first {
            let button = Button::new("record", words.record_something()).icon(Icon::Record).tone(Tone::Danger);
            return EmptyState::new(words.nothing_here_yet(), words.nothing_here_hint())
                .action(button.on_click(make(Kind::Video)));
        }
        let text = self.filter.text.trim();
        let Some(kind) = self.filter.kind else {
            return EmptyState::new(words.nothing_named(text), words.try_another_name());
        };
        if text.is_empty() {
            let (title, hint, name, icon) = match kind {
                Kind::Steps => (words.no_steps_yet(), words.no_steps_kept_hint(), words.record_steps(), Icon::Steps),
                Kind::Picture => {
                    (words.no_pictures_yet(), words.no_pictures_hint(), words.take_a_picture(), Icon::Camera)
                }
                Kind::Video | Kind::Project => {
                    (words.no_videos_yet(), words.no_videos_hint(), words.record_video(), Icon::Record)
                }
            };
            let button = Button::new("make", name).icon(icon).tone(Tone::Accent);
            return EmptyState::new(title, hint).action(button.on_click(make(kind)));
        }
        let anywhere = Filter { kind: None, text: text.to_owned() };
        let others = self.studio.read(cx).entries().iter().filter(|entry| anywhere.takes(entry)).count();
        if others == 0 {
            return EmptyState::new(words.nothing_named(text), words.try_another_name());
        }
        let all = act(cx, |screen: &mut Self, _, cx| {
            (screen.filter.kind, screen.pages) = (None, 1);
            screen.read_thumbs(cx);
            cx.notify();
        });
        EmptyState::new(words.none_of_kind_named(kind, text), words.others_with_it(others))
            .action(Button::new("look-in-all", words.look_in_all()).tone(Tone::Secondary).on_click(all))
    }
}

impl Render for LibraryScreen {
    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let studio = self.studio.read(cx);
        let words = studio.words();
        let shown = self.page(cx);
        let more = studio.entries().iter().filter(|entry| self.filter.takes(entry)).count() > shown.len();
        let kinds = [None, Some(Kind::Picture), Some(Kind::Video), Some(Kind::Steps)];
        let shown_kind = kinds.iter().position(|kind| *kind == self.filter.kind).unwrap_or_default();
        self.places.borrow_mut().clear();
        let room = self.room.clone();
        let measure = canvas(move |bounds, _, _| room.set(bounds), |_, (), _, _| {});
        let none = shown.is_empty();
        let first = studio.entries().is_empty();
        // one group for each day, as people look for things: what was today, what was yesterday
        let mut days: Vec<(String, Vec<gpui_kit::AnyElement>)> = Vec::new();
        for entry in &shown {
            let day = day(entry.changed, words);
            let tile = self.tile(entry, words, cx).into_any_element();
            match days.last_mut() {
                Some((last, tiles)) if *last == day => tiles.push(tile),
                _ => days.push((day, vec![tile])),
            }
        }
        let groups = days.into_iter().map(|(day, tiles)| {
            div()
                .flex()
                .flex_col()
                .gap(d.row_gap)
                .pb(d.section_gap)
                .child(div().text(&look.text.label_13_strong).child(day))
                .child(div().grid().grid_cols(COLUMNS).gap(d.section_gap).children(tiles))
        });
        let groups: Vec<_> = groups.collect();
        let chosen = self.chosen_entries(cx);
        let count = chosen.len();
        let pictures = count > 1 && chosen.iter().all(|entry| entry.kind == Kind::Picture);
        let top = WindowBar::top()
            .child(Segmented::new(
                "kind",
                [words.everything(), words.pictures(), words.videos(), words.steps()],
                shown_kind,
                change(cx, move |screen: &mut Self, chosen: &usize, window, cx| {
                    window.focus(&screen.focus, cx);
                    screen.filter.kind = kinds[*chosen];
                    screen.pages = 1;
                    screen.read_thumbs(cx);
                    cx.notify();
                }),
            ))
            .end(
                div()
                    .debug_selector(|| words.find().into())
                    .w(look.part.field_width)
                    .child(Field::new(&self.search, words.find()).small()),
            );
        let tip = if count > 0 {
            div().text(&look.text.label_13_strong).child(words.chosen(count)).into_any_element()
        } else {
            hint(words.library_hint(), cx).into_any_element()
        };
        let bottom = WindowBar::bottom().child(tip).when(count > 0, |bar| {
            let discard = act(cx, |screen: &mut Self, window, cx| {
                screen.discard(cx);
                // the button goes, and the keys would go with it
                window.focus(&screen.focus, cx);
            });
            let first = chosen.first().map(|entry| entry.path.clone());
            let show = act(cx, move |screen: &mut Self, _, cx| {
                if let Some(path) = &first {
                    screen.studio.update(cx, |studio, cx| studio.reveal(path, cx));
                }
            });
            let copy = act(cx, |screen: &mut Self, window, cx| {
                screen.copy(cx);
                window.focus(&screen.focus, cx);
            });
            let button =
                |id: &'static str, label: &'static str, icon, tone| Button::new(id, label).icon(icon).tone(tone);
            // one file, or several pictures that come on one sheet
            let edit = if let [one] = chosen.as_slice() {
                (one.kind != Kind::Steps && !is_gif(&one.path)).then(|| LibraryEdit::One(one.kind, one.path.clone()))
            } else {
                pictures.then(|| LibraryEdit::Together(chosen.iter().map(|entry| entry.path.clone()).collect()))
            };
            bar.end(button("discard", words.delete(), Icon::Trash, Tone::Ghost).on_click(discard))
                .end(button("folder", words.folder(), Icon::Folder, Tone::Secondary).on_click(show))
                .when_some(edit, |bar, edit| {
                    let edit = act(cx, move |_: &mut Self, _, cx| {
                        cx.emit(match edit.clone() {
                            LibraryEdit::One(kind, path) => LibraryEvent::Edit(kind, path),
                            LibraryEdit::Together(paths) => LibraryEvent::Together(paths),
                        });
                    });
                    bar.end(button("edit", words.edit_it(), Icon::Pen, Tone::Secondary).on_click(edit))
                })
                .end(button("copy", words.copy(), Icon::Copy, Tone::Accent).on_click(copy))
        });
        let room = self.room.get();
        let menu =
            self.menu.as_ref().and_then(|(path, at)| Some((self.menu_of(path, words, cx)?, *at))).map(|(menu, at)| {
                // near an edge it opens to the other side, so that all of it is seen
                let place = at - room.origin;
                let shell = div().absolute().occlude().w(look.part.popover_width).child(menu);
                let shell = if place.x > room.size.width - look.part.popover_width {
                    shell.right(room.size.width - place.x)
                } else {
                    shell.left(place.x)
                };
                if place.y > room.size.height / 2.0 {
                    shell.bottom(room.size.height - place.y)
                } else {
                    shell.top(place.y)
                }
            });
        let question = self.name_question(words, cx).or_else(|| self.delete_question(words, cx)).map(|question| {
            let shell = div().absolute().top_0().left_0().size_full().occlude().flex().items_center().justify_center();
            shell.bg(look.color.surface_scrim).child(question)
        });
        place()
            .child(div().px(d.card_padding).pt(d.card_padding).text(&look.text.heading_20).child(words.library()))
            .child(top)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|screen, event: &MouseDownEvent, window, cx| {
                            if screen.naming.is_some() || screen.deleting {
                                return;
                            }
                            screen.menu = None;
                            window.focus(&screen.focus, cx);
                            if !event.modifiers.control {
                                screen.chosen.clear();
                            }
                            let (at, before) = (event.position, screen.chosen.clone());
                            screen.hold = Some(Hold::Room { from: at, to: at, before });
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(Self::follow_pointer))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|screen, _: &MouseUpEvent, _, cx| {
                            screen.hold = None;
                            cx.notify();
                        }),
                    )
                    .child(measure.absolute().top_0().left_0().size_full())
                    .child(
                        div()
                            .id("tiles")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .p(d.card_padding)
                            .children(groups)
                            .when(more, |tiles| {
                                let show = act(cx, |screen: &mut Self, _, cx| {
                                    screen.pages += 1;
                                    screen.read_thumbs(cx);
                                    cx.notify();
                                });
                                let button =
                                    Button::new("more", words.show_more()).tone(Tone::Secondary).on_click(show);
                                tiles.child(div().flex().justify_center().pt(d.section_gap).child(button))
                            })
                            .when(none, |tiles| tiles.child(self.nothing(first, words, cx))),
                    )
                    .children(self.frame().map(SelectionFrame::new))
                    .children(menu)
                    .children(question),
            )
            .child(bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_told_the_way_people_say_it() {
        let (now, day) = (SystemTime::now(), std::time::Duration::from_hours(24));
        let words = Words(arrodes_core::settings::Language::English);
        assert_eq!(super::day(now, words), "Today");
        assert_eq!(super::day(now - day, words), "Yesterday");
        assert!(super::day(now - 9 * day, words).starts_with("20"));
    }
}
