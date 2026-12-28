//! The camera: which there are, what they can do, and how the face of the person stands in the video.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::area::Area;
use crate::bitmap::Bitmap;
use crate::port::PortResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// Stays the same when the camera is plugged in again, so what was set for it is found.
    pub id: String,
    pub name: String,
}

/// One of the sizes and rates a camera offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CameraMode {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

/// What of the picture can be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Control {
    Brightness,
    Contrast,
    Hue,
    Backlight,
    WhiteBalance,
    Exposure,
    Focus,
    Zoom,
    Saturation,
    Sharpness,
}

/// How far a camera lets something be set. One that it does not have is not told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlRange {
    pub control: Control,
    pub least: i32,
    pub most: i32,
    pub step: i32,
    pub usual: i32,
    pub now: i32,
    /// Whether the camera sets it by itself now; `None` when it cannot.
    pub automatic: Option<bool>,
}

/// The light of lamps, which makes stripes at the wrong setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flicker {
    #[default]
    Hz50,
    Hz60,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraState {
    Starting,
    /// `arriving`: the pictures a second that really come. In a dark room they are fewer.
    Running {
        mode: CameraMode,
        arriving: u32,
    },
    /// None is connected, or this one was unplugged. It is looked for until it is back.
    Missing,
    /// Another program has it.
    Busy,
    /// The system keeps it from the app.
    Forbidden,
    Failed,
}

/// The cameras of the machine.
pub trait Cameras: Send + Sync {
    fn all(&self) -> Vec<CameraInfo>;
    /// It may take a moment: never from the thread of the interface.
    fn modes(&self, id: &str) -> PortResult<Vec<CameraMode>>;
    /// Returns at once and starts on a thread of its own; [`Camera::state`] tells how it goes. `None` takes the first camera, or
    /// the mode nearest to 1280 x 720 with 30 pictures a second. A mode it does not have becomes the nearest one.
    fn open(&self, id: Option<&str>, mode: Option<CameraMode>) -> Arc<dyn Camera>;
}

/// An open camera. The bubble on the screen and the recording look at the same one. It is closed when nobody holds it any more.
pub trait Camera: Send + Sync {
    fn state(&self) -> CameraState;
    /// The newest picture and its number. The same number is the same picture.
    fn newest(&self) -> Option<(u64, Arc<Bitmap>)>;
    /// Empty until the camera runs.
    fn controls(&self) -> Vec<ControlRange>;
    /// `None` leaves it to the camera.
    fn set(&self, control: Control, value: Option<i32>) -> PortResult<()>;
    fn set_flicker(&self, flicker: Flicker) -> PortResult<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FaceShape {
    #[default]
    Round,
    Square,
    Wide,
}

impl FaceShape {
    /// How high it is for its width.
    #[must_use]
    pub fn height(self, width: u32) -> u32 {
        match self {
            Self::Round | Self::Square => width,
            Self::Wide => width * 9 / 16,
        }
    }
}

/// How the face is drawn, wherever it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct FaceLook {
    pub shape: FaceShape,
    /// Hundredths of half the shorter side; a round one takes no notice of it.
    pub corners: u32,
    pub mirrored: bool,
    pub upside_down: bool,
    pub border: bool,
    pub shadow: bool,
}

impl Default for FaceLook {
    fn default() -> Self {
        Self {
            shape: FaceShape::default(),
            corners: 30,
            mirrored: true,
            upside_down: false,
            border: true,
            shadow: false,
        }
    }
}

/// The face in a video.
#[derive(Clone)]
pub struct Face {
    pub camera: Arc<dyn Camera>,
    /// In pixels of the video. A part outside of it is cut off.
    pub place: Area,
    pub look: FaceLook,
}

/// The mode of a camera that is nearest to what is wanted: its size first, then its rate. One with fewer than 15 pictures a second
/// is only taken when there is no other.
#[must_use]
pub fn nearest(modes: &[CameraMode], wanted: Option<CameraMode>) -> Option<CameraMode> {
    let wanted = wanted.unwrap_or(CameraMode { width: 1280, height: 720, fps: 30 });
    let pixels = |mode: &CameraMode| u64::from(mode.width) * u64::from(mode.height);
    let far = |mode: &&CameraMode| {
        let slow = mode.fps < 15 && wanted.fps >= 15;
        // much faster than wanted costs light and the bus, and nobody sees it
        (slow, pixels(mode).abs_diff(pixels(&wanted)), mode.fps.abs_diff(wanted.fps))
    };
    modes.iter().min_by_key(far).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn mode(width: u32, height: u32, fps: u32) -> CameraMode {
        CameraMode { width, height, fps }
    }

    #[test]
    fn automatic_is_720p_with_30_pictures() {
        let all =
            [mode(1920, 1080, 60), mode(1920, 1080, 30), mode(1280, 720, 60), mode(1280, 720, 30), mode(640, 480, 30)];
        assert_eq!(nearest(&all, None), Some(mode(1280, 720, 30)));
        assert_eq!(nearest(&all[..2], None), Some(mode(1920, 1080, 30)));
        assert_eq!(nearest(&[], None), None);
    }

    #[test]
    fn a_mode_that_is_not_offered_becomes_the_nearest() {
        let all = [mode(1920, 1080, 30), mode(1280, 720, 30), mode(2592, 1944, 5)];
        assert_eq!(nearest(&all, Some(mode(1920, 1080, 60))), Some(mode(1920, 1080, 30)));
        assert_eq!(
            nearest(&all, Some(mode(2592, 1944, 30))),
            Some(mode(1920, 1080, 30)),
            "5 a second look like a fault"
        );
    }
}
