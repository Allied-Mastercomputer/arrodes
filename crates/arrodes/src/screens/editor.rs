//! Editing a recording before it becomes a video. The parts of the recording are never changed: what is done with them is kept in
//! its folder as the person goes, and every picture shown here is made the way it will be in the video.

mod export;
mod lanes;
mod side;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use allied_gpui::{
    Button, ButtonSize, ChipGroup, Icon, Look, MarkHandles, SelectionFrame, Styling, Tone, ToolButton, Toolbar,
    ToolbarSeparator, ToolbarStatus, WindowBar, WindowFrame, WindowStage,
};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::POLL;
use arrodes_core::project::{
    Cut, Edit, Event, FacePart, Happening, Project, Stretch, Veil, VeilLook, CAMERA, EVENTS, MICROPHONE, SYSTEM,
};
use gpui_kit::{
    canvas, div, img, AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, RenderImage, Styled, Task, Window,
};
use kurbo::Rect;

use super::draw::pull_frame;
use super::ink;
use super::place::View;
use super::support::{act, change, everywhere, hint, title_bar, to_image, Titled};
use crate::studio::{Export, Studio, StudioEvent};
use crate::words::Words;

/// How high the picture in the window is made, in pixels.
const HEIGHT: u32 = 720;
/// The small pictures on the strip of the screen.
const STRIP: u32 = 12;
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
}

/// What is chosen on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    Clip(usize),
    Zoom(usize),
    Veil(usize),
    Face(usize),
}

/// What the panel at the right is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Camera,
    Keys,
    Zoom,
    Sound,
    Hide,
}

const PAGES: [Page; 5] = [Page::Camera, Page::Keys, Page::Zoom, Page::Sound, Page::Hide];

/// What the mouse holds.
#[derive(Debug, Clone, Copy)]
enum Hold {
    /// The red line.
    Line,
    /// One end of the chosen block.
    End { start: bool },
    /// A new hidden place grows from here, in parts of the picture.
    Veil { from: (f64, f64) },
    /// The frame of the crop: which handle, where it was taken hold of, and the frame then.
    Frame { side: Option<usize>, from: Point<Pixels>, before: Rect },
}

/// The recording, once it was read.
struct Film {
    project: Project,
    events: Vec<Event>,
    has_camera: bool,
    strip: Vec<Arc<RenderImage>>,
    microphone: Vec<f32>,
    system: Vec<f32>,
}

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
    gone: Vec<Arc<RenderImage>>,
    /// A picture is being made; whether another one is wanted after it.
    making: Option<bool>,
    chosen: Option<Chosen>,
    page: Page,
    hold: Option<Hold>,
    past: Vec<Edit>,
    ahead: Vec<Edit>,
    /// The frame that is being pulled before it is agreed to, in pixels of the recording, and its fixed shape.
    crop: Option<Rect>,
    ratio: usize,
    /// Where the picture and the timeline are in the window.
    room: Bounds<Pixels>,
    lanes: Bounds<Pixels>,
    exporting: Option<export::Wanted>,
    /// The running export is one of this recording.
    sent: bool,
    /// What is changed about the face holds for the whole video.
    whole: bool,
    /// How the next hidden place looks.
    veil: VeilLook,
    save: Option<Task<()>>,
    focus: FocusHandle,
    _turn: Task<()>,
}

impl EventEmitter<EditorEvent> for EditorScreen {}

fn part(at: f64, whole: f64) -> f64 {
    (at / whole.max(1.0)).clamp(0.0, 1.0)
}

