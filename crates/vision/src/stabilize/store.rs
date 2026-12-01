//! Stabilisations in memory: measurements, and the cameras that were solved from them. Reading and solving happen with nothing locked; whoever draws
//! asks with `look`, which never waits for either, whoever needs the answer with `find`.
use super::*;
use std::collections::HashMap;
use std::sync::{Condvar, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// What there is for the settings of a clip.
#[derive(Clone, Debug)]
pub enum Look {
    Ready(Arc<Stabilization>),
    /// Being read or solved in the background, `when_ready` tells the end; meanwhile the last one of the same measurement, when there was one.
    Soon(Option<Arc<Stabilization>>),
    /// The measurement is not on this Mac.
    Missing,
    Failed(String),
}
/// Frames of all cameras kept in memory (about 160 bytes each).
const FRAMES: usize = 600_000;
/// How often a drawing thread looks whether a measurement was made again.
const FRESH: Duration = Duration::from_millis(250);
/// Solving that took longer is kept in a file beside the measurement, the newest of them.
const SLOW: Duration = Duration::from_millis(100);
const KEPT: usize = 4;

type Answer = Result<Arc<Stabilization>, String>;
struct Solved {
    set: Settings,
    used: u64,
    what: Answer,
}
#[derive(Default)]
struct Entry {
    modified: Option<SystemTime>,
    checked: Option<Instant>,
    /// As it is in the file.
    measured: Option<Answer>,
    solved: Vec<Solved>,
    /// Given out last.
    shown: Option<Arc<Stabilization>>,
    /// Being solved.
    working: Vec<Settings>,
    /// What a drawing thread asked for last; older wishes are forgotten.
    wanted: Option<Settings>,
    busy: bool,
}
impl Entry {
    fn fresh(&mut self, modified: Option<SystemTime>) {
        self.checked = Some(Instant::now());
        if self.modified != modified {
            (self.modified, self.measured) = (modified, None);
            self.solved.clear();
        }
    }
    fn hit(&mut self, set: &Settings, now: u64) -> Option<Answer> {
        let x = self.solved.iter_mut().find(|x| x.set == *set)?;
        x.used = now;
        if let Ok(a) = &x.what {
            self.shown = Some(a.clone())
        }
        Some(x.what.clone())
    }
}
#[derive(Default)]
struct State {
    entries: HashMap<PathBuf, Entry>,
    clock: u64,
}
impl State {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }
    /// The least recently used cameras leave.
    fn limit(&mut self) {
        let size = |a: &Answer| a.as_ref().map_or(0, |a| a.path.len());
        let mut total: usize = self.entries.values().flat_map(|e| &e.solved).map(|x| size(&x.what)).sum();
        while total > FRAMES {
            let old = self.entries.iter().flat_map(|(p, e)| e.solved.iter().map(move |x| (x.used, p))).min().map(|(u, p)| (u, p.clone()));
            let Some((used, path)) = old else { break };
            let Some(e) = self.entries.get_mut(&path) else { break };
            e.solved.retain(|x| {
                x.used != used || {
                    total -= size(&x.what);
                    false
                }
            });
            if e.solved.is_empty() {
                (e.measured, e.shown) = (None, None)
            }
        }
        if self.entries.len() > 1024 {
            self.entries.retain(|_, e| !e.solved.is_empty() || e.busy || !e.working.is_empty())
        }
    }
}
#[derive(Default)]
struct Store {
    m: Mutex<State>,
    done: Condvar,
}
fn store() -> &'static Store {
    static S: OnceLock<Store> = OnceLock::new();
    S.get_or_init(Default::default)
}
fn lock() -> MutexGuard<'static, State> {
    store().m.lock().unwrap_or_else(|e| e.into_inner())
}
fn stamp(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

type Listener = Box<dyn Fn() -> bool + Send + Sync>;
static LISTENERS: Mutex<Vec<Listener>> = Mutex::new(vec![]);
/// `f` is called on a background thread whenever something that was `Soon` is there, or a measurement was made; false: never again.
pub fn when_ready(f: impl Fn() -> bool + Send + Sync + 'static) {
    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).push(Box::new(f))
}
fn tell() {
    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|f| f())
}

