//! What two threads want at the same time is made once: whoever comes second waits for what is left of it and has the rest of a compiler's time for something
//! else (the preparation at the start and the first frames want the same shaders).
use pn_base::Result;
use parking_lot::{Condvar, Mutex};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Once {
    busy: Mutex<HashSet<u64>>,
    over: Condvar,
}
/// It is over, also when it went wrong.
struct Making<'a>(&'a Once, u64);
impl Drop for Making<'_> {
    fn drop(&mut self) {
        self.0.busy.lock().remove(&self.1);
        self.0.over.notify_all();
    }
}
impl Once {
    /// What `find` knows under a key, else what `make` makes (and puts where `find` looks). `waits` is called before anything takes long.
    pub fn get<T>(&self, key: u64, find: impl Fn() -> Option<T>, waits: impl FnOnce(), make: impl FnOnce() -> Result<T>) -> Result<T> {
        if let Some(x) = find() {
            return Ok(x);
        }
        let mut waits = Some(waits);
        let mut told = || waits.take().map_or((), |w| w());
        let mut busy = self.busy.lock();
        while busy.contains(&key) {
            told();
            self.over.wait(&mut busy);
        }
        // (one that went wrong is tried again by the next)
        if let Some(x) = find() {
            return Ok(x);
        }
        busy.insert(key);
        drop(busy);
        let _making = Making(self, key);
        told();
        make()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    /// Eight threads want one thing: it is made once, all have it, and each that had to wait says so. What goes wrong, also by a panic, is tried again.
    #[test]
    fn it_is_made_once() {
        let (once, there, made, told) = (Arc::new(Once::default()), Arc::new(Mutex::new(None)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let begin = Arc::new(std::sync::Barrier::new(8));
        let t: Vec<_> = (0..8)
            .map(|_| {
                let (once, there, made, told, begin) = (once.clone(), there.clone(), made.clone(), told.clone(), begin.clone());
                std::thread::spawn(move || {
                    begin.wait();
                    let make = || {
                        made.fetch_add(1, SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        *there.lock() = Some(7);
                        Ok(7)
                    };
                    once.get(1, || *there.lock(), || drop(told.fetch_add(1, SeqCst)), make).unwrap()
                })
            })
            .collect();
        assert!(t.into_iter().all(|t| t.join().unwrap() == 7));
        assert_eq!((made.load(SeqCst), told.load(SeqCst)), (1, 8));
        // nothing of another key waits for it, and a failure is over
        let o = once.clone();
        let broken = std::thread::spawn(move || o.get(2, || None::<i32>, || (), || panic!("broken")).is_ok());
        assert!(broken.join().is_err());
        assert!(once.get(2, || None::<i32>, || (), || pn_base::bail!("wrong")).is_err());
        assert_eq!(once.get(2, || None, || (), || Ok(3)).unwrap(), 3);
    }
}
