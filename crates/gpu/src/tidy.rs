//! Gives GPU memory that nobody used for a while back to the system. One thread, asleep for good while there is nothing to give back, so no
//! frame loop and no job has to remember it.
use crate::*;
use parking_lot::Condvar;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Seconds a pooled resource stays unused before it is freed. Long enough for a pause in a drag, short enough for a closed panel.
pub const IDLE: f32 = 3.0;
static WORK: AtomicBool = AtomicBool::new(false);
static LOCK: Mutex<()> = Mutex::new(());
static WAKE: Condvar = Condvar::new();

/// Something became idle.
pub(crate) fn poke() {
    static START: Once = Once::new();
    if WORK.swap(true, Ordering::AcqRel) {
        return;
    }
    START.call_once(|| {
        sys::spawn("gpu.tidy", sys::Qos::Utility, run);
    });
    let _l = LOCK.lock();
    WAKE.notify_one();
}
fn run() {
    loop {
        {
            let mut l = LOCK.lock();
            while !WORK.load(Ordering::Acquire) {
                WAKE.wait(&mut l)
            }
        }
        loop {
            std::thread::sleep(Duration::from_secs(1));
            WORK.store(false, Ordering::Release);
            if !autorelease(|| gpu().trim(IDLE)) {
                break;
            }
        }
    }
}
