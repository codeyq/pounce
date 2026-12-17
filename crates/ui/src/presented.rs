//! When what is drawn comes to the screen. A frame of a window is built for a refresh that its display link names; it comes then, or one or two refreshes later (three buffers, a busy GPU), and
//! only the display knows, afterwards. What was seen of the last ones says it of the next one. Whoever plays pictures to sound shows what is due then, and not what is due while it draws.
//! Every window has a display of its own, with its own refreshes, and its frames their own way there: all of this is told, and counted, for the one that is being drawn (`of`).
use crate::core::WindowId;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::collections::VecDeque;

/// A frame that is on its way.
#[derive(Copy, Clone, Debug)]
pub struct Drawn {
    of: WindowId,
    tag: u64,
    target: u64,
    refresh: u64,
}
/// What is known of a window.
#[derive(Default)]
struct One {
    id: WindowId,
    /// The refresh that the frame which is being drawn is for (host time, ns; 0: not known), and how long one lasts (ns).
    target: u64,
    refresh: u64,
    /// How many refreshes later than that the last ones came, and the middle of them.
    last: VecDeque<u64>,
    later: u64,
    /// What is drawn in this frame (0: nothing that somebody asks about), and what was in the last one that went out.
    tag: u64,
    went: u64,
    /// Which of all frames with something in them that was.
    when: u64,
}
struct State {
    /// The window that is being drawn, and the one that sets the pace: every frame is built for its refreshes.
    of: WindowId,
    paces: WindowId,
    wins: Vec<One>,
    came: VecDeque<(WindowId, u64, u64)>,
    frames: u64,
    /// What was counted last of any window: the way to the screen is as long for the next one until its own frames have come.
    later: u64,
}
/// What finds out what a window would show at its next refresh.
type Follow = Box<dyn Fn() -> Option<u64>>;
thread_local!(static FOLLOWS: RefCell<Vec<(WindowId, Follow)>> = const { RefCell::new(vec![]) });
static S: Mutex<State> = Mutex::new(State { of: WindowId::MAIN, paces: WindowId::MAIN, wins: vec![], came: VecDeque::new(), frames: 0, later: 0 });
/// Frames that the number of refreshes is the middle of; more than `MOST` is no habit but a fault.
const OF: usize = 15;
const MOST: u64 = 3;
/// Frames that nobody has asked about yet.
const KEPT: usize = 64;
/// A window that has shown nothing that somebody asks about for so many of those that did is not the one that is looked at.
const STALE: u64 = 30;

