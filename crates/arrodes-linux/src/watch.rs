//! Tells what the person does, for the steps of a bug report.

use arrodes_core::port::{PortResult, Watcher};
use arrodes_core::steps::Action;

use crate::input::{Heard, Input};

/// Keys that do something even without Ctrl, Alt or the system key.
const DOING: [&str; 5] = ["Enter", "Esc", "Tab", "Delete", "Backspace"];

/// A place that is on no monitor: no mark is drawn for a click whose place nobody tells.
const NOWHERE: (i32, i32) = (-100_000, -100_000);

pub struct DeviceWatcher;

impl Watcher for DeviceWatcher {
    fn watch(&self, tell: Box<dyn Fn(Action) + Send>) -> PortResult<Box<dyn Send>> {
        let input = Input::listen(move |heard| match heard {
            Heard::Down => tell(Action::Click { at: NOWHERE, target: None }),
            Heard::Keys { press, command } if command || DOING.contains(&press.text.as_str()) => {
                tell(Action::Shortcut(press.text));
            }
            Heard::Keys { .. } => tell(Action::Typing),
            Heard::Up => {}
        })?;
        Ok(Box::new(input))
    }
}
