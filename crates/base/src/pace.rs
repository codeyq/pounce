//! How fast background work may go. Whoever works in the background, in whatever crate, calls `breathe` between two pieces; the engine's scheduler
//! (pn_engine::background) says what is allowed, from what the person is doing and how the machine is. This is for those who work for no engine in particular
//! (sound that is conformed): work of an engine asks its own scheduler.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU8, Ordering::*};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Kinds of background work, most wanted first.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Conforming sound, waveforms: what is played next may need it.
    Sound,
    /// Something a person or an agent asked for and waits for.
    Analysis,
    /// Proxies and optimised media.
    Proxies,
    /// Kept pictures.
    Cache,
}
impl Class {
    pub const ALL: [Class; 4] = [Class::Sound, Class::Analysis, Class::Proxies, Class::Cache];
    pub fn id(self) -> &'static str {
        ["sound", "analysis", "proxies", "cache"][self as usize]
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    #[default]
    Free,
    /// About a third of the time.
    Gentle,
    /// Waits.
    Hold,
}
struct State {
    pace: [AtomicU8; 4],
    /// What each scheduler says: the slowest counts (a process may have several engines).
    m: Mutex<BTreeMap<(u64, u8), u8>>,
    cv: Condvar,
}
static STATE: State = State { pace: [const { AtomicU8::new(0) }; 4], m: Mutex::new(BTreeMap::new()), cv: Condvar::new() };

/// What scheduler `who` allows; `Free` is the same as no word from it.
pub fn set(who: u64, c: Class, p: Pace) {
    let mut g = STATE.m.lock().unwrap_or_else(|e| e.into_inner());
    if p == Pace::Free {
        g.remove(&(who, c as u8));
    } else {
        g.insert((who, c as u8), p as u8);
    }
    let all = g.iter().filter(|x| x.0.1 == c as u8).map(|x| *x.1).max().unwrap_or(0);
    if STATE.pace[c as usize].swap(all, AcqRel) != all {
        STATE.cv.notify_all()
    }
}
pub fn get(c: Class) -> Pace {
    match STATE.pace[c as usize].load(Acquire) {
        0 => Pace::Free,
        1 => Pace::Gentle,
        _ => Pace::Hold,
    }
}
/// Between two pieces of work: waits as long as work of this kind has to, until `stop` says that nobody wants it any more.
pub fn breathe(c: Class, stop: &dyn Fn() -> bool) {
    breathe_after(c, Duration::from_millis(20), stop)
}
/// The same after a piece that took `work`.
pub fn breathe_after(c: Class, work: Duration, stop: &dyn Fn() -> bool) {
    breathe_by(&|| get(c), work, stop)
}
/// What somebody asks `breathe_by` about has changed.
pub fn changed() {
    let _g = STATE.m.lock().unwrap_or_else(|e| e.into_inner());
    STATE.cv.notify_all()
}
/// The same for work that somebody else says the pace of.
pub fn breathe_by(now: &dyn Fn() -> Pace, work: Duration, stop: &dyn Fn() -> bool) {
    let rest = Instant::now() + rest_of(work);
    loop {
        match now() {
            Pace::Free => return,
            Pace::Gentle if Instant::now() >= rest => return,
            _ => {}
        }
        if stop() {
            return;
        }
        let g = STATE.m.lock().unwrap_or_else(|e| e.into_inner());
        // `stop` has nobody who tells: it is asked now and again; but whoever goes gently waits no longer than that
        let look = match now() {
            Pace::Gentle => rest.saturating_duration_since(Instant::now()).clamp(Duration::from_micros(200), LOOK),
            _ => LOOK,
        };
        let _ = STATE.cv.wait_timeout(g, look);
    }
}
const LOOK: Duration = Duration::from_millis(50);
/// Two thirds of the time are left to others, whatever the size of the pieces.
fn rest_of(work: Duration) -> Duration {
    (work * 2).min(Duration::from_millis(500))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    #[test]
    fn small_pieces_rest_little() {
        assert_eq!(rest_of(Duration::from_millis(3)), Duration::from_millis(6));
        assert_eq!(rest_of(Duration::from_secs(9)), Duration::from_millis(500));
        // of eight tries the shortest, as others use this machine too: a rest of 2 ms is not one of 50
        let c = Class::Sound;
        set(7, c, Pace::Gentle);
        let one = || {
            let t = Instant::now();
            breathe_after(c, Duration::from_millis(1), &|| false);
            t.elapsed()
        };
        let least = (0..8).map(|_| one()).min().unwrap();
        set(7, c, Pace::Free);
        assert!((Duration::from_millis(2)..Duration::from_millis(25)).contains(&least), "{least:?}");
    }
    #[test]
    fn work_waits_until_it_may_go_on() {
        // the only test that changes the pace of this kind
        let c = Class::Cache;
        breathe(c, &|| false);
        set(1, c, Pace::Hold);
        static WENT: AtomicBool = AtomicBool::new(false);
        let t = std::thread::spawn(move || {
            breathe(c, &|| false);
            WENT.store(true, SeqCst)
        });
        std::thread::sleep(Duration::from_millis(80));
        assert!(!WENT.load(SeqCst));
        let t0 = Instant::now();
        // another scheduler has nothing against it: that does not count
        set(2, c, Pace::Free);
        assert_eq!(get(c), Pace::Hold);
        set(1, c, Pace::Free);
        t.join().unwrap();
        assert!(WENT.load(SeqCst) && t0.elapsed() < Duration::from_secs(5));
        // who is not wanted any more does not wait
        set(1, c, Pace::Hold);
        breathe(c, &|| true);
        // gently: twice as much rest as work
        set(2, c, Pace::Gentle);
        set(1, c, Pace::Free);
        let t0 = Instant::now();
        breathe_after(c, Duration::from_millis(30), &|| false);
        assert!(t0.elapsed() >= Duration::from_millis(59));
        set(2, c, Pace::Free);
        assert_eq!(get(c), Pace::Free);
    }
}
