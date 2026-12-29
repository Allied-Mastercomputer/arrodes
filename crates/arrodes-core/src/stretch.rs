//! Sound at another speed that keeps its pitch: a voice that is twice as fast and not higher.
//!
//! Short grains of the sound are laid over each other at even distances, and taken from it at distances that are longer or
//! shorter. Each grain is looked for near its place, where it goes on best from the one before; without that it would hum.
//! The method is known as WSOLA; this follows an implementation under the MIT licence, see THIRD-PARTY-NOTICES.md.

use std::collections::VecDeque;

/// How long a grain is, and how far around its place the next one is looked for, in seconds.
const GRAIN: f64 = 0.04;
const SEARCH: f64 = 0.01;
/// A grain is never shorter than this, and a short piece gets at least so many of them.
const SHORTEST: f64 = 0.005;
const GRAINS: usize = 8;
/// Every so many samples are compared: enough to find the place, and much less work.
const COMPARED: usize = 4;

type Pair = [f32; 2];

/// Stretches one piece of stereo sound with one speed.
pub struct Stretcher {
    speed: f64,
    hop: usize,
    search: usize,
    window: Vec<f32>,
    heard: VecDeque<Pair>,
    /// The number of the first sample in `heard`.
    heard_from: usize,
    /// What is laid over each other, and how much of a grain each sample has got.
    laid: VecDeque<(Pair, f32)>,
    done: VecDeque<i16>,
    /// Where the next grain is taken from, and where it would be without looking for a better place.
    next: usize,
    ideal: f64,
}

