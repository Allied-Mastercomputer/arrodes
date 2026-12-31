//! Makes one picture of an edited recording out of its parts: nearer where it zooms, hidden where it hides, with the face, the
//! clicks and the keys on top. The preview and the finished video come from here, on every system.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::FaceLook;
use arrodes_core::drawing::mark::{Align, Colour, Kind, Mark, Style, TextLook};
use arrodes_core::drawing::scene::{paints, text_size, Paint, Writer};
use arrodes_core::project::{Backing, Caption, Cut, Edit, Event, Happening, VeilLook, EVENTS};
use arrodes_core::reshape::Block;
use kurbo::{Affine, Point, Rect, RoundedRect, Shape, Vec2};

use crate::easel::{masked, paint, soften};
use crate::mixer::{draw_halo, lay, make_face, make_keys, ring, Laid, CLICK_STAYS};

/// The blocks that hide something are at least as large, in pixels of the recording.
const BLOCK: u32 = 16;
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

/// How large the marks of the app are in a video of this height, of which this much of the recording is seen: as large as they were
/// while it was recorded, or fit for the height when nobody knows how large everything was drawn there.
fn mark_scale(drawn: Option<f64>, height: u32, kept: u32) -> f64 {
    let height = f64::from(height);
    drawn.map_or(height / 1080.0, |drawn| drawn * height / f64::from(kept.max(1))).max(0.4)
}

/// One picture. `screen` and `camera` are those of the moment `at` of the recording, in milliseconds; the size is that of
/// [`finished_size`].
#[must_use]
pub fn compose(
    screen: &Bitmap,
    camera: Option<Seen<'_>>,
    events: &Events,
    (edit, drawn): (&Edit, Option<f64>),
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
        let place = kept(whole, Some(place));
        // in large steps, so that the blocks stay as they are while something moves behind them
        let block = || picture.block_that_hides(place, BLOCK).next_power_of_two();
        match veil.look {
            VeilLook::Blocks => picture.pixelate(place, block()),
            VeilLook::Blur => soften(picture, place, block()),
            VeilLook::Black => picture.cover(place, [0, 0, 0, 255]),
        }
    }
    let screen = veiled.as_ref().unwrap_or(screen);
    let kept = kept(whole, edit.cut);
    let (width, height) = (f64::from(kept.width), f64::from(kept.height));
    let frame = Rect::new(0.0, 0.0, f64::from(size.0), f64::from(size.1));
    let inside = |(x, y): (f64, f64)| ((x - f64::from(kept.left)) / width, (y - f64::from(kept.top)) / height);
    let pointer = events.pointer_at(at).map_or((0.5, 0.5), inside);
    let (scale, middle) = edit.zoom_at(at, pointer);
    // the recording grows on its ground when it comes nearer, until it fills the video
    let card = card(frame, edit.backing, scale, middle);
    let (across, down) = (card.width() / width, card.height() / height);
    let shown = card.intersect(frame);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a picture")]
    let seen = Area {
        left: kept.left + ((shown.x0 - card.x0) / across).round() as i32,
        top: kept.top + ((shown.y0 - card.y0) / down).round() as i32,
        width: ((shown.width() / across).round() as u32).max(1),
        height: ((shown.height() / down).round() as u32).max(1),
    };
    let part = if seen.width == whole.0 && seen.height == whole.1 { None } else { screen.crop(seen) };
    let part = part.as_ref().unwrap_or(screen);
    let mut picture = match edit.backing.filter(|_| !fills(card, frame)) {
        Some(backing) => on_ground(part, backing, size, card),
        None => part.stretched(size.0, size.1),
    };
    let place = |(x, y): (i32, i32)| {
        Point::new(card.x0 + f64::from(x - kept.left) * across, card.y0 + f64::from(y - kept.top) * down)
    };
    // marks keep their size when the picture comes nearer
    let marks = mark_scale(drawn, size.1, kept.height);
    if let Some(pointer) = events.place_at(at).filter(|_| edit.halo) {
        draw_halo(&mut picture, place(pointer), marks);
    }
    if let Some(click) = events.click_at(at).filter(|_| edit.clicks) {
        ring(&mut picture, place(click), marks);
    }
    if let Some((Seen { picture: camera, number, made }, face)) = camera.zip(edit.face_at(at)) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a picture")]
        let wide = (face.width * edit.face_share(at) * f64::from(size.0)).round().max(8.0) as u32;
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
    for text in edit.texts.iter().filter(|text| text.when.holds(at) && !text.text.trim().is_empty()) {
        paint(&mut picture, &paints(&caption(text, frame, writer), writer));
    }
    picture
}

