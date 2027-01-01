//! The logo of the app: a mirror with an eye on each side.

use std::borrow::Cow;

use allied_gpui::Assets as SharedAssets;
use arrodes_common::logo::{LARGE, LARGE_FROM, SMALL};
use gpui_kit::{img, AssetSource, Img, Pixels, SharedString, Styled, Window};

const LARGE_LOGO: &str = "arrodes/logo.svg";
const SMALL_LOGO: &str = "arrodes/logo-small.svg";

/// In its own colours. Which drawing it is depends on how many pixels of the screen it gets.
pub fn logo(side: Pixels, window: &Window) -> Img {
    let name = if f32::from(side) * window.scale_factor() < LARGE_FROM { SMALL_LOGO } else { LARGE_LOGO };
    img(SharedString::from(name)).size(side).flex_none()
}

/// The name the desktop knows the app by. Under Wayland its windows carry it, and the portals ask for it.
pub const APP_ID: &str = "io.github.AlliedMastercomputer.Arrodes";

/// The logo, and everything the shared package brings.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match path {
            LARGE_LOGO => Ok(Some(Cow::Borrowed(LARGE.as_bytes()))),
            SMALL_LOGO => Ok(Some(Cow::Borrowed(SMALL.as_bytes()))),
            _ => SharedAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        SharedAssets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_stands_beside_the_shared_drawings() {
        assert!([LARGE_LOGO, SMALL_LOGO].iter().all(|name| Assets.load(name).unwrap().is_some()));
        assert_eq!(Assets.list("").unwrap(), SharedAssets.list("").unwrap());
    }

    #[test]
    fn the_icon_holds_every_size() {
        let icon = include_bytes!(concat!(env!("OUT_DIR"), "/arrodes.ico"));
        let told: Vec<u8> =
            icon[6..].as_chunks::<16>().0.iter().take(usize::from(icon[4])).map(|entry| entry[0]).collect();
        assert_eq!(told, [16, 20, 24, 32, 40, 48, 64, 128, 0]);
        // in the middle of each there is something to see
        let sizes = [16_usize, 20, 24, 32, 40, 48, 64, 128, 256];
        for (entry, side) in icon[6..].as_chunks::<16>().0.iter().zip(sizes) {
            let place = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize + 40;
            assert_eq!(icon[place + (side / 2 * side + side / 2) * 4 + 3], 255, "{side}");
        }
    }
}
