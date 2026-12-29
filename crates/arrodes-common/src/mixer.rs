//! Lays everything over the pictures of a video that is not on the screen itself: what was drawn, the face, the clicks and the
//! pressed keys. It is the same on every system: a system hands in its raw picture and takes the mixed one.

use std::sync::Arc;
use std::time::{Duration, Instant};

use am_tokens::window::{theme, Rgba, BORDER_WIDTH, COMFORTABLE, INK, RADIUS, TEXT_STYLES, THEMES};
use am_tokens::{Roles, Shade};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::{Face, FaceLook, FaceShape};
use arrodes_core::drawing::mark::Colour;
use arrodes_core::drawing::scene::{Paint, Writer};
use arrodes_core::port::Extras;
use arrodes_core::settings::{KeysLook, KeysPlace, KeysStyle};
use arrodes_core::typed::{Press, Typed};
use kurbo::{Affine, Circle, Point, Rect, RoundedRect, Shape, Size};

use crate::easel::{masked, paint};

/// How many seconds keys stay after the press.
const KEYS_STAY: u64 = 2;
/// How long the mark of a click stays after the button is up, in milliseconds.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "some hundred milliseconds")]
pub(crate) const CLICK_STAYS: u64 = INK.pointer_stay as u64;
/// The ring of a click: large enough to be seen around the pointer, small enough to hide nothing beside it.
#[allow(clippy::cast_lossless, reason = "a constant cannot be made with From")]
const CLICK_SIZE: f64 = COMFORTABLE.icon as f64;
/// The ring that is there all the time, a little around that of a click.
#[allow(clippy::cast_lossless, reason = "a constant cannot be made with From")]
pub const HALO_SIZE: f64 = COMFORTABLE.icon_lg as f64;
const CLICK: Colour = Colour::of(INK.pointer_fill);
const CLICK_LINE: Colour = Colour::of(INK.pointer_line);
/// What is laid over a video has the colours of this theme, so that it looks the same whoever makes it.
const THEME: &str = "github";
const WHITE: Colour = Colour::of(INK.pen_white);
/// How exactly curves are followed.
const FINE: f64 = 0.1;

/// What the person did, in pixels of the desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Keys(Press),
    Down((i32, i32)),
    Up,
}

/// Tells one state of what is laid over a picture from another. While it stays the same, a still picture need not be mixed again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stamp {
    changes: u64,
    keys: bool,
    click: bool,
    face: Option<u64>,
}

/// A picture that is laid over another one, and where its upper left corner stands.
pub(crate) struct Laid {
    pub picture: Bitmap,
    pub left: i32,
    pub top: i32,
}

/// The face as it was made last, and from what.
struct Made {
    number: u64,
    place: Area,
    look: FaceLook,
    laid: Laid,
}

pub struct Mixer {
    writer: Arc<dyn Writer>,
    /// 1.0 for a screen at 100%.
    scale: f64,
    style: KeysStyle,
    /// Where the pointer is in the newest picture, in pixels of the desktop.
    pointer: Option<(i32, i32)>,
    changes: u64,
    typed: Typed,
    keys: Option<(String, Instant)>,
    keys_made: Option<(String, (u32, u32), Laid)>,
    click: Option<((i32, i32), Instant)>,
    held: bool,
    drawing: Option<Arc<Bitmap>>,
    face: Option<Face>,
    face_made: Option<Made>,
}

impl Mixer {
    #[must_use]
    pub fn new(writer: Arc<dyn Writer>, scale: f32, keys_place: KeysPlace, keys_look: KeysLook) -> Self {
        Self {
            writer,
            scale: f64::from(scale.max(0.5)),
            style: KeysStyle {
                place: keys_place,
                look: keys_look,
                seconds: KEYS_STAY,
                typed: true,
                ..KeysStyle::default()
            },
            pointer: None,
            changes: 0,
            typed: Typed::default(),
            keys: None,
            keys_made: None,
            click: None,
            held: false,
            drawing: None,
            face: None,
            face_made: None,
        }
    }

