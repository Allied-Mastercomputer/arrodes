//! The logo of the app: a mirror with an eye on each side.

use std::borrow::Cow;

use allied_gpui::Assets as SharedAssets;
use gpui_kit::{img, AssetSource, Img, Pixels, SharedString, Styled};

const LOGO: &str = "arrodes/logo.svg";

/// The plain drawing for small sizes; the rich one is only for icons of 48 pixels and more.
const DRAWING: &str = include_str!("../assets/logo/logo-s.svg");

/// In its own colours, for the small size of a title bar.
pub fn logo(side: Pixels) -> Img {
    img(SharedString::from(LOGO)).size(side).flex_none()
}

/// The name the desktop knows the app by. Under Wayland its windows carry it, and the portals ask for it.
pub const APP_ID: &str = "io.github.AlliedMastercomputer.Arrodes";

/// The logo, and everything the shared package brings.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO {
            return Ok(Some(Cow::Borrowed(DRAWING.as_bytes())));
        }
        SharedAssets.load(path)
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
        assert!(Assets.load(LOGO).unwrap().is_some());
        assert_eq!(Assets.list("").unwrap(), SharedAssets.list("").unwrap());
    }
}
