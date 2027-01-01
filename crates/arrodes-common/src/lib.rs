//! Adapters for ports of the core that need nothing of one system, so each system uses them as they are.

pub mod cutter;
pub mod easel;
mod folders;
pub mod fragments;
pub mod handed;
pub mod layers;
pub mod log;
pub mod logo;
pub mod mixer;
mod settings_file;
mod tab;
pub mod tray;

pub use folders::Folders;
pub use settings_file::SettingsFile;
pub use tab::TabRecorder;
