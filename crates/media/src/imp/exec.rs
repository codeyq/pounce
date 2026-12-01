//! Threads that run foreign callbacks and slow teardown, so that VideoToolbox and scheduler threads never do.
use super::vt::Decoder;
use parking_lot::{Condvar, Mutex, MutexGuard};
use pn_base::sys::{self, Qos};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

type Job = Box<dyn FnOnce() + Send>;
/// Callbacks waiting for a thread; beyond this, whoever asks for more is slowed down.
const LIMIT: usize = 1024;
thread_local!(static CALLBACK_THREAD: Cell<bool> = const { Cell::new(false) });

fn pool() -> &'static crossbeam_channel::Sender<Job> {
    static P: OnceLock<crossbeam_channel::Sender<Job>> = OnceLock::new();
    P.get_or_init(|| {
        let (tx, rx) = crossbeam_channel::unbounded::<Job>();
        for _ in 0..3 {
            let rx = rx.clone();
            sys::spawn("pn.media.done", Qos::UserInteractive, move || {
                CALLBACK_THREAD.set(true);
                while let Ok(f) = rx.recv() {
                    // a panicking callback must not take the pool down
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(f))).is_err() {
                        pn_base::loge!("media", "a decode callback panicked")
                    }
                }
            });
        }
        tx
    })
}
/// Run a user callback on a media thread. Never blocks: every callback belongs to a request that `throttle` let in.
pub fn run(f: impl FnOnce() + Send + 'static) {
    let _ = pool().send(Box::new(f));
}
/// Back-pressure for callers that ask faster than their callbacks run (bounded wait, and none on callback threads themselves).
pub fn throttle() {
    if CALLBACK_THREAD.get() {
        return;
    }
    for _ in 0..100 {
        if pool().len() < LIMIT {
            return;
        }
        std::thread::sleep(Duration::from_micros(500))
    }
}
/// Tear a decoder down without blocking the caller: draining it and talking to the decoder service of the system takes a while, and never ends
/// when the codec is wedged. Frames that it owes still go to its source, if that is there. `done`: afterwards, on another thread.
pub fn reap(d: Decoder, done: impl FnOnce() + Send + 'static) {
    reaper().give(Ended { d: Some(d), done: Some(Box::new(done)) })
}
/// The same when not too many of this process are ending already; the decoder comes back otherwise. Those that are stuck do not count: waiting
/// for them would be for nothing.
pub fn try_reap(d: Decoder, done: impl FnOnce() + Send + 'static) -> std::result::Result<(), Decoder> {
    reaper().offer(Ended { d: Some(d), done: Some(Box::new(done)) }, ENDING).map_err(|mut e| {
        e.done = None;
        e.d.take().expect("a decoder")
    })
}
/// `try_reap` would take one now.
pub fn room() -> bool {
    reaper().st.lock().ending() < ENDING
}
/// Decoders of the process that have ended.
pub fn done() -> u64 {
    reaper().st.lock().done
}
/// The most that `try_reap` had at once, and how many there are now, stuck ones included.
#[cfg(test)]
pub fn most() -> (usize, usize) {
    let g = reaper().st.lock();
    (g.most, g.list.len() + g.busy)
}
/// Decoders of one process that may be ending before changes inside files wait for them.
pub(super) const ENDING: usize = 16;
fn reaper() -> &'static Arc<Reaper<Ended>> {
    static R: OnceLock<Arc<Reaper<Ended>>> = OnceLock::new();
    R.get_or_init(Arc::default)
}
struct Ended {
    d: Option<Decoder>,
    done: Option<Job>,
}
impl Drop for Ended {
    fn drop(&mut self) {
        drop(self.d.take());
        if let Some(f) = self.done.take() {
            f()
        }
    }
}
/// Something whose drop may take long.
trait Ending: Send + 'static {
    /// The drop waits for work that is under way, for ever if that never ends.
    fn owes(&self) -> bool;
}
impl Ending for Ended {
    fn owes(&self) -> bool {
        self.d.as_ref().is_some_and(Decoder::owes)
    }
}
/// Drops things on a few threads, in order. However many are waiting (a project with hundreds of clips closes all of them at once), each is
/// dropped when its turn comes; how many there are says nothing about whether they end. Those that owe nothing cannot get stuck and go first;
/// those that do have half of the threads, so that stuck ones never keep the others waiting.
struct Reaper<T> {
    st: Mutex<Waiting<T>>,
    cv: Condvar,
}
struct Waiting<T> {
    list: VecDeque<T>,
    threads: usize,
    idle: usize,
    /// Threads that drop something, and those where it owes work.
    busy: usize,
    held: usize,
    /// When one of the latter last came or went.
    moved: Instant,
    done: u64,
    /// The most that `offer` has let in.
    #[cfg(test)]
    most: usize,
}
impl<T: Ending> Waiting<T> {
    /// Those that are going to end: not the ones that are stuck, and what waits behind them.
    fn ending(&self) -> usize {
        if self.held < HELD || self.moved.elapsed() < STUCK {
            return self.list.len() + self.busy;
        }
        self.list.iter().filter(|d| !d.owes()).count() + self.busy - self.held
    }
}
impl<T> Default for Reaper<T> {
    fn default() -> Self {
        Reaper {
            st: Mutex::new(Waiting {
                list: VecDeque::new(),
                threads: 0,
                idle: 0,
                busy: 0,
                held: 0,
                moved: Instant::now(),
                done: 0,
                #[cfg(test)]
                most: 0,
            }),
            cv: Condvar::new(),
        }
    }
}
const THREADS: usize = 8;
const HELD: usize = THREADS / 2;
/// A thread with nothing to do goes away after this time.
const IDLE: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 5000 });
/// When all threads for decoders that owe work have been busy with the same ones for this time, nobody waits for those any more.
const STUCK: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 2000 });
/// How often those that have to wait are looked at.
const LOOK: Duration = Duration::from_millis(250);
impl<T: Ending> Reaper<T> {
    fn give(self: &Arc<Self>, d: T) {
        self.put(self.st.lock(), d)
    }
    /// When fewer than `most` are going to end.
    fn offer(self: &Arc<Self>, d: T, most: usize) -> Result<(), T> {
        let g = self.st.lock();
        if g.ending() >= most {
            // whatever the drop does is done without the lock
            drop(g);
            return Err(d);
        }
        #[cfg(test)]
        let g = {
            let mut g = g;
            g.most = g.most.max(g.ending() + 1);
            g
        };
        self.put(g, d);
        Ok(())
    }
    fn put(self: &Arc<Self>, mut g: MutexGuard<Waiting<T>>, d: T) {
        g.list.push_back(d);
        if g.idle < g.list.len() && g.threads < THREADS {
            g.threads += 1;
            let me = self.clone();
            sys::spawn("pn.media.reap", Qos::Utility, move || me.work());
        }
        self.cv.notify_one();
    }
    fn work(&self) {
        static TOLD: AtomicBool = AtomicBool::new(false);
        let (mut seen, mut rounds) = (0, 0);
        let mut g = self.st.lock();
        loop {
            let free = g.list.iter().position(|d| !d.owes());
            if let Some(k) = free.or((g.held < HELD && !g.list.is_empty()).then_some(0)) {
                let held = free.is_none() as usize;
                let d = g.list.remove(k);
                g.busy += 1;
                g.held += held;
                if held > 0 {
                    g.moved = Instant::now()
                }
                // a panic must not take the thread out of the count
                let r = MutexGuard::unlocked(&mut g, || {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| drop(d))))
                });
                if r.is_err() {
                    pn_base::loge!("media", "internal error while a decoder ended")
                }
                g.busy -= 1;
                g.held -= held;
                if held > 0 {
                    g.moved = Instant::now()
                }
                g.done += 1;
                continue;
            }
            let quiet = g.list.is_empty();
            g.idle += 1;
            let late = self.cv.wait_for(&mut g, if quiet { IDLE } else { LOOK }).timed_out();
            g.idle -= 1;
            if late && quiet && g.list.is_empty() {
                g.threads -= 1;
                return;
            }
            // nothing is given up for this: they end when their work does
            rounds = if late && !quiet && g.done == seen { rounds + 1 } else { 0 };
            seen = g.done;
            if rounds > 100 && !TOLD.swap(true, Relaxed) {
                pn_base::logw!("media", "{} decoders wait for frames that the system does not give back", g.list.len() + g.held)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    /// What a decoder and its codec share. `owes`: frames are out. `stuck`: the drop waits until they are back.
    #[derive(Default)]
    struct Codec {
        owes: AtomicBool,
        stuck: AtomicBool,
        ended: AtomicUsize,
        inside: AtomicUsize,
    }
    struct Fake(Arc<Codec>);
    impl Ending for Fake {
        fn owes(&self) -> bool {
            self.0.owes.load(SeqCst)
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.inside.fetch_add(1, SeqCst);
            while self.0.stuck.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(2))
            }
            self.0.inside.fetch_sub(1, SeqCst);
            self.0.ended.fetch_add(1, SeqCst);
        }
    }
    use std::sync::atomic::Ordering::SeqCst;
    fn codec(wedged: bool) -> Arc<Codec> {
        Arc::new(Codec { owes: wedged.into(), stuck: wedged.into(), ..Default::default() })
    }
    fn until(what: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(2))
        }
    }
    /// A project with hundreds of clips is closed: all decoders end, while some are stuck, and the stuck ones when they get loose.
    #[test]
    fn every_decoder_ends() {
        let r: Arc<Reaper<Fake>> = Arc::default();
        let calm = codec(false);
        (0..500).for_each(|_| r.give(Fake(calm.clone())));
        until("a burst", || calm.ended.load(SeqCst) == 500);
        // the threads have gone; what comes later is not forgotten
        until("idle threads end", || r.st.lock().threads == 0);
        for k in 0..20 {
            r.give(Fake(calm.clone()));
            until("after the threads went", || calm.ended.load(SeqCst) == 501 + k);
            std::thread::sleep(IDLE * (k as u32 % 3) / 2);
        }
        // more stuck ones than there are threads
        let wedged: Vec<Arc<Codec>> = (0..30).map(|_| codec(true)).collect();
        wedged.iter().for_each(|w| r.give(Fake(w.clone())));
        until("stuck", || wedged.iter().map(|w| w.inside.load(SeqCst)).sum::<usize>() == HELD);
        let now = calm.ended.load(SeqCst);
        (0..300).for_each(|_| r.give(Fake(calm.clone())));
        until("others beside stuck ones", || calm.ended.load(SeqCst) == now + 300);
        assert!(wedged.iter().all(|w| w.ended.load(SeqCst) == 0));
        assert_eq!(wedged.iter().map(|w| w.inside.load(SeqCst)).sum::<usize>(), HELD, "half of the threads at most");
        assert!(r.st.lock().threads <= THREADS);
        // frames come back to some of those that wait: they end although the stuck ones still are
        let waiting: Vec<_> = wedged.iter().filter(|w| w.inside.load(SeqCst) == 0).collect();
        for w in &waiting[..10] {
            w.stuck.store(false, SeqCst);
            w.owes.store(false, SeqCst);
        }
        until("late frames", || waiting[..10].iter().all(|w| w.ended.load(SeqCst) == 1));
        for w in &wedged {
            w.stuck.store(false, SeqCst)
        }
        until("all of them", || wedged.iter().all(|w| w.ended.load(SeqCst) == 1));
        until("idle threads end", || r.st.lock().threads == 0);
        let g = r.st.lock();
        assert_eq!((g.list.len(), g.idle, g.busy, g.held), (0, 0, 0, 0));
    }
    /// Offers are taken up to a number, from however many sides at once; stuck ones do not use it up.
    #[test]
    fn offers_are_limited() {
        let (r, slow) = (Arc::<Reaper<Fake>>::default(), codec(false));
        // calm ones that take long: nothing ends for now
        slow.stuck.store(true, SeqCst);
        let taken = AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..100 {
                sc.spawn(|| match r.offer(Fake(slow.clone()), 16) {
                    Ok(()) => drop(taken.fetch_add(1, SeqCst)),
                    Err(d) => std::mem::forget(d),
                });
            }
        });
        assert_eq!((taken.load(SeqCst), r.st.lock().most), (16, 16));
        slow.stuck.store(false, SeqCst);
        until("room again", || slow.ended.load(SeqCst) == 16);
        // thirty that never end: half of the threads hang in them, the others are not waited for
        let wedged: Vec<Arc<Codec>> = (0..30).map(|_| codec(true)).collect();
        wedged.iter().for_each(|w| r.give(Fake(w.clone())));
        until("stuck", || r.st.lock().held == HELD);
        until("nobody waits for them", || r.st.lock().ending() == 0);
        for k in 0..50 {
            until("room beside stuck ones", || r.offer(Fake(slow.clone()), 16).map_err(std::mem::forget).is_ok());
            until("it ends", || slow.ended.load(SeqCst) >= 17 + k);
        }
        wedged.iter().for_each(|w| w.stuck.store(false, SeqCst));
        until("all of them", || wedged.iter().all(|w| w.ended.load(SeqCst) == 1));
    }
    /// One that panics takes nothing with it.
    #[test]
    fn panics_are_counted() {
        struct Bad(bool, Arc<AtomicUsize>);
        impl Ending for Bad {
            fn owes(&self) -> bool {
                self.0
            }
        }
        impl Drop for Bad {
            fn drop(&mut self) {
                if self.1.fetch_add(1, SeqCst).is_multiple_of(2) {
                    panic!("while ending (expected)")
                }
            }
        }
        let (r, n): (Arc<Reaper<Bad>>, _) = (Arc::default(), Arc::new(AtomicUsize::new(0)));
        (0..40).for_each(|k| r.give(Bad(k % 3 == 0, n.clone())));
        until("all", || n.load(SeqCst) == 40);
        until("idle threads end", || r.st.lock().threads == 0);
        let g = r.st.lock();
        assert_eq!((g.idle, g.held, g.done), (0, 0, 40));
    }
}
