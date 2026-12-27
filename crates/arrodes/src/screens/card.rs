//! The cards in the corner of the screen: what was just captured, and the last moments.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{Button, ButtonSize, FloatingCard, Icon, Look, Segmented, Tone};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::markup::Document;
use arrodes_core::port::{Letters, Monitor, POLL};
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{
    div, img, prelude::FluentBuilder, App, Context, Entity, EventEmitter, Img, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, ParentElement, Pixels, Point, Render, RenderImage, Size,
    StatefulInteractiveElement, Styled, StyledImage, Task, Window,
};

use super::place::physical;
use super::stack::Stack;
use super::support::{act, change, everywhere, keep_out, to_image, Floating};
use super::thumbs::DRAGGED;
use crate::studio::{Purpose, Studio, StudioEvent};

/// Pixels of the picture on a card: enough for a monitor at 200%.
const WIDTH: u32 = 720;
const HEIGHT: u32 = 450;
/// How often a card looks whether its picture has come, before it shows itself without it: about a second.
const PATIENCE: u32 = 25;
/// How long a card tells what did not work.
const NOTICE: Duration = Duration::from_secs(15);
/// The lengths the replay offers, in seconds.
const LENGTHS: [u64; 3] = [15, 30, 60];

pub enum CardEvent {
    /// The card has its place, and its picture belongs here; in pixels of the desktop.
    Stands(Area),
    Annotate(Document, PathBuf),
    Merge(Document),
    /// Show the video in the window for finished recordings.
    Watch(PathBuf),
    /// The folder for pictures is to be chosen again.
    ChooseFolder,
    Closed,
}

/// A card in the corner.
trait Cornered: Render {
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
fn follow_stack<T: Cornered>(cx: &mut Context<'_, T>) {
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
    pub fn of(document: &Document, letters: &dyn Letters) -> Self {
        let whole = document.render(letters);
        let shown = whole.fitted(WIDTH, HEIGHT);
        let small = Arc::new(shown.fitted(DRAGGED.0, DRAGGED.1));
        Self { whole: to_image(&whole), shown: to_image(&shown), small }
    }
}

/// The card after a picture.
pub struct PictureCard {
    studio: Entity<Studio>,
    document: Document,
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
}

impl EventEmitter<CardEvent> for PictureCard {}

impl PictureCard {
    #[allow(clippy::too_many_arguments, reason = "each is a thing of its own, and there is one caller")]
    pub fn new(
        studio: Entity<Studio>,
        document: Document,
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
        let mut card =
            Self { studio, document, file, monitor, floating, picture, small, held: None, arriving, leave: None };
        card.stay(false, cx);
        if arriving {
            card.wait_for_place(cx);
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
    fn wait_for_place(&self, cx: &mut Context<'_, Self>) {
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
        let card = FloatingCard::new(words.copied_and_saved(), words.drag_or_paste())
            .framed()
            .media(move |corner| picture.child(preview(shown, room).rounded_t(corner)).into_any_element())
            .action(small(words.annotate(), "annotate", Icon::Arrow).on_click(act(cx, |card: &mut Self, _, cx| {
                cx.emit(CardEvent::Annotate(card.document.clone(), card.file.clone()));
            })))
            .action(small(words.join(), "merge", Icon::Merge).on_click(act(cx, |card: &mut Self, _, cx| {
                cx.emit(CardEvent::Merge(card.document.clone()));
            })))
            .action(small(words.folder(), "folder", Icon::Folder).on_click(act(cx, |card: &mut Self, _, cx| {
                card.studio.update(cx, |studio, cx| studio.reveal(&card.file, cx));
            })))
            .on_close(words.close_card(), act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::Closed)));
        let content = div()
            .id("card")
            .on_hover(cx.listener(|card, over: &bool, _, cx| card.stay(*over, cx)))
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
            card.stay(false, cx);
            cx.notify();
        })
        .detach();
        let mut card = Self { studio, told, monitor, floating, leave: None };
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
        let (title, text, folder) = (told.title.clone(), told.lines.join(". "), told.folder);
        let card = FloatingCard::new(title, text)
            .framed()
            .on_close(words.close_card(), act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::Closed)));
        let card = if folder {
            let choose = act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::ChooseFolder));
            card.action(small(words.other_folder(), "other-folder", Icon::Folder).on_click(choose))
        } else {
            card
        };
        let content = div()
            .id("notice")
            .on_hover(cx.listener(|card, over: &bool, _, cx| card.stay(*over, cx)))
            .p(look.border.default)
            .child(card);
        let content = div().child(content);
        self.floating.hold_in_corner(content, gap)
    }
}

/// The card of the last moments: how long they are kept, and saving them.
pub struct ReplayCard {
    studio: Entity<Studio>,
    monitor: Monitor,
    floating: Rc<Floating>,
    /// What was saved last.
    saved: Option<(PathBuf, Option<Arc<RenderImage>>)>,
}

impl EventEmitter<CardEvent> for ReplayCard {}

