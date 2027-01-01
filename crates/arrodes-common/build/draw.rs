//! Draws the logo at the sizes its pictures need. Every picture of it is made from the four drawings in `assets/logo`.

use resvg::{tiny_skia, usvg};

/// What the icon of the program holds, in pixels. Below the line the small drawing is used, which has nothing finer than a pixel.
pub const ICON_SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
pub const LARGE_FROM: u32 = 40;

/// The drawing as plain pixels from the upper left corner, in red, green, blue and how much they cover.
pub fn draw(drawing: &str, side: u32) -> Result<Vec<u8>, String> {
    let tree = usvg::Tree::from_str(drawing, &usvg::Options::default()).map_err(|error| error.to_string())?;
    let mut picture = tiny_skia::Pixmap::new(side, side).ok_or("a picture without a size")?;
    let whole = tree.size();
    #[allow(clippy::cast_precision_loss, reason = "a few hundred pixels")]
    let (across, down) = (side as f32 / whole.width(), side as f32 / whole.height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(across, down), &mut picture.as_mut());
    let plain = picture.pixels().iter().map(tiny_skia::PremultipliedColorU8::demultiply);
    Ok(plain.flat_map(|pixel| [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]).collect())
}
