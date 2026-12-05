//! Panics and errors on purpose. A place that must survive one names itself; a test arms it and looks at what happens afterwards. Unarmed it is
//! one load of a flag.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static ANY: AtomicBool = AtomicBool::new(false);
static ARMED: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());

/// The next `times` passes of `place` panic.
pub fn arm(place: &str, times: u32) {
    let mut g = ARMED.lock().unwrap_or_else(|e| e.into_inner());
    g.insert(place.into(), times);
    drop(g);
    noticed()
}
/// How many of them are still to come.
pub fn left(place: &str) -> u32 {
    ARMED.lock().unwrap_or_else(|e| e.into_inner()).get(place).copied().unwrap_or(0)
}
#[inline]
pub fn point(place: &str) {
    if ANY.load(Ordering::Relaxed) {
        hit(place)
    }
}
/// Something is armed: names are only made then.
#[inline]
pub fn any() -> bool {
    ANY.load(Ordering::Relaxed)
}
/// This pass of `place` is to go wrong in the way that is usual there.
#[inline]
pub fn take(place: &str) -> bool {
    ANY.load(Ordering::Relaxed) && taken(place)
}
#[cold]
fn taken(place: &str) -> bool {
    let mut g = ARMED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(n) = g.get_mut(place).filter(|n| **n > 0) else { return false };
    *n -= 1;
    drop(g);
    noticed();
    true
}
#[cold]
fn hit(place: &str) {
    if taken(place) {
        panic!("fault in {place}")
    }
}
/// A moment of something that has to survive a death of the process at any moment: a name that tests look for.
#[inline]
pub fn step(what: &'static str) {
    if ANY.load(Ordering::Relaxed) {
        stepped(what)
    }
}
/// How many steps are left until the process ends (0 = it lives), and the steps that a test listens to.
static DEATH: Mutex<(u64, Option<Vec<&'static str>>)> = Mutex::new((0, None));
type Meanwhile = (&'static str, Box<dyn FnMut() -> bool + Send>);
static MEANWHILE: Mutex<Vec<Meanwhile>> = Mutex::new(vec![]);
/// Somebody else does something at the next `what`: `f` runs there, until it says that this was the one.
pub fn meanwhile(what: &'static str, f: impl FnMut() -> bool + Send + 'static) {
    MEANWHILE.lock().unwrap_or_else(|e| e.into_inner()).push((what, Box::new(f)));
    noticed()
}
#[cold]
fn stepped(what: &'static str) {
    let others = || MEANWHILE.lock().unwrap_or_else(|e| e.into_inner());
    // (what they do has steps of its own)
    let mut now: Vec<Meanwhile> = others().extract_if(.., |m| m.0 == what).collect();
    if !now.is_empty() {
        now.retain_mut(|m| !m.1());
        others().append(&mut now);
        noticed()
    }
    let mut g = DEATH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = &mut g.1 {
        v.push(what)
    }
    if g.0 > 0 {
        g.0 -= 1;
        if g.0 == 0 {
            crate::sys::die()
        }
    }
}
/// The process is killed (SIGKILL: nothing of it runs any more) at the n-th step from now. For processes that a test made for that.
pub fn die_at(n: u64) {
    DEATH.lock().unwrap_or_else(|e| e.into_inner()).0 = n;
    noticed()
}
/// Begins to note steps, or ends it and returns them.
pub fn listen(on: bool) -> Vec<&'static str> {
    let v = std::mem::replace(&mut DEATH.lock().unwrap_or_else(|e| e.into_inner()).1, on.then(Vec::new));
    noticed();
    v.unwrap_or_default()
}
fn noticed() {
    let g = DEATH.lock().unwrap_or_else(|e| e.into_inner());
    let armed = ARMED.lock().unwrap_or_else(|e| e.into_inner()).values().any(|n| *n > 0);
    let others = !MEANWHILE.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
    ANY.store(armed || others || g.0 > 0 || g.1.is_some(), Ordering::Release);
}
#[cfg(test)]
mod tests {
    #[test]
    fn an_armed_place_panics_as_often_as_asked() {
        let hits = || std::panic::catch_unwind(|| super::point("here")).is_err();
        assert!(!hits());
        super::arm("here", 2);
        super::point("there");
        assert_eq!((hits(), super::left("here"), hits(), hits()), (true, 1, true, false));
    }
}
