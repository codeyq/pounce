//! The copies of camera media that are under way, so that nobody ejects what is read or written.
use crate::ingest::{Plan, Progress};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    /// Folders it reads from, and the one it writes into; as they really are.
    pub from: Vec<PathBuf>,
    pub to: PathBuf,
    /// Files done and in all.
    pub done: usize,
    pub of: usize,
}
impl Copy {
    /// What it has to do with these places: it reads from there, it writes there.
    pub fn touches(&self, under: &[PathBuf]) -> (bool, bool) {
        let inside = |p: &Path| under.iter().any(|u| p.starts_with(u));
        (self.from.iter().any(|f| inside(f)), inside(&self.to))
    }
}
static ALL: Mutex<Vec<(u64, Copy)>> = Mutex::new(vec![]);
/// Where a path really is, also when it is not there yet.
pub fn real(p: &Path) -> PathBuf {
    p.ancestors().find_map(|a| Some(a.canonicalize().ok()?.join(p.strip_prefix(a).ok()?))).unwrap_or_else(|| p.to_path_buf())
}
/// A copy that runs; it is over when this goes.
pub struct Running(u64);
pub fn begin(plan: &Plan) -> Running {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let dirs: HashSet<&Path> = plan.items.iter().filter_map(|i| i.from.parent()).collect();
    let c = Copy { from: dirs.into_iter().map(real).collect(), to: real(&plan.folder), done: 0, of: plan.items.len() };
    let id = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    ALL.lock().push((id, c));
    Running(id)
}
impl Running {
    pub fn at(&self, p: &Progress) {
        if let Some(x) = ALL.lock().iter_mut().find(|x| x.0 == self.0) {
            x.1.done = p.file;
        }
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        ALL.lock().retain(|x| x.0 != self.0);
    }
}
/// The copies that run now.
pub fn running() -> Vec<Copy> {
    ALL.lock().iter().map(|x| x.1.clone()).collect()
}
