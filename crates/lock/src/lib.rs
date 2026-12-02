//! The locks of the whole program, under the names and with the interface of `parking_lot` (the workspace gives it that name).
//!
//! What is different is who runs while somebody waits. A thread that waits for a lock of `parking_lot` gives up its turn first (`sched_yield`, which on macOS
//! puts it behind everything else that wants a processor), and the one that has the lock does not know that it is waited for: on a Mac that compiles, the thread
//! of the interface stood for 50 to 370 ms behind a background thread that had lost its processor between two lines. Here it is the lock of the system
//! (`os_unfair_lock`): whoever waits lends the holder its urgency, so a lock is never held longer than what is done with it.
//!
//! It is taken in no particular order, and whoever has it and asks for it again is ended by the system (it would have waited for ever).
#![deny(unsafe_code)]
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst, fence};
use std::time::{Duration, Instant};

pub use lock_api;
pub use rw::{MappedRwLockReadGuard, MappedRwLockWriteGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[allow(unsafe_code)]
mod raw {
    use std::cell::UnsafeCell;
    /// `os_unfair_lock` (os/lock.h): one word, 0 when nobody has it.
    pub struct Unfair(UnsafeCell<u32>);
    unsafe extern "C" {
        fn os_unfair_lock_lock(lock: *mut u32);
        fn os_unfair_lock_trylock(lock: *mut u32) -> bool;
        fn os_unfair_lock_unlock(lock: *mut u32);
    }
    // SAFETY: the word is only touched by the system's functions, which are made for several threads.
    unsafe impl Send for Unfair {}
    // SAFETY: as above.
    unsafe impl Sync for Unfair {}
    // SAFETY: mutual exclusion is what the system's lock gives; the guards are not Send, so whoever locks unlocks, and the word does not move while a guard
    // borrows it.
    unsafe impl lock_api::RawMutex for Unfair {
        #[allow(clippy::declare_interior_mutable_const)]
        const INIT: Unfair = Unfair(UnsafeCell::new(0));
        type GuardMarker = lock_api::GuardNoSend;
        #[inline]
        fn lock(&self) {
            // SAFETY: a lock of the system, initialised with 0.
            if !unsafe { os_unfair_lock_trylock(self.0.get()) } {
                super::waits(|| {
                    // SAFETY: as above.
                    unsafe { os_unfair_lock_lock(self.0.get()) }
                })
            }
        }
        #[inline]
        fn try_lock(&self) -> bool {
            // SAFETY: as above.
            unsafe { os_unfair_lock_trylock(self.0.get()) }
        }
        #[inline]
        unsafe fn unlock(&self) {
            // SAFETY: the caller holds it, by the contract of the trait.
            unsafe { os_unfair_lock_unlock(self.0.get()) }
        }
    }
    // SAFETY: what it returns is what `try_lock` returned.
    unsafe impl lock_api::RawMutexTimed for Unfair {
        type Duration = std::time::Duration;
        type Instant = std::time::Instant;
        /// The system's lock has no time after which one gives up: it is asked again (for what hardly anybody waits for).
        fn try_lock_for(&self, d: std::time::Duration) -> bool {
            self.try_lock_until(std::time::Instant::now() + d)
        }
        fn try_lock_until(&self, t: std::time::Instant) -> bool {
            use lock_api::RawMutex;
            let mut pause = std::time::Duration::from_micros(50);
            while !self.try_lock() {
                let left = t.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return false;
                }
                std::thread::sleep(pause.min(left));
                pause = (pause * 2).min(std::time::Duration::from_millis(2));
            }
            true
        }
    }
}
pub use raw::Unfair;
pub type Mutex<T> = lock_api::Mutex<Unfair, T>;
pub type MutexGuard<'a, T> = lock_api::MutexGuard<'a, Unfair, T>;
pub type MappedMutexGuard<'a, T> = lock_api::MappedMutexGuard<'a, Unfair, T>;

/// What a thread waited for locks so far.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Waits {
    pub times: u64,
    pub all: Duration,
    /// The longest since `take_longest`.
    pub longest: Duration,
}
thread_local! {
    static WAITS: Cell<Waits> = const { Cell::new(Waits { times: 0, all: Duration::ZERO, longest: Duration::ZERO }) };
}
#[cold]
fn waits(lock: impl FnOnce()) {
    let t = Instant::now();
    lock();
    let took = t.elapsed();
    // (a thread that ends has none any more)
    let _ = WAITS.try_with(|w| {
        let x = w.get();
        w.set(Waits { times: x.times + 1, all: x.all + took, longest: x.longest.max(took) })
    });
}
/// Of the calling thread.
pub fn waited() -> Waits {
    WAITS.with(Cell::get)
}
/// The same, and the longest begins anew.
pub fn take_longest() -> Waits {
    WAITS.with(|w| {
        let x = w.get();
        w.set(Waits { longest: Duration::ZERO, ..x });
        x
    })
}

