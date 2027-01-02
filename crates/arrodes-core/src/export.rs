//! Decides how a finished video is written: by hand, or so that it fits an upload limit.

use std::ops::Range;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::bitmap::fit_into;
use crate::health::bits_per_second;

/// The share of the limit the streams may use, in percent; the rest covers the container and bitrate drift.
const USABLE_PERCENT: u64 = 95;
const AUDIO_BPS: u64 = 96_000;
/// The most for a video that has to stay under a limit: with a lot of movement the encoder spends more than it was told, so a
/// short video does not go up to the limit.
const MOST_VIDEO_BPS: u64 = 4_000_000;

/// Picture settings from sharpest to smallest: the lowest video bitrate each needs, its height and frame rate.
/// The bitrates are starting values, to be tuned on real recordings.
const STEPS: [(u64, u32, u32); 4] =
    [(2_200_000, 1080, 30), (1_100_000, 1080, 15), (600_000, 720, 15), (250_000, 720, 10)];

/// The frame rates a person can choose, to record at and to export at.
pub const RATES: [u32; 3] = [24, 30, 60];
/// The picture heights a finished video can be made smaller to.
const HEIGHTS: [u32; 3] = [1080, 720, 480];
/// The most pictures a second in a GIF; with more it gets too large to send.
pub const GIF_FPS: u32 = 10;

/// The rate to go on with from one that is kept in the settings or in a recording: the same, or 30 when it is none of
/// [`RATES`]. From 15, 30 shows each picture twice, so it stays even.
#[must_use]
pub fn usual_rate(kept: u32) -> u32 {
    if RATES.contains(&kept) {
        kept
    } else {
        30
    }
}

/// The picture heights worth offering for a video that is `recorded` lines high: its own first, for more lines than it has show
/// nothing more, and then those that are clearly fewer.
#[must_use]
pub fn heights_up_to(recorded: u32) -> Vec<u32> {
    std::iter::once(recorded).chain(HEIGHTS.into_iter().filter(|height| height * 5 <= recorded * 4)).collect()
}

/// The frame rates worth offering for a video that shows at most `most` pictures a second, the highest first: with more, pictures
/// only come twice. All of them when nobody knows.
#[must_use]
pub fn rates_up_to(most: Option<u32>) -> Vec<u32> {
    let all = || RATES.into_iter();
    let most = most.unwrap_or(u32::MAX).max(RATES[0]);
    all().rev().filter(|rate| *rate <= most).collect()
}

/// The rate a video was recorded at, from the times of its pictures in their order. A still screen gives few pictures, so it is
/// told by the quickest dozen in a row and not by the mean. `None` for a video with fewer.
#[must_use]
pub fn seen_rate(times: &[Duration]) -> Option<u32> {
    const ROW: usize = 12;
    let shortest =
        times.windows(ROW + 1).map(|row| row[ROW].saturating_sub(row[0])).filter(|span| !span.is_zero()).min()?;
    let quickest = 12.0 / shortest.as_secs_f64();
    // between two rates it is the nearer one: no recording keeps its rate to the millisecond
    let between = |two: &[u32]| f64::from(two[0] + two[1]) / 2.0;
    let above = RATES.windows(2).take_while(|two| quickest > between(two)).count();
    RATES.get(above).copied()
}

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

/// With less than this nothing can be read any more, however still the screen is.
const LEAST_VIDEO_BPS: u64 = 150_000;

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

    /// The settings for a size and frame rate picked by hand. It gets what a recording of that size gets: with less, letters
    /// blur as soon as something moves beside them. A still screen does not use it up.
    #[must_use]
    pub fn by_hand((width, height): (u32, u32), fps: u32, has_audio: bool) -> Self {
        let video_bps = u64::from(bits_per_second(width, height, fps));
        Self { video_bps, audio_bps: if has_audio { AUDIO_BPS } else { 0 }, max_height: height, fps }
    }

    /// The longest video that stays under `limit` bytes and readable.
    #[must_use]
    pub fn longest(limit: u64) -> Duration {
        let least = STEPS[STEPS.len() - 1].0 + AUDIO_BPS;
        Duration::from_secs(limit.saturating_mul(8 * USABLE_PERCENT) / 100 / least)
    }

    /// About how large the file gets, in bytes.
    #[must_use]
    pub fn size(self, length: Duration) -> u64 {
        let millis = u64::try_from(length.as_millis()).unwrap_or(u64::MAX);
        (self.video_bps + self.audio_bps).saturating_mul(millis) / 8000
    }
}

/// How much of what the recording had is spent on each picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fineness {
    #[default]
    Recorded,
    Good,
    Small,
}

