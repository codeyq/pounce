//! Values computed in the background, by key. Asking is what keeps a key alive: what nobody asks for is not computed, and an old value is
//! computed again only when it is asked for. The caller never waits (E-6).
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Wakes the interface from any thread.
#[derive(Clone, Default)]
pub struct Wake(Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>);
impl Wake {
    pub fn set(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.0.lock() = Some(Arc::new(f))
    }
    pub fn wake(&self) {
        let f = self.0.lock().clone();
        if let Some(f) = f {
            f()
        }
    }
}
struct Slot<V> {
    v: Option<Arc<V>>,
    computed: Instant,
    asked: Instant,
    queued: bool,
    running: bool,
    expired: bool,
}
struct St<K, V> {
    map: HashMap<K, Slot<V>>,
    /// Newest last: what was asked for most recently is computed first.
    queue: Vec<K>,
    started: bool,
}
struct Inner<K, V> {
    m: Mutex<St<K, V>>,
    cv: Condvar,
    make: Box<dyn Fn(&K) -> V + Send + Sync>,
    name: &'static str,
    threads: usize,
    fresh: Option<Duration>,
    cap: usize,
    wake: Wake,
}
pub struct Lazy<K, V>(Arc<Inner<K, V>>);
impl<K, V> Clone for Lazy<K, V> {
    fn clone(&self) -> Self {
        Lazy(self.0.clone())
    }
}
/// A value nobody asked for this long is not worth computing any more.
const STALE: Duration = Duration::from_secs(1);
impl<K: Clone + Eq + Hash + Send + 'static, V: PartialEq + Send + Sync + 'static> Lazy<K, V> {
    /// `fresh`: values older than this are computed again when asked for (the old one is returned meanwhile).
    pub fn new(name: &'static str, threads: usize, fresh: Option<Duration>, wake: Wake, make: impl Fn(&K) -> V + Send + Sync + 'static) -> Self {
        let st = St { map: HashMap::new(), queue: vec![], started: false };
        Lazy(Arc::new(Inner { m: Mutex::new(st), cv: Condvar::new(), make: Box::new(make), name, threads, fresh, cap: 20_000, wake }))
    }
    /// How many values to keep (default 20 000).
    pub fn cap(mut self, n: usize) -> Self {
        if let Some(i) = Arc::get_mut(&mut self.0) {
            i.cap = n;
        }
        self
    }
    /// The value if it is known; asks for it otherwise.
    pub fn get(&self, k: &K) -> Option<Arc<V>> {
        let i = &self.0;
        let mut g = i.m.lock();
        let now = Instant::now();
        let s = match g.map.get_mut(k) {
            Some(s) => s,
            None => g.map.entry(k.clone()).or_insert(Slot { v: None, computed: now, asked: now, queued: false, running: false, expired: false }),
        };
        s.asked = now;
        let old = s.v.is_none() || s.expired || i.fresh.is_some_and(|f| now - s.computed > f);
        let v = s.v.clone();
        if old && !s.queued && !s.running {
            s.queued = true;
            g.queue.push(k.clone());
            if !g.started {
                g.started = true;
                for n in 0..i.threads {
                    let me = Arc::downgrade(i);
                    sys::spawn(&format!("pounce.{}{n}", i.name), sys::Qos::Utility, move || {
                        while let Some(i) = me.upgrade() {
                            pn_gpu::autorelease(|| i.work());
                        }
                    });
                }
            }
            drop(g);
            i.cv.notify_one();
        }
        v
    }
    /// The value if it is known, without asking for it.
    pub fn peek(&self, k: &K) -> Option<Arc<V>> {
        self.0.m.lock().map.get(k).and_then(|s| s.v.clone())
    }
    /// Computes it here (tests, commands on their own threads).
    pub fn now(&self, k: &K) -> Arc<V> {
        let v = Arc::new((self.0.make)(k));
        let now = Instant::now();
        let mut g = self.0.m.lock();
        let s = g.map.entry(k.clone()).or_insert(Slot { v: None, computed: now, asked: now, queued: false, running: false, expired: false });
        s.v = Some(v.clone());
        s.computed = now;
        s.expired = false;
        v
    }
    /// Forget that a value is fresh: the next question computes it again.
    pub fn expire(&self, k: &K) {
        if let Some(s) = self.0.m.lock().map.get_mut(k) {
            s.expired = true;
        }
    }
}
impl<K: Clone + Eq + Hash, V: PartialEq> Inner<K, V> {
    fn work(&self) {
        let mut g = self.m.lock();
        let Some(k) = g.queue.pop() else {
            self.cv.wait_for(&mut g, Duration::from_millis(500));
            return;
        };
        let Some(s) = g.map.get_mut(&k) else { return };
        s.queued = false;
        if s.asked.elapsed() > STALE && s.v.is_none() {
            g.map.remove(&k);
            return;
        }
        s.running = true;
        s.expired = false;
        drop(g);
        let v = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.make)(&k))).ok();
        let mut g = self.m.lock();
        let mut news = false;
        if let Some(s) = g.map.get_mut(&k) {
            s.running = false;
            s.computed = Instant::now();
            if let Some(v) = v {
                if s.v.as_deref() != Some(&v) {
                    s.v = Some(Arc::new(v));
                    news = true;
                }
            }
        }
        if g.map.len() > self.cap {
            let mut t: Vec<Instant> = g.map.values().map(|s| s.asked).collect();
            t.sort_unstable();
            let cut = t[t.len() / 4];
            g.map.retain(|_, s| s.asked > cut || s.queued || s.running);
        }
        drop(g);
        if news {
            self.wake.wake()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::*};
    #[test]
    fn computes_once_until_stale() {
        let n = Arc::new(AtomicU32::new(0));
        let n2 = n.clone();
        let l = Lazy::new("test", 2, Some(Duration::from_millis(200)), Wake::default(), move |k: &u32| {
            n2.fetch_add(1, Relaxed);
            k * 2
        });
        assert_eq!(l.get(&4), None);
        let end = Instant::now() + Duration::from_secs(20);
        while l.get(&4).is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(l.get(&4).as_deref(), Some(&8));
        assert_eq!(l.peek(&4).as_deref(), Some(&8));
        assert_eq!(l.peek(&5), None);
        l.expire(&4);
        // the old value is returned while the new one is computed
        assert_eq!(l.get(&4).as_deref(), Some(&8));
        while n.load(Relaxed) < 2 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(n.load(Relaxed) >= 2);
        assert_eq!(*l.now(&7), 14);
    }
}
