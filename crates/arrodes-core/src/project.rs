//! A recording that is edited before it becomes a video: its parts in a folder of their own, and what is done with them. The parts
//! are never changed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::camera::FaceLook;
use crate::settings::{KeysLook, KeysPlace, KeysSize, KeysStyle, Settings};

/// The names of the parts in the folder. One that was not recorded is not there.
pub const SCREEN: &str = "screen.mp4";
pub const CAMERA: &str = "camera.mp4";
pub const MICROPHONE: &str = "microphone.m4a";
pub const SYSTEM: &str = "system.m4a";
/// What happened, as [`Event`]s, one in each line, so that a crash loses only the last one.
pub const EVENTS: &str = "events.jsonl";
/// The [`Project`] itself.
pub const PROJECT: &str = "project.json";

/// Something the person did while it was recorded. Places are in pixels of the video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Happening {
    Pointer {
        x: i32,
        y: i32,
    },
    Press {
        x: i32,
        y: i32,
    },
    Release,
    /// The keys as they are shown, such as `Ctrl + S`.
    Keys {
        shown: String,
    },
    /// The person marked this moment.
    Mark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Milliseconds of the video; a pause does not count.
    pub at: u64,
    #[serde(flatten)]
    pub what: Happening,
}

impl Event {
    /// All that can be read; the last line may have been cut off.
    #[must_use]
    pub fn read_all(text: &str) -> Vec<Self> {
        text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
    }

    #[must_use]
    pub fn write_all(events: &[Self]) -> String {
        events.iter().filter_map(|event| serde_json::to_string(event).ok()).map(|line| line + "\n").collect()
    }
}

/// A piece of time, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub from: u64,
    pub to: u64,
}

impl Stretch {
    #[must_use]
    pub fn length(self) -> u64 {
        self.to.saturating_sub(self.from)
    }

    #[must_use]
    pub fn holds(self, at: u64) -> bool {
        (self.from..self.to).contains(&at)
    }
}

/// A piece of the recording that is kept, in the order of the video.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub source: Stretch,
    /// 1 is as recorded, 2 twice as fast. The sound goes along and keeps its pitch.
    pub speed: f64,
}

/// Nearer to something for a while. Times of the recording, so that cutting does not move it to another place.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Zoom {
    pub when: Stretch,
    /// How many times as large.
    pub scale: f64,
    /// The middle, as parts of the width and height. `None` follows the pointer.
    pub middle: Option<(f64, f64)>,
    /// So long it takes to come near, and to go back, in milliseconds.
    #[serde(default = "usual_way")]
    pub way: u64,
}

fn usual_way() -> u64 {
    Zoom::WAY
}

impl Zoom {
    pub const WAY: u64 = 600;
    /// From a cut that is hardly seen to a slow drift.
    pub const WAYS: (u64, u64) = (0, 2000);

    /// One that follows the pointer.
    #[must_use]
    pub fn new(when: Stretch, scale: f64) -> Self {
        Self { when, scale, middle: None, way: Self::WAY }
    }
}

/// Words that are seen in the video for a while.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub when: Stretch,
    pub text: String,
    /// Its middle, as parts of the width and height of the video.
    pub middle: (f64, f64),
    /// The height of its letters, as a part of the height of the video.
    pub size: f64,
    pub colour: [u8; 3],
}

impl Caption {
    /// Small, medium and large.
    pub const SIZES: [f64; 3] = [0.03, 0.045, 0.075];
}

/// What is seen around the recording when it does not fill the video.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Backing {
    pub colour: [u8; 3],
    /// How much of each side is left free, from 0 to 0.3.
    pub padding: f64,
    /// How round the corners of the recording are, as a part of half its height.
    pub corners: f64,
}

impl Backing {
    pub const MOST: f64 = 0.3;
    /// So large the face is while the picture is near, when it makes room for it.
    pub const SMALLER_FACE: f64 = 0.7;
}

/// A place that is made unreadable for a while, as parts of the width and height.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Veil {
    pub name: String,
    pub when: Stretch,
    #[serde(default)]
    pub look: VeilLook,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// What is seen in the place of something hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VeilLook {
    Blur,
    #[default]
    Blocks,
    Black,
}

