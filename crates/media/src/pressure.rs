//! How much memory the system has left, as it says it: by itself, when it changes. Pictures that are kept are given back then: the decoded frames by this crate, what is
//! drawn by who listens.
#![allow(unsafe_code)]
use crate::imp;
use dispatch2::{DispatchObject, DispatchQueue, DispatchQueueGlobalPriority, DispatchSource, GlobalQueueIdentifier, _dispatch_source_type_memorypressure};
use parking_lot::Mutex;
use pn_base::*;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::*};

/// 0 normal, 1 little is left, 2 nearly none.
static LEVEL: AtomicU8 = AtomicU8::new(0);
type Told = Box<dyn Fn(u8) -> bool + Send>;
static TOLD: Mutex<Vec<Told>> = Mutex::new(vec![]);

pub fn level() -> u8 {
    LEVEL.load(Relaxed)
}
/// `f` is told of every change, until it answers no.
pub fn on_change(f: impl Fn(u8) -> bool + Send + 'static) {
    TOLD.lock().push(Box::new(f));
    listen()
}
/// For tests, which do not fill the memory of anybody: from now on it is so, whatever the system says; None: what the system says.
#[doc(hidden)]
pub fn pretend(level: Option<u8>) {
    PRETENDED.store(level.is_some(), Release);
    set(level.unwrap_or_else(now))
}
static PRETENDED: AtomicBool = AtomicBool::new(false);
fn set(level: u8) {
    if LEVEL.swap(level, AcqRel) == level {
        return;
    }
    if level > 0 { logw!("media", "the system has little memory left ({level} of 2)") } else { logi!("media", "the system has memory again") }
    imp::cache_pressure(level);
    // (one after the other, as it is then: none is lost, and the last one is right)
    static SAID: Mutex<u8> = Mutex::new(0);
    let mut said = SAID.lock();
    let level = LEVEL.load(Acquire);
    if std::mem::replace(&mut *said, level) == level {
        return;
    }
    let mut l = std::mem::take(&mut *TOLD.lock());
    l.retain(|f| f(level));
    TOLD.lock().extend(l)
}
/// What the system says now.
fn now() -> u8 {
    let (mut v, mut n) = (0i32, 4usize);
    // SAFETY: integer sysctl read into a 4-byte buffer.
    let r = unsafe { libc::sysctlbyname(c"kern.memorystatus_vm_pressure_level".as_ptr(), (&raw mut v).cast(), &mut n, std::ptr::null_mut(), 0) };
    match v {
        _ if r != 0 => 0,
        4.. => 2,
        2.. => 1,
        _ => 0,
    }
}
extern "C" fn changed(_: *mut std::ffi::c_void) {
    if !PRETENDED.load(Acquire) {
        set(now())
    }
}
/// DISPATCH_MEMORYPRESSURE_NORMAL, _WARN, _CRITICAL (dispatch/source.h).
const ALL: usize = 1 | 2 | 4;
/// For as long as the process lives.
fn listen() {
    static ONE: Once = Once::new();
    ONE.call_once(|| {
        // SAFETY: this type of source takes no handle and these flags; the handler has no context, and the source is never released.
        unsafe {
            let s = DispatchSource::new(&raw const _dispatch_source_type_memorypressure as *mut _, 0, ALL, Some(&DispatchQueue::global_queue(GlobalQueueIdentifier::Priority(DispatchQueueGlobalPriority::Default))));
            s.set_event_handler_f(changed);
            s.resume();
            std::mem::forget(s)
        }
        changed(std::ptr::null_mut())
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn who_listens_is_told_of_changes_until_he_has_enough() {
        let l = std::sync::Arc::new(Mutex::new(vec![]));
        let m = l.clone();
        on_change(move |x| {
            m.lock().push(x);
            m.lock().len() < 3
        });
        pretend(Some(0));
        l.lock().clear();
        for x in [1, 1, 2, 0, 1, 0] {
            pretend(Some(x))
        }
        assert_eq!(*l.lock(), [1, 2, 0]);
        assert_eq!(level(), 0);
        pretend(None)
    }
}
