//! Where the head of who listens on headphones is turned, from headphones that report their motion (CMHeadphoneMotionManager of Core Motion, macOS 14
//! and later): a thread reads it 50 times a second into a cell that the sound reads without a lock. Only the application may ask (it says why in its
//! Info.plist, NSMotionUsageDescription); elsewhere, and where no such headphones are there, it says so and the turn that the person sets is used.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::Duration;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tracking {
    /// Nobody asked for it.
    #[default]
    Off,
    /// Headphones report where the head is.
    On,
    /// No headphones that report their motion are connected.
    NoHeadphones,
    /// The person or a rule of this Mac refuses motion data.
    Denied,
    /// This program is not the application, which says why it wants motion data.
    NotTheApp,
}
/// Yaw, pitch and roll of the head in radians (yaw to the left, pitch up, roll to the right), as bits of f64.
static TURN: [AtomicU64; 3] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static RUNNING: AtomicBool = AtomicBool::new(false);
static STATE: AtomicU64 = AtomicU64::new(0);

/// Where the head is turned, while it is followed; else nothing.
pub fn turn() -> Option<[f64; 3]> {
    (state() == Tracking::On).then(|| [0, 1, 2].map(|i| f64::from_bits(TURN[i].load(Acquire))))
}
pub fn state() -> Tracking {
    match STATE.load(Acquire) {
        1 => Tracking::On,
        2 => Tracking::NoHeadphones,
        3 => Tracking::Denied,
        4 => Tracking::NotTheApp,
        _ => Tracking::Off,
    }
}
fn set(t: Tracking) {
    STATE.store(
        match t {
            Tracking::Off => 0,
            Tracking::On => 1,
            Tracking::NoHeadphones => 2,
            Tracking::Denied => 3,
            Tracking::NotTheApp => 4,
        },
        Release,
    )
}
#[link(name = "CoreMotion", kind = "framework")]
unsafe extern "C" {}
fn says_why() -> bool {
    use objc2_core_foundation::{CFBundle, CFString};
    let key = CFString::from_static_str("NSMotionUsageDescription");
    CFBundle::main_bundle().is_some_and(|b| b.value_for_info_dictionary_key(Some(&key)).is_some())
}
/// Follows the head, or stops; what comes of it is `state`.
pub fn follow(on: bool) -> Tracking {
    if !on {
        RUNNING.store(false, Release);
        set(Tracking::Off);
        return Tracking::Off;
    }
    if RUNNING.load(Acquire) {
        return state();
    }
    // macOS ends a program that asks without saying why: only the application asks
    let Some(class) = objc2::runtime::AnyClass::get(c"CMHeadphoneMotionManager").filter(|_| says_why()) else {
        set(Tracking::NotTheApp);
        return Tracking::NotTheApp;
    };
    // SAFETY: a class method without arguments that returns an NSInteger (CMAuthorizationStatus: 2 restricted, 1 denied).
    let allowed: isize = unsafe { objc2::msg_send![class, authorizationStatus] };
    if allowed == 1 || allowed == 2 {
        set(Tracking::Denied);
        return Tracking::Denied;
    }
    RUNNING.store(true, Release);
    let r = std::thread::Builder::new().name("head".into()).spawn(move || {
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        // SAFETY: alloc and init of an NSObject subclass; the manager lives as long as this thread.
        let m: Option<Retained<AnyObject>> = unsafe { objc2::msg_send![class, new] };
        let Some(m) = m else {
            set(Tracking::NoHeadphones);
            RUNNING.store(false, Release);
            return;
        };
        // SAFETY: BOOL properties and a method without arguments of the manager.
        let available: bool = unsafe { objc2::msg_send![&*m, isDeviceMotionAvailable] };
        if !available {
            set(Tracking::NoHeadphones);
            RUNNING.store(false, Release);
            return;
        }
        let () = unsafe { objc2::msg_send![&*m, startDeviceMotionUpdates] };
        while RUNNING.load(Acquire) {
            // SAFETY: the last motion (or nil) and its attitude, whose angles are doubles.
            let motion: Option<Retained<AnyObject>> = unsafe { objc2::msg_send![&*m, deviceMotion] };
            match motion {
                Some(d) => {
                    let a: Option<Retained<AnyObject>> = unsafe { objc2::msg_send![&*d, attitude] };
                    if let Some(a) = a {
                        let (y, p, r): (f64, f64, f64) =
                            unsafe { (objc2::msg_send![&*a, yaw], objc2::msg_send![&*a, pitch], objc2::msg_send![&*a, roll]) };
                        for (k, v) in [y, p, r].into_iter().enumerate() {
                            TURN[k].store(v.to_bits(), Release)
                        }
                        set(Tracking::On);
                    }
                }
                None => {
                    let connected: bool = unsafe { objc2::msg_send![&*m, isDeviceMotionActive] };
                    if !connected {
                        set(Tracking::NoHeadphones)
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let () = unsafe { objc2::msg_send![&*m, stopDeviceMotionUpdates] };
    });
    if r.is_err() {
        RUNNING.store(false, Release);
        set(Tracking::Off);
    }
    state()
}

#[cfg(test)]
mod tests {
    /// A program that is not the application never asks (macOS would end it), and says why; it is off again when asked.
    #[test]
    fn only_the_application_asks() {
        assert_eq!(super::follow(true), super::Tracking::NotTheApp);
        assert_eq!(super::turn(), None);
        assert_eq!(super::follow(false), super::Tracking::Off);
    }
}
