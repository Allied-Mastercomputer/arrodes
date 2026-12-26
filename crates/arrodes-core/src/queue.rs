//! A row in which only a few things wait: whoever makes them faster than they are taken has to leave some out.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Debug)]
struct Row<T> {
    waiting: VecDeque<T>,
    closed: bool,
}

/// Between a thread that makes things and one that asks for them. The memory it needs has a limit that holds in any case.
#[derive(Debug)]
pub struct Queue<T> {
    row: Mutex<Row<T>>,
    changed: Condvar,
    room: usize,
}

impl<T> Queue<T> {
    #[must_use]
    pub fn new(room: usize) -> Self {
        Self { row: Mutex::new(Row { waiting: VecDeque::new(), closed: false }), changed: Condvar::new(), room }
    }

    fn row(&self) -> MutexGuard<'_, Row<T>> {
        self.row.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether one more would be taken.
    #[must_use]
    pub fn has_room(&self) -> bool {
        let row = self.row();
        !row.closed && row.waiting.len() < self.room
    }

    /// Never waits. Without room the thing is dropped, and the answer is false.
    pub fn offer(&self, thing: T) -> bool {
        let mut row = self.row();
        let fits = !row.closed && row.waiting.len() < self.room;
        if fits {
            row.waiting.push_back(thing);
            self.changed.notify_one();
        }
        fits
    }

    /// Waits for the next one. `None` when the row is closed and empty.
    pub fn take(&self) -> Option<T> {
        let mut row = self.row();
        loop {
            if let Some(next) = row.waiting.pop_front() {
                return Some(next);
            }
            if row.closed {
                return None;
            }
            row = self.changed.wait(row).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Nothing is added any more; what waits can still be taken.
    pub fn close(&self) {
        self.row().closed = true;
        self.changed.notify_all();
    }

    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.row().closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn it_never_holds_more_than_it_has_room_for() {
        let queue = Queue::new(3);
        let taken = (0..1000).filter(|i| queue.offer(*i)).count();
        assert_eq!(taken, 3);
        assert!(!queue.has_room());
        assert_eq!(queue.take(), Some(0));
        assert!(queue.has_room() && queue.offer(7));
    }

    #[test]
    fn what_waits_is_still_taken_after_the_end() {
        let queue = Queue::new(3);
        queue.offer(1);
        queue.close();
        assert!(queue.is_closed() && !queue.offer(2) && !queue.has_room());
        assert_eq!((queue.take(), queue.take()), (Some(1), None));
    }

    #[test]
    fn whoever_waits_is_woken_by_a_thing_and_by_the_end() {
        let queue = Arc::new(Queue::new(1));
        let asking = queue.clone();
        let asks = std::thread::spawn(move || (asking.take(), asking.take()));
        while !queue.offer(5) {}
        queue.close();
        assert_eq!(asks.join().unwrap(), (Some(5), None));
    }
}
