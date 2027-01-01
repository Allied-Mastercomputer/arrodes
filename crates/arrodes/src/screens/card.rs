//! The cards in the corner of the screen: what was just captured, and the last moments.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{Badge, Button, ButtonSize, FloatingCard, Icon, Look, Tone};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::drawing::work::Work;
use arrodes_core::library::is_gif;
use arrodes_core::port::{Monitor, POLL};
use arrodes_core::project::SCREEN;
use gpui_kit::{
    div, img, prelude::FluentBuilder, App, Context, Entity, EventEmitter, Img, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, ParentElement, Pixels, Point, Render, RenderImage, Size,
    Styled, StyledImage, Task, Window,
};

use super::done::clock;
use super::place::physical;
use super::stack::Stack;
use super::support::{act, change, everywhere, keep_out, over, to_image, Floating};
use super::thumbs::DRAGGED;
use crate::studio::{Export, Studio, StudioEvent};
use crate::words::Words;

/// Pixels of the picture on a card: enough for a monitor at 200%.
const WIDTH: u32 = 720;
const HEIGHT: u32 = 450;
/// How often a card looks whether its picture has come, before it shows itself without it: about a second.
const PATIENCE: u32 = 25;
/// How long a card tells what did not work.
pub const NOTICE: Duration = Duration::from_secs(15);

#[allow(clippy::large_enum_variant, reason = "one is told at a time, and never kept")]
pub enum CardEvent {
    /// Choose other keys for the ring.
    OtherKeys,
    /// The card has its place, and its picture belongs here; in pixels of the desktop.
    Stands(Area),
    Annotate(Work, PathBuf),
    /// Show the video in the window for finished recordings.
    Watch(PathBuf),
    /// Go on with a recording that can still be edited.
    Edit(PathBuf),
    /// The folder for pictures is to be chosen again.
    ChooseFolder,
    Closed,
}

/// A card in the corner.
pub trait Cornered: Render {
    fn floating(&self) -> &Rc<Floating>;
}

impl Cornered for PictureCard {
    fn floating(&self) -> &Rc<Floating> {
        &self.floating
    }
}

impl Cornered for NoticeCard {
    fn floating(&self) -> &Rc<Floating> {
        &self.floating
    }
}

impl Cornered for ReplayCard {
    fn floating(&self) -> &Rc<Floating> {
        &self.floating
    }
}

/// The card moves when one below it changes or goes, and tells the others when it goes itself.
pub fn follow_stack<T: Cornered>(cx: &mut Context<'_, T>) {
    let stack = Stack::of(cx);
    cx.observe(&stack, |_, _, cx| cx.notify()).detach();
    cx.on_release(|card, cx| card.floating().leave_corner(cx)).detach();
}

/// The picture as wide as the card and as high as its own shape asks for, so nothing is left empty around it. A very high
/// one ends as a square and a very flat one stays high enough to be seen; of these the middle is shown.
fn preview(picture: Arc<RenderImage>, room: (Pixels, Pixels)) -> Img {
    let size = shape(&picture, room);
    // else the picture would go on asking for the height of its own shape
    img(picture).w(size.width).h(size.height).aspect_ratio(size.width / size.height).object_fit(ObjectFit::Cover)
}

fn shape(picture: &RenderImage, (width, least): (Pixels, Pixels)) -> Size<Pixels> {
    let size = picture.size(0);
    #[allow(clippy::cast_precision_loss, reason = "a small picture has a few hundred pixels a side")]
    let shape = i32::from(size.height) as f32 / (i32::from(size.width) as f32).max(1.0);
    Size { width, height: (width * shape).min(width).max(least) }
}

fn small(label: &'static str, id: &'static str, icon: Icon) -> Button {
    Button::new(id, label).icon(icon).tone(Tone::Secondary).size(ButtonSize::Small)
}

/// A picture in the sizes a card needs. Making them takes a while.
pub struct CardPictures {
    /// As it was taken, for its way to the card.
    pub whole: Arc<RenderImage>,
    shown: Arc<RenderImage>,
    /// Beside the pointer when it is dragged out.
    small: Arc<Bitmap>,
}

impl CardPictures {
    pub fn of(work: &Work, writer: &dyn Writer) -> Self {
        let whole = arrodes_common::easel::render(work, writer);
        let shown = whole.fitted(WIDTH, HEIGHT);
        let small = Arc::new(shown.fitted(DRAGGED.0, DRAGGED.1));
        Self { whole: to_image(&whole), shown: to_image(&shown), small }
    }
}

