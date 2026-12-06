//! What goes to those who look. Each has a queue of its own: whoever cannot keep up loses pictures until the next one that stands alone, and holds nobody up.
use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    /// What comes (JSON): codec, size.
    Head = 0,
    Picture = 1,
    /// 16 bits, two channels, 48 kHz.
    Sound = 2,
}
#[derive(Debug)]
pub struct Unit {
    pub kind: Kind,
    /// A picture that stands alone.
    pub key: bool,
    /// Microseconds of the stream at which it is seen or heard.
    pub at: u64,
    pub data: Vec<u8>,
}
/// Bytes that wait for one who looks: about half a second.
const MOST: usize = 3 << 20;
pub const LOOKERS: usize = 8;
struct One {
    id: u64,
    name: String,
    q: VecDeque<Arc<Unit>>,
    bytes: usize,
    /// Nothing but sound until a picture that stands alone.
    waits: bool,
    lost: u64,
    since: Instant,
}
#[derive(Clone, Debug)]
pub struct Looker {
    pub name: String,
    pub seconds: u64,
    /// Pictures that were left out, because they came faster than they could be sent.
    pub lost: u64,
}
#[derive(Default)]
struct In {
    head: Option<Arc<Unit>>,
    all: Vec<One>,
    next: u64,
}
#[derive(Default)]
pub struct Hub {
    i: Mutex<In>,
    cv: Condvar,
    over: AtomicBool,
    key: AtomicBool,
    sent: AtomicU64,
}
impl Hub {
    /// The streams end, and nobody comes in any more.
    pub fn end(&self) {
        self.over.store(true, Release);
        self.cv.notify_all()
    }
    pub fn ended(&self) -> bool {
        self.over.load(Acquire)
    }
    pub fn lookers(&self) -> Vec<Looker> {
        self.i.lock().all.iter().map(|o| Looker { name: o.name.clone(), seconds: o.since.elapsed().as_secs(), lost: o.lost }).collect()
    }
    pub fn count(&self) -> usize {
        self.i.lock().all.len()
    }
    pub fn bytes(&self) -> u64 {
        self.sent.load(Relaxed)
    }
    /// Somebody needs a picture that stands alone: the next one is.
    pub fn wants_key(&self) -> bool {
        self.key.swap(false, AcqRel)
    }
    pub fn put(&self, u: Unit) {
        let u = Arc::new(u);
        let mut g = self.i.lock();
        if u.kind == Kind::Head {
            g.head = Some(u.clone())
        }
        let mut key = false;
        for o in &mut g.all {
            if u.kind == Kind::Head {
                o.waits = true
            }
            if u.kind == Kind::Picture && o.waits {
                if !u.key {
                    o.lost += 1;
                    key = true;
                    continue;
                }
                o.waits = false
            }
            if o.bytes + u.data.len() > MOST && u.kind != Kind::Head {
                // too slow: what waits is of no use to anybody who looks now
                o.lost += o.q.iter().filter(|u| u.kind == Kind::Picture).count() as u64 + (u.kind == Kind::Picture) as u64;
                o.q.retain(|u| u.kind == Kind::Head);
                o.bytes = o.q.iter().map(|u| u.data.len()).sum();
                o.waits = true;
                key = true;
                continue;
            }
            o.bytes += u.data.len();
            o.q.push_back(u.clone())
        }
        drop(g);
        if key {
            self.key.store(true, Release)
        }
        self.cv.notify_all()
    }
    /// One more; None: there are as many as there may be, or it is over.
    pub fn join(self: &Arc<Self>, name: &str) -> Option<Seat> {
        let mut g = self.i.lock();
        if g.all.len() >= LOOKERS || self.ended() {
            return None;
        }
        g.next += 1;
        let id = g.next;
        let q: VecDeque<_> = g.head.iter().cloned().collect();
        g.all.push(One { id, name: name.into(), bytes: q.iter().map(|u| u.data.len()).sum(), q, waits: true, lost: 0, since: Instant::now() });
        self.key.store(true, Release);
        Some(Seat { hub: self.clone(), id })
    }
}
/// A place from which it is looked; it is free again when it goes.
pub struct Seat {
    hub: Arc<Hub>,
    id: u64,
}
impl Seat {
    /// The next one. None: nothing came for a while (`hub.ended` says whether anything will).
    pub fn next(&self, wait: Duration) -> Option<Arc<Unit>> {
        let end = Instant::now() + wait;
        let mut g = self.hub.i.lock();
        loop {
            if self.hub.ended() {
                return None;
            }
            let o = g.all.iter_mut().find(|o| o.id == self.id)?;
            if let Some(u) = o.q.pop_front() {
                o.bytes -= u.data.len();
                self.hub.sent.fetch_add(u.data.len() as u64, Relaxed);
                return Some(u);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            self.hub.cv.wait_for(&mut g, left);
        }
    }
}
impl Drop for Seat {
    fn drop(&mut self) {
        self.hub.i.lock().all.retain(|o| o.id != self.id)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn pic(at: u64, key: bool, n: usize) -> Unit {
        Unit { kind: Kind::Picture, key, at, data: vec![0; n] }
    }
    #[test]
    fn who_is_slow_loses_pictures_and_holds_nobody_up() {
        let h = Arc::new(Hub::default());
        let a = h.join("a").unwrap();
        let b = h.join("b").unwrap();
        assert!(h.wants_key() && !h.wants_key());
        h.put(pic(0, false, 10));
        assert!(h.wants_key(), "it begins with one that stands alone");
        let now = Duration::ZERO;
        h.put(pic(1, true, 10));
        for i in 2..40 {
            h.put(pic(i, false, 200 << 10));
            if i == 2 {
                assert_eq!(b.next(now).unwrap().at, 1);
            }
            assert_eq!(b.next(now).unwrap().at, i, "the other one has all");
        }
        assert!(a.next(now).is_none_or(|u| u.at > 10), "what is old is not sent");
        assert!(h.wants_key());
        while a.next(now).is_some() {}
        h.put(pic(40, false, 10));
        assert!(a.next(now).is_none(), "nothing that does not stand alone");
        h.put(pic(41, true, 10));
        assert_eq!(a.next(now).unwrap().at, 41);
        assert!(h.lookers()[0].lost > 10 && h.lookers()[1].lost <= 1);
        drop(a);
        assert_eq!(h.count(), 1);
        h.end();
        assert!(b.next(Duration::from_secs(9)).is_none() && h.join("c").is_none());
    }
    #[test]
    fn so_many_and_no_more() {
        let h = Arc::new(Hub::default());
        let s: Vec<_> = (0..LOOKERS).map(|i| h.join(&i.to_string()).unwrap()).collect();
        assert!(h.join("one more").is_none());
        drop(s);
        assert!(h.join("later").is_some());
    }
}