impl Fineness {
    pub const ALL: [Self; 3] = [Self::Recorded, Self::Good, Self::Small];

    const fn percent(self) -> u64 {
        match self {
            Self::Recorded => 100,
            Self::Good => 62,
            Self::Small => 36,
        }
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

/// So many pieces of a video are written to learn how large all of it gets, and so many seconds of each.
const PIECES: usize = 5;
const PIECE_SECONDS: usize = 2;

/// The pictures of a video that tell for the others, as pieces spread evenly over it: they meet still stretches as well as moving ones.
/// A short video is taken whole.
#[must_use]
pub fn samples(pictures: usize, fps: u32) -> Vec<Range<usize>> {
    let piece = fps.max(1) as usize * PIECE_SECONDS;
    if pictures <= piece * (PIECES + 1) {
        return std::iter::once(0..pictures).collect();
    }
    let share = pictures / PIECES;
    // the first one begins with the video, as its file does
    (0..PIECES)
        .map(|i| if i == 0 { 0 } else { i * share + (share - piece) / 2 })
        .map(|from| from..from + piece)
        .collect()
}

/// A picture as the encoder has written it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub bytes: u64,
    /// It is whole in itself. These come at even distances and take many times as much as what changes between them.
    pub whole: bool,
}

/// How many bytes all pictures take, from those of the pieces in their order. The whole ones are counted apart. Where one piece follows another
/// there is more change than the video ever has, so that picture tells nothing unless it is a whole one.
#[must_use]
pub fn from_samples(written: &[Written], pieces: &[Range<usize>], pictures: usize) -> u64 {
    let mean = |bytes: &[u64]| bytes.iter().sum::<u64>() / (bytes.len() as u64).max(1);
    let begins: Vec<usize> = pieces
        .iter()
        .scan(0, |at, piece| {
            let begin = *at;
            *at += piece.len();
            Some(begin)
        })
        .skip(1)
        .collect();
    let all = || written.iter().enumerate();
    let wholes: Vec<usize> = all().filter(|(_, picture)| picture.whole).map(|(at, _)| at).collect();
    // the encoder begins with care, and its first whole picture is about half as large as those that follow
    let first = usize::from(wholes.len() > 2);
    let whole: Vec<u64> = wholes[first..].iter().map(|at| written[*at].bytes).collect();
    let others = all().filter(|(at, picture)| !picture.whole && !begins.contains(at));
    let others: Vec<u64> = others.map(|(_, picture)| picture.bytes).collect();
    let mut distances: Vec<usize> = wholes.windows(2).map(|two| two[1] - two[0]).collect();
    distances.sort_unstable();
    let count = distances.get(distances.len() / 2).map_or(whole.len().min(1), |usual| pictures.div_ceil(*usual));
    mean(&whole) * count as u64 + mean(&others) * pictures.saturating_sub(count) as u64
}

/// How large the file got for one choice, learned by writing pieces of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Trial {
    quality: Quality,
    cut: Cut,
    bytes: u64,
}

/// What the person has chosen for a finished video, and what follows from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub length: Duration,
    /// That of the video as it was recorded.
    size: (u32, u32),
    cut: Cut,
    pub format: Format,
    /// Whether the quality follows the limit, if the video would be larger. Choosing a height or a rate by hand ends that.
    pub fit: bool,
    pub limit: u64,
    pub fineness: Fineness,
    /// How many bytes the whole video has as it was recorded. A still screen takes far less than a moving one, so this tells more
    /// than any rule.
    weight: Option<u64>,
    max_height: u32,
    fps: u32,
    /// The most pictures a second the video shows; `None` until it is known.
    most_fps: Option<u32>,
    /// The last ones, so that going back to a choice asks for nothing again.
    trials: [Option<Trial>; 4],
}

impl Choice {
    #[must_use]
    pub fn new(length: Duration, size: (u32, u32), limit: u64, fit: bool, fps: u32) -> Self {
        let cut = Cut { from: Duration::ZERO, to: length };
        Self {
            length,
            size,
            cut,
            format: Format::default(),
            fit,
            limit,
            fineness: Fineness::default(),
            weight: None,
            max_height: size.1,
            fps: usual_rate(fps),
            most_fps: None,
            trials: [None; 4],
        }
    }

    /// It is known how large the file of the whole video is.
    pub fn weighs(&mut self, bytes: u64) {
        self.weight = Some(bytes).filter(|bytes| *bytes > 0);
    }

    /// The height of the video as it was recorded.
    #[must_use]
    pub fn recorded_height(&self) -> u32 {
        self.size.1
    }