impl Stretcher {
    /// `expected`: how many pairs of samples come out in the end; a short piece gets shorter grains.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "some thousand samples"
    )]
    pub fn new(rate: u32, speed: f64, expected: usize) -> Self {
        let samples = |seconds: f64| (f64::from(rate) * seconds).round() as usize;
        let shortest = (samples(SHORTEST) / 2).max(2);
        let hop = (samples(GRAIN) / 2).min((expected / GRAINS).max(shortest)).max(2);
        let grain = hop * 2;
        let turn = |i: usize| (std::f64::consts::TAU * (i as f64 + 0.5) / grain as f64).cos();
        Self {
            speed: speed.max(0.01),
            hop,
            search: samples(SEARCH).min(hop),
            window: (0..grain).map(|i| (0.5 - 0.5 * turn(i)) as f32).collect(),
            heard: VecDeque::new(),
            heard_from: 0,
            laid: VecDeque::new(),
            done: VecDeque::new(),
            next: 0,
            ideal: 0.0,
        }
    }

    /// More of the recorded sound, left and right by turns.
    pub fn push(&mut self, samples: &[i16]) {
        let part = |sample: i16| f32::from(sample) / 32768.0;
        self.heard.extend(samples.as_chunks::<2>().0.iter().map(|[left, right]| [part(*left), part(*right)]));
        self.lay();
    }

    /// Nothing more comes.
    pub fn finish(&mut self) {
        // the last grains reach beyond the end, into silence
        let more = self.window.len() * 2 + self.search;
        self.heard.extend(std::iter::repeat_n([0.0; 2], more));
        self.lay();
        let rest = self.laid.len();
        self.give(rest);
    }

    /// How many pairs of samples are ready.
    #[must_use]
    pub fn ready(&self) -> usize {
        self.done.len() / 2
    }

    /// The next `count` pairs of samples; silence for what is missing.
    pub fn take(&mut self, count: usize) -> Vec<i16> {
        let mut samples: Vec<i16> = self.done.drain(..(count * 2).min(self.done.len())).collect();
        samples.resize(count * 2, 0);
        samples
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "numbers of samples"
    )]
    fn lay(&mut self) {
        let grain = self.window.len();
        loop {
            let ideal = self.ideal + self.hop as f64 * self.speed;
            let target = ideal.round() as usize;
            let needed = (self.next + self.hop + grain).max(target + self.search + grain);
            if self.heard_from + self.heard.len() < needed {
                return;
            }
            self.lay_grain();
            self.give(self.hop);
            self.next = self.best_near(target, self.next + self.hop);
            self.ideal = ideal;
            // the next grain and what it is compared with lie behind this
            let gone = self.next.min(target.saturating_sub(self.search)).saturating_sub(self.heard_from);
            self.heard.drain(..gone.min(self.heard.len()));
            self.heard_from += gone;
        }
    }

    fn lay_grain(&mut self) {
        if self.laid.len() < self.window.len() {
            self.laid.resize(self.window.len(), ([0.0; 2], 0.0));
        }
        let first = self.next - self.heard_from;
        let grain = self.heard.range(first..first + self.window.len());
        for ((sum, weight), (sample, share)) in self.laid.iter_mut().zip(grain.zip(&self.window)) {
            sum[0] += sample[0] * share;
            sum[1] += sample[1] * share;
            *weight += share;
        }
    }

    /// Hands out what no later grain reaches any more. The share of the grains is taken out again, so a piece is as loud at its
    /// beginning as in its middle.
    fn give(&mut self, count: usize) {
        for ([left, right], weight) in self.laid.drain(..count.min(self.laid.len())) {
            let whole = |sum: f32| {
                #[allow(clippy::cast_possible_truncation, reason = "the value is inside the range of i16")]
                let sample = (sum / weight.max(1e-4) * 32768.0).clamp(-32768.0, 32767.0) as i16;
                sample
            };
            self.done.extend([whole(left), whole(right)]);
        }
    }

    /// The place near `target` where the sound is most like it is at `goes_on`, which is how the last grain would go on.
    fn best_near(&self, target: usize, goes_on: usize) -> usize {
        let one = |at: usize| self.heard.get(at - self.heard_from).map_or(0.0, |[left, right]| left + right);
        let grain = self.window.len();
        let wanted: Vec<f32> = (0..grain).step_by(COMPARED).map(|i| one(goes_on + i)).collect();
        if wanted.iter().all(|sample| *sample == 0.0) {
            return target;
        }
        let likeness = |from: usize| {
            let (mut both, mut energy) = (0.0_f32, 0.0_f32);
            for (i, wanted) in wanted.iter().enumerate() {
                let sample = one(from + i * COMPARED);
                both += sample * wanted;
                energy += sample * sample;
            }
            if energy > 0.0 {
                both / energy.sqrt()
            } else {
                0.0
            }
        };
        let first = target.saturating_sub(self.search).max(self.heard_from);
        (first..=target + self.search)
            .map(|from| (from, likeness(from)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(target, |(from, _)| from)
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "made sounds of a few seconds"
)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn tone(hertz: f64, seconds: f64) -> Vec<i16> {
        let count = (seconds * f64::from(RATE)) as usize;
        let at = |i: usize| (std::f64::consts::TAU * hertz * i as f64 / f64::from(RATE)).sin() * 16_000.0;
        (0..count).flat_map(|i| [at(i) as i16; 2]).collect()
    }

    /// The stretched sound, handed in in pieces that fit to nothing.
    fn stretched(sound: &[i16], speed: f64) -> Vec<i16> {
        let expected = (sound.len() as f64 / 2.0 / speed) as usize;
        let mut stretcher = Stretcher::new(RATE, speed, expected);
        let mut made = Vec::new();
        for piece in sound.chunks(1234) {
            stretcher.push(piece);
            made.extend(stretcher.take(stretcher.ready()));
        }
        stretcher.finish();
        assert!(made.len() / 2 + stretcher.ready() >= expected, "nothing is missing at {speed}");
        made.extend(stretcher.take(expected - made.len() / 2));
        made
    }

    /// How high it sounds, by how often the left side passes through zero upwards.
    fn height(sound: &[i16]) -> f64 {
        let left: Vec<i16> = sound.iter().step_by(2).copied().collect();
        let ups = left.windows(2).filter(|two| two[0] < 0 && two[1] >= 0).count();
        ups as f64 * f64::from(RATE) / left.len() as f64
    }

    #[test]
    fn another_speed_changes_the_length_and_not_the_pitch() {
        for speed in [0.5, 1.5, 2.0, 4.0] {
            let made = stretched(&tone(440.0, 2.0), speed);
            assert_eq!(made.len() / 2, (2.0 * f64::from(RATE) / speed) as usize);
            let heard = height(&made);
            assert!((heard - 440.0).abs() < 12.0, "{heard} Hz at {speed}");
        }
    }

    #[test]
    fn it_is_as_loud_as_it_was_from_the_first_moment() {
        for speed in [0.5, 2.0] {
            let made = stretched(&tone(440.0, 1.0), speed);
            let loudest = |part: &[i16]| part.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0);
            let (begin, whole) = (loudest(&made[..2 * RATE as usize / 100]), loudest(&made));
            assert!(begin > 14_000, "{begin} in the first hundredth of a second at {speed}");
            assert!(whole < 20_000, "{whole} at {speed}");
        }
    }

    #[test]
    fn a_short_piece_is_heard_whole() {
        // the tone changes in the middle: both halves have to be there
        let mut sound = tone(300.0, 0.1);
        sound.extend(tone(1500.0, 0.1));
        let made = stretched(&sound, 4.0);
        let (one, other) = made.split_at(made.len() / 4 * 2);
        assert!(height(one) < 700.0 && height(other) > 900.0, "{} and {} Hz", height(one), height(other));
    }

    #[test]
    fn silence_stays_silent_and_nothing_at_all_is_no_fault() {
        assert!(stretched(&vec![0; 20_000], 2.0).iter().all(|sample| *sample == 0));
        let mut empty = Stretcher::new(RATE, 2.0, 0);
        empty.finish();
        assert_eq!(empty.take(3), [0; 6]);
    }
}