    pub fn hear(&mut self, heard: Heard) {
        let now = Instant::now();
        self.changes += 1;
        match heard {
            Heard::Keys(press) if !self.takes(&press) => {}
            Heard::Keys(press) => {
                self.typed.press(&press, now);
                self.keys = Some((self.typed.shown().to_owned(), now));
            }
            Heard::Down(place) => (self.click, self.held) = (Some((place, now)), true),
            Heard::Up => {
                self.held = false;
                self.click = self.click.map(|(place, _)| (place, now));
            }
        }
    }

    /// Lets go of the keys and the click that were heard, as when a pause begins: what comes afterwards has nothing to do with them.
    pub fn forget(&mut self) {
        self.changes += 1;
        (self.typed, self.keys) = (Typed::default(), None);
        (self.click, self.held) = (None, false);
    }

    pub fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>) {
        self.changes += 1;
        self.drawing = drawing;
    }

    /// The keys that are laid over the video now.
    #[must_use]
    pub fn shown_keys(&self) -> Option<&str> {
        self.keys.as_ref().filter(|(_, at)| at.elapsed() < self.stay()).map(|(text, _)| text.as_str())
    }

    pub fn style_keys(&mut self, style: KeysStyle) {
        self.changes += 1;
        (self.style, self.keys_made) = (style, None);
    }

    /// Whether these keys are shown at all: the person may want shortcuts alone.
    #[must_use]
    pub fn takes(&self, press: &Press) -> bool {
        self.style.typed || press.is_shortcut()
    }

    fn stay(&self) -> Duration {
        Duration::from_secs(self.style.seconds)
    }

    pub fn show_face(&mut self, face: Option<Face>) {
        self.changes += 1;
        (self.face, self.face_made) = (face, None);
    }

    /// Changes whenever the next picture would look different although the screen stands still, also when the camera has a new
    /// picture.
    #[must_use]
    pub fn stamp(&self, extras: Extras) -> Stamp {
        let keys = extras.keys && self.keys.as_ref().is_some_and(|(_, at)| at.elapsed() < self.stay());
        let click = extras.clicks && self.shows_click();
        let face = self.face.as_ref().filter(|_| extras.webcam).and_then(|face| face.camera.newest()).map(|(n, _)| n);
        Stamp { changes: self.changes, keys, click, face }
    }

    /// Where the pointer is in the newest picture: the mark of a click and the ring go along with it.
    pub fn point(&mut self, place: (i32, i32)) {
        if self.pointer.replace(place) != Some(place) {
            self.changes += 1;
        }
        if self.shows_click() {
            if let Some((at, _)) = self.click.as_mut().filter(|(at, _)| *at != place) {
                *at = place;
                self.changes += 1;
            }
        }
    }

    fn shows_click(&self) -> bool {
        self.click.is_some_and(|(_, at)| self.held || at.elapsed() < Duration::from_millis(CLICK_STAYS))
    }

    /// Lays everything over a picture of the video. `to_picture` turns a place of the desktop into one in the picture.
    pub fn mix(&mut self, picture: &mut Bitmap, extras: Extras, to_picture: impl Fn((i32, i32)) -> Option<(i32, i32)>) {
        if let Some(drawing) = &self.drawing {
            lay(picture, drawing, 0, 0);
        }
        if extras.webcam {
            self.mix_face(picture);
        }
        let halo = self.pointer.filter(|_| extras.halo);
        if let Some((x, y)) = halo.and_then(&to_picture) {
            draw_halo(picture, Point::new(x.into(), y.into()), self.scale);
        }
        let click = self.click.filter(|_| extras.clicks && self.shows_click());
        if let Some((x, y)) = click.and_then(|(place, _)| to_picture(place)) {
            self.mix_click(picture, Point::new(x.into(), y.into()));
        }
        let shown = self.keys.as_ref().filter(|(_, at)| extras.keys && at.elapsed() < self.stay());
        if let Some(text) = shown.map(|(text, _)| text.clone()) {
            self.mix_keys(picture, text);
        }
    }

    fn mix_click(&self, picture: &mut Bitmap, at: Point) {
        ring(picture, at, self.scale);
    }

    fn mix_face(&mut self, picture: &mut Bitmap) {
        let Some(face) = &self.face else { return };
        let Some((number, newest)) = face.camera.newest() else { return };
        let made = self.face_made.as_ref();
        if made.is_none_or(|made| (made.number, made.place, made.look) != (number, face.place, face.look)) {
            let Some(laid) = make_face(&newest, face.place, face.look, self.scale) else { return };
            self.face_made = Some(Made { number, place: face.place, look: face.look, laid });
        }
        if let Some(Made { laid, .. }) = &self.face_made {
            lay(picture, &laid.picture, laid.left, laid.top);
        }
    }

    fn mix_keys(&mut self, picture: &mut Bitmap, text: String) {
        let size = (picture.width(), picture.height());
        if self.keys_made.as_ref().is_none_or(|(made, room, _)| (made, room) != (&text, &size)) {
            let Some(laid) = make_keys(&*self.writer, &text, size, self.scale, self.style) else { return };
            self.keys_made = Some((text, size, laid));
        }
        if let Some((_, _, laid)) = &self.keys_made {
            lay(picture, &laid.picture, laid.left, laid.top);
        }
    }
}