/// The card after a picture.
pub struct PictureCard {
    studio: Entity<Studio>,
    work: Work,
    file: PathBuf,
    monitor: Monitor,
    floating: Rc<Floating>,
    picture: Arc<RenderImage>,
    small: Arc<Bitmap>,
    /// Where the picture was pressed, for as long as nothing has come of it.
    held: Option<Point<Pixels>>,
    /// Its picture is still on the way, so nothing of the card is seen yet.
    arriving: bool,
    /// Closes the card when its time is over; gone while the pointer is on it.
    leave: Option<Task<()>>,
    /// The pointer is on the card.
    near: bool,
}

impl EventEmitter<CardEvent> for PictureCard {}

impl PictureCard {
    #[allow(clippy::too_many_arguments, reason = "each is a thing of its own, and there is one caller")]
    pub fn new(
        studio: Entity<Studio>,
        work: Work,
        pictures: CardPictures,
        file: PathBuf,
        arriving: bool,
        monitor: Monitor,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        let CardPictures { shown: picture, small, .. } = pictures;
        let floating = Floating::in_corner(&system, monitor, cx);
        follow_stack(cx);
        let mut card = Self {
            studio,
            work,
            file,
            monitor,
            floating,
            picture,
            small,
            held: None,
            arriving,
            leave: None,
            near: false,
        };
        card.stay(false, cx);
        if arriving {
            Self::wait_for_place(cx);
        }
        cx.subscribe(&card.studio, |card: &mut Self, _, event: &StudioEvent, cx| {
            // it has done its work
            if matches!(event, StudioEvent::Dropped(paths) if paths.contains(&card.file)) {
                cx.emit(CardEvent::Closed);
            }
        })
        .detach();
        card
    }

    /// Tells where the picture goes as soon as the card has been measured. If the picture never comes, the card shows itself.
    fn wait_for_place(cx: &mut Context<'_, Self>) {
        cx.spawn(async move |card, cx| {
            for turn in 0..PATIENCE {
                cx.background_executor().timer(POLL).await;
                let told = card.update(cx, |card, cx| {
                    let place = card.floating.placed().filter(|_| card.arriving);
                    if let Some(place) = place.filter(|_| turn < PATIENCE - 1) {
                        cx.emit(CardEvent::Stands(card.picture_in(place, cx)));
                    } else if turn == PATIENCE - 1 {
                        card.arrive(cx);
                    }
                    card.arriving
                });
                if !told.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Where the picture lies when the card lies at `place`.
    fn picture_in(&self, place: Area, cx: &App) -> Area {
        let look = Look::of(cx);
        let line = physical(&self.monitor, look.border.default);
        let size = shape(&self.picture, (look.part.popover_width, look.part.shell_header));
        let (width, height) = (physical(&self.monitor, size.width), physical(&self.monitor, size.height));
        let (left, top) = (place.left + line, place.top + line);
        Area::between((left, top), (left + width, top + height))
    }

    pub fn arrive(&mut self, cx: &mut Context<'_, Self>) {
        self.arriving = false;
        self.stay(false, cx);
        cx.notify();
    }

    fn pull_picture(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let held = self.held.take().filter(|_| event.pressed_button == Some(MouseButton::Left));
        let Some(from) = held else { return };
        let way = event.position - from;
        if way.x.abs().max(way.y.abs()) < Look::of(cx).density.inset {
            self.held = Some(from);
            return;
        }
        let (paths, small) = (vec![self.file.clone()], Some(self.small.clone()));
        self.studio.update(cx, |studio, cx| studio.drag_out(paths, small, cx));
    }

    /// Whether the pointer is on the card: then it stays, and its time begins again when the pointer has left.
    fn stay(&mut self, stay: bool, cx: &mut Context<'_, Self>) {
        let seconds = self.studio.read(cx).settings().card_seconds;
        self.leave = (seconds > 0 && !stay).then(|| {
            cx.spawn(async move |card, cx| {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                let _ = card.update(cx, |_: &mut Self, cx| cx.emit(CardEvent::Closed));
            })
        });
    }
}

impl Render for PictureCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let words = studio.words();
        let monitor = self.monitor;
        let gap = physical(&monitor, look.density.region_gap);
        let shown = self.picture.clone();
        // a fast hand is off the picture before the first move is heard, so the press is remembered; elsewhere a drag moves
        // the card
        let take = cx.listener(|card, event: &MouseDownEvent, _, cx| {
            card.held = Some(event.position);
            cx.stop_propagation();
        });
        let picture = div().id("picture").debug_selector(|| "the picture".into()).cursor_grab();
        let picture = picture.on_mouse_down(MouseButton::Left, take);
        let pull = everywhere(change(cx, Self::pull_picture));
        let room = (look.part.popover_width, look.part.shell_header);
        let card = FloatingCard::new(words.picture_is_saved(), words.drag_or_paste())
            .framed()
            .media(move |corner| picture.child(preview(shown, room).rounded_t(corner)).into_any_element())
            .action(small(words.copy(), "copy", Icon::Copy).on_click(act(cx, |card: &mut Self, _, cx| {
                card.studio.update(cx, |studio, cx| studio.copy_work(&card.work, cx));
            })))
            .action(small(words.edit_it(), "annotate", Icon::Pen).on_click(act(cx, |card: &mut Self, _, cx| {
                cx.emit(CardEvent::Annotate(card.work.clone(), card.file.clone()));
            })))
            .action(small(words.folder(), "folder", Icon::Folder).on_click(act(cx, |card: &mut Self, _, cx| {
                card.studio.update(cx, |studio, cx| studio.reveal(&card.file, cx));
            })))
            .on_close(words.close_card(), act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::Closed)));
        let content = div()
            .id("card")
            .child(over(cx, |card: &mut Self, over, cx| {
                if card.near != over {
                    card.near = over;
                    card.stay(over, cx);
                }
            }))
            .p(look.border.default)
            .when(self.arriving, Styled::invisible)
            .child(pull)
            .child(card);
        let content = div().child(content);
        self.floating.hold_in_corner(content, gap)
    }
}

