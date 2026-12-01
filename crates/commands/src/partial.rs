//! Results of a long command while it goes on: one per clip that is finished. Who waits for the command sees them early; a command that is
//! cancelled or fails has told what it found.
use serde_json::Value;
use std::cell::RefCell;
use std::sync::Arc;

pub type Sink = Arc<dyn Fn(Value) + Send + Sync>;
thread_local! { static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) }; }
/// Runs `f` with a listener for what commands on this thread find.
pub fn telling<R>(s: Sink, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Sink>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SINK.with(|s| *s.borrow_mut() = self.0.take())
        }
    }
    let _old = Restore(SINK.with(|x| x.borrow_mut().replace(s)));
    f()
}
/// One more result.
pub(crate) fn tell(v: &Value) {
    let s = SINK.with(|s| s.borrow().clone());
    if let Some(s) = s {
        s(v.clone())
    }
}
