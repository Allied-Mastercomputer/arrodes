//! The browsers of this computer that can share a tab: those built on Chromium. Firefox shares only windows.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use arrodes_core::port::{Browser, Browsers, PortError, PortResult, Program, Screen};
use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, CREATE_NO_WINDOW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::screen::Desktop;

/// The file of each, a part of its folder where the file alone says too little, and its name.
const KNOWN: &[(&str, &str, &str)] = &[
    ("chrome.exe", "", "Chrome"),
    ("msedge.exe", "", "Edge"),
    ("browser.exe", "coccoc", "Cốc Cốc"),
    ("brave.exe", "", "Brave"),
    ("vivaldi.exe", "", "Vivaldi"),
    ("opera.exe", "", "Opera"),
];

/// Where they are installed, below the folders for programs.
const PLACES: &[&str] = &[
    r"Google\Chrome\Application\chrome.exe",
    r"Microsoft\Edge\Application\msedge.exe",
    r"CocCoc\Browser\Application\browser.exe",
    r"BraveSoftware\Brave-Browser\Application\brave.exe",
    r"Vivaldi\Application\vivaldi.exe",
];

fn name_of(program: &Path) -> Option<&'static str> {
    let file = program.file_name()?.to_string_lossy().to_lowercase();
    let folder = program.parent()?.to_string_lossy().to_lowercase();
    KNOWN.iter().find(|(known, part, _)| *known == file && folder.contains(part)).map(|(_, _, name)| *name)
}

/// The file a process runs.
fn program_of(process: u32) -> Option<PathBuf> {
    let (mut path, mut length) = ([0_u16; 1024], 1024);
    // SAFETY: the handle is closed here; the path goes into a buffer passed with its length.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let read = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut length);
        let _ = CloseHandle(handle);
        read.ok()?;
    }
    Some(PathBuf::from(String::from_utf16_lossy(path.get(..length as usize)?)))
}

/// The browsers of the person who is signed in.
pub struct InstalledBrowsers;

impl Browsers for InstalledBrowsers {
    fn all(&self) -> Vec<Browser> {
        find(&Desktop.programs())
    }

    /// One that runs already takes it into the window used last.
    fn open(&self, browser: &Browser, address: &str) -> PortResult<()> {
        let started = Command::new(&browser.program).arg(address).creation_flags(CREATE_NO_WINDOW.0).spawn();
        started.map(drop).map_err(|e| PortError::failed("browser", e))
    }
}

fn find(open: &[Program]) -> Vec<Browser> {
    let mut found: Vec<Browser> = Vec::new();
    for window in open {
        let Some(program) = program_of(window.process) else { continue };
        let Some(name) = name_of(&program) else { continue };
        match found.iter_mut().find(|browser| browser.program == program) {
            Some(browser) => browser.windows.push(window.title.clone()),
            None => found.push(Browser { name, program, windows: vec![window.title.clone()] }),
        }
    }
    let folders = ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"];
    for folder in folders.iter().filter_map(std::env::var_os) {
        for place in PLACES {
            let program = Path::new(&folder).join(place);
            let new = !found.iter().any(|browser| browser.program == program);
            if let Some(name) = name_of(&program).filter(|_| new && program.is_file()) {
                found.push(Browser { name, program, windows: Vec::new() });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_is_known_by_its_file() {
        assert_eq!(name_of(Path::new(r"C:\Program Files\Google\Chrome\Application\chrome.exe")), Some("Chrome"));
        assert_eq!(name_of(Path::new(r"C:\Program Files\CocCoc\Browser\Application\browser.exe")), Some("Cốc Cốc"));
        assert_eq!(name_of(Path::new(r"C:\Other\browser.exe")), None, "many programs have such a file");
        assert_eq!(name_of(Path::new(r"C:\Program Files\Mozilla Firefox\firefox.exe")), None);
    }
}
