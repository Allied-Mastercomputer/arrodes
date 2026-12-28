//! The app's own windows when they go through `XWayland`. There a program may put a window where it wants and keep it over
//! the others, which Wayland itself does not allow. Windows that need the keyboard have to be ordinary ones: the desktop
//! hands no keys to those that pass it by.

use std::sync::Arc;
use std::time::Duration;

use arrodes_core::area::Area;
use arrodes_core::port::OwnWindows;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    ClientMessageEvent, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, EventMask, KeyButMask, StackMode, Window,
};
use x11rb::rust_connection::RustConnection;

/// How often a window that is dragged follows the pointer.
const FOLLOW: Duration = Duration::from_millis(8);

pub struct XWindows {
    line: Arc<RustConnection>,
    root: Window,
    state: u32,
    fullscreen: u32,
}

fn id(window: isize) -> Window {
    Window::try_from(window).unwrap_or_default()
}

/// What went wrong is only noted: a window in the wrong place is still a window.
fn noted(done: Result<(), ReplyError>) {
    if let Err(error) = done {
        arrodes_core::log::note(format_args!("a window was not placed: {error}"));
    }
}

impl XWindows {
    pub fn open() -> Option<Self> {
        let (line, screen) = x11rb::connect(None).ok()?;
        let root = line.setup().roots.get(screen)?.root;
        let atom = |name: &[u8]| Some(line.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let (state, fullscreen) = (atom(b"_NET_WM_STATE")?, atom(b"_NET_WM_STATE_FULLSCREEN")?);
        Some(Self { line: Arc::new(line), root, state, fullscreen })
    }

    fn configure(&self, window: Window, wanted: &ConfigureWindowAux) -> Result<(), ReplyError> {
        self.line.configure_window(window, wanted)?;
        Ok(self.line.flush()?)
    }

    fn cover(&self, window: Window, area: Area) -> Result<(), ReplyError> {
        let place = ConfigureWindowAux::new().x(area.left).y(area.top).width(area.width).height(area.height);
        if self.line.get_window_attributes(window)?.reply()?.override_redirect {
            return self.configure(window, &place.stack_mode(StackMode::ABOVE));
        }
        // the desktop manages this one: it is moved onto its monitor and fills the monitor it is on
        self.configure(window, &place)?;
        let message = ClientMessageEvent::new(32, window, self.state, [1, self.fullscreen, 0, 1, 0]);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.line.send_event(false, self.root, mask, message)?;
        Ok(self.line.flush()?)
    }

    fn pass_clicks(&self, window: Window, through: bool) -> Result<(), ReplyError> {
        if through {
            let order = ClipOrdering::UNSORTED;
            self.line.shape_rectangles(shape::SO::SET, shape::SK::INPUT, order, window, 0, 0, &[])?;
        } else {
            self.line.shape_mask(shape::SO::SET, shape::SK::INPUT, window, 0, 0, x11rb::NONE)?;
        }
        Ok(self.line.flush()?)
    }
}

/// Moves a window along with the pointer until the button goes up.
fn follow(line: &RustConnection, root: Window, window: Window) -> Result<(), ReplyError> {
    let start = line.query_pointer(root)?.reply()?;
    let place = line.get_geometry(window)?.reply()?;
    let (left, top) = (place.x - start.root_x, place.y - start.root_y);
    loop {
        let now = line.query_pointer(root)?.reply()?;
        if !now.mask.contains(KeyButMask::BUTTON1) {
            return Ok(());
        }
        let wanted = ConfigureWindowAux::new().x(i32::from(left + now.root_x)).y(i32::from(top + now.root_y));
        line.configure_window(window, &wanted)?;
        line.flush()?;
        std::thread::sleep(FOLLOW);
    }
}

impl OwnWindows for XWindows {
    fn hide_from_capture(&self, _: isize) {}

    fn let_clicks_through(&self, window: isize, through: bool) {
        noted(self.pass_clicks(id(window), through));
    }

    fn place(&self, window: isize, area: Area) {
        noted(self.cover(id(window), area));
    }

    fn resize(&self, window: isize, width: u32, height: u32) {
        noted(self.configure(id(window), &ConfigureWindowAux::new().width(width).height(height)));
    }

    fn show_quietly(&self, window: isize, area: Area) {
        self.place(window, area);
    }

    fn wants_motion(&self) -> bool {
        crate::window::wants_motion()
    }

    fn start_move(&self, window: isize) {
        let (line, root) = (self.line.clone(), self.root);
        std::thread::spawn(move || noted(follow(&line, root, id(window))));
    }

    fn stand_still(&self, _: isize) {}

    fn put_on_top(&self, window: isize) {
        noted(self.configure(id(window), &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)));
    }
}