fn colours() -> &'static Roles<Rgba> {
    &theme(THEME).unwrap_or(THEMES[0]).on(Shade::Dark).colors
}

fn ink(colour: Rgba) -> Colour {
    Colour([colour.r, colour.g, colour.b])
}

/// The ring that goes along with the pointer. A click fills it more strongly.
pub fn draw_halo(picture: &mut Bitmap, at: Point, scale: f64) {
    let circle = Circle::new(at, HALO_SIZE * scale).to_path(FINE);
    let line =
        Paint::Line { path: circle.clone(), width: line_width(scale), dashes: None, colour: CLICK_LINE, opacity: 1.0 };
    paint(picture, &[Paint::Surface { path: circle, colour: CLICK, opacity: f64::from(INK.pointer_halo) }, line]);
}

fn line_width(scale: f64) -> f64 {
    f64::from(BORDER_WIDTH.focus) * scale
}

/// The mark of a click.
pub(crate) fn ring(picture: &mut Bitmap, at: Point, scale: f64) {
    let circle = Circle::new(at, CLICK_SIZE * scale).to_path(FINE);
    let line =
        Paint::Line { path: circle.clone(), width: line_width(scale), dashes: None, colour: CLICK_LINE, opacity: 1.0 };
    paint(picture, &[Paint::Surface { path: circle, colour: CLICK, opacity: f64::from(INK.pointer_click) }, line]);
}

/// What is written for a press: its keys, how often it was pressed, and whether it is a word that was typed.
fn keys_of(text: &str) -> (Vec<String>, Option<&str>, bool) {
    let (press, times) = text.split_once(" × ").map_or((text, None), |(press, times)| (press, Some(times)));
    let keys: Vec<String> = press.split(" + ").map(str::to_owned).collect();
    let typed = keys.len() == 1 && times.is_none() && press.chars().count() != 1 && press.contains(char::is_lowercase);
    (keys, times, typed)
}

