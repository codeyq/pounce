//! Who may begin a command buffer. Metal has 64 of a queue and lets whoever asks for another one wait until one has finished, for good if need be: 64 threads that record a
//! picture each, and need a second buffer for a part of it (a title) before theirs can be handed over, wait for each other, and everybody behind them does. So of those
//! that are recorded or run only so many are begun by threads that have none; what is left is for who has one already.
use crate::*;
use parking_lot::Condvar;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

/// Of the 64 of Metal.
pub(crate) const MOST: usize = 40;
#[derive(Default)]
pub(crate) struct Line {
    begun: Mutex<usize>,
    cv: Condvar,
    /// Nobody begins another one for now.
    shut: AtomicBool,
}
/// Until it is dropped.
pub(crate) struct Shut(Arc<Line>);
impl Drop for Shut {
    fn drop(&mut self) {
        let _g = self.0.begun.lock();
        self.0.shut.store(false, Release);
        self.0.cv.notify_all();
    }
}
/// A place in it, until the GPU has finished.
pub(crate) struct Turn(Arc<Line>);
impl Drop for Turn {
    fn drop(&mut self) {
        *self.0.begun.lock() -= 1;
        // (whoever has shut it waits among the others)
        if self.0.shut.load(Acquire) { self.0.cv.notify_all() } else { self.0.cv.notify_one() }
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
            if *g < MOST && !self.shut.load(Acquire) {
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
impl Line {
    /// Nobody begins one until what is returned is dropped, and those that are begun have ended; a GPU that does not end them is waited for so long.
    pub fn shut(self: &Arc<Line>, limit: Duration) -> Shut {
        self.shut.store(true, Release);
        let until = Instant::now() + limit;
        let mut g = self.begun.lock();
        while *g > 0 && !self.cv.wait_until(&mut g, until).timed_out() {}
        drop(g);
        Shut(self.clone())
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
#[cfg(test)]
mod tests {
    use super::*;
    /// Who shuts it waits for those that are begun, and nobody begins another one before it is open again.
    #[test]
    fn it_is_shut_when_all_have_ended() {
        let l = Arc::new(Line::default());
        let first = l.turn(None).unwrap();
        assert!(l.shut(Duration::from_millis(30)).0.begun.lock().eq(&1), "what does not end is not waited for without end");
        let (m, now) = (l.clone(), Instant::now());
        let shut = std::thread::spawn(move || {
            let s = m.shut(Duration::from_secs(20));
            (s, *m.begun.lock(), now.elapsed())
        });
        while !l.shut.load(Acquire) {
            std::thread::yield_now()
        }
        let m = l.clone();
        let next = std::thread::spawn(move || (m.turn(None), Instant::now()));
        std::thread::sleep(Duration::from_millis(50));
        drop(first);
        let (s, begun, t) = shut.join().unwrap();
        assert!(begun == 0 && t >= Duration::from_millis(50), "{begun} {t:?}");
        std::thread::sleep(Duration::from_millis(50));
        let open = Instant::now();
        drop(s);
        assert!(next.join().unwrap().1 >= open);
    }
}
