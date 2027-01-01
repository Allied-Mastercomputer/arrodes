//! The drawings of the logo. All its pictures are made from them: those here, the icon of the program and those of the tray.

/// For 40 pixels and more.
pub const LARGE: &str = include_str!("../assets/logo/logo.svg");
/// The same without what is finer than a pixel.
pub const SMALL: &str = include_str!("../assets/logo/logo-small.svg");
/// From here on the large one is used, in pixels of the screen.
pub const LARGE_FROM: f32 = 40.0;

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Every picture of the logo is made from five drawings: nobody puts another one beside them that would stay behind.
    #[test]
    fn the_logo_has_one_home() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (mut folders, mut found) = (vec![crates.to_owned()], Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
                let drawn =
                    |ending: &std::ffi::OsStr| ["svg", "png", "ico", "icns"].iter().any(|known| ending == *known);
                if entry.is_dir() {
                    folders.push(entry);
                } else if entry.extension().is_some_and(drawn) {
                    found.push(entry.strip_prefix(crates).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
        found.sort();
        let home = ["logo-small.svg", "logo.svg", "tray-keeping.svg", "tray-recording.svg", "tray.svg"];
        assert_eq!(found, home.map(|name| format!("arrodes-common/assets/logo/{name}")));
    }
}