impl ReplayCard {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |card: &mut Self, _, event: &StudioEvent, cx| {
            if let StudioEvent::ReplaySaved(path) = event {
                card.show(path.clone(), cx);
            }
            cx.notify();
        })
        .detach();
        keep_out(window, studio.read(cx).system());
        let system = studio.read(cx).system().clone();
        let floating = Floating::in_corner(&system, monitor, cx);
        follow_stack(cx);
        Self { studio, monitor, floating, saved: None }
    }

    pub fn show(&mut self, path: PathBuf, cx: &mut Context<'_, Self>) {
        self.saved = Some((path.clone(), None));
        let card = cx.weak_entity();
        self.studio.update(cx, |studio, cx| {
            studio.read_film(path.clone(), 1, HEIGHT, cx, move |_, read, cx| {
                let picture = read.and_then(|(_, pictures)| pictures.first().map(to_image));
                let _ = card.update(cx, |card, cx| {
                    card.saved = Some((path, picture));
                    cx.notify();
                });
            });
        });
    }
}

impl Render for ReplayCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, on, seconds) = (studio.words(), studio.settings().replay, studio.settings().replay_seconds);
        let monitor = self.monitor;
        let (ready, hotkey) = (studio.keeps_replay(), hotkey_text(studio.settings().hotkeys.get(Deed::Replay)));
        let gap = physical(&monitor, look.density.region_gap);
        let room = (look.part.popover_width, look.part.shell_header);
        let saved = self.saved.as_ref().map(|(_, picture)| {
            let card = FloatingCard::new(words.saved_moments(seconds), words.in_videos())
                .framed()
                .action(small(words.watch_and_trim(), "watch", Icon::Play).on_click(act(
                    cx,
                    |card: &mut Self, _, cx| {
                        if let Some((path, _)) = &card.saved {
                            cx.emit(CardEvent::Watch(path.clone()));
                        }
                    },
                )))
                .action(small(words.folder(), "folder", Icon::Folder).on_click(act(cx, |card: &mut Self, _, cx| {
                    if let Some((path, _)) = &card.saved {
                        card.studio.update(cx, |studio, cx| studio.reveal(path, cx));
                    }
                })))
                .on_close(
                    words.hide_this(),
                    act(cx, |card: &mut Self, _, cx| {
                        card.saved = None;
                        cx.notify();
                    }),
                );
            match picture {
                Some(picture) => {
                    let picture = picture.clone();
                    card.media(move |corner| preview(picture, room).rounded_t(corner).into_any_element())
                }
                None => card,
            }
        });
        let status = match studio.kept() {
            Some(kept) if on && kept < seconds => words.kept_so_far(kept),
            _ if on => words.keeping_moments(seconds),
            _ => words.keeping_is_off().to_owned(),
        };
        let chosen = LENGTHS.iter().position(|length| *length == seconds).unwrap_or(1);
        let monitors = studio.system().screen.monitors();
        let kept = studio.replay_place().map(|(_, area)| area);
        // the names of three screens find no room in a card; then the others are chosen on the screen itself
        let monitors: Vec<Monitor> = if monitors.len() > 2 {
            monitors.into_iter().filter(|monitor| monitor.primary).collect()
        } else {
            monitors
        };
        let place = monitors.iter().position(|monitor| Some(monitor.area) == kept).unwrap_or(monitors.len());
        let few = studio.system().screen.monitors().len() <= 2;
        let names: Vec<String> = if few {
            (1..=monitors.len()).map(|n| words.monitor_number(n)).chain([words.region().to_owned()]).collect()
        } else {
            vec![words.main_screen().to_owned(), words.choose_place().to_owned()]
        };
        let places = Segmented::new(
            "place",
            names,
            place,
            change(cx, move |card: &mut Self, chosen: &usize, _, cx| {
                let area = monitors.get(*chosen).map(|monitor| monitor.area);
                card.studio.update(cx, |studio, cx| match area {
                    Some(area) => studio.change_settings(|settings| settings.replay_area = Some(area.into()), cx),
                    None => studio.begin(Purpose::Moments, cx),
                });
            }),
        );
        let keep = FloatingCard::new(status, words.replay_hint(&hotkey))
            .framed()
            .child(places.fill())
            .child(
                Segmented::new(
                    "length",
                    LENGTHS.map(|length| words.seconds(length)),
                    chosen,
                    change(cx, |card: &mut Self, chosen: &usize, _, cx| {
                        card.studio.update(cx, |studio, cx| {
                            studio.change_settings(|settings| settings.replay_seconds = LENGTHS[*chosen], cx);
                        });
                    }),
                )
                .fill(),
            )
            .action(
                Button::new("save", words.save_moments(seconds))
                    .icon(Icon::Download)
                    .size(ButtonSize::Small)
                    .disabled(!ready)
                    .on_click(act(cx, |card: &mut Self, _, cx| {
                        card.studio.update(cx, Studio::save_replay);
                    })),
            )
            .action(
                Button::new("switch", if on { words.turn_off() } else { words.turn_on() })
                    .tone(Tone::Secondary)
                    .size(ButtonSize::Small)
                    .on_click(act(cx, |card: &mut Self, _, cx| {
                        card.studio.update(cx, |studio, cx| {
                            studio.change_settings(|settings| settings.replay = !settings.replay, cx);
                        });
                    })),
            )
            .on_close(words.close_card(), act(cx, |_: &mut Self, _, cx| cx.emit(CardEvent::Closed)));
        let content = div().flex().flex_col().gap(look.density.stack_gap).p(look.border.default);
        let content = content.children(saved).child(keep);
        self.floating.hold_in_corner(content, gap)
    }
}