/// Where the face stands for a while.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FacePart {
    pub when: Stretch,
    pub shown: bool,
    /// The middle of the face and its width, as parts of the width and height of the video.
    pub middle: (f64, f64),
    pub width: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// What is done with the parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct Edit {
    pub clips: Vec<Clip>,
    pub zooms: Vec<Zoom>,
    pub veils: Vec<Veil>,
    pub faces: Vec<FacePart>,
    pub texts: Vec<Caption>,
    /// `None`: the picture fills the video, as it was recorded.
    pub backing: Option<Backing>,
    pub face_look: FaceLook,
    /// The face makes room while something is seen nearer.
    pub face_shrinks: bool,
    pub keys: bool,
    pub keys_look: KeysLook,
    pub keys_place: KeysPlace,
    /// Where they were dragged to: their middle, in thousandths of the video.
    pub keys_at: Option<(u32, u32)>,
    pub keys_size: KeysSize,
    #[serde(default)]
    pub keys_percent: Option<u32>,
    /// Seconds.
    pub keys_seconds: u64,
    /// Typed letters too, and not shortcuts alone.
    pub keys_typed: bool,
    /// A ring around the pointer, all the time.
    pub halo: bool,
    pub clicks: bool,
    /// Hundredths.
    pub microphone: u32,
    pub system: u32,
    pub cut: Option<Cut>,
}

impl Default for Edit {
    fn default() -> Self {
        Self {
            clips: Vec::new(),
            zooms: Vec::new(),
            veils: Vec::new(),
            faces: Vec::new(),
            texts: Vec::new(),
            backing: None,
            face_look: FaceLook::default(),
            face_shrinks: false,
            keys: true,
            keys_look: KeysLook::default(),
            keys_place: KeysPlace::default(),
            keys_at: None,
            keys_size: KeysSize::default(),
            keys_percent: None,
            keys_seconds: 2,
            keys_typed: true,
            halo: false,
            clicks: true,
            microphone: 100,
            system: 100,
            cut: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Milliseconds.
    pub length: u64,
    /// How large the system drew everything where it was recorded: 1.25 for 125%. `None` when nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// A video was made of it, so its parts may go.
    #[serde(default)]
    pub exported: bool,
    /// A finished video from anywhere that is edited. It stays where it is and is never changed. `None` for a recording whose
    /// parts lie in the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PathBuf>,
    #[serde(default)]
    pub edit: Edit,
}

impl Project {
    /// A new one shows everything as it was recorded.
    #[must_use]
    pub fn new(width: u32, height: u32, fps: u32, length: u64) -> Self {
        let clips = vec![Clip { source: Stretch { from: 0, to: length }, speed: 1.0 }];
        Self {
            width,
            height,
            fps,
            length,
            scale: None,
            exported: false,
            source: None,
            edit: Edit { clips, ..Edit::default() },
        }
    }

    /// Mouse and keys are shown as the settings say, like in a video that is made at once. All of it can be changed in the editor.
    pub fn show_as(&mut self, settings: &Settings) {
        let edit = &mut self.edit;
        (edit.keys, edit.clicks, edit.halo) = (settings.keys, settings.clicks, settings.halo);
        (edit.keys_look, edit.keys_place, edit.keys_at) = (settings.keys_look, settings.keys_place, settings.keys_at);
        (edit.keys_size, edit.keys_percent) = (settings.keys_size, settings.keys_percent);
        (edit.keys_seconds, edit.keys_typed) = (settings.keys_seconds, settings.keys_typed);
    }

    /// For a finished video. Keys and clicks are in its picture already, or nobody knows of them.
    #[must_use]
    pub fn of_video(source: PathBuf, (width, height): (u32, u32), fps: u32, length: u64) -> Self {
        let mut project = Self::new(width, height, fps, length);
        (project.edit.keys, project.edit.clicks) = (false, false);
        Self { source: Some(source), ..project }
    }

    /// The file with the pictures of the screen.
    #[must_use]
    pub fn screen(&self, folder: &Path) -> PathBuf {
        self.source.clone().unwrap_or_else(|| folder.join(SCREEN))
    }

    /// The file with what the machine played; for a finished video all of its sound.
    #[must_use]
    pub fn system(&self, folder: &Path) -> PathBuf {
        self.source.clone().unwrap_or_else(|| folder.join(SYSTEM))
    }

    /// `None` for a text that is none, as after the machine went out while it was written.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    #[must_use]
    pub fn file(folder: &Path) -> PathBuf {
        folder.join(PROJECT)
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "milliseconds")]
fn faster(length: u64, speed: f64) -> u64 {
    (length as f64 / speed.max(0.01)).round() as u64
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "milliseconds")]
fn slower(length: u64, speed: f64) -> u64 {
    (length as f64 * speed.max(0.01)).round() as u64
}

impl Edit {
    #[must_use]
    pub fn keys_style(&self) -> KeysStyle {
        KeysStyle {
            place: self.keys_place,
            at: self.keys_at,
            look: self.keys_look,
            size: self.keys_size,
            percent: self.keys_percent,
            seconds: self.keys_seconds,
            typed: self.keys_typed,
        }
    }

