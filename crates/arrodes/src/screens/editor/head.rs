//! The two bars of the editor: the file and its export above, and the tools with the playing between the picture and the timeline.

use allied_gpui::{Button, Icon, Look, Menu, MenuItem, MenuSeparator, SliderRow, Styling, Tone, WindowBar};
use arrodes_core::library::Kind;
use arrodes_core::timeline::CLOSEST;
use gpui_kit::{deferred, div, prelude::FluentBuilder, Context, ParentElement, PathPromptOptions, Styled, Window};

use super::{time, EditorEvent, EditorScreen};
use crate::screens::support::{act, change, hint};
use crate::studio::Studio;
use crate::words::Words;

/// How many recordings that were made last the menu of the file offers.
const RECENT: usize = 5;
/// Below so many widths of a popover the tools of the lower bar have no room for their names.
const ROOMY: f32 = 4.0;

type Act = fn(&mut EditorScreen, &mut Context<'_, EditorScreen>);

impl EditorScreen {
    /// A button that is only its icon.
    fn quiet(id: &'static str, icon: Icon, name: &'static str, run: Act, cx: &Context<'_, Self>) -> Button {
        let run = act(cx, move |screen: &mut Self, _, cx| run(screen, cx));
        Button::new(id, name).icon_only(icon).tone(Tone::Ghost).on_click(run)
    }

    pub(super) fn head(&self, words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let look = Look::of(cx);
        let reading = self.film.is_none();
        let unfold = act(cx, |screen: &mut Self, _, cx| {
            screen.filing = !screen.filing;
            cx.notify();
        });
        let file = Button::new("file", words.file()).icon(Icon::ChevronDown).tone(Tone::Ghost).disabled(reading);
        let menu = self.filing.then(|| {
            deferred(div().absolute().top_full().left_0().pt(look.density.row_gap).child(self.file_menu(words, cx)))
        });
        let name = div().text(&look.text.label_14_strong).truncate().child(self.name());
        let told = if reading { words.reading_the_video() } else { words.never_changed() };
        let export = act(cx, |screen: &mut Self, _, cx| screen.begin_export(cx));
        WindowBar::top()
            .child(div().relative().child(file.on_click(unfold)).children(menu))
            .child(name)
            .child(hint(told, cx))
            .end(Self::quiet("undo", Icon::Undo2, words.undo(), Self::undo, cx).disabled(self.past.is_empty()))
            .end(Self::quiet("redo", Icon::Redo, words.redo(), Self::redo, cx).disabled(self.ahead.is_empty()))
            .end(
                Button::new("export", words.export())
                    .icon(Icon::Download)
                    .tone(Tone::Accent)
                    .disabled(reading)
                    .on_click(export),
            )
    }

    fn file_menu(&self, words: Words, cx: &Context<'_, Self>) -> Menu {
        let entry = |id: &'static str, icon, name: &'static str, run: Act| {
            let run = act(cx, move |screen: &mut Self, _, cx| {
                screen.filing = false;
                run(screen, cx);
            });
            MenuItem::new(id, name, run).icon(icon)
        };
        let films = self.studio.read(cx).entries().iter();
        let films = films.filter(|entry| entry.kind == Kind::Project && entry.path != self.folder).take(RECENT);
        let recent: Vec<MenuItem> = films
            .enumerate()
            .map(|(i, film)| {
                let path = film.path.clone();
                let open = act(cx, move |screen: &mut Self, _, cx| screen.leave_for(path.clone(), cx));
                MenuItem::new(("recent", i), film.name.clone(), open).icon(Icon::History)
            })
            .collect();
        Menu::new()
            .child(entry("open", Icon::Folder, words.open_a_video(), Self::open_another).keys(["Ctrl", "O"]))
            .children(recent)
            .child(MenuSeparator)
            .child(entry("copy", Icon::CopyPlus, words.save_a_copy(), Self::save_copy).keys(["Ctrl", "Shift", "S"]))
            .child(entry("menu-export", Icon::Download, words.export(), Self::begin_export).keys(["Ctrl", "E"]))
    }

    /// Goes on with another one in this window. What was done here is kept before.
    fn leave_for(&mut self, path: std::path::PathBuf, cx: &mut Context<'_, Self>) {
        self.filing = false;
        if self.save.take().is_some() {
            self.write(cx);
        }
        (self.playing, self.sound) = (None, None);
        cx.emit(EditorEvent::Open(path));
    }

    #[allow(clippy::unused_self, reason = "it is one of the things a button of the file does")]
    pub(super) fn open_another(&mut self, cx: &mut Context<'_, Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |screen, cx| {
            let Ok(Ok(Some(mut paths))) = answer.await else { return };
            let Some(path) = paths.pop() else { return };
            let _ = screen.update(cx, |screen: &mut Self, cx| screen.leave_for(path, cx));
        })
        .detach();
    }

    pub(super) fn save_copy(&mut self, cx: &mut Context<'_, Self>) {
        let Some(film) = &self.film else { return };
        let (folder, project) = (self.folder.clone(), film.project.clone());
        self.studio.update(cx, |studio, cx| Studio::copy_project(studio, folder, project, cx));
    }

    pub(super) fn begin_export(&mut self, cx: &mut Context<'_, Self>) {
        // how the last one ended was seen; one that is still being made is shown again
        self.studio.update(cx, Studio::forget_export);
        self.choose_none(cx);
        self.exporting = self.wanted(cx);
        cx.notify();
    }

    fn first(&mut self, cx: &mut Context<'_, Self>) {
        self.seek(0, cx);
    }

    fn last(&mut self, cx: &mut Context<'_, Self>) {
        self.seek(u64::MAX, cx);
    }

    pub(super) fn tools(&self, words: Words, window: &Window, cx: &Context<'_, Self>) -> WindowBar {
        let look = Look::of(cx);
        let reading = self.film.is_none();
        let roomy = window.viewport_size().width >= look.part.popover_width * ROOMY;
        let tool = |id: &'static str, icon, name: &'static str, run: Act| {
            let run = act(cx, move |screen: &mut Self, _, cx| run(screen, cx));
            let button = Button::new(id, name).tone(Tone::Ghost).disabled(reading).on_click(run);
            if roomy {
                button.icon(icon)
            } else {
                button.icon_only(icon)
            }
        };
        let quiet = |id, icon, name, run| Self::quiet(id, icon, name, run, cx).disabled(reading);
        let (icon, name) =
            if self.playing.is_some() { (Icon::Pause, words.pause()) } else { (Icon::Play, words.play()) };
        let group = || div().flex().items_center().gap(look.density.inline_gap);
        let left = group()
            .child(tool("split", Icon::Cut, words.split_here(), Self::cut_here))
            .child(tool("zoom", Icon::Zoom, words.zoom(), Self::add_zoom))
            .child(tool("hide", Icon::Blur, words.hide(), Self::add_veil))
            .child(tool("text", Icon::Text, words.text(), Self::add_text))
            .child(tool("mark", Icon::Flag, words.mark_it(), Self::mark_here))
            .child(tool("crop", Icon::Crop, words.crop(), Self::begin_crop));
        let middle = group()
            .child(quiet("first", Icon::SkipBack, words.to_the_start(), Self::first))
            .child(quiet("play", icon, name, Self::toggle_play).tone(Tone::Secondary))
            .child(quiet("last", Icon::SkipForward, words.to_the_end(), Self::last))
            .child(div().text(&look.text.heading_16).whitespace_nowrap().child(time(self.at)))
            .child(hint(words.of_length(&time(self.length())), cx));
        // the slider goes evenly from all of the video to the closest look, each step so many times closer than the one before
        let closeness = self.sight.closeness(self.length()).max(1.0);
        #[allow(clippy::cast_possible_truncation, reason = "a part between 0 and 1")]
        let part = (closeness.ln() / CLOSEST.ln()) as f32;
        let slide = change(cx, |screen: &mut Self, to: &f32, _, cx| {
            let wanted = CLOSEST.powf(f64::from(*to));
            let now = screen.sight.closeness(screen.length()).max(1.0);
            screen.look_closer(wanted / now, cx);
        });
        let right = group()
            .justify_end()
            .child(quiet("longer", Icon::ZoomOut, words.longer_stretch(), |screen, cx| screen.look_closer(0.5, cx)))
            .when(roomy, |s| {
                s.child(
                    // the line of words of the row is empty here, and stays out of sight
                    div()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .w(look.part.column_label)
                        .h(look.density.icon_lg)
                        .overflow_hidden()
                        .child(
                            div()
                                .flex_none()
                                .px(look.density.inline_gap)
                                .child(SliderRow::new("closer", "", "", part, slide)),
                        ),
                )
            })
            .child(quiet("shorter", Icon::ZoomIn, words.shorter_stretch(), |screen, cx| screen.look_closer(2.0, cx)));
        WindowBar::bottom().child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .gap(look.density.row_gap)
                .child(left.flex_1())
                .child(middle.flex_none())
                .child(right.flex_1()),
        )
    }
}
