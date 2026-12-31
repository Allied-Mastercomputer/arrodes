//! Steps to reproduce a bug: one picture and one sentence for each thing the person did.

use std::fmt::Write;

use crate::area::Area;
use crate::bitmap::{Bitmap, Packed};
use crate::settings::Language;

/// Whether it is one of the keys from F1 on.
#[must_use]
pub fn is_numbered(key: &str) -> bool {
    key.strip_prefix('F').is_some_and(|number| number.parse::<u8>().is_ok())
}

/// Whether a key does something also without Ctrl, Alt or the key of the system, and writes nothing: such as F5.
#[must_use]
pub fn does_something(key: &str) -> bool {
    is_numbered(key) || matches!(key, "Enter" | "Esc" | "Tab" | "Delete" | "Backspace")
}

/// Something the person did in another application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Click {
        /// In desktop pixels.
        at: (i32, i32),
        /// The name of the button or field under the pointer, when the application tells it.
        target: Option<String>,
    },
    /// A key pressed together with Ctrl, Alt or Win, or a key such as Enter.
    Shortcut(String),
    /// Text was typed. What was typed is not kept: it may be a password.
    Typing,
}

impl Action {
    /// The sentence the step starts with; the person can change it.
    #[must_use]
    pub fn sentence(&self, language: Language) -> String {
        match (self, language) {
            (Self::Click { target: Some(name), .. }, Language::Vietnamese) => format!("Bấm “{name}”"),
            (Self::Click { target: Some(name), .. }, Language::English) => format!("Click “{name}”"),
            (Self::Click { target: None, .. }, Language::Vietnamese) => "Bấm vào chỗ được khoanh".into(),
            (Self::Click { target: None, .. }, Language::English) => "Click the marked place".into(),
            (Self::Shortcut(keys), Language::Vietnamese) => format!("Nhấn {keys}"),
            (Self::Shortcut(keys), Language::English) => format!("Press {keys}"),
            (Self::Typing, Language::Vietnamese) => "Nhập nội dung".into(),
            (Self::Typing, Language::English) => "Type the text".into(),
        }
    }
}

/// One step.
#[derive(Debug, Clone)]
pub struct Step {
    pub action: Action,
    pub sentence: String,
    pub picture: Packed,
}

/// The steps in order.
#[derive(Debug, Clone, Default)]
pub struct Steps {
    steps: Vec<Step>,
}

/// The mark around a clicked place: blue, green, red, alpha.
const RING_FILL: [u8; 4] = [40, 190, 245, 100];
const RING_LINE: [u8; 4] = [0, 163, 245, 230];

impl Steps {
    #[must_use]
    pub fn all(&self) -> &[Step] {
        &self.steps
    }

    /// Whether `action` only goes on with the last step, so no picture has to be taken for it.
    #[must_use]
    pub fn continues(&self, action: &Action) -> bool {
        *action == Action::Typing && self.steps.last().is_some_and(|s| s.action == Action::Typing)
    }

    /// Adds a step with the picture of the monitor at `area`, and marks a click in it.
    pub fn add(&mut self, action: Action, mut picture: Bitmap, area: Area, language: Language) {
        if self.continues(&action) {
            return;
        }
        if let Action::Click { at, .. } = action {
            picture.picture().ring((at.0 - area.left, at.1 - area.top), 28, RING_FILL, RING_LINE, 4);
        }
        self.steps.push(Step { sentence: action.sentence(language), action, picture: Packed::from(&picture) });
    }

    pub fn rename(&mut self, index: usize, sentence: String) {
        if let Some(step) = self.steps.get_mut(index) {
            step.sentence = sentence;
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.steps.len() {
            self.steps.remove(index);
        }
    }

    /// The file name of the picture of a step.
    #[must_use]
    pub fn picture_name(index: usize) -> String {
        format!("step-{:02}.png", index + 1)
    }

    /// The steps as a Markdown list, ready for a ticket. `machine` is added below when given.
    #[must_use]
    pub fn markdown(&self, language: Language, with_pictures: bool, machine: Option<&str>) -> String {
        let mut text = String::from(match language {
            Language::Vietnamese => "## Các bước\n\n",
            Language::English => "## Steps\n\n",
        });
        for (i, step) in self.steps.iter().enumerate() {
            let _ = writeln!(text, "{}. {}", i + 1, step.sentence.trim());
            if with_pictures {
                let _ = writeln!(text, "\n   ![{}]({})\n", i + 1, Self::picture_name(i));
            }
        }
        if let Some(machine) = machine {
            let _ = writeln!(text, "\n{machine}");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Area = Area { left: 1920, top: 0, width: 100, height: 100 };

    fn steps() -> Steps {
        let mut steps = Steps::default();
        let picture = || Bitmap::filled(100, 100, [0, 0, 0, 255]);
        let click = Action::Click { at: (1970, 50), target: Some("Đặt hàng".into()) };
        for action in [click, Action::Typing, Action::Typing, Action::Shortcut("Ctrl + S".into())] {
            steps.add(action, picture(), MONITOR, Language::Vietnamese);
        }
        steps
    }

    #[test]
    fn typing_on_is_one_step() {
        assert_eq!(steps().all().len(), 3);
    }

    #[test]
    fn a_click_is_marked_where_it_was_on_its_monitor() {
        let steps = steps();
        let picture = steps.all()[0].picture.open();
        let pixel = |left, top| picture.crop(Area { left, top, width: 1, height: 1 }).unwrap().into_bgra();
        assert_ne!(pixel(50, 50), [0, 0, 0, 255]);
        assert_eq!(pixel(2, 2), [0, 0, 0, 255]);
    }

    #[test]
    fn a_key_that_writes_nothing_is_a_step_of_its_own() {
        assert!(does_something("F5") && does_something("F12") && does_something("Enter"));
        assert!(!does_something("F") && !does_something("a") && !does_something("Fn"));
    }

    #[test]
    fn the_markdown_numbers_the_steps_that_are_left() {
        let mut steps = steps();
        steps.remove(1);
        steps.rename(1, " Lưu lại ".into());
        let text = steps.markdown(Language::Vietnamese, false, Some("Windows 11"));
        assert_eq!(text, "## Các bước\n\n1. Bấm “Đặt hàng”\n2. Lưu lại\n\nWindows 11\n");
    }
}
