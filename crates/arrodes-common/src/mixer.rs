//! Lays everything over the pictures of a video that is not on the screen itself: what was drawn, the face, the clicks and the
//! pressed keys. It is the same on every system: a system hands in its raw picture and takes the mixed one.

use std::sync::Arc;
use std::time::{Duration, Instant};

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::{Face, FaceLook, FaceShape};
use arrodes_core::drawing::mark::Colour;
use arrodes_core::drawing::scene::{Paint, Writer};
use arrodes_core::port::Extras;
use arrodes_core::settings::{KeysLook, KeysPlace};
use arrodes_core::typed::{Press, Typed};
use kurbo::{Affine, Circle, Point, Rect, RoundedRect, Shape, Size};

use crate::easel::{masked, paint};

/// How long keys stay after the press.
const KEYS_STAY: Duration = Duration::from_millis(1500);
/// How long the mark of a click stays after the button is up.
const CLICK_STAYS: Duration = Duration::from_millis(350);
/// Marks inside a video look the same in every theme.
const CLICK: Colour = Colour([0xf5, 0xbe, 0x28]);
const CLICK_LINE: Colour = Colour([0xf5, 0xa3, 0x00]);
const PLATE: Colour = Colour([0x1c, 0x22, 0x28]);
const CAP: Colour = Colour([0x33, 0x3c, 0x45]);
const WORDS: Colour = Colour([0xf2, 0xf5, 0xf7]);
const DARK: Colour = Colour([0x15, 0x19, 0x1c]);
const WHITE: Colour = Colour([0xff; 3]);
const BLACK: Colour = Colour([0; 3]);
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
    keys_place: KeysPlace,
    keys_look: KeysLook,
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
            keys_place,
            keys_look,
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

    pub fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>) {
        self.changes += 1;
        self.drawing = drawing;
    }

    pub fn show_face(&mut self, face: Option<Face>) {
        self.changes += 1;
        (self.face, self.face_made) = (face, None);
    }

    /// Changes whenever the next picture would look different although the screen stands still, also when the camera has a new
    /// picture.
    #[must_use]
    pub fn stamp(&self, extras: Extras) -> Stamp {
        let keys = extras.keys && self.keys.as_ref().is_some_and(|(_, at)| at.elapsed() < KEYS_STAY);
        let click = extras.clicks && self.shows_click();
        let face = self.face.as_ref().filter(|_| extras.webcam).and_then(|face| face.camera.newest()).map(|(n, _)| n);
        Stamp { changes: self.changes, keys, click, face }
    }

    fn shows_click(&self) -> bool {
        self.click.is_some_and(|(_, at)| self.held || at.elapsed() < CLICK_STAYS)
    }

    /// Lays everything over a picture of the video. `to_picture` turns a place of the desktop into one in the picture.
    pub fn mix(&mut self, picture: &mut Bitmap, extras: Extras, to_picture: impl Fn((i32, i32)) -> Option<(i32, i32)>) {
        if let Some(drawing) = &self.drawing {
            lay(picture, drawing, 0, 0);
        }
        if extras.webcam {
            self.mix_face(picture);
        }
        let click = self.click.filter(|_| extras.clicks && self.shows_click());
        if let Some((x, y)) = click.and_then(|(place, _)| to_picture(place)) {
            self.mix_click(picture, Point::new(x.into(), y.into()));
        }
        let shown = self.keys.as_ref().filter(|(_, at)| extras.keys && at.elapsed() < KEYS_STAY);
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
            let Some(laid) = make_keys(&*self.writer, &text, size, self.scale, (self.keys_place, self.keys_look))
            else {
                return;
            };
            self.keys_made = Some((text, size, laid));
        }
        if let Some((_, _, laid)) = &self.keys_made {
            lay(picture, &laid.picture, laid.left, laid.top);
        }
    }
}

/// The mark of a click.
pub(crate) fn ring(picture: &mut Bitmap, at: Point, scale: f64) {
    let circle = Circle::new(at, 26.0 * scale).to_path(FINE);
    let line = Paint::Line { path: circle.clone(), width: 3.0 * scale, dashes: None, colour: CLICK_LINE, opacity: 0.9 };
    paint(picture, &[Paint::Surface { path: circle, colour: CLICK, opacity: 0.4 }, line]);
}