/// Waiting for something to happen. (A lock of its own keeps what is rung from what waits; `std`'s knows who has it as well.)
#[derive(Default)]
pub struct Condvar {
    /// Who waits, or is about to: nothing is rung for nobody.
    here: AtomicUsize,
    /// How often it was rung.
    rung: std::sync::Mutex<u64>,
    bell: std::sync::Condvar,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WaitTimeoutResult(bool);
impl WaitTimeoutResult {
    pub fn timed_out(self) -> bool {
        self.0
    }
}
struct Here<'a>(&'a AtomicUsize);
impl Drop for Here<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}
impl Condvar {
    pub const fn new() -> Condvar {
        Condvar { here: AtomicUsize::new(0), rung: std::sync::Mutex::new(0), bell: std::sync::Condvar::new() }
    }
    fn until<T: ?Sized>(&self, g: &mut MutexGuard<'_, T>, end: Option<Instant>) -> WaitTimeoutResult {
        // (said while the lock is still held: whoever changes something with it held comes before this, and then it was seen, or after it, and then it rings)
        self.here.fetch_add(1, SeqCst);
        let _here = Here(&self.here);
        let mut rung = self.rung.lock().unwrap_or_else(|e| e.into_inner());
        let mut late = false;
        MutexGuard::unlocked(g, || {
            let seen = *rung;
            while *rung == seen && !late {
                rung = match end {
                    None => self.bell.wait(rung).unwrap_or_else(|e| e.into_inner()),
                    Some(end) => {
                        let left = end.saturating_duration_since(Instant::now());
                        late = left.is_zero();
                        if late {
                            break;
                        }
                        self.bell.wait_timeout(rung, left).unwrap_or_else(|e| e.into_inner()).0
                    }
                };
            }
            // before the other one is asked for again
            drop(rung)
        });
        WaitTimeoutResult(late)
    }
    pub fn wait<T: ?Sized>(&self, g: &mut MutexGuard<'_, T>) {
        self.until(g, None);
    }
    pub fn wait_until<T: ?Sized>(&self, g: &mut MutexGuard<'_, T>, end: Instant) -> WaitTimeoutResult {
        self.until(g, Some(end))
    }
    pub fn wait_for<T: ?Sized>(&self, g: &mut MutexGuard<'_, T>, most: Duration) -> WaitTimeoutResult {
        // (an hour where the end cannot be told)
        self.until(g, Some(Instant::now().checked_add(most).unwrap_or_else(|| Instant::now() + Duration::from_secs(3600))))
    }
    pub fn wait_while<T: ?Sized>(&self, g: &mut MutexGuard<'_, T>, mut go_on: impl FnMut(&mut T) -> bool) {
        while go_on(g) {
            self.wait(g)
        }
    }
    fn ring(&self, all: bool) {
        fence(SeqCst);
        if self.here.load(SeqCst) == 0 {
            return;
        }
        *self.rung.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        if all { self.bell.notify_all() } else { self.bell.notify_one() }
    }
    pub fn notify_one(&self) {
        self.ring(false)
    }
    pub fn notify_all(&self) {
        self.ring(true)
    }
}
impl std::fmt::Debug for Condvar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Condvar")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64};

    #[allow(unsafe_code)]
    mod sys {
        /// The priority that the calling thread has right now, with what others lend it.
        pub fn priority() -> i32 {
            let (mut tid, mut x) = (0u64, [0u64; 14]);
            // SAFETY: the thread's own number, and PROC_PIDTHREADID64INFO (15) into a buffer that is as large as proc_threadinfo (112 bytes; pth_curpri is its tenth
            // word of 32 bits).
            unsafe {
                libc::pthread_threadid_np(0, &mut tid);
                let n = libc::proc_pidinfo(libc::getpid(), 15, tid, x.as_mut_ptr().cast(), 112);
                assert_eq!(n, 112);
            }
            (x[4] >> 32) as i32
        }
        pub fn quiet(background: bool) {
            // SAFETY: a class of urgency of the calling thread (9: background, 33: user interactive).
            unsafe {
                libc::pthread_set_qos_class_self_np(
                    if background { libc::qos_class_t::QOS_CLASS_UTILITY } else { libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE },
                    0,
                );
            }
        }
    }
    /// Whoever has a lock that an urgent thread waits for becomes as urgent: a thread that has lost its processor gets it back, and nothing stands behind it.
    #[test]
    fn who_waits_lends_its_urgency() {
        let (m, held, before, most) =
            (Arc::new(Mutex::new(())), Arc::new(AtomicBool::new(false)), Arc::new(AtomicI64::new(0)), Arc::new(AtomicI64::new(0)));
        let (m2, held2, before2, most2) = (m.clone(), held.clone(), before.clone(), most.clone());
        let t = std::thread::spawn(move || {
            sys::quiet(true);
            let g = m2.lock();
            before2.store(sys::priority() as i64, SeqCst);
            held2.store(true, SeqCst);
            let end = Instant::now() + Duration::from_secs(20);
            while Instant::now() < end && most2.load(SeqCst) <= before2.load(SeqCst) {
                most2.fetch_max(sys::priority() as i64, SeqCst);
                std::hint::spin_loop()
            }
            drop(g)
        });
        sys::quiet(false);
        while !held.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(1))
        }
        let mine = sys::priority() as i64;
        let was = waited();
        drop(m.lock());
        t.join().unwrap();
        let (before, most) = (before.load(SeqCst), most.load(SeqCst));
        assert!(before < mine, "{before} {mine}: the test tests nothing");
        assert!(most > before, "the holder had {before} before and {most} while a thread with {mine} waited for it");
        assert_eq!(waited().times, was.times + 1);
    }
    /// Everything that is put in comes out, once, whoever rings whom; nobody sleeps through a ring.
    #[test]
    fn what_is_rung_is_heard() {
        struct Q {
            m: Mutex<(Vec<u64>, usize)>,
            come: Condvar,
            go: Condvar,
        }
        let q = Arc::new(Q { m: Mutex::new((vec![], 0)), come: Condvar::new(), go: Condvar::new() });
        let (sum, n) = (Arc::new(AtomicU64::new(0)), 20_000u64);
        let takers: Vec<_> = (0..6)
            .map(|_| {
                let (q, sum) = (q.clone(), sum.clone());
                std::thread::spawn(move || {
                    loop {
                        let mut g = q.m.lock();
                        while g.0.is_empty() {
                            if g.1 == 4 {
                                return;
                            }
                            q.come.wait(&mut g);
                        }
                        let x = g.0.pop().unwrap();
                        drop(g);
                        q.go.notify_one();
                        sum.fetch_add(x, SeqCst);
                    }
                })
            })
            .collect();
        let givers: Vec<_> = (0..4u64)
            .map(|k| {
                let q = q.clone();
                std::thread::spawn(move || {
                    for i in 0..n {
                        let mut g = q.m.lock();
                        while g.0.len() > 8 {
                            q.go.wait(&mut g);
                        }
                        g.0.push(k * n + i + 1);
                        drop(g);
                        q.come.notify_one();
                    }
                    q.m.lock().1 += 1;
                    q.come.notify_all();
                })
            })
            .collect();
        givers.into_iter().chain(takers).for_each(|t| t.join().unwrap());
        assert_eq!(sum.load(SeqCst), (1..=4 * n).sum::<u64>());
    }
    #[test]
    fn times_are_kept() {
        let (m, c) = (Mutex::new(0), Condvar::new());
        let mut g = m.lock();
        let t = Instant::now();
        assert!(c.wait_for(&mut g, Duration::from_millis(30)).timed_out() && t.elapsed() >= Duration::from_millis(30));
        assert!(c.wait_until(&mut g, Instant::now() - Duration::from_millis(1)).timed_out());
        assert!(m.try_lock().is_none() && m.try_lock_for(Duration::from_millis(5)).is_none());
        drop(g);
        assert!(m.try_lock_for(Duration::ZERO).is_some() && m.try_lock().is_some());
        // one that panicked leaves it open, as it always did
        let m = Arc::new(m);
        let m2 = m.clone();
        assert!(
            std::thread::spawn(move || {
                let _g = m2.lock();
                panic!("meant")
            })
            .join()
            .is_err()
        );
        *m.lock() += 1;
        assert_eq!(*m.lock(), 1);
    }
}
