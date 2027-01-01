//! Drawing on a picture and putting several together: one screen, in a window of its own or right over the place where the picture
//! was taken.

mod bars;
mod details;
mod file;
mod menu;
mod panel;
mod stage;

pub use stage::{begins_anew, new_frame, pull_frame, SIDES};

use std::path::PathBuf;
use std::sync::Arc;

use allied_gpui::Look;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::hand::{Asked, Hand, Handle, Held, Tool, EXAMPLE};
use arrodes_core::drawing::mark::{Kind, Mark, LINE_ROOM, WORDS_ROOM};
use arrodes_core::drawing::scene::Writer;
use arrodes_core::drawing::sheet::Id;
use arrodes_core::drawing::work::{whole_pixels, Work};
use arrodes_core::port::Monitor;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::{
    AppContext, Bounds, Context, Entity, EventEmitter, ExternalPaths, FocusHandle, KeyDownEvent, KeyUpEvent, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, ScrollEvent, Subscription,
    Task, Window,
};
use kurbo::{Rect, Vec2};

use super::ink::Inks;
use super::place::View;
use super::support::{is_typing, keep_out, to_image};
use super::tools::{Drawn, Open};
use crate::studio::safety::{Safety, SOON};
use crate::studio::Studio;

/// How far the view goes: a quarter of the real size up to four times of it.
const ZOOMS: (f32, f32) = (0.25, 4.0);
/// The bar with every look, colour and size needs so many times the width of a page.
const WIDE: f32 = 1.2;
/// And so many times of that with the usual sizes as well.
const SIZED: f32 = 1.15;
/// From one line of the grid to the next, in pixels of the picture.
const GRID: f64 = 20.0;

/// What the person wants that is not done in this screen.
#[derive(Clone)]
pub enum DrawEvent {
    /// Goes to the clipboard, and the tools over the desktop go.
    Copy(Work),
    Save(Work),
    /// Goes on in a window of its own.
    OpenWindow(Work),
    /// Stays on the screen above all windows.
    Pin(Work),
    /// One more picture is taken for this sheet.
    TakeOne,
    /// This was not the right part: nothing is kept, and the choice is there again.
    Again,
    /// Another file is wanted beside this one; which one is asked when there is no path.
    Open(Option<PathBuf>),
    /// Nothing is kept.
    Close,
}

/// Where the drawing stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// Over the monitor, where the picture was taken.
    There(Monitor),
    Window,
}

/// The field in which the words of a mark are typed.
struct Words {
    state: Entity<TextareaState>,
    _follow: Subscription,
}

/// What the mouse does outside of the drawing itself.
#[derive(Debug, Clone, Copy)]
enum Drag {
    /// The view moves along.
    View { from: Point<Pixels>, origin: (f32, f32) },
    /// The part that is kept is pulled at one of its handles, or as a whole.
    Frame { side: Option<usize>, from: kurbo::Point, before: Rect },
    /// Another part is drawn, from there on.
    NewFrame { from: kurbo::Point },
}

#[allow(clippy::struct_excessive_bools, reason = "each is a switch of its own in the window")]
pub struct DrawScreen {
    studio: Entity<Studio>,
    work: Work,
    place: Place,
    /// The time it was opened, which tells one picture from another.
    since: String,
    writer: Arc<dyn Writer>,
    /// What lies below all marks, and the same for the window.
    /// `None` where the work has it as it is, and while another tab is seen.
    ground: Option<Bitmap>,
    ground_image: Option<Arc<RenderImage>>,
    /// Pictures that are not shown any more; the window has to forget them.
    gone: Vec<Arc<RenderImage>>,
    inks: Inks,
    /// Something has changed since the inks were made.
    stale: bool,
    /// `None` shows the whole.
    zoom: Option<f32>,
    /// The pixel in the upper left corner, once the view was moved by hand.
    moved: Option<(f32, f32)>,
    /// Where the drawing is seen in the window, as it was drawn last.
    pub(super) room: Bounds<Pixels>,
    /// From here on every tool has its place in the window.
    wide: Pixels,
    /// How wide the whole window is, whatever stands beside the drawing.
    whole: Pixels,
    view: View,
    /// How many pixels of the screen one of the interface is: 1.5 at 150%.
    scale: f32,
    drag: Option<Drag>,
    words: Option<Words>,
    open: Option<Open>,
    /// Where the right button was pressed on a mark: its menu stands there.
    asked_at: Option<Point<Pixels>>,
    /// The frame that is being pulled before it is agreed to, and its fixed shape.
    crop: Option<Rect>,
    /// The picture of a sheet that is cropped, and not the sheet.
    crop_of: Option<Id>,
    ratio: usize,
    rulers: bool,
    panel: bool,
    layers: bool,
    /// Space is held: the mouse moves the view.
    space: bool,
    /// Marks that were copied inside of the app.
    kept: Vec<Mark>,
    /// The person was in another window since then, and may have copied something there.
    was_away: bool,
    /// How often something had been copied on this machine by then.
    turn: Option<u32>,
    /// Own fields for the size of the one chosen mark.
    sizes: panel::Sizes,
    /// The picture whose place the next one takes that is taken.
    replacing: Option<Id>,
    /// The typefaces of this machine, once they were asked for.
    families: Option<Vec<gpui_kit::SharedString>>,
    file: file::FileOf,
    /// Something was changed since it was saved, or handed over from the desktop, and whether the person was told.
    changed: bool,
    warned: bool,
    /// Keeps a copy for the case that the app is cut off.
    safety: Safety,
    keeping: Option<Task<()>>,
    focus: FocusHandle,
}