/// Where the recording stands in the video; larger than the video when it is seen nearer.
fn card(frame: Rect, backing: Option<Backing>, scale: f64, middle: (f64, f64)) -> Rect {
    let share = 1.0 - 2.0 * backing.map_or(0.0, |backing| backing.padding.clamp(0.0, Backing::MOST));
    let size = frame.size() * share;
    let corner = (frame.size() - size).to_vec2() / 2.0;
    // what is looked at comes to the middle of the place the recording has
    let shift = Vec2::new((middle.0 * scale - 0.5) * size.width, (middle.1 * scale - 0.5) * size.height);
    Rect::from_origin_size((corner - shift).to_point(), size * scale)
}

/// Whether nothing beside the recording is seen, nor its edge.
fn fills(card: Rect, frame: Rect) -> bool {
    card.x0 < 0.0 && card.y0 < 0.0 && card.x1 > frame.x1 && card.y1 > frame.y1
}

/// The colour around the recording: it gets lighter to the lower right.
fn ground(colour: [u8; 3], size: (u32, u32)) -> Bitmap {
    /// So much white is in the lightest corner.
    const LIGHTER: f64 = 0.45;
    let [r, g, b] = colour.map(f64::from);
    let far = f64::from(size.0 + size.1).max(1.0);
    let mut bgra = Vec::with_capacity(size.0 as usize * size.1 as usize * 4);
    // the colour is the same along each slant line
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it lies between 0 and 255")]
    let steps: Vec<[u8; 4]> = (0..size.0 + size.1)
        .map(|step| {
            let white = f64::from(step) / far * LIGHTER;
            let mixed = |part: f64| (part + (255.0 - part) * white).round() as u8;
            [mixed(b), mixed(g), mixed(r), 255]
        })
        .collect();
    for y in 0..size.1 as usize {
        bgra.extend(steps[y..y + size.0 as usize].as_flattened());
    }
    Bitmap::new(size.0, size.1, bgra).unwrap_or_else(|| Bitmap::filled(size.0, size.1, [0, 0, 0, 255]))
}

/// The ground that was made last: it is the same for every picture of a video.
static GROUND: Mutex<Option<([u8; 3], Bitmap)>> = Mutex::new(None);

/// The seen part of the recording on its ground, with round corners and a soft shadow.
fn on_ground(part: &Bitmap, backing: Backing, size: (u32, u32), card: Rect) -> Bitmap {
    /// How wide each layer of the shadow is on a video of 1080 lines, and how dark.
    const SHADOW: [(f64, f64); 3] = [(60.0, 0.05), (40.0, 0.06), (20.0, 0.08)];
    let mut picture = {
        let mut known = GROUND.lock().unwrap_or_else(PoisonError::into_inner);
        let there =
            known.take().filter(|(colour, made)| *colour == backing.colour && (made.width(), made.height()) == size);
        known.insert(there.unwrap_or_else(|| (backing.colour, ground(backing.colour, size)))).1.clone()
    };
    let round = backing.corners.clamp(0.0, 1.0) * card.height() / 2.0;
    let shape = RoundedRect::from_rect(card, round).to_path(0.1);
    let unit = f64::from(size.1) / 1080.0;
    let shadow = SHADOW.map(|(wider, opacity)| {
        let path = Affine::translate((0.0, 12.0 * unit)) * shape.clone();
        Paint::Line { path, width: wider * unit, dashes: None, colour: Colour([0; 3]), opacity }
    });
    paint(&mut picture, &shadow);
    let shown = card.intersect(Rect::new(0.0, 0.0, f64::from(size.0), f64::from(size.1))).round();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a picture")]
    let part = part.stretched((shown.width() as u32).max(1), (shown.height() as u32).max(1));
    let place = Affine::translate(shown.origin().to_vec2())
        * Affine::scale_non_uniform(f64::from(part.width()), f64::from(part.height()));
    masked(&mut picture, &part, place, &shape);
    picture
}

