//! Decides how a finished video is written: by hand, or so that it fits an upload limit.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The share of the limit the streams may use, in percent; the rest covers the container and bitrate drift.
const USABLE_PERCENT: u64 = 95;
const AUDIO_BPS: u64 = 96_000;
/// More than this shows no difference on a screen recording.
const MOST_VIDEO_BPS: u64 = 4_000_000;

/// Picture settings from sharpest to smallest: the lowest video bitrate each needs, its height and frame rate.
/// The bitrates are starting values, to be tuned on real recordings.
const STEPS: [(u64, u32, u32); 4] =
    [(2_200_000, 1080, 30), (1_100_000, 1080, 15), (600_000, 720, 15), (250_000, 720, 10)];

/// The part of a video that is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cut {
    pub from: Duration,
    pub to: Duration,
}

impl Cut {
    /// Both ends inside `length` and in order, at least a tenth of a second apart when the video is that long.
    #[must_use]
    pub fn inside(self, length: Duration) -> Self {
        let least = Duration::from_millis(100).min(length);
        let from = self.from.min(length.saturating_sub(least));
        Self { from, to: self.to.clamp(from + least, length) }
    }

    #[must_use]
    pub fn length(self) -> Duration {
        self.to.saturating_sub(self.from)
    }
}

/// Encoder settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quality {
    pub video_bps: u64,
    /// Zero when the video has no sound.
    pub audio_bps: u64,
    pub max_height: u32,
    pub fps: u32,
}

impl Quality {
    /// The settings that keep `length` under `limit` bytes. `None`: it is too long to stay readable, so it has to be cut.
    #[must_use]
    pub fn fitting(length: Duration, limit: u64, has_audio: bool) -> Option<Self> {
        let audio_bps = if has_audio { AUDIO_BPS } else { 0 };
        let millis = u64::try_from(length.as_millis()).unwrap_or(u64::MAX).max(1000);
        let total = limit.saturating_mul(8 * USABLE_PERCENT * 10) / millis;
        let video_bps = total.checked_sub(audio_bps)?.min(MOST_VIDEO_BPS);
        let (_, max_height, fps) = STEPS.into_iter().find(|(least, ..)| video_bps >= *least)?;
        Some(Self { video_bps, audio_bps, max_height, fps })
    }

    /// The settings for a picture height and frame rate picked by hand.
    #[must_use]
    pub fn by_hand(max_height: u32, fps: u32, has_audio: bool) -> Self {
        let full = if max_height > 720 { MOST_VIDEO_BPS } else { 2_200_000 };
        // half the frames need clearly more than half the data
        let video_bps = full * (u64::from(fps.min(60)) + 15) / 45;
        Self { video_bps, audio_bps: if has_audio { AUDIO_BPS } else { 0 }, max_height, fps }
    }

    /// About how large the file gets, in bytes.
    #[must_use]
    pub fn size(self, length: Duration) -> u64 {
        let millis = u64::try_from(length.as_millis()).unwrap_or(u64::MAX);
        (self.video_bps + self.audio_bps).saturating_mul(millis) / 8000
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Mp4,
    Gif,
}

impl Format {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Gif => "gif",
        }
    }
}

/// How to write a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportPlan {
    pub cut: Cut,
    pub format: Format,
    pub quality: Quality,
}

/// What the person has chosen for a finished video, and what follows from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub length: Duration,
    cut: Cut,
    pub format: Format,
    /// Whether the quality follows the limit. Choosing a height or a rate by hand ends that.
    pub fit: bool,
    pub limit: u64,
    max_height: u32,
    fps: u32,
}

impl Choice {
    #[must_use]
    pub fn new(length: Duration, limit: u64, fit: bool, fps: u32) -> Self {
        let cut = Cut { from: Duration::ZERO, to: length };
        Self { length, cut, format: Format::default(), fit, limit, max_height: 1080, fps }
    }

    #[must_use]
    pub fn cut(&self) -> Cut {
        self.cut
    }

    /// Moves the start; it stays before the end.
    pub fn cut_from(&mut self, from: Duration) {
        let least = Duration::from_millis(100).min(self.length);
        self.cut.from = from.min(self.cut.to.saturating_sub(least));
    }

