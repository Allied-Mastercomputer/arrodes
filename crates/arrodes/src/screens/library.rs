//! Everything the person has made.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use allied_gpui::{
    Badge, BadgeTone, Button, EmptyState, Field, Icon, Look, MediaTile, Segmented, SelectionFrame, Styling, Tone,
    WindowBar, WindowFrame,
};
use arrodes_core::library::{Entry, Filter, Kind};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    canvas, div, prelude::FluentBuilder, App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, cover, hint, title_bar};
use super::thumbs::Thumbs;
use crate::studio::{Studio, StudioEvent};
use crate::words::Words;

/// Tiles in one row.
const COLUMNS: u16 = 4;
/// Tiles that are shown at first, and again with every press on `Show more`.
const PAGE: usize = 60;

pub enum LibraryEvent {
    Merge(Vec<PathBuf>),
    /// The marks for a picture, the strip for a video, the folder for steps.
    Open(Kind, PathBuf),
}

pub struct LibraryScreen {
    studio: Entity<Studio>,
    thumbs: Entity<Thumbs>,
    filter: Filter,
    search: Entity<InputState>,
    chosen: Vec<PathBuf>,
    /// How many pages of tiles are shown.
    pages: usize,
    /// Where each tile stands in the window.
    places: Rc<RefCell<HashMap<PathBuf, Bounds<Pixels>>>>,
    /// Where the room for the tiles stands in the window.
    room: Rc<Cell<Bounds<Pixels>>>,
    hold: Option<Hold>,
    focus: FocusHandle,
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
            if matches!(event, StudioEvent::LibraryChanged) {
                screen.follow(cx);
            }
            cx.notify();
        })
        .detach();
        let words = studio.read(cx).words();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(words.find()));
        cx.subscribe(&search, |screen: &mut Self, search, event: &InputEvent, cx| {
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
            pages: 1,
            places: Rc::default(),
            room: Rc::default(),
            hold: None,
            focus: cx.focus_handle(),
        };
        window.focus(&screen.focus, cx);
        screen.follow(cx);
        screen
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

    fn tile(&self, entry: &Entry, words: Words, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let thumb = self.thumbs.read(cx).get(entry).cloned();
        let picture = thumb.as_ref().and_then(|thumb| thumb.image.clone());
        let (path, dragged) = (entry.path.clone(), entry.path.clone());
        let id = gpui_kit::SharedString::from(entry.path.to_string_lossy().into_owned());
        let tile = MediaTile::new(
            id.clone(),
            cover(picture, cx),
            entry.name.clone(),
            act(cx, move |screen: &mut Self, _, cx| {
                match screen.chosen.iter().position(|chosen| *chosen == path) {
                    Some(at) => drop(screen.chosen.remove(at)),
                    None => screen.chosen.push(path.clone()),
                }
                cx.notify();
            }),
        )
        .detail(when(entry.changed, words))
        .selected(self.chosen.contains(&entry.path));
        let tile = match thumb {
            Some(thumb) if entry.kind == Kind::Steps => tile.tag(words.step_count(&thumb.tag)),
            Some(thumb) => tile.tag(thumb.tag),
            None => tile,
        };
        let tile = if entry.kind == Kind::Project {
            tile.badge(Badge::new(words.not_exported()).tone(BadgeTone::Info))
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

    /// It can be taken back for a while.
    fn discard(&mut self, cx: &mut Context<'_, Self>) {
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

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        match event.keystroke.key.as_str() {
            "a" if event.keystroke.modifiers.control => {
                let entries = self.studio.read(cx).entries();
                self.chosen = entries.iter().filter(|e| self.filter.takes(e)).map(|e| e.path.clone()).collect();
            }
            "enter" => {
                if let [entry] = self.chosen_entries(cx).as_slice() {
                    cx.emit(LibraryEvent::Open(entry.kind, entry.path.clone()));
                }
            }
            "c" if event.keystroke.modifiers.control => self.copy(cx),
            "delete" => self.discard(cx),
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

/// When a file was made, with its day.
fn when(time: SystemTime, words: Words) -> String {
    let Ok(time) = jiff::Zoned::try_from(time) else { return String::new() };
    let (day, today) = (time.date(), jiff::Zoned::now().date());
    let clock = time.strftime("%H:%M");
    if day == today {
        format!("{}, {clock}", words.today())
    } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        format!("{}, {clock}", words.yesterday())
    } else {
        format!("{}, {clock}", time.strftime("%Y-%m-%d"))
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
        let kinds = [None, Some(Kind::Picture), Some(Kind::Video), Some(Kind::Project), Some(Kind::Steps)];
        let shown_kind = kinds.iter().position(|kind| *kind == self.filter.kind).unwrap_or_default();
        self.places.borrow_mut().clear();
        let room = self.room.clone();
        let measure = canvas(move |bounds, _, _| room.set(bounds), |_, (), _, _| {});
        let none = shown.is_empty();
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
                .pb(d.region_gap)
                .child(div().text(&look.text.label_13_strong).child(day))
                .child(div().grid().grid_cols(COLUMNS).gap(d.section_gap).children(tiles))
        });
        let groups: Vec<_> = groups.collect();
        let chosen = self.chosen_entries(cx);
        let count = chosen.len();
        let pictures = count > 1 && chosen.iter().all(|entry| entry.kind == Kind::Picture);
        let video = chosen.first().filter(|entry| count == 1 && entry.kind == Kind::Video).map(|e| e.path.clone());
        let project = chosen.first().filter(|entry| count == 1 && entry.kind == Kind::Project).map(|e| e.path.clone());
        let picture = chosen.first().filter(|entry| count == 1 && entry.kind == Kind::Picture).map(|e| e.path.clone());
        let top = WindowBar::top()
            .child(Segmented::new(
                "kind",
                [words.everything(), words.pictures(), words.videos(), words.to_edit(), words.steps()],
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
                    .child(Field::new(&self.search, words.find())),
            );
        let tip = if count > 0 { words.chosen(count) } else { words.library_hint().to_owned() };
        let bottom = WindowBar::bottom().child(hint(tip, cx)).when(count > 0, |bar| {
            bar.end(Button::new("discard", words.discard()).tone(Tone::Ghost).on_click(act(
                cx,
                |screen: &mut Self, window, cx| {
                    screen.discard(cx);
                    // the button goes, and the keys would go with it
                    window.focus(&screen.focus, cx);
                },
            )))
            .when(pictures, |bar| {
                let merge = act(cx, |screen: &mut Self, _, cx| cx.emit(LibraryEvent::Merge(screen.chosen.clone())));
                let button = Button::new("merge", words.merge()).icon(Icon::Merge).tone(Tone::Secondary);
                bar.end(button.on_click(merge))
            })
            .when_some(picture, |bar, path| {
                let annotate =
                    act(cx, move |_: &mut Self, _, cx| cx.emit(LibraryEvent::Open(Kind::Picture, path.clone())));
                let button = Button::new("annotate", words.annotate()).icon(Icon::Arrow).tone(Tone::Secondary);
                bar.end(button.on_click(annotate))
            })
            .when_some(project, |bar, path| {
                let open = act(cx, move |_: &mut Self, _, cx| cx.emit(LibraryEvent::Open(Kind::Project, path.clone())));
                bar.end(Button::new("edit", words.edit_it()).icon(Icon::Cut).tone(Tone::Secondary).on_click(open))
            })
            .when_some(video, |bar, path| {
                let watch = act(cx, move |_: &mut Self, _, cx| cx.emit(LibraryEvent::Open(Kind::Video, path.clone())));
                let button = Button::new("watch", words.watch_and_trim()).icon(Icon::Play).tone(Tone::Secondary);
                bar.end(button.on_click(watch))
            })
            .end(Button::new("copy", words.copy()).icon(Icon::Copy).on_click(act(
                cx,
                |screen: &mut Self, window, cx| {
                    screen.copy(cx);
                    window.focus(&screen.focus, cx);
                },
            )))
        });
        let title = title_bar(words.library(), |window, _| window.remove_window(), cx);
        WindowFrame::new()
            .child(title)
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
                            .p(d.panel_padding)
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
                            .when(none, |tiles| {
                                tiles.child(EmptyState {
                                    title: words.nothing_found().into(),
                                    hint: words.nothing_found_hint().into(),
                                })
                            }),
                    )
                    .children(self.frame().map(SelectionFrame::new)),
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
        assert!(when(now, words).starts_with("Today, "));
        assert!(when(now - day, words).starts_with("Yesterday, "));
        assert!(when(now - 9 * day, words).starts_with("20"));
    }
}
