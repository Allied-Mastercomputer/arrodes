//! The file of a drawing: saving it under a name, and the questions before something would be lost.

use std::path::{Path, PathBuf};

use allied_gpui::{
    Button, Icon, Look, Menu, MenuItem, MenuSeparator, NoteTone, Question, Tone, Toolbar, ToolbarSeparator,
};
use arrodes_core::drawing::work::Work;
use arrodes_core::library::{is_layered, is_unsaved, Kind, LAYERS};
use arrodes_core::port::NameAsk;
use gpui_kit::{deferred, div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window};

use super::{DrawEvent, DrawScreen, Place};
use crate::screens::support::act;
use crate::screens::tools;
use crate::words::Words;

/// How many pictures that were made last the menu offers.
const RECENT: usize = 5;
/// The endings of pictures that can be written. Every other name gets the usual one.
const ENDINGS: [&str; 3] = ["png", "jpg", "jpeg"];

/// What has to be answered before anything else.
enum Asked {
    /// The changes would be lost by closing it.
    Loss,
    /// The file of another picture would be written over. Whether it was to be closed after that.
    Over(PathBuf, bool),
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
    /// The name on its tab, when that is another one, and whether other files are open beside it.
    beside: Option<(String, bool)>,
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
    pub fn name(&self, words: Words) -> String {
        match &self.file.path {
            Some(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            None if self.work.is_sheet() => words.new_sheet().to_owned(),
            None => format!("{} {}", words.picture(), self.since),
        }
    }

    /// What the question about its changes says of it.
    pub fn is_called(&mut self, name: String, others: bool) {
        self.file.beside = Some((name, others));
    }

    /// Closes it at once, or asks first when changes would be lost.
    pub(super) fn leave(&mut self, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        if self.changed {
            self.file.asked = Some(Asked::Loss);
            cx.notify();
        } else {
            self.go(cx);
        }
    }

    fn go(&mut self, cx: &mut Context<'_, Self>) {
        self.file.asked = None;
        cx.emit(DrawEvent::Close);
        cx.notify();
    }

    /// The file it is kept in; none before it was saved.
    #[must_use]
    pub fn file(&self) -> Option<&PathBuf> {
        self.file.path.as_ref()
    }

    #[must_use]
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    /// It was just taken: closing it loses it, although nothing was drawn yet.
    pub fn is_in_no_file(&mut self) {
        self.changed = true;
    }

    /// Whether it is an empty sheet that nobody has done anything with.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        self.work.is_sheet() && self.work.hand.sheet.items().is_empty() && !self.changed && self.file.path.is_none()
    }

    pub fn save_it(&mut self, cx: &mut Context<'_, Self>) {
        self.save(false, cx);
    }

