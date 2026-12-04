//! Which programs of custom nodes (`pixel_code`) the compiler of this process may be given. A program that came with a project, a template, a macro or
//! anything else from elsewhere is code of a stranger, as a plug-in is: it is compiled only after a person has reviewed it on this Mac, and then first in a
//! process of its own (`pn_engine::code`). What is written on this Mac is its writer's own. The engine says which is which (`judge`); a process without one
//! (a test of the renderer alone) has nothing from elsewhere and judges nothing.
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Why a program is not compiled here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Not {
    /// Nobody has reviewed it on this Mac.
    Unreviewed,
    /// It was reviewed, and is compiled apart now (it was reviewed before an update of macOS): a moment.
    Compiling,
    /// The compiler did not take it, in a process of its own.
    Refused(String),
}
impl Not {
    /// In words that follow "the program of the node".
    pub fn words(&self) -> String {
        match self {
            Not::Unreviewed => "came from elsewhere and was not reviewed on this Mac: it is not compiled, the node hands its first picture on".into(),
            Not::Compiling => "is being compiled apart on this Mac: the node hands its first picture on until it is ready".into(),
            Not::Refused(w) => format!("was not taken by the compiler ({w}): the node hands its first picture on"),
        }
    }
}
type Judge = Arc<dyn Fn(&str) -> Result<(), Not> + Send + Sync>;
static JUDGE: RwLock<Option<Judge>> = RwLock::new(None);
/// What was judged, by the home (`pn_base::Home`) and the whole text (a number alone could be met by another text): the latest answers.
type Home = Option<Arc<std::path::Path>>;
struct Memo {
    told: u64,
    known: HashMap<(Home, Arc<str>), Result<(), Not>>,
}
static MEMO: Mutex<Option<Memo>> = Mutex::new(None);
static NEWS: Condvar = Condvar::new();
const MOST: usize = 512;
/// How long a picture that is delivered waits for a program that is compiled apart: as long as the compiler may take there (15 s of processors), and more.
pub const WAIT: Duration = Duration::from_secs(60);

/// The engine's answer, from now on.
pub fn judge(f: impl Fn(&str) -> Result<(), Not> + Send + Sync + 'static) {
    *JUDGE.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
    changed()
}
/// What the judge says of some text may be other now.
pub fn changed() {
    let mut m = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    let told = m.as_ref().map_or(0, |m| m.told) + 1;
    *m = Some(Memo { told, known: HashMap::new() });
    NEWS.notify_all()
}
/// Another number when an answer may be other.
pub fn told() -> u64 {
    MEMO.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |m| m.told)
}
/// Whether the program `text` may be compiled in this process.
pub fn may_compile(text: &str) -> Result<(), Not> {
    let Some(j) = JUDGE.read().unwrap_or_else(|e| e.into_inner()).clone() else { return Ok(()) };
    let home = pn_base::own_home();
    let at = (home, Arc::<str>::from(text));
    if let Some(r) = MEMO.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.known.get(&at).cloned()) {
        return r;
    }
    let told = told();
    let r = j(text);
    let mut m = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    // (what was asked while it changed is asked again next time)
    if let Some(m) = m.as_mut().filter(|m| m.told == told) {
        if m.known.len() >= MOST {
            m.known.clear()
        }
        m.known.insert(at, r.clone());
    }
    r
}
/// The same, waiting while it is being compiled apart (at most `most`).
pub fn when_compiled(text: &str, most: Duration) -> Result<(), Not> {
    let end = Instant::now() + most;
    loop {
        let r = may_compile(text);
        let left = end.saturating_duration_since(Instant::now());
        if r != Err(Not::Compiling) || left.is_zero() {
            return r;
        }
        let g = MEMO.lock().unwrap_or_else(|e| e.into_inner());
        let told = g.as_ref().map_or(0, |m| m.told);
        let _ = NEWS.wait_timeout_while(g, left.min(Duration::from_millis(250)), |m| m.as_ref().map_or(0, |m| m.told) == told);
    }
}
