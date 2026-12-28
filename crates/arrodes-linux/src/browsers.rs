//! The browsers that are installed. Wayland tells no program the windows of another, so none is known to be open.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use arrodes_core::port::{Browser, Browsers, PortError, PortResult};

/// The name shown for each, and the programs it may be installed as.
const KNOWN: [(&str, &[&str]); 5] = [
    ("Chrome", &["google-chrome", "google-chrome-stable"]),
    ("Chromium", &["chromium", "chromium-browser"]),
    ("Edge", &["microsoft-edge", "microsoft-edge-stable"]),
    ("Brave", &["brave-browser", "brave"]),
    ("Firefox", &["firefox"]),
];

pub struct InstalledBrowsers;

impl Browsers for InstalledBrowsers {
    fn all(&self) -> Vec<Browser> {
        let folders: Vec<PathBuf> =
            std::env::var_os("PATH").map_or_else(Vec::new, |path| std::env::split_paths(&path).collect());
        KNOWN
            .into_iter()
            .filter_map(|(name, programs)| {
                let program = programs
                    .iter()
                    .flat_map(|program| folders.iter().map(move |folder| folder.join(program)))
                    .find(|path| path.is_file())?;
                Some(Browser { name, program, windows: Vec::new() })
            })
            .collect()
    }

    fn open(&self, browser: &Browser, address: &str) -> PortResult<()> {
        let mut child = Command::new(&browser.program)
            .arg(address)
            .envs(crate::compositor_name().map(|name| ("WAYLAND_DISPLAY", name)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| PortError::failed("browser", e))?;
        // waited for on the side, so that it does not stay behind as a dead process
        std::thread::spawn(move || child.wait());
        Ok(())
    }
}
