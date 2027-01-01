//! The pictures the app has in the tray: while it waits, while the last moments are kept and while it records, each for a dark and a light bar.

use arrodes_core::port::{PortError, PortResult, TrayState};
use image::RgbaImage;

const WAITS_ON_DARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/waits-on-dark"));
const WAITS_ON_LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/waits-on-light"));
const KEEPS_ON_DARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/keeps-on-dark"));
const KEEPS_ON_LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/keeps-on-light"));
const RECORDS_ON_DARK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/records-on-dark"));
const RECORDS_ON_LIGHT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/records-on-light"));
/// Their width and height, as they follow each other in each of the files.
pub const SIDES: [u32; 4] = [16, 20, 24, 32];

/// The bar the picture stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    Dark,
    Light,
}

/// The picture that is `side` pixels large, or the next larger one.
///
/// # Errors
/// When the picture in the program cannot be read.
pub fn picture(state: TrayState, bar: Bar, side: u32) -> PortResult<RgbaImage> {
    let bytes = match (state, bar) {
        (TrayState::Waiting, Bar::Dark) => WAITS_ON_DARK,
        (TrayState::Waiting, Bar::Light) => WAITS_ON_LIGHT,
        (TrayState::Keeping, Bar::Dark) => KEEPS_ON_DARK,
        (TrayState::Keeping, Bar::Light) => KEEPS_ON_LIGHT,
        (TrayState::Recording, Bar::Dark) => RECORDS_ON_DARK,
        (TrayState::Recording, Bar::Light) => RECORDS_ON_LIGHT,
    };
    let bytes_of = |side: u32| side as usize * side as usize * 4;
    let which = SIDES.iter().position(|known| *known >= side).unwrap_or(SIDES.len() - 1);
    let (from, side) = (SIDES[..which].iter().map(|side| bytes_of(*side)).sum::<usize>(), SIDES[which]);
    let part = bytes.get(from..from + bytes_of(side)).map(<[u8]>::to_vec);
    part.and_then(|part| RgbaImage::from_raw(side, side, part))
        .ok_or_else(|| PortError::failed("tray", "it has another size"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: [TrayState; 3] = [TrayState::Waiting, TrayState::Keeping, TrayState::Recording];

    /// How bright the lines of the picture are, apart from what has a colour of its own.
    fn brightness(picture: &RgbaImage) -> u8 {
        let grey = |pixel: &&image::Rgba<u8>| pixel.0[3] == 255 && pixel.0[0].abs_diff(pixel.0[2]) < 30;
        picture.pixels().filter(grey).map(|pixel| pixel.0[0]).max().unwrap()
    }

    fn is_red(picture: &RgbaImage) -> bool {
        picture.pixels().any(|pixel| pixel.0[3] == 255 && pixel.0[0] > 200 && pixel.0[2] < 120)
    }

    #[test]
    fn it_can_be_seen_on_both_bars_and_is_red_while_it_records() {
        for state in STATES {
            for side in SIDES {
                let on = |bar| picture(state, bar, side).unwrap();
                assert_eq!(on(Bar::Dark).width(), side);
                assert_eq!(is_red(&on(Bar::Dark)), state == TrayState::Recording, "{state:?} {side}");
            }
            assert!(brightness(&picture(state, Bar::Dark, 32).unwrap()) > 200, "{state:?}");
            assert!(brightness(&picture(state, Bar::Light, 32).unwrap()) < 60, "{state:?}");
        }
        let on_dark = |state| picture(state, Bar::Dark, 32).unwrap();
        assert_ne!(on_dark(TrayState::Waiting), on_dark(TrayState::Keeping));
        assert_eq!(picture(TrayState::Waiting, Bar::Dark, 18).unwrap().width(), 20);
        assert_eq!(picture(TrayState::Waiting, Bar::Dark, 64).unwrap().width(), 32);
    }
}
