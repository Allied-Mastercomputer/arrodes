//! The desktop portals: a screenshot, and a screen cast with its `PipeWire` connection.
//!
//! The order of the screen cast calls and what they need follows the Linux capture helper of `OpenScreen` (MIT, see
//! THIRD-PARTY-NOTICES.md): sources are selected once, `Start` raises the dialog of the desktop and waits for a person, and
//! the restore token of the answer spares that dialog the next time.

use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::str::FromStr;

use arrodes_core::port::{PortError, PortResult};
use ashpd::desktop::screencast::{
    CursorMode, OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType, StartCastOptions,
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

/// A running screen cast. It ends when this is dropped.
pub struct Cast {
    session: Session<Screencast>,
    /// The connection to `PipeWire`, which may only see the stream of this cast.
    pub remote: OwnedFd,
    /// The number of the stream.
    pub node: u32,
    /// Where the monitor of the stream stands, when the compositor says.
    pub position: Option<(i32, i32)>,
}

impl Drop for Cast {
    fn drop(&mut self) {
        let _ = pollster::block_on(self.session.close());
    }
}

/// Where the token of the last choice is kept.
fn token_file() -> PathBuf {
    let (settings, ..) = crate::folders();
    settings.with_file_name("screencast-token")
}

/// Asks for a screen cast of a monitor. The first time the desktop shows its dialog and this waits for the person.
pub fn cast() -> PortResult<Cast> {
    let failed = |e: ashpd::Error| PortError::failed("screen capture", e);
    let kept = std::fs::read_to_string(token_file()).ok();
    let (session, remote, node, position, token) = pollster::block_on(async {
        let proxy = Screencast::new().await?;
        let session = proxy.create_session(CreateSessionOptions::default()).await?;
        let sources = SelectSourcesOptions::default()
            // the pointer is part of the picture, as on the other systems
            .set_cursor_mode(CursorMode::EMBEDDED)
            .set_sources(SourceType::MONITOR | SourceType::WINDOW)
            .set_multiple(false)
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(kept.as_deref());
        proxy.select_sources(&session, sources).await?.response()?;
        let streams = proxy.start(&session, None, StartCastOptions::default()).await?.response()?;
        let token = streams.restore_token().map(str::to_owned);
        let stream = streams.streams().first().ok_or(ashpd::Error::NoResponse)?;
        let (node, position) = (stream.pipe_wire_node_id(), stream.position());
        let remote = proxy.open_pipe_wire_remote(&session, OpenPipeWireRemoteOptions::default()).await?;
        Ok::<_, ashpd::Error>((session, remote, node, position, token))
    })
    .map_err(failed)?;
    if let Some(token) = token {
        let file = token_file();
        let kept = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, token));
        if let Err(error) = kept {
            arrodes_core::log::note(format_args!("the choice of the screen is not kept: {error}"));
        }
    }
    Ok(Cast { session, remote, node, position })
}
