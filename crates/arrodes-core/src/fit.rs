//! Plans a recording that stays under an upload limit.

/// The share of the limit the streams may use, in percent; the rest covers the container and bitrate drift.
const USABLE_PERCENT: u64 = 95;
/// Audio bitrate of a fitted video, in bits per second.
const AUDIO_BPS: u64 = 96_000;

/// Picture settings from sharpest to smallest: the lowest video bitrate each needs, its height and frame rate.
/// The bitrates are starting values, to be tuned on real recordings.
const STEPS: [(u64, u32, u32); 4] =
    [(2_200_000, 1080, 30), (1_100_000, 1080, 15), (600_000, 720, 15), (250_000, 720, 10)];

/// Encoder settings for one video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FitPlan {
    pub video_bps: u64,
    /// Zero when the recording has no sound.
    pub audio_bps: u64,
    pub max_height: u32,
    pub fps: u32,
}

/// The settings that keep a recording of `seconds` under `limit_bytes`. `None`: it is too long to stay readable, so
/// the person has to trim it first.
#[must_use]
pub fn fit(seconds: u64, limit_bytes: u64, has_audio: bool) -> Option<FitPlan> {
    let audio_bps = if has_audio { AUDIO_BPS } else { 0 };
    let total_bps = (limit_bytes.saturating_mul(8) / 100).saturating_mul(USABLE_PERCENT) / seconds.max(1);
    let video_bps = total_bps.checked_sub(audio_bps)?;
    let (_, max_height, fps) = STEPS.into_iter().find(|(least, ..)| video_bps >= *least)?;
    Some(FitPlan { video_bps, audio_bps, max_height, fps })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: u64 = 20_000_000;

    #[test]
    fn a_fitted_video_stays_under_the_limit() {
        for seconds in [1, 30, 60, 180, 400] {
            let plan = fit(seconds, LIMIT, true).unwrap();
            assert!((plan.video_bps + plan.audio_bps) * seconds / 8 <= LIMIT, "{seconds}s: {plan:?}");
        }
    }

    #[test]
    fn a_longer_video_gets_a_smaller_picture() {
        let picture = |seconds| fit(seconds, LIMIT, true).map(|p| (p.max_height, p.fps));
        assert_eq!(picture(60), Some((1080, 30)));
        assert_eq!(picture(120), Some((1080, 15)));
        assert_eq!(picture(180), Some((720, 15)));
        assert_eq!(picture(400), Some((720, 10)));
    }

    #[test]
    fn a_video_too_long_to_read_has_no_plan() {
        assert_eq!(fit(3600, LIMIT, true), None);
    }
}
