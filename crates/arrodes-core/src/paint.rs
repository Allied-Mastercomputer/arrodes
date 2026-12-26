//! Draws clicks and keys into a picture that is about to be encoded.

/// A colour with its strength: blue, green, red, alpha.
pub type Bgra = [u8; 4];

/// A picture of rows from top to bottom, four bytes a pixel.
pub struct Picture<'a> {
    pixels: &'a mut [u8],
    width: usize,
    height: usize,
}

impl<'a> Picture<'a> {
    /// `None` when the buffer does not hold `width` × `height` pixels.
    #[must_use]
    pub fn new(pixels: &'a mut [u8], width: u32, height: u32) -> Option<Self> {
        let (width, height) = (width as usize, height as usize);
        (pixels.len() == width * height * 4).then_some(Self { pixels, width, height })
    }

    /// Over a buffer already known to hold `width` × `height` pixels.
    pub(crate) fn over(pixels: &'a mut [u8], width: u32, height: u32) -> Self {
        Self { pixels, width: width as usize, height: height as usize }
    }

    fn blend(&mut self, x: i32, y: i32, color: Bgra, cover: u8) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return };
        if x >= self.width || y >= self.height {
            return;
        }
        let alpha = u32::from(color[3]) * u32::from(cover) / 255;
        let at = (y * self.width + x) * 4;
        for (old, new) in self.pixels[at..at + 3].iter_mut().zip(color) {
            let mixed = (u32::from(new) * alpha + u32::from(*old) * (255 - alpha)) / 255;
            *old = u8::try_from(mixed).unwrap_or(u8::MAX);
        }
    }

    /// A filled circle with a line around it.
    pub fn ring(&mut self, center: (i32, i32), radius: i32, fill: Bgra, line: Bgra, line_width: i32) {
        let inner = (radius - line_width).max(0);
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let far = dx * dx + dy * dy;
                if far <= radius * radius {
                    let color = if far >= inner * inner { line } else { fill };
                    self.blend(center.0 + dx, center.1 + dy, color, 255);
                }
            }
        }
    }

    /// A filled box.
    pub fn fill(&mut self, left: i32, top: i32, width: i32, height: i32, color: Bgra) {
        for y in top..top + height {
            for x in left..left + width {
                self.blend(x, y, color, 255);
            }
        }
    }

    /// A straight line with round ends and smooth edges.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Bgra) {
        let half = width / 2.0;
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = (dx * dx + dy * dy).max(f32::EPSILON);
        #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of i32")]
        let edge = |a: f32, b: f32| ((a.min(b) - half - 1.0).floor() as i32, (a.max(b) + half + 1.0).ceil() as i32);
        let ((left, right), (top, bottom)) = (edge(from.0, to.0), edge(from.1, to.1));
        #[allow(clippy::cast_precision_loss, reason = "a place in a picture is far inside what f32 holds exactly")]
        for y in top.max(0)..=bottom {
            for x in left.max(0)..=right {
                let (px, py) = (x as f32 + 0.5 - from.0, y as f32 + 0.5 - from.1);
                let along = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
                let far = (px - along * dx).hypot(py - along * dy);
                let cover = (half + 0.5 - far).clamp(0.0, 1.0);
                if cover > 0.0 {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 0 to 255")]
                    self.blend(x, y, color, (cover * 255.0) as u8);
                }
            }
        }
    }

    /// A shape given by how much of each pixel it covers, such as a line of text.
    pub fn stamp(&mut self, left: i32, top: i32, stamp_width: usize, cover: &[u8], color: Bgra) {
        if stamp_width == 0 {
            return;
        }
        for (y, row) in (top..).zip(cover.chunks_exact(stamp_width)) {
            for (x, &amount) in (left..).zip(row) {
                if amount > 0 {
                    self.blend(x, y, color, amount);
                }
            }
        }
    }
}

/// Turns the rows upside down, the order the encoder reads.
pub fn flip_rows(pixels: &mut [u8], width: u32) {
    let row = width as usize * 4;
    if row == 0 {
        return;
    }
    let rows = pixels.len() / row;
    for y in 0..rows / 2 {
        let (upper, lower) = pixels.split_at_mut((rows - 1 - y) * row);
        upper[y * row..(y + 1) * row].swap_with_slice(&mut lower[..row]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitmap::Bitmap;

    const WHITE: Bgra = [255, 255, 255, 255];

    #[test]
    fn a_ring_at_the_edge_stays_inside_the_picture() {
        let mut pixels = vec![0; 10 * 10 * 4];
        Picture::new(&mut pixels, 10, 10).unwrap().ring((0, 0), 4, WHITE, WHITE, 1);
        assert_eq!(pixels[..3], [255, 255, 255]);
        assert_eq!(pixels[9 * 4..9 * 4 + 3], [0, 0, 0]);
    }

    #[test]
    fn half_strength_gives_half_the_colour() {
        let mut pixels = vec![0; 4];
        Picture::new(&mut pixels, 1, 1).unwrap().fill(0, 0, 1, 1, [200, 100, 50, 128]);
        assert_eq!(pixels, [100, 50, 25, 0]);
    }

    #[test]
    fn a_line_covers_its_middle_and_nothing_far_away() {
        let mut pixels = vec![0; 20 * 20 * 4];
        Picture::new(&mut pixels, 20, 20).unwrap().line((2.0, 10.0), (18.0, 10.0), 4.0, WHITE);
        assert_eq!(pixels[(10 * 20 + 10) * 4], 255);
        assert_eq!(pixels[(2 * 20 + 10) * 4], 0);
    }

    #[test]
    fn a_buffer_of_the_wrong_size_is_refused() {
        assert!(Picture::new(&mut [0; 12], 2, 2).is_none());
    }

    #[test]
    fn flipping_swaps_first_and_last_row() {
        let mut pixels = vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3];
        flip_rows(&mut pixels, 1);
        assert_eq!(pixels, [3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1]);
    }

    #[test]
    fn nothing_is_drawn_where_there_is_nothing() {
        let mut picture = Bitmap::filled(4, 4, [0; 4]);
        picture.picture().stamp(1, 1, 0, &[255], [255; 4]);
        picture.picture().stamp(3, 3, 2, &[255; 4], [255; 4]);
        assert_eq!(picture.bgra()[..60], [0; 60]);
        assert_eq!(picture.bgra()[60..63], [255; 3]);
        flip_rows(&mut [], 0);
    }
}
