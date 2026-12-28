//! Brings the microphone and the system sound into an even flow, and mixes them.

use std::collections::VecDeque;
use std::ops::Range;
use std::time::Duration;

/// Adds two streams of samples from -1 to 1 into `samples` samples of 16-bit sound. A stream that is too short is silent
/// for the rest, so a source that sends nothing never holds the other one back.
#[must_use]
pub fn mix(one: &[f32], other: &[f32], samples: usize) -> Vec<u8> {
    let at = |stream: &[f32], i: usize| stream.get(i).copied().unwrap_or(0.0);
    (0..samples)
        .flat_map(|i| {
            let sum = (at(one, i) + at(other, i)).clamp(-1.0, 1.0);
            #[allow(clippy::cast_possible_truncation, reason = "the value is inside the range of i16")]
            let sample = (sum * f32::from(i16::MAX)) as i16;
            sample.to_le_bytes()
        })
        .collect()
}

/// Which samples of a piece belong to the video when a pause begins or ends within it. The piece holds what was heard in the last
/// `gap`; `paused` and `resumed` tell how long ago a pause that lasts has begun and the last one has ended. Left and right stay
/// together. Without this every pause would move the sound by a part of a piece.
#[must_use]
pub fn outside_pause(
    samples: usize,
    gap: Duration,
    paused: Option<Duration>,
    resumed: Option<Duration>,
) -> Range<usize> {
    let count = |time: Duration| {
        let part = time.as_secs_f64() / gap.as_secs_f64().max(f64::EPSILON);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a part of a short piece"
        )]
        let pairs = (samples as f64 / 2.0 * part.min(1.0)).round() as usize;
        (pairs * 2).min(samples)
    };
    let end = paused.map_or(samples, |ago| samples - count(ago));
    let start = resumed.filter(|_| paused.is_none()).map_or(0, |ago| samples - count(ago));
    start..end
}

/// Sound of one device on its way. It comes in pieces of its own size and at its own time. A little is held back, so a piece
/// that is late leaves no hole; without that every small delay would be heard as a crackle.
#[derive(Debug)]
pub struct Flow {
    /// Pairs of 32-bit samples, left and right.
    heard: VecDeque<u8>,
    flowing: bool,
    /// How often nothing new had come.
    quiet: u8,
    ready: usize,
    most: usize,
}

/// Bytes of a pair of samples.
const PAIR: usize = 8;
/// After this many looks without anything new, what is left over belongs to a sound that has ended.
const ENDED: u8 = 10;

impl Flow {
    /// `ready` samples are held back; with more than `most` waiting, the device runs ahead and the oldest are dropped.
    #[must_use]
    pub fn new(ready: usize, most: usize) -> Self {
        Self { heard: VecDeque::new(), flowing: false, quiet: 0, ready, most }
    }

    pub fn hear(&mut self, new: &mut VecDeque<u8>) {
        if !new.is_empty() {
            self.quiet = 0;
            self.heard.append(new);
        }
    }

    pub fn clear(&mut self) {
        self.heard.clear();
        self.flowing = false;
    }

    fn waiting(&self) -> usize {
        self.heard.len() / PAIR * 2
    }

    /// At most `samples` samples from -1 to 1; none while too little has come to go on evenly.
    pub fn take(&mut self, samples: usize) -> Vec<f32> {
        if !self.flowing {
            if self.waiting() < samples + self.ready {
                self.quiet = self.quiet.saturating_add(1);
                if self.quiet > ENDED {
                    self.heard.clear();
                }
                return Vec::new();
            }
            self.flowing = true;
        }
        if self.waiting() > samples + self.most {
            // whole pairs, so left and right never change places
            let extra = (self.waiting() - samples - self.ready) / 2 * PAIR;
            self.heard.drain(..extra);
        }
        self.flowing = self.waiting() >= samples;
        let bytes: Vec<u8> = self.heard.drain(..self.waiting().min(samples) / 2 * PAIR).collect();
        bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples that count up from `from`.
    fn piece(from: u16, samples: u16) -> VecDeque<u8> {
        (from..from + samples).flat_map(|i| f32::from(i).to_le_bytes()).collect()
    }

    #[test]
    fn a_piece_that_is_late_leaves_no_hole() {
        let mut flow = Flow::new(8, 100);
        flow.hear(&mut piece(0, 10));
        assert!(flow.take(10).is_empty(), "too little to begin with");
        flow.hear(&mut piece(10, 10));
        let mut heard = flow.take(10);
        // the next piece does not come in time
        heard.extend(flow.take(8));
        flow.hear(&mut piece(20, 10));
        heard.extend(flow.take(10));
        let all: Vec<f32> = (0..28).map(|i: u16| f32::from(i)).collect();
        assert_eq!(heard, all);
    }

    #[test]
    fn a_device_that_runs_ahead_is_brought_back() {
        let mut flow = Flow::new(8, 20);
        flow.hear(&mut piece(0, 100));
        assert_eq!(flow.take(10).first(), Some(&82.0));
        assert_eq!(flow.waiting(), 8);
    }

    #[test]
    fn the_rest_of_an_old_sound_does_not_begin_the_next_one() {
        let mut flow = Flow::new(8, 100);
        flow.hear(&mut piece(0, 4));
        for _ in 0..=ENDED {
            assert_eq!(flow.take(10).len(), 0);
        }
        flow.hear(&mut piece(50, 20));
        assert_eq!(flow.take(10).first(), Some(&50.0));
    }

    fn samples(bytes: &[u8]) -> Vec<i16> {
        bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect()
    }

    #[test]
    fn two_loud_streams_do_not_wrap_around() {
        assert_eq!(samples(&mix(&[0.9, -0.9], &[0.9, -0.9], 2)), [i16::MAX, -i16::MAX]);
    }

    #[test]
    fn a_pause_cuts_a_piece_where_it_begins_and_ends() {
        let ms = Duration::from_millis;
        let (gap, all) = (ms(20), 1920);
        assert_eq!(outside_pause(all, gap, None, None), 0..all);
        assert_eq!(outside_pause(all, gap, None, Some(ms(5000))), 0..all, "long ago");
        assert_eq!(outside_pause(all, gap, Some(ms(5)), None), 0..1440, "the last quarter is in the pause");
        assert_eq!(outside_pause(all, gap, Some(ms(300)), None), 0..0, "the whole piece is");
        assert_eq!(outside_pause(all, gap, None, Some(ms(5))), 1440..all, "only the last quarter is not");
        // many pauses at any moment: what is kept is as long as what was recorded
        let (mut kept, mut wanted) = (0, 0.0);
        for i in 0..200_u64 {
            let (before, after) = (ms(i * 7 % 20), ms(i * 13 % 20));
            let ago = ms(20 - i * 7 % 20);
            kept += outside_pause(all, gap, Some(ago), None).len() + outside_pause(all, gap, None, Some(after)).len();
            wanted += (before + after).as_secs_f64() * 96_000.0;
        }
        let kept = f64::from(u32::try_from(kept).unwrap());
        assert!((kept - wanted).abs() < 96.0, "less than a thousandth of a second: {kept} of {wanted}");
    }

    #[test]
    fn a_missing_stream_is_silence() {
        assert_eq!(samples(&mix(&[], &[1.0], 3)), [i16::MAX, 0, 0]);
    }
}