/// What a notice is about, and all that is said of it.
#[derive(Default)]
pub struct Told {
    pub title: String,
    pub lines: Vec<String>,
    /// Another folder would help.
    pub folder: bool,
    /// Other keys for the ring would help.
    pub keys: bool,
}

/// Tells what did not work, also when no window is open. It stays long enough to be read, longer than
/// the other cards, and for as long as the pointer is on it.
pub struct NoticeCard {
    studio: Entity<Studio>,
    told: Entity<Told>,
    monitor: Monitor,
    floating: Rc<Floating>,
    /// Closes the card when its time is over; gone while the pointer is on it.
    leave: Option<Task<()>>,
    /// The pointer is on the card.
    near: bool,
}

impl EventEmitter<CardEvent> for NoticeCard {}

impl NoticeCard {
    pub fn new(
        studio: Entity<Studio>,
        told: Entity<Told>,
        monitor: Monitor,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        keep_out(window, studio.read(cx).system());
        let system = studio.read(cx).system().clone();
        let floating = Floating::in_corner(&system, monitor, cx);
        follow_stack(cx);
        cx.observe(&told, |card: &mut Self, _, cx| {
            // something was added, and wants to be read as well
            card.stay(card.near, cx);
            cx.notify();
        })
        .detach();
        let mut card = Self { studio, told, monitor, floating, leave: None, near: false };
        card.stay(false, cx);
        card
    }

    fn stay(&mut self, stay: bool, cx: &mut Context<'_, Self>) {
        // who wants cards to stay until they are closed wants it of this one too
        let stays = stay || self.studio.read(cx).settings().card_seconds == 0;
        self.leave = (!stays).then(|| {
            cx.spawn(async move |card, cx| {
                cx.background_executor().timer(NOTICE).await;
                let _ = card.update(cx, |_: &mut Self, cx| cx.emit(CardEvent::Closed));
            })
        });
    }
}

impl Render for NoticeCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let words = studio.words();
        let monitor = self.monitor;
        let gap = physical(&monitor, look.density.region_gap);
        let told = self.told.read(cx);
        let (title, text, folder, keys) = (told.title.clone(), told.lines.join(". "), told.folder, told.keys);
        let card = FloatingCard::new(title, text)
            .framed()
            .on_close(words.close_card(), act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::Closed)));
        let card = if folder {
            let choose = act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::ChooseFolder));
            card.action(small(words.other_folder(), "other-folder", Icon::Folder).on_click(choose))
        } else if keys {
            let choose = act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::OtherKeys));
            card.action(small(words.other_keys(), "other-keys", Icon::Gear).on_click(choose))
        } else {
            card
        };
        let content = div()
            .id("notice")
            .child(over(cx, |card: &mut Self, over, cx| {
                if card.near != over {
                    card.near = over;
                    card.stay(over, cx);
                }
            }))
            .p(look.border.default)
            .child(card);
        let content = div().child(content);
        self.floating.hold_in_corner(content, gap)
    }
}

/// Where a video comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    Recorded,
    Moments,
    /// The app was cut off while it was recorded.
    Rescued,
}

