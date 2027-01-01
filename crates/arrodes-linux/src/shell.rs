//! Global shortcuts through their portal, the tray icon, starting at login and the one running copy of the app.

use std::io::ErrorKind;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use arrodes_common::tray::{picture, Bar, SIDES};
use arrodes_core::port::{Call, PortError, PortResult, Shell, TrayLine, TrayMenus, TrayState, IN_TRAY};
use arrodes_core::settings::{Deed, Hotkeys};
use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
use ashpd::desktop::CreateSessionOptions;
use futures_channel::oneshot;
use futures_util::StreamExt;
use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, StandardItem};
use ksni::{Icon, MenuItem};

use crate::portal::APP_ID;

/// The name of a deed for the portal, and what its dialog says of it.
fn named(deed: Deed) -> (&'static str, &'static str) {
    match deed {
        Deed::Picture => ("picture", "Take a picture"),
        Deed::Video => ("video", "Record a video"),
        Deed::Replay => ("replay", "Save the last moments"),
        Deed::LastRegion => ("last-region", "Take the last region again"),
        Deed::HideKeys => ("hide-keys", "Show or hide the keys"),
        Deed::Pause => ("pause", "Pause the recording"),
        Deed::Draw => ("draw", "Draw on the screen"),
        Deed::Mark => ("mark", "Mark this moment"),
        Deed::Steps => ("steps", "Record what is done step by step, or end that"),
        Deed::Ring => ("ring", "Call the ring"),
        Deed::Open => ("open", "Open the main window"),
    }
}

/// A hotkey of the settings, such as `ctrl+shift+Digit1`, as the portals write it: `CTRL+SHIFT+1`. Keys carry the
/// names of `xkbcommon-keysyms.h`, as the specification of shortcuts of freedesktop.org asks.
fn trigger(keys: &str) -> String {
    let part = |part: &str| {
        let named = match part {
            "ctrl" | "control" => "CTRL",
            "alt" => "ALT",
            "shift" => "SHIFT",
            "super" => "LOGO",
            "PrintScreen" => "Print",
            "ScrollLock" => "Scroll_Lock",
            "AudioVolumeMute" => "XF86AudioMute",
            "AudioVolumeDown" => "XF86AudioLowerVolume",
            "AudioVolumeUp" => "XF86AudioRaiseVolume",
            "MediaPlayPause" => "XF86AudioPlay",
            "MediaStop" => "XF86AudioStop",
            "MediaTrackNext" => "XF86AudioNext",
            "MediaTrackPrevious" => "XF86AudioPrev",
            "Enter" => "Return",
            "Space" => "space",
            "Backspace" => "BackSpace",
            "ArrowUp" => "Up",
            "ArrowDown" => "Down",
            "ArrowLeft" => "Left",
            "ArrowRight" => "Right",
            "PageUp" => "Page_Up",
            "PageDown" => "Page_Down",
            "Minus" => "minus",
            "Equal" => "equal",
            "Comma" => "comma",
            "Period" => "period",
            "Slash" => "slash",
            "Backslash" => "backslash",
            "Semicolon" => "semicolon",
            "Quote" => "apostrophe",
            "Backquote" => "grave",
            "BracketLeft" => "bracketleft",
            "BracketRight" => "bracketright",
            key => {
                return match key.strip_prefix("Key") {
                    Some(letter) => letter.to_ascii_lowercase(),
                    None => key
                        .strip_prefix("Numpad")
                        .map_or_else(|| key.trim_start_matches("Digit").to_owned(), |digit| format!("KP_{digit}")),
                };
            }
        };
        named.to_owned()
    };
    keys.split('+').map(part).collect::<Vec<_>>().join("+")
}

