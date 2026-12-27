//! A recording that is edited before it becomes a video: its parts in a folder of their own, and what is done with them. The parts
//! are never changed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::camera::FaceLook;
use crate::settings::{KeysLook, KeysPlace, KeysSize, KeysStyle};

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
    /// 1 is as recorded, 2 twice as fast. Another speed than 1 has no sound.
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
pub struct Edit {
    pub clips: Vec<Clip>,
    pub zooms: Vec<Zoom>,
    pub veils: Vec<Veil>,
    pub faces: Vec<FacePart>,
    pub face_look: FaceLook,
    pub keys: bool,
    pub keys_look: KeysLook,
    pub keys_place: KeysPlace,
    /// Where they were dragged to: their middle, in thousandths of the video.
    pub keys_at: Option<(u32, u32)>,
    pub keys_size: KeysSize,
    /// Seconds.
    pub keys_seconds: u64,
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
            face_look: FaceLook::default(),
            keys: true,
            keys_look: KeysLook::default(),
            keys_place: KeysPlace::default(),
            keys_at: None,
            keys_size: KeysSize::default(),
            keys_seconds: 2,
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
    /// A video was made of it, so its parts may go.
    #[serde(default)]
    pub exported: bool,
    #[serde(default)]
    pub edit: Edit,
}

impl Project {
    /// A new one shows everything as it was recorded.
    #[must_use]
    pub fn new(width: u32, height: u32, fps: u32, length: u64) -> Self {
        let clips = vec![Clip { source: Stretch { from: 0, to: length }, speed: 1.0 }];
        Self { width, height, fps, length, exported: false, edit: Edit { clips, ..Edit::default() } }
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
            seconds: self.keys_seconds,
            typed: true,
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
        // neighbours that follow each other in the recording must not show the same twice
        let before = clip.checked_sub(1).and_then(|i| self.clips.get(i)).map(|clip| clip.source.to);
        let after = self.clips.get(clip + 1).map(|clip| clip.source.from);
        let source = &mut self.clips[clip].source;
        if start {
            let first = before.filter(|before| *before <= now.source.from).unwrap_or(0);
            source.from = to.clamp(first, now.source.to.saturating_sub(least).max(first));
        } else {
            let last = after.filter(|after| *after >= now.source.to).unwrap_or(length);
            source.to = to.clamp((now.source.from + least).min(last), last);
        }
    }

    /// How near it is at a moment of the recording, and to where. It comes and goes smoothly.
    #[must_use]
    pub fn zoom_at(&self, source: u64, pointer: (f64, f64)) -> (f64, (f64, f64)) {
        /// So long it takes to come near and to go back.
        const WAY: u64 = 600;
        let Some(zoom) = self.zooms.iter().find(|zoom| zoom.when.holds(source)) else { return (1.0, (0.5, 0.5)) };
        let way = WAY.min(zoom.when.length() / 2).max(1);
        let near = (source - zoom.when.from).min(zoom.when.to - source).min(way);
        #[allow(clippy::cast_precision_loss, reason = "milliseconds")]
        let part = near as f64 / way as f64;
        let eased = part * part * (3.0 - 2.0 * part);
        let scale = 1.0 + (zoom.scale.max(1.0) - 1.0) * eased;
        // the picture never shows anything beyond its own edge
        let half = 0.5 / scale;
        let inside = |at: f64| at.clamp(half, 1.0 - half);
        let (x, y) = zoom.middle.unwrap_or(pointer);
        (scale, (inside(x), inside(y)))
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
    fn a_zoom_comes_smoothly_and_stays_inside_of_the_picture() {
        let mut edit = Edit::default();
        edit.zooms.push(Zoom { when: Stretch { from: 1000, to: 5000 }, scale: 2.0, middle: None });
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
