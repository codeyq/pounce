//! Locks with an order. A thread that holds a lock takes only locks of a higher rank; debug builds check it on every `lock`, so that a wrong
//! order fails the first time it is run and not the first time two threads meet in it (Q-038). Locks of the same rank are never nested: the
//! two playbacks that share one sound have the same ranks.
use parking_lot::{Mutex, MutexGuard};
use std::cell::Cell;
use std::ops::{Deref, DerefMut};

thread_local!(static HELD: Cell<u128> = const { Cell::new(0) });
/// Lowest to highest. What calls out (a clock, another playback, a listener) is called with nothing held, except `MasterClock::position`, which
/// is asked under `TRANSPORT` and may take `SOUND`.
pub const SIDES: u32 = 10;
pub const TRANSPORT: u32 = 20;
pub const PROGRAM: u32 = 30;
pub const FRAMING: u32 = 35;
/// Who is heard changes hands, and the player is told.
pub const TURN: u32 = 45;
pub const SOUND: u32 = 50;
pub const DEVICE: u32 = 55;
pub const QUEUE: u32 = 60;
pub const WINDOW: u32 = 70;
pub const WAKE: u32 = 80;
pub const FAILED: u32 = 90;

#[derive(Default)]
pub struct Ranked<const R: u32, T>(Mutex<T>);
pub struct Held<'a, const R: u32, T>(MutexGuard<'a, T>);
impl<const R: u32, T> Ranked<R, T> {
    pub fn new(v: T) -> Self {
        Ranked(Mutex::new(v))
    }
    #[track_caller]
    pub fn lock(&self) -> Held<'_, R, T> {
        if cfg!(debug_assertions) {
            let h = HELD.get();
            assert!(h >> R == 0, "lock {R} is taken while lock {} is held", 127 - h.leading_zeros());
            HELD.set(h | 1 << R);
        }
        Held(self.0.lock())
    }
    /// For what must not wait for a thread that holds the lock and may have lost the processor.
    #[track_caller]
    pub fn try_lock(&self) -> Option<Held<'_, R, T>> {
        let g = self.0.try_lock()?;
        if cfg!(debug_assertions) {
            let h = HELD.get();
            assert!(h >> R == 0, "lock {R} is taken while lock {} is held", 127 - h.leading_zeros());
            HELD.set(h | 1 << R);
        }
        Some(Held(g))
    }
}
impl<'a, const R: u32, T> Held<'a, R, T> {
    /// For a condition variable.
    pub fn guard(&mut self) -> &mut MutexGuard<'a, T> {
        &mut self.0
    }
}
impl<const R: u32, T> Drop for Held<'_, R, T> {
    fn drop(&mut self) {
        if cfg!(debug_assertions) {
            HELD.set(HELD.get() & !(1 << R));
        }
    }
}
impl<const R: u32, T> Deref for Held<'_, R, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<const R: u32, T> DerefMut for Held<'_, R, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fails(f: impl FnOnce()) -> bool {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err()
    }
    #[test]
    fn a_wrong_order_fails_without_a_second_thread() {
        let (a, b, c) = (Ranked::<1, u8>::new(1), Ranked::<2, u8>::new(2), Ranked::<1, u8>::new(3));
        assert_eq!(*a.lock() + *b.lock(), 3);
        // what is given back can be taken again, in any order
        assert_eq!(*b.lock(), 2);
        assert_eq!(*a.lock(), 1);
        assert!(fails(|| {
            let _b = b.lock();
            let _a = a.lock();
        }));
        assert!(fails(|| {
            let _a = a.lock();
            let _c = c.lock();
        }));
        // unwinding gave everything back
        let (x, y) = (a.lock(), b.lock());
        drop((y, x));
        std::thread::scope(|s| {
            let _b = b.lock();
            s.spawn(|| assert_eq!(*a.lock(), 1));
        });
    }
}
