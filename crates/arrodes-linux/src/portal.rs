//! The desktop portals: a screenshot, and a screen cast with its `PipeWire` connection.
//!
//! The order of the screen cast calls and what they need follows the Linux capture helper of `OpenScreen` (MIT, see
//! THIRD-PARTY-NOTICES.md): sources are selected once, `Start` raises the dialog of the desktop and waits for a person, and
//! the restore token of the answer spares that dialog the next time.
//!
//! The pointer is asked for apart from the picture only on desktops that are known to send it. One that lists it and never
//! sends it would leave a video without any pointer.

use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::OnceLock;

use arrodes_core::port::{PortError, PortResult};
use ashpd::desktop::screencast::{
    CursorMode, OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType, StartCastOptions, Stream,
};
use ashpd::desktop::screenshot::Screenshot;
use ashpd::desktop::CreateSessionOptions;
use ashpd::desktop::{PersistMode, Session};

/// The name the desktop knows the app by; a desktop file of this name has to be installed.
pub const APP_ID: &str = "io.github.AlliedMastercomputer.Arrodes";

/// Tells the portals who asks. Without it they refuse global shortcuts to an app that is not sandboxed. It has to be the
/// first call to a portal; an older portal does not know it, which does no harm.
pub fn register() {
    let done = ashpd::AppID::from_str(APP_ID).map(|id| pollster::block_on(ashpd::register_host_app(id)));
    if let Ok(Err(error)) = done {
        arrodes_core::log::note(format_args!("the portals do not take the name of the app: {error}"));
    }
}

/// The whole desktop as a file the portal has written.
pub fn screenshot() -> PortResult<PathBuf> {
    let failed = |e: ashpd::Error| PortError::failed("screenshot", e);
    let shot = pollster::block_on(async { Screenshot::request().interactive(false).send().await?.response() })
        .map_err(failed)?;
    gstreamer::glib::filename_from_uri(shot.uri().as_str())
        .map(|(path, _)| path)
        .map_err(|e| PortError::failed("screenshot", e))
}

/// Whether the desktop is one whose screen casts are known to carry the pointer and to take several monitors at once.
fn is_known() -> bool {
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    desktops.split(':').any(|desktop| ["GNOME", "KDE"].contains(&desktop))
}

/// Whether a region over several monitors can be recorded whole.
pub fn takes_several() -> bool {
    is_known()
}

/// Whether a screen cast tells where the pointer is.
pub fn tells_pointer() -> bool {
    static TOLD: OnceLock<bool> = OnceLock::new();
    *TOLD.get_or_init(|| {
        is_known()
            && pollster::block_on(async { Screencast::new().await?.available_cursor_modes().await })
                .is_ok_and(|modes| modes.contains(CursorMode::METADATA))
    })
}

/// One monitor or window of a screen cast.
#[derive(Debug, Clone, Copy)]
pub struct Shared {
    /// The number of its stream.
    pub node: u32,
    /// Where the monitor stands in the layout of the compositor, when it says.
    pub position: Option<(i32, i32)>,
}

/// A running screen cast. It ends when this is dropped.
pub struct Cast {
    session: Session<Screencast>,
    /// The connection to `PipeWire`, which may only see the streams of this cast.
    pub remote: OwnedFd,
    /// What the person has chosen: at least one.
    pub shared: Vec<Shared>,
}

impl Drop for Cast {
    fn drop(&mut self) {
        let _ = pollster::block_on(self.session.close());
    }
}

/// Where the token of the last choice is kept: a choice of several monitors is no answer to the question for one.
fn token_file(several: bool) -> PathBuf {
    let (settings, ..) = crate::folders();
    settings.with_file_name(if several { "screencast-token-several" } else { "screencast-token" })
}

/// Asks for a screen cast of a monitor or a window, or of `several` monitors at once. The first time the desktop shows its
/// dialog and this waits for the person. `arrow`: the pointer is in the picture where its place is not told apart.
pub fn cast(several: bool, arrow: bool) -> PortResult<Cast> {
    let failed = |e: ashpd::Error| PortError::failed("screen capture", e);
    let token_file = token_file(several);
    let kept = std::fs::read_to_string(&token_file).ok();
    let pointer = match (tells_pointer(), arrow) {
        (true, _) => CursorMode::METADATA,
        (false, true) => CursorMode::EMBEDDED,
        (false, false) => CursorMode::HIDDEN,
    };
    let kinds = if several { SourceType::MONITOR } else { SourceType::MONITOR | SourceType::WINDOW };
    let (session, remote, shared, token) = pollster::block_on(async {
        let proxy = Screencast::new().await?;
        let session = proxy.create_session(CreateSessionOptions::default()).await?;
        let sources = SelectSourcesOptions::default()
            .set_cursor_mode(pointer)
            .set_sources(kinds)
            .set_multiple(several)
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(kept.as_deref());
        proxy.select_sources(&session, sources).await?.response()?;
        let streams = proxy.start(&session, None, StartCastOptions::default()).await?.response()?;
        let token = streams.restore_token().map(str::to_owned);
        let shared = |stream: &Stream| Shared { node: stream.pipe_wire_node_id(), position: stream.position() };
        let shared: Vec<Shared> = streams.streams().iter().map(shared).collect();
        if shared.is_empty() {
            return Err(ashpd::Error::NoResponse);
        }
        let remote = proxy.open_pipe_wire_remote(&session, OpenPipeWireRemoteOptions::default()).await?;
        Ok::<_, ashpd::Error>((session, remote, shared, token))
    })
    .map_err(failed)?;
    if let Some(token) = token {
        let folder = token_file.parent().map_or(Ok(()), std::fs::create_dir_all);
        let kept = folder.and_then(|()| std::fs::write(&token_file, token));
        if let Err(error) = kept {
            arrodes_core::log::note(format_args!("the choice of the screen is not kept: {error}"));
        }
    }
    Ok(Cast { session, remote, shared })
}
