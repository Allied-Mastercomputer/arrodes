//! The file of a drawing: a new one, another one, saving it under a name, and the questions before something would be lost.

use std::path::{Path, PathBuf};

use allied_gpui::{
    Button, Field, Icon, Look, Menu, MenuItem, MenuSeparator, Note, NoteTone, OptionList, OptionRow, Question, Radio,
    Tone, Toolbar, ToolbarSeparator,
};
use arrodes_core::drawing::work::Work;
use arrodes_core::library::{clean_name, is_layered, Kind, LAYERS};
use gpui_kit::component::input::InputState;
use gpui_kit::{
    deferred, div, AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    PathPromptOptions, Styled, Window,
};

use super::{DrawEvent, DrawScreen, Place};
use crate::screens::support::act;
use crate::screens::tools;
use crate::studio::Studio;
use crate::words::Words;

/// How many pictures that were made last the menu offers.
const RECENT: usize = 5;
/// The kinds of files a drawing can be saved as: with everything still to be moved, or as one flat picture.
const ENDINGS: [&str; 3] = [LAYERS, "png", "jpg"];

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
    /// The name, the folder and the kind of the new file.
    Name { field: Entity<InputState>, kind: usize, folder: PathBuf, then: Option<Then> },
}

/// Where the drawing is kept.
#[derive(Default)]
pub(super) struct FileOf {
    path: Option<PathBuf>,
    /// The file was made from this drawing, so writing it again loses nothing. One with layers always was.
    own: bool,
    /// The menu is open.
    pub menu: bool,
    asked: Option<Asked>,
    /// Counts the changes, so that one that comes while the file is written is not taken for saved.
    pub changes: u64,
}

impl FileOf {
    pub fn is_asking(&self) -> bool {
        self.asked.is_some()
    }
}

impl DrawScreen {
    /// It was read from this file.
    pub fn of_file(&mut self, path: PathBuf) {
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
    pub(super) fn save(&mut self, then: Option<Then>, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        match self.file.path.clone() {
            Some(path) if self.file.own => self.write(path, then, cx),
            Some(path) => {
                self.file.asked = Some(Asked::Over(path, then));
                cx.notify();
            }
            // a sheet has no name yet, and nobody would find it again under a time
            None if self.work.is_sheet() => self.ask_name(then, window, cx),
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
                    (screen.file.path, screen.file.own) = (Some(file), true);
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

    pub(super) fn ask_name(&mut self, then: Option<Then>, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.file.menu = false;
        let studio = self.studio.read(cx);
        let words = studio.words();
        let now = self.file.path.as_deref();
        let folder = now.and_then(Path::parent).unwrap_or(studio.picture_folder()).to_owned();
        let name = now.and_then(Path::file_stem).map(|name| name.to_string_lossy().into_owned());
        // a file name cannot hold the colon of a time
        let name = name.unwrap_or_else(|| self.name(words).replace(':', "."));
        let field = cx.new(|cx| InputState::new(window, cx).default_value(name));
        field.update(cx, |field, cx| field.focus(window, cx));
        self.file.asked = Some(Asked::Name { field, kind: 0, folder, then });
        cx.notify();
    }

    /// Under the name that was typed. Never over a file that is there: such a name gets a number.
    fn agree_name(&mut self, cx: &mut Context<'_, Self>) {
        let Some(Asked::Name { field, kind, folder, then }) = &self.file.asked else { return };
        let Some(name) = clean_name(&field.read(cx).value()) else { return };
        let library = self.studio.read(cx).system().library.clone();
        let (path, then) = (library.free_path(folder, &name, ENDINGS[*kind]), then.clone());
        self.write(path, then, cx);
    }

    fn ask_folder(cx: &Context<'_, Self>) {
        let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |screen, cx| {
            let Ok(Ok(Some(mut paths))) = answer.await else { return };
            let Some(chosen) = paths.pop() else { return };
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                if let Some(Asked::Name { folder, .. }) = &mut screen.file.asked {
                    *folder = chosen;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn give_question_up(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.file.asked = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Enter is the answer that loses nothing.
    pub(super) fn answer_by_key(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match &self.file.asked {
            Some(Asked::Name { .. }) => self.agree_name(cx),
            Some(Asked::Loss(then)) => {
                let then = then.clone();
                self.file.asked = None;
                self.save(Some(then), window, cx);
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
        let save = act(cx, |screen: &mut Self, window, cx| screen.save(None, window, cx));
        let save_as = act(cx, |screen: &mut Self, window, cx| screen.ask_name(None, window, cx));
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
                let save = act(cx, move |screen: &mut Self, window, cx| {
                    screen.file.asked = None;
                    screen.save(Some(kept.clone()), window, cx);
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
                let save_as = act(cx, move |screen: &mut Self, window, cx| screen.ask_name(other.clone(), window, cx));
                Question::new(Icon::Download, words.write_over(&name), words.drawings_become_part())
                    .tone(NoteTone::Warning)
                    .answer(give_up())
                    .answer(Button::new("as-another", words.save_as()).tone(Tone::Secondary).on_click(save_as))
                    .answer(Button::new("write-over", words.write_it_over()).tone(Tone::Danger).on_click(write))
            }
            Asked::Name { field, kind, folder, .. } => {
                let kinds = [
                    (words.with_layers(), words.with_layers_hint()),
                    ("PNG", words.png_hint()),
                    ("JPEG", words.jpeg_hint()),
                ];
                let rows = kinds.into_iter().enumerate().map(|(i, (name, about))| {
                    let choose = act(cx, move |screen: &mut Self, _, cx| {
                        if let Some(Asked::Name { kind, .. }) = &mut screen.file.asked {
                            *kind = i;
                        }
                        cx.notify();
                    });
                    OptionRow::new(name, Radio::new(ENDINGS[i], i == *kind, choose)).detail(about)
                });
                // who gets such a file can take away what was put over a secret
                let bare = (*kind == 0 && self.work.hides())
                    .then(|| Note::new(words.hidden_is_still_there()).tone(NoteTone::Warning));
                let other = act(cx, |_: &mut Self, _, cx| Self::ask_folder(cx));
                let agree = act(cx, |screen: &mut Self, _, cx| screen.agree_name(cx));
                let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let content = div()
                    .flex()
                    .flex_col()
                    .gap(look.density.section_gap)
                    .child(Field::new(field, words.file_name()))
                    .child(OptionList::new(rows))
                    .children(bare);
                Question::new(Icon::Download, words.save_as(), words.in_the_folder(&name))
                    .child(content)
                    .answer(give_up())
                    .answer(Button::new("folder", words.another_folder()).tone(Tone::Secondary).on_click(other))
                    .answer(Button::new("save-named", words.save()).tone(Tone::Accent).on_click(agree))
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
