//! Pictures in memory.

use crate::area::Area;
use crate::paint::Picture;

/// A picture: rows from top to bottom, blue, green, red, alpha.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bitmap({} × {})", self.width, self.height)
    }
}

impl Bitmap {
    /// `None` when the bytes are not exactly `width` × `height` pixels.
    #[must_use]
    pub fn new(width: u32, height: u32, bgra: Vec<u8>) -> Option<Self> {
        (bgra.len() == width as usize * height as usize * 4).then_some(Self { width, height, bgra })
    }

    /// A picture of one colour.
    #[must_use]
    pub fn filled(width: u32, height: u32, color: [u8; 4]) -> Self {
        Self { width, height, bgra: color.repeat(width as usize * height as usize) }
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn bgra(&self) -> &[u8] {
        &self.bgra
    }

    /// The pixels, to be painted on.
    pub fn bgra_mut(&mut self) -> &mut [u8] {
        &mut self.bgra
    }

    #[must_use]
    pub fn into_bgra(self) -> Vec<u8> {
        self.bgra
    }

    /// From pixels with red first; `None` when there are not as many as the size says.
    #[must_use]
    pub fn from_rgba(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Self> {
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        Self::new(width, height, rgba)
    }

    #[must_use]
    pub fn rgba(&self) -> Vec<u8> {
        self.bgra.as_chunks::<4>().0.iter().flat_map(|[b, g, r, a]| [*r, *g, *b, *a]).collect()
    }

    /// The whole picture as an area that starts at zero.
    #[must_use]
    pub fn bounds(&self) -> Area {
        Area { left: 0, top: 0, width: self.width, height: self.height }
    }

    /// To draw on.
    pub fn picture(&mut self) -> Picture<'_> {
        Picture::over(&mut self.bgra, self.width, self.height)
    }

    fn row(&self, y: u32, left: u32, width: u32) -> &[u8] {
        let from = (y as usize * self.width as usize + left as usize) * 4;
        &self.bgra[from..from + width as usize * 4]
    }

    /// The part inside `area`; `None` when they do not meet.
    #[must_use]
    pub fn crop(&self, area: Area) -> Option<Self> {
        let area = area.within(self.bounds())?;
        let (left, top) = (area.left.unsigned_abs(), area.top.unsigned_abs());
        // row by row: a desktop has tens of millions of bytes
        let mut bgra = Vec::with_capacity(area.width as usize * area.height as usize * 4);
        for y in top..top + area.height {
            bgra.extend_from_slice(self.row(y, left, area.width));
        }
        Some(Self { width: area.width, height: area.height, bgra })
    }

    /// Puts `other` over this picture with its corner at `left`, `top`. What falls outside is left out.
    pub fn put(&mut self, other: &Self, left: i32, top: i32) {
        let place = Area { left, top, width: other.width, height: other.height };
        let Some(seen) = place.within(self.bounds()) else { return };
        let (from_x, from_y) = (seen.left.abs_diff(left), seen.top.abs_diff(top));
        for y in 0..seen.height {
            let at =
                ((seen.top.unsigned_abs() + y) as usize * self.width as usize + seen.left.unsigned_abs() as usize) * 4;
            self.bgra[at..at + seen.width as usize * 4].copy_from_slice(other.row(from_y + y, from_x, seen.width));
        }
    }

    /// The picture at another size; each new pixel is the average of the ones it stands for.
    #[must_use]
    pub fn scaled(&self, width: u32, height: u32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        let span = |i: u32, from: u32, to: u32| {
            let start = u64::from(i) * u64::from(from) / u64::from(to);
            let end = (u64::from(i + 1) * u64::from(from)).div_ceil(u64::from(to)).max(start + 1);
            (u32::try_from(start).unwrap_or(0), u32::try_from(end).unwrap_or(from).min(from))
        };
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let (top, bottom) = span(y, self.height, height);
            for x in 0..width {
                let (left, right) = span(x, self.width, width);
                bgra.extend(self.average(left, top, right, bottom));
            }
        }
        Self { width, height, bgra }
    }

