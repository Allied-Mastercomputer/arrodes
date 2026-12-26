//! Everything the person has made.

use std::path::PathBuf;
use std::time::SystemTime;

use allied_gpui::{Button, EmptyState, Field, Icon, Look, MediaTile, Segmented, Tone, WindowBar, WindowFrame};
use arrodes_core::library::{Entry, Filter, Kind};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, prelude::FluentBuilder, App, AppContext, Context, Entity, EventEmitter, InteractiveElement, IntoElement,
    MouseButton, MouseMoveEvent, ParentElement, Render, StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, cover, hint, title_bar};
use super::thumbs::Thumbs;
use crate::studio::{Studio, StudioEvent};
use crate::words::Words;

/// Tiles in one row.
const COLUMNS: u16 = 4;

pub enum LibraryEvent {
    Merge(Vec<PathBuf>),
    Watch(PathBuf),
    Annotate(PathBuf),
}

pub struct LibraryScreen {
    studio: Entity<Studio>,
    thumbs: Entity<Thumbs>,
    filter: Filter,
    search: Entity<InputState>,
    chosen: Vec<PathBuf>,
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
                cx.notify();
            }
        })
        .detach();
        let mut screen = Self { studio, thumbs, filter: Filter::default(), search, chosen: Vec::new() };
        screen.follow(cx);
        screen
    }

    /// Files that are gone are no longer chosen, and new ones get their small picture.
    fn follow(&mut self, cx: &mut Context<'_, Self>) {
        let entries = self.studio.read(cx).entries().to_vec();
        self.chosen.retain(|path| entries.iter().any(|entry| entry.path == *path));
        self.thumbs.update(cx, |thumbs, cx| thumbs.read(entries, cx));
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
        div().id(gpui_kit::SharedString::from(format!("drag-{id}"))).min_w_0().child(tile).on_mouse_move(cx.listener(
            move |screen, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    // everything chosen goes along when the dragged one is chosen
                    let chosen = screen.chosen.contains(&dragged);
                    let paths = if chosen { screen.chosen.clone() } else { vec![dragged.clone()] };
                    screen.studio.update(cx, |studio, cx| studio.drag_out(paths, cx));
                }
            },
        ))
    }
}

/// When a file was made, the way people say it.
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let studio = self.studio.read(cx);
        let words = studio.words();
        let shown: Vec<Entry> = studio.entries().iter().filter(|entry| self.filter.takes(entry)).cloned().collect();
        let kinds = [None, Some(Kind::Picture), Some(Kind::Video), Some(Kind::Steps)];
        let shown_kind = kinds.iter().position(|kind| *kind == self.filter.kind).unwrap_or_default();
        let tiles: Vec<_> = shown.iter().map(|entry| self.tile(entry, words, cx)).collect();
        let none = tiles.is_empty();
        let chosen = self.chosen_entries(cx);
        let count = chosen.len();
        let pictures = count > 1 && chosen.iter().all(|entry| entry.kind == Kind::Picture);
        let video = chosen.first().filter(|entry| count == 1 && entry.kind == Kind::Video).map(|e| e.path.clone());
        let picture = chosen.first().filter(|entry| count == 1 && entry.kind == Kind::Picture).map(|e| e.path.clone());
        let top = WindowBar::top()
            .child(Segmented::new(
                "kind",
                [words.everything(), words.pictures(), words.videos(), words.steps()],
                shown_kind,
                change(cx, move |screen: &mut Self, chosen: &usize, _, cx| {
                    screen.filter.kind = kinds[*chosen];
                    cx.notify();
                }),
            ))
            .end(div().w(look.part.field_width).child(Field::new(&self.search, words.find())));
        let tip = if count > 0 { words.chosen(count) } else { words.library_hint().to_owned() };
        let bottom = WindowBar::bottom().child(hint(tip, cx)).when(count > 0, |bar| {
            bar.end(Button::new("discard", words.discard()).tone(Tone::Ghost).on_click(act(
                cx,
                |screen: &mut Self, _, cx| {
                    let paths = std::mem::take(&mut screen.chosen);
                    screen.studio.update(cx, |studio, cx| studio.discard(paths, cx));
                },
            )))
            .when(pictures, |bar| {
                let merge = act(cx, |screen: &mut Self, _, cx| cx.emit(LibraryEvent::Merge(screen.chosen.clone())));
                let button = Button::new("merge", words.merge()).icon(Icon::Merge).tone(Tone::Secondary);
                bar.end(button.on_click(merge))
            })
            .when_some(picture, |bar, path| {
                let annotate = act(cx, move |_: &mut Self, _, cx| cx.emit(LibraryEvent::Annotate(path.clone())));
                let button = Button::new("annotate", words.annotate()).icon(Icon::Arrow).tone(Tone::Secondary);
                bar.end(button.on_click(annotate))
            })
            .when_some(video, |bar, path| {
                let watch = act(cx, move |_: &mut Self, _, cx| cx.emit(LibraryEvent::Watch(path.clone())));
                let button = Button::new("watch", words.watch_and_trim()).icon(Icon::Play).tone(Tone::Secondary);
                bar.end(button.on_click(watch))
            })
            .end(Button::new("copy", words.copy()).icon(Icon::Copy).on_click(act(
                cx,
                |screen: &mut Self, _, cx| {
                    let chosen = screen.chosen_entries(cx);
                    screen.studio.update(cx, |studio, cx| studio.copy_entries(&chosen, cx));
                },
            )))
        });
        WindowFrame::new()
            .child(title_bar(words.library(), |window, _| window.remove_window(), cx))
            .child(top)
            .child(
                div()
                    .id("tiles")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(d.panel_padding)
                    .child(div().grid().grid_cols(COLUMNS).gap(d.section_gap).children(tiles))
                    .when(none, |tiles| {
                        tiles.child(EmptyState {
                            title: words.nothing_found().into(),
                            hint: words.nothing_found_hint().into(),
                        })
                    }),
            )
            .child(bottom)
    }
}
