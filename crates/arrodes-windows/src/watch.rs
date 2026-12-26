//! Tells what the person does, for the steps to reproduce a bug.

use std::sync::mpsc;

use arrodes_core::port::{PortResult, Watcher};
use arrodes_core::steps::Action;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, WindowFromPoint};

use crate::input::{Heard, Input};

/// Longer names are texts, not names of buttons.
const LONGEST_NAME: usize = 60;
/// Keys that do something even without Ctrl, Alt or Win.
const DOING: [&str; 5] = ["Enter", "Esc", "Tab", "Delete", "Backspace"];

/// Watches through the keyboard and mouse hooks.
pub struct HookWatcher;

impl Watcher for HookWatcher {
    fn watch(&self, tell: Box<dyn Fn(Action) + Send>) -> PortResult<Box<dyn Send>> {
        // the name of a button takes a question to another program, too long for a hook: a thread of its own asks
        let (heard, incoming) = mpsc::channel();
        std::thread::spawn(move || {
            let names = Names::new();
            for event in incoming {
                // pressing "Stop" or putting a step into words is not part of the way to the bug
                if is_own(&event) {
                    continue;
                }
                match event {
                    Heard::Down(at) => tell(Action::Click { at, target: names.as_ref().and_then(|n| n.at(at)) }),
                    // what a program sends belongs to the letters that were typed
                    Heard::Keys { press, command }
                        if !press.sent && (command || DOING.contains(&press.text.as_str())) =>
                    {
                        tell(Action::Shortcut(press.text));
                    }
                    Heard::Keys { .. } => tell(Action::Typing),
                    Heard::Up => {}
                }
            }
        });
        let input = Input::listen(move |event| {
            let _ = heard.send(event);
        })?;
        Ok(Box::new(input))
    }
}

/// Whether it happened in a window of this program.
fn is_own(event: &Heard) -> bool {
    let mut process = 0;
    // SAFETY: the calls only read which window is where and whose it is.
    unsafe {
        let window = match event {
            Heard::Down((x, y)) => WindowFromPoint(POINT { x: *x, y: *y }),
            Heard::Keys { .. } | Heard::Up => GetForegroundWindow(),
        };
        GetWindowThreadProcessId(window, Some(&raw mut process));
        process == GetCurrentProcessId()
    }
}

/// Asks other programs for the names of what they show.
struct Names(IUIAutomation);

impl Names {
    fn new() -> Option<Self> {
        // SAFETY: COM is started on this thread before it is used, and the object stays on it.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok().map(Self)
        }
    }

    fn at(&self, (x, y): (i32, i32)) -> Option<String> {
        // SAFETY: the calls only read; a program that does not answer makes them fail.
        let name = unsafe { self.0.ElementFromPoint(POINT { x, y }).ok()?.CurrentName().ok()? }.to_string();
        let name = name.trim();
        (!name.is_empty() && name.chars().count() <= LONGEST_NAME).then(|| name.to_owned())
    }
}