/// What there is for a clip right now. Never reads or solves anything itself.
pub fn look(fingerprint: u64, stream: u32, s: &pn_model::Stabilize) -> Look {
    let (path, set) = (file(fingerprint, stream, s), Settings::from(s));
    let mut g = lock();
    let old = g.entries.get(&path).and_then(|e| e.checked).is_none_or(|t| t.elapsed() > FRESH);
    if old {
        drop(g);
        let m = stamp(&path);
        g = lock();
        g.entries.entry(path.clone()).or_default().fresh(m);
    }
    let now = g.tick();
    let e = g.entries.entry(path.clone()).or_default();
    if e.modified.is_none() {
        return Look::Missing;
    }
    match e.hit(&set, now) {
        Some(Ok(a)) => return Look::Ready(a),
        Some(Err(e)) => return Look::Failed(e),
        None => {}
    }
    e.wanted = Some(set);
    if !std::mem::replace(&mut e.busy, true) {
        sys::spawn("pounce.stabilise", sys::Qos::UserInitiated, move || {
            let _idle = Idle(&path);
            while let Some(set) = {
                let mut g = lock();
                let e = g.entries.entry(path.clone()).or_default();
                let w = e.wanted.take();
                e.busy = w.is_some();
                w
            } {
                let _ = solved(&path, fingerprint, set);
                tell();
            }
        });
    }
    Look::Soon(g.entries.get(&file(fingerprint, stream, s)).and_then(|e| e.shown.clone()))
}
/// A thread that solves has ended, whichever way.
struct Idle<'a>(&'a Path);
impl Drop for Idle<'_> {
    fn drop(&mut self) {
        if let Some(e) = lock().entries.get_mut(self.0).filter(|_| std::thread::panicking()) {
            e.busy = false
        }
    }
}
/// The stabilisation of a clip when its measurement is on this Mac; waits until it is read and solved.
pub fn find(fingerprint: u64, stream: u32, s: &pn_model::Stabilize) -> Result<Arc<Stabilization>> {
    let path = file(fingerprint, stream, s);
    let m = stamp(&path);
    lock().entries.entry(path.clone()).or_default().fresh(m);
    ensure!(m.is_some(), "the camera motion has to be measured again (stabilize op=analyze)");
    solved(&path, fingerprint, s.into()).map_err(|e| anyhow!("{e}"))
}
/// What was just measured and written.
pub(super) fn put(path: &Path, x: &Arc<Stabilization>) {
    let m = stamp(path);
    let mut g = lock();
    let used = g.tick();
    let e = g.entries.entry(path.to_path_buf()).or_default();
    e.fresh(None);
    e.fresh(m);
    e.measured = Some(Ok(x.clone()));
    e.solved.push(Solved { set: *x.settings(), used, what: Ok(x.clone()) });
    g.limit();
    drop(g);
    tell()
}
/// Nothing stays in memory; what is needed is read again.
pub fn forget() {
    let mut g = lock();
    g.entries.retain(|_, e| e.busy || !e.working.is_empty());
    g.entries.values_mut().for_each(|e| {
        (e.modified, e.checked, e.measured, e.shown) = (None, None, None, None);
        e.solved.clear()
    })
}
/// Somebody solves this; everybody else waits for it.
struct Working<'a>(&'a Path, Settings);
impl Drop for Working<'_> {
    fn drop(&mut self) {
        if let Some(e) = lock().entries.get_mut(self.0) {
            e.working.retain(|w| *w != self.1)
        }
        store().done.notify_all()
    }
}
fn solved(path: &Path, fingerprint: u64, set: Settings) -> Answer {
    let (modified, measured, like) = {
        let mut g = lock();
        loop {
            let now = g.tick();
            let e = g.entries.entry(path.to_path_buf()).or_default();
            if let Some(a) = e.hit(&set, now) {
                return a;
            }
            if !e.working.contains(&set) {
                e.working.push(set);
                let like = e.solved.iter().filter_map(|x| x.what.as_ref().ok()).find(|a| a.settings().moves_like(&set)).cloned();
                break (e.modified, e.measured.clone(), like);
            }
            g = store().done.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    };
    let _working = Working(path, set);
    let measured = measured.unwrap_or_else(|| Stabilization::load(path, fingerprint).map(Arc::new).map_err(|e| format!("{e:#}")));
    let what = match (&measured, like) {
        (Err(e), _) => Err(e.clone()),
        (Ok(m), _) if *m.settings() == set => Ok(m.clone()),
        (Ok(_), Some(x)) => x.with(set).map(Arc::new).map_err(|e| format!("{e:#}")),
        (Ok(m), None) => from_file(path, m, set).map(Arc::new).map_err(|e| format!("{e:#}")),
    };
    if let Ok(a) = &what {
        a.prepare()
    }
    let mut g = lock();
    let used = g.tick();
    let e = g.entries.entry(path.to_path_buf()).or_default();
    // made again meanwhile: what was found belongs to the old one
    if e.modified == modified {
        e.measured.get_or_insert(measured);
        e.solved.push(Solved { set, used, what: what.clone() });
    }
    e.hit(&set, used);
    g.limit();
    what
}
/// The camera for other settings than the measurement was made with, kept beside it when it took long.
fn from_file(path: &Path, m: &Stabilization, set: Settings) -> Result<Stabilization> {
    let key = hash64(&serde_json::to_vec(&(set, SOLVER))?, m.measurement());
    // (the measurement may be one that an earlier version made beside somebody's files: nothing is written there)
    let own = cache_dir().join("stabilize");
    let mine = own.join(path.with_extension(format!("{key:016x}.pnstab")).file_name().unwrap_or_default());
    if let Ok(x) = Stabilization::load(&mine, m.fingerprint) {
        if *x.settings() == set && x.measurement() == m.measurement() {
            return Ok(x);
        }
    }
    let t = Instant::now();
    let x = m.with(set)?;
    if t.elapsed() > SLOW {
        match std::fs::create_dir_all(&own).map_err(Into::into).and_then(|_| x.save(&mine)) {
            Ok(()) => tidy(&mine, path),
            Err(e) => logw!("vision", "{}: {e:#}", mine.display()),
        }
    }
    Ok(x)
}
/// Only the newest solved cameras of a measurement stay on disk.
fn tidy(mine: &Path, path: &Path) {
    let (Some(dir), Some(stem)) = (mine.parent(), path.file_stem()) else { return };
    let own = format!("{}.", stem.to_string_lossy());
    let mut v: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&own) && pn_base::cache::made("stabilize", &n.to_string_lossy())) && p != path)
        .filter_map(|p| Some((stamp(&p)?, p)))
        .collect();
    v.sort();
    for (_, p) in v.iter().rev().skip(KEPT) {
        let _ = std::fs::remove_file(p);
    }
}
