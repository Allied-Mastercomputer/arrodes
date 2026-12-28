//! Makes one picture of an edited recording out of its parts: nearer where it zooms, hidden where it hides, with the face, the
//! clicks and the keys on top. The preview and the finished video come from here, on every system.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::FaceLook;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::project::{Cut, Edit, Event, Happening, VeilLook, EVENTS};
use kurbo::Point;

use crate::mixer::{draw_halo, lay, make_face, make_keys, ring, Laid};

/// How long a click is seen after it happened, in milliseconds.
const CLICK_STAYS: u64 = 350;
/// The blocks that hide something, in pixels of the recording.
const BLOCK: u32 = 16;
/// How far a blur reaches: far enough that no letter can be guessed.
const BLUR: u32 = 14;
/// How far the picture follows the pointer in one step of [`SMOOTH`] milliseconds.
const FOLLOWS: f64 = 0.08;
const SMOOTH: u64 = 16;

/// What happened in a recording, in the order of time.
#[derive(Debug, Clone, Default)]
pub struct Events {
    keys: Vec<(u64, String)>,
    /// From the press to the release.
    clicks: Vec<(u64, u64, (i32, i32))>,
    /// Where the pointer was. The mark of a click goes along with it.
    places: Vec<(u64, (i32, i32))>,
    /// The same, smoothed, so that a picture that follows it does not tremble.
    pointer: Vec<(u64, (f64, f64))>,
    marks: Vec<u64>,
}

impl Events {
    /// Reads the events of a recording. A line that a crash has cut off is passed over, and a system that knows no places has none.
    #[must_use]
    pub fn read(folder: &Path) -> Self {
        let Ok(file) = File::open(folder.join(EVENTS)) else { return Self::default() };
        let lines = BufReader::new(file).lines().map_while(Result::ok);
        Self::new(lines.filter_map(|line| serde_json::from_str(&line).ok()))
    }

    #[must_use]
    pub fn new(events: impl IntoIterator<Item = Event>) -> Self {
        let mut all = Self::default();
        let mut places = Vec::new();
        for Event { at, what } in events {
            match what {
                Happening::Pointer { x, y } => {
                    places.push((at, (f64::from(x), f64::from(y))));
                    all.places.push((at, (x, y)));
                }
                Happening::Press { x, y } => {
                    places.push((at, (f64::from(x), f64::from(y))));
                    all.places.push((at, (x, y)));
                    all.clicks.push((at, at, (x, y)));
                }
                Happening::Release => {
                    if let Some(click) = all.clicks.last_mut() {
                        click.1 = at;
                    }
                }
                Happening::Keys { shown } => all.keys.push((at, shown)),
                Happening::Mark => all.marks.push(at),
            }
        }
        all.pointer = smoothed(&places);
        all
    }

    #[must_use]
    pub fn marks(&self) -> &[u64] {
        &self.marks
    }

    /// The presses, for the timeline.
    #[must_use]
    pub fn keys(&self) -> &[(u64, String)] {
        &self.keys
    }

    pub fn clicks(&self) -> impl Iterator<Item = (u64, (i32, i32))> + '_ {
        self.clicks.iter().map(|(at, _, place)| (*at, *place))
    }

    #[must_use]
    pub fn has_places(&self) -> bool {
        !self.pointer.is_empty()
    }

    fn keys_at(&self, at: u64, stay: u64) -> Option<&str> {
        let i = self.keys.partition_point(|(when, _)| *when <= at);
        let (when, shown) = self.keys.get(i.checked_sub(1)?)?;
        (at - when < stay).then_some(shown)
    }

    fn click_at(&self, at: u64) -> Option<(i32, i32)> {
        let i = self.clicks.partition_point(|(from, ..)| *from <= at);
        let (_, to, place) = self.clicks.get(i.checked_sub(1)?)?;
        (at < to + CLICK_STAYS).then_some(self.place_at(at).unwrap_or(*place))
    }

    /// Where the pointer is, not smoothed.
    fn place_at(&self, at: u64) -> Option<(i32, i32)> {
        let i = self.places.partition_point(|(when, _)| *when <= at).checked_sub(1)?;
        self.places.get(i).map(|(_, place)| *place)
    }

    fn pointer_at(&self, at: u64) -> Option<(f64, f64)> {
        let i = self.pointer.partition_point(|(when, _)| *when <= at);
        self.pointer.get(i.saturating_sub(1)).map(|(_, place)| *place)
    }
}