/// The keys of a press beside each other on one plate, the last one filled. Typed words stand on the plate alone.
pub(crate) fn make_keys(
    writer: &dyn Writer,
    text: &str,
    room: (u32, u32),
    scale: f64,
    style: KeysStyle,
) -> Option<Laid> {
    let KeysStyle { place, at, look, .. } = style;
    let scale = scale * style.factor();
    let long = |token: f32| f64::from(token) * scale;
    let (d, c) = (&COMFORTABLE, colours());
    let (height, side) = (long(TEXT_STYLES.heading_20.size), long(d.control_lg));
    let (gap, inset, around) = (long(d.inline_gap), long(d.inset), long(d.inset_wide));
    let margin = long(d.region_gap) + around;
    let (mut keys, times, typed) = keys_of(text);
    let last = keys.len() - 1;
    keys.extend(times.map(|times| format!("× {times}")));
    let written: Vec<_> = keys.iter().map(|key| writer.write(key, height)).collect();
    let widths: Vec<f64> = written.iter().map(|w| (w.size.width + 2.0 * around).max(side)).collect();
    let spaces = f64::from(u32::try_from(keys.len()).ok()?.saturating_sub(1)) * gap;
    let whole = Size::new((widths.iter().sum::<f64>() + spaces + 2.0 * inset).ceil(), (side + 2.0 * inset).ceil());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few hundred pixels")]
    let mut picture = Bitmap::filled(whole.width as u32, whole.height as u32, [0; 4]);
    let plate = RoundedRect::from_rect(whole.to_rect(), long(RADIUS.overlay)).to_path(FINE);
    // typed words always need something behind them
    let plated = look != KeysLook::Caps || typed;
    let mut paints: Vec<Paint> = plated
        .then_some(Paint::Surface { path: plate, colour: ink(c.surface_overlay), opacity: 1.0 })
        .into_iter()
        .collect();
    let mut left = inset;
    for (i, (writing, width)) in written.iter().zip(&widths).enumerate() {
        let cap = Rect::from_origin_size((left, inset), (*width, side));
        let filled = look == KeysLook::Filled && i == last && !typed;
        let tint = ink(if filled { c.text_inverse } else { c.text_primary });
        if i <= last && !typed && look != KeysLook::Plate || !plated {
            let path = RoundedRect::from_rect(cap, long(RADIUS.control)).to_path(FINE);
            paints.push(Paint::Surface {
                path,
                colour: ink(if filled { c.text_primary } else { c.surface_active }),
                opacity: 1.0,
            });
        }
        let at = cap.center() - writing.size.to_vec2() / 2.0;
        let letters = Affine::translate(at.to_vec2()) * writing.letters.clone();
        paints.push(Paint::Surface { path: letters, colour: tint, opacity: 1.0 });
        left += width + gap;
    }
    paint(&mut picture, &paints);
    let (across, down) = (f64::from(room.0), f64::from(room.1));
    let left = match place {
        KeysPlace::Center => (across - whole.width) / 2.0,
        KeysPlace::Left => margin,
        KeysPlace::Right => across - whole.width - margin,
    };
    let top = down - whole.height - margin;
    let stand = |thousandths: u32, room: f64, long: f64| {
        (f64::from(thousandths) / 1000.0 * room - long / 2.0).min(room - long).max(0.0)
    };
    let (left, top) = at.map_or((left, top), |(x, y)| (stand(x, across, whole.width), stand(y, down, whole.height)));
    #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
    let (left, top) = (left as i32, top as i32);
    Some(Laid { picture, left, top })
}

/// The keys as they will be in the video, for showing them on the screen.
#[must_use]
pub fn keys_picture(writer: &dyn Writer, text: &str, scale: f32, style: KeysStyle) -> Option<Bitmap> {
    make_keys(writer, text, (1, 1), f64::from(scale), style).map(|laid| laid.picture)
}

/// The face as it will be in the video, without the room for its shadow: for showing it on the screen.
#[must_use]
pub fn face_picture(camera: &Bitmap, place: Area, look: FaceLook, scale: f64) -> Option<Bitmap> {
    let Laid { picture, left, top } = make_face(camera, place, FaceLook { shadow: false, ..look }, scale)?;
    picture.crop(Area { left: place.left - left, top: place.top - top, ..place })
}

