//! The file of a drawing: a new one, another one, saving it under a name, and the questions before something would be lost.

use std::path::{Path, PathBuf};

use allied_gpui::{
    Button, Icon, Look, Menu, MenuItem, MenuSeparator, NoteTone, Question, Tone, Toolbar, ToolbarSeparator,
};
use arrodes_core::drawing::work::Work;
use arrodes_core::library::{is_layered, is_unsaved, Kind, LAYERS};
use gpui_kit::{
    deferred, div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Styled,
    Window,
};

use super::{DrawEvent, DrawScreen, Place};
use crate::screens::support::act;
use crate::screens::tools;
use crate::studio::Studio;
use crate::words::Words;

/// How many pictures that were made last the menu offers.
const RECENT: usize = 5;
/// The endings of pictures that can be written. Every other name gets the usual one.
const ENDINGS: [&str; 3] = ["png", "jpg", "jpeg"];

/// What is done once nothing can be lost any more.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Then {
    Close,
    New,
    /// Asks which file is to be opened.
    Choose,
    Open(PathBuf),
}

/// What has to be answered before anything else.
enum Asked {
    /// The changes would be lost by it.
    Loss(Then),
    /// The file of another picture would be written over. What was to be done after that is done after it.
    Over(PathBuf, Option<Then>),
    /// What was put over a secret can be taken away again in a file with layers.
    Bare,
}

/// Where the drawing is kept.
#[derive(Default)]
pub(super) struct FileOf {
    path: Option<PathBuf>,
    /// It was put aside here before anybody saved it, and goes from there once it has a file of its own.
    aside: Option<PathBuf>,
    /// The file was made from this drawing, so writing it again loses nothing. One with layers always was.
    own: bool,
    /// The menu is open.
    pub menu: bool,
    asked: Option<Asked>,
    /// Counts the changes, so that one that comes while the file is written is not taken for saved.
    pub changes: u64,
}

