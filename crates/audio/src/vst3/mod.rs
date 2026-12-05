//! VST 3 plug-ins, hosted as Audio Units are (`crate::au`): in a helper process of their own (`pounce-vst3-host`), so that one that crashes or
//! hangs takes only its helper with it. The application loads no code of theirs.
//!
//! * `scan` looks at every bundle of the VST 3 folders that is new or changed, in a helper each, and keeps what its factory offers; a bundle that
//!   crashes or hangs there is kept as blocked.
//! * `probe` opens a class like `au::probe`: parameters, programs and preset files, latency, half a second of sound. What fails is blocked until
//!   it is looked at again (`again`).
//! * Effects of the project are "vst3:" and the class id; everything after that (tables, the mixer, windows) is the way of `crate::au`.
pub mod host;
pub mod presets;

use crate::au::{Component, Known, OPEN, link::Link};
use parking_lot::Mutex;
use pn_base::{Context, Result, bail, ensure, logw};
use pn_model::plugins;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// A class that a scan found.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Class {
    /// Thirty-two hexadecimal digits.
    pub cid: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// "Fx|Delay", "Instrument|Synth".
    pub sub: String,
    pub bundle: PathBuf,
}
impl Class {
    pub fn effect(&self) -> String {
        format!("{}{}", plugins::VST3, self.cid)
    }
    /// It plays notes (its maker says so).
    pub fn instrument(&self) -> bool {
        self.sub.split('|').any(|s| s.eq_ignore_ascii_case("Instrument"))
    }
}
/// What a scan found in a bundle: its classes, or why it cannot be used.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Seen {
    stamp: (u64, u64),
    #[serde(default)]
    classes: Vec<Class>,
    #[serde(default)]
    problem: String,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Looked {
    stamp: (u64, u64),
    /// (shared: the mixer asks for it without copying it)
    known: Arc<Known>,
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Book {
    #[serde(skip)]
    loaded: bool,
    bundles: BTreeMap<PathBuf, Seen>,
    known: BTreeMap<String, Looked>,
}
fn book() -> &'static Mutex<Book> {
    static B: OnceLock<Mutex<Book>> = OnceLock::new();
    B.get_or_init(Default::default)
}
fn file() -> PathBuf {
    pn_base::support_dir().join("vst3-plugins.json")
}
impl Book {
    fn load(&mut self) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        let Ok(b) = std::fs::read(file()) else { return };
        match serde_json::from_slice::<Book>(&b) {
            Ok(v) => {
                (self.bundles, self.known) = (v.bundles, v.known);
                self.known.values().for_each(|k| {
                    crate::au::table(&k.known);
                });
            }
            Err(e) => logw!("audio", "{}: {e}; the VST3 plug-ins are looked at again", file().display()),
        }
    }
    fn save(&self) {
        if let Err(e) = serde_json::to_vec_pretty(self).context("json").and_then(|j| pn_base::write_atomic(&file(), &j)) {
            logw!("audio", "what is known about the VST3 plug-ins was not saved: {e:#}");
        }
    }
}

// ------------------------------------------------------------------ helper
static HELPER: OnceLock<(PathBuf, Vec<String>)> = OnceLock::new();
/// The program that hosts VST3 plug-ins (the application says so at its start). `POUNCE_VST3_HOST` names another one, for tests.
pub fn set_helper(program: PathBuf, args: &[&str]) {
    let _ = HELPER.set((program, args.iter().map(|s| s.to_string()).collect()));
}
pub(crate) fn helper() -> Result<std::process::Command> {
    if let Some(p) = pn_base::person::stand_in("POUNCE_VST3_HOST") {
        return Ok(std::process::Command::new(p));
    }
    let (p, a) = HELPER.get().context("no helper for VST3 plug-ins here")?;
    let mut c = std::process::Command::new(p);
    c.args(a);
    Ok(c)
}
/// VST3 plug-ins can be hosted here.
pub fn available() -> bool {
    helper().is_ok()
}

