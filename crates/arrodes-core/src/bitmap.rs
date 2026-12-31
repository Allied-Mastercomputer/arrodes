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
        for pixel in rgba.as_chunks_mut::<4>().0 {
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
        // worked out once for all rows: a division for every pixel takes longer than all the rest
        let columns: Vec<_> = (0..width).map(|x| span(x, self.width, width)).collect();
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let (top, bottom) = span(y, self.height, height);
            let mut known = (0, Share::of(1));
            for &(left, right) in &columns {
                let count = right.saturating_sub(left) * bottom.saturating_sub(top);
                if known.0 != count {
                    known = (count, Share::of(count));
                }
                bgra.extend(self.average(left, top, right, bottom, known.1));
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

    /// The picture at exactly this size with its proportions kept: what does not fit is cut off at both sides.
    #[must_use]
    pub fn filling(&self, width: u32, height: u32) -> Self {
        let (wide, high) = (u64::from(self.width), u64::from(self.height));
        let (width, height) = (width.max(1), height.max(1));
        let (across, down) = (u64::from(width), u64::from(height));
        let part = |length: u64| u32::try_from(length).unwrap_or(u32::MAX).max(1);
        let (kept_wide, kept_high) = if wide * down > high * across {
            (part(high * across / down), self.height)
        } else {
            (self.width, part(wide * down / across))
        };
        let (left, top) = ((self.width - kept_wide) / 2, (self.height - kept_high) / 2);
        let area = Area { left: left.cast_signed(), top: top.cast_signed(), width: kept_wide, height: kept_high };
        self.crop(area).map_or_else(|| self.stretched(width, height), |part| part.stretched(width, height))
    }

    /// Swaps left and right, or top and bottom, or both.
    pub fn turn_over(&mut self, sides: bool, rows: bool) {
        let row = self.width as usize * 4;
        if row == 0 {
            return;
        }
        if sides {
            self.bgra.chunks_exact_mut(row).for_each(|row| row.as_chunks_mut::<4>().0.reverse());
        }
        if rows {
            crate::paint::flip_rows(&mut self.bgra, self.width);
        }
    }

    /// The size that fits into `width` × `height` with the same proportions, never larger than the picture.
    #[must_use]
    pub fn fitted(&self, width: u32, height: u32) -> Self {
        let (w, h) = fit_into((self.width, self.height), (width, height));
        self.scaled(w, h)
    }

    fn average(&self, left: u32, top: u32, right: u32, bottom: u32, share: Share) -> [u8; 4] {
        let mut sum = [0_u64; 4];
        for y in top..bottom {
            for pixel in self.row(y, left, right.saturating_sub(left)).as_chunks::<4>().0 {
                for (total, value) in sum.iter_mut().zip(pixel) {
                    *total += u64::from(*value);
                }
            }
        }
        sum.map(|total| u8::try_from(share.take(total)).unwrap_or(u8::MAX))
    }

    /// Fills a part with one colour.
    pub fn cover(&mut self, area: Area, colour: [u8; 4]) {
        let Some(area) = area.within(self.bounds()) else { return };
        self.put(&Self::filled(area.width, area.height, colour), area.left, area.top);
    }

    /// How large the blocks have to be so that no writing in `area` can be read behind them, and never smaller than `wanted`.
    /// Letters are guessed from blocks of up to 0.4 of their height; twice that is on the safe side.
    #[must_use]
    pub fn block_that_hides(&self, area: Area, wanted: u32) -> u32 {
        let height = self.tallest_writing(area);
        if height == 0 {
            wanted
        } else {
            wanted.max((height * 4).div_ceil(5) + wanted / 2)
        }
    }

    /// The height of the largest line of writing in a part: the most rows below each other that cross at least one stroke. A part
    /// that has no quiet row, such as a photo, is taken for one large line.
    fn tallest_writing(&self, area: Area) -> u32 {
        let Some(area) = area.within(self.bounds()) else { return 0 };
        let (left, top) = (area.left.unsigned_abs(), area.top.unsigned_abs());
        let (mut tallest, mut rows) = (0, 0);
        for y in top..top + area.height {
            rows = if crosses_a_stroke(self.row(y, left, area.width).as_chunks::<4>().0) { rows + 1 } else { 0 };
            tallest = tallest.max(rows);
        }
        tallest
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
                let mut color = self.average(x, y, right, bottom, Share::of((right - x) * (bottom - y)));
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

/// Whether the colour changes and changes again along a row, as at both sides of a stroke. Points are compared with the second one
/// before them, so that the soft edges of small letters count as well.
fn crosses_a_stroke(row: &[[u8; 4]]) -> bool {
    const CLEAR: i32 = 20;
    let (mut edges, mut before) = (0, 0);
    for (old, new) in row.iter().zip(row.iter().skip(2)) {
        let steps = (0..3).map(|channel| i32::from(new[channel]) - i32::from(old[channel]));
        let step = steps.max_by_key(|step| step.abs()).unwrap_or_default();
        let way = if step.abs() < CLEAR { 0 } else { step.signum() };
        if way != 0 && way != before {
            edges += 1;
        }
        before = way;
    }
    edges > 1
}

/// How many bytes one row takes in a picture of `bytes` bytes that a decoder made. It works in blocks of 16 points, so a row can be
/// longer than what is seen of it.
#[must_use]
pub fn row_length(bytes: usize, width: u32, height: u32) -> usize {
    let (width, height) = (width as usize, height as usize);
    [1, 16, 32, 64, 128]
        .into_iter()
        .map(|step| width.next_multiple_of(step) * 4)
        .find(|row| [height, height.next_multiple_of(16)].iter().any(|rows| row * rows == bytes))
        .unwrap_or(width * 4)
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

/// Divides many sums of so many colours by their count, with a product where that is exact.
#[derive(Debug, Clone, Copy)]
struct Share {
    count: u64,
    /// The count turned around, times 2 to the 32.
    part: Option<u64>,
}

impl Share {
    fn of(count: u32) -> Self {
        let count = u64::from(count.max(1));
        // what is rounded up grows with the sum, which is 255 times the count at most
        Self { count, part: (count < 4096).then(|| (1 << 32) / count + 1) }
    }

    fn take(self, total: u64) -> u64 {
        self.part.map_or_else(|| total / self.count, |part| (total * part) >> 32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_the_same_as_a_division() {
        for count in (1..5000).step_by(7).chain([2, 3, 4095, 4096]) {
            let share = Share::of(count);
            let count = u64::from(count);
            for total in [0, 1, count - 1, count, count + 1, count * 127, count * 128 - 1, count * 255 - 1, count * 255]
            {
                assert_eq!(share.take(total), total / count, "{total} by {count}");
            }
        }
    }

    #[test]
    fn a_picture_fills_a_place_from_its_middle_and_is_turned_over() {
        // black, then white, then black: only the middle fits into a square
        let mut wide = Bitmap::filled(30, 10, [0, 0, 0, 255]);
        wide.cover(Area { left: 10, top: 0, width: 10, height: 10 }, [255, 255, 255, 255]);
        for size in [4, 25] {
            assert_eq!(wide.filling(size, size), Bitmap::filled(size, size, [255, 255, 255, 255]));
        }
        let mut two = Bitmap::new(2, 2, [[1; 4], [2; 4], [3; 4], [4; 4]].concat()).unwrap();
        two.turn_over(true, false);
        assert_eq!(two.bgra().as_chunks::<4>().0, [[2; 4], [1; 4], [4; 4], [3; 4]]);
        two.turn_over(true, true);
        assert_eq!(two.bgra().as_chunks::<4>().0, [[3; 4], [4; 4], [1; 4], [2; 4]]);
    }

    #[test]
    fn a_decoder_may_make_longer_rows_than_are_seen() {
        assert_eq!(row_length(1210 * 808 * 4, 1210, 808), 1210 * 4);
        assert_eq!(row_length(1216 * 816 * 4, 1210, 808), 1216 * 4);
        assert_eq!(row_length(1216 * 808 * 4, 1210, 808), 1216 * 4);
        assert_eq!(row_length(1920 * 1088 * 4, 1920, 1080), 1920 * 4);
        assert_eq!(row_length(17, 1210, 808), 1210 * 4, "nothing is known, so nothing is guessed");
    }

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
    fn the_blocks_grow_with_the_writing_they_hide() {
        let whole = Area { left: 0, top: 0, width: 200, height: 100 };
        let written = |height: u32| {
            let mut picture = Bitmap::filled(200, 100, [255; 4]);
            for stroke in 0..8 {
                picture.cover(Area { left: 20 + stroke * 20, top: 20, width: 2, height }, [40, 40, 40, 255]);
            }
            picture.block_that_hides(whole, 12)
        };
        assert_eq!((written(10), written(40)), (14, 38));
        assert_eq!(Bitmap::filled(200, 100, [255; 4]).block_that_hides(whole, 12), 12, "nothing is written there");
        assert_eq!(halves().block_that_hides(whole, 12), 12, "the side of a panel is no letter");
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