/// The part of the camera's picture that fills the place, in its shape, with its line and shadow.
pub(crate) fn make_face(camera: &Bitmap, place: Area, look: FaceLook, scale: f64) -> Option<Laid> {
    if place.width < 8 || place.height < 8 {
        return None;
    }
    // around it is room for the shadow
    let edge = (24.0 * scale).ceil();
    let (width, height) = (f64::from(place.width), f64::from(place.height));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few hundred pixels")]
    let mut picture = Bitmap::filled((width + 2.0 * edge) as u32, (height + 2.0 * edge) as u32, [0; 4]);
    let rect = Rect::from_origin_size((edge, edge), (width, height));
    let shorter = width.min(height) / 2.0;
    let round =
        if look.shape == FaceShape::Round { shorter } else { shorter * f64::from(look.corners.min(100)) / 100.0 };
    let shape = RoundedRect::from_rect(rect, round).to_path(FINE);
    if look.shadow {
        // the widest lies lowest
        let layers = INK.face_shadow.iter().rev().map(|layer| Paint::Line {
            path: Affine::translate((f64::from(layer.x) * scale, f64::from(layer.y) * scale)) * shape.clone(),
            width: f64::from(layer.blur) * scale,
            dashes: None,
            colour: Colour::of(layer.color),
            opacity: f64::from(layer.color.a) / 255.0,
        });
        paint(&mut picture, &layers.collect::<Vec<_>>());
    }
    // it fills the place: what does not fit is cut off at both sides
    let (across, down) = (f64::from(camera.width()), f64::from(camera.height()));
    let fill = (width / across).max(height / down);
    let turn = |back: bool| if back { -1.0 } else { 1.0 };
    // upside down is turned by half, which also swaps the sides
    let (x, y) = (turn(look.mirrored != look.upside_down), turn(look.upside_down));
    let stands = Affine::translate(rect.center().to_vec2())
        * Affine::scale_non_uniform(x * across * fill, y * down * fill)
        * Affine::translate((-0.5, -0.5));
    masked(&mut picture, camera, stands, &shape);
    if look.border {
        let line = Paint::Line {
            path: shape,
            width: f64::from(INK.face_line) * scale,
            dashes: None,
            colour: WHITE,
            opacity: 1.0,
        };
        paint(&mut picture, &[line]);
    }
    #[allow(clippy::cast_possible_truncation, reason = "a few pixels")]
    let edge = edge as i32;
    Some(Laid { picture, left: place.left - edge, top: place.top - edge })
}

