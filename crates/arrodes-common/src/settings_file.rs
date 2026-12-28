//! The settings as a text file that a person can read.

use std::path::Path;

use arrodes_core::repository::SettingsRepository;
use arrodes_core::settings::{Settings, SettingsError};

pub struct SettingsFile;

impl SettingsRepository for SettingsFile {
    fn load(&self, place: &Path) -> Result<Settings, SettingsError> {
        match std::fs::read_to_string(place) {
            Ok(text) => {
                Settings::from_text(&text).map_err(|source| SettingsError::Read { path: place.to_owned(), source })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(source) => Err(SettingsError::File { path: place.to_owned(), source }),
        }
    }

    /// Writes a new file and puts it in place of the old one, so a crash never leaves half a file.
    fn save(&self, settings: &Settings, place: &Path) -> Result<(), SettingsError> {
        let text = settings.to_text()?;
        let new = place.with_extension("new");
        let written = place
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&new, text))
            .and_then(|()| std::fs::rename(&new, place));
        written.map_err(|source| SettingsError::File { path: place.to_owned(), source })
    }

    fn keep_broken(&self, place: &Path) {
        let _ = std::fs::copy(place, place.with_extension("broken.toml"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_they_were_and_missing_ones_are_the_usual() {
        let place = std::env::temp_dir().join(format!("arrodes-settings-{}/settings.toml", std::process::id()));
        assert_eq!(SettingsFile.load(&place).unwrap(), Settings::default());
        let changed = Settings { fps: 24, ..Settings::default() };
        SettingsFile.save(&changed, &place).unwrap();
        assert_eq!(SettingsFile.load(&place).unwrap(), changed);
        std::fs::write(&place, "fps = 15").unwrap();
        assert_eq!(SettingsFile.load(&place).unwrap().fps, 30, "15 is not offered any more");
        std::fs::write(&place, "fps = [").unwrap();
        assert!(SettingsFile.load(&place).is_err());
        std::fs::remove_dir_all(place.parent().unwrap()).unwrap();
    }
}
