//! The Windows backend: everything that calls the Windows API. Empty on other systems.
#![cfg(windows)]
#![allow(unsafe_code, reason = "the Windows API is unsafe to call; each block says why it is sound")]

pub mod clip;
pub mod input;
mod label;
pub mod monitor;
pub mod record;
mod sound;
pub mod still;

/// Why the backend could not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Windows: {0}")]
    Windows(#[from] windows::core::Error),
    #[error("clipboard: {0}")]
    Clipboard(#[from] arboard::Error),
    #[error("picture file: {0}")]
    Picture(#[from] image::ImageError),
    #[error("sound: {0}")]
    Sound(#[from] wasapi::WasapiError),
    #[error("video: {0}")]
    Encoder(#[from] windows_capture::encoder::VideoEncoderError),
    #[error("screen capture: {0}")]
    Capture(String),
    #[error("the area is empty or not on this monitor")]
    EmptyArea,
}