impl State {
    fn one(&self, id: WindowId) -> Option<&One> {
        self.wins.iter().find(|w| w.id == id)
    }
    fn one_mut(&mut self, id: WindowId) -> &mut One {
        let i = self.wins.iter().position(|w| w.id == id).unwrap_or_else(|| {
            self.wins.push(One { id, later: self.later, ..One::default() });
            self.wins.len() - 1
        });
        &mut self.wins[i]
    }
    /// The window in which what is asked about is looked at: the one that sets the pace, where it shows it, else the one that did last.
    fn watched(&self) -> WindowId {
        let shows = |w: &&One| w.when > 0 && self.frames - w.when < STALE;
        self.one(self.paces).filter(shows).or_else(|| self.wins.iter().filter(shows).max_by_key(|w| w.when)).map_or(self.paces, |w| w.id)
    }
}
/// The host time (ns) at which the frame that is being drawn will be on the screen. None: nobody knows (no window, a frame out of turn).
pub fn at() -> Option<u64> {
    stands().map(|s| s.0)
}
/// The same, and how long it will stand there (ns).
pub fn stands() -> Option<(u64, u64)> {
    let s = S.lock();
    s.one(s.of).filter(|w| w.target > 0).map(|w| (w.target + w.later * w.refresh, w.refresh))
}
/// Refreshes in a second, as they come now, of the display on which is looked at what is asked about.
pub fn refresh() -> Option<f64> {
    let s = S.lock();
    s.one(s.watched()).filter(|w| w.refresh > 0).map(|w| 1e9 / w.refresh as f64)
}
/// The window that is being drawn. (A frame is built for the one that sets the pace, with the contents of all of them.)
pub fn window() -> WindowId {
    S.lock().of
}
/// It is the one in which it is looked at what is asked about (`draws`).
pub fn watched() -> bool {
    let s = S.lock();
    s.watched() == s.of
}
/// This is drawn in the frame that is being drawn; when it has come, `take` says so. Not 0.
pub fn draws(tag: u64) {
    let mut s = S.lock();
    let id = s.of;
    s.one_mut(id).tag = tag
}
/// What came to the screen since the last call, and when (host time, ns), in the window in which it is looked at.
pub fn take() -> Vec<(u64, u64)> {
    let mut s = S.lock();
    let of = s.watched();
    s.came.drain(..).filter(|c| c.0 == of).map(|c| (c.1, c.2)).collect()
}
/// What this window shows is found when it is drawn, for its own refresh. `f` says what that would be now (as `draws`): where it is something else than what stands there, the window is drawn again
/// although no frame was built. Said again with every frame that is built.
pub fn follows(id: WindowId, f: impl Fn() -> Option<u64> + 'static) {
    FOLLOWS.with_borrow_mut(|v| {
        v.retain(|x| x.0 != id);
        v.push((id, Box::new(f)))
    })
}
/// (the shell) A window that `follows` would show something else at its next refresh, `refresh`, than it does now.
#[doc(hidden)]
pub fn news(id: WindowId, refresh: Option<(f64, f64)>) -> bool {
    let was = of(id);
    if let Some((at, lasts)) = refresh {
        begins(at, lasts)
    }
    let now = FOLLOWS.with_borrow(|v| v.iter().find(|x| x.0 == id).and_then(|x| (x.1)()));
    ends();
    of(was);
    now.is_some_and(|n| S.lock().one(id).is_some_and(|w| w.went != n))
}
/// (the shell) What follows is about this window. Answers about which it was before.
#[doc(hidden)]
pub fn of(id: WindowId) -> WindowId {
    std::mem::replace(&mut S.lock().of, id)
}
/// (the shell) This window sets the pace from now on.
#[doc(hidden)]
pub fn paces(id: WindowId) {
    S.lock().paces = id
}
/// (the shell) There is no such window any more.
#[doc(hidden)]
pub fn closed(id: WindowId) {
    FOLLOWS.with_borrow_mut(|v| v.retain(|x| x.0 != id));
    let mut s = S.lock();
    s.wins.retain(|w| w.id != id);
    let s = &mut *s;
    for w in [&mut s.paces, &mut s.of] {
        if *w == id {
            *w = WindowId::MAIN
        }
    }
}
/// (the shell) A frame is drawn for the refresh at `target`; one lasts `refresh` (host time, s).
#[doc(hidden)]
pub fn begins(target: f64, refresh: f64) {
    if target > 0.0 && refresh > 0.001 && refresh < 0.2 {
        let mut s = S.lock();
        let id = s.of;
        let w = s.one_mut(id);
        (w.target, w.refresh) = ((target * 1e9) as u64, (refresh * 1e9) as u64)
    }
}
/// (the shell) It is drawn.
#[doc(hidden)]
pub fn ends() {
    let mut s = S.lock();
    let id = s.of;
    if let Some(w) = s.wins.iter_mut().find(|w| w.id == id) {
        w.target = 0
    }
}
/// (the shell) What is in the frame that goes out now, if somebody asks about it.
#[doc(hidden)]
pub fn goes() -> Option<Drawn> {
    let mut s = S.lock();
    let of = s.of;
    let n = s.frames + 1;
    let w = s.wins.iter_mut().find(|w| w.id == of)?;
    let tag = std::mem::take(&mut w.tag);
    if tag == 0 {
        return None;
    }
    (w.went, w.when) = (tag, n);
    let d = Drawn { of, tag, target: w.target, refresh: w.refresh };
    s.frames = n;
    Some(d)
}
/// (the shell) The next refresh of a display at `now`, of which the last that was told was at `target` (host time, s).
#[doc(hidden)]
pub fn next(target: f64, refresh: f64, now: f64) -> f64 {
    if refresh > 0.0 && target <= now { target + (((now - target) / refresh).floor() + 1.0) * refresh } else { target }
}
/// (the shell) A window is drawn for its next refresh, `refresh` (as `begins`), also where another one sets the pace; what it shows is found while it is. Answers what goes out with it.
#[doc(hidden)]
pub fn showing<R>(id: WindowId, refresh: Option<(f64, f64)>, f: impl FnOnce() -> R) -> (R, Option<Drawn>) {
    let was = of(id);
    let told = S.lock().one(id).is_some_and(|w| w.target > 0);
    if let Some((at, lasts)) = refresh.filter(|_| !told) {
        begins(at, lasts)
    }
    let r = f();
    let d = goes();
    if !told {
        ends()
    }
    of(was);
    (r, d)
}
/// (the shell) It came at this moment (host time, s; 0: never).
#[doc(hidden)]
pub fn came(d: Drawn, at: f64) {
    if at <= 0.0 {
        return;
    }
    let host = (at * 1e9) as u64;
    let mut s = S.lock();
    if s.came.len() >= KEPT {
        s.came.pop_front();
    }
    s.came.push_back((d.of, d.tag, host));
    let s = &mut *s;
    if d.target > 0 && d.refresh > 0 {
        let n = ((host as f64 - d.target as f64) / d.refresh as f64).round().max(0.0) as u64;
        // (the window may have gone meanwhile)
        if n <= MOST
            && let Some(w) = s.wins.iter_mut().find(|w| w.id == d.of)
        {
            if w.last.len() >= OF {
                w.last.pop_front();
            }
            w.last.push_back(n);
            let mut v: Vec<u64> = w.last.iter().copied().collect();
            v.sort_unstable();
            w.later = v[v.len() / 2];
            s.later = w.later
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

        // a second window, over the main one, whose frames come two refreshes of its own display later; what was counted of the main one is the first guess
        for i in 0..20 {
            frame(2000 + i, 1.0);
        }
        take();
        let (w, q) = (WindowId(7), 1.0 / 120.0);
        paces(w);
        of(w);
        begins(300.0, q);
        assert_eq!(stands(), Some((300_000_000_000 + 8_333_333, 8_333_333)), "as it was for those before it");
        for i in 0..9u64 {
            begins(301.0 + i as f64 * q, q);
            draws(5000 + i);
            came(goes().unwrap(), 301.0 + (i + 2) as f64 * q)
        }
        begins(302.0, q);
        assert_eq!(stands(), Some((302_000_000_000 + 2 * 8_333_333, 8_333_333)));
        ends();
        assert!((refresh().unwrap() - 120.0).abs() < 0.1 && watched() && window() == w, "it is looked at there");
        assert_eq!(take().len(), 9);
        // the main window is drawn beside it, without anything that is asked about, then with: what is told is of the one that sets the pace
        let shown = |id: WindowId, at: f64, tag: u64| {
            let (said, goes) = showing(id, Some((at, r)), || {
                draws(tag);
                at_ms()
            });
            assert!(window() == w && stands().is_none(), "as before");
            if let Some(d) = goes {
                came(d, at + r)
            }
            said
        };
        fn at_ms() -> f64 {
            at().unwrap() as f64 * 1e-6
        }
        assert!(showing(WindowId::MAIN, Some((303.0, r)), || ()).1.is_none());
        assert!((shown(WindowId::MAIN, 303.0, 1) - 303_000.0 - 1e3 * r).abs() < 0.01, "of its own display: one refresh of 60 later");
        assert!(take().is_empty());
        paces(WindowId::MAIN);
        shown(WindowId::MAIN, 304.0, 2);
        assert!(take().len() == 1 && (refresh().unwrap() - 60.0).abs() < 0.01);
        // what it follows
        let what = std::rc::Rc::new(std::cell::Cell::new(5008));
        let x = what.clone();
        follows(w, move || stands().map(|_| x.get()));
        assert!(!news(w, Some((305.0, q))), "that stands there");
        what.set(5009);
        assert!(news(w, Some((305.0, q))) && stands().is_none());
        closed(w);
        assert!(!news(w, Some((305.0, q))) && window() == WindowId::MAIN);
        // between two refreshes it is the next one
        assert_eq!((next(10.0, 0.5, 9.9), next(10.0, 0.5, 10.0), next(10.0, 0.5, 11.2)), (10.0, 10.5, 11.5));
    }
}
