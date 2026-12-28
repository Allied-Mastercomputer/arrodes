//! What is said of the keys in a recording: letters that follow each other become a word, and a key that is pressed again and
//! again is counted.

use std::time::{Duration, Instant};

/// A word goes on when the next letter comes within this time.
const TOGETHER: Duration = Duration::from_millis(1500);
/// A longer word begins anew, so it always fits into the picture.
const LONGEST: usize = 24;

/// One press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Press {
    /// The key with those held along, such as `Ctrl + S`, or the letter alone.
    pub text: String,
    /// It takes the last letter back.
    pub back: bool,
    /// A program sent it. Those for writing Vietnamese take letters back and send others in their place.
    pub sent: bool,
}

impl Press {
    /// Keys that were held together, or one that is no letter: what a person does, and not what they write.
    #[must_use]
    pub fn is_shortcut(&self) -> bool {
        let function = self.text.strip_prefix('F').is_some_and(|number| number.parse::<u8>().is_ok());
        self.text.contains(" + ") || function
    }
}

/// The keys as they are shown now.
#[derive(Debug, Clone, Default)]
pub struct Typed {
    shown: String,
    /// The key that is counted, and how often it was pressed; none while a word is written.
    counted: Option<(String, u32)>,
    /// Whether the last letter came from the keyboard. The program for writing keeps such a letter for itself when it answers.
    by_hand: bool,
    at: Option<Instant>,
}

impl Typed {
    #[must_use]
    pub fn shown(&self) -> &str {
        &self.shown
    }

    pub fn press(&mut self, press: &Press, now: Instant) {
        if self.at.is_none_or(|at| now.duration_since(at) > TOGETHER) {
            *self = Self::default();
        }
        self.at = Some(now);
        let mut letters = press.text.chars();
        let letter = letters.next().filter(|_| letters.next().is_none());
        let word = self.counted.is_none();
        if press.back && press.sent && word {
            if std::mem::take(&mut self.by_hand) {
                self.shown.pop();
            }
            self.shown.pop();
        } else if let Some(letter) = letter {
            if !word || self.shown.chars().count() >= LONGEST {
                self.shown.clear();
            }
            self.shown.push(letter);
            (self.counted, self.by_hand) = (None, !press.sent);
        } else {
            let times = self.counted.take().filter(|(key, _)| *key == press.text).map_or(1, |(_, times)| times + 1);
            self.shown = if times > 1 { format!("{} × {times}", press.text) } else { press.text.clone() };
            self.counted = Some((press.text.clone(), times));
        }
    }
}

/// Puts together the letters that programs send. Emoji and other rare ones come in two halves, one after the other.
#[derive(Debug, Clone, Copy, Default)]
pub struct Halves(Option<u16>);

impl Halves {
    /// The letter that is whole now; `None` after a first half, or a half that belongs to nothing.
    pub fn take(&mut self, half: u16) -> Option<char> {
        let first = self.0.take();
        if (0xD800..0xDC00).contains(&half) {
            self.0 = Some(half);
            return None;
        }
        let both = first.into_iter().chain([half]);
        char::decode_utf16(both).filter_map(Result::ok).last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_that_comes_in_halves_is_put_together() {
        let mut halves = Halves::default();
        let mut all = |text: &str| text.encode_utf16().filter_map(|half| halves.take(half)).collect::<String>();
        assert_eq!(all("ế😀a"), "ế😀a");
        // a first half without its second one costs only itself, and so does a second one alone
        let mut halves = Halves::default();
        assert_eq!([0xD83D, 0x61, 0xDE00, 0x62].map(|half| halves.take(half)), [None, Some('a'), None, Some('b')]);
    }

    fn key(text: &str) -> Press {
        Press { text: text.to_owned(), back: text == "Backspace", sent: false }
    }

    fn sent(text: &str) -> Press {
        Press { sent: true, ..key(text) }
    }

    /// What is shown after all of them, each a tenth of a second after the last.
    fn shown(presses: &[Press]) -> String {
        let (mut typed, start) = (Typed::default(), Instant::now());
        for (press, i) in presses.iter().zip(0..) {
            typed.press(press, start + Duration::from_millis(100) * i);
        }
        typed.shown().to_owned()
    }

    #[test]
    fn letters_become_a_word_and_commands_stand_alone() {
        assert_eq!(shown(&["h", "e", "l", "l", "o"].map(key)), "hello");
        assert_eq!(shown(&["a", "Ctrl + S"].map(key)), "Ctrl + S");
        assert_eq!(shown(&["Enter", "b"].map(key)), "b");
    }

    #[test]
    fn a_shortcut_is_told_from_what_is_written() {
        assert!(["Ctrl + S", "F5", "Win + Shift + S"].iter().all(|text| key(text).is_shortcut()));
        assert!(["a", "F", "Enter", "Backspace"].iter().all(|text| !key(text).is_shortcut()));
    }

    #[test]
    fn a_key_that_is_pressed_again_is_counted() {
        assert_eq!(shown(&["Backspace", "Backspace", "Backspace"].map(key)), "Backspace × 3");
        assert_eq!(shown(&["Enter", "Tab", "Enter"].map(key)), "Enter");
    }

    #[test]
    fn a_program_for_vietnamese_corrects_the_word() {
        // "aa" becomes "â": the second key is kept back, the first letter taken back
        assert_eq!(shown(&[key("c"), key("a"), key("a"), sent("Backspace"), sent("â"), key("n")]), "cân");
        // "tieengs" becomes "tiếng"
        let mut all: Vec<Press> = ["t", "i", "e", "e"].map(key).to_vec();
        all.extend([sent("Backspace"), sent("ê"), key("n"), key("g"), key("s")]);
        all.extend([sent("Backspace"), sent("Backspace"), sent("Backspace"), sent("ế"), sent("n"), sent("g")]);
        assert_eq!(shown(&all), "tiếng");
        // more is taken back than there is
        assert_eq!(shown(&[key("a"), sent("Backspace"), sent("Backspace"), sent("b")]), "b");
    }

    #[test]
    fn a_pause_and_a_long_word_begin_anew() {
        let (mut typed, start) = (Typed::default(), Instant::now());
        typed.press(&key("a"), start);
        typed.press(&key("b"), start + Duration::from_secs(2));
        assert_eq!(typed.shown(), "b");
        let long = shown(&vec![key("x"); LONGEST + 2]);
        assert_eq!(long, "xx");
    }
}
