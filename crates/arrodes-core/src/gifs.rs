//! Writes a moving picture as a GIF. Only what changes from one picture to the next is written: most of a screen stands still,
//! and a file with every picture whole is far too large to send.

use std::io::Write;
use std::time::Duration;

use gif::{DisposalMethod, Encoder, EncodingError, Frame, Repeat};

use crate::bitmap::Bitmap;

/// A colour that is this near to the one before stands still. Videos tremble a little where nothing moves.
const NEAR: u8 = 10;
/// How much time goes into the choice of 256 colours, from 1, the best, to 30.
const HASTE: i32 = 10;

/// A GIF that is being written. Every picture has the size of the first one.
pub struct GifFile<W: Write> {
    encoder: Encoder<W>,
    size: (u32, u32),
    /// What is seen after all that was written, as blue, green, red, alpha.
    shown: Option<Vec<u8>>,
    /// The last change. It is only written when it is known how long it stays.
    waiting: Option<Frame<'static>>,
    /// The time of all pictures, and how much of it is written, in hundredths of a second.
    passed: Duration,
    written: u64,
}

impl<W: Write> GifFile<W> {
    /// # Errors
    /// When the file cannot be written, or the picture is too large for a GIF.
    pub fn new(to: W, size: (u32, u32)) -> Result<Self, EncodingError> {
        let mut encoder = Encoder::new(to, side(size.0), side(size.1), &[])?;
        encoder.set_repeat(Repeat::Infinite)?;
        Ok(Self { encoder, size, shown: None, waiting: None, passed: Duration::ZERO, written: 0 })
    }

    /// Adds a picture that is seen for `time`. One of another size is left out.
    ///
    /// # Errors
    /// When the file cannot be written.
    pub fn add(&mut self, picture: &Bitmap, time: Duration) -> Result<(), EncodingError> {
        if (picture.width(), picture.height()) == self.size {
            if let Some(change) = self.change(picture.bgra()) {
                self.write_waiting()?;
                self.waiting = Some(change);
            }
        }
        self.passed += time;
        Ok(())
    }

    /// # Errors
    /// When the file cannot be written.
    pub fn finish(mut self) -> Result<(), EncodingError> {
        self.write_waiting()
    }

    /// Writes the last change, with the time that has passed since. Times are rounded all together, so nothing drifts.
    fn write_waiting(&mut self) -> Result<(), EncodingError> {
        let Some(mut frame) = self.waiting.take() else { return Ok(()) };
        let until = u64::try_from((self.passed.as_millis() + 5) / 10).unwrap_or(u64::MAX).max(self.written + 2);
        frame.delay = u16::try_from(until - self.written).unwrap_or(u16::MAX);
        self.written = until;
        self.encoder.write_frame(&frame)
    }

    /// The part that differs from what is shown; what stands still in it is clear. `None` when nothing differs.
    fn change(&mut self, new: &[u8]) -> Option<Frame<'static>> {
        let width = self.size.0 as usize;
        let first = self.shown.is_none();
        let shown = self.shown.get_or_insert_with(|| vec![0; new.len()]);
        let (old, new) = (shown.as_chunks_mut::<4>().0, new.as_chunks::<4>().0);
        let differs = |a: &[u8; 4], b: &[u8; 4]| first || (0..3).any(|i| a[i].abs_diff(b[i]) > NEAR);
        let (mut left, mut right, mut top, mut bottom) = (width, 0, usize::MAX, 0);
        for (y, (old, new)) in old.chunks(width.max(1)).zip(new.chunks(width.max(1))).enumerate() {
            let mut changed = old.iter().zip(new).enumerate().filter(|(_, (a, b))| differs(a, b)).map(|(x, _)| x);
            if let Some(start) = changed.next() {
                let end = changed.next_back().unwrap_or(start);
                (left, right) = (left.min(start), right.max(end + 1));
                (top, bottom) = (top.min(y), y + 1);
            }
        }
        if right == 0 {
            return None;
        }
        let mut part = Vec::with_capacity((right - left) * (bottom - top) * 4);
        for y in top..bottom {
            for at in y * width + left..y * width + right {
                if differs(&old[at], &new[at]) {
                    let [b, g, r, _] = new[at];
                    old[at] = new[at];
                    part.extend([r, g, b, 255]);
                } else {
                    part.extend([0; 4]);
                }
            }
        }
        let mut frame = Frame::from_rgba_speed(small(right - left), small(bottom - top), &mut part, HASTE);
        (frame.left, frame.top, frame.dispose) = (small(left), small(top), DisposalMethod::Keep);
        Some(frame)
    }
}

fn side(length: u32) -> u16 {
    u16::try_from(length).unwrap_or(u16::MAX)
}

fn small(length: usize) -> u16 {
    u16::try_from(length).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quiet ground that trembles, with a red box at `left`.
    fn screen(left: i32, tremble: u8) -> Bitmap {
        let mut picture = Bitmap::filled(320, 200, [200 + tremble, 200, 200, 255]);
        picture.picture().fill(left, 40, 20, 20, [0, 0, 255, 255]);
        picture
    }

    fn write(pictures: &[Bitmap], time: Duration) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut file = GifFile::new(&mut bytes, (320, 200)).unwrap();
        for picture in pictures {
            file.add(picture, time).unwrap();
        }
        file.finish().unwrap();
        bytes
    }

    fn frames(bytes: &[u8]) -> Vec<Frame<'static>> {
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut decoder = options.read_info(bytes).unwrap();
        let mut frames = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            frames.push(frame.clone());
        }
        frames
    }

    #[test]
    fn what_stands_still_is_written_once() {
        let still: Vec<Bitmap> = (0..50).map(|i| screen(30, i % 5)).collect();
        let all = frames(&write(&still, Duration::from_millis(100)));
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].delay, 500, "it stays for all five seconds");
    }

    #[test]
    fn only_the_part_that_moves_is_written_and_the_rest_stays() {
        let all = frames(&write(&[screen(30, 0), screen(40, 3), screen(40, 0)], Duration::from_millis(66)));
        assert_eq!(all.len(), 2);
        assert_eq!((all[1].left, all[1].top, all[1].width, all[1].height), (30, 40, 30, 20));
        assert_eq!(all[1].dispose, DisposalMethod::Keep);
        // the ground where the box was, the box where it still is and so is not told, the box where it is new
        let row = all[1].buffer.as_chunks::<4>().0;
        assert!(row[5][3] == 255 && row[5][0].abs_diff(200) < 12, "{:?}", row[5]);
        assert_eq!(row[15][3], 0);
        assert!(row[25][3] == 255 && row[25][0] > 230 && row[25][1] < 25, "{:?}", row[25]);
    }

    #[test]
    fn the_times_do_not_drift_and_a_strange_picture_is_left_out() {
        let mut moving: Vec<Bitmap> = (0..30).map(|i| screen(i * 5, 0)).collect();
        moving.push(Bitmap::filled(10, 10, [0; 4]));
        let all = frames(&write(&moving, Duration::from_micros(66_667)));
        assert_eq!(all.len(), 30);
        let total: u32 = all.iter().map(|frame| u32::from(frame.delay)).sum();
        assert!(total.abs_diff(207) <= 1, "{total}");
    }
}
