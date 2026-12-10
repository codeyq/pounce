//! When what is drawn comes to the screen. A frame of the main window is built for a refresh that its display link names; it comes then, or one or two refreshes later (three buffers, a busy
//! GPU), and only the display knows, afterwards. What was seen of the last ones says it of the next one. Whoever plays pictures to sound shows what is due then, and not what is due while it draws.
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// A frame that is on its way.
#[derive(Copy, Clone, Debug)]
pub struct Drawn {
    tag: u64,
    target: u64,
    refresh: u64,
}
/// The refresh that the frame which is being built is for (host time, ns; 0: not known), and how long one lasts (ns).
static TARGET: AtomicU64 = AtomicU64::new(0);
static REFRESH: AtomicU64 = AtomicU64::new(0);
/// How many refreshes later than that they come.
static LATER: AtomicU64 = AtomicU64::new(0);
/// What is drawn in this frame (0: nothing that somebody asks about).
static TAG: AtomicU64 = AtomicU64::new(0);
struct Seen {
    came: VecDeque<(u64, u64)>,
    later: VecDeque<u64>,
}
static SEEN: Mutex<Seen> = Mutex::new(Seen { came: VecDeque::new(), later: VecDeque::new() });
/// Frames that the number of refreshes is the middle of; more than `MOST` is no habit but a fault.
const OF: usize = 15;
const MOST: u64 = 3;
/// Frames that nobody has asked about yet.
const KEPT: usize = 64;

/// The host time (ns) at which the frame that is being built will be on the screen. None: nobody knows (no window, a frame out of turn).
pub fn at() -> Option<u64> {
    let t = TARGET.load(Relaxed);
    (t > 0).then(|| t + LATER.load(Relaxed) * REFRESH.load(Relaxed))
}
/// Refreshes of the display in a second, as they come now.
pub fn refresh() -> Option<f64> {
    let r = REFRESH.load(Relaxed);
    (r > 0).then(|| 1e9 / r as f64)
}
/// This is drawn in the frame that is being built; when it has come, `take` says so. Not 0.
pub fn draws(tag: u64) {
    TAG.store(tag, Relaxed)
}
/// What came to the screen since the last call, and when (host time, ns).
pub fn take() -> Vec<(u64, u64)> {
    SEEN.lock().came.drain(..).collect()
}
/// (the shell) A frame is built for the refresh at `target`; one lasts `refresh` (host time, s).
#[doc(hidden)]
pub fn begins(target: f64, refresh: f64) {
    if target > 0.0 && refresh > 0.001 && refresh < 0.2 {
        TARGET.store((target * 1e9) as u64, Relaxed);
        REFRESH.store((refresh * 1e9) as u64, Relaxed)
    }
}
/// (the shell) It is built.
#[doc(hidden)]
pub fn ends() {
    TARGET.store(0, Relaxed)
}
/// (the shell) What is in the frame that goes out now, if somebody asks about it.
#[doc(hidden)]
pub fn goes() -> Option<Drawn> {
    let tag = TAG.swap(0, Relaxed);
    (tag > 0).then(|| Drawn { tag, target: TARGET.load(Relaxed), refresh: REFRESH.load(Relaxed) })
}
/// (the shell) It came at this moment (host time, s; 0: never).
#[doc(hidden)]
pub fn came(d: Drawn, at: f64) {
    if at <= 0.0 {
        return;
    }
    let host = (at * 1e9) as u64;
    let mut s = SEEN.lock();
    if s.came.len() >= KEPT {
        s.came.pop_front();
    }
    s.came.push_back((d.tag, host));
    if d.target > 0 && d.refresh > 0 {
        let n = ((host as f64 - d.target as f64) / d.refresh as f64).round().max(0.0) as u64;
        if n <= MOST {
            if s.later.len() >= OF {
                s.later.pop_front();
            }
            s.later.push_back(n);
            let mut v: Vec<u64> = s.later.iter().copied().collect();
            v.sort_unstable();
            LATER.store(v[v.len() / 2], Relaxed)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// (one test: all of it is one state of the process)
    #[test]
    fn the_next_one_comes_as_the_last_ones_did() {
        assert_eq!((at(), refresh(), goes().is_none()), (None, None, true), "nobody knows");
        let r = 1.0 / 60.0;
        let frame = |i: u64, later: f64| {
            let target = 100.0 + i as f64 * r;
            begins(target, r);
            let said = at().unwrap();
            draws(i + 1);
            let d = goes().unwrap();
            ends();
            came(d, if later < 0.0 { 0.0 } else { target + later * r + 0.0003 });
            (said as f64 * 1e-9 - target) / r
        };
        assert_eq!(frame(0, 1.0), 0.0, "at first it is the refresh that the link names");
        for i in 1..8 {
            frame(i, 1.0);
        }
        assert!((frame(8, 1.0) - 1.0).abs() < 0.01, "then one later");
        // a single one that is late, one that never came and one after a pause change nothing
        frame(9, 3.0);
        frame(10, -1.0);
        frame(11, 40.0);
        assert!((frame(12, 1.0) - 1.0).abs() < 0.01);
        // a habit does
        for i in 13..24 {
            frame(i, 2.0);
        }
        assert!((frame(24, 2.0) - 2.0).abs() < 0.01);
        assert!((refresh().unwrap() - 60.0).abs() < 0.01 && at().is_none(), "out of turn nobody knows");
        let t = take();
        assert!(t.len() == 24 && t[0].0 == 1 && t.iter().all(|x| x.0 != 11), "{t:?}");
        assert!(take().is_empty());
        // without anybody who asks nothing is kept, and no more than some of what nobody takes
        begins(200.0, r);
        assert!(goes().is_none());
        for i in 0..200 {
            frame(1000 + i, 0.0);
        }
        assert_eq!(take().len(), KEPT);
    }
}
