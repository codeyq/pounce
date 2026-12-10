//! A batch works on a draft of the project, which is for nothing when something else is put into the project meanwhile. What Pounce itself does behind a command (photos that begin as
//! their camera showed them) waits until no such draft is open.
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Drafts {
    /// How many are open; something is put in.
    now: Mutex<(usize, bool)>,
    other: Condvar,
}
thread_local! {
    /// It is this thread that puts something in.
    static PUTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Nobody waits for ever: not for work that hangs.
const LONGEST: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(60)];

impl Drafts {
    fn when<'a>(&'a self, longest: Duration, free: impl Fn(&(usize, bool)) -> bool) -> MutexGuard<'a, (usize, bool)> {
        let (until, mut g) = (Instant::now() + longest, self.now.lock().unwrap_or_else(|e| e.into_inner()));
        while !free(&g) && Instant::now() < until {
            g = self.other.wait_timeout(g, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0
        }
        g
    }
    /// A draft is worked on until this goes.
    pub fn open(&self) -> Option<impl Drop + '_> {
        struct Open<'a>(&'a Drafts);
        impl Drop for Open<'_> {
            fn drop(&mut self) {
                self.0.now.lock().unwrap_or_else(|e| e.into_inner()).0 -= 1;
                self.0.other.notify_all()
            }
        }
        (!PUTS.get()).then(|| {
            self.when(LONGEST[0], |x| !x.1).0 += 1;
            Open(self)
        })
    }
    /// Puts something into the project when no draft of it is open.
    pub fn behind<R>(&self, f: impl FnOnce() -> R) -> R {
        struct Puts<'a>(&'a Drafts);
        impl Drop for Puts<'_> {
            fn drop(&mut self) {
                PUTS.set(false);
                self.0.now.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
                self.0.other.notify_all()
            }
        }
        if PUTS.get() {
            return f();
        }
        self.when(LONGEST[1], |x| x.0 == 0 && !x.1).1 = true;
        PUTS.set(true);
        let _p = Puts(self);
        f()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::*};
    /// Nothing is put in while a draft is open, all of it comes in, and neither waits for itself.
    #[test]
    fn nothing_comes_between() {
        let (d, rev, met) = (Drafts::default(), AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|s| {
            s.spawn(|| (0..40).for_each(|_| d.behind(|| { let _inside = d.open(); d.behind(|| rev.fetch_add(1, SeqCst)); std::thread::sleep(Duration::from_micros(300)) })));
            for _ in 0..3 {
                s.spawn(|| for _ in 0..40 {
                    let _d = d.open();
                    let was = rev.load(SeqCst);
                    std::thread::sleep(Duration::from_micros(200));
                    met.fetch_add((rev.load(SeqCst) != was) as usize, SeqCst);
                });
            }
        });
        assert_eq!((rev.load(SeqCst), met.load(SeqCst)), (40, 0))
    }
}