impl EditorScreen {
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
            gone: Vec::new(),
            making: None,
            chosen: None,
            page: Page::Zoom,
            hold: None,
            past: Vec::new(),
            ahead: Vec::new(),
            crop: None,
            ratio: 0,
            room: Bounds::default(),
            lanes: Bounds::default(),
            exporting: None,
            sent: false,
            whole: false,
            veil: VeilLook::default(),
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
        let folder = self.folder.clone();
        let job = cx.background_executor().spawn(async move {
            let text = library.read_text(&Project::file(&folder)).ok()?;
            let mut project = Project::from_text(&text)?;
            let has_camera = library.size(&folder.join(CAMERA)) > 0;
            let untouched = Edit { clips: project.edit.clips.clone(), ..Edit::default() };
            if project.edit == untouched {
                // the first time: keys and clicks as they were set while it was recorded
                (project.edit.keys, project.edit.clicks) = (keys, clicks);
                (project.edit.keys_look, project.edit.keys_place, project.edit.keys_at) = stands;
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
            Some(Film { project, events, has_camera, strip: Vec::new(), microphone: Vec::new(), system: Vec::new() })
        });
        let folder = self.folder.clone();
        cx.spawn(async move |screen, cx| {
            let film = job.await;
            let known = film.as_ref().map(|film| film.project.clone());
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                (screen.broken, screen.film) = (film.is_none(), film);
                screen.show(cx);
                cx.notify();
            });
            let Some(project) = known else { return };
            let more = cx.background_executor().spawn(async move {
                let loud = |name: &str| films.loudness(&folder.join(name), BARS).unwrap_or_default();
                let (microphone, system) = (loud(MICROPHONE), loud(SYSTEM));
                let length = project.edit.length();
                let strip = (0..STRIP).filter_map(|i| {
                    let at = arrodes_core::project::time(length * u64::from(i) / u64::from(STRIP));
                    films.edited_picture(&folder, &project, at, STRIP_HEIGHT).ok()
                });
                (microphone, system, strip.collect::<Vec<Bitmap>>())
            });
            let (microphone, system, strip) = more.await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                if let Some(film) = screen.film.as_mut() {
                    (film.microphone, film.system) = (microphone, system);
                    film.strip = strip.iter().map(to_image).collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- what is seen ----

    /// Makes the picture of this moment, one at a time: a fast hand asks for more than can be made.
    fn show(&mut self, cx: &mut Context<'_, Self>) {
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
                        arrodes_core::log::note(format_args!("a picture of the editor: {error}"));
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

    /// Notes in the recording that a video was made of it.
    fn follow_export(&mut self, cx: &mut Context<'_, Self>) {
        let state = self.studio.read(cx).exporting();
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
                        arrodes_core::log::note(format_args!("the marks were not kept: {error}"));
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
                _ => {}
            },
            cx,
        );
    }

    fn choose(&mut self, chosen: Chosen, cx: &mut Context<'_, Self>) {
        self.chosen = Some(chosen);
        self.page = match chosen {
            Chosen::Clip(_) => self.page,
            Chosen::Zoom(_) => Page::Zoom,
            Chosen::Veil(_) => Page::Hide,
            Chosen::Face(_) => Page::Camera,
        };
        cx.notify();
    }

    /// Turns to a page, for its picture; after the pages come one zoom, one part, the export and the crop.
    #[cfg(test)]
    pub(super) fn turn_to(&mut self, page: usize, cx: &mut Context<'_, Self>) {
        match page {
            5 => self.choose(Chosen::Zoom(0), cx),
            6 => self.choose(Chosen::Clip(0), cx),
            7 => self.exporting = Some(self.wanted()),
            8 => self.begin_crop(cx),
            _ => self.page = PAGES[page],
        }
        cx.notify();
    }

    // ---- the picture ----

    /// The recording in its own pixels, and how it lies in the window.
    fn picture_view(&self) -> (Rect, View) {
        let project = self.film.as_ref().map(|film| &film.project);
        let (width, height) = project.map_or((16, 9), |project| (project.width, project.height));
        let whole = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
        let cut = project.and_then(|project| project.edit.cut).filter(|_| self.crop.is_none());
        let seen = cut.map_or(whole, |cut| {
            let (left, top) = (cut.left * whole.width(), cut.top * whole.height());
            Rect::new(left, top, left + cut.width * whole.width(), top + cut.height * whole.height())
        });
        (seen, View::fitted(seen, self.room.size, 1.0))
    }

    /// A place in the window as parts of the whole recording.
    fn part_at(&self, place: Point<Pixels>) -> (f64, f64) {
        let (_, view) = self.picture_view();
        let (x, y) = view.to_picture(place - self.room.origin);
        let project = self.film.as_ref().map(|film| (film.project.width, film.project.height));
        let (width, height) = project.unwrap_or((1, 1));
        (part(f64::from(x), f64::from(width)), part(f64::from(y), f64::from(height)))
    }

    fn press_picture(&mut self, event: &MouseDownEvent, cx: &mut Context<'_, Self>) {
        if let Some(before) = self.crop {
            self.hold = Some(Hold::Frame { side: None, from: event.position, before });
        } else if self.page == Page::Hide {
            let from = self.part_at(event.position);
            let source = self.source();
            let Some(length) = self.film.as_ref().map(|film| film.project.length) else { return };
            let words = self.studio.read(cx).words();
            self.step();
            let when = Stretch { from: source, to: (source + 5000).min(length) };
            let veil = Veil {
                name: words.hidden_place().to_owned(),
                when,
                look: self.veil,
                left: from.0,
                top: from.1,
                width: 0.0,
                height: 0.0,
            };
            if let Some(film) = self.film.as_mut() {
                film.project.edit.veils.push(veil);
                self.chosen = Some(Chosen::Veil(film.project.edit.veils.len() - 1));
            }
            self.hold = Some(Hold::Veil { from });
        } else if self.page == Page::Zoom {
            // the chosen zoom looks at what was pressed
            let middle = self.part_at(event.position);
            if let Some(Chosen::Zoom(i)) = self.chosen {
                self.change(|edit| edit.zooms[i].middle = Some(middle), cx);
            }
        }
        cx.notify();
    }

    fn move_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
        match self.hold {
            None => {}
            Some(Hold::Line) => self.seek(self.time_at(event.position.x, cx), cx),
            Some(Hold::End { start }) => self.pull_end(start, self.time_at(event.position.x, cx), cx),
            Some(Hold::Veil { from }) => {
                let to = self.part_at(event.position);
                self.change_on(
                    |edit| {
                        if let Some(veil) = edit.veils.last_mut() {
                            (veil.left, veil.top) = (from.0.min(to.0), from.1.min(to.1));
                            (veil.width, veil.height) = ((from.0 - to.0).abs(), (from.1 - to.1).abs());
                        }
                    },
                    cx,
                );
            }
            Some(Hold::Frame { side, from, before }) => {
                let (seen, view) = self.picture_view();
                let way = event.position - from;
                let way =
                    kurbo::Vec2::new(f64::from(f32::from(way.x) / view.zoom), f64::from(f32::from(way.y) / view.zoom));
                self.crop = Some(shaped(pull_frame(before, side, way, 0, seen), RATIOS[self.ratio], seen));
                cx.notify();
            }
        }
    }

