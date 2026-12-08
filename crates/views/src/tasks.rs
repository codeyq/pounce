//! Background work of the interface: started anywhere, shown in the bottom bar, cancellable, never in the way (G-80, G-83).
use parking_lot::Mutex;
use pn_ui::prelude::Waker;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum TaskState {
    Running,
    Done,
    Failed(String),
    Cancelled,
}
struct Inner {
    id: u64,
    name: String,
    icon: &'static str,
    /// f32 bits; negative = total unknown.
    progress: AtomicU32,
    cancel: AtomicBool,
    note: Mutex<String>,
    state: Mutex<(TaskState, Instant)>,
    started: Instant,
    waker: Waker,
}
/// One piece of background work. Clones are the same task; dropping the last one that still runs marks it done.
#[derive(Clone)]
pub struct Task(Arc<Inner>);
impl Task {
    pub fn progress(&self, p: f32, note: &str) {
        self.0.progress.store(p.to_bits(), Relaxed);
        if !note.is_empty() {
            *self.0.note.lock() = note.into();
        }
        self.0.waker.wake();
    }
    pub fn cancelled(&self) -> bool {
        self.0.cancel.load(Relaxed)
    }
    pub fn cancel(&self) {
        self.0.cancel.store(true, Relaxed);
        self.0.waker.wake();
    }
    pub fn finish(&self, r: Result<(), String>) {
        let s = match r {
            _ if self.cancelled() => TaskState::Cancelled,
            Ok(()) => TaskState::Done,
            Err(e) => TaskState::Failed(e),
        };
        *self.0.state.lock() = (s, Instant::now());
        self.0.waker.wake();
    }
    pub fn id(&self) -> u64 {
        self.0.id
    }
    pub fn name(&self) -> &str {
        &self.0.name
    }
    pub fn icon(&self) -> &'static str {
        self.0.icon
    }
    pub fn note(&self) -> String {
        self.0.note.lock().clone()
    }
    /// 0..1, None while the total is unknown.
    pub fn fraction(&self) -> Option<f32> {
        Some(f32::from_bits(self.0.progress.load(Relaxed))).filter(|p| *p >= 0.0)
    }
    pub fn state(&self) -> TaskState {
        self.0.state.lock().0.clone()
    }
    pub fn elapsed(&self) -> Duration {
        let s = self.0.state.lock();
        if s.0 == TaskState::Running { self.0.started.elapsed() } else { s.1 - self.0.started }
    }
}
/// What failed and is not said yet: its name, and why.
type Untold = Arc<Mutex<Vec<(String, String)>>>;
/// All background work of the session.
#[derive(Clone, Default)]
pub struct Tasks(Arc<Mutex<Vec<Task>>>, Untold);
impl Tasks {
    pub fn start(&self, name: impl Into<String>, icon: &'static str, waker: Waker) -> Task {
        static N: AtomicU64 = AtomicU64::new(1);
        let t = Task(Arc::new(Inner {
            id: N.fetch_add(1, Relaxed),
            name: name.into(),
            icon,
            progress: AtomicU32::new((-1f32).to_bits()),
            cancel: AtomicBool::new(false),
            note: Mutex::default(),
            state: Mutex::new((TaskState::Running, Instant::now())),
            started: Instant::now(),
            waker,
        }));
        self.0.lock().push(t.clone());
        t
    }
    /// Run `f` on a thread of its own as a task; a panic is a failure, not a crash.
    pub fn spawn(
        &self,
        name: impl Into<String>,
        icon: &'static str,
        waker: Waker,
        f: impl FnOnce(&Task) -> pn_base::Result<()> + Send + 'static,
    ) -> Task {
        let t = self.start(name, icon, waker);
        let t2 = t.clone();
        pn_base::sys::spawn("pounce.task", pn_base::sys::Qos::UserInitiated, move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| f(&t2))));
            t2.finish(match r {
                Ok(r) => r.map_err(|e| format!("{e:#}")),
                Err(_) => Err("internal error".into()),
            });
        });
        t
    }
    /// The same of what a person waits for and looks at: why it failed is said in a message too.
    pub fn spawn_told(&self, name: impl Into<String>, icon: &'static str, waker: Waker, f: impl FnOnce(&Task) -> pn_base::Result<()> + Send + 'static) -> Task {
        let (name, untold) = (name.into(), self.1.clone());
        self.spawn(name.clone(), icon, waker, move |t| {
            f(t).inspect_err(|e| {
                if !t.cancelled() {
                    untold.lock().push((name, format!("{e:#}")))
                }
            })
        })
    }
    pub fn untold(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.1.lock())
    }
    /// Newest first. Finished work stays until it is dismissed, failures longer than successes.
    pub fn list(&self) -> Vec<Task> {
        let mut l = self.0.lock();
        l.retain(|t| match &*t.0.state.lock() {
            (TaskState::Running | TaskState::Failed(_), _) => true,
            (_, at) => at.elapsed() < Duration::from_secs(20),
        });
        l.iter().rev().cloned().collect()
    }
    pub fn running(&self) -> usize {
        self.0.lock().iter().filter(|t| t.state() == TaskState::Running).count()
    }
    /// Those of a kind that run.
    pub fn of(&self, icon: &str) -> Vec<Task> {
        self.0.lock().iter().filter(|t| t.icon() == icon && t.state() == TaskState::Running).cloned().collect()
    }
    pub fn dismiss(&self, id: u64) {
        self.0.lock().retain(|t| t.id() != id || t.state() == TaskState::Running)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn life_of_a_task() {
        let all = Tasks::default();
        let t = all.spawn("Import", "import", Waker::default(), |t| {
            t.progress(0.5, "a.mov");
            while !t.cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok(())
        });
        assert_eq!((all.running(), all.list().len()), (1, 1));
        t.cancel();
        while t.state() == TaskState::Running {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!((t.state(), t.note(), t.fraction()), (TaskState::Cancelled, "a.mov".into(), Some(0.5)));
        let f = all.spawn("Break", "render", Waker::default(), |_| panic!("no"));
        while f.state() == TaskState::Running {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(f.state(), TaskState::Failed("internal error".into()));
        all.dismiss(f.id());
        assert_eq!(all.running(), 0);
    }
}
