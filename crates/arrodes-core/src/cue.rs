//! The short sounds that say what the app does: the shutter, the start and the end of a recording, the count before them.
//! They are made here, so no sound file has to be carried along.

use std::f32::consts::TAU;

/// Samples a second.
const RATE: u32 = 44_100;
/// How loud the loudest of them is, from 0 to 1. They accompany work and never startle.
const LOUD: f32 = 0.35;

/// What is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
    /// A picture was taken.
    Shutter,
    /// A second of the count.
    Tick,
    /// The recording begins now.
    Start,
    /// The recording has ended.
    Stop,
}

impl Cue {
    pub const ALL: [Self; 4] = [Self::Shutter, Self::Tick, Self::Start, Self::Stop];

    /// The sound as the bytes of a WAV file with one channel of 16 bits.
    #[must_use]
    pub fn wav(self) -> Vec<u8> {
        let samples = match self {
            // the curtain opens and closes
            Self::Shutter => [click(0.03, 1), silence(0.05), click(0.045, 7)].concat(),
            Self::Tick => tone(1000.0, 0.05),
            Self::Start => [tone(660.0, 0.09), tone(990.0, 0.14)].concat(),
            Self::Stop => [tone(990.0, 0.09), tone(660.0, 0.14)].concat(),
        };
        let bytes = u32::try_from(samples.len() * 2).unwrap_or_default();
        let mut wav = Vec::with_capacity(samples.len() * 2 + 44);
        wav.extend(b"RIFF");
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        // plain samples, one channel
        wav.extend(1_u16.to_le_bytes());
        wav.extend(1_u16.to_le_bytes());
        wav.extend(RATE.to_le_bytes());
        wav.extend((RATE * 2).to_le_bytes());
        wav.extend(2_u16.to_le_bytes());
        wav.extend(16_u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        for sample in samples {
            #[allow(clippy::cast_possible_truncation, reason = "the value is inside the range of i16")]
            let sample = (sample.clamp(-1.0, 1.0) * LOUD * f32::from(i16::MAX)) as i16;
            wav.extend(sample.to_le_bytes());
        }
        wav
    }
}

/// How many samples a time has, and each with its time and how far it is through, from 0 to 1.
fn moments(seconds: f32) -> impl Iterator<Item = (f32, f32)> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a cue has a few thousand samples"
    )]
    let (count, rate) = ((seconds * RATE as f32) as u16, RATE as f32);
    (0..count).map(move |i| (f32::from(i) / rate, f32::from(i) / f32::from(count)))
}

fn silence(seconds: f32) -> Vec<f32> {
    moments(seconds).map(|_| 0.0).collect()
}

/// A soft bell: it comes quickly and fades.
fn tone(pitch: f32, seconds: f32) -> Vec<f32> {
    moments(seconds)
        .map(|(time, through)| {
            let rise = (time * 250.0).min(1.0);
            (time * pitch * TAU).sin() * rise * (1.0 - through).powi(2)
        })
        .collect()
}

/// A click of something small and solid. Bare noise sounds like breaking glass, so its high part is taken away and a low knock
/// is put under it. The seed makes one unlike the other.
fn click(seconds: f32, seed: u32) -> Vec<f32> {
    /// How much of the high part is left, from 0 to 1.
    const DULL: f32 = 0.16;
    /// The pitch of the knock.
    const KNOCK: f32 = 190.0;
    let (mut state, mut smooth) = (seed.wrapping_mul(2_654_435_761) | 1, 0.0_f32);
    moments(seconds)
        .map(|(time, through)| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let value = f32::from(i16::from_le_bytes([state.to_le_bytes()[1], state.to_le_bytes()[2]])) / 32_768.0;
            smooth += (value - smooth) * DULL;
            let rise = (time * 1500.0).min(1.0);
            (smooth * 1.4 + (time * KNOCK * TAU).sin() * 0.5) * rise * (1.0 - through).powi(3)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_is_a_short_sound_that_can_be_heard() {
        for cue in Cue::ALL {
            let wav = cue.wav();
            let bytes = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]);
            assert_eq!((&wav[..4], &wav[8..12], bytes as usize), (&b"RIFF"[..], &b"WAVE"[..], wav.len() - 44));
            assert!(bytes / 2 < RATE / 3, "{cue:?} is longer than a third of a second");
            let samples = wav[44..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).unsigned_abs());
            let loudest = samples.max().unwrap();
            assert!(loudest > 4_000 && loudest < 14_000, "{cue:?}: {loudest}");
        }
    }

    #[test]
    fn the_start_and_the_end_sound_different() {
        assert_ne!(Cue::Start.wav(), Cue::Stop.wav());
    }
}