    /// The most pictures a second there can be.
    #[must_use]
    pub fn recorded_rate(&self) -> Option<u32> {
        self.most_fps
    }

    /// The width and height of the pictures now.
    #[must_use]
    pub fn picture(&self) -> (u32, u32) {
        fit_into(self.size, (u32::MAX, self.quality().map_or(self.max_height, |quality| quality.max_height)))
    }

    /// What was recorded, at its full size and rate, is larger than the limit.
    #[must_use]
    pub fn needs_limit(&self) -> bool {
        let whole = Self { fit: false, max_height: self.size.1, fineness: Fineness::Recorded, ..*self };
        let whole = Self { fps: self.most_fps.unwrap_or(self.fps), format: Format::Mp4, ..whole };
        // a trial may tell of it later, but does not take back what the recording itself tells: the choice would go from under the hand
        let reckoned = Self { trials: [None; 4], ..whole };
        whole.size().max(reckoned.size()).is_some_and(|size| size > self.limit)
    }

    /// Nothing about the pictures is changed, whatever is cut.
    fn is_as_recorded(&self) -> bool {
        let rate = self.most_fps.is_none_or(|most| self.fps >= most);
        self.fineness == Fineness::Recorded && self.max_height >= self.size.1 && rate
    }

    /// The limit decides now.
    #[must_use]
    pub fn is_fitted(&self) -> bool {
        self.fit && self.format == Format::Mp4 && self.needs_limit()
    }

    /// It has become known how many pictures a second the video shows. The export has no more.
    pub fn cap_rate(&mut self, most: u32) {
        self.most_fps = Some(most);
        self.fps = self.fps.min(most);
    }

    #[must_use]
    pub fn heights(&self) -> Vec<u32> {
        heights_up_to(self.size.1)
    }

    #[must_use]
    pub fn rates(&self) -> Vec<u32> {
        rates_up_to(self.most_fps)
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
        if self.is_fitted() {
            let fitted = Quality::fitting(self.cut.length(), self.limit, true)?;
            let (max_height, fps) =
                (fitted.max_height.min(self.size.1), fitted.fps.min(self.most_fps.unwrap_or(u32::MAX)));
            return Some(Quality { max_height, fps, ..fitted });
        }
        let size = fit_into(self.size, (u32::MAX, self.max_height));
        let quality = Quality::by_hand(size, self.fps, self.format == Format::Mp4);
        let most = quality.video_bps * self.fineness.percent() / 100;
        // a still screen needs far less than it may have, so a part of that would still be all it needs: what is asked for is a part
        // of what the recording really took
        let length = u64::try_from(self.length.as_millis()).unwrap_or(u64::MAX).max(1);
        let share = self.weight.filter(|_| !self.is_as_recorded()).map(|weight| {
            let whole = Self { cut: Cut { from: Duration::ZERO, to: self.length }, ..*self };
            (whole.share_of(weight, quality).saturating_mul(8000) / length).saturating_sub(quality.audio_bps)
        });
        let video_bps = share.map_or(most, |share| share.clamp(LEAST_VIDEO_BPS, most.max(LEAST_VIDEO_BPS)));
        Some(Quality { max_height: self.max_height, video_bps, ..quality })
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
        if let Some(quality) = self.quality().filter(|_| self.is_fitted()) {
            (self.max_height, self.fps) = (quality.max_height, usual_rate(quality.fps));
            self.fps = self.fps.min(self.most_fps.unwrap_or(u32::MAX));
        }
        self.fit = false;
    }

    /// Pieces were written with this plan, and all of it takes so many bytes.
    pub fn was_tried(&mut self, plan: &ExportPlan, bytes: u64) {
        self.trials.rotate_right(1);
        self.trials[0] = Some(Trial { quality: plan.quality, cut: plan.cut, bytes });
    }

    /// The plan for which nobody knows yet how large the file gets.
    #[must_use]
    pub fn untried(&self) -> Option<ExportPlan> {
        self.plan().filter(|plan| plan.format == Format::Mp4 && self.tried(plan.quality).is_none())
    }

    fn tried(&self, quality: Quality) -> Option<u64> {
        let same = |trial: &&Trial| trial.quality == quality && trial.cut == self.cut;
        self.trials.iter().flatten().find(same).map(|trial| trial.bytes)
    }