    /// How long the video becomes.
    #[must_use]
    pub fn length(&self) -> u64 {
        self.clips.iter().map(|clip| faster(clip.source.length(), clip.speed)).sum()
    }

    /// The clip that is seen at a moment of the video, and that moment in the recording.
    #[must_use]
    pub fn source_at(&self, at: u64) -> Option<(usize, u64)> {
        let mut begin = 0;
        for (i, clip) in self.clips.iter().enumerate() {
            let length = faster(clip.source.length(), clip.speed);
            if at < begin + length {
                let source = clip.source.from + slower(at - begin, clip.speed);
                return Some((i, source.min(clip.source.to.saturating_sub(1))));
            }
            begin += length;
        }
        None
    }

    /// Where a moment of the recording is in the video; `None` when it was cut out.
    #[must_use]
    pub fn shown_at(&self, source: u64) -> Option<u64> {
        let mut begin = 0;
        for clip in &self.clips {
            if clip.source.holds(source) {
                return Some(begin + faster(source - clip.source.from, clip.speed));
            }
            begin += faster(clip.source.length(), clip.speed);
        }
        None
    }

    /// Where a clip begins and ends in the video.
    #[must_use]
    pub fn clip_span(&self, clip: usize) -> Option<(u64, u64)> {
        let length = |clip: &Clip| faster(clip.source.length(), clip.speed);
        let begin: u64 = self.clips.get(..clip)?.iter().map(length).sum();
        Some((begin, begin + length(self.clips.get(clip)?)))
    }

    /// Where a stretch of the recording is seen in the video: one piece for every clip it reaches into. Pieces that touch are one.
    #[must_use]
    pub fn shown_spans(&self, when: Stretch) -> Vec<(u64, u64)> {
        let mut spans: Vec<(u64, u64)> = Vec::new();
        let mut begin = 0;
        for clip in &self.clips {
            let (from, to) = (when.from.max(clip.source.from), when.to.min(clip.source.to));
            if from < to {
                let at = |source: u64| begin + faster(source - clip.source.from, clip.speed);
                match spans.last_mut() {
                    Some(last) if last.1 == at(from) => last.1 = at(to),
                    _ => spans.push((at(from), at(to))),
                }
            }
            begin += faster(clip.source.length(), clip.speed);
        }
        spans
    }

    /// Cuts the clip in two at a moment of the video. Whether there was something to cut.
    pub fn split(&mut self, at: u64) -> bool {
        let Some((i, source)) = self.source_at(at) else { return false };
        let clip = self.clips[i];
        if source <= clip.source.from || source >= clip.source.to {
            return false;
        }
        self.clips[i].source.to = source;
        self.clips.insert(i + 1, Clip { source: Stretch { from: source, to: clip.source.to }, ..clip });
        true
    }

    /// The clips in the order they have while one of them is carried to another place.
    #[must_use]
    pub fn order_with(&self, clip: usize, place: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.clips.len()).filter(|i| *i != clip).collect();
        order.insert(place.min(order.len()), clip);
        order
    }

