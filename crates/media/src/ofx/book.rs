//! What is known about OpenFX bundles on this Mac, kept in `openfx.json` of the support folder: the folders that the person added, what each bundle
//! said of its plug-ins (for the version and size of its binary that it was then), and the plug-ins that are blocked and why.
//!
//! Code of a bundle runs where the person put it or said so: in the system's folder, and in those that the person at this Mac added in the settings. What lies
//! elsewhere is not looked at (who asks: `lies_here`), and not used either when it was looked at before. A start reads what an earlier look kept, nothing else.
use super::{Kind, Plugin, link::Link, table};
use parking_lot::Mutex;
use pn_base::{Context, Result, bail, ensure, logw};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// How long describing a bundle may take.
pub const DESCRIBE: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Bundle {
    /// Size and time of change of its binary when it was described.
    stamp: (u64, i64),
    plugins: Vec<Plugin>,
    /// Why the bundle itself cannot be used.
    problem: String,
}
/// A plug-in that crashed, hung or failed: it is not opened again until its bundle changes or a person allows it. Or the person does not want it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Blocked {
    pub why: String,
    pub bundle: PathBuf,
    /// The person did it: nobody else takes it back.
    pub person: bool,
    stamp: (u64, i64),
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    /// Folders that the person at this Mac added.
    added: Vec<PathBuf>,
    #[serde(rename = "described")]
    bundles: BTreeMap<PathBuf, Bundle>,
    blocked: BTreeMap<String, Blocked>,
    #[serde(skip)]
    loaded: bool,
}
fn book() -> &'static Mutex<Book> {
    static B: OnceLock<Mutex<Book>> = OnceLock::new();
    B.get_or_init(Default::default)
}
fn file() -> PathBuf {
    pn_base::support_dir().join("openfx.json")
}
impl Book {
    fn load(&mut self) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        let Ok(b) = std::fs::read(file()) else { return };
        match serde_json::from_slice::<Book>(&b) {
            Ok(k) => {
                (self.added, self.bundles, self.blocked) = (k.added, k.bundles, k.blocked);
                for p in self.bundles.values().flat_map(|b| &b.plugins) {
                    table(p);
                }
            }
            Err(e) => logw!("openfx", "{}: {e}; the plug-ins are looked at again", file().display()),
        }
    }
    fn save(&self) {
        CHANGES.fetch_add(1, Ordering::AcqRel);
        if let Err(e) = serde_json::to_vec_pretty(self).context("json").and_then(|j| pn_base::write_atomic(&file(), &j)) {
            logw!("openfx", "what is known about the plug-ins was not saved: {e:#}");
        }
    }
}
fn with<R>(f: impl FnOnce(&mut Book) -> R) -> R {
    let mut b = book().lock();
    b.load();
    f(&mut b)
}
/// The folder of the system (what Cargo starts has those that `POUNCE_OFX_PATH` names; OFX_PLUGIN_PATH is not read: whoever starts a program sets it).
fn of_system() -> Vec<PathBuf> {
    pn_base::person::plug_in_folders("POUNCE_OFX_PATH", vec![PathBuf::from("/Library/OFX/Plugins")])
}
/// The folders whose plug-ins are used: the system's, and those that the person added.
pub fn folders() -> Vec<PathBuf> {
    let mut v = of_system();
    for f in added() {
        if !v.contains(&f) {
            v.push(f)
        }
    }
    v
}
/// The folders that the person added.
pub fn added() -> Vec<PathBuf> {
    with(|b| b.added.clone())
}
/// Sets the folders that the person added (as they are: what a link names now). Whoever calls this has their word.
pub fn set_folders(f: Vec<PathBuf>) {
    with(|b| {
        b.added = f.into_iter().map(|d| d.canonicalize().unwrap_or(d)).collect();
        b.save()
    })
}
/// A bundle as it is in the folders, by any path to it; None: it lies elsewhere.
pub fn lies_here(bundle: &Path) -> Option<PathBuf> {
    let real = bundle.canonicalize().ok()?;
    installed().into_iter().find(|b| b.canonicalize().is_ok_and(|b| b == real))
}
/// It is still where code may be used, and has code.
fn may(folders: &[PathBuf], bundle: &Path) -> bool {
    folders.iter().any(|f| bundle.starts_with(f)) && !bundle.components().any(|c| c == Component::ParentDir) && stamp(bundle).0 > 0
}
/// Every bundle in the folders (`*.ofx.bundle`, also in folders inside them).
pub fn installed() -> Vec<PathBuf> {
    fn walk(d: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(r) = std::fs::read_dir(d) else { return };
        let mut l: Vec<PathBuf> = r.flatten().map(|e| e.path()).collect();
        l.sort();
        for p in l {
            if p.extension().is_some_and(|e| e == "bundle") && p.to_string_lossy().ends_with(".ofx.bundle") {
                out.push(p)
            } else if p.is_dir() && depth < 3 {
                walk(&p, depth + 1, out)
            }
        }
    }
    let mut out = vec![];
    for f in folders() {
        walk(&f, 0, &mut out)
    }
    out.dedup();
    out
}
fn stamp(bundle: &Path) -> (u64, i64) {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(super::host::binary(bundle)).map_or((0, 0), |m| (m.size(), m.mtime() * 1_000_000_000 + m.mtime_nsec()))
}
/// The plug-ins of a bundle: what it said when it was described for this version of its binary, or now (in a helper: its code runs, so who calls this was asked for
/// it, for a bundle that `lies_here`). A bundle whose helper crashes or hangs is remembered so, and each of its plug-ins is blocked.
pub fn probe(bundle: &Path, again: bool) -> Result<Vec<Plugin>> {
    let s = stamp(bundle);
    ensure!(s.0 > 0, "{} is no OpenFX bundle: it has no {}", bundle.display(), super::host::binary(bundle).display());
    if let Some(b) = with(|k| k.bundles.get(bundle).filter(|b| !again && b.stamp == s).cloned()) {
        return if b.problem.is_empty() { Ok(b.plugins) } else { bail!("{}: {}", bundle.display(), b.problem) };
    }
    ensure!(super::available(), "OpenFX plug-ins cannot be hosted here: there is no helper program");
    let found = (|| -> Result<Vec<Plugin>> {
        let mut l = Link::start()?;
        let o = l.ask(&json!({"op": "describe", "bundle": bundle}), &[], DESCRIBE)?;
        Ok(serde_json::from_value(o["plugins"].clone()).context("the helper's answer")?)
    })();
    with(|k| {
        let b = match &found {
            Ok(p) => Bundle { stamp: s, plugins: p.clone(), problem: String::new() },
            Err(e) => Bundle { stamp: s, plugins: vec![], problem: format!("{e:#}") },
        };
        if !b.problem.is_empty() {
            // what it holds is not known: the bundle is blocked as a whole
            k.blocked.insert(format!("bundle:{}", bundle.display()), Blocked { why: format!("describing its plug-ins: {}", b.problem), bundle: bundle.into(), person: false, stamp: s });
        }
        for p in &b.plugins {
            table(p);
        }
        k.bundles.insert(bundle.into(), b);
        k.save();
    });
    found
}
/// What is known of a plug-in by its id (`ofx:` or not): from the newest bundle that has it and lies in the folders, as an effect where it is one.
pub fn known(id: &str) -> Option<Arc<Plugin>> {
    newest(id, |_| true)
}
/// The same as an effect, a transition or a generator.
pub fn known_as(id: &str, kind: Kind) -> Option<Arc<Plugin>> {
    newest(id, |p| p.kind == kind)
}
fn newest(id: &str, is: impl Fn(&Plugin) -> bool) -> Option<Arc<Plugin>> {
    let id = id.strip_prefix(pn_model::plugins::OFX).unwrap_or(id);
    let dirs = folders();
    with(|b| {
        let of = |b: &(&PathBuf, &Bundle)| may(&dirs, b.0);
        let has = |b: &(&PathBuf, &Bundle)| b.1.plugins.iter().any(|p| p.id == id);
        b.bundles.iter().filter(has).filter(of).flat_map(|b| &b.1.plugins).filter(|p| p.id == id && is(p)).max_by_key(|p| (p.version, p.kind == Kind::Effect)).cloned().map(Arc::new)
    })
}
/// A plug-in as it is now: when its bundle is another one than the one that was looked at (an update), it is described again before it is used.
pub fn now(p: &Arc<Plugin>) -> Result<Arc<Plugin>> {
    let was = with(|k| k.bundles.get(&p.bundle).map(|b| b.stamp));
    if was.is_none_or(|w| w == stamp(&p.bundle)) {
        return Ok(p.clone());
    }
    probe(&p.bundle, false)?.into_iter().find(|n| n.id == p.id && n.kind == p.kind).map(Arc::new).with_context(|| format!("the bundle {} has no plug-in {} any more", p.bundle.display(), p.id))
}
/// Why a plug-in is blocked, when it is and its bundle has not changed since. (What the person has blocked stays so in every version.)
pub fn blocked(id: &str) -> Option<Blocked> {
    let id = id.strip_prefix(pn_model::plugins::OFX).unwrap_or(id);
    let p = known(id);
    with(|b| {
        let by_bundle = p.as_ref().and_then(|p| b.blocked.get(&format!("bundle:{}", p.bundle.display())));
        b.blocked.get(id).or(by_bundle).cloned()
    })
    .filter(|x| x.person || x.stamp == stamp(&x.bundle) || x.stamp == (0, 0))
}
/// Goes up with every change of what is known here.
static CHANGES: AtomicU64 = AtomicU64::new(1);
/// Another number when something else is known.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Acquire)
}
/// Why an effect of a plug-in is not drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum Not {
    /// No bundle that was looked at has it.
    Here,
    Usable(String),
    Allowed(String),
}
/// What there is to say of a plug-in as an effect, a transition or a generator, at a glance: looked up once per change of the book (every frame asks).
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub plugin: Option<Arc<Plugin>>,
    pub not: Option<Not>,
    /// What pictures with it are called by in caches: another one when the plug-in is another version, or may not run. The same in every process.
    pub stamp: u64,
}
pub fn seen(id: &str, kind: Kind) -> Seen {
    static S: OnceLock<Mutex<BTreeMap<String, (u64, [Option<Seen>; 3])>>> = OnceLock::new();
    let now = CHANGES.load(Ordering::Acquire);
    if let Some(s) = S.get_or_init(Default::default).lock().get(id).filter(|s| s.0 == now).and_then(|s| s.1[kind as usize].clone()) {
        return s;
    }
    let (plugin, any) = (known_as(id, kind), known(id));
    let not = match (&plugin, blocked(id), &any) {
        (_, Some(b), _) => Some(Not::Allowed(b.why)),
        (None, _, None) => Some(Not::Here),
        (None, _, Some(p)) if !p.problem.is_empty() => Some(Not::Usable(p.problem.clone())),
        (None, _, Some(p)) => Some(Not::Usable(format!("it is no {}, it is a {}", said(kind), said(p.kind)))),
        (Some(p), ..) if !p.problem.is_empty() => Some(Not::Usable(p.problem.clone())),
        _ => None,
    };
    let file = any.as_ref().map(|p| stamp(&p.bundle));
    let text = format!("{id} {:?} {file:?} {not:?}", any.as_ref().map(|p| p.version));
    let stamp = text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let s = Seen { plugin, not, stamp };
    let mut all = S.get_or_init(Default::default).lock();
    let e = all.entry(id.into()).or_default();
    if e.0 != now {
        *e = (now, Default::default())
    }
    e.1[kind as usize] = Some(s.clone());
    s
}
fn said(k: Kind) -> &'static str {
    if k == Kind::Effect { "filter" } else { k.word() }
}
/// `Seen::stamp` of a plug-in, whatever it is used as.
pub fn stamp_of(id: &str) -> u64 {
    [Kind::Effect, Kind::Transition, Kind::Generator].into_iter().fold(0, |h, k| h.rotate_left(21) ^ seen(id, k).stamp)
}
/// Every bundle in the folders was looked at: what is not known is not here.
pub fn looked_at() -> bool {
    unseen().is_empty()
}
/// Blocks a plug-in: it is not opened again until its bundle changes or `allow`.
pub fn block(id: &str, why: &str) {
    block_by(id, why, false)
}
/// The same, by the person at this Mac or not. What the person has blocked stays theirs, whoever else blocks it and whatever it does then.
pub fn block_by(id: &str, why: &str, person: bool) {
    let id = id.strip_prefix(pn_model::plugins::OFX).unwrap_or(id).to_string();
    let bundle = known(&id).map(|p| p.bundle.clone()).unwrap_or_default();
    let s = stamp(&bundle);
    with(|b| {
        if !person && b.blocked.get(&id).is_some_and(|x| x.person) {
            return;
        }
        b.blocked.insert(id, Blocked { why: why.into(), bundle, person, stamp: s });
        b.save()
    })
}
/// Allows a blocked plug-in (or bundle) again. False: it was not blocked.
pub fn allow(id: &str) -> bool {
    let id = id.strip_prefix(pn_model::plugins::OFX).unwrap_or(id).to_string();
    let bundle = known(&id).map(|p| format!("bundle:{}", p.bundle.display()));
    with(|b| {
        let mut was = b.blocked.remove(&id).is_some();
        if let Some(k) = bundle {
            was |= b.blocked.remove(&k).is_some()
        }
        if id.starts_with("bundle:") {
            let path = PathBuf::from(id.trim_start_matches("bundle:"));
            b.bundles.remove(&path);
        }
        b.save();
        was
    })
}
/// Forgets what a bundle said: it is described again when it is next asked for.
pub fn forget(bundle: &Path) {
    with(|b| {
        b.bundles.remove(bundle);
        b.save()
    })
}
/// The plug-in of an effect that somebody asks for; bundles of the folders that nobody has looked at yet are described for it (in helpers).
pub fn find(kind: &str) -> Option<Arc<Plugin>> {
    known(kind).or_else(|| {
        if super::available() {
            installed().iter().for_each(|b| drop(probe(b, false)));
        }
        known(kind)
    })
}
/// Tables of every plug-in that a bundle described before, for projects and lists of effects. Only reads what was kept: code of a plug-in runs when somebody looks
/// for plug-ins or uses one, never because Pounce was started.
pub fn load_known() {
    with(|_| ())
}
/// Bundles in the folders that nobody has looked at, or that are others now. Reads names and times, no code.
pub fn unseen() -> Vec<PathBuf> {
    installed().into_iter().filter(|b| stamp(b).0 > 0 && !with(|k| k.bundles.get(b).is_some_and(|x| x.stamp == stamp(b)))).collect()
}
/// Every plug-in that is blocked, with why.
pub fn state() -> Vec<(String, Blocked)> {
    with(|b| b.blocked.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}
