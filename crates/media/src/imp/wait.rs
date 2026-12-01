//! Completion of frame requests: needs (answered for certain, unless whoever asked gives up) and callbacks (droppable).
use super::exec;
use crate::{Ask, Fault, FrameRef, MediaError, VideoSource};
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};

pub type Answer = std::result::Result<FrameRef, MediaError>;
/// Frames somebody waits for together.
#[derive(Default)]
struct Batch {
    m: Mutex<(Vec<Option<Answer>>, usize)>,
    cv: Condvar,
    /// Nobody waits any more.
    over: AtomicBool,
}
/// The place of one frame in a batch. Dropping it unanswered is an answer too, so that nobody waits for ever.
pub struct Ticket {
    b: Option<Arc<Batch>>,
    k: usize,
    map: Option<Box<dyn FnOnce(FrameRef) -> FrameRef + Send>>,
}
impl Ticket {
    pub fn answer(mut self, r: Result<FrameRef>) {
        self.put(r.map_err(MediaError::from_error))
    }
    /// The frame goes through `f` before whoever waits gets it (sources that dress the frames of another one).
    pub fn map(mut self, f: impl FnOnce(FrameRef) -> FrameRef + Send + 'static) -> Ticket {
        self.map = Some(match self.map.take() {
            Some(then) => Box::new(move |x| then(f(x))),
            None => Box::new(f),
        });
        self
    }
    /// Somebody still waits for it.
    pub fn alive(&self) -> bool {
        self.b.as_ref().is_some_and(|b| !b.over.load(Relaxed))
    }
    fn put(&mut self, r: Answer) {
        let Some(b) = self.b.take() else { return };
        let r = match self.map.take() {
            Some(f) if !b.over.load(Relaxed) => r.map(f),
            _ => r,
        };
        let mut g = b.m.lock();
        if let Some(s @ None) = g.0.get_mut(self.k) {
            *s = Some(r);
            g.1 -= 1;
        }
        b.cv.notify_all();
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.put(Err(MediaError::cancelled("the request was lost")))
    }
}
/// See `pn_media::need`.
pub fn need(list: &[(Arc<dyn VideoSource>, i64)], ask: &Ask) -> Vec<Result<FrameRef>> {
    collect(list.len(), ask, |k, t| list[k].0.want(list[k].1, ask.prio, t))
}
/// Hands out `n` tickets and waits for the answers.
pub fn collect(n: usize, ask: &Ask, mut submit: impl FnMut(usize, Ticket)) -> Vec<Result<FrameRef>> {
    let b = Arc::new(Batch { m: Mutex::new((vec![None; n], n)), ..Default::default() });
    for k in 0..n {
        submit(k, Ticket { b: Some(b.clone()), k, map: None })
    }
    let end = Instant::now() + ask.limit;
    let mut g = b.m.lock();
    let why = loop {
        if g.1 == 0 {
            break None;
        }
        if ask.stop.is_some_and(|s| parking_lot::MutexGuard::unlocked(&mut g, s)) {
            break Some(MediaError::cancelled("no longer wanted"));
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() && g.1 > 0 {
            break Some(MediaError::new(Fault::Late, format!("no answer within {:.0} s", ask.limit.as_secs_f64())));
        }
        let nap = if ask.stop.is_some() { left.min(Duration::from_millis(10)) } else { left };
        b.cv.wait_for(&mut g, nap);
    };
    b.over.store(true, Relaxed);
    let all = std::mem::take(&mut g.0);
    g.1 = 0;
    all.into_iter()
        .map(|r| r.unwrap_or_else(|| Err(why.clone().unwrap_or_else(|| MediaError::cancelled("the request was lost")))).map_err(Into::into))
        .collect()
}
pub type Done = Box<dyn FnOnce(Result<FrameRef>) + Send>;
pub enum Waiter {
    Need(Ticket),
    Show(Done),
}
impl Waiter {
    /// Must be answered: no queue limit touches it.
    pub fn needs(&self) -> bool {
        matches!(self, Waiter::Need(t) if t.alive())
    }
    /// Nobody is there to hear the answer.
    pub fn dead(&self) -> bool {
        matches!(self, Waiter::Need(t) if !t.alive())
    }
}
/// Deliver a result to everyone waiting. Callbacks run on media threads, never on the caller's.
pub fn finish(w: Vec<Waiter>, r: Answer) {
    for w in w {
        let r = r.clone();
        match w {
            Waiter::Need(mut t) => t.put(r),
            Waiter::Show(f) => exec::run(move || f(r.map_err(Into::into))),
        }
    }
}
pub fn cancelled(why: &str) -> Answer {
    Err(MediaError::cancelled(why))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nobody_waits_for_ever() {
        // dropped tickets
        let r = collect(2, &Ask::default(), |_, t| drop(t));
        assert!(r.iter().all(|r| MediaError::of(r.as_ref().err().unwrap()) == Some(Fault::Cancelled)));
        // a deadline
        let mut kept = vec![];
        let t = Instant::now();
        let r = collect(3, &Ask { limit: Duration::from_millis(50), ..Ask::default() }, |_, t| kept.push(t));
        assert!(r.iter().all(|r| MediaError::of(r.as_ref().err().unwrap()) == Some(Fault::Late)) && t.elapsed() < Duration::from_secs(2));
        // whoever answers later finds that nobody is there
        assert!(kept.iter().all(|t| !t.alive()));
        kept.into_iter().for_each(|t| t.answer(Err(anyhow!("late"))));
        // giving up
        let stop = || true;
        let mut kept = vec![];
        let r = collect(1, &Ask { stop: Some(&stop), ..Ask::default() }, |_, t| kept.push(t));
        assert_eq!(MediaError::of(r[0].as_ref().err().unwrap()), Some(Fault::Cancelled));
        assert!(collect(0, &Ask::default(), |_, _| {}).is_empty());
    }
}
