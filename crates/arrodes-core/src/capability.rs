//! What a system backend can do. The interface asks before it offers a control.

/// Whether a feature can be used on this system now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Ready,
    /// The system can do it once the person grants a permission.
    NeedsPermission,
    Unavailable,
}

/// The features that differ between systems.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub window_capture: Support,
    pub system_audio: Support,
    pub global_hotkeys: Support,
    /// Key presses and clicks made in other applications.
    pub input_overlay: Support,
}
