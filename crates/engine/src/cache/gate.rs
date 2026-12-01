//! Who draws and writes kept pictures. When the process ends nobody begins any more, and those who are at it finish the picture they write: no
//! file is left half written, and no picture is being drawn when the GPU goes away.
use parking_lot::{Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Gate {
    state: Mutex<State>,
    left: Condvar,
}
#[derive(Default)]
struct State {
    closed: bool,
    inside: u32,
}
/// Somebody is at work until this is dropped.
pub struct Inside<'a>(&'a Gate);
impl Gate {
    /// None: it is closed.
    pub fn enter(&self) -> Option<Inside<'_>> {
        let mut g = self.state.lock();
        if g.closed {
            return None;
        }
        g.inside += 1;
        Some(Inside(self))
    }
    /// Nobody comes in any more; waits until everybody has left, but not for ever: a disk may not answer. True: they have.
    pub fn close(&self, patience: Duration) -> bool {
        let end = Instant::now() + patience;
        let mut g = self.state.lock();
        g.closed = true;
        while g.inside > 0 {
            if self.left.wait_until(&mut g, end).timed_out() {
                return g.inside == 0;
            }
        }
        true
    }
}
impl Drop for Inside<'_> {
    fn drop(&mut self) {
        self.0.state.lock().inside -= 1;
        self.0.left.notify_all();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn closing_waits_for_those_inside() {
        let g = Arc::new(Gate::default());
        let (a, b) = (g.enter().unwrap(), g.enter());
        assert!(!g.close(Duration::from_millis(30)), "somebody is inside");
        assert!(g.enter().is_none(), "nobody comes in any more");
        drop((a, b));
        assert!(g.close(Duration::ZERO));
        let g = Arc::new(Gate::default());
        let h = g.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || {
            let inside = h.enter();
            tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(60));
            drop(inside)
        });
        rx.recv().unwrap();
        assert!(g.close(Duration::from_secs(20)));
        t.join().unwrap();
    }
}