    /// The whole picture at another size, also a larger one; its sides may change their ratio. Between pixels it is smooth.
    #[must_use]
    pub fn stretched(&self, width: u32, height: u32) -> Self {
        if (width, height) == (self.width, self.height) {
            return self.clone();
        }
        if width <= self.width && height <= self.height {
            return self.scaled(width, height);
        }
        let (width, height) = (width.max(1), height.max(1));
        // places in the source as whole numbers of 1/256 pixels
        let place = |at: u32, to: u32, from: u32| {
            let at = (u64::from(at) * 2 + 1) * u64::from(from) * 128 / u64::from(to);
            let at = at.saturating_sub(128);
            let first = u32::try_from(at / 256).unwrap_or(u32::MAX).min(from - 1);
            (first as usize, (first + 1).min(from - 1) as usize, u32::try_from(at % 256).unwrap_or_default())
        };
        let columns: Vec<_> = (0..width).map(|x| place(x, width, self.width)).collect();
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let (upper, lower, down) = place(y, height, self.height);
            let row = |y: usize| &self.bgra[y * self.width as usize * 4..(y + 1) * self.width as usize * 4];
            let (upper, lower) = (row(upper), row(lower));
            for (left, right, along) in &columns {
                for channel in 0..4 {
                    let at = |row: &[u8], x: usize| u32::from(row[x * 4 + channel]);
                    let above = at(upper, *left) * (256 - along) + at(upper, *right) * along;
                    let below = at(lower, *left) * (256 - along) + at(lower, *right) * along;
                    let mixed = (above * (256 - down) + below * down + 32_768) >> 16;
                    bgra.push(u8::try_from(mixed).unwrap_or(u8::MAX));
                }
            }
        }
        Self { width, height, bgra }
    }

    /// The size that fits into `width` × `height` with the same proportions, never larger than the picture.
    #[must_use]
    pub fn fitted(&self, width: u32, height: u32) -> Self {
        let (w, h) = fit_into((self.width, self.height), (width, height));
        self.scaled(w, h)
    }

    fn average(&self, left: u32, top: u32, right: u32, bottom: u32) -> [u8; 4] {
        let mut sum = [0_u64; 4];
        for y in top..bottom {
            for pixel in self.row(y, left, right.saturating_sub(left)).as_chunks::<4>().0 {
                for (total, value) in sum.iter_mut().zip(pixel) {
                    *total += u64::from(*value);
                }
            }
        }
        let count = (u64::from(right.saturating_sub(left)) * u64::from(bottom.saturating_sub(top))).max(1);
        sum.map(|total| u8::try_from(total / count).unwrap_or(u8::MAX))
    }

    /// Hides what is inside `area` behind blocks of `block` pixels, each one colour. The original cannot be read back.
    pub fn pixelate(&mut self, area: Area, block: u32) {
        let Some(area) = area.within(self.bounds()) else { return };
        let block = block.max(2);
        let (left, top) = (area.left.unsigned_abs(), area.top.unsigned_abs());
        let step = block as usize;
        for y in (top..top + area.height).step_by(step) {
            for x in (left..left + area.width).step_by(step) {
                let (right, bottom) = ((x + block).min(left + area.width), (y + block).min(top + area.height));
                let mut color = self.average(x, y, right, bottom);
                color[3] = 255;
                self.picture().fill(
                    x.cast_signed(),
                    y.cast_signed(),
                    (right - x).cast_signed(),
                    (bottom - y).cast_signed(),
                    color,
                );
            }
        }
    }
}

/// The largest size with the proportions of `size` that fits into `space`, never larger than `size`.
#[must_use]
pub fn fit_into(size: (u32, u32), space: (u32, u32)) -> (u32, u32) {
    let (width, height) = (u64::from(size.0.max(1)), u64::from(size.1.max(1)));
    let (most_w, most_h) = (u64::from(space.0.min(size.0).max(1)), u64::from(space.1.min(size.1).max(1)));
    let (w, h) = if most_w * height <= most_h * width {
        (most_w, most_w * height / width)
    } else {
        (most_h * width / height, most_h)
    };
    (u32::try_from(w).unwrap_or(1).max(1), u32::try_from(h).unwrap_or(1).max(1))
}