    /// Where each clip begins and ends in the video in such an order; the clips themselves keep their numbers.
    #[must_use]
    pub fn spans_in(&self, order: &[usize]) -> Vec<(u64, u64)> {
        let (mut spans, mut begin) = (vec![(0, 0); self.clips.len()], 0);
        for i in order {
            let Some(clip) = self.clips.get(*i) else { continue };
            let end = begin + faster(clip.source.length(), clip.speed);
            (spans[*i], begin) = ((begin, end), end);
        }
        spans
    }

    /// The place of a carried clip when the pointer is at a moment of the video: a neighbour makes room as soon as the pointer is past
    /// its middle. `place` is where it stood until now.
    #[must_use]
    pub fn place_under(&self, clip: usize, place: usize, at: u64) -> usize {
        let mut place = place;
        for _ in 0..self.clips.len() {
            let order = self.order_with(clip, place);
            let spans = self.spans_in(&order);
            let middle = |place: usize| order.get(place).map(|i| u64::midpoint(spans[*i].0, spans[*i].1));
            if middle(place + 1).is_some_and(|middle| at > middle) {
                place += 1;
            } else if place.checked_sub(1).and_then(middle).is_some_and(|middle| at < middle) {
                place -= 1;
            } else {
                break;
            }
        }
        place
    }

    /// Puts a clip at another place among the others. What was laid over it goes along, for it belongs to the recording.
    pub fn reorder(&mut self, clip: usize, place: usize) {
        if clip < self.clips.len() {
            let held = self.clips.remove(clip);
            self.clips.insert(place.min(self.clips.len()), held);
        }
    }

    /// Takes a clip out; the last one stays.
    pub fn remove(&mut self, clip: usize) -> bool {
        let there = self.clips.len() > 1 && clip < self.clips.len();
        if there {
            self.clips.remove(clip);
        }
        there
    }

    /// Pulls the beginning or the end of a clip to another moment of the recording, as far as its neighbours and the recording let
    /// it. It never becomes shorter than `least`.
    pub fn pull(&mut self, clip: usize, start: bool, to: u64, least: u64, length: u64) {
        let Some(now) = self.clips.get(clip).copied() else { return };
        // no two may show the same, wherever they stand in the video
        let others = || self.clips.iter().enumerate().filter(move |(i, _)| *i != clip).map(|(_, other)| other.source);
        let before = others().map(|other| other.to).filter(|to| *to <= now.source.from).max();
        let after = others().map(|other| other.from).filter(|from| *from >= now.source.to).min();
        let source = &mut self.clips[clip].source;
        if start {
            let first = before.unwrap_or(0);
            source.from = to.clamp(first, now.source.to.saturating_sub(least).max(first));
        } else {
            let end = after.unwrap_or(length);
            source.to = to.clamp((now.source.from + least).min(end), end);
        }
    }

    /// The zoom at a moment of the recording, and how much of its way is done, from 0 to 1. It comes and goes smoothly.
    fn zoom_part(&self, source: u64) -> Option<(&Zoom, f64)> {
        let zoom = self.zooms.iter().find(|zoom| zoom.when.holds(source))?;
        let way = zoom.way.min(zoom.when.length() / 2).max(1);
        // its first picture is a step on the way already, so one without a way is near at once
        let near = (source - zoom.when.from + 1).min(zoom.when.to - source).min(way);
        #[allow(clippy::cast_precision_loss, reason = "milliseconds")]
        let part = near as f64 / way as f64;
        Some((zoom, part * part * (3.0 - 2.0 * part)))
    }

    /// How near it is at a moment of the recording, and to where.
    #[must_use]
    pub fn zoom_at(&self, source: u64, pointer: (f64, f64)) -> (f64, (f64, f64)) {
        let Some((zoom, eased)) = self.zoom_part(source) else { return (1.0, (0.5, 0.5)) };
        let scale = 1.0 + (zoom.scale.max(1.0) - 1.0) * eased;
        // the picture never shows anything beyond its own edge
        let half = 0.5 / scale;
        let inside = |at: f64| at.clamp(half, 1.0 - half);
        let (x, y) = zoom.middle.unwrap_or(pointer);
        (scale, (inside(x), inside(y)))
    }