    /// Without a question: the file somebody else made is left as it is, and the picture gets one of its own beside the others.
    pub fn save_and_close(&mut self, cx: &mut Context<'_, Self>) {
        let own = self.file.path.clone().filter(|_| self.file.own);
        let path = own.unwrap_or_else(|| self.studio.read(cx).picture_path());
        self.write(path, true, cx);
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
    pub(super) fn save(&mut self, closes: bool, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        match self.file.path.clone() {
            Some(path) if self.file.own => self.write(path, closes, cx),
            Some(path) => {
                self.file.asked = Some(Asked::Over(path, closes));
                cx.notify();
            }
            // a sheet has no name yet, and nobody would find it again under a time
            None if self.work.is_sheet() => self.ask_name(closes, cx),
            None => {
                let path = self.studio.read(cx).picture_path();
                self.write(path, closes, cx);
            }
        }
    }

    fn write(&mut self, path: PathBuf, closes: bool, cx: &mut Context<'_, Self>) {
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
                        let safety = screen.safety.clone();
                        cx.background_executor().spawn(async move { safety.forget(false) }).detach();
                    }
                    if closes {
                        // the studio is busy with telling this, and what comes next asks it for something
                        let screen = cx.weak_entity();
                        cx.defer(move |cx| drop(screen.update(cx, Self::go)));
                    }
                    cx.notify();
                });
            });
        });
        cx.notify();
    }

    /// One picture with everything in it, under any name in any folder: the system asks for both.
    pub(super) fn ask_name(&mut self, closes: bool, cx: &mut Context<'_, Self>) {
        self.ask_path(if self.studio.read(cx).settings().jpeg { "jpg" } else { "png" }, closes, cx);
    }

    /// With its layers, to go on with it another day.
    fn keep_layers(&mut self, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        if self.work.hides() && !matches!(self.file.asked, Some(Asked::Bare)) {
            self.file.asked = Some(Asked::Bare);
            cx.notify();
        } else {
            self.ask_path(LAYERS, false, cx);
        }
    }

    fn ask_path(&mut self, ending: &'static str, closes: bool, cx: &mut Context<'_, Self>) {
        (self.file.menu, self.file.asked) = (false, None);
        let studio = self.studio.read(cx);
        let now = self.file.path.as_deref();
        let folder = now.and_then(Path::parent).unwrap_or(studio.picture_folder()).to_owned();
        let name = now.and_then(Path::file_stem).map(|name| name.to_string_lossy().into_owned());
        // a file name cannot hold the colon of a time
        let name = name.or_else(|| self.file.beside.as_ref().map(|(name, _)| name.clone()));
        let name = name.unwrap_or_else(|| self.name(studio.words())).replace(':', ".");
        let (words, library, files) = (studio.words(), studio.system().library.clone(), studio.system().files.clone());
        let mut kinds: Vec<(String, &'static str)> = if ending == LAYERS {
            vec![(words.a_drawing_with_layers().to_owned(), LAYERS)]
        } else {
            vec![("PNG".to_owned(), "png"), ("JPEG".to_owned(), "jpg")]
        };
        // the usual kind is offered first
        kinds.sort_by_key(|(_, kind)| *kind != ending);
        let ask = NameAsk { folder: folder.clone(), name: name.clone(), kinds };
        let asked = cx.background_executor().spawn(async move { files.ask_name(&ask) });
        cx.spawn(async move |screen, cx| {
            let own = asked.await;
            let chosen = match own {
                Ok(Some(path)) => path,
                Ok(None) => return,
                // a system without a dialog of this kind has one that knows no kinds
                Err(_) => {
                    let asked = cx.update(|cx| cx.prompt_for_new_path(&folder, Some(&format!("{name}.{ending}"))));
                    match asked.await {
                        Ok(Ok(Some(path))) => path,
                        Ok(Ok(None)) | Err(_) => return,
                        Ok(Err(error)) => {
                            // no dialog of the system: beside the other pictures is better than nowhere
                            tracing::warn!("the system asks for no name: {error:#}");
                            library.free_path(&folder, &name, ending)
                        }
                    }
                }
            };
            let other = ending != LAYERS && chosen.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("jpg"));
            let ending = if other { "jpg" } else { ending };
            let path = with_ending(chosen, ending);
            let _ = screen.update(cx, |screen: &mut Self, cx| screen.write(path, closes, cx));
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
            Some(Asked::Loss) => {
                self.file.asked = None;
                self.save(true, cx);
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
        let open = |path: Option<PathBuf>| {
            act(cx, move |screen: &mut Self, _, cx| {
                screen.file.menu = false;
                cx.emit(DrawEvent::Open(path.clone()));
                cx.notify();
            })
        };
        let entries = self.studio.read(cx).entries().iter();
        let entries =
            entries.filter(|entry| entry.kind == Kind::Picture && Some(&entry.path) != self.file.path.as_ref());
        let recent = entries.take(RECENT).enumerate().map(|(i, entry)| {
            MenuItem::new(("recent", i), entry.name.clone(), open(Some(entry.path.clone()))).icon(Icon::History)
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
        let save = act(cx, |screen: &mut Self, _, cx| screen.save(false, cx));
        let save_as = act(cx, |screen: &mut Self, _, cx| screen.ask_name(false, cx));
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
            .child(MenuItem::new("open", words.open_a_video(), open(None)).icon(Icon::Folder).keys(["Ctrl", "O"]))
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
            Asked::Loss => {
                let drop = act(cx, |screen: &mut Self, _, cx| {
                    screen.changed = false;
                    screen.go(cx);
                });
                let save = act(cx, |screen: &mut Self, _, cx| {
                    screen.file.asked = None;
                    screen.save(true, cx);
                });
                let (name, others) = self.file.beside.clone().unwrap_or_else(|| (self.name(words), false));
                let lost = if others { words.they_are_lost() } else { words.they_are_lost_alone() };
                Question::new(Icon::Download, words.save_the_changes(&name), lost)
                    .tone(NoteTone::Warning)
                    .answer(give_up())
                    .answer(Button::new("do-not-save", words.do_not_save()).tone(Tone::Secondary).on_click(drop))
                    .answer(Button::new("save-first", words.save()).tone(Tone::Accent).on_click(save))
            }
            Asked::Over(path, closes) => {
                let (path, closes) = (path.clone(), *closes);
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let write = act(cx, move |screen: &mut Self, _, cx| screen.write(path.clone(), closes, cx));
                let save_as = act(cx, move |screen: &mut Self, _, cx| screen.ask_name(closes, cx));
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