/// A video a card tells of.
struct Saved {
    path: PathBuf,
    picture: Option<Arc<RenderImage>>,
    /// Beside the pointer when it is dragged out.
    small: Option<Arc<Bitmap>>,
    /// Its length, as a person reads it.
    length: String,
    /// The same in whole seconds: less than what is kept when that has only just begun.
    seconds: Option<u64>,
}

/// The card after a video.
pub struct ReplayCard {
    studio: Entity<Studio>,
    monitor: Monitor,
    floating: Rc<Floating>,
    made: Made,
    /// What was saved last; the card is there for it.
    saved: Option<Saved>,
    /// Where the picture was pressed, for as long as nothing has come of it.
    held: Option<Point<Pixels>>,
    /// Closes the card when its time is over; gone while something keeps it.
    leave: Option<Task<()>>,
    /// The pointer is on the card.
    near: bool,
}

impl EventEmitter<CardEvent> for ReplayCard {}

impl ReplayCard {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |card: &mut Self, _, event: &StudioEvent, cx| {
            if let StudioEvent::ReplaySaved(path) = event {
                card.show(path.clone(), Made::Moments, cx);
            }
            cx.notify();
        })
        .detach();
        keep_out(window, studio.read(cx).system());
        let system = studio.read(cx).system().clone();
        let floating = Floating::in_corner(&system, monitor, cx);
        follow_stack(cx);
        cx.subscribe(&studio, |card: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::ExportChanged) {
                card.stay(card.near, cx);
                cx.notify();
            }
        })
        .detach();
        Self { studio, monitor, floating, made: Made::Recorded, saved: None, held: None, leave: None, near: false }
    }

    /// It goes as the card of a picture does, but not while its GIF is being made, and never with a recording that was rescued: that
    /// is still to be decided.
    fn stay(&mut self, stay: bool, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let seconds = studio.settings().card_seconds;
        let works = self.saved.as_ref().and_then(|saved| studio.exporting(&saved.path));
        let stays = stay || seconds == 0 || self.made == Made::Rescued || matches!(works, Some(Export::Running { .. }));
        self.leave = (!stays).then(|| {
            cx.spawn(async move |card, cx| {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                let _ = card.update(cx, |_: &mut Self, cx| cx.emit(CardEvent::Closed));
            })
        });
    }

    pub fn show(&mut self, path: PathBuf, made: Made, cx: &mut Context<'_, Self>) {
        self.made = made;
        self.saved =
            Some(Saved { path: path.clone(), picture: None, small: None, length: String::new(), seconds: None });
        self.stay(self.near, cx);
        if is_gif(&path) {
            self.show_gif(path, cx);
            return;
        }
        let card = cx.weak_entity();
        // a recording that can still be edited is a folder, and its picture is in the file of the screen
        let film = if path.extension().is_some() { path.clone() } else { path.join(SCREEN) };
        self.studio.update(cx, |studio, cx| {
            studio.read_film(film, 1, HEIGHT, cx, move |_, read, cx| {
                let Some((film, pictures)) = read else { return };
                let small = pictures.first().map(|picture| Arc::new(picture.fitted(DRAGGED.0, DRAGGED.1)));
                let seconds = Some(film.length.as_secs());
                let (picture, length) = (pictures.first().map(to_image), clock(film.length));
                let _ = card.update(cx, |card, cx| {
                    card.saved = Some(Saved { path, picture, small, length, seconds });
                    cx.notify();
                });
            });
        });
    }

    /// A GIF is a picture to everything but the eye.
    fn show_gif(&self, path: PathBuf, cx: &Context<'_, Self>) {
        let (files, file) = (self.studio.read(cx).system().files.clone(), path.clone());
        let reading = cx.background_executor().spawn(async move { files.load_picture(&file) });
        cx.spawn(async move |card, cx| {
            let Ok(picture) = reading.await else { return };
            let small = Arc::new(picture.fitted(DRAGGED.0, DRAGGED.1));
            let height = HEIGHT.min(picture.height());
            let picture = Some(to_image(&picture.fitted(u32::MAX, height)));
            let _ = card.update(cx, |card, cx| {
                card.saved = Some(Saved { path, picture, small: Some(small), length: "GIF".to_owned(), seconds: None });
                cx.notify();
            });
        })
        .detach();
    }

    fn pull_video(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let held = self.held.take().filter(|_| event.pressed_button == Some(MouseButton::Left));
        let Some((from, saved)) = held.zip(self.saved.as_ref()) else { return };
        let way = event.position - from;
        if way.x.abs().max(way.y.abs()) < Look::of(cx).density.inset {
            self.held = Some(from);
            return;
        }
        let (paths, small) = (vec![saved.path.clone()], saved.small.clone());
        self.studio.update(cx, |studio, cx| studio.drag_out(paths, small, cx));
    }

    /// What can be done with the video, one button for each.
    fn deeds(&self, saved: &Saved, words: Words, cx: &Context<'_, Self>) -> Vec<Button> {
        let project = saved.path.extension().is_none();
        let path = saved.path.clone();
        let copy = act(cx, move |card: &mut Self, _, cx| {
            let paths = vec![path.clone()];
            card.studio.update(cx, |studio, cx| studio.copy_files(paths, cx, |_, _| {}));
        });
        let path = saved.path.clone();
        let watch = act(cx, move |_: &mut Self, _, cx| cx.emit(CardEvent::Watch(path.clone())));
        let path = saved.path.clone();
        let edit = act(cx, move |_: &mut Self, _, cx| cx.emit(CardEvent::Edit(path.clone())));
        let path = saved.path.clone();
        let show = act(cx, move |card: &mut Self, _, cx| {
            card.studio.update(cx, |studio, cx| studio.reveal(&path, cx));
        });
        let path = saved.path.clone();
        let throw = act(cx, move |card: &mut Self, _, cx| {
            let paths = vec![path.clone()];
            card.studio.update(cx, |studio, cx| studio.discard(paths, cx));
            cx.emit(CardEvent::Closed);
        });
        match (self.made, project) {
            (Made::Rescued, true) => vec![
                small(words.edit_it(), "edit", Icon::Cut).on_click(edit),
                small(words.throw_away_recording(), "throw", Icon::Trash).on_click(throw),
            ],
            (Made::Rescued, false) => vec![
                small(words.watch(), "watch", Icon::Play).on_click(watch),
                small(words.throw_away_recording(), "throw", Icon::Trash).on_click(throw),
            ],
            _ => vec![
                small(words.copy(), "copy", Icon::Copy).on_click(copy),
                small(if is_gif(&saved.path) { words.watch() } else { words.watch_and_trim() }, "watch", Icon::Play)
                    .on_click(watch),
                small(words.folder(), "folder", Icon::Folder).on_click(show),
            ],
        }
    }
}

