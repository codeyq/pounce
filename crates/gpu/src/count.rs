//! What is asked of the GPU, as counts that do not depend on how busy the machine is: passes, draws, dispatches and the memory that the targets of
//! passes are read from and written to. Counted on the thread that encodes, so that tests that run side by side do not meet.
use crate::*;
use std::cell::{Cell, RefCell};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub passes: u64,
    pub draws: u64,
    pub kernels: u64,
    pub copies: u64,
    /// Bytes of targets that passes read from memory before they draw, and write there when they end.
    pub loaded: u64,
    pub stored: u64,
    /// Bytes that kernels write into textures.
    pub written: u64,
    /// Command buffers.
    pub buffers: u64,
    /// Encoders that kernels were put into: those that follow each other share one.
    pub encoders: u64,
    /// Times that kernels wait for those before them; those that run beside each other (`Cmd::overlap`) wait once.
    pub turns: u64,
}
impl std::ops::Sub for Work {
    type Output = Work;
    fn sub(self, o: Work) -> Work {
        let d = |a: u64, b: u64| a.saturating_sub(b);
        Work {
            passes: d(self.passes, o.passes),
            draws: d(self.draws, o.draws),
            kernels: d(self.kernels, o.kernels),
            copies: d(self.copies, o.copies),
            loaded: d(self.loaded, o.loaded),
            stored: d(self.stored, o.stored),
            written: d(self.written, o.written),
            buffers: d(self.buffers, o.buffers),
            encoders: d(self.encoders, o.encoders),
            turns: d(self.turns, o.turns),
        }
    }
}
/// A pass or a kernel as it was encoded.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub label: String,
    pub kernel: bool,
    /// Width, height and bytes per pixel of what is drawn into, or of what a kernel writes.
    pub size: (usize, usize, usize),
    pub draws: u64,
    /// Bytes of the textures that it is given to read, each once (how much of them is read, and how often, only the shader knows).
    pub read: u64,
    from: Vec<usize>,
}
thread_local! {
    static WORK: Cell<Work> = const { Cell::new(Work { passes: 0, draws: 0, kernels: 0, copies: 0, loaded: 0, stored: 0, written: 0, buffers: 0, encoders: 0, turns: 0 }) };
    static STEPS: RefCell<Option<Vec<Step>>> = const { RefCell::new(None) };
    static LISTED: Cell<bool> = const { Cell::new(false) };
}
/// Of this thread so far.
pub fn work() -> Work {
    WORK.get()
}
/// What `f` encodes on this thread, one by one.
pub fn steps<R>(f: impl FnOnce() -> R) -> (R, Vec<Step>) {
    STEPS.set(Some(vec![]));
    LISTED.set(true);
    let r = f();
    LISTED.set(false);
    (r, STEPS.take().unwrap_or_default())
}
pub(crate) fn add(f: impl FnOnce(&mut Work)) {
    let mut w = WORK.get();
    f(&mut w);
    WORK.set(w)
}
fn step(s: impl FnOnce() -> Step) {
    if LISTED.get() {
        STEPS.with_borrow_mut(|v| {
            if let Some(v) = v {
                v.push(s())
            }
        })
    }
}
pub(crate) fn pass(label: &str, targets: &[Target]) {
    let size = |t: &Target| (t.tex.width() as usize, t.tex.height() as usize, bytes_per_pixel(t.tex.format()));
    let bytes = |keep: &dyn Fn(&Target) -> bool| targets.iter().filter(|t| keep(t)).map(size).map(|(w, h, b)| (w * h * b) as u64).sum::<u64>();
    let (loaded, stored) = (bytes(&|t| matches!(t.load, Load::Load)), bytes(&|t| t.store));
    add(|w| {
        w.passes += 1;
        w.loaded += loaded;
        w.stored += stored
    });
    step(|| {
        let first = targets.first().map_or((0, 0, 0), size);
        Step { label: label.into(), kernel: false, size: (first.0, first.1, targets.iter().map(|t| size(t).2).sum()), draws: 0, read: 0, from: vec![] }
    })
}
pub(crate) fn kernel(label: &str) {
    step(|| Step { label: label.into(), kernel: true, size: (0, 0, 0), draws: 0, read: 0, from: vec![] })
}
/// The last pass or kernel is given a texture to read.
pub(crate) fn read(t: &Tex) {
    if !LISTED.get() {
        return;
    }
    let (of, bytes) = (Arc::as_ptr(&t.0) as usize, (t.width() as usize * t.height() as usize * bytes_per_pixel(t.format())) as u64);
    STEPS.with_borrow_mut(|v| {
        for s in v.iter_mut().filter_map(|v| v.last_mut()).filter(|s| !s.from.contains(&of)) {
            s.from.push(of);
            s.read += bytes
        }
    })
}
pub(crate) fn draw() {
    add(|w| w.draws += 1);
    if LISTED.get() {
        STEPS.with_borrow_mut(|v| v.iter_mut().filter_map(|v| v.last_mut()).for_each(|s| s.draws += 1))
    }
}
pub(crate) fn dispatch(w: usize, h: usize, bytes: usize, turns: u64) {
    add(|x| {
        x.kernels += 1;
        x.turns += turns;
        x.written += (w * h * bytes) as u64
    });
    if LISTED.get() {
        STEPS.with_borrow_mut(|v| {
            for s in v.iter_mut().filter_map(|v| v.last_mut()) {
                s.draws += 1;
                s.size = (s.size.0.max(w), s.size.1.max(h), bytes)
            }
        })
    }
}
