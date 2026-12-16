//! The process tells macOS that it works for somebody, as long as anybody holds a `Working`: App Nap leaves it alone then. An app that is not in front, shows
//! nothing new and has no such activity is napped: "priority reduction", "timer throttling" and "I/O throttling" (Apple, Energy Efficiency Guide for Mac Apps,
//! App Nap); "denoting user-initiated work prevents the system from ... putting your app in App Nap" (the same, Prioritize Work at the App Level), and what is
//! done synchronously inside an event callback on the main thread needs no activity (NSProcessInfo.h). Calls of programs are served on threads of their own:
//! they hold one (0.18.0: a picture took 49 to 55 s and a save 70 s while the window, which held the only activity, drew nothing).
//!
//! One activity for the whole process (NSActivityUserInitiatedAllowingIdleSystemSleep: the Mac may still sleep when nobody uses it), begun by the first holder
//! and ended by the last, on whatever thread that is.
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::sync::{Mutex, PoisonError};

/// NSProcessInfo.h: `NSActivityUserInitiated & ~NSActivityIdleSystemSleepDisabled`, with `NSActivityUserInitiated = 0x00FFFFFF | (1 << 20)`.
const ALLOWING_IDLE_SLEEP: u64 = 0x00FF_FFFF & !(1 << 20);

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

/// The activity of the process; Retained is not Send, the object of NSProcessInfo may be ended on any thread.
struct Token(Retained<AnyObject>);
// SAFETY: the token is only handed back to NSProcessInfo, which takes it on any thread (its own example ends it on another queue).
unsafe impl Send for Token {}

static HELD: Mutex<(usize, Option<Token>)> = Mutex::new((0, None));

/// While it lives, the process is not napped.
#[must_use]
pub struct Working(());
/// The process works for somebody from now on, until what is returned is dropped.
pub fn working() -> Working {
    let mut g = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    g.0 += 1;
    if g.0 == 1 && g.1.is_none() {
        g.1 = begin()
    }
    Working(())
}
impl Drop for Working {
    fn drop(&mut self) {
        let mut g = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        g.0 -= 1;
        if g.0 == 0 {
            if let Some(t) = g.1.take() {
                end(t)
            }
        }
    }
}
/// How many hold it, and whether the system was told.
pub fn working_now() -> (usize, bool) {
    let g = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    (g.0, g.1.is_some())
}
fn begin() -> Option<Token> {
    let reason = super::cf::string("Pounce works for a program or an agent");
    autoreleasepool(|_| {
        // SAFETY: NSProcessInfo is in Foundation, which is linked; the reason is a CFString, which is an NSString (toll-free bridged), and lives through the call;
        // the options are an NSActivityOptions (uint64_t). The method answers an object that is retained here.
        unsafe {
            let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
            let t: Option<Retained<AnyObject>> = msg_send![info, beginActivityWithOptions: ALLOWING_IDLE_SLEEP, reason: reason.0 as *const AnyObject];
            t.map(Token)
        }
    })
}
fn end(t: Token) {
    autoreleasepool(|_| {
        // SAFETY: the object came from beginActivityWithOptions:reason: of the same NSProcessInfo.
        unsafe {
            let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
            let _: () = msg_send![info, endActivity: &*t.0];
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The system is told while anybody holds it, from any thread, and no longer when the last one lets go.
    #[test]
    fn the_activity_lasts_as_long_as_somebody_holds_it() {
        let (n, _) = working_now();
        let a = working();
        assert_eq!(working_now(), (n + 1, true), "the system was not told");
        let b = std::thread::spawn(working).join().unwrap();
        assert_eq!(working_now().0, n + 2);
        drop(a);
        assert_eq!(working_now(), (n + 1, true), "ended while somebody still holds it");
        std::thread::spawn(move || drop(b)).join().unwrap();
        if n == 0 {
            assert_eq!(working_now(), (0, false), "not ended when the last let go");
        }
    }
}