    fn release(&mut self, cx: &mut Context<'_, Self>) {
        let held = self.hold.take();
        if self.playing.is_some() && held.is_some() {
            self.playing = Some((Instant::now(), self.at));
            self.play_sound(cx);
        }
        if let Some(Hold::Veil { .. }) = held {
            // a press without a way was no place
            let slip = self.film.as_ref().and_then(|film| film.project.edit.veils.last());
            if slip.is_some_and(|veil| veil.width < 0.01 || veil.height < 0.01) {
                self.chosen = None;
                self.undo(cx);
                self.ahead.pop();
            }
        }
    }

    // ---- the frame of the whole video ----

    fn begin_crop(&mut self, cx: &mut Context<'_, Self>) {
        let Some(film) = &self.film else { return };
        let (width, height) = (f64::from(film.project.width), f64::from(film.project.height));
        let cut = film.project.edit.cut.unwrap_or(Cut { left: 0.0, top: 0.0, width: 1.0, height: 1.0 });
        let (left, top) = (cut.left * width, cut.top * height);
        self.crop = Some(Rect::new(left, top, left + cut.width * width, top + cut.height * height));
        (self.ratio, self.playing, self.sound) = (0, None, None);
        self.show(cx);
        cx.notify();
    }

    fn end_crop(&mut self, agreed: bool, cx: &mut Context<'_, Self>) {
        let frame = self.crop.take().filter(|_| agreed);
        let size = self.film.as_ref().map(|film| (f64::from(film.project.width), f64::from(film.project.height)));
        if let Some((frame, (width, height))) = frame.zip(size) {
            let whole = frame.width() > width - 1.0 && frame.height() > height - 1.0;
            let cut = Cut {
                left: frame.x0 / width,
                top: frame.y0 / height,
                width: frame.width() / width,
                height: frame.height() / height,
            };
            self.change(|edit| edit.cut = (!whole).then_some(cut), cx);
        } else {
            self.show(cx);
        }
        cx.notify();
    }