impl Render for ReplayCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, seconds) = (studio.words(), studio.settings().replay_seconds);
        let monitor = self.monitor;
        let gap = physical(&monitor, look.density.region_gap);
        let room = (look.part.popover_width, look.part.shell_header);
        let saved = self.saved.as_ref().map(|saved| {
            let (title, detail) = match self.made {
                Made::Recorded => {
                    let detail = match studio.exporting(&saved.path) {
                        Some(Export::Running { part, .. }) => words.making_the_gif(part * 100.0),
                        _ => words.drag_or_paste().to_owned(),
                    };
                    (words.video_saved().to_owned(), detail)
                }
                Made::Moments => (
                    words.saved_moments(saved.seconds.unwrap_or(seconds).min(seconds)),
                    words.drag_or_paste().to_owned(),
                ),
                Made::Rescued => (words.recording_rescued().to_owned(), words.recording_rescued_detail().to_owned()),
            };
            let mut card = FloatingCard::new(title, detail)
                .framed()
                .on_close(words.hide_this(), act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::Closed)));
            for deed in self.deeds(saved, words, cx) {
                card = card.action(deed);
            }
            let Some(picture) = saved.picture.clone() else { return card };
            // elsewhere a drag moves the card, so the press on the picture is kept
            let take = cx.listener(|card, event: &MouseDownEvent, _, cx| {
                card.held = Some(event.position);
                cx.stop_propagation();
            });
            let shown = div().id("video").debug_selector(|| "the video".into()).relative().cursor_grab();
            let shown = shown.on_mouse_down(MouseButton::Left, take);
            let (inset, length) = (look.density.inset, saved.length.clone());
            card.media(move |corner| {
                let length = div().absolute().right(inset).bottom(inset).child(Badge::new(length).small());
                shown.child(preview(picture, room).rounded_t(corner)).child(length).into_any_element()
            })
        });
        let pull = everywhere(change(cx, Self::pull_video));
        let near = over(cx, |card: &mut Self, over, cx| {
            if card.near != over {
                card.near = over;
                card.stay(over, cx);
            }
        });
        let content = div().p(look.border.default).child(pull).child(near).children(saved);
        self.floating.hold_in_corner(content, gap)
    }
}
