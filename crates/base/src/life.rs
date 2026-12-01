//! The life of what somebody asked for. A request that is cancelled, whose client is gone or whose process ends changes nothing afterwards: whatever
//! takes a project to another state or gives a file its name asks here first, on the thread of the request (V-6). A thread without a life (the window,
//! a render, the keeper of the autosaves) is never refused.
use crate::*;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

const RUNS: u8 = 0;
/// Asked to stop: what keeps the part that it has (`part`) may still do so.
const STOPPED: u8 = 1;
const OVER: u8 = 2;
/// So many of the things that were done are named.
const NAMED: usize = 20;

pub struct Life {
    state: AtomicU8,
    /// Held while something is changed: after `end` nothing is.
    gate: Mutex<()>,
    did: Mutex<(Vec<String>, usize)>,
    /// What was begun for it and ends with it.
    own: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
}
/// What a request of which the life is over may not do any more.
#[derive(Debug)]
pub struct Cancelled(String);
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Cancelled {}

static ALL: Mutex<Vec<Weak<Life>>> = Mutex::new(vec![]);
static ENDING: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static OF: RefCell<Option<Arc<Life>>> = const { RefCell::new(None) };
    /// Inside of what is done as a whole.
    static WHOLE: Cell<bool> = const { Cell::new(false) };
    static PART: Cell<bool> = const { Cell::new(false) };
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Life {
    pub fn new() -> Arc<Life> {
        let l = Arc::new(Life { state: AtomicU8::new(RUNS), gate: Mutex::default(), did: Mutex::default(), own: Mutex::default() });
        let mut all = lock(&ALL);
        all.retain(|w| w.strong_count() > 0);
        all.push(Arc::downgrade(&l));
        l
    }
    pub fn is_over(&self) -> bool {
        self.state.load(SeqCst) == OVER || ENDING.load(SeqCst)
    }
    /// Asked to stop.
    pub fn is_stopped(&self) -> bool {
        self.state.load(SeqCst) != RUNS || ENDING.load(SeqCst)
    }
    /// Somebody who sees what becomes of it asked it to stop.
    pub fn stop(&self) {
        let _ = self.state.compare_exchange(RUNS, STOPPED, SeqCst, SeqCst);
    }
    /// Nobody waits for it any more: from here on nothing is changed. Waits for what is being changed (the moment of a step, never a disk).
    pub fn end(&self) {
        let g = lock(&self.gate);
        self.state.store(OVER, SeqCst);
        drop(g);
        let own = std::mem::take(&mut *lock(&self.own));
        own.into_iter().for_each(|f| f());
    }
    /// The answer went out: what was begun for it goes on by itself.
    pub fn answered(&self) {
        lock(&self.own).clear()
    }
    /// What was begun for it, and is not known to who asked before the answer: ends with it.
    pub fn owns(&self, f: impl FnOnce() + Send + 'static) {
        lock(&self.own).push(Box::new(f));
        if self.is_over() {
            let own = std::mem::take(&mut *lock(&self.own));
            own.into_iter().for_each(|f| f());
        }
    }
    /// What was done, in words: steps of the project, files.
    pub fn did(&self) -> Vec<String> {
        let d = lock(&self.did);
        let mut v = d.0.clone();
        if d.1 > 0 {
            v.push(format!("and {} more", d.1))
        }
        v
    }
    fn refusal(&self) -> AnyError {
        let d = self.did();
        Cancelled(if d.is_empty() { "cancelled; nothing was changed".into() } else { format!("cancelled; before that: {}", d.join(", ")) }).into()
    }
    fn refused(&self) -> bool {
        self.is_over() || self.is_stopped() && !PART.get()
    }
}
/// Runs `f` as part of that life.
pub fn of<R>(l: Arc<Life>, f: impl FnOnce() -> R) -> R {
    struct Back(Option<Arc<Life>>);
    impl Drop for Back {
        fn drop(&mut self) {
            OF.set(self.0.take());
            RUNNING.fetch_sub(1, SeqCst);
        }
    }
    RUNNING.fetch_add(1, SeqCst);
    let _back = Back(OF.replace(Some(l)));
    f()
}
/// That of this thread, for another one that works for it.
pub fn now() -> Option<Arc<Life>> {
    OF.with_borrow(Clone::clone)
}
/// Refused when it is over.
pub fn check() -> Result<()> {
    match now().filter(|l| !WHOLE.get() && l.refused()) {
        Some(l) => Err(l.refusal()),
        None => Ok(()),
    }
}
/// The moment of a change: it is done before an `end`, or not at all. Short, and no disk in it.
pub fn commit<R>(f: impl FnOnce() -> R) -> Result<R> {
    let Some(l) = now().filter(|_| !WHOLE.get()) else { return Ok(f()) };
    let g = lock(&l.gate);
    if l.refused() {
        return Err(l.refusal());
    }
    let r = f();
    drop(g);
    Ok(r)
}
fn within<R>(flag: &'static std::thread::LocalKey<Cell<bool>>, f: impl FnOnce() -> R) -> R {
    struct Back(&'static std::thread::LocalKey<Cell<bool>>, bool);
    impl Drop for Back {
        fn drop(&mut self) {
            self.0.set(self.1)
        }
    }
    let _back = Back(flag, flag.replace(true));
    f()
}
/// What has several parts and is done to its end once it was begun (a save with its backup).
pub fn whole<R>(f: impl FnOnce() -> Result<R>) -> Result<R> {
    check()?;
    within(&WHOLE, f)
}
/// What has to follow on what was done, also when it is over (the list of the files that were copied).
pub fn rest<R>(f: impl FnOnce() -> R) -> R {
    within(&WHOLE, f)
}
/// Keeps the part that there is when it was only asked to stop.
pub fn part<R>(f: impl FnOnce() -> R) -> R {
    within(&PART, f)
}
/// Something was done.
pub fn did(what: impl FnOnce() -> String) {
    if let Some(l) = now() {
        let mut d = lock(&l.did);
        if d.0.len() < NAMED { d.0.push(what()) } else { d.1 += 1 }
    }
}
/// A file was made or replaced. What Pounce keeps for itself is not named, nor what lies in a folder that has no name yet and goes when it gets none.
pub fn did_file(p: &std::path::Path) {
    let staged = || p.components().any(|c| c.as_os_str().to_str().is_some_and(|c| c.starts_with('.') && c.contains(".staging-")));
    if now().is_some() && !p.starts_with(cache_dir()) && !p.starts_with(support_dir()) && !staged() {
        did(|| p.display().to_string())
    }
}
/// The process is about to end: all lives are over.
pub fn end_all() {
    ENDING.store(true, SeqCst);
    let all: Vec<Arc<Life>> = lock(&ALL).iter().filter_map(Weak::upgrade).collect();
    all.iter().for_each(|l| l.end());
}
/// Waits a moment for what runs, so that it can take back what is half done.
pub fn settle(limit: Duration) {
    let end = Instant::now() + limit;
    while RUNNING.load(SeqCst) > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nothing_is_done_after_the_end() {
        assert!(check().is_ok() && commit(|| 1).unwrap() == 1, "without a life nothing is refused");
        let l = Life::new();
        of(l.clone(), || {
            assert!(check().is_ok());
            assert_eq!(commit(|| 2).unwrap(), 2);
            l.stop();
            assert!(check().is_err() && part(|| check().is_ok() && commit(|| ()).is_ok()), "a part is kept");
            l.end();
            let e = part(check).unwrap_err();
            assert!(e.is::<Cancelled>() && e.to_string() == "cancelled; nothing was changed", "{e}");
            assert!(commit(|| panic!("not any more")).map(|()| ()).is_err());
        });
        assert!(check().is_ok());
    }
    #[test]
    fn what_was_done_is_named() {
        let l = Life::new();
        of(l.clone(), || {
            whole(|| {
                l.end();
                (0..25).for_each(|i| did(|| format!("file {i}")));
                check()
            })
            .unwrap();
            let e = check().unwrap_err().to_string();
            assert!(e.starts_with("cancelled; before that: file 0, file 1, ") && e.ends_with("file 19, and 5 more"), "{e}");
        });
    }
    #[test]
    fn what_was_begun_ends_with_it_until_the_answer() {
        let n = Arc::new(AtomicUsize::new(0));
        let add = |n: &Arc<AtomicUsize>| {
            let n = n.clone();
            move || _ = n.fetch_add(1, SeqCst)
        };
        let (a, b) = (Life::new(), Life::new());
        a.owns(add(&n));
        a.end();
        assert_eq!(n.load(SeqCst), 1);
        a.owns(add(&n));
        assert_eq!(n.load(SeqCst), 2, "too late");
        b.owns(add(&n));
        b.answered();
        b.end();
        assert_eq!(n.load(SeqCst), 2);
    }
    /// An end waits for the change that is being made, and no change is made after it.
    #[test]
    fn an_end_and_a_change_are_one_after_the_other() {
        for _ in 0..50 {
            let l = Life::new();
            let (seen, ended) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
            let t = {
                let (l, seen, ended) = (l.clone(), seen.clone(), ended.clone());
                std::thread::spawn(move || {
                    of(l, || {
                        while commit(|| {
                            seen.fetch_add(1, SeqCst);
                            std::thread::sleep(Duration::from_micros(200));
                            assert!(!ended.load(SeqCst), "an end in the middle of a change");
                        })
                        .is_ok()
                        {
                            std::thread::sleep(Duration::from_micros(20));
                        }
                    })
                })
            };
            while seen.load(SeqCst) == 0 {
                std::thread::yield_now()
            }
            l.end();
            ended.store(true, SeqCst);
            t.join().unwrap();
        }
    }
}