    fn stage(&self, words: Words, cx: &Context<'_, Self>) -> WindowStage {
        let (seen, view) = self.picture_view();
        let shown = ink::bounds(view, seen);
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                if screen.room != bounds {
                    screen.room = bounds;
                    let screen = cx.weak_entity();
                    cx.defer(move |cx| drop(screen.update(cx, |_, cx| cx.notify())));
                }
            });
        };
        let picture = self.picture.clone().map(|picture| {
            img(picture).absolute().left(shown.origin.x).top(shown.origin.y).w(shown.size.width).h(shown.size.height)
        });
        let mut over: Vec<AnyElement> = Vec::new();
        if let Some(frame) = self.crop {
            let screen = cx.weak_entity();
            let handles = MarkHandles::sides("crop", ink::bounds(view, frame), move |grab, _, cx| {
                let (side, from) = (grab.handle, grab.press.position);
                let _ = screen.update(cx, |screen: &mut Self, _| {
                    screen.hold = Some(Hold::Frame { side: Some(side), from, before: frame });
                });
            });
            // the dots of the frame lie over the handles that are taken hold of
            over.push(handles.into_any_element());
            over.push(SelectionFrame::new(ink::bounds(view, frame)).handles(true).shade().into_any_element());
        } else if let (Some(Chosen::Veil(i)), Some(film)) = (self.chosen, &self.film) {
            if let Some(veil) = film.project.edit.veils.get(i) {
                let (width, height) = (f64::from(film.project.width), f64::from(film.project.height));
                let (left, top) = (veil.left * width, veil.top * height);
                let place = Rect::new(left, top, left + veil.width * width, top + veil.height * height);
                over.push(SelectionFrame::new(ink::bounds(view, place)).into_any_element());
            }
        }
        let press = cx.listener(|screen: &mut Self, event: &MouseDownEvent, _, cx| screen.press_picture(event, cx));
        let content = div()
            .id("film")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, press)
            .child(canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
            .children(picture)
            .children(over);
        let stage = WindowStage::new(content);
        if self.crop.is_some() {
            stage
        } else {
            stage.tools(self.play_bar(words, cx))
        }
    }

    fn play_bar(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let tool = |id: &'static str, icon, name: &'static str, act: fn(&mut Self, &mut Context<'_, Self>)| {
            ToolButton::new(id, icon, name, self::act(cx, move |screen: &mut Self, _, cx| act(screen, cx)))
        };
        let playing = self.playing.is_some();
        let (icon, name) = if playing { (Icon::Pause, words.pause()) } else { (Icon::Play, words.play()) };
        Toolbar::new()
            .child(tool("undo", Icon::Undo2, words.undo(), Self::undo).disabled(self.past.is_empty()))
            .child(tool("redo", Icon::Redo, words.redo(), Self::redo).disabled(self.ahead.is_empty()))
            .child(ToolbarSeparator)
            .child(tool("play", icon, name, Self::toggle_play))
            .child(ToolbarStatus {
                live: playing,
                value: time(self.at).into(),
                detail: words.of_length(&time(self.length())).into(),
            })
            .child(ToolbarSeparator)
            .child(tool("cut", Icon::Cut, words.cut_here(), Self::cut_here))
            .child(tool("mark", Icon::Flag, words.mark_this_moment(), Self::mark_here))
            .child(tool("crop", Icon::Crop, words.crop_the_video(), Self::begin_crop))
    }

    fn crop_bars(&self, frame: Rect, words: Words, cx: &Context<'_, Self>) -> (WindowBar, WindowBar) {
        let look = Look::of(cx);
        let shapes = ChipGroup::new(
            "ratio",
            [words.free(), "16:9", "4:3", "1:1", "9:16"],
            self.ratio,
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.ratio = *chosen;
                let (seen, _) = screen.picture_view();
                screen.crop = screen.crop.map(|frame| shaped(frame, RATIOS[*chosen], seen));
                cx.notify();
            }),
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the size of a picture")]
        let size = words.size(frame.width().round() as u32, frame.height().round() as u32);
        let above = WindowBar::top()
            .child(div().text(&look.text.label_13_strong).child(words.crop_the_video()))
            .child(hint(size, cx))
            .end(shapes);
        let whole = act(cx, |screen: &mut Self, _, cx| {
            let (seen, _) = screen.picture_view();
            (screen.crop, screen.ratio) = (Some(seen), 0);
            cx.notify();
        });
        let below = WindowBar::bottom()
            .child(
                Button::new("whole", words.whole_picture())
                    .icon(Icon::RotateCcw)
                    .tone(Tone::Ghost)
                    .size(ButtonSize::Large)
                    .on_click(whole),
            )
            .end(
                Button::new("cancel", words.cancel())
                    .tone(Tone::Secondary)
                    .size(ButtonSize::Large)
                    .on_click(act(cx, |s: &mut Self, _, cx| s.end_crop(false, cx))),
            )
            .end(
                Button::new("agree", words.crop())
                    .icon(Icon::Check)
                    .tone(Tone::Accent)
                    .size(ButtonSize::Large)
                    .on_click(act(cx, |s: &mut Self, _, cx| s.end_crop(true, cx))),
            );
        (above, below)
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<'_, Self>) {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let main = keys.control || keys.platform;
        let step = if keys.shift { 1000 } else { 100 };
        match (main, key) {
            (true, "z") if keys.shift => self.redo(cx),
            (true, "z") => self.undo(cx),
            (true, "y") => self.redo(cx),
            (false, "escape") if self.crop.is_some() => self.end_crop(false, cx),
            (false, "escape") => {
                (self.chosen, self.exporting) = (None, None);
                cx.notify();
            }
            (false, "enter") if self.crop.is_some() => self.end_crop(true, cx),
            (false, "space") => self.toggle_play(cx),
            (false, "s") => self.cut_here(cx),
            (false, "m") => self.mark_here(cx),
            (false, "delete" | "backspace") => self.remove_chosen(cx),
            (false, "left") => self.seek(self.at.saturating_sub(step), cx),
            (false, "right") => self.seek(self.at + step, cx),
            (false, "home") => self.seek(0, cx),
            (false, "end") => self.seek(u64::MAX, cx),
            _ => {}
        }
    }

    fn close(&mut self, cx: &mut Context<'_, Self>) {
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

/// A frame made to have a fixed shape, inside of the picture.
fn shaped(frame: Rect, ratio: Option<f64>, whole: Rect) -> Rect {
    let Some(ratio) = ratio else { return frame };
    let width = frame.width().min(whole.width()).min(whole.height() * ratio);
    let height = width / ratio;
    let left = frame.x0.clamp(whole.x0, (whole.x1 - width).max(whole.x0));
    let top = frame.y0.clamp(whole.y0, (whole.y1 - height).max(whole.y0));
    Rect::new(left, top, left + width, top + height)
}

/// Minutes and seconds.
fn time(millis: u64) -> String {
    let seconds = millis / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Titled for EditorScreen {
    fn title(&self, cx: &App) -> String {
        let name = self.folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.studio.read(cx).words().edit_title(&name)
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.close(cx);
    }
}

impl Render for EditorScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        let words = self.studio.read(cx).words();
        let mut frame = WindowFrame::new().children(title_bar(self, window, cx));
        frame = if let Some(crop) = self.crop {
            let (above, below) = self.crop_bars(crop, words, cx);
            frame.child(above).child(self.stage(words, cx)).child(below)
        } else if self.broken {
            let state = allied_gpui::EmptyState {
                title: words.unreadable_video().into(),
                hint: words.unreadable_hint().into(),
            };
            frame.child(div().flex().flex_1().items_center().justify_center().child(state))
        } else {
            let panel = self.side_panel(words, cx);
            frame
                .child(div().flex().flex_1().min_h_0().child(self.stage(words, cx)).child(panel))
                .child(self.timeline(words, cx))
                .child(self.foot(words, cx))
        };
        let screen = cx.weak_entity();
        let (moves, ends) = (screen.clone(), screen);
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|screen: &mut Self, event: &KeyDownEvent, _, cx| screen.key(event, cx)))
            .child(everywhere(move |event: &MouseMoveEvent, _, cx| {
                let _ = moves.update(cx, |screen: &mut Self, cx| screen.move_to(event, cx));
            }))
            .child(everywhere(move |_: &MouseUpEvent, _, cx| {
                let _ = ends.update(cx, |screen: &mut Self, cx| screen.release(cx));
            }))
            .child(frame)
            .children(self.export_card(words, cx))
    }
}
