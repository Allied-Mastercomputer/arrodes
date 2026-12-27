//! Adapters for ports of the core that need nothing of one system, so each system uses them as they are.

mod folders;
mod settings_file;
mod tab;

pub use folders::Folders;
pub use settings_file::SettingsFile;
pub use tab::TabRecorder;
