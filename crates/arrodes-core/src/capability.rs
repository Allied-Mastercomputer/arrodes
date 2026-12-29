//! What a system backend can do. The interface asks before it offers a control.

/// Whether a feature can be used on this system now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Ready,
    /// The system can do it once the person grants a permission.
    NeedsPermission,
    Unavailable,
}

impl Support {
    #[must_use]
    pub fn is_ready(self) -> bool {
        self == Self::Ready
    }
}

/// The features that differ between systems.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub window_capture: Support,
    /// A region that lies over several monitors is recorded whole; else only its largest part.
    pub wide_regions: Support,
    /// The menus and dialogs of an app are in its video too.
    pub app_menus: Support,
    pub system_audio: Support,
    pub global_hotkeys: Support,
    /// Key presses and clicks made in other applications.
    pub input_overlay: Support,
    /// Where the pointer is while it is recorded: a ring around it in the video, and a zoom that follows.
    pub pointer_places: Support,
    /// Where the pointer is pressed in other applications: clicks in a video.
    pub click_places: Support,
    /// The pointer can be in a picture of the screen or be left out.
    pub pointer_pictures: Support,
    /// Windows of the app can be put anywhere and kept out of a recording: the bar, the face and drawing on the screen.
    pub own_windows: Support,
    /// A single tab of a browser.
    pub tab_capture: Support,
    /// Drawing on the screen while it is recorded.
    pub screen_drawing: Support,
}
