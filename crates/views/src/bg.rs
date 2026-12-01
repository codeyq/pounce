//! Work for small pictures off the interface thread: one result per key, the newest request first, stale requests dropped (E-6).
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use pn_ui::prelude::Waker;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

type Make<V> = Box<dyn FnOnce() -> Result<V> + Send>;
struct Slot<V> {
    have: Option<(u64, V)>,
    want: Option<(u64, Make<V>, Waker)>,
    running: Option<u64>,
    failed: Option<(u64, String)>,
    used: u64,
}
struct State<K, V> {
    map: HashMap<K, Slot<V>>,
    /// Asked for, oldest first.
    queue: Vec<K>,
    tick: u64,
    threads: usize,
    hold: bool,
    quit: bool,
}
struct Inner<K, V> {
    name: &'static str,
    max_threads: usize,
    keep: usize,
    m: Mutex<State<K, V>>,
    cv: Condvar,
}
/// Keyed background results. `get` is called every frame while something is visible.
pub struct Bg<K, V>(Arc<Inner<K, V>>);
impl<K: Clone + Eq + Hash + Send + 'static, V: Clone + Send + 'static> Bg<K, V> {
    /// At most `keep` results stay, the ones used last.
    pub fn new(name: &'static str, threads: usize, keep: usize) -> Bg<K, V> {
        let state = State { map: HashMap::new(), queue: vec![], tick: 0, threads: 0, hold: false, quit: false };
        Bg(Arc::new(Inner { name, max_threads: threads.max(1), keep, m: Mutex::new(state), cv: Condvar::new() }))
    }
    /// The newest result for `key` (possibly of an older stamp) and whether it is the one of `stamp`. Asks for it when it is not.
    pub fn get(&self, key: &K, stamp: u64, wake: &Waker, make: impl FnOnce() -> Result<V> + Send + 'static) -> (Option<V>, bool) {
        let mut g = self.0.m.lock();
        g.tick += 1;
        let tick = g.tick;
        let s = g.map.entry(key.clone()).or_insert_with(|| Slot { have: None, want: None, running: None, failed: None, used: 0 });
        s.used = tick;
        if let Some((at, v)) = &s.have {
            if *at == stamp {
                let out = Some(v.clone());
                s.want = None;
                return (out, true);
            }
        }
        let out = s.have.as_ref().map(|h| h.1.clone());
        let known = s.running == Some(stamp) || s.failed.as_ref().is_some_and(|f| f.0 == stamp) || s.want.as_ref().is_some_and(|w| w.0 == stamp);
        if !known {
            s.want = Some((stamp, Box::new(make), wake.clone()));
            g.queue.retain(|k| k != key);
            g.queue.push(key.clone());
            // nobody looks at requests that old any more
            if g.queue.len() > 256 {
                let old = g.queue.remove(0);
                if let Some(s) = g.map.get_mut(&old) {
                    s.want = None;
                }
            }
            if g.threads < self.0.max_threads {
                g.threads += 1;
                let me = self.0.clone();
                sys::spawn(me.name, sys::Qos::UserInitiated, move || run(me));
            }
            self.0.cv.notify_one();
        }
        (out, false)
    }
    /// The result that is there, without asking for a newer one.
    pub fn peek(&self, key: &K) -> Option<V> {
        self.0.m.lock().map.get(key).and_then(|s| s.have.as_ref().map(|h| h.1.clone()))
    }
    /// Why the last attempt failed.
    pub fn error(&self, key: &K) -> Option<String> {
        self.0.m.lock().map.get(key).and_then(|s| s.failed.as_ref().map(|f| f.1.clone()))
    }
    /// While held nothing new is started (playback comes first).
    pub fn hold(&self, on: bool) {
        let mut g = self.0.m.lock();
        if g.hold != on {
            g.hold = on;
            drop(g);
            self.0.cv.notify_all();
        }
    }
    /// Nothing is wanted or being made.
    pub fn idle(&self) -> bool {
        let g = self.0.m.lock();
        g.map.values().all(|s| s.running.is_none() && s.want.is_none())
    }
    pub fn clear(&self) {
        let mut g = self.0.m.lock();
        g.map.clear();
        g.queue.clear();
    }
}
impl<K, V> Drop for Bg<K, V> {
    fn drop(&mut self) {
        self.0.m.lock().quit = true;
        self.0.cv.notify_all();
    }
}
fn run<K: Clone + Eq + Hash, V>(me: Arc<Inner<K, V>>) {
    loop {
        let (key, stamp, make, wake) = {
            let mut g = me.m.lock();
            loop {
                if g.quit {
                    return;
                }
                let next = if g.hold { None } else { g.queue.pop() };
                let Some(k) = next else {
                    me.cv.wait_for(&mut g, std::time::Duration::from_secs(30));
                    continue;
                };
                let Some(s) = g.map.get_mut(&k) else { continue };
                if s.running.is_some() {
                    // one at a time per key; the maker looks again when it is done
                    continue;
                }
                if let Some((stamp, make, wake)) = s.want.take() {
                    s.running = Some(stamp);
                    break (k, stamp, make, wake);
                }
            }
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(make)));
        let mut g = me.m.lock();
        if let Some(s) = g.map.get_mut(&key) {
            s.running = None;
            match r {
                Ok(Ok(v)) => s.have = Some((stamp, v)),
                Ok(Err(e)) => s.failed = Some((stamp, format!("{e:#}"))),
                Err(_) => s.failed = Some((stamp, "internal error".into())),
            }
            if s.want.is_some() {
                g.queue.push(key);
            }
        }
        if g.map.len() > me.keep + 32 {
            let mut used: Vec<u64> = g.map.values().map(|s| s.used).collect();
            used.sort_unstable();
            let cut = used[used.len() - me.keep];
            g.map.retain(|_, s| s.used >= cut || s.running.is_some());
        }
        drop(g);
        wake.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::*};
    use std::time::Duration;
    fn wait(f: impl Fn() -> bool) {
        for _ in 0..2000 {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("timeout");
    }
    #[test]
    fn newest_request_wins_and_old_results_stay_visible() {
        let b: Bg<u32, u64> = Bg::new("test", 1, 8);
        let w = Waker::default();
        let made = Arc::new(AtomicU32::new(0));
        let ask = |stamp: u64, ms: u64| {
            let made = made.clone();
            b.get(&1, stamp, &w, move || {
                made.fetch_add(1, SeqCst);
                std::thread::sleep(Duration::from_millis(ms));
                Ok(stamp)
            })
        };
        assert_eq!(ask(1, 30), (None, false));
        wait(|| made.load(SeqCst) == 1);
        // while 1 is being made, 2 and 3 are asked for: 2 is never made
        ask(2, 0);
        assert_eq!(ask(3, 0), (None, false));
        wait(|| b.peek(&1) == Some(3));
        assert_eq!(made.load(SeqCst), 2);
        assert_eq!(ask(3, 0), (Some(3), true));
        assert_eq!(ask(4, 5), (Some(3), false), "the old picture stays until the new one is there");
        wait(|| b.peek(&1) == Some(4));
        assert!(b.idle());
    }
    #[test]
    fn failures_are_not_repeated_and_holding_works() {
        let b: Bg<u32, u64> = Bg::new("test", 2, 2);
        let w = Waker::default();
        let n = Arc::new(AtomicU32::new(0));
        for _ in 0..3 {
            let n = n.clone();
            b.get(&7, 1, &w, move || {
                n.fetch_add(1, SeqCst);
                bail!("no picture")
            });
            wait(|| b.error(&7).is_some());
        }
        assert_eq!((n.load(SeqCst), b.error(&7).as_deref()), (1, Some("no picture")));
        b.hold(true);
        b.get(&8, 1, &w, || Ok(8));
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(b.peek(&8), None);
        b.hold(false);
        wait(|| b.peek(&8) == Some(8));
        // only the results used last stay
        for k in 100..180 {
            b.get(&k, 1, &w, move || Ok(k as u64));
            wait(|| b.peek(&k).is_some());
        }
        assert!(b.peek(&8).is_none() && b.peek(&179).is_some());
    }
}
