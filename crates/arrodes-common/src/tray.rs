//! The pictures the app has in the tray: one while it waits and one while it records, each for a dark and a light bar.

use arrodes_core::port::{PortError, PortResult};
use image::RgbaImage;

const WAITS_ON_DARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/waits-on-dark"));
const WAITS_ON_LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/waits-on-light"));
const RECORDS_ON_DARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/records-on-dark"));
const RECORDS_ON_LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/records-on-light"));
/// Their width and height.
const SIDE: u32 = 32;

/// The bar the picture stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Dark,
    Light,
}

/// # Errors
/// When the picture in the program cannot be read.
pub fn picture(recording: bool, bar: Bar) -> PortResult<RgbaImage> {
    let bytes = match (recording, bar) {
        (false, Bar::Dark) => WAITS_ON_DARK,
        (false, Bar::Light) => WAITS_ON_LIGHT,
        (true, Bar::Dark) => RECORDS_ON_DARK,
        (true, Bar::Light) => RECORDS_ON_LIGHT,
    };
    RgbaImage::from_raw(SIDE, SIDE, bytes.to_vec()).ok_or_else(|| PortError::failed("tray", "it has another size"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How bright the middle of the picture's lines is, where they are drawn at all.
    fn brightness(picture: &RgbaImage) -> u8 {
        picture.pixels().filter(|pixel| pixel.0[3] == 255).map(|pixel| pixel.0[0]).max().unwrap()
    }

    #[test]
    fn it_can_be_seen_on_both_bars_and_tells_when_it_records() {
        for recording in [false, true] {
            assert!(brightness(&picture(recording, Bar::Dark).unwrap()) > 200);
            assert!(brightness(&picture(recording, Bar::Light).unwrap()) < 60);
        }
        assert_ne!(picture(false, Bar::Dark).unwrap(), picture(true, Bar::Dark).unwrap());
    }
}
