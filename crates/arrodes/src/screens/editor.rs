//! Editing a recording before it becomes a video. The parts of the recording are never changed: what is done with them is kept in
//! its folder as the person goes, and every picture shown here is made the way it will be in the video.

mod export;
mod film;
mod head;
mod lanes;
mod side;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use allied_gpui::{Icon, WindowFrame};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::export::Choice;
use arrodes_core::port::{Films, POLL};
use arrodes_core::project::{
    Clip, Edit, Event, FacePart, Happening, Project, Stretch, CAMERA, EVENTS, MICROPHONE, SYSTEM,
};
use arrodes_core::timeline::{Caught, Grip, Sight};
use gpui_kit::component::input::{InputEvent, InputState, SelectAll};
use gpui_kit::{
    canvas, div, App, AppContext, AsyncApp, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    RenderImage, ScrollHandle, Styled, Subscription, Task, WeakEntity, Window,
};
use kurbo::Rect;

use super::support::{everywhere, to_image, Titled};
use crate::studio::{Export, Studio, StudioEvent};
use crate::words::Words;

/// How high the picture in the window is made, in pixels.
const HEIGHT: u32 = 720;
/// The small pictures on the strip of the screen.
const STRIP: u32 = 24;
/// So many are made before somebody else has a turn, as the picture of the moment that is looked at.
const AT_ONCE: usize = 2;
/// How often a tab that is not seen asks whether it is by now.
const AGAIN: Duration = POLL.saturating_mul(5);
/// Every how manyth of them is made first.
const STEP: u32 = 4;
const STRIP_HEIGHT: u32 = 72;
/// From one picture to the next while it plays.
const TURN: Duration = POLL;
/// Changes are written after a short rest, not at every step of a drag.
const REST: Duration = POLL.saturating_mul(10);
/// The bars that show how loud it is.
const BARS: usize = 120;
/// The shapes the picture can be cut to; the first is free.
const RATIOS: [Option<f64>; 5] = [None, Some(16.0 / 9.0), Some(4.0 / 3.0), Some(1.0), Some(9.0 / 16.0)];

pub enum EditorEvent {
    Closed,
    /// The finished video is to be watched.
    Watch(PathBuf),
    /// Another recording or video is to be edited beside this one.
    Open(PathBuf),
}

/// What is chosen on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    Clip(usize),
    Zoom(usize),
    Veil(usize),
    Face(usize),
    Text(usize),
}

/// What holds for the whole video, in four groups; the panel shows one while no block is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Back,
    Camera,
    Mouse,
    Sound,
}

const GROUPS: [Group; 4] = [Group::Back, Group::Camera, Group::Mouse, Group::Sound];

impl Group {
    fn name(self, words: Words) -> &'static str {
        match self {
            Self::Back => words.background(),
            Self::Camera => words.webcam(),
            Self::Mouse => words.mouse_and_keys(),
            Self::Sound => words.sound(),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Back => Icon::Image,
            Self::Camera => Icon::VideoCamera,
            Self::Mouse => Icon::Pointer,
            Self::Sound => Icon::Sound,
        }
    }
}

/// The field with the words of the chosen text.
struct Letters {
    text: usize,
    field: Entity<InputState>,
    _follow: Subscription,
}

/// What the mouse holds.
#[derive(Debug, Clone, Copy)]
enum Hold {
    /// The red line.
    Line,
    /// A block, by one end or as a whole: its stretch of the recording and its place on the timeline when it was taken hold of.
    Block { chosen: Chosen, grip: Grip, origin: Stretch, from: (f32, f32) },
    /// A hidden place: which handle, where it was taken hold of, and the place then in pixels of the recording.
    Spot { veil: usize, side: Option<usize>, from: Point<Pixels>, before: Rect },
    /// The place a zoom looks at, and where that was then.
    Look { zoom: usize, from: Point<Pixels>, before: (f64, f64) },
    /// A text in the picture, and where its middle was then.
    Words { text: usize, from: Point<Pixels>, before: (f64, f64) },
    /// The frame of the crop: which handle, where it was taken hold of, and the frame then.
    Frame { side: Option<usize>, from: Point<Pixels>, before: Rect },
    /// Another part of the picture is drawn, from there on.
    NewFrame { from: Point<Pixels> },
}