/// Binds the shortcuts and hands on their presses until it is stopped. The desktop may show a dialog in which the person
/// accepts or changes them, and it keeps them under the name of the app.
async fn listen(
    shortcuts: Vec<NewShortcut>,
    calls: Sender<Call>,
    stop: oneshot::Receiver<()>,
) -> Result<(), ashpd::Error> {
    let portal = GlobalShortcuts::new().await?;
    let session = portal.create_session(CreateSessionOptions::default()).await?;
    let mut presses = std::pin::pin!(portal.receive_activated().await?);
    portal.bind_shortcuts(&session, &shortcuts, None, BindShortcutsOptions::default()).await?.response()?;
    let hand_on = async {
        while let Some(press) = presses.next().await {
            if let Some(deed) = Deed::ALL.into_iter().find(|deed| named(*deed).0 == press.shortcut_id()) {
                let _ = calls.send(Call::Deed(deed));
            }
        }
    };
    futures_util::future::select(Box::pin(hand_on), stop).await;
    session.close().await
}

struct Tray {
    menus: TrayMenus,
    state: TrayState,
    /// How long the recording runs, as the first line of its menu.
    title: String,
    calls: Sender<Call>,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.to_owned()
    }

    fn title(&self) -> String {
        "Arrodes".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        // the bar takes the one that fits
        SIDES.iter().filter_map(|side| icon(self.state, *side)).collect()
    }

    fn activate(&mut self, _: i32, _: i32) {
        let _ = self.calls.send(Call::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let lines = if self.state == TrayState::Recording { &self.menus.recording } else { &self.menus.waiting };
        let line = |line: &TrayLine| match line {
            TrayLine::Between => MenuItem::Separator,
            TrayLine::Title(text) => MenuItem::from(StandardItem {
                label: if self.title.is_empty() { text.clone() } else { self.title.clone() },
                enabled: false,
                ..Default::default()
            }),
            // the desktop gives the shortcuts out itself, and may have given others than were asked for
            TrayLine::Entry { text, call, .. } => {
                let call = *call;
                MenuItem::from(StandardItem {
                    label: text.clone(),
                    activate: Box::new(move |tray: &mut Self| {
                        let _ = tray.calls.send(call);
                    }),
                    ..Default::default()
                })
            }
            TrayLine::Flag { text, on, call } => {
                let call = *call;
                MenuItem::from(CheckmarkItem {
                    label: text.clone(),
                    checked: *on,
                    activate: Box::new(move |tray: &mut Self| {
                        let _ = tray.calls.send(call);
                    }),
                    ..Default::default()
                })
            }
        };
        lines.iter().map(line).collect()
    }
}

/// The picture in the bar, whose pixels are alpha, red, green, blue. The bar of the desktop this app is made for is dark in both
/// of its appearances.
fn icon(state: TrayState, side: u32) -> Option<Icon> {
    let picture = picture(state, Bar::Dark, side).ok()?;
    let (width, height) = (picture.width().cast_signed(), picture.height().cast_signed());
    let data = picture.pixels().flat_map(|pixel| {
        let [red, green, blue, alpha] = pixel.0;
        [alpha, red, green, blue]
    });
    Some(Icon { width, height, data: data.collect() })
}

/// Hotkeys and tray of a Linux desktop.
pub struct LinuxShell {
    sender: Sender<Call>,
    calls: Receiver<Call>,
    /// Ends the shortcuts that are bound now, when a new set takes their place or the app goes.
    bound: Option<oneshot::Sender<()>>,
    tray: Option<Handle<Tray>>,
    state: TrayState,
    first: FirstCopy,
}

impl LinuxShell {
    pub fn new(first: FirstCopy) -> PortResult<Self> {
        let (sender, calls) = mpsc::channel();
        Ok(Self { sender, calls, bound: None, tray: None, state: TrayState::default(), first })
    }
}

