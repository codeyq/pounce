//! Who may begin a command buffer. Metal has 64 of a queue and lets whoever asks for another one wait until one has finished, for good if need be: 64 threads that record a
//! picture each, and need a second buffer for a part of it (a title) before theirs can be handed over, wait for each other, and everybody behind them does. So of those
//! that are recorded or run only so many are begun by threads that have none; what is left is for who has one already.
use crate::*;
use parking_lot::Condvar;
use std::cell::Cell;
use std::time::Duration;

/// Of the 64 of Metal.
pub(crate) const MOST: usize = 40;
#[derive(Default)]
pub(crate) struct Line {
    begun: Mutex<usize>,
    cv: Condvar,
}
/// A place in it, until the GPU has finished.
pub(crate) struct Turn(Arc<Line>);
impl Drop for Turn {
    fn drop(&mut self) {
        *self.0.begun.lock() -= 1;
        self.0.cv.notify_one();
    }
}
impl Line {
    /// Waits for a place. None: whoever waits does not want it any more.
    pub fn turn(self: &Arc<Line>, stop: Option<&dyn Fn() -> bool>) -> Option<Turn> {
        let mut g = self.begun.lock();
        loop {
            if stop.is_some_and(|s| s()) {
                // (whoever was woken in vain wakes the next)
                self.cv.notify_one();
                return None;
            }
            if *g < MOST {
                *g += 1;
                return Some(Turn(self.clone()));
            }
            match stop {
                Some(_) => drop(self.cv.wait_for(&mut g, Duration::from_millis(20))),
                None => self.cv.wait(&mut g),
            }
        }
    }
}
thread_local! {
    /// Command buffers that this thread records.
    static OPEN: Cell<u32> = const { Cell::new(0) };
}
/// This thread records one already, or is one of Metal's that has been told of one that finished (those that become free are told of on it): it must not wait for a
/// place.
pub(crate) fn inside() -> bool {
    OPEN.get() > 0
}
pub(crate) fn begin() {
    OPEN.set(OPEN.get() + 1)
}
pub(crate) fn end() {
    OPEN.set(OPEN.get().saturating_sub(1))
}