/// Every [`SMOOTH`] milliseconds a place that goes a part of the way to where the pointer is.
fn smoothed(places: &[(u64, (f64, f64))]) -> Vec<(u64, (f64, f64))> {
    let Some(((first, start), last)) = places.first().copied().zip(places.last().map(|(at, _)| *at)) else {
        return Vec::new();
    };
    let (mut now, mut next) = (start, 0);
    let mut target = start;
    let mut smooth = Vec::new();
    let mut at = first;
    // it still arrives after the pointer has stopped
    while at <= last + 2000 {
        while let Some((_, place)) = places.get(next).filter(|(when, _)| *when <= at) {
            target = *place;
            next += 1;
        }
        now = (now.0 + (target.0 - now.0) * FOLLOWS, now.1 + (target.1 - now.1) * FOLLOWS);
        smooth.push((at, now));
        at += SMOOTH;
    }
    smooth
}

/// The part of the recording that is kept, in its pixels.
fn kept(size: (u32, u32), cut: Option<Cut>) -> Area {
    let whole = Area { left: 0, top: 0, width: size.0, height: size.1 };
    let Some(cut) = cut else { return whole };
    #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
    let at = |part: f64, all: u32| (part * f64::from(all)).round() as i32;
    let area = Area {
        left: at(cut.left, size.0),
        top: at(cut.top, size.1),
        width: at(cut.width, size.0).unsigned_abs(),
        height: at(cut.height, size.1).unsigned_abs(),
    };
    area.within(whole).filter(|area| area.width > 1 && area.height > 1).unwrap_or(whole)
}

/// The size of the finished video for a recording of the given size, at most `height` pixels high, with even sides.
#[must_use]
pub fn finished_size(size: (u32, u32), edit: &Edit, height: u32) -> (u32, u32) {
    let kept = kept(size, edit.cut);
    let (width, height) = arrodes_core::bitmap::fit_into((kept.width, kept.height), (u32::MAX, height));
    ((width & !1).max(2), (height & !1).max(2))
}

/// The picture of the camera at a moment.
pub struct Seen<'a> {
    pub picture: &'a Bitmap,
    /// Another one for every picture of the camera.
    pub number: i64,
    /// The face that was made last. It is made again only when something of it has changed.
    pub made: &'a mut MadeFace,
}

/// The face as it was made last, and from what.
#[derive(Default)]
pub struct MadeFace(Option<(Recipe, Laid)>);

/// The number of the camera's picture, the place, the look and the scale.
type Recipe = (i64, Area, FaceLook, f64);