impl Shell for LinuxShell {
    /// The desktop answers later, after its dialog: what it refuses is written into the log, not returned.
    fn set_hotkeys(&mut self, keys: &Hotkeys) -> Vec<Deed> {
        let shortcuts = Deed::ALL
            .into_iter()
            // a deed without a hotkey is left out
            .filter(|deed| *deed != Deed::Ring && !keys.get(*deed).is_empty())
            .map(|deed| {
                let (id, what) = named(deed);
                let wanted = trigger(keys.get(deed));
                NewShortcut::new(id, what).preferred_trigger(wanted.as_str())
            })
            .collect::<Vec<_>>();
        let (stop, stopped) = oneshot::channel();
        // the sender of the old set goes here, which ends it
        self.bound = Some(stop);
        let calls = self.sender.clone();
        std::thread::spawn(move || {
            if let Err(error) = pollster::block_on(listen(shortcuts, calls, stopped)) {
                arrodes_core::log::note(format_args!("global shortcuts cannot be used: {error}"));
            }
        });
        Vec::new()
    }

    fn set_menus(&mut self, menus: TrayMenus) -> PortResult<()> {
        if let Some(tray) = &self.tray {
            tray.update(|tray| tray.menus = menus);
            return Ok(());
        }
        let tray = Tray { menus, state: self.state, title: String::new(), calls: self.sender.clone() };
        // GNOME shows it only with the extension for app indicators, which Ubuntu has on
        self.tray = Some(tray.spawn().map_err(|e| PortError::failed("tray", e))?);
        Ok(())
    }

    fn set_open_at_login(&mut self, open: bool) -> PortResult<()> {
        let failed = |e: std::io::Error| PortError::failed("start at login", e);
        let (settings, ..) = crate::folders();
        let config = settings.ancestors().nth(2).map_or_default(PathBuf::from);
        let file = config.join("autostart").join(format!("{APP_ID}.desktop"));
        if !open {
            return match std::fs::remove_file(file) {
                Err(error) if error.kind() != ErrorKind::NotFound => Err(failed(error)),
                _ => Ok(()),
            };
        }
        let program = std::env::current_exe().map_err(failed)?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Arrodes\nExec=\"{}\" {IN_TRAY}\nX-GNOME-Autostart-enabled=true\n",
            program.display()
        );
        file.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(failed)?;
        std::fs::write(file, entry).map_err(failed)
    }

    /// No program can take a single key from all others under Wayland: Escape reaches the windows of the app only.
    fn hear_escape(&mut self, _: bool) {}

    fn set_state(&mut self, state: TrayState) {
        if std::mem::replace(&mut self.state, state) == state {
            return;
        }
        if let Some(tray) = &self.tray {
            tray.update(|tray| tray.state = state);
        }
    }

    fn tell_recorded(&mut self, title: &str) {
        if let Some(tray) = &self.tray {
            tray.update(|tray| title.clone_into(&mut tray.title));
        }
    }

    fn next_call(&mut self) -> Option<Call> {
        self.calls.try_recv().ok().or_else(|| self.first.was_called().then_some(Call::Open))
    }
}

/// Held by the one running copy of the app. A second copy calls the first one and ends.
pub struct FirstCopy(UnixListener);

impl FirstCopy {
    /// `None` when the app runs already; that copy has been called to the front.
    #[must_use]
    pub fn claim() -> Option<Self> {
        let folder = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let path = folder.join("arrodes.sock");
        if UnixStream::connect(&path).is_ok() {
            return None;
        }
        // what an earlier run has left
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(path).ok()?;
        listener.set_nonblocking(true).ok()?;
        Some(Self(listener))
    }

    fn was_called(&self) -> bool {
        self.0.accept().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::trigger;

    #[test]
    fn a_hotkey_is_written_as_the_specification_of_shortcuts_asks() {
        assert_eq!(trigger("ctrl+shift+Digit1"), "CTRL+SHIFT+1");
        assert_eq!(trigger("super+KeyA"), "LOGO+a");
        assert_eq!(trigger("alt+PrintScreen"), "ALT+Print");
        assert_eq!(trigger("Numpad7"), "KP_7");
    }
}
