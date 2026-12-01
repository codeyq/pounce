//! Background work of which only the newest list counts: the interface replaces the list every frame, so work that scrolled away is never
//! started (E-6); finished work wakes the interface.
use parking_lot::{Condvar, Mutex};
use pn_base::sys;
use pn_ui::prelude::Waker;
use std::collections::HashSet;
use std::hash::Hash;
use std::sync::Arc;

struct State<K, J, R> {
    /// Most important last.
    want: Vec<(K, J)>,
    busy: HashSet<K>,
    done: Vec<(K, R)>,
    /// Nobody wants anything any more: the threads end. (Each of them holds the state while it waits, so it would never go by itself.)
    over: bool,
}
struct Shared<K, J, R> {
    m: Mutex<State<K, J, R>>,
    cv: Condvar,
}
pub struct Latest<K, J, R> {
    shared: Arc<Shared<K, J, R>>,
}
impl<K: Clone + Eq + Hash + Send + 'static, J: Send + 'static, R: Send + 'static> Latest<K, J, R> {
    pub fn new(name: &str, threads: usize, waker: Waker, f: impl Fn(&K, J) -> R + Send + Sync + 'static) -> Latest<K, J, R> {
        let shared: Arc<Shared<K, J, R>> = Arc::new(Shared { m: Mutex::new(State { want: vec![], busy: HashSet::new(), done: vec![], over: false }), cv: Condvar::new() });
        let f = Arc::new(f);
        for i in 0..threads {
            let (s, f, waker) = (shared.clone(), f.clone(), waker.clone());
            sys::spawn(&format!("{name}{i}"), sys::Qos::Utility, move || {
                loop {
                    let job = {
                        let mut g = s.m.lock();
                        while g.want.is_empty() && !g.over {
                            s.cv.wait(&mut g);
                        }
                        if g.over {
                            return;
                        }
                        let job = g.want.pop();
                        if let Some((k, _)) = &job {
                            g.busy.insert(k.clone());
                        }
                        job
                    };
                    let Some((k, j)) = job else { continue };
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| f(&k, j)))).ok();
                    let mut g = s.m.lock();
                    g.busy.remove(&k);
                    if let Some(r) = r {
                        g.done.push((k, r));
                    }
                    drop(g);
                    waker.wake();
                }
            });
        }
        Latest { shared }
    }
    /// The complete list of wanted work, most important first. Work in progress is not repeated, nor what is finished and was not taken yet: it
    /// became so after the list was made.
    pub fn submit(&self, mut want: Vec<(K, J)>) {
        want.reverse();
        let mut g = self.shared.m.lock();
        if !g.busy.is_empty() || !g.done.is_empty() {
            let State { busy, done, .. } = &*g;
            let done: HashSet<&K> = done.iter().map(|x| &x.0).collect();
            want.retain(|(k, _)| !busy.contains(k) && !done.contains(k));
        }
        let wake = !want.is_empty();
        g.want = want;
        drop(g);
        if wake {
            self.shared.cv.notify_all();
        }
    }
    pub fn results(&self) -> Vec<(K, R)> {
        std::mem::take(&mut self.shared.m.lock().done)
    }
    /// Something is wanted or being made.
    pub fn working(&self) -> bool {
        let g = self.shared.m.lock();
        !g.want.is_empty() || !g.busy.is_empty()
    }
}
impl<K, J, R> Drop for Latest<K, J, R> {
    fn drop(&mut self) {
        let mut g = self.shared.m.lock();
        g.over = true;
        g.want.clear();
        drop(g);
        self.shared.cv.notify_all();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    /// The threads go with the list. (Those of every panel that was ever made ran on: 7000 in one test.)
    #[test]
    fn the_threads_end_with_it() {
        for wanted in [false, true] {
            let l: Latest<u32, u32, u32> = Latest::new("test.latest", 3, Waker::default(), |_, j| j);
            let state = Arc::downgrade(&l.shared);
            std::thread::sleep(Duration::from_millis(50));
            if wanted {
                l.submit((0..100).map(|i| (i, i)).collect());
            }
            drop(l);
            let end = std::time::Instant::now() + Duration::from_secs(20);
            while state.strong_count() > 0 {
                assert!(std::time::Instant::now() < end, "{} threads hold it", state.strong_count());
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    /// What is finished and still lies there is not made again: the list of a frame that began before it was finished names it too.
    #[test]
    fn finished_work_is_not_asked_for_again() {
        let made = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = made.clone();
        let l: Latest<u32, u32, u32> = Latest::new("test.latest", 1, Waker::default(), move |_, j| {
            n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            j * 10
        });
        l.submit(vec![(1, 1)]);
        while l.shared.m.lock().done.is_empty() {
            std::thread::yield_now();
        }
        for _ in 0..20 {
            l.submit(vec![(1, 1)]);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!((l.results(), made.load(std::sync::atomic::Ordering::SeqCst)), (vec![(1, 10)], 1));
        assert!(!l.working());
    }
    #[test]
    fn the_newest_list_wins() {
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let g = gate.clone();
        let l: Latest<u32, u32, u32> = Latest::new("test.latest", 1, Waker::default(), move |_, j| {
            let mut open = g.0.lock();
            while !*open {
                g.1.wait(&mut open);
            }
            j * 10
        });
        l.submit(vec![(1, 1), (2, 2)]);
        while l.shared.m.lock().busy.is_empty() {
            std::thread::yield_now();
        }
        // 2 was never started and is not wanted any more
        l.submit(vec![(1, 1), (3, 3)]);
        *gate.0.lock() = true;
        gate.1.notify_all();
        let mut out = vec![];
        while out.len() < 2 {
            out.extend(l.results());
            std::thread::yield_now();
        }
        out.sort();
        assert_eq!(out, [(1, 10), (3, 30)]);
        assert!(!l.working());
    }
}