impl EventEmitter<DrawEvent> for DrawScreen {}

impl Drawn for DrawScreen {
    fn hand(&self) -> &Hand {
        &self.work.hand
    }

    fn hand_mut(&mut self) -> &mut Hand {
        &mut self.work.hand
    }

    fn writer(&self) -> Arc<dyn Writer> {
        self.writer.clone()
    }

    fn open(&mut self) -> &mut Option<Open> {
        &mut self.open
    }

    fn nothing_in_hand(&self, words: crate::words::Words) -> &'static str {
        if self.moves_frame() {
            words.move_region_hint()
        } else {
            words.nothing_chosen()
        }
    }

    /// In a window everything about a mark stands at its right.
    fn has_details(&self) -> bool {
        self.has_file()
    }

    /// How far the room for the drawing reaches does not depend on the tools at its left, so it cannot go back and forth.
    fn is_narrow(&self) -> bool {
        self.has_file() && self.room.right() > Pixels::ZERO && self.room.right() < self.wide
    }

    fn is_tight(&self) -> bool {
        self.has_file() && self.room.right() < self.wide * SIZED
    }

    fn touched(&mut self, cx: &mut Context<'_, Self>) {
        (self.changed, self.warned) = (true, false);
        self.file.changes += 1;
        self.keep_safe(cx);
        self.keep_hand(cx);
        self.follow();
        cx.notify();
    }

    fn take(&mut self, tool: Tool, cx: &mut Context<'_, Self>) {
        let writer = self.writer.clone();
        (self.words, self.open) = (None, None);
        self.work.hand.take(tool, &*writer);
        (self.crop, self.crop_of) = ((tool == Tool::Crop).then(|| self.work.frame()), None);
        self.follow();
        cx.notify();
    }

    /// A step back may bring back or take away a whole picture, and the sheet with it.
    fn edit(&mut self, change: impl FnOnce(&mut Hand), cx: &mut Context<'_, Self>) {
        self.words = None;
        self.change_sheet(
            |work| {
                change(&mut work.hand);
                work.follow_pictures();
            },
            cx,
        );
    }
}

fn held(keys: Modifiers) -> Held {
    Held { shift: keys.shift, alt: keys.alt }
}