/// A name that was typed without an ending, or with one that cannot be written, gets the usual one.
fn with_ending(path: PathBuf, usual: &str) -> PathBuf {
    let ending = path.extension().map(|ending| ending.to_string_lossy().to_ascii_lowercase());
    let known =
        ending.is_some_and(|ending| if usual == LAYERS { ending == LAYERS } else { ENDINGS.contains(&&*ending) });
    if known {
        return path;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{usual}"));
    path.with_file_name(name)
}

impl FileOf {
    pub fn is_asking(&self) -> bool {
        self.asked.is_some()
    }
}

impl DrawScreen {
    /// It was read from this file.
    pub fn of_file(&mut self, path: PathBuf) {
        if is_unsaved(&path) {
            self.file.aside = Some(path);
            return;
        }
        self.file.own = is_layered(&path);
        self.file.path = Some(path);
    }

    /// The name of the drawing: that of its file, or what it is.
    pub(super) fn name(&self, words: Words) -> String {
        match &self.file.path {
            Some(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            None if self.work.is_sheet() => words.new_sheet().to_owned(),
            None => format!("{} {}", words.picture(), self.since),
        }
    }

    /// Does it at once, or asks first when changes would be lost.
    pub(super) fn leave(&mut self, then: Then, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        if self.changed {
            self.file.asked = Some(Asked::Loss(then));
            cx.notify();
        } else {
            self.go(then, cx);
        }
    }

    fn go(&mut self, then: Then, cx: &mut Context<'_, Self>) {
        self.file.asked = None;
        match then {
            Then::Close => cx.emit(DrawEvent::Close),
            Then::New => self.begin(Work::sheet(), None, cx),
            Then::Choose => {
                let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
                let answer = cx.prompt_for_paths(options);
                cx.spawn(async move |screen, cx| {
                    let Ok(Ok(Some(mut paths))) = answer.await else { return };
                    let Some(path) = paths.pop() else { return };
                    let _ = screen.update(cx, |screen: &mut Self, cx| screen.go(Then::Open(path), cx));
                })
                .detach();
            }
            Then::Open(path) => {
                let files = self.studio.read(cx).system().files.clone();
                let file = path.clone();
                let job = cx.background_executor().spawn(async move {
                    if is_layered(&path) {
                        files.load_layers(&path)
                    } else {
                        files.load_picture(&path).map(Work::of_picture)
                    }
                });
                cx.spawn(async move |screen, cx| {
                    let work = job.await;
                    let _ = screen.update(cx, |screen: &mut Self, cx| match work {
                        Ok(work) => screen.begin(work, Some(file), cx),
                        Err(error) => screen.studio.update(cx, |_, cx| Studio::tell(error.to_string(), cx)),
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Goes on with another drawing in this window.
    fn begin(&mut self, mut work: Work, file: Option<PathBuf>, cx: &mut Context<'_, Self>) {
        work.hand.draw_like(&self.work.hand);
        self.panel = work.is_sheet();
        self.work = work;
        self.file = FileOf::default();
        if let Some(file) = file {
            self.of_file(file);
        }
        self.since = crate::clock::time_of_day();
        (self.words, self.open, self.crop, self.drag, self.replacing) = (None, None, None, None, None);
        self.reground(cx);
        self.fit(cx);
        self.changed = false;
    }

    /// Everything goes from the sheet; a step back brings it again.
    fn wipe(&mut self, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        self.change_sheet(Work::clear, cx);
        self.fit(cx);
    }

    // ---- saving ----

    /// Into its own file. One that somebody else made is written over only after a question, for the original would be gone; a
    /// drawing without a file gets one beside the other pictures.
    pub(super) fn save(&mut self, then: Option<Then>, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        match self.file.path.clone() {
            Some(path) if self.file.own => self.write(path, then, cx),
            Some(path) => {
                self.file.asked = Some(Asked::Over(path, then));
                cx.notify();
            }
            // a sheet has no name yet, and nobody would find it again under a time
            None if self.work.is_sheet() => self.ask_name(then, cx),
            None => {
                let path = self.studio.read(cx).picture_path();
                self.write(path, then, cx);
            }
        }
    }

    fn write(&mut self, path: PathBuf, then: Option<Then>, cx: &mut Context<'_, Self>) {
        self.file.asked = None;
        let (screen, changes, file) = (cx.weak_entity(), self.file.changes, path.clone());
        self.studio.update(cx, |studio, cx| {
            studio.save_work_as(&self.work, path, cx, move |saved, cx| {
                let _ = screen.update(cx, |screen: &mut Self, cx| {
                    if !saved {
                        return;
                    }
                    // one with layers beside a picture is a copy: Save goes on writing the picture
                    if !is_layered(&file) || screen.file.path.as_ref() == Some(&file) {
                        (screen.file.path, screen.file.own) = (Some(file), true);
                    }
                    if let Some(aside) = screen.file.aside.take() {
                        let studio = screen.studio.clone();
                        // the studio is busy with telling this
                        cx.defer(move |cx| studio.update(cx, |studio, cx| studio.forget_put_aside(aside, cx)));
                    }
                    if screen.file.changes == changes {
                        screen.changed = false;
                    }
                    if let Some(then) = then {
                        // the studio is busy with telling this, and what comes next asks it for something
                        let screen = cx.weak_entity();
                        cx.defer(move |cx| drop(screen.update(cx, |screen, cx| screen.go(then, cx))));
                    }
                    cx.notify();
                });
            });
        });
        cx.notify();
    }

    /// One picture with everything in it, under any name in any folder: the system asks for both.
    pub(super) fn ask_name(&mut self, then: Option<Then>, cx: &mut Context<'_, Self>) {
        self.ask_path(if self.studio.read(cx).settings().jpeg { "jpg" } else { "png" }, then, cx);
    }

    /// With its layers, to go on with it another day.
    fn keep_layers(&mut self, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        if self.work.hides() && !matches!(self.file.asked, Some(Asked::Bare)) {
            self.file.asked = Some(Asked::Bare);
            cx.notify();
        } else {
            self.ask_path(LAYERS, None, cx);
        }
    }

    fn ask_path(&mut self, ending: &'static str, then: Option<Then>, cx: &mut Context<'_, Self>) {
        (self.file.menu, self.file.asked) = (false, None);
        let studio = self.studio.read(cx);
        let now = self.file.path.as_deref();
        let folder = now.and_then(Path::parent).unwrap_or(studio.picture_folder()).to_owned();
        let name = now.and_then(Path::file_stem).map(|name| name.to_string_lossy().into_owned());
        // a file name cannot hold the colon of a time
        let name = name.unwrap_or_else(|| self.name(studio.words()).replace(':', "."));
        let files = studio.system().library.clone();
        let answer = cx.prompt_for_new_path(&folder, Some(&format!("{name}.{ending}")));
        cx.spawn(async move |screen, cx| {
            let chosen = match answer.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => {
                    // no dialog of the system: beside the other pictures is better than nowhere
                    tracing::warn!("the system asks for no name: {error:#}");
                    files.free_path(&folder, &name, ending)
                }
            };
            let path = with_ending(chosen, ending);
            let _ = screen.update(cx, |screen: &mut Self, cx| screen.write(path, then, cx));
        })
        .detach();
        cx.notify();
    }

    pub(super) fn give_question_up(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.file.asked = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Enter is the answer that loses nothing.
    pub(super) fn answer_by_key(&mut self, cx: &mut Context<'_, Self>) {
        match &self.file.asked {
            Some(Asked::Bare) => self.keep_layers(cx),
            Some(Asked::Loss(then)) => {
                let then = then.clone();
                self.file.asked = None;
                self.save(Some(then), cx);
            }
            _ => {}
        }
    }

    // ---- what is seen of it ----

    /// The menu of the file, and one step back and forward.
    pub(super) fn file_bar(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let unfold = act(cx, |screen: &mut Self, _, cx| {
            screen.file.menu = !screen.file.menu;
            cx.notify();
        });
        let file = Button::new("file", words.file()).icon(Icon::ChevronDown).tone(Tone::Ghost).on_click(unfold);
        let menu = self.file.menu.then(|| {
            let place = div().absolute().top_full().left_0().pt(Look::of(cx).density.row_gap);
            deferred(place.child(div().occlude().child(self.file_menu(words, cx))))
        });
        let bar = Toolbar::new().child(file).child(ToolbarSeparator).children(tools::history(self, words, cx));
        div().relative().child(bar).children(menu)
    }

    fn file_menu(&self, words: Words, cx: &Context<'_, Self>) -> Menu {
        let leave = |then: Then| act(cx, move |screen: &mut Self, _, cx| screen.leave(then.clone(), cx));
        let entries = self.studio.read(cx).entries().iter();
        let entries =
            entries.filter(|entry| entry.kind == Kind::Picture && Some(&entry.path) != self.file.path.as_ref());
        let recent = entries.take(RECENT).enumerate().map(|(i, entry)| {
            MenuItem::new(("recent", i), entry.name.clone(), leave(Then::Open(entry.path.clone()))).icon(Icon::History)
        });
        let recent: Vec<MenuItem> = recent.collect();
        let add = act(cx, |screen: &mut Self, _, cx| {
            screen.file.menu = false;
            Self::choose_files(cx);
            cx.notify();
        });
        let take = act(cx, |screen: &mut Self, _, cx| {
            screen.file.menu = false;
            screen.take_one(None, cx);
        });
        let save = act(cx, |screen: &mut Self, _, cx| screen.save(None, cx));
        let save_as = act(cx, |screen: &mut Self, _, cx| screen.ask_name(None, cx));
        let layers = act(cx, |screen: &mut Self, _, cx| screen.keep_layers(cx));
        let copy = act(cx, |screen: &mut Self, _, cx| {
            screen.file.menu = false;
            screen.copy(cx);
        });
        let wipe = act(cx, |screen: &mut Self, _, cx| screen.wipe(cx));
        let clear =
            MenuItem::new("clear", words.clear_everything(), wipe).icon(Icon::Eraser).detail(words.comes_back());
        let empty = self.work.is_sheet() && self.work.hand.sheet.items().is_empty();
        Menu::new()
            .child(MenuItem::new("new", words.new_file(), leave(Then::New)).icon(Icon::Plus).keys(["Ctrl", "N"]))
            .child(
                MenuItem::new("open", words.open_a_video(), leave(Then::Choose)).icon(Icon::Folder).keys(["Ctrl", "O"]),
            )
            .children(recent)
            .child(MenuSeparator)
            .child(MenuItem::new("add", words.add_picture(), add).icon(Icon::Images))
            .child(MenuItem::new("take", words.take_one_more(), take).icon(Icon::Camera))
            .child(MenuSeparator)
            .child(MenuItem::new("save-item", words.save(), save).icon(Icon::Download).keys(["Ctrl", "S"]))
            .child(MenuItem::new("save-as", words.save_as(), save_as).icon(Icon::CopyPlus).keys(["Ctrl", "Shift", "S"]))
            .child(MenuItem::new("save-layers-item", words.save_to_edit_later(), layers).icon(Icon::Layers))
            .child(MenuItem::new("copy-item", words.copy(), copy).icon(Icon::Copy).keys(["Ctrl", "C"]))
            .child(MenuSeparator)
            .child(if empty { clear.disabled() } else { clear })
    }

    /// The question that waits, over everything else.
    pub(super) fn question(&self, words: Words, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let look = Look::of(cx);
        let give_up = || {
            let act = act(cx, |screen: &mut Self, window, cx| screen.give_question_up(window, cx));
            Button::new("give-up", words.cancel()).tone(Tone::Ghost).on_click(act)
        };
        let question = match self.file.asked.as_ref()? {
            Asked::Loss(then) => {
                let (lost, kept) = (then.clone(), then.clone());
                let drop = act(cx, move |screen: &mut Self, _, cx| {
                    screen.changed = false;
                    screen.go(lost.clone(), cx);
                });
                let save = act(cx, move |screen: &mut Self, _, cx| {
                    screen.file.asked = None;
                    screen.save(Some(kept.clone()), cx);
                });
                Question::new(Icon::Download, words.save_the_changes(&self.name(words)), words.they_are_lost())
                    .tone(NoteTone::Warning)
                    .answer(give_up())
                    .answer(Button::new("do-not-save", words.do_not_save()).tone(Tone::Secondary).on_click(drop))
                    .answer(Button::new("save-first", words.save()).tone(Tone::Accent).on_click(save))
            }
            Asked::Over(path, then) => {
                let (path, over, other) = (path.clone(), then.clone(), then.clone());
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let write = act(cx, move |screen: &mut Self, _, cx| screen.write(path.clone(), over.clone(), cx));
                let save_as = act(cx, move |screen: &mut Self, _, cx| screen.ask_name(other.clone(), cx));
                Question::new(Icon::Download, words.write_over(&name), words.drawings_become_part())
                    .tone(NoteTone::Warning)
                    .answer(give_up())
                    .answer(Button::new("as-another", words.save_as()).tone(Tone::Secondary).on_click(save_as))
                    .answer(Button::new("write-over", words.write_it_over()).tone(Tone::Danger).on_click(write))
            }
            Asked::Bare => {
                let agree = act(cx, |screen: &mut Self, _, cx| screen.keep_layers(cx));
                Question::new(Icon::Download, words.save_to_edit_later(), words.hidden_is_still_there())
                    .tone(NoteTone::Warning)
                    .answer(give_up())
                    .answer(Button::new("save-layers", words.save()).tone(Tone::Accent).on_click(agree))
            }
        };
        let shell = div().absolute().top_0().left_0().size_full().occlude().flex().items_center().justify_center();
        Some(shell.bg(look.color.surface_scrim).child(question).into_any_element())
    }

    /// Whether the drawing has a window with a file, and does not only stand over the desktop for a moment.
    pub(super) fn has_file(&self) -> bool {
        self.place == Place::Window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_always_ends_as_what_is_written() {
        let named = |name: &str, usual| with_ending(PathBuf::from(name), usual).to_string_lossy().into_owned();
        assert_eq!(named("bug", "png"), "bug.png");
        assert_eq!(named("bug.JPG", "png"), "bug.JPG");
        assert_eq!(named("version 1.2", "png"), "version 1.2.png");
        assert_eq!(
            named("bug.arrodes", "png"),
            "bug.arrodes.png",
            "a picture is never called like a drawing with layers"
        );
        assert_eq!(named("bug.png", LAYERS), "bug.png.arrodes");
    }
}
