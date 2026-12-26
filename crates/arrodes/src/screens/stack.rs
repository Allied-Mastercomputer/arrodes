//! The cards in the corner of a monitor stand on top of each other and never over each other: each can be read and closed in
//! any order. The one that was there first keeps its place; when it goes, those above it come down.

use gpui_kit::{App, AppContext, Entity, Global};

struct Seat {
    key: usize,
    monitor: u64,
    /// In pixels of the desktop, with the gap to the next card. Zero until the card is measured.
    height: i32,
}

#[derive(Default)]
pub struct Stack {
    seats: Vec<Seat>,
    next: usize,
}

struct Shared(Entity<Stack>);

impl Global for Shared {}

impl Stack {
    /// The one stack of the app.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let stack = cx.new(|_| Self::default());
        cx.set_global(Shared(stack.clone()));
        stack
    }

    pub fn join(&mut self, monitor: u64) -> usize {
        self.next += 1;
        self.seats.push(Seat { key: self.next, monitor, height: 0 });
        self.next
    }

    /// How far above the corner the card stands. The second value says whether the others have to look again.
    pub fn stand(&mut self, key: usize, height: i32) -> (i32, bool) {
        let Some(at) = self.seats.iter().position(|seat| seat.key == key) else { return (0, false) };
        let changed = std::mem::replace(&mut self.seats[at].height, height) != height;
        let monitor = self.seats[at].monitor;
        let below = self.seats[..at].iter().filter(|seat| seat.monitor == monitor);
        (below.map(|seat| seat.height).sum(), changed)
    }

    /// Whether the card had a seat.
    pub fn leave(&mut self, key: usize) -> bool {
        let before = self.seats.len();
        self.seats.retain(|seat| seat.key != key);
        self.seats.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_never_cover_each_other_and_come_down_when_one_goes() {
        let mut stack = Stack::default();
        let [first, second, third, elsewhere] = [stack.join(1), stack.join(1), stack.join(1), stack.join(2)];
        assert_eq!(stack.stand(first, 100), (0, true));
        assert_eq!(stack.stand(second, 50), (100, true));
        assert_eq!(stack.stand(third, 70), (150, true));
        assert_eq!(stack.stand(elsewhere, 80), (0, true));
        assert_eq!(stack.stand(second, 50), (100, false));
        assert!(stack.leave(first) && !stack.leave(first));
        assert_eq!((stack.stand(second, 50).0, stack.stand(third, 70).0), (0, 50));
        assert_eq!(stack.stand(first, 100), (0, false));
    }
}
