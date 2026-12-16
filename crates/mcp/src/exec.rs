//! Worker threads: an elastic pool, and the serial lane that runs mutating tools one at a time in arrival order.

use crossbeam_channel::{Sender, bounded};
use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

pub(crate) type Work = Box<dyn FnOnce() + Send>;

/// Threads are created on demand up to `max` and retire after 20 s without work. Handlers may block (long polls, elicitation), so a fixed size would starve.
pub(crate) struct Pool {
    st: Mutex<PoolSt>,
    cv: Condvar,
    max: usize,
}
#[derive(Default)]
struct PoolSt {
    q: VecDeque<Work>,
    idle: usize,
    total: usize,
}
impl Pool {
    pub fn new(max: usize) -> Arc<Pool> {
        Arc::new(Pool { st: Mutex::default(), cv: Condvar::new(), max: max.max(1) })
    }
    pub fn spawn(self: &Arc<Self>, w: Work) {
        let mut st = self.st.lock();
        st.q.push_back(w);
        if st.idle >= st.q.len() {
            self.cv.notify_one();
        } else if st.total < self.max {
            st.total += 1;
            drop(st);
            let pool = self.clone();
            if !spawn("mcp-work", move || pool.run()) {
                let mut st = self.st.lock();
                st.total -= 1;
                // Without any worker the caller has to do it.
                if let Some(w) = st.q.pop_back().filter(|_| st.total == 0) {
                    drop(st);
                    w();
                }
            }
        }
    }
    fn run(&self) {
        let mut st = self.st.lock();
        loop {
            if let Some(w) = st.q.pop_front() {
                drop(st);
                // (served on a thread of its own: macOS does not nap the process while a request is served, whatever the window does)
                let working = pn_base::sys::working();
                let _ = catch_unwind(AssertUnwindSafe(w));
                drop(working);
                st = self.st.lock();
                continue;
            }
            st.idle += 1;
            let timed_out = self.cv.wait_for(&mut st, Duration::from_secs(20)).timed_out();
            st.idle -= 1;
            if timed_out && st.q.is_empty() {
                st.total -= 1;
                return;
            }
        }
    }
}
/// A detached thread; `false` if the system refuses to create one.
pub(crate) fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> bool {
    let body = move || {
        pn_base::sys::set_thread_qos(pn_base::sys::Qos::UserInitiated);
        f()
    };
    let r = std::thread::Builder::new().name(name.into()).spawn(body);
    if let Err(e) = &r {
        pn_base::loge!("mcp", "cannot start thread {name}: {e}");
    }
    r.is_ok()
}

pub(crate) struct Lane {
    pool: Arc<Pool>,
    st: Mutex<LaneSt>,
}
#[derive(Default)]
struct LaneSt {
    busy: bool,
    q: VecDeque<Next>,
}
enum Next {
    Run(Work),
    Wake(Sender<()>),
}
impl Lane {
    pub fn new(pool: Arc<Pool>) -> Lane {
        Lane { pool, st: Mutex::default() }
    }
    /// Runs `w` on the pool when its turn comes. `w` must lead to exactly one `leave`.
    pub fn enter(&self, w: Work) {
        let mut st = self.st.lock();
        if std::mem::replace(&mut st.busy, true) {
            st.q.push_back(Next::Run(w));
        } else {
            drop(st);
            self.pool.spawn(w);
        }
    }
    pub fn leave(&self) {
        let mut st = self.st.lock();
        match st.q.pop_front() {
            Some(Next::Run(w)) => {
                drop(st);
                self.pool.spawn(w);
            }
            Some(Next::Wake(tx)) => _ = tx.send(()),
            None => st.busy = false,
        }
    }
    /// Takes the lane again after `leave`, ahead of everything that is queued.
    pub fn reenter(&self) {
        let (tx, rx) = bounded(1);
        let mut st = self.st.lock();
        if std::mem::replace(&mut st.busy, true) {
            st.q.push_front(Next::Wake(tx));
            drop(st);
            let _ = rx.recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    #[test]
    fn pool_grows_and_survives_panics() {
        let (pool, n) = (Pool::new(8), Arc::new(AtomicUsize::new(0)));
        let t = Instant::now();
        for i in 0..32 {
            let n = n.clone();
            pool.spawn(Box::new(move || {
                std::thread::sleep(Duration::from_millis(20));
                n.fetch_add(1, Ordering::SeqCst);
                assert!(i % 4 != 0, "expected");
            }));
        }
        while n.load(Ordering::SeqCst) < 32 {
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(pool.st.lock().total <= 8);
    }
    #[test]
    fn lane_keeps_order() {
        let pool = Pool::new(8);
        let (lane, seen) = (Arc::new(Lane::new(pool)), Arc::new(Mutex::new(vec![])));
        for i in 0..50 {
            let (l, seen) = (lane.clone(), seen.clone());
            lane.enter(Box::new(move || {
                if i == 10 {
                    l.leave();
                    std::thread::sleep(Duration::from_millis(20));
                    l.reenter();
                }
                seen.lock().push(i);
                l.leave();
            }));
        }
        let t = Instant::now();
        while seen.lock().len() < 50 {
            assert!(t.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut v = seen.lock().clone();
        assert!(v.iter().position(|x| *x == 10).unwrap() >= 10);
        v.retain(|x| *x != 10);
        assert!(v.is_sorted());
    }
    /// A request is served while the process holds its activity: macOS does not nap it then, whatever the window does (b-nap).
    #[test]
    fn a_request_is_served_unnapped() {
        let pool = Pool::new(2);
        let (tx, rx) = std::sync::mpsc::channel();
        pool.spawn(Box::new(move || _ = tx.send(pn_base::sys::working_now())));
        let (n, told) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(n >= 1 && told, "a request was served without the activity of the process");
    }
}