/// A part of the video that is carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Carried {
    clip: usize,
    /// Where it is drawn: it follows the pointer.
    from: u64,
    /// Its place among the others when it is let go.
    place: usize,
}

/// The recording, once it was read.
struct Film {
    project: Project,
    events: Vec<Event>,
    has_camera: bool,
    /// How many bytes the recording takes: what an export will take can be told from it.
    bytes: u64,
    /// Small pictures of the recording, each with its moment there: what was cut and moved finds its own.
    strip: Vec<(u64, Arc<RenderImage>)>,
    microphone: Vec<f32>,
    system: Vec<f32>,
}

#[allow(clippy::struct_excessive_bools, reason = "each is a switch of its own in the window")]
pub struct EditorScreen {
    studio: Entity<Studio>,
    folder: PathBuf,
    film: Option<Film>,
    /// It could not be read.
    broken: bool,
    /// The moment of the video that is seen, in milliseconds.
    at: u64,
    playing: Option<(Instant, u64)>,
    /// What is heard while it plays; it ends when this goes.
    sound: Option<Box<dyn Send>>,
    picture: Option<Arc<RenderImage>>,
    /// Its tab is the one that is seen. Only then pictures of it are made: one video is held open at a time, and several that take turns at
    /// that would all wait for each other.
    seen: bool,
    gone: Vec<Arc<RenderImage>>,
    /// A picture is being made; whether another one is wanted after it.
    making: Option<bool>,
    chosen: Option<Chosen>,
    group: Group,
    letters: Option<Letters>,
    /// The menu of the file is open.
    filing: bool,
    hold: Option<Hold>,
    past: Vec<Edit>,
    ahead: Vec<Edit>,
    /// The frame that is being pulled before it is agreed to, in pixels of the recording, and its fixed shape.
    crop: Option<Rect>,
    ratio: usize,
    /// Where the picture and the timeline are in the window.
    room: Bounds<Pixels>,
    lanes: Bounds<Pixels>,
    /// The picture, the tools and the rows, left of the panel.
    column: Bounds<Pixels>,
    /// How far the rows are scrolled, and the row that has just got something.
    rows: ScrollHandle,
    added: Cell<Option<Icon>>,
    /// The piece of the video the timeline shows.
    sight: Sight,
    /// The timeline shows all of the video, however long that becomes.
    whole: bool,
    /// A text was just added, and is to be written at once.
    writes: bool,
    /// Where the dragged end stands, for the line through all rows.
    guide: Option<Caught>,
    /// A part of the video on its way to another place.
    carried: Option<Carried>,
    /// It was put back before the button was let go: the rest of the drag does nothing.
    put_back: bool,
    /// While the page for the export is shown: what the file is to be.
    exporting: Option<Choice>,
    /// Learns how large the file gets, for as long as somebody wants to know.
    trial: Option<super::trial::Trial>,
    /// Another folder than the usual one, for the videos of this recording.
    into: Option<PathBuf>,
    /// The running export is one of this recording.
    sent: bool,
    save: Option<Task<()>>,
    focus: FocusHandle,
    _turn: Task<()>,
}

impl EventEmitter<EditorEvent> for EditorScreen {}

impl EditorScreen {
    /// The tab is closed: all its pictures, for the window to forget them.
    pub fn let_pictures_go(&mut self) -> Vec<Arc<RenderImage>> {
        let strip = self.film.as_mut().map_or_default(|film| std::mem::take(&mut film.strip));
        let shown = std::mem::take(&mut self.gone).into_iter().chain(self.picture.take());
        shown.chain(strip.into_iter().map(|(_, picture)| picture)).collect()
    }

