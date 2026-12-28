//! The mark of the app: a mirror with an eye on each side.

use std::borrow::Cow;

use allied_gpui::Assets as SharedAssets;
use gpui_kit::{svg, AssetSource, Hsla, Pixels, SharedString, Styled, Svg};

const MARK: &str = "arrodes/mark.svg";

const DRAWING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="12" rx="6.5" ry="9"/><ellipse cx="12" cy="12" rx="4" ry="6.2"/><path d="M5.5 12c-1.6-1.3-3-1.3-4 0 1 1.3 2.4 1.3 4 0zM18.5 12c1.6-1.3 3-1.3 4 0-1 1.3-2.4 1.3-4 0z" fill="black"/></svg>"#;

pub fn mark(side: Pixels, color: Hsla) -> Svg {
    svg().path(MARK).size(side).flex_none().text_color(color)
}

/// The name the desktop knows the app by. Under Wayland its windows carry it, and the portals ask for it.
pub const APP_ID: &str = "io.github.AlliedMastercomputer.Arrodes";

/// The mark, and everything the shared package brings.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == MARK {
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
    fn the_mark_stands_beside_the_shared_drawings() {
        assert!(Assets.load(MARK).unwrap().is_some());
        assert_eq!(Assets.list("").unwrap(), SharedAssets.list("").unwrap());
    }
}