    /// Moves the end; it stays after the start.
    pub fn cut_to(&mut self, to: Duration) {
        self.cut = Cut { to, ..self.cut }.inside(self.length);
    }

    /// The quality now; `None` when the video is too long to fit and stay readable.
    #[must_use]
    pub fn quality(&self) -> Option<Quality> {
        if self.fit && self.format == Format::Mp4 {
            return Quality::fitting(self.cut.length(), self.limit, true);
        }
        Some(Quality::by_hand(self.max_height, self.fps, self.format == Format::Mp4))
    }

    pub fn set_height(&mut self, max_height: u32) {
        self.take_over();
        self.max_height = max_height;
    }

    pub fn set_fps(&mut self, fps: u32) {
        self.take_over();
        self.fps = fps;
    }

    /// Goes on by hand from what the limit had chosen.
    fn take_over(&mut self) {
        if let Some(quality) = self.quality().filter(|_| self.fit) {
            (self.max_height, self.fps) = (quality.max_height, quality.fps);
        }
        self.fit = false;
    }

    /// About how large the file gets. A GIF cannot be told beforehand.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        (self.format == Format::Mp4).then_some(())?;
        self.quality().map(|quality| quality.size(self.cut.length()))
    }

    #[must_use]
    pub fn is_over_limit(&self) -> bool {
        self.size().is_some_and(|size| size > self.limit)
    }

    #[must_use]
    pub fn plan(&self) -> Option<ExportPlan> {
        self.quality().map(|quality| ExportPlan { cut: self.cut, format: self.format, quality })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u64 = 20_000_000;

    fn fitting(seconds: u64) -> Option<Quality> {
        Quality::fitting(Duration::from_secs(seconds), LIMIT, true)
    }

    #[test]
    fn a_fitted_video_stays_under_the_limit() {
        for seconds in [1, 30, 60, 180, 400] {
            let quality = fitting(seconds).unwrap();
            assert!(quality.size(Duration::from_secs(seconds)) <= LIMIT, "{seconds}s: {quality:?}");
        }
    }

    #[test]
    fn a_longer_video_gets_a_smaller_picture() {
        let picture = |seconds| fitting(seconds).map(|q| (q.max_height, q.fps));
        assert_eq!(picture(60), Some((1080, 30)));
        assert_eq!(picture(120), Some((1080, 15)));
        assert_eq!(picture(180), Some((720, 15)));
        assert_eq!(picture(400), Some((720, 10)));
        assert_eq!(picture(3600), None);
    }

    #[test]
    fn trimming_a_fitted_video_makes_it_sharper() {
        let mut choice = Choice::new(Duration::from_secs(180), LIMIT, true, 30);
        assert_eq!(choice.quality().map(|q| q.max_height), Some(720));
        choice.cut_to(Duration::from_secs(60));
        assert_eq!(choice.quality().map(|q| q.max_height), Some(1080));
        assert!(!choice.is_over_limit());
    }

    #[test]
    fn choosing_by_hand_goes_on_from_the_fitted_quality() {
        let mut choice = Choice::new(Duration::from_secs(180), LIMIT, true, 30);
        choice.set_fps(30);
        let quality = choice.quality().unwrap();
        assert_eq!((choice.fit, quality.max_height, quality.fps), (false, 720, 30));
        assert!(choice.is_over_limit());
    }

    #[test]
    fn the_ends_of_a_cut_never_cross() {
        let mut choice = Choice::new(Duration::from_secs(10), LIMIT, true, 30);
        choice.cut_to(Duration::from_secs(4));
        choice.cut_from(Duration::from_secs(9));
        assert!(choice.cut().from < choice.cut().to);
        assert_eq!(choice.cut().to, Duration::from_secs(4));
    }

    #[test]
    fn a_cut_is_put_in_order_and_inside_the_video() {
        let second = Duration::from_secs;
        let cut = Cut { from: second(9), to: second(3) }.inside(second(5));
        assert!(cut.from < cut.to && cut.to <= second(5));
        assert_eq!(Cut { from: second(1), to: second(4) }.inside(second(5)).length(), second(3));
    }
}