    /// How wide the face is beside its own width at a moment of the recording.
    #[must_use]
    pub fn face_share(&self, source: u64) -> f64 {
        let near = self.zoom_part(source).filter(|_| self.face_shrinks).map_or(0.0, |(_, eased)| eased);
        1.0 - (1.0 - Backing::SMALLER_FACE) * near
    }

    /// The face at a moment of the recording.
    #[must_use]
    pub fn face_at(&self, source: u64) -> Option<FacePart> {
        self.faces.iter().find(|face| face.when.holds(source)).copied().filter(|face| face.shown)
    }
}

/// A time of so many milliseconds.
#[must_use]
pub fn time(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// Milliseconds of a time.
#[must_use]
pub fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(clips: &[(u64, u64, f64)]) -> Edit {
        let clip =
            |(from, to, speed): &(u64, u64, f64)| Clip { source: Stretch { from: *from, to: *to }, speed: *speed };
        Edit { clips: clips.iter().map(clip).collect(), ..Edit::default() }
    }

    #[test]
    fn a_zoom_takes_its_own_time_and_the_face_makes_room_for_it() {
        let mut edit = edit(&[(0, 9000, 1.0)]);
        let mut zoom = Zoom::new(Stretch { from: 1000, to: 5000 }, 2.0);
        zoom.way = 0;
        edit.zooms.push(zoom);
        assert!((edit.zoom_at(1000, (0.5, 0.5)).0 - 2.0).abs() < 1e-9, "without a way it is near at once");
        edit.zooms[0].way = 2000;
        assert!(edit.zoom_at(1500, (0.5, 0.5)).0 < 1.5);
        assert!((edit.face_share(3000) - 1.0).abs() < 1e-9);
        edit.face_shrinks = true;
        assert!(
            (edit.face_share(3000) - Backing::SMALLER_FACE).abs() < 1e-9 && (edit.face_share(8000) - 1.0).abs() < 1e-9
        );
        let older = r#"{"when":{"from":0,"to":9},"scale":2.0,"middle":null}"#;
        assert_eq!(serde_json::from_str::<Zoom>(older).unwrap().way, Zoom::WAY);
    }

    #[test]
    fn a_finished_video_stays_where_it_is_and_an_older_project_is_still_read() {
        let folder = Path::new("videos/lesson");
        let recorded = Project::new(640, 360, 30, 1000);
        assert_eq!(recorded.screen(folder), folder.join(SCREEN));
        assert!(
            !recorded.to_text().contains("source\": \"") && Project::from_text(&recorded.to_text()) == Some(recorded)
        );
        let video = Project::of_video("elsewhere/lesson.mp4".into(), (640, 360), 30, 1000);
        assert_eq!(
            (video.screen(folder), video.system(folder)),
            ("elsewhere/lesson.mp4".into(), "elsewhere/lesson.mp4".into())
        );
        assert!(!video.edit.keys && Project::from_text(&video.to_text()) == Some(video));
    }

    #[test]
    fn a_moment_is_found_in_both_directions() {
        let edit = edit(&[(0, 1000, 1.0), (3000, 5000, 2.0)]);
        assert_eq!(edit.length(), 2000);
        assert_eq!(edit.source_at(500), Some((0, 500)));
        assert_eq!(edit.source_at(1500), Some((1, 4000)));
        assert_eq!(edit.source_at(2000), None);
        assert_eq!((edit.shown_at(4000), edit.shown_at(2000)), (Some(1500), None));
    }

    #[test]
    fn a_stretch_is_shown_in_the_clips_it_reaches_into() {
        let edit = edit(&[(0, 1000, 1.0), (3000, 5000, 2.0), (5000, 6000, 1.0)]);
        assert_eq!(edit.clip_span(1), Some((1000, 2000)));
        assert_eq!(edit.clip_span(3), None);
        assert_eq!(edit.shown_spans(Stretch { from: 500, to: 4000 }), [(500, 1500)]);
        assert_eq!(edit.shown_spans(Stretch { from: 1200, to: 2900 }), []);
        assert_eq!(edit.shown_spans(Stretch { from: 4000, to: 5500 }), [(1500, 2500)]);
    }

    #[test]
    fn a_line_that_was_cut_off_is_left_out() {
        let events = [Event { at: 1, what: Happening::Mark }, Event { at: 2, what: Happening::Release }];
        let text = Event::write_all(&events);
        assert_eq!(Event::read_all(&text), events);
        assert_eq!(Event::read_all(&text[..text.len() - 5]), events[..1]);
    }

    #[test]
    fn a_cut_loses_nothing() {
        let mut edit = edit(&[(0, 4000, 2.0)]);
        assert!(edit.split(500) && !edit.split(500), "there is a cut already");
        assert_eq!(edit.length(), 2000);
        assert_eq!(edit.clips[1].source, Stretch { from: 1000, to: 4000 });
        assert!(edit.remove(0) && !edit.remove(0), "the last one stays");
    }

    #[test]
    fn a_pulled_edge_stops_at_its_neighbour() {
        let mut edit = edit(&[(0, 1000, 1.0), (1500, 3000, 1.0)]);
        edit.pull(1, true, 0, 100, 5000);
        assert_eq!(edit.clips[1].source.from, 1000);
        edit.pull(1, false, 9000, 100, 5000);
        assert_eq!(edit.clips[1].source.to, 5000);
        edit.pull(1, false, 0, 100, 5000);
        assert_eq!(edit.clips[1].source.to, 1100);
    }

    #[test]
    fn a_part_changes_places_and_what_lies_over_it_goes_along() {
        let mut edit = edit(&[(0, 1000, 1.0), (1000, 3000, 1.0), (3000, 3400, 1.0)]);
        let text = Stretch { from: 1500, to: 2000 };
        // the pointer has to pass the middle of a neighbour, also on the way back
        assert_eq!(edit.place_under(0, 0, 1900), 0);
        assert_eq!(edit.place_under(0, 0, 2100), 1);
        assert_eq!(edit.place_under(0, 1, 1100), 1);
        assert_eq!(edit.place_under(0, 1, 900), 0);
        assert_eq!(edit.place_under(0, 0, 9000), 2);
        assert_eq!(edit.spans_in(&edit.order_with(0, 1)), [(2000, 3000), (0, 2000), (3000, 3400)]);
        edit.reorder(0, 1);
        assert_eq!(edit.clips.iter().map(|clip| clip.source.from).collect::<Vec<_>>(), [1000, 0, 3000]);
        assert_eq!(edit.shown_spans(text), [(500, 1000)]);
        // and a pulled end still shows nothing twice
        edit.pull(1, false, 2500, 100, 5000);
        assert_eq!(edit.clips[1].source.to, 1000);
    }

    #[test]
    fn a_recording_to_edit_shows_mouse_and_keys_as_it_was_set() {
        let mut project = Project::new(640, 360, 30, 1000);
        let settings = Settings { halo: true, clicks: false, keys_at: Some((100, 200)), ..Settings::default() };
        project.show_as(&settings);
        assert!(project.edit.halo && !project.edit.clicks && project.edit.keys);
        assert_eq!(project.edit.keys_at, Some((100, 200)));
    }

    #[test]
    fn a_zoom_comes_smoothly_and_stays_inside_of_the_picture() {
        let mut edit = Edit::default();
        edit.zooms.push(Zoom::new(Stretch { from: 1000, to: 5000 }, 2.0));
        assert_eq!(edit.zoom_at(500, (0.0, 0.0)).0, 1.0);
        let (scale, middle) = edit.zoom_at(3000, (0.0, 1.0));
        assert_eq!((scale, middle), (2.0, (0.25, 0.75)));
        let coming = edit.zoom_at(1300, (0.5, 0.5)).0;
        assert!(coming > 1.0 && coming < 2.0);
    }

    #[test]
    fn an_event_is_one_line_and_an_old_project_opens() {
        let event = Event { at: 12, what: Happening::Keys { shown: "Ctrl + S".into() } };
        let line = serde_json::to_string(&event).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<Event>(&line).unwrap(), event);
        let old = r#"{"width":10,"height":10,"fps":30,"length":5}"#;
        assert_eq!(serde_json::from_str::<Project>(old).unwrap().edit, Edit::default());
    }
}