// ------------------------------------------------------------------ folders and bundles
/// Where VST3 plug-ins are installed: the folders of the system and of the person. What Cargo starts (tests, examples) has those that `POUNCE_VST3_PATH` names.
pub fn folders() -> Vec<PathBuf> {
    folders_of("POUNCE_VST3_PATH", "Library/Audio/Plug-Ins/VST3")
}
fn folders_of(var: &str, at: &str) -> Vec<PathBuf> {
    pn_base::person::plug_in_folders(var, vec![Path::new("/").join(at), pn_base::home_dir().join(at)])
}
/// A bundle lies where plug-ins are installed: nothing else is opened, also when it was looked at before.
fn is_installed(bundle: &Path) -> bool {
    bundle.exists() && folders().iter().any(|f| bundle.starts_with(f))
}
/// The bundles in the folders (and in their folders, as installers make them).
pub fn bundles() -> Vec<PathBuf> {
    fn walk(d: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
        v.sort();
        for p in v {
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vst3")) {
                out.push(p)
            } else if depth < 3 {
                walk(&p, depth + 1, out)
            }
        }
    }
    let mut out = vec![];
    for f in folders() {
        walk(&f, 0, &mut out)
    }
    out
}
/// When the code of a bundle was written, and how long it is: another stamp is another plug-in.
fn stamp(bundle: &Path) -> (u64, u64) {
    let code = bundle.join("Contents/MacOS");
    let file = std::fs::read_dir(&code).ok().and_then(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.is_file()));
    let m = file.as_deref().or(Some(bundle)).and_then(|p| std::fs::metadata(p).ok());
    m.map_or((0, 0), |m| {
        (m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64), m.len())
    })
}
/// Looks at bundles that are new or changed (`again`: at all of them), each in a helper of its own. A bundle that crashes or hangs is blocked.
/// Returns the classes of every bundle that is there.
pub fn scan(again: bool) -> Result<Vec<Class>> {
    ensure!(available(), "VST3 plug-ins cannot be hosted here: there is no helper program");
    let all = bundles();
    let todo: Vec<(PathBuf, (u64, u64))> = {
        let mut b = book().lock();
        b.load();
        all.iter().map(|p| (p.clone(), stamp(p))).filter(|(p, s)| again || b.bundles.get(p).is_none_or(|x| x.stamp != *s)).collect()
    };
    for (path, st) in todo {
        let seen = match look_at_bundle(&path) {
            Ok(classes) => Seen { stamp: st, classes, problem: String::new() },
            Err(e) => Seen { stamp: st, classes: vec![], problem: format!("{e:#}") },
        };
        let mut b = book().lock();
        b.bundles.insert(path, seen);
        b.save();
    }
    Ok(installed())
}
fn look_at_bundle(path: &Path) -> Result<Vec<Class>> {
    let mut l = Link::start_of(OPEN, plugins::VST3)?;
    let found: Vec<crate::device::vst3::ClassEntry> = l.scan(&path.to_string_lossy())?;
    Ok(found
        .into_iter()
        .filter(|c| c.category == crate::device::vst3::AUDIO_MODULE)
        .map(|c| Class { cid: c.cid, name: c.name, vendor: c.vendor, version: c.version, sub: c.sub, bundle: path.into() })
        .collect())
}
/// Classes that the scans found, of bundles that are still there. Opens nothing.
pub fn installed() -> Vec<Class> {
    let mut b = book().lock();
    b.load();
    let mut v: Vec<Class> = b.bundles.iter().filter(|(p, _)| is_installed(p)).flat_map(|(_, s)| s.classes.iter().cloned()).collect();
    v.sort_by_key(|c| (c.vendor.to_lowercase(), c.name.to_lowercase(), c.cid.clone()));
    v.dedup_by(|a, b| a.cid == b.cid);
    v
}
/// What is blocked, and why: bundles that failed when they were scanned, classes that failed when they were looked at.
pub fn blocked() -> Vec<(String, String)> {
    let mut b = book().lock();
    b.load();
    let mut v: Vec<(String, String)> =
        b.bundles.iter().filter(|(_, s)| !s.problem.is_empty()).map(|(p, s)| (p.display().to_string(), s.problem.clone())).collect();
    v.extend(b.known.values().filter(|k| !k.known.problem.is_empty()).map(|k| (k.known.effect(), k.known.problem.clone())));
    v
}
fn class(cid: &str) -> Option<Class> {
    installed().into_iter().find(|c| c.cid == cid)
}
fn cid(id: &str) -> &str {
    id.strip_prefix(plugins::VST3).unwrap_or(id)
}
/// What an earlier look found (also of a plug-in that is not installed any more).
pub fn known(id: &str) -> Option<Arc<Known>> {
    let mut b = book().lock();
    b.load();
    b.known.get(cid(id)).map(|k| k.known.clone())
}
/// What the helper is told to open: the class and its bundle.
pub fn address(id: &str) -> Result<String> {
    let c = cid(id);
    let bundle = match class(c) {
        Some(x) => x.bundle,
        None => {
            let was = known(c).map(|k| PathBuf::from(&k.bundle));
            was.filter(|b| is_installed(b)).with_context(|| format!("the VST3 plug-in {c} is not installed (op=scan looks at the folders again)"))?
        }
    };
    Ok(format!("{c}@{}", bundle.display()))
}
/// Opens a class in a helper: parameters, programs, latency, half a second of sound. Kept until its bundle changes; `again` looks even so.
/// One that crashes, hangs or fails is blocked (remembered as unusable).
pub fn probe(id: &str, again: bool) -> Result<Arc<Known>> {
    let c = cid(id).to_string();
    let Some(class) = class(&c) else {
        if let Some(k) = known(&c).filter(|k| !k.bundle.is_empty() && !Path::new(&k.bundle).exists()) {
            bail!("the VST3 plug-in {} ({}) is not installed any more", k.component.name, k.component.maker)
        }
        bail!("the VST3 plug-in {c} is not installed (op=scan looks at the folders again)")
    };
    let st = stamp(&class.bundle);
    {
        let mut b = book().lock();
        b.load();
        if let Some(k) = b.known.get(&c).filter(|k| !again && k.stamp == st) {
            return Ok(k.known.clone());
        }
    }
    ensure!(available(), "VST3 plug-ins cannot be hosted here: there is no helper program");
    let k = Arc::new(look(&class));
    crate::au::table(&k);
    let mut b = book().lock();
    b.load();
    b.known.insert(c, Looked { stamp: st, known: k.clone() });
    b.save();
    Ok(k)
}
fn look(c: &Class) -> Known {
    let component =
        Component { id: c.cid.clone(), name: c.name.clone(), maker: c.vendor.clone(), version: 0, v3: false, sandbox_safe: false };
    let mut k = Known {
        component,
        problem: String::new(),
        params: vec![],
        presets: vec![],
        latency: 0.0,
        tail: 0.0,
        bundle: c.bundle.display().to_string(),
        instrument: false,
    };
    let mut go = || -> Result<()> {
        let mut l = Link::start_of(OPEN, plugins::VST3)?;
        let o = l.open(&format!("{}@{}", c.cid, c.bundle.display()), 48000, None)?;
        (k.params, k.presets, k.latency, k.tail, k.instrument) = (o.params, o.presets, o.latency, o.tail, o.instrument);
        crate::au::listen(&mut l, k.instrument)?;
        // what it remembers it takes back
        let s = l.state()?;
        l.open(&format!("{}@{}", c.cid, c.bundle.display()), 48000, Some(&s)).context("it does not take back what it remembers")?;
        Ok(())
    };
    if let Err(e) = go() {
        k.problem = format!("{e:#}");
    }
    k
}
/// Keeps a plug-in out that failed where it was used (crashed while it played, did not answer in a render) until it is looked at again.
pub fn block(id: &str, problem: &str) {
    let c = cid(id).to_string();
    let class = class(&c);
    let mut b = book().lock();
    b.load();
    let entry = match b.known.remove(&c) {
        Some(k) => k,
        None => {
            let Some(x) = class else { return };
            let st = stamp(&x.bundle);
            let component =
                Component { id: c.clone(), name: x.name.clone(), maker: x.vendor.clone(), version: 0, v3: false, sandbox_safe: false };
            Looked {
                stamp: st,
                known: Arc::new(Known {
                    component,
                    problem: String::new(),
                    params: vec![],
                    presets: vec![],
                    latency: 0.0,
                    tail: 0.0,
                    bundle: x.bundle.display().to_string(),
                    instrument: x.instrument(),
                }),
            }
        }
    };
    let mut entry = entry;
    Arc::make_mut(&mut entry.known).problem = format!("{problem} (op=look again=true lets it in again)");
    b.known.insert(c, entry);
    b.save();
}
/// It is blocked (cheap: for what is drawn).
pub fn is_blocked(id: &str) -> bool {
    let mut b = book().lock();
    b.load();
    b.known.get(cid(id)).is_some_and(|k| !k.known.problem.is_empty())
}
/// Tables of every plug-in that was looked at, for projects that use them. Only reads what was kept: code of a plug-in runs when somebody looks for
/// plug-ins (`scan`), looks at one or uses one, never because Pounce was started.
pub fn load_known() {
    book().lock().load()
}
/// Bundles in the folders that nobody has looked at, or that are others now. Reads names and times, no code.
pub fn unseen() -> Vec<PathBuf> {
    let mut b = book().lock();
    b.load();
    bundles().into_iter().filter(|p| b.bundles.get(p).is_none_or(|x| x.stamp != stamp(p))).collect()
}
/// Forgets what was found, for tests that point at other folders.
#[doc(hidden)]
pub fn forget() {
    let mut b = book().lock();
    *b = Book::default();
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Nothing that Cargo starts sees the plug-ins of the person at this Mac, with the variable of .cargo/config.toml and without it.
    #[test]
    fn a_test_has_no_plug_in_folders_of_this_mac() {
        assert!(folders().iter().all(|f| !f.exists()), "{:?}", folders());
        assert_eq!(folders_of("POUNCE_NO_SUCH_VARIABLE", "Library"), [] as [PathBuf; 0]);
        // and what lies elsewhere is not installed, also when somebody knows of it
        assert!(!is_installed(Path::new(env!("CARGO_MANIFEST_DIR"))));
    }
}