/// The keys of a press beside each other on one plate, the last one filled. Typed words stand on the plate alone.
pub(crate) fn make_keys(
    writer: &dyn Writer,
    text: &str,
    room: (u32, u32),
    scale: f64,
    (place, look): (KeysPlace, KeysLook),
) -> Option<Laid> {
    let (height, side, gap, inset) = (20.0 * scale, 40.0 * scale, 6.0 * scale, 8.0 * scale);
    let margin = 36.0 * scale;
    let (press, times) = text.split_once(" × ").map_or((text, None), |(press, times)| (press, Some(times)));
    let mut keys: Vec<String> = press.split(" + ").map(str::to_owned).collect();
    let typed = keys.len() == 1 && times.is_none() && press.chars().count() != 1 && press.contains(char::is_lowercase);
    let last = keys.len() - 1;
    keys.extend(times.map(|times| format!("× {times}")));
    let written: Vec<_> = keys.iter().map(|key| writer.write(key, height)).collect();
    let widths: Vec<f64> = written.iter().map(|w| (w.size.width + 20.0 * scale).max(side)).collect();
    let spaces = f64::from(u32::try_from(keys.len()).ok()?.saturating_sub(1)) * gap;
    let whole = Size::new((widths.iter().sum::<f64>() + spaces + 2.0 * inset).ceil(), (side + 2.0 * inset).ceil());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few hundred pixels")]
    let mut picture = Bitmap::filled(whole.width as u32, whole.height as u32, [0; 4]);
    let plate = RoundedRect::from_rect(whole.to_rect(), 12.0 * scale).to_path(FINE);
    // typed words always need something behind them
    let plated = look != KeysLook::Caps || typed;
    let mut paints: Vec<Paint> =
        plated.then_some(Paint::Surface { path: plate, colour: PLATE, opacity: 0.92 }).into_iter().collect();
    let mut left = inset;
    for (i, (writing, width)) in written.iter().zip(&widths).enumerate() {
        let cap = Rect::from_origin_size((left, inset), (*width, side));
        let filled = look == KeysLook::Filled && i == last && !typed;
        let ink = if filled { DARK } else { WORDS };
        if i <= last && !typed && look != KeysLook::Plate || !plated {
            let path = RoundedRect::from_rect(cap, 7.0 * scale).to_path(FINE);
            paints.push(Paint::Surface { path, colour: if filled { WORDS } else { CAP }, opacity: 1.0 });
        }
        let at = cap.center() - writing.size.to_vec2() / 2.0;
        let letters = Affine::translate(at.to_vec2()) * writing.letters.clone();
        paints.push(Paint::Surface { path: letters, colour: ink, opacity: 1.0 });
        left += width + gap;
    }
    paint(&mut picture, &paints);
    let (across, down) = (f64::from(room.0), f64::from(room.1));
    let left = match place {
        KeysPlace::Center => (across - whole.width) / 2.0,
        KeysPlace::Left => margin,
        KeysPlace::Right => across - whole.width - margin,
    };
    #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
    let (left, top) = (left as i32, (down - whole.height - margin) as i32);
    Some(Laid { picture, left, top })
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
        let down = Affine::translate((0.0, 6.0 * scale)) * shape.clone();
        let layer = |wide: f64, opacity: f64| Paint::Line {
            path: down.clone(),
            width: wide * scale,
            dashes: None,
            colour: BLACK,
            opacity,
        };
        paint(&mut picture, &[layer(28.0, 0.07), layer(18.0, 0.1), layer(8.0, 0.16)]);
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
        let line = Paint::Line { path: shape, width: 3.0 * scale, dashes: None, colour: WHITE, opacity: 1.0 };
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

    const ALL: Extras = Extras { microphone: false, system_sound: false, keys: true, clicks: true, webcam: true };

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
    fn every_look_of_the_keys_can_be_told_apart() {
        let pen = crate::easel::Pen::new("sans", []);
        let looks = [KeysLook::Filled, KeysLook::Caps, KeysLook::Plate];
        let made = looks.map(|look| make_keys(&pen, "Ctrl + S", (800, 600), 1.0, (KeysPlace::Center, look)).unwrap());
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