    pub fn new(studio: Entity<Studio>, folder: PathBuf, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::ExportChanged | StudioEvent::SettingsChanged) {
                screen.follow_export(cx);
                cx.notify();
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let turn = cx.spawn(async move |screen, cx| loop {
            cx.background_executor().timer(TURN).await;
            if screen.update(cx, Self::play_on).is_err() {
                break;
            }
        });
        let screen = Self {
            studio,
            folder,
            film: None,
            broken: false,
            at: 0,
            playing: None,
            sound: None,
            picture: None,
            seen: true,
            gone: Vec::new(),
            making: None,
            chosen: None,
            group: Group::Camera,
            letters: None,
            filing: false,
            hold: None,
            sight: Sight::whole(1),
            whole: true,
            writes: false,
            guide: None,
            carried: None,
            put_back: false,
            past: Vec::new(),
            ahead: Vec::new(),
            crop: None,
            ratio: 0,
            room: Bounds::default(),
            lanes: Bounds::default(),
            column: Bounds::default(),
            rows: ScrollHandle::new(),
            added: Cell::default(),
            exporting: None,
            trial: None,
            into: None,
            sent: false,
            save: None,
            focus,
            _turn: turn,
        };
        screen.read(cx);
        screen
    }

    /// Reads the recording: the project first, so that there is something to see, then what takes longer.
    fn read(&self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let (library, films) = (studio.system().library.clone(), studio.system().films.clone());
        let settings = studio.settings().clone();
        let (face, keys, clicks) = (settings.face, settings.keys, settings.clicks);
        let stands = (settings.keys_look, settings.keys_place, settings.keys_at);
        let large = (settings.keys_size, settings.keys_percent);
        let folder = self.folder.clone();
        let job = cx.background_executor().spawn(async move {
            let text = library.read_text(&Project::file(&folder)).ok()?;
            let mut project = Project::from_text(&text)?;
            let has_camera = library.size(&folder.join(CAMERA)) > 0;
            let untouched = Edit { clips: project.edit.clips.clone(), ..Edit::default() };
            if project.source.is_none() && project.edit == untouched {
                // the first time: keys and clicks as they were set while it was recorded
                (project.edit.keys, project.edit.clicks) = (keys, clicks);
                (project.edit.keys_look, project.edit.keys_place, project.edit.keys_at) = stands;
                (project.edit.keys_size, project.edit.keys_percent) = large;
            }
            if has_camera && project.edit.faces.is_empty() {
                // the first time: the face stands where it stood while it was recorded
                let along = |thousandths: u32| f64::from(thousandths) / 1000.0;
                project.edit.face_look = face.look;
                project.edit.faces.push(FacePart {
                    when: Stretch { from: 0, to: project.length },
                    shown: true,
                    middle: (along(face.across), along(face.down)),
                    width: along(face.width),
                });
            }
            let events = library.read_text(&folder.join(EVENTS)).map_or_default(|text| Event::read_all(&text));
            let bytes = library.size(&project.screen(&folder))
                + if project.source.is_some() { 0 } else { library.size(&folder.join(SYSTEM)) };
            Some(Film {
                project,
                events,
                has_camera,
                bytes,
                strip: Vec::new(),
                microphone: Vec::new(),
                system: Vec::new(),
            })
        });
        let folder = self.folder.clone();
        cx.spawn(async move |screen, cx| {
            let film = job.await;
            let known = film.as_ref().map(|film| film.project.clone());
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                (screen.broken, screen.film) = (film.is_none(), film);
                screen.sight = Sight::whole(screen.length());
                if !screen.film.as_ref().is_some_and(|film| film.has_camera) {
                    screen.group = Group::Back;
                }
                screen.show(cx);
                cx.notify();
            });
            let Some(project) = known else { return };
            let (ears, heard, of) = (films.clone(), folder.clone(), project.clone());
            let loud = cx.background_executor().spawn(async move {
                let loud = |path: &Path| ears.loudness(path, BARS).unwrap_or_default();
                (loud(&heard.join(MICROPHONE)), loud(&of.system(&heard)))
            });
            let told = screen.clone();
            cx.spawn(async move |cx| {
                let heard = loud.await;
                let _ = told.update(cx, |screen: &mut Self, cx| {
                    if let Some(film) = screen.film.as_mut() {
                        (film.microphone, film.system) = heard;
                    }
                    cx.notify();
                });
            })
            .detach();
            Self::read_strip(screen, films, folder, project, cx).await;
        })
        .detach();
    }

    /// The small pictures of the whole recording, as they are made.
    async fn read_strip(
        screen: WeakEntity<Self>,
        films: Arc<dyn Films>,
        folder: PathBuf,
        project: Project,
        cx: &mut AsyncApp,
    ) {
        let length = project.length;
        let all = Clip { source: Stretch { from: 0, to: length }, speed: 1.0 };
        let whole = Edit { clips: vec![all], ..project.edit.clone() };
        let project = Project { edit: whole, ..project };
        // a few pictures over the whole length first, and then those between them
        let order = (0..STRIP).filter(|i| i % STEP == 0).chain((0..STRIP).filter(|i| i % STEP != 0));
        let order: Vec<u32> = order.collect();
        let begun = Instant::now();
        for some in order.chunks(AT_ONCE) {
            // the others wait until somebody turns to them
            loop {
                match screen.read_with(cx, |screen: &Self, _| screen.seen) {
                    Ok(true) => break,
                    Ok(false) => cx.background_executor().timer(AGAIN).await,
                    Err(_) => return,
                }
            }
            let (films, folder, project, some) = (films.clone(), folder.clone(), project.clone(), some.to_vec());
            let made = cx.background_executor().spawn(async move {
                let made = some.into_iter().filter_map(|i| {
                    // the middle of the stretch each of them stands for
                    let at = length * (2 * u64::from(i) + 1) / (2 * u64::from(STRIP));
                    let time = arrodes_core::project::time(at);
                    Some((at, films.edited_picture(&folder, &project, time, STRIP_HEIGHT).ok()?))
                });
                made.collect::<Vec<(u64, Bitmap)>>()
            });
            let made = made.await;
            tracing::debug!(count = made.len(), after = ?begun.elapsed(), "pictures of the strip");
            let there = screen.update(cx, |screen: &mut Self, cx| {
                if let Some(film) = screen.film.as_mut() {
                    film.strip.extend(made.iter().map(|(at, picture)| (*at, to_image(picture))));
                }
                cx.notify();
            });
            if there.is_err() {
                return;
            }
        }
    }

    // ---- what is seen ----

    /// Makes the picture of this moment, one at a time: a fast hand asks for more than can be made.
    fn show(&mut self, cx: &mut Context<'_, Self>) {
        if !self.seen {
            return;
        }
        if let Some(again) = self.making.as_mut() {
            *again = true;
            return;
        }
        let Some(film) = &self.film else { return };
        let mut project = film.project.clone();
        if self.crop.is_some() {
            // the whole of it is seen while its frame is pulled
            project.edit.cut = None;
        }
        if self.shows_recording() {
            // a frame on the picture has to lie where it lies in the recording
            project.edit.zooms.clear();
            project.edit.backing = None;
        }
        let films = self.studio.read(cx).system().films.clone();
        let (folder, at) = (self.folder.clone(), arrodes_core::project::time(self.at));
        self.making = Some(false);
        let job = cx.background_executor().spawn(async move { films.edited_picture(&folder, &project, at, HEIGHT) });
        cx.spawn(async move |screen, cx| {
            let picture = job.await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                match picture {
                    Ok(picture) => screen.gone.extend(screen.picture.replace(to_image(&picture))),
                    Err(error) => {
                        // asked again at every turn it would only keep the machine busy
                        tracing::warn!("a picture of the editor: {error}");
                        (screen.playing, screen.sound, screen.broken) = (None, None, true);
                        screen.making = None;
                    }
                }
                if screen.making.take() == Some(true) {
                    screen.show(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn length(&self) -> u64 {
        self.film.as_ref().map_or(0, |film| film.project.edit.length())
    }

    fn seek(&mut self, at: u64, cx: &mut Context<'_, Self>) {
        self.at = at.min(self.length().saturating_sub(1));
        if self.hold.is_none() {
            self.sight = self.sight.follow(self.at, self.length());
        }
        if let Some((_, from)) = self.playing.as_mut() {
            *from = self.at;
            self.playing = Some((Instant::now(), self.at));
            self.sound = None;
            // while the line is dragged it would only stutter
            if self.hold.is_none() {
                self.play_sound(cx);
            }
        }
        self.show(cx);
        cx.notify();
    }

    fn play_on(&mut self, cx: &mut Context<'_, Self>) {
        let Some((since, from)) = self.playing else { return };
        let at = from + arrodes_core::project::millis(since.elapsed());
        if at >= self.length() {
            (self.playing, self.sound) = (None, None);
            self.at = self.length().saturating_sub(1);
        } else {
            self.at = at;
            self.sight = self.sight.follow(at, self.length());
        }
        self.show(cx);
        cx.notify();
    }

    fn toggle_play(&mut self, cx: &mut Context<'_, Self>) {
        self.playing = if self.playing.is_some() {
            None
        } else {
            // at its end it begins again
            if self.at + 100 >= self.length() {
                self.at = 0;
            }
            Some((Instant::now(), self.at))
        };
        self.play_sound(cx);
        cx.notify();
    }

    /// Lets what is seen be heard, from this moment on; silent when nothing plays.
    fn play_sound(&mut self, cx: &mut Context<'_, Self>) {
        self.sound = None;
        if let (Some(film), true) = (&self.film, self.playing.is_some()) {
            let films = &self.studio.read(cx).system().films;
            self.sound = Some(films.play(&self.folder, &film.project, arrodes_core::project::time(self.at)));
        }
    }

    // ---- changes ----

    /// Keeps the way back before something is changed.
    fn step(&mut self) {
        if let Some(film) = &self.film {
            if self.past.last() != Some(&film.project.edit) {
                self.past.push(film.project.edit.clone());
            }
            self.ahead.clear();
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Edit), cx: &mut Context<'_, Self>) {
        self.step();
        self.change_on(change, cx);
    }

    /// The same without a new step, as while something is dragged.
    fn change_on(&mut self, change: impl FnOnce(&mut Edit), cx: &mut Context<'_, Self>) {
        let Some(film) = self.film.as_mut() else { return };
        change(&mut film.project.edit);
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<'_, Self>) {
        self.at = self.at.min(self.length().saturating_sub(1));
        // under the hand that pulls an end the timeline stands still
        if self.hold.is_none() {
            self.settle_sight();
        }
        if self.playing.is_some() && self.hold.is_none() {
            // it is heard the way it is now
            self.playing = Some((Instant::now(), self.at));
            self.play_sound(cx);
        }
        self.show(cx);
        self.save = Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(REST).await;
            let _ = screen.update(cx, |screen: &mut Self, cx| screen.write(cx));
        }));
        cx.notify();
    }

    fn settle_sight(&mut self) {
        let length = self.length();
        self.sight = if self.whole { Sight::whole(length) } else { self.sight.inside(length) };
    }

    /// Notes in the recording that a video was made of it.
    fn follow_export(&mut self, cx: &mut Context<'_, Self>) {
        let state = self.studio.read(cx).exporting(&self.folder);
        if !self.sent || matches!(state, Some(Export::Running { .. })) {
            return;
        }
        let done = matches!(state, Some(Export::Done { .. }));
        self.sent = false;
        if let Some(film) = self.film.as_mut().filter(|_| done) {
            film.project.exported = true;
            self.write(cx);
        }
    }

    fn write(&mut self, cx: &mut Context<'_, Self>) {
        self.save = None;
        let Some(film) = &self.film else { return };
        let library = self.studio.read(cx).system().library.clone();
        let (path, text) = (Project::file(&self.folder), film.project.to_text());
        let job = cx.background_executor().spawn(async move { library.save_text(&path, &text) });
        let studio = self.studio.clone();
        cx.spawn(async move |_, cx| {
            if let Err(error) = job.await {
                studio.update(cx, |_, cx| Studio::tell(error.to_string(), cx));
            }
        })
        .detach();
    }

    fn undo(&mut self, cx: &mut Context<'_, Self>) {
        if let (Some(film), Some(edit)) = (self.film.as_mut(), self.past.pop()) {
            self.ahead.push(std::mem::replace(&mut film.project.edit, edit));
            self.chosen = None;
            self.changed(cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<'_, Self>) {
        if let (Some(film), Some(edit)) = (self.film.as_mut(), self.ahead.pop()) {
            self.past.push(std::mem::replace(&mut film.project.edit, edit));
            self.chosen = None;
            self.changed(cx);
        }
    }

    /// The moment of the recording that is seen now.
    fn source(&self) -> u64 {
        self.film.as_ref().and_then(|film| film.project.edit.source_at(self.at)).map_or(0, |(_, source)| source)
    }

    fn cut_here(&mut self, cx: &mut Context<'_, Self>) {
        let at = self.at;
        self.change(
            |edit| {
                edit.split(at);
            },
            cx,
        );
        let clip = self.film.as_ref().and_then(|film| film.project.edit.source_at(at)).map(|(clip, _)| clip);
        self.chosen = clip.map(Chosen::Clip);
    }

    fn mark_here(&mut self, cx: &mut Context<'_, Self>) {
        let at = self.source();
        if let Some(film) = self.film.as_mut() {
            film.events.push(Event { at, what: Happening::Mark });
            film.events.sort_by_key(|event| event.at);
            let library = self.studio.read(cx).system().library.clone();
            let (path, text) = (self.folder.join(EVENTS), Event::write_all(&film.events));
            cx.background_executor()
                .spawn(async move {
                    if let Err(error) = library.save_text(&path, &text) {
                        tracing::warn!("the marks were not kept: {error}");
                    }
                })
                .detach();
        }
        cx.notify();
    }

    fn remove_chosen(&mut self, cx: &mut Context<'_, Self>) {
        let Some(chosen) = self.chosen.take() else { return };
        self.change(
            |edit| match chosen {
                Chosen::Clip(i) => {
                    edit.remove(i);
                }
                Chosen::Zoom(i) if i < edit.zooms.len() => drop(edit.zooms.remove(i)),
                Chosen::Veil(i) if i < edit.veils.len() => drop(edit.veils.remove(i)),
                Chosen::Face(i) if i < edit.faces.len() => drop(edit.faces.remove(i)),
                Chosen::Text(i) if i < edit.texts.len() => drop(edit.texts.remove(i)),
                _ => {}
            },
            cx,
        );
    }

    fn choose(&mut self, chosen: Chosen, cx: &mut Context<'_, Self>) {
        if self.chosen.replace(chosen) != Some(chosen) {
            // a frame on the recording is shown on the recording itself
            self.show(cx);
        }
        cx.notify();
    }

    fn choose_none(&mut self, cx: &mut Context<'_, Self>) {
        if self.chosen.take().is_some() {
            self.show(cx);
        }
        cx.notify();
    }

    /// Turns to a part of the screen, for its picture: the four groups, a hidden place, a zoom, a part, the export, the crop and
    /// a text.
    #[cfg(test)]
    pub(super) fn turn_to(&mut self, page: usize, cx: &mut Context<'_, Self>) {
        match page {
            4 => self.add_veil(cx),
            5 => self.choose(Chosen::Zoom(0), cx),
            6 => self.choose(Chosen::Clip(0), cx),
            7 => {
                self.exporting = self.wanted(cx);
                super::trial::try_size(self, cx);
            }
            8 => self.begin_crop(cx),
            9 => self.add_text(cx),
            _ => self.group = [Group::Camera, Group::Mouse, Group::Back, Group::Sound][page],
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn cropped(&self) -> Rect {
        self.crop.expect("the frame is being pulled")
    }

    fn release(&mut self, cx: &mut Context<'_, Self>) {
        self.put_back = false;
        if let Some(Carried { clip, place, .. }) = self.carried.take().filter(|carried| carried.place != carried.clip) {
            self.change_on(|edit| edit.reorder(clip, place), cx);
            self.chosen = Some(Chosen::Clip(place));
        }
        let held = self.hold.take();
        self.guide = None;
        self.settle_sight();
        if held.is_none() {
            return;
        }
        // a press that moved nothing is no step to go back
        if self.film.as_ref().is_some_and(|film| self.past.last() == Some(&film.project.edit)) {
            self.past.pop();
        }
        if self.playing.is_some() {
            self.playing = Some((Instant::now(), self.at));
            self.play_sound(cx);
        }
        cx.notify();
    }

    /// Keeps the field of the chosen text beside it: a new one for another text, and for one whose words were taken back.
    fn follow_letters(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let text = self.film.as_ref().zip(self.chosen).and_then(|(film, chosen)| match chosen {
            Chosen::Text(i) => film.project.edit.texts.get(i).map(|text| (i, text.text.clone())),
            _ => None,
        });
        let Some((i, words)) = text else {
            self.letters = None;
            return;
        };
        if self.letters.as_ref().is_some_and(|now| now.text == i && now.field.read(cx).value() == words) {
            return;
        }
        let field = cx.new(|cx| InputState::new(window, cx).default_value(words));
        let follow = cx.subscribe_in(&field, window, move |screen, field, event: &InputEvent, _, cx| match event {
            InputEvent::Focus => screen.step(),
            InputEvent::Change => {
                let words = field.read(cx).value().to_string();
                screen.change_on(
                    |edit| {
                        if let Some(text) = edit.texts.get_mut(i) {
                            text.text = words;
                        }
                    },
                    cx,
                );
            }
            _ => {}
        });
        if std::mem::take(&mut self.writes) {
            // what stands there is only an example, so the first letter takes its place
            field.update(cx, |field, cx| field.focus(window, cx));
            cx.on_next_frame(window, |_, window, cx| window.dispatch_action(Box::new(SelectAll), cx));
        }
        self.letters = Some(Letters { text: i, field, _follow: follow });
    }

    /// Whether somebody is writing, so that a letter is a letter.
    fn is_writing(&self, window: &Window, cx: &App) -> bool {
        self.letters.as_ref().is_some_and(|letters| letters.field.focus_handle(cx).is_focused(window))
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<'_, Self>) {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let main = keys.control || keys.platform;
        let step = if keys.shift { 10 } else { 1 };
        match (main, key) {
            (true, "e") => self.begin_export(cx),
            (true, "s") if keys.shift => self.save_copy(cx),
            (true, "z") if keys.shift => self.redo(cx),
            (true, "z") => self.undo(cx),
            (true, "y") => self.redo(cx),
            (false, "escape") if self.carried.is_some() => {
                (self.carried, self.hold, self.guide, self.put_back) = (None, None, None, true);
                self.past.pop();
                cx.notify();
            }
            (false, "escape") if self.crop.is_some() => self.end_crop(false, cx),
            (false, "escape") => {
                self.filing = false;
                if self.exporting.is_some() {
                    self.leave_export(cx);
                }
                self.choose_none(cx);
            }
            (false, "enter") if self.crop.is_some() => self.end_crop(true, cx),
            (false, "space") => self.toggle_play(cx),
            (false, "s") => self.cut_here(cx),
            (false, "m") => self.mark_here(cx),
            (false, "delete" | "backspace") => self.remove_chosen(cx),
            (true, "=" | "+") => self.look_closer(2.0, cx),
            (true, "-") => self.look_closer(0.5, cx),
            (true, "0") => self.look_closer(0.0, cx),
            (false, "left") if keys.alt => self.move_part(false, cx),
            (false, "right") if keys.alt => self.move_part(true, cx),
            (false, "left") if !keys.alt => self.nudge(-step, cx),
            (false, "right") if !keys.alt => self.nudge(step, cx),
            (false, "home") => self.seek(0, cx),
            (false, "end") => self.seek(u64::MAX, cx),
            _ => {}
        }
    }

    /// The chosen part goes before or behind its neighbour.
    fn move_part(&mut self, later: bool, cx: &mut Context<'_, Self>) {
        let count = self.film.as_ref().map_or(0, |film| film.project.edit.clips.len());
        let Some(Chosen::Clip(clip)) = self.chosen else { return };
        let place = if later { Some(clip + 1).filter(|place| *place < count) } else { clip.checked_sub(1) };
        if let Some(place) = place {
            self.change(|edit| edit.reorder(clip, place), cx);
            self.chosen = Some(Chosen::Clip(place));
        }
    }

    /// Whether Alt with an arrow key moves a part of the video here, and not the tab of the file.
    pub fn moves_parts(&self) -> bool {
        let several = self.film.as_ref().is_some_and(|film| film.project.edit.clips.len() > 1);
        several && matches!(self.chosen, Some(Chosen::Clip(_)))
    }

    /// The name of what is edited: the recording, or the video from elsewhere.
    pub fn name(&self) -> String {
        let source = self.film.as_ref().and_then(|film| film.project.source.as_deref());
        source.unwrap_or(&self.folder).file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// The person looks at something else, so it neither plays nor sounds.
    pub fn rest(&mut self, cx: &mut Context<'_, Self>) {
        (self.playing, self.sound, self.seen) = (None, None, false);
        cx.notify();
    }

    /// Its tab is seen, for the first time or again.
    pub fn wake(&mut self, cx: &mut Context<'_, Self>) {
        self.seen = true;
        if self.picture.is_none() {
            self.show(cx);
        }
    }

    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    #[must_use]
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn close(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let gone = studio.settings().tracks_go && self.film.as_ref().is_some_and(|film| film.project.exported);
        // what still waits to be written belongs to a folder that goes
        if self.save.take().is_some() && !gone {
            self.write(cx);
        }
        if gone {
            let folder = self.folder.clone();
            self.studio.update(cx, |studio, cx| studio.discard(vec![folder], cx));
        }
        cx.emit(EditorEvent::Closed);
    }
}

/// Minutes and seconds.
fn time(millis: u64) -> String {
    let seconds = millis / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Titled for EditorScreen {
    fn title(&self, cx: &App) -> String {
        let words = self.studio.read(cx).words();
        if self.exporting.is_some() {
            words.export_title(&self.name())
        } else {
            words.edit_title(&self.name())
        }
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.close(cx);
    }
}

impl EditorScreen {
    /// What is worked on. The panel beside it has the whole height, whatever is on the rows.
    fn left_column(&self, words: Words, window: &Window, cx: &Context<'_, Self>) -> impl IntoElement {
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                if screen.column.size != bounds.size {
                    // the tools and the rows go by it
                    let screen = cx.weak_entity();
                    cx.defer(move |cx| drop(screen.update(cx, |_, cx| cx.notify())));
                }
                screen.column = bounds;
            });
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
            .child(div().flex().flex_1().min_h_0().child(self.stage(cx)))
            .child(self.tools(words, window, cx))
            .child(self.timeline(words, window, cx))
    }
}

impl Render for EditorScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        self.follow_letters(window, cx);
        let words = self.studio.read(cx).words();
        let mut frame = WindowFrame::new();
        frame = if let Some(crop) = self.crop {
            let (above, below) = self.crop_bars(crop, words, cx);
            frame.child(above).child(self.stage(cx)).child(below)
        } else if self.broken {
            let state = allied_gpui::EmptyState::new(words.unreadable_video(), words.unreadable_hint());
            frame.child(div().flex().flex_1().items_center().justify_center().child(state))
        } else if let Some(choice) = &self.exporting {
            let stage = self.stage(cx).tools(self.watch_bar(words, cx));
            let side = self.export_side(choice, words, cx);
            frame.child(Self::export_head(words, cx)).child(div().flex().flex_1().min_h_0().child(stage).child(side))
        } else {
            let panel = self.side_panel(words, cx);
            frame
                .child(self.head(words, cx))
                .child(div().flex().flex_1().min_h_0().child(self.left_column(words, window, cx)).child(panel))
        };
        let screen = cx.weak_entity();
        let (moves, ends) = (screen.clone(), screen);
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|screen: &mut Self, event: &KeyDownEvent, window, cx| {
                if !screen.is_writing(window, cx) {
                    screen.key(event, cx);
                } else if event.keystroke.key == "escape" {
                    window.focus(&screen.focus, cx);
                }
            }))
            .child(everywhere(move |event: &MouseMoveEvent, _, cx| {
                let _ = moves.update(cx, |screen: &mut Self, cx| screen.move_to(event, cx));
            }))
            .child(everywhere(move |_: &MouseUpEvent, _, cx| {
                let _ = ends.update(cx, |screen: &mut Self, cx| screen.release(cx));
            }))
            .child(frame)
    }
}