/// Lays one picture over another. Its colours are multiplied by how much they cover.
pub(crate) fn lay(under: &mut Bitmap, over: &Bitmap, left: i32, top: i32) {
    let area = Area { left, top, width: over.width(), height: over.height() };
    let Some(seen) = area.within(under.bounds()) else { return };
    let (wide, from_wide) = (under.width() as usize, over.width() as usize);
    let (skip_x, skip_y) = (seen.left.abs_diff(left) as usize, seen.top.abs_diff(top) as usize);
    let (to_x, to_y) = (seen.left.unsigned_abs() as usize, seen.top.unsigned_abs() as usize);
    let length = seen.width as usize * 4;
    let source = over.bgra();
    let target = under.bgra_mut();
    for y in 0..seen.height as usize {
        let from = ((skip_y + y) * from_wide + skip_x) * 4;
        let to = ((to_y + y) * wide + to_x) * 4;
        let (above, below) = (&source[from..from + length], &mut target[to..to + length]);
        for (above, below) in above.as_chunks::<4>().0.iter().zip(below.as_chunks_mut::<4>().0) {
            match above[3] {
                0 => {}
                255 => *below = *above,
                cover => {
                    let left = 255 - u32::from(cover);
                    for (a, b) in above.iter().zip(below.iter_mut()) {
                        let mixed = u32::from(*a) + (u32::from(*b) * left + 127) / 255;
                        *b = u8::try_from(mixed).unwrap_or(u8::MAX);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrodes_core::camera::{Camera, CameraState, Control, ControlRange, Flicker};
    use arrodes_core::drawing::scene::Writing;
    use arrodes_core::port::PortResult;
    use std::sync::Mutex;

    struct Mute;

    impl Writer for Mute {
        fn write(&self, text: &str, height: f64) -> Writing {
            let count = f64::from(u32::try_from(text.len()).unwrap());
            Writing { size: Size::new(count * height / 2.0, height), ..Writing::default() }
        }
    }

    /// Left half red, right half blue.
    struct Still(Mutex<u64>);

    impl Camera for Still {
        fn state(&self) -> CameraState {
            CameraState::Starting
        }

        fn newest(&self) -> Option<(u64, Arc<Bitmap>)> {
            let mut picture = Bitmap::filled(160, 90, [255, 0, 0, 255]);
            picture.put(&Bitmap::filled(80, 90, [0, 0, 255, 255]), 0, 0);
            Some((*self.0.lock().unwrap(), Arc::new(picture)))
        }

        fn controls(&self) -> Vec<ControlRange> {
            Vec::new()
        }

        fn set(&self, _: Control, _: Option<i32>) -> PortResult<()> {
            Ok(())
        }

        fn set_flicker(&self, _: Flicker) -> PortResult<()> {
            Ok(())
        }
    }

    const ALL: Extras =
        Extras { microphone: false, system_sound: false, keys: true, clicks: true, webcam: true, halo: false };

    fn mixer() -> Mixer {
        Mixer::new(Arc::new(Mute), 1.0, KeysPlace::Center, KeysLook::Filled)
    }

    fn pixel(picture: &Bitmap, x: u32, y: u32) -> [u8; 4] {
        let at = (y as usize * picture.width() as usize + x as usize) * 4;
        picture.bgra()[at..at + 4].try_into().unwrap()
    }

    fn ground() -> Bitmap {
        Bitmap::filled(400, 300, [10, 10, 10, 255])
    }

    fn face(look: FaceLook) -> Face {
        let place = Area { left: 100, top: 100, width: 100, height: 100 };
        Face { camera: Arc::new(Still(Mutex::new(1))), place, look }
    }

    #[test]
    fn a_round_mirrored_face_stands_in_its_place() {
        let mut mixer = mixer();
        mixer.show_face(Some(face(FaceLook { border: false, ..FaceLook::default() })));
        let mut picture = ground();
        mixer.mix(&mut picture, ALL, Some);
        // mirrored: blue is at the left now
        assert_eq!((pixel(&picture, 120, 150), pixel(&picture, 180, 150)), ([255, 0, 0, 255], [0, 0, 255, 255]));
        assert_eq!(pixel(&picture, 102, 102), [10, 10, 10, 255], "the corner of a round one is empty");
    }

    #[test]
    fn a_new_picture_of_the_camera_asks_for_a_new_picture_of_the_video() {
        let mut mixer = mixer();
        let camera = Arc::new(Still(Mutex::new(1)));
        mixer.show_face(Some(Face { camera: camera.clone(), ..face(FaceLook::default()) }));
        let before = mixer.stamp(ALL);
        assert_eq!(mixer.stamp(ALL), before);
        *camera.0.lock().unwrap() = 2;
        assert_ne!(mixer.stamp(ALL), before);
        assert_eq!(mixer.stamp(Extras { webcam: false, ..ALL }).face, None);
    }

    #[test]
    fn a_drawing_covers_as_much_as_it_says() {
        let mut mixer = mixer();
        mixer.draw_over(Some(Arc::new(Bitmap::filled(400, 300, [0, 0, 128, 128]))));
        let mut picture = Bitmap::filled(400, 300, [200, 200, 200, 255]);
        mixer.mix(&mut picture, ALL, Some);
        let [b, _, r, a] = pixel(&picture, 5, 5);
        assert!((99..=101).contains(&b) && (227..=229).contains(&r) && a == 255);
    }

    #[test]
    fn keys_and_clicks_are_seen_only_when_they_are_wanted() {
        let mut mixer = mixer();
        mixer.hear(Heard::Keys(Press { text: "Ctrl + S".into(), back: false, sent: false }));
        mixer.hear(Heard::Down((200, 60)));
        let mut with = ground();
        mixer.mix(&mut with, ALL, Some);
        assert_ne!(pixel(&with, 200, 60), [10, 10, 10, 255]);
        assert_ne!(with, ground());
        let mut without = ground();
        mixer.mix(&mut without, Extras { keys: false, clicks: false, ..ALL }, Some);
        assert_eq!(without, ground());
    }

    #[test]
    fn what_was_heard_before_a_pause_is_forgotten() {
        let mut mixer = mixer();
        let press = |text: &str| Heard::Keys(Press { text: text.into(), back: false, sent: false });
        mixer.hear(press("a"));
        // held when the pause begins, and let go in it, which nobody tells
        mixer.hear(Heard::Down((200, 60)));
        mixer.forget();
        let mut picture = ground();
        mixer.mix(&mut picture, ALL, Some);
        assert_eq!(picture, ground());
        mixer.hear(press("b"));
        assert_eq!(mixer.shown_keys(), Some("b"), "no word goes on over a pause");
    }

    #[test]
    fn the_ring_is_there_only_when_it_is_wanted() {
        let mut mixer = mixer();
        mixer.point((60, 60));
        let mut picture = ground();
        mixer.mix(&mut picture, Extras { halo: true, ..ALL }, Some);
        assert_ne!(pixel(&picture, 60, 60), pixel(&ground(), 60, 60));
        let mut without = ground();
        mixer.mix(&mut without, ALL, Some);
        assert_eq!(without, ground());
    }

    #[test]
    fn typed_letters_can_be_left_out() {
        let mut mixer = mixer();
        mixer.style_keys(KeysStyle { typed: false, seconds: 2, ..KeysStyle::default() });
        let press = |text: &str| Heard::Keys(Press { text: text.into(), back: false, sent: false });
        mixer.hear(press("a"));
        assert_eq!(mixer.shown_keys(), None);
        mixer.hear(press("Ctrl + S"));
        assert_eq!(mixer.shown_keys(), Some("Ctrl + S"));
    }

    #[test]
    fn every_look_of_the_keys_can_be_told_apart() {
        let pen = crate::easel::Pen::new("sans", []);
        let looks = [KeysLook::Filled, KeysLook::Caps, KeysLook::Plate];
        let made = looks.map(|look| {
            let style = KeysStyle { look, ..KeysStyle::default() };
            make_keys(&pen, "Ctrl + S", (800, 600), 1.0, style).unwrap()
        });
        assert!(made[0].picture != made[1].picture && made[1].picture != made[2].picture);
        // between the caps and around them nothing is covered
        assert_eq!(made[1].picture.bgra()[3], 0);
        let middle = |laid: &Laid| laid.picture.crop(Area { left: 3, top: 20, width: 1, height: 1 }).unwrap().bgra()[3];
        assert!(middle(&made[1]) == 0 && middle(&made[2]) > 200);
    }

    #[test]
    fn a_face_that_is_dragged_half_out_of_the_picture_is_cut_off() {
        let mut mixer = mixer();
        let place = Area { left: -50, top: 250, width: 100, height: 100 };
        mixer.show_face(Some(Face { place, ..face(FaceLook::default()) }));
        let mut picture = ground();
        mixer.mix(&mut picture, ALL, Some);
        assert_ne!(pixel(&picture, 5, 295), [10, 10, 10, 255]);
    }
}
