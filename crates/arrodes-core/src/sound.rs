//! Mixes the microphone and the system sound.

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

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(bytes: &[u8]) -> Vec<i16> {
        bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect()
    }

    #[test]
    fn two_loud_streams_do_not_wrap_around() {
        assert_eq!(samples(&mix(&[0.9, -0.9], &[0.9, -0.9], 2)), [i16::MAX, -i16::MAX]);
    }

    #[test]
    fn a_missing_stream_is_silence() {
        assert_eq!(samples(&mix(&[], &[1.0], 3)), [i16::MAX, 0, 0]);
    }
}