    /// About how large the file gets. A GIF cannot be told beforehand.
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        (self.format == Format::Mp4).then_some(())?;
        let quality = self.quality()?;
        if let Some(bytes) = self.tried(quality) {
            return Some(bytes);
        }
        let most = quality.size(self.cut.length());
        Some(self.weight.filter(|_| !self.is_fitted()).map_or(most, |weight| self.share_of(weight, quality)))
    }

    /// About how much of the bytes of the whole recording is left with this cut and this quality. Twice as many lines do not take
    /// four times as much, nor twice as many pictures twice as much: much of a screen stays the same.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "about how many bytes"
    )]
    fn share_of(&self, weight: u64, quality: Quality) -> u64 {
        let length = self.cut.length().as_secs_f64() / self.length.as_secs_f64().max(0.001);
        let lines = f64::from(quality.max_height) / f64::from(self.size.1.max(1));
        let rate = f64::from(quality.fps) / f64::from(self.most_fps.unwrap_or(quality.fps).max(1));
        let fine = self.fineness.percent() as f64 / 100.0;
        (weight as f64 * length * lines.powf(1.4) * rate.min(1.0).sqrt() * fine) as u64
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
    fn pieces_all_over_a_video_tell_for_the_rest() {
        let whole = samples(200, 30);
        assert_eq!((whole.len(), whole[0].clone()), (1, 0..200), "a short one is taken whole");
        let pieces = samples(3000, 30);
        assert_eq!((pieces.len(), pieces[0].clone()), (5, 0..60));
        assert!(pieces.windows(2).all(|two| two[0].end < two[1].start) && pieces[4].end <= 3000, "{pieces:?}");
        // a whole picture every 48 takes 1000, each of the others 10, and where a piece begins anew much has changed
        let mut written: Vec<Written> =
            (0..300).map(|at| Written { bytes: if at % 48 == 0 { 1000 } else { 10 }, whole: at % 48 == 0 }).collect();
        for begins in [60, 120, 180] {
            written[begins].bytes = 700;
        }
        written[0].bytes = 500;
        let real = 63 * 1000 + (3000 - 63) * 10;
        assert_eq!(from_samples(&written, &pieces, 3000), real);
        // pieces as long as that distance begin with a whole picture each, and these count
        let even: Vec<Range<usize>> = (0..5).map(|i| i * 600..i * 600 + 48).collect();
        let written: Vec<Written> =
            (0..240).map(|at| Written { bytes: if at % 48 == 0 { 1000 } else { 10 }, whole: at % 48 == 0 }).collect();
        assert_eq!(from_samples(&written, &even, 3000), real);
        assert_eq!(from_samples(&[], &pieces, 3000), 0);
    }

    #[test]
    fn what_was_tried_counts_more_than_what_is_reckoned() {
        let mut choice = Choice::new(Duration::from_secs(33), (1920, 1080), LIMIT, false, 24);
        choice.weighs(10_200_000);
        let plan = choice.untried().unwrap();
        choice.was_tried(&plan, 13_900_000);
        assert_eq!((choice.size(), choice.untried()), (Some(13_900_000), None));
        choice.fineness = Fineness::Small;
        assert!(choice.size() < Some(10_200_000) && choice.untried().is_some(), "another choice is not known yet");
        choice.fineness = Fineness::Recorded;
        assert_eq!(choice.size(), Some(13_900_000));
        // one that turns out smaller does not take the limit away again
        choice.limit = 10_000_000;
        choice.was_tried(&plan, 9_000_000);
        assert!(choice.needs_limit());
        choice.was_tried(&plan, 13_900_000);
        // a file that turns out too large is made to fit, and that does not go back and forth
        choice.fit = true;
        choice.limit = 12_000_000;
        assert!(choice.is_fitted());
        let fitted = choice.untried().unwrap();
        choice.was_tried(&fitted, 9_000_000);
        assert_eq!((choice.is_fitted(), choice.size(), choice.untried()), (true, Some(9_000_000), None));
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
        let mut choice = Choice::new(Duration::from_secs(180), (1920, 1080), LIMIT, true, 30);
        assert_eq!(choice.quality().map(|q| q.max_height), Some(720));
        choice.cut_to(Duration::from_secs(60));
        assert_eq!(choice.quality().map(|q| q.max_height), Some(1080));
        assert!(!choice.is_over_limit());
    }

    #[test]
    fn a_video_by_hand_gets_what_its_recording_got() {
        for (width, height, fps) in [(1920, 1080, 30), (1920, 1080, 60), (3840, 2160, 30), (3840, 1080, 30)] {
            let quality = Quality::by_hand((width, height), fps, true);
            assert!(quality.video_bps >= u64::from(bits_per_second(width, height, fps)), "{quality:?}");
        }
        let mut choice = Choice::new(Duration::from_secs(9), (3840, 2160), LIMIT, false, 30);
        assert_eq!(choice.quality().map(|q| (q.max_height, q.video_bps)), Some((2160, 37_324_800)), "as recorded");
        choice.set_height(1080);
        assert_eq!(choice.quality().map(|q| q.video_bps), Some(9_331_200));
        choice.fineness = Fineness::Small;
        assert_eq!(choice.quality().map(|q| q.video_bps), Some(9_331_200 * 36 / 100));
    }

    #[test]
    fn the_file_of_the_recording_tells_the_size_better_than_a_rule() {
        let mut choice = Choice::new(Duration::from_secs(100), (1920, 1080), LIMIT, true, 30);
        assert!(choice.needs_limit() && choice.is_fitted(), "by the rule it could be larger");
        choice.weighs(14_000_000);
        assert!(!choice.needs_limit() && !choice.is_fitted(), "but the screen stood still");
        assert_eq!((choice.size(), choice.picture()), (Some(14_000_000), (1920, 1080)));
        choice.cut_to(Duration::from_secs(50));
        assert_eq!(choice.size(), Some(7_000_000));
        choice.set_height(720);
        assert!(choice.size().unwrap() < 7_000_000);
        choice.weighs(96_000_000);
        assert!(choice.is_over_limit() || choice.needs_limit());
    }

    #[test]
    fn the_longest_video_that_fits_does_fit() {
        let longest = Quality::longest(LIMIT);
        assert!(Quality::fitting(longest, LIMIT, true).is_some());
        assert!(Quality::fitting(longest + Duration::from_secs(2), LIMIT, true).is_none());
    }

    #[test]
    fn choosing_by_hand_goes_on_from_the_fitted_quality() {
        let mut choice = Choice::new(Duration::from_secs(180), (1920, 1080), LIMIT, true, 30);
        choice.set_fps(30);
        let quality = choice.quality().unwrap();
        assert_eq!((choice.fit, quality.max_height, quality.fps), (false, 720, 30));
        assert!(choice.is_over_limit());
    }

    #[test]
    fn nothing_above_the_recording_is_offered() {
        assert_eq!(
            [2160, 1080, 900, 720, 400].map(heights_up_to),
            [vec![2160, 1080, 720, 480], vec![1080, 720, 480], vec![900, 720, 480], vec![720, 480], vec![400]]
        );
        assert_eq!(
            [None, Some(60), Some(30), Some(24), Some(15)].map(rates_up_to),
            [vec![60, 30, 24], vec![60, 30, 24], vec![30, 24], vec![24], vec![24]]
        );
        for fit in [false, true] {
            let mut choice = Choice::new(Duration::from_secs(20), (1280, 720), LIMIT, fit, 60);
            choice.cap_rate(24);
            assert_eq!(choice.quality().map(|q| (q.max_height, q.fps)), Some((720, 24)), "fit {fit}");
        }
    }

    #[test]
    fn the_rate_of_a_recording_is_told_by_its_quickest_part() {
        let evenly = |fps: u32, count: u32| (0..count).map(move |i| Duration::from_secs(1) * i / fps);
        assert_eq!(
            [24, 25, 30, 60].map(|fps| seen_rate(&evenly(fps, 90).collect::<Vec<_>>())),
            [Some(24), Some(24), Some(30), Some(60)]
        );
        // most of it stands still, and something moves for a second
        let moves = evenly(60, 60).map(|at| at + Duration::from_secs(10));
        let all: Vec<_> =
            evenly(10, 90).chain(moves).chain(evenly(10, 90).map(|at| at + Duration::from_secs(12))).collect();
        assert_eq!(seen_rate(&all), Some(60));
        // pictures of a screen of 60 Hz come up to a refresh too early or too late
        let uneven: Vec<_> =
            evenly(30, 90).enumerate().map(|(i, at)| at + Duration::from_millis([0, 16, 5][i % 3])).collect();
        assert_eq!(seen_rate(&uneven), Some(30));
        assert_eq!(seen_rate(&evenly(30, 5).collect::<Vec<_>>()), None);
    }

    #[test]
    fn by_hand_the_rate_is_always_one_of_the_choices() {
        let rate = |recorded, fit| {
            let mut choice = Choice::new(Duration::from_secs(180), (1920, 1080), LIMIT, fit, recorded);
            choice.set_height(720);
            choice.quality().map(|q| q.fps)
        };
        assert_eq!([24, 30, 60, 15].map(|fps| rate(fps, false)), [Some(24), Some(30), Some(60), Some(30)]);
        assert_eq!(rate(60, true), Some(30), "the limit had chosen 15");
    }

    #[test]
    fn the_ends_of_a_cut_never_cross() {
        let mut choice = Choice::new(Duration::from_secs(10), (1920, 1080), LIMIT, true, 30);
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