/// One picture. `screen` and `camera` are those of the moment `at` of the recording, in milliseconds; the size is that of
/// [`finished_size`].
#[must_use]
pub fn compose(
    screen: &Bitmap,
    camera: Option<Seen<'_>>,
    events: &Events,
    edit: &Edit,
    at: u64,
    size: (u32, u32),
    writer: &dyn Writer,
) -> Bitmap {
    let whole = (screen.width(), screen.height());
    let hidden: Vec<_> = edit.veils.iter().filter(|veil| veil.when.holds(at)).collect();
    let mut veiled = None;
    for veil in hidden {
        let place = Cut { left: veil.left, top: veil.top, width: veil.width, height: veil.height };
        let picture = veiled.get_or_insert_with(|| screen.clone());
        match veil.look {
            VeilLook::Blocks => picture.pixelate(kept(whole, Some(place)), BLOCK),
            VeilLook::Blur => picture.blur(kept(whole, Some(place)), BLUR),
            VeilLook::Black => picture.cover(kept(whole, Some(place)), [0, 0, 0, 255]),
        }
    }
    let screen = veiled.as_ref().unwrap_or(screen);
    let kept = kept(whole, edit.cut);
    let (width, height) = (f64::from(kept.width), f64::from(kept.height));
    let inside = |(x, y): (f64, f64)| ((x - f64::from(kept.left)) / width, (y - f64::from(kept.top)) / height);
    let pointer = events.pointer_at(at).map_or((0.5, 0.5), inside);
    let (scale, middle) = edit.zoom_at(at, pointer);
    // what is seen of the kept part
    let (seen_width, seen_height) = (width / scale, height / scale);
    let (left, top) = (middle.0 * width - seen_width / 2.0, middle.1 * height - seen_height / 2.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a picture")]
    let seen = Area {
        left: kept.left + left.round() as i32,
        top: kept.top + top.round() as i32,
        width: (seen_width.round() as u32).max(1),
        height: (seen_height.round() as u32).max(1),
    };
    let part = if seen.width == whole.0 && seen.height == whole.1 { None } else { screen.crop(seen) };
    let mut picture = part.as_ref().unwrap_or(screen).stretched(size.0, size.1);
    let larger = f64::from(size.0) / f64::from(seen.width);
    // marks keep their size when the picture comes nearer
    let marks = f64::from(size.1) / 1080.0;
    let marks = marks.max(0.4);
    if let Some((x, y)) = events.place_at(at).filter(|_| edit.halo) {
        let place = Point::new(f64::from(x - seen.left) * larger, f64::from(y - seen.top) * larger);
        draw_halo(&mut picture, place, marks);
    }
    if let Some((x, y)) = events.click_at(at).filter(|_| edit.clicks) {
        let place = Point::new(f64::from(x - seen.left) * larger, f64::from(y - seen.top) * larger);
        ring(&mut picture, place, marks);
    }
    if let Some((Seen { picture: camera, number, made }, face)) = camera.zip(edit.face_at(at)) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a picture")]
        let wide = (face.width * f64::from(size.0)).round().max(8.0) as u32;
        let high = edit.face_look.shape.height(wide);
        #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
        let place = Area {
            left: (face.middle.0 * f64::from(size.0) - f64::from(wide) / 2.0) as i32,
            top: (face.middle.1 * f64::from(size.1) - f64::from(high) / 2.0) as i32,
            width: wide,
            height: high,
        };
        let recipe = (number, place, edit.face_look, marks);
        if made.0.as_ref().is_none_or(|(of, _)| *of != recipe) {
            made.0 = make_face(camera, place, edit.face_look, marks).map(|laid| (recipe, laid));
        }
        if let Some((_, laid)) = &made.0 {
            lay(&mut picture, &laid.picture, laid.left, laid.top);
        }
    }
    if let Some(keys) = events.keys_at(at, edit.keys_seconds * 1000).filter(|_| edit.keys) {
        if let Some(laid) = make_keys(writer, keys, size, marks, edit.keys_style()) {
            lay(&mut picture, &laid.picture, laid.left, laid.top);
        }
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrodes_core::drawing::scene::Writing;
    use arrodes_core::project::{FacePart, Stretch, Veil, Zoom};

    struct Mute;

    impl Writer for Mute {
        fn write(&self, _: &str, height: f64) -> Writing {
            Writing { size: kurbo::Size::new(height, height), ..Writing::default() }
        }
    }

    const ALWAYS: Stretch = Stretch { from: 0, to: 60_000 };

    /// The left half is black and the right half white.
    fn screen() -> Bitmap {
        let mut picture = Bitmap::filled(400, 200, [255; 4]);
        picture.put(&Bitmap::filled(200, 200, [0, 0, 0, 255]), 0, 0);
        picture
    }

    fn pixel(picture: &Bitmap, x: u32, y: u32) -> u8 {
        picture.bgra()[(y as usize * picture.width() as usize + x as usize) * 4]
    }

    fn at(at: u64, what: Happening) -> Event {
        Event { at, what }
    }

    #[test]
    fn without_changes_it_is_the_recording() {
        let picture = compose(&screen(), None, &Events::default(), &Edit::default(), 5, (400, 200), &Mute);
        assert_eq!(picture, screen());
    }

    #[test]
    fn a_zoom_that_follows_shows_where_the_pointer_is() {
        let events = Events::new((0..200).map(|i| at(i * 20, Happening::Pointer { x: 390, y: 100 })));
        let zoom = Zoom { when: ALWAYS, scale: 2.0, middle: None };
        let edit = Edit { zooms: vec![zoom], ..Edit::default() };
        let picture = compose(&screen(), None, &events, &edit, 3000, (400, 200), &Mute);
        assert!(pixel(&picture, 5, 100) > 250, "only the right half is seen");
        // a recording without places stays in the middle
        let still = compose(&screen(), None, &Events::default(), &edit, 3000, (400, 200), &Mute);
        assert!(pixel(&still, 5, 100) < 5 && pixel(&still, 395, 100) > 250);
    }

    #[test]
    fn a_hidden_place_cannot_be_read() {
        let veil = Veil {
            name: "phone".into(),
            when: ALWAYS,
            look: VeilLook::Blocks,
            left: 0.45,
            top: 0.0,
            width: 0.1,
            height: 1.0,
        };
        let edit = Edit { veils: vec![veil], ..Edit::default() };
        let picture = compose(&screen(), None, &Events::default(), &edit, 5, (400, 200), &Mute);
        assert!((60..200).contains(&pixel(&picture, 199, 100)), "both sides are mixed");
        assert_eq!(pixel(&picture, 20, 100), 0);
    }

    #[test]
    fn a_cut_picture_is_as_large_as_the_part_that_is_kept() {
        let cut = Some(Cut { left: 0.5, top: 0.0, width: 0.5, height: 1.0 });
        let edit = Edit { cut, ..Edit::default() };
        assert_eq!(finished_size((400, 200), &edit, 1080), (200, 200));
        let picture = compose(&screen(), None, &Events::default(), &edit, 5, (200, 200), &Mute);
        assert!(pixel(&picture, 3, 100) > 250);
    }

    #[test]
    fn the_face_is_there_only_where_it_is_wanted() {
        let face = FacePart { when: Stretch { from: 0, to: 1000 }, shown: true, middle: (0.25, 0.5), width: 0.2 };
        let look = FaceLook { border: false, ..FaceLook::default() };
        let edit = Edit { faces: vec![face], face_look: look, ..Edit::default() };
        let camera = Bitmap::filled(64, 48, [200, 200, 200, 255]);
        let mut made = MadeFace::default();
        let mut picture = |at, camera: &Bitmap, number| {
            let seen = Seen { picture: camera, number, made: &mut made };
            compose(&screen(), Some(seen), &Events::default(), &edit, at, (400, 200), &Mute)
        };
        assert_eq!(pixel(&picture(500, &camera, 1), 100, 100), 200);
        assert_eq!(pixel(&picture(2000, &camera, 1), 100, 100), 0);
        // the same number is the same picture, and another one is made anew
        let other = Bitmap::filled(64, 48, [90, 90, 90, 255]);
        assert_eq!(pixel(&picture(600, &other, 1), 100, 100), 200);
        assert_eq!(pixel(&picture(600, &other, 2), 100, 100), 90);
    }

    #[test]
    fn the_mark_of_a_click_goes_along_with_the_pointer() {
        let at = |at, what| Event { at, what };
        let events = Events::new([
            at(100, Happening::Press { x: 9, y: 9 }),
            at(150, Happening::Pointer { x: 40, y: 20 }),
            at(200, Happening::Release),
        ]);
        assert_eq!((events.click_at(120), events.click_at(160)), (Some((9, 9)), Some((40, 20))));
    }

    #[test]
    fn a_click_is_seen_until_a_little_after_its_release() {
        let events = Events::new([at(100, Happening::Press { x: 9, y: 9 }), at(900, Happening::Release)]);
        assert_eq!((events.click_at(99), events.click_at(500)), (None, Some((9, 9))));
        assert_eq!((events.click_at(1200), events.click_at(1300)), (Some((9, 9)), None));
    }
}
