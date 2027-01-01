//! The pointer of the system as a picture that is laid into a video.

/// A pointer seen on black and on white: the two together tell what of it is clear, and where it turns what is below around, as the
/// line of a text field does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sprite {
    width: usize,
    /// The same pixels on black and on white, as blue, green and red.
    pixels: Vec<([u8; 3], [u8; 3])>,
}

impl Sprite {
    /// Both pictures hold blue, green, red and a byte that means nothing for each pixel, row by row. `None` when they do not belong
    /// together.
    #[must_use]
    pub fn new(width: u32, on_black: &[u8], on_white: &[u8]) -> Option<Self> {
        if width == 0 || on_black.len() != on_white.len() || !on_black.len().is_multiple_of(width as usize * 4) {
            return None;
        }
        let pixel = |[b, g, r, _]: &[u8; 4]| [*b, *g, *r];
        let both = on_black.as_chunks::<4>().0.iter().zip(on_white.as_chunks::<4>().0);
        Some(Self { width: width as usize, pixels: both.map(|(dark, light)| (pixel(dark), pixel(light))).collect() })
    }

    /// Lays it into a picture of the same kind of pixels, with its corner at `left`, `top`. What falls outside is left out.
    pub fn lay(&self, picture: &mut [u8], width: u32, (left, top): (i32, i32)) {
        let row = width as usize;
        let pixels = picture.as_chunks_mut::<4>().0;
        for (i, (dark, light)) in self.pixels.iter().enumerate() {
            if *dark == [0; 3] && *light == [255; 3] {
                continue;
            }
            let place = |from: i32, by: usize| {
                i32::try_from(by).ok()?.checked_add(from).and_then(|at| usize::try_from(at).ok())
            };
            let Some((x, y)) = place(left, i % self.width).zip(place(top, i / self.width)).filter(|(x, _)| *x < row)
            else {
                continue;
            };
            let Some(below) = pixels.get_mut(y * row + x) else { continue };
            for ((below, dark), light) in below.iter_mut().zip(dark).zip(light) {
                // on black only the pointer itself is seen, on white also what shines through; for a line that turns what is
                // below around the two stand the other way round, and the same sum turns it
                let (dark, light, under) = (i32::from(*dark), i32::from(*light), i32::from(*below));
                *below = u8::try_from((dark + (light - dark) * under / 255).clamp(0, 255)).unwrap_or(u8::MAX);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: [u8; 4] = [0, 0, 0, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    const GREY: [u8; 4] = [200, 200, 200, 255];

    #[test]
    fn a_pointer_covers_shines_through_and_turns_around() {
        // a white pixel, a clear one, one that turns the ground around, and a half clear shadow
        let on_black = [WHITE, BLACK, WHITE, BLACK].concat();
        let on_white = [WHITE, WHITE, BLACK, [127, 127, 127, 255]].concat();
        let sprite = Sprite::new(4, &on_black, &on_white).unwrap();
        let mut picture = [GREY; 4].concat();
        sprite.lay(&mut picture, 4, (0, 0));
        let seen: Vec<u8> = picture.as_chunks::<4>().0.iter().map(|pixel| pixel[0]).collect();
        assert_eq!(seen, [255, 200, 55, 99]);
    }

    #[test]
    fn what_reaches_over_an_edge_is_left_out() {
        let sprite = Sprite::new(2, &[WHITE; 4].concat(), &[WHITE; 4].concat()).unwrap();
        let mut picture = [BLACK; 6].concat();
        sprite.lay(&mut picture, 3, (2, 1));
        sprite.lay(&mut picture, 3, (-1, -1));
        let seen: Vec<u8> = picture.as_chunks::<4>().0.iter().map(|pixel| pixel[0]).collect();
        assert_eq!(seen, [255, 0, 0, 0, 0, 255]);
    }

    #[test]
    fn two_pictures_of_another_size_are_no_pointer() {
        assert_eq!(Sprite::new(2, &[0; 16], &[0; 8]), None);
        assert_eq!(Sprite::new(0, &[], &[]), None);
    }
}
