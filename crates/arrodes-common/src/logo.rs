//! The drawings of the logo. All its pictures are made from them: those here, the icon of the program and those of the tray.

/// For 40 pixels and more.
pub const LARGE: &str = include_str!("../assets/logo/logo.svg");
/// The same without what is finer than a pixel.
pub const SMALL: &str = include_str!("../assets/logo/logo-small.svg");
/// From here on the large one is used, in pixels of the screen.
pub const LARGE_FROM: f32 = 40.0;