/// The words of a caption as a mark on the picture.
fn caption(caption: &Caption, frame: Rect, writer: &dyn Writer) -> Mark {
    let words = (caption.size * frame.height()).max(6.0);
    let style = Style { colour: Colour(caption.colour), words, align: Align::Middle, ..Style::default() };
    let middle = Point::new(caption.middle.0 * frame.width(), caption.middle.1 * frame.height());
    let size = text_size(writer, &caption.text, &style);
    let kind =
        Kind::Text { look: TextLook::Rounded, text: caption.text.clone(), block: Block { middle, size, angle: 0.0 } };
    Mark::new(kind, style)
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
    fn marks_are_as_large_as_they_were_while_it_was_recorded() {
        assert_eq!(mark_scale(Some(1.25), 1080, 1080), 1.25, "in full size");
        assert_eq!(mark_scale(Some(1.25), 720, 1080), 1.25 * 720.0 / 1080.0, "smaller with the whole video");
        assert_eq!(mark_scale(None, 1080, 720), 1.0, "a video from anywhere");
        assert_eq!(mark_scale(Some(1.0), 100, 1080), 0.4, "never too small to be read");
    }

    #[test]
    fn without_changes_it_is_the_recording() {
        let picture = compose(&screen(), None, &Events::default(), (&Edit::default(), None), 5, (400, 200), &Mute);
        assert_eq!(picture, screen());
    }

    #[test]
    fn a_zoom_that_follows_shows_where_the_pointer_is() {
        let events = Events::new((0..200).map(|i| at(i * 20, Happening::Pointer { x: 390, y: 100 })));
        let zoom = Zoom::new(ALWAYS, 2.0);
        let edit = Edit { zooms: vec![zoom], ..Edit::default() };
        let picture = compose(&screen(), None, &events, (&edit, None), 3000, (400, 200), &Mute);
        assert!(pixel(&picture, 5, 100) > 250, "only the right half is seen");
        // a recording without places stays in the middle
        let still = compose(&screen(), None, &Events::default(), (&edit, None), 3000, (400, 200), &Mute);
        assert!(pixel(&still, 5, 100) < 5 && pixel(&still, 395, 100) > 250);
    }

    #[test]
    fn a_recording_on_a_ground_leaves_room_and_fills_the_video_when_it_is_near() {
        let backing = Backing { colour: [0, 0, 200], padding: 0.1, corners: 0.2 };
        let mut edit = Edit { backing: Some(backing), ..Edit::default() };
        let far = compose(&screen(), None, &Events::default(), (&edit, None), 5, (400, 200), &Mute);
        assert_eq!((far.width(), far.height()), (400, 200), "the video keeps its size");
        assert!(pixel(&far, 5, 100) > 190, "the ground at the side");
        assert!(pixel(&far, 100, 100) < 5 && pixel(&far, 300, 100) > 250, "the recording in the middle");
        assert!(pixel(&far, 41, 21) > 20, "its corner is round");
        edit.zooms = vec![Zoom::new(ALWAYS, 2.0)];
        let near = compose(&screen(), None, &Events::default(), (&edit, None), 3000, (400, 200), &Mute);
        assert!(pixel(&near, 5, 100) < 5, "nothing of the ground is left");
    }

    #[test]
    fn a_text_is_seen_for_its_time_only() {
        let text = |text: &str| Caption {
            when: Stretch { from: 0, to: 1000 },
            text: text.into(),
            middle: (0.25, 0.5),
            size: 0.2,
            colour: [255, 255, 255],
        };
        let edit = Edit { texts: vec![text("here"), text("  ")], ..Edit::default() };
        let picture = |at| compose(&screen(), None, &Events::default(), (&edit, None), at, (400, 200), &Mute);
        assert!(pixel(&picture(500), 100, 100) > 250 && pixel(&picture(1500), 100, 100) < 5);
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
        let picture = compose(&screen(), None, &Events::default(), (&edit, None), 5, (400, 200), &Mute);
        assert!((60..200).contains(&pixel(&picture, 199, 100)), "both sides are mixed");
        assert_eq!(pixel(&picture, 20, 100), 0);
    }

    #[test]
    fn a_cut_picture_is_as_large_as_the_part_that_is_kept() {
        let cut = Some(Cut { left: 0.5, top: 0.0, width: 0.5, height: 1.0 });
        let edit = Edit { cut, ..Edit::default() };
        assert_eq!(finished_size((400, 200), &edit, 1080), (200, 200));
        let picture = compose(&screen(), None, &Events::default(), (&edit, None), 5, (200, 200), &Mute);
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
            compose(&screen(), Some(seen), &Events::default(), (&edit, None), at, (400, 200), &Mute)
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