/// A picture that is only kept, and not looked at now. Most of a screen is of one colour, so little of it is left.
#[derive(Clone)]
pub struct Packed {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for Packed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Packed({} × {}, {} bytes)", self.width, self.height, self.bytes.len())
    }
}

impl From<&Bitmap> for Packed {
    fn from(picture: &Bitmap) -> Self {
        let bytes = lz4_flex::compress_prepend_size(&picture.bgra);
        Self { width: picture.width, height: picture.height, bytes }
    }
}

impl Packed {
    /// The picture as it was.
    #[must_use]
    pub fn open(&self) -> Bitmap {
        let pixels = lz4_flex::decompress_size_prepended(&self.bytes).unwrap_or_default();
        // it was packed here, so it always opens
        Bitmap::new(self.width, self.height, pixels)
            .unwrap_or_else(|| Bitmap::filled(self.width, self.height, [0, 0, 0, 255]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [0, 0, 255, 255];
    const BLUE: [u8; 4] = [255, 0, 0, 255];

    fn halves() -> Bitmap {
        let mut picture = Bitmap::filled(4, 2, RED);
        picture.put(&Bitmap::filled(2, 2, BLUE), 2, 0);
        picture
    }

    #[test]
    fn a_crop_keeps_the_right_pixels() {
        let part = halves().crop(Area { left: 2, top: 0, width: 9, height: 1 }).unwrap();
        assert_eq!((part.width(), part.height()), (2, 1));
        assert_eq!(part.bgra(), [BLUE, BLUE].concat());
        assert!(halves().crop(Area { left: 4, top: 0, width: 1, height: 1 }).is_none());
    }

    #[test]
    fn a_picture_put_over_the_edge_is_cut() {
        let mut picture = Bitmap::filled(2, 1, RED);
        picture.put(&Bitmap::filled(2, 2, BLUE), -1, -1);
        assert_eq!(picture.bgra(), [BLUE, RED].concat());
    }

    #[test]
    fn scaling_down_averages() {
        assert_eq!(halves().scaled(1, 1).bgra(), [127, 0, 127, 255]);
        assert_eq!(halves().scaled(2, 1).bgra(), [RED, BLUE].concat());
    }

    #[test]
    fn a_fitted_picture_keeps_its_proportions() {
        assert_eq!(fit_into((1920, 1080), (320, 320)), (320, 180));
        assert_eq!(fit_into((100, 50), (400, 400)), (100, 50));
    }

    #[test]
    fn pixelating_leaves_one_colour_a_block() {
        let mut picture = halves();
        picture.pixelate(Area { left: 0, top: 0, width: 4, height: 2 }, 4);
        assert_eq!(picture.bgra(), [127, 0, 127, 255].repeat(8));
    }

    #[test]
    fn a_picture_is_made_of_all_its_bytes_and_says_little_of_itself() {
        assert!(Bitmap::new(2, 2, vec![0; 15]).is_none());
        let picture = Bitmap::new(1, 1, vec![1, 2, 3, 4]).unwrap();
        assert_eq!(picture.rgba(), [3, 2, 1, 4]);
        assert_eq!(format!("{picture:?}"), "Bitmap(1 × 1)");
    }

    #[test]
    fn a_packed_screen_is_small_and_opens_as_it_was() {
        let mut screen = Bitmap::filled(640, 360, [240, 240, 240, 255]);
        screen.put(&halves(), 40, 40);
        let packed = Packed::from(&screen);
        assert!(packed.bytes.len() < screen.bgra().len() / 50, "{packed:?}");
        assert_eq!(packed.open().bgra(), screen.bgra());
    }
}
