//! Keeps things that were begun one after the other in that order when they end in another one.

use std::sync::{Arc, Mutex, PoisonError};

/// Hands out numbers. Only what came last may still take effect: of two pictures copied in quick succession the second one has to
/// be on the clipboard, also when the first one takes longer.
#[derive(Debug, Clone, Default)]
pub struct Turns(Arc<Mutex<u64>>);

/// One number. It is taken when the thing is asked for, not when it is done.
#[derive(Debug)]
pub struct Turn {
    turns: Turns,
    number: u64,
}

impl Turns {
    #[must_use]
    pub fn take(&self) -> Turn {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *last += 1;
        Turn { turns: self.clone(), number: *last }
    }
}

impl Turn {
    /// Does it, unless something newer was asked for since. Nothing else is done meanwhile.
    ///
    /// # Errors
    /// Those of `act`; leaving it out is none.
    pub fn act<E>(&self, act: impl FnOnce() -> Result<(), E>) -> Result<(), E> {
        let last = self.turns.0.lock().unwrap_or_else(PoisonError::into_inner);
        if *last == self.number {
            act()
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_for_last_wins_however_long_the_others_take() {
        let (turns, mut clipboard) = (Turns::default(), Vec::new());
        let (first, second) = (turns.take(), turns.take());
        second
            .act(|| {
                let _: () = clipboard.push("second");
                Ok::<(), ()>(())
            })
            .unwrap();
        first
            .act(|| {
                let _: () = clipboard.push("first");
                Ok::<(), ()>(())
            })
            .unwrap();
        assert_eq!(clipboard, ["second"]);
    }
}