impl DrawScreen {
    pub fn new(
        studio: Entity<Studio>,
        mut work: Work,
        place: Place,
        join: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let system = studio.read(cx).system().clone();
        if place != Place::Window {
            keep_out(window, &system);
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // colours, sizes and looks are chosen once and not again for every picture
        if let Some(last) = studio.read(cx).last_hand() {
            work.hand.draw_like(last);
        }
        cx.observe_window_activation(window, |screen, window, _| screen.was_away |= !window.is_window_active())
            .detach();
        let safety = studio.read(cx).safety();
        cx.on_release(|screen, cx| {
            let safety = screen.safety.clone();
            if !screen.studio.read(cx).ends() {
                cx.background_executor().spawn(async move { safety.forget(true) }).detach();
            }
        })
        .detach();
        let mut screen = Self {
            studio,
            place,
            since: crate::clock::time_of_day(),
            writer: system.writer.clone(),
            ground: None,
            ground_image: None,
            gone: Vec::new(),
            inks: Inks::default(),
            stale: false,
            zoom: None,
            moved: None,
            room: Bounds::default(),
            wide: Look::of(cx).part.window_page_width * WIDE,
            whole: window.viewport_size().width,
            view: View { origin: (0.0, 0.0), zoom: 1.0 },
            scale: 1.0,
            drag: None,
            words: None,
            open: None,
            asked_at: None,
            crop: None,
            crop_of: None,
            ratio: 0,
            rulers: false,
            // where it is narrow it would lie over the sheet
            panel: join
                || work.is_sheet() && window.viewport_size().width >= Look::of(cx).part.window_page_width * WIDE,
            layers: false,
            space: false,
            kept: Vec::new(),
            was_away: false,
            turn: None,
            sizes: panel::Sizes::new(window, cx),
            replacing: None,
            families: None,
            file: file::FileOf::default(),
            changed: false,
            warned: false,
            safety,
            keeping: None,
            focus,
            work,
        };
        screen.follow();
        screen
    }

    /// A copy is made soon, and again for as long as something changes meanwhile.
    fn keep_safe(&mut self, cx: &mut Context<'_, Self>) {
        if self.keeping.is_some() {
            return;
        }
        self.keeping = Some(cx.spawn(async move |screen, cx| loop {
            cx.background_executor().timer(SOON).await;
            let now = screen.update(cx, |screen: &mut Self, _| {
                let wanted = screen.changed.then(|| (screen.safety.clone(), screen.work.clone(), screen.file.changes));
                if wanted.is_none() {
                    screen.keeping = None;
                }
                wanted
            });
            let Ok(Some((safety, work, changes))) = now else { return };
            let kept = cx.background_executor().spawn(async move { safety.keep(&work) }).await;
            if let Err(error) = kept {
                tracing::warn!("no copy of the drawing is kept: {error}");
            }
            let again = screen.update(cx, |screen: &mut Self, _| {
                let again = screen.file.changes != changes;
                if !again {
                    screen.keeping = None;
                }
                again
            });
            if !matches!(again, Ok(true)) {
                return;
            }
        }));
    }

    /// The next picture is drawn on in the same way.
    fn keep_hand(&self, cx: &mut Context<'_, Self>) {
        let hand = self.work.hand.fresh();
        self.studio.update(cx, |studio, _| studio.keep_hand(hand));
    }

    /// The paints follow the marks.
    /// The inks are made when the window is drawn: a mouse tells of a movement many times between two pictures of the screen.
    fn follow(&mut self) {
        self.stale = true;
    }

    fn follow_now(&mut self) {
        if std::mem::take(&mut self.stale) {
            let Some(ground) = self.ground.as_ref().or_else(|| self.work.plain_ground()) else { return };
            self.inks.follow(ground, &self.work.paints(&*self.writer), self.work.hand.is_busy());
        }
    }

    /// It is drawn anew, but nothing about the picture changed.
    fn looked(&mut self, cx: &mut Context<'_, Self>) {
        self.follow();
        cx.notify();
    }

    /// After the ground itself changed: another colour, another size, the pointer.
    fn reground(&mut self, cx: &mut Context<'_, Self>) {
        self.gone.extend(self.ground_image.take());
        self.touched(cx);
    }

    /// Makes what lies below the marks, when it is seen for the first time or again.
    fn lay_ground(&mut self) -> Arc<RenderImage> {
        if let Some(image) = &self.ground_image {
            return image.clone();
        }
        self.ground = if self.work.plain_ground().is_some() { None } else { Some(self.work.ground_picture()) };
        let ground = self.ground.as_ref().or_else(|| self.work.plain_ground());
        let image = ground.map_or_else(|| to_image(&Bitmap::filled(1, 1, [0; 4])), to_image);
        self.stale = true;
        self.ground_image = Some(image.clone());
        image
    }

    /// Another tab is seen now, or this one is closed. What can be made again is let go: each picture would be kept several times else.
    pub fn rest(&mut self) -> Vec<Arc<RenderImage>> {
        let mut gone = std::mem::take(&mut self.gone);
        gone.extend(self.ground_image.take());
        gone.extend(self.inks.rest());
        (self.ground, self.stale) = (None, true);
        gone
    }

    /// A picture that was just taken for this sheet.
    pub fn receive(&mut self, picture: Bitmap, cx: &mut Context<'_, Self>) {
        match self.replacing.take().filter(|id| self.work.hand.sheet.get(*id).is_some()) {
            Some(id) => self.put_in_place(id, picture, cx),
            None => self.add_picture(picture, cx),
        }
    }

    /// Another picture stands where this one stood.
    fn put_in_place(&mut self, id: Id, picture: Bitmap, cx: &mut Context<'_, Self>) {
        self.work.replace_picture(id, picture);
        self.reground(cx);
    }

    pub fn add_picture(&mut self, picture: Bitmap, cx: &mut Context<'_, Self>) {
        self.work.add_picture(picture);
        (self.panel, self.zoom, self.moved) = (true, None, None);
        self.reground(cx);
    }

    /// Reads picture files and puts them on the sheet, one after the other.
    fn add_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<'_, Self>) {
        let files = self.studio.read(cx).system().files.clone();
        let job = cx
            .background_executor()
            .spawn(async move { paths.iter().map(|path| files.load_picture(path)).collect::<Vec<_>>() });
        cx.spawn(async move |screen, cx| {
            for picture in job.await {
                let _ = screen.update(cx, |screen, cx| match picture {
                    Ok(picture) => screen.add_picture(picture, cx),
                    Err(error) => screen.studio.update(cx, |_, cx| Studio::tell(error.to_string(), cx)),
                });
            }
        })
        .detach();
    }

    fn choose_files(cx: &mut Context<'_, Self>) {
        let options = gpui_kit::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |screen, cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                let _ = screen.update(cx, |screen, cx| screen.add_files(paths, cx));
            }
        })
        .detach();
    }

    fn drop_files(&mut self, paths: &ExternalPaths, cx: &mut Context<'_, Self>) {
        self.add_files(paths.paths().to_vec(), cx);
    }

    // ---- the view ----

    /// Finds the view for the room there is. Over the desktop a picture lies exactly where it was taken.
    /// Whether everything about a mark stands beside the drawing. The room for the drawing cannot tell: the panel takes a part of
    /// it, and would go as soon as it has come.
    /// Opens the panel, for its picture.
    #[cfg(test)]
    pub(super) const fn show_panel(&mut self) {
        self.panel = true;
    }

    fn has_panel_room(&self) -> bool {
        self.whole >= self.wide
    }

    fn look_from(&mut self, room: Bounds<Pixels>, scale: f32) {
        (self.room, self.scale) = (room, scale);
        if let (Place::There(monitor), Some(shot)) = (self.place, self.work.shot()) {
            self.view = View::of_monitor(&monitor, (shot.area.left, shot.area.top));
            return;
        }
        let seen = if self.crop.is_some() { self.work.whole() } else { self.work.frame() };
        let fitted = View::fitted(seen, room.size, scale);
        let zoom = self.zoom.unwrap_or(fitted.zoom);
        let origin = match (self.moved, self.zoom) {
            (Some(origin), _) => origin,
            (None, None) => fitted.origin,
            (None, Some(_)) => View::middle(seen, room.size, zoom),
        };
        self.view = View { origin, zoom };
    }

    fn at(&self, place: Point<Pixels>) -> kurbo::Point {
        let (x, y) = self.view.to_picture(place - self.room.origin);
        kurbo::Point::new(f64::from(x), f64::from(y))
    }

    /// Whether one of the handles of the chosen mark is there.
    fn is_on_handle(&self, position: Point<Pixels>, cx: &gpui_kit::App) -> bool {
        let Some((_, mark)) = self.work.hand.sheet.only_chosen() else { return false };
        let (at, reach) = (self.at(position), self.reach(cx));
        let points = match &mark.kind {
            Kind::Line { from, to } => vec![*from, *to],
            Kind::Arrow { from, to, bend, .. } => vec![*from, *to, bend.unwrap_or_else(|| from.midpoint(*to))],
            _ => {
                let (b, middle) = (mark.bounds(), mark.bounds().center());
                let across = [b.x0, middle.x, b.x1].into_iter();
                across
                    .flat_map(|x| [b.y0, middle.y, b.y1].map(|y| kurbo::Point::new(x, y)))
                    .filter(|p| *p != middle)
                    .collect()
            }
        };
        points.into_iter().any(|point| point.distance(at) <= reach)
    }

    fn reach(&self, cx: &gpui_kit::App) -> f64 {
        f64::from(self.view.reach(Look::of(cx).density.inset_wide))
    }

    /// Makes it larger or smaller; what lies at `around` stays where it is.
    fn zoom_to(&mut self, zoom: f32, around: Point<Pixels>, cx: &mut Context<'_, Self>) {
        let zoom = zoom.clamp(ZOOMS.0 / self.scale, ZOOMS.1 / self.scale);
        let inside = around - self.room.origin;
        let (x, y) = self.view.to_picture(inside);
        self.moved = Some((x - f32::from(inside.x) / zoom, y - f32::from(inside.y) / zoom));
        self.zoom = Some(zoom);
        cx.notify();
    }

    /// How large it is shown, 1 for a pixel of the picture on a pixel of the screen.
    fn share(&self) -> f32 {
        self.view.zoom * self.scale
    }

    fn show_at(&mut self, share: f32, cx: &mut Context<'_, Self>) {
        self.zoom_to(share.clamp(ZOOMS.0, ZOOMS.1) / self.scale, self.room.center(), cx);
    }

    fn zoom_by(&mut self, step: f32, cx: &mut Context<'_, Self>) {
        // the steps are quarters, so the real size is always one of them
        let share = ((self.share() + step) * 4.0).round() / 4.0;
        self.show_at(share, cx);
    }

    fn fit(&mut self, cx: &mut Context<'_, Self>) {
        (self.zoom, self.moved) = (None, None);
        cx.notify();
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let way = event.delta.pixel_delta(window.line_height());
        if self.place != Place::Window {
            self.thicken(if f32::from(way.y) > 0.0 { 1.0 } else { -1.0 }, cx);
            return;
        }
        if event.modifiers.control || event.modifiers.platform {
            let step = if f32::from(way.y) > 0.0 { 1.1 } else { 1.0 / 1.1 };
            self.zoom_to(self.view.zoom * step, event.position, cx);
            return;
        }
        let (x, y) = self.view.origin;
        self.moved = Some((x - f32::from(way.x) / self.view.zoom, y - f32::from(way.y) / self.view.zoom));
        self.zoom = Some(self.view.zoom);
        cx.notify();
    }

    /// The brackets do it everywhere. Over the desktop there is nothing to scroll, so the wheel makes the line thicker or thinner, and words larger or smaller.
    fn thicken(&mut self, by: f64, cx: &mut Context<'_, Self>) {
        let hand = &self.work.hand;
        let worded = match hand.sheet.only_chosen() {
            Some((_, mark)) => matches!(mark.kind, Kind::Text { .. } | Kind::Sign { .. }),
            None if hand.tool() == Tool::Choose => return,
            None => matches!(hand.tool(), Tool::Text | Tool::Sign),
        };
        let room = if worded { WORDS_ROOM } else { LINE_ROOM };
        self.restyle(
            |style| {
                let size = if worded { &mut style.words } else { &mut style.line };
                *size = (*size + by).clamp(room.0, room.1);
            },
            cx,
        );
    }

    // ---- the mouse ----

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        // the panel about a mark stays for the next one; what is open below the bar goes
        self.open = self.open.filter(|open| *open == Open::More && self.has_file());
        (self.file.menu, self.asked_at) = (false, None);
        window.focus(&self.focus, cx);
        self.words = None;
        let at = self.at(event.position);
        if event.button == MouseButton::Middle || self.space {
            self.drag = Some(Drag::View { from: event.position, origin: self.view.origin });
            return;
        }
        if let Some(before) = self.crop {
            self.drag = Some(if begins_anew(before, at, self.crop_room()) {
                Drag::NewFrame { from: at }
            } else {
                Drag::Frame { side: None, from: at, before }
            });
            return;
        }
        let writer = self.writer.clone();
        let reach = self.reach(cx);
        if let Some(side) = self.frame_side(at, reach) {
            self.drag = Some(Drag::Frame { side: Some(side), from: at, before: self.work.frame() });
            return;
        }
        let there = self.work.hand.sheet.at(at, reach);
        // with another tool in hand only the chosen words are opened
        let chosen = there.is_some_and(|id| self.work.hand.sheet.chosen().contains(&id));
        let opens = event.click_count == 2 && (chosen || self.work.hand.tool() == Tool::Choose);
        if opens && there.is_some_and(|id| self.work.hand.open_words(id)) {
            self.type_words(window, cx);
            self.looked(cx);
            return;
        }
        // a drag with Shift chooses several marks, as it does in a window
        let empty = self.work.hand.sheet.at(at, reach).is_none();
        if empty && !event.modifiers.shift && self.moves_frame() && self.work.frame().contains(at) {
            self.work.hand.finish_typing(&*writer);
            self.work.hand.sheet.choose([]);
            let before = self.work.frame();
            // a chosen mark kept its side from being found above
            self.drag = Some(Drag::Frame { side: stage::side_at(before, at, reach), from: at, before });
            self.follow();
            cx.notify();
            return;
        }
        // the wrong part was taken: a drag beside it takes another one
        let beside = empty && !event.modifiers.shift && self.frame_is_free() && !self.work.frame().contains(at);
        if beside {
            self.drag = Some(Drag::NewFrame { from: at });
            return;
        }
        // words and signs beside the picture would be in no file, and nobody would see them
        let hand = &mut self.work.hand;
        if matches!(hand.tool(), Tool::Text | Tool::Sign) && hand.typing().is_none() && !self.work.frame().contains(at)
        {
            self.work.hand.sheet.choose([]);
            self.follow();
            cx.notify();
            return;
        }
        match self.work.hand.press(at, held(event.modifiers), reach, &*writer) {
            Asked::Nothing => {}
            Asked::Type => self.type_words(window, cx),
            Asked::View => self.drag = Some(Drag::View { from: event.position, origin: self.view.origin }),
            Asked::Colour(at) => {
                if let Some(colour) = self.work.colour_at(at) {
                    self.restyle(|style| style.colour = colour, cx);
                }
                let before = self.work.hand.waiting();
                self.work.hand.take(before, &*writer);
            }
        }
        self.follow();
        cx.notify();
    }

    /// A press with the other button: what lies there is chosen, and everything that can be done with it is shown.
    fn press_other(&mut self, event: &MouseDownEvent, cx: &mut Context<'_, Self>) {
        let (at, reach) = (self.at(event.position), self.reach(cx));
        if let Some(id) = self.work.hand.sheet.at(at, reach) {
            if !self.work.hand.sheet.chosen().contains(&id) {
                self.work.hand.sheet.choose([id]);
            }
            self.asked_at = Some(event.position);
            cx.notify();
        }
    }

    /// The side of the frame at this place, as long as no mark lies there and no tool is taken. Only where the picture was just
    /// taken: in a window the frame is the edge of the picture.
    fn frame_side(&self, at: kurbo::Point, reach: f64) -> Option<usize> {
        if !self.frame_is_free() || self.work.hand.sheet.at(at, reach).is_some() {
            return None;
        }
        stage::side_at(self.work.frame(), at, reach)
    }

    /// Whether the mouse and the arrows are for the part that was taken, and not for a mark on it.
    fn frame_is_free(&self) -> bool {
        let hand = &self.work.hand;
        self.place != Place::Window && hand.tool() == Tool::Choose && hand.sheet.chosen().is_empty()
    }

    /// Whether the part that was taken can be moved as a whole: only where it was taken, and only if there is room to go.
    fn moves_frame(&self) -> bool {
        let free = self.crop.is_none() && self.work.hand.tool() == Tool::Choose;
        free && self.frame_room(self.work.frame()).is_some_and(|room| room != self.work.frame())
    }

    /// Where the frame can be moved to over the desktop: its monitor, as the tools beside it are seen only there, and what
    /// it covers already.
    fn frame_room(&self, before: Rect) -> Option<Rect> {
        let (Place::There(monitor), Some(shot)) = (self.place, self.work.shot()) else { return None };
        let start = (f64::from(monitor.area.left - shot.area.left), f64::from(monitor.area.top - shot.area.top));
        let size = (f64::from(monitor.area.width), f64::from(monitor.area.height));
        Some(Rect::from_origin_size(start, size).union(before).intersect(self.work.whole()))
    }

    fn move_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
        match self.drag {
            Some(Drag::View { from, origin }) => {
                let way = event.position - from;
                let zoom = self.view.zoom;
                self.moved = Some((origin.0 - f32::from(way.x) / zoom, origin.1 - f32::from(way.y) / zoom));
                self.zoom = Some(zoom);
                cx.notify();
            }
            Some(Drag::Frame { side, from, before }) => {
                let to = self.at(event.position);
                let whole = self.crop_room();
                let moved = self.crop.is_none() && side.is_none();
                let room = self.frame_room(before).filter(|_| moved).unwrap_or(whole);
                let frame = pull_frame(before, side, to - from, self.ratio, room);
                if self.crop.is_some() {
                    // on whole pixels, so that its size is told as it will be
                    self.crop = Some(whole_pixels(frame));
                } else {
                    self.work.reframe(frame);
                }
                cx.notify();
            }
            Some(Drag::NewFrame { from }) => {
                let to = self.at(event.position);
                let (ratio, whole) = (bars::RATIOS[self.ratio], self.crop_room());
                if self.crop.is_some() {
                    self.crop = new_frame(from, to, ratio, whole).map(whole_pixels).or(self.crop);
                } else if let Some(frame) =
                    new_frame(from, to, None, self.frame_room(self.work.frame()).unwrap_or(whole))
                {
                    self.work.reframe(frame);
                }
                cx.notify();
            }
            None if self.work.hand.is_busy() => {
                let (at, reach, writer) = (self.at(event.position), self.reach(cx), self.writer.clone());
                self.work.hand.move_to(at, held(event.modifiers), reach, &*writer);
                if self.work.hand.sheet.is_changing() {
                    self.touched(cx);
                } else {
                    self.looked(cx);
                }
            }
            None => {}
        }
    }

    fn release(&mut self, _: &MouseUpEvent, cx: &mut Context<'_, Self>) {
        if self.drag.take().is_some() || !self.work.hand.is_busy() {
            return;
        }
        let writer = self.writer.clone();
        self.work.hand.release(&*writer);
        if let Some((id, _)) = self.work.hand.sheet.only_chosen() {
            let before = self.work.whole();
            self.work.dropped(id);
            if self.work.is_sheet() && self.work.whole() != before {
                self.reground(cx);
            }
        }
        self.follow();
        cx.notify();
    }

    fn grab(&mut self, handle: Handle, event: &MouseDownEvent, cx: &mut Context<'_, Self>) {
        let at = self.at(event.position);
        self.work.hand.grab(handle, at);
        cx.notify();
    }

    // ---- words ----

    /// Puts a field over the mark, in which its words are typed with every key of the keyboard and any language.
    fn type_words(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(typing) = self.work.hand.typing().cloned() else { return };
        let example = typing.text == EXAMPLE;
        let state = cx.new(|cx| TextareaState::new(window, cx).default_value(typing.text));
        let follow = cx.subscribe_in(&state, window, |screen, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let (text, writer) = (state.read(cx).value().to_string(), screen.writer.clone());
                screen.work.hand.type_words(text, &*writer);
                screen.touched(cx);
            }
        });
        state.update(cx, |state, cx| {
            state.focus(window, cx);
            if example {
                // what stands in a new bubble is only an example, so the first letter takes its place
                state.select_all(window, cx);
            }
        });
        // the press that led here would take the focus away from the new field
        cx.stop_propagation();
        self.words = Some(Words { state, _follow: follow });
    }

    /// Begins a text at a place and types it, for its picture.
    #[cfg(test)]
    pub(super) fn types(&mut self, at: (f64, f64), words: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        let writer = self.writer.clone();
        self.work.hand.take(Tool::Text, &*writer);
        self.work.hand.press(at.into(), Held::default(), 0.0, &*writer);
        self.work.hand.type_words(words.to_owned(), &*writer);
        self.type_words(window, cx);
    }

    fn finish_words(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.words.take().is_some() {
            let writer = self.writer.clone();
            self.work.hand.finish_typing(&*writer);
            window.focus(&self.focus, cx);
            self.keep_hand(cx);
            self.looked(cx);
        }
    }

    // ---- what is in hand ----

    fn change_sheet(&mut self, change: impl FnOnce(&mut Work), cx: &mut Context<'_, Self>) {
        let place = |work: &Work| (work.whole(), work.ground());
        let rest = |work: &Work| (work.frame(), work.order(), work.is_numbered());
        let (before, others, marks) = (place(&self.work), rest(&self.work), self.work.hand.sheet.items().to_vec());
        change(&mut self.work);
        if place(&self.work) != before {
            self.reground(cx);
        } else if rest(&self.work) != others || self.work.hand.sheet.items() != marks {
            self.touched(cx);
        } else {
            // such as another colour for what is drawn next
            self.keep_hand(cx);
            self.looked(cx);
        }
    }

    fn choose_mark(&mut self, id: Id, cx: &mut Context<'_, Self>) {
        self.take(Tool::Choose, cx);
        self.work.hand.sheet.choose([id]);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<'_, Self>) {
        self.words = None;
        self.change_sheet(Work::undo, cx);
    }

    fn redo(&mut self, cx: &mut Context<'_, Self>) {
        self.words = None;
        self.change_sheet(Work::redo, cx);
    }

    /// What can be kept by a crop.
    fn crop_room(&self) -> Rect {
        let of = self.crop_of.and_then(|id| self.work.crop_room(id));
        of.map_or_else(|| self.work.whole(), |room| room.intersect(self.work.whole()))
    }

    /// Crops the chosen picture of a sheet, and leaves the sheet as it is.
    fn crop_chosen(&mut self, cx: &mut Context<'_, Self>) {
        let chosen = self.work.hand.sheet.only_chosen().map(|(id, _)| id);
        let id = chosen.filter(|id| self.work.is_sheet() && self.work.crop_room(*id).is_some());
        self.take(Tool::Crop, cx);
        if id.is_some() {
            self.crop_of = id;
            self.crop = Some(whole_pixels(self.crop_room()));
        }
    }

    fn agree_crop(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(frame) = self.crop.take() {
            match self.crop_of.take() {
                Some(id) => self.change_sheet(|work| work.crop_picture(id, frame), cx),
                None => self.work.crop(frame),
            }
            self.take(self.work.hand.waiting(), cx);
            self.fit(cx);
            self.touched(cx);
        }
    }

    // ---- the ends ----

    #[must_use]
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// What was drawn so far.
    #[must_use]
    pub fn drawn(&self) -> Work {
        self.work.clone()
    }

    pub fn copy(&mut self, cx: &mut Context<'_, Self>) {
        if self.place == Place::Window {
            // a copy is not a file: what was drawn is still lost when it is closed
            self.studio.update(cx, |studio, cx| studio.copy_work(&self.work, cx));
        } else {
            self.changed = false;
            cx.emit(DrawEvent::Copy(self.work.clone()));
        }
    }

    /// Goes at once when nothing would be lost. A window asks what is to become of the changes; over the desktop a second time is
    /// enough.
    pub fn close(&mut self, cx: &mut Context<'_, Self>) {
        if self.has_file() {
            self.leave(cx);
            return;
        }
        if self.changed && !std::mem::replace(&mut self.warned, true) {
            cx.notify();
            return;
        }
        cx.emit(DrawEvent::Close);
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.asked_at.take().is_some() {
            cx.notify();
            return;
        }
        let writer = self.writer.clone();
        if self.file.is_asking() {
            self.give_question_up(window, cx);
        } else if std::mem::take(&mut self.file.menu) {
            cx.notify();
        } else if self.words.is_some() {
            self.finish_words(window, cx);
        } else if is_typing(window) {
            // a number that is typed at the side
            window.focus(&self.focus, cx);
        } else if self.open.take().is_some() {
            cx.notify();
        } else if self.crop.is_some() {
            self.take(self.work.hand.waiting(), cx);
        } else if self.work.hand.escape(&*writer) {
            self.follow();
            cx.notify();
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
        } else if self.place != Place::Window {
            // a tab stays: one Escape too many is quickly pressed
            self.close(cx);
        }
    }

    // ---- the keyboard ----

    fn key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<'_, Self>) {
        if event.keystroke.key == "space" && std::mem::take(&mut self.space) {
            cx.notify();
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        let main = keys.control || keys.platform;
        if key == "escape" {
            self.escape(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.file.is_asking() {
            if key == "enter" {
                self.answer_by_key(cx);
                cx.stop_propagation();
            }
            return;
        }
        // a number is done with Enter, and the next letter is a tool again
        if key == "enter" && self.words.is_none() && is_typing(window) {
            window.focus(&self.focus, cx);
            return;
        }
        // what is being typed is part of what is saved
        if main && key == "s" {
            self.finish_words(window, cx);
            window.focus(&self.focus, cx);
        }
        // everything else belongs to the words while they are typed
        if self.words.is_some() || is_typing(window) {
            return;
        }
        let step = if keys.shift { 10.0 } else { 1.0 };
        match (main, key) {
            (true, "z") if keys.shift => self.redo(cx),
            (true, "z") => self.undo(cx),
            (true, "y") => self.redo(cx),
            (true, "s") if !self.has_file() => cx.emit(DrawEvent::Save(self.work.clone())),
            (true, "s") if keys.shift => self.ask_name(false, cx),
            (true, "s") => self.save(false, cx),
            // over the desktop it is always the picture that is wanted, also right after something was drawn on it
            (true, "c") if self.place != Place::Window => self.copy(cx),
            (true, "c") => {
                self.keep_marks(cx);
                if self.kept.is_empty() {
                    self.copy(cx);
                }
            }
            (true, "x") => {
                self.keep_marks(cx);
                self.change_sheet(|work| work.hand.sheet.remove_chosen(), cx);
            }
            (true, "v") if !keys.shift => self.paste(cx),
            (true, "d") => self.change_sheet(|work| work.hand.sheet.duplicate_chosen(), cx),
            (true, "a") => {
                let all: Vec<Id> = self.work.hand.sheet.items().iter().map(|item| item.id).collect();
                self.take(Tool::Choose, cx);
                self.work.hand.sheet.choose(all);
            }
            (true, "0") => self.fit(cx),
            (true, "1") => self.show_at(1.0, cx),
            (true, "=" | "+") => self.zoom_by(0.25, cx),
            (true, "-") => self.zoom_by(-0.25, cx),
            (false, "f11") if self.place == Place::Window => window.toggle_fullscreen(),
            (false, "[") => self.thicken(-1.0, cx),
            (false, "]") => self.thicken(1.0, cx),
            (false, "space") => self.space = true,
            (false, "delete" | "backspace") => self.change_sheet(|work| work.hand.sheet.remove_chosen(), cx),
            (false, "enter") if self.crop.is_some() => self.agree_crop(cx),
            // the tools over the desktop are done with one key
            (false, "enter") if self.place != Place::Window => self.copy(cx),
            (false, "enter") => {
                let one = self.work.hand.sheet.only_chosen().map(|(id, _)| id);
                if one.is_some_and(|id| self.work.hand.open_words(id)) {
                    self.type_words(window, cx);
                }
            }
            (false, "left" | "right" | "up" | "down") if self.frame_is_free() => self.nudge_frame(key, keys.shift, cx),
            (false, "left") => self.nudge((-step, 0.0), cx),
            (false, "right") => self.nudge((step, 0.0), cx),
            (false, "up") => self.nudge((0.0, -step), cx),
            (false, "down") => self.nudge((0.0, step), cx),
            (false, letter) if keys == Modifiers::default() => {
                let Some(tool) = bars::tool_of(letter) else { return };
                self.take(tool, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn nudge(&mut self, way: (f64, f64), cx: &mut Context<'_, Self>) {
        self.change_sheet(|work| work.hand.sheet.move_chosen(way.into()), cx);
    }

    /// The part that was taken goes one pixel on; with Shift its lower right corner does, so it becomes larger or smaller.
    fn nudge_frame(&mut self, key: &str, resize: bool, cx: &mut Context<'_, Self>) {
        let way = match key {
            "left" => Vec2::new(-1.0, 0.0),
            "right" => Vec2::new(1.0, 0.0),
            "up" => Vec2::new(0.0, -1.0),
            _ => Vec2::new(0.0, 1.0),
        };
        let before = self.work.frame();
        let corner = resize.then_some(stage::LAST_CORNER);
        let room = self.frame_room(before).unwrap_or_else(|| self.work.whole());
        self.work.reframe(pull_frame(before, corner, way, 0, room));
        cx.notify();
    }

    /// Marks that were copied here come first, else a picture from the clipboard. After another window it is the other way round:
    /// what was copied last is what is meant.
    fn paste(&mut self, cx: &mut Context<'_, Self>) {
        // a window can be left and come back to so quickly that nobody tells it
        let turn = self.studio.read(cx).system().clipboard.turn();
        let newer = if turn.is_some() { turn != self.turn } else { self.was_away };
        if !self.kept.is_empty() && !newer {
            self.paste_marks(cx);
            return;
        }
        let system = self.studio.read(cx).system().clone();
        let job = cx.background_executor().spawn(async move { system.clipboard.picture() });
        cx.spawn(async move |screen, cx| {
            let picture = job.await.ok().flatten();
            let _ = screen.update(cx, |screen, cx| match picture {
                Some(picture) => screen.add_picture(picture, cx),
                None => screen.paste_marks(cx),
            });
        })
        .detach();
    }

    fn keep_marks(&mut self, cx: &gpui_kit::App) {
        self.kept = self.work.hand.sheet.taken_along();
        (self.was_away, self.turn) = (false, self.studio.read(cx).system().clipboard.turn());
    }

    fn paste_marks(&mut self, cx: &mut Context<'_, Self>) {
        if !self.kept.is_empty() {
            let kept = self.kept.clone();
            self.change_sheet(|work| work.hand.sheet.paste(&kept), cx);
        }
    }
}
