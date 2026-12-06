//! What other projects on this Mac name: no agent replaces it. It is asked before every file that an agent writes over, and there may be thousands of projects: which
//! there are is read once and followed, and so is what each of them names. Only a file that one of them may mean is asked about exactly, of the project itself.
use crate::App;
use pn_base::output::Seen;
use pn_base::*;
use pn_model::{Project, guard};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// A project that lies somewhere: as it is written, and as it is compared.
#[derive(Clone)]
struct At {
    path: PathBuf,
    plain: PathBuf,
}
impl At {
    fn new(path: PathBuf) -> At {
        At { plain: guard::plain(&path), path }
    }
}
#[derive(Default)]
struct Kept {
    dir: PathBuf,
    /// Of the folder, when it was read last.
    changed: Option<SystemTime>,
    whole: Option<Instant>,
    list: HashMap<OsString, (Option<SystemTime>, Option<At>)>,
    all: Arc<Vec<At>>,
}
/// The folder says that something of it changed (`moved`). A version before did not say it when a project was saved under another name: all of it is looked at so often.
const WHOLE: Duration = Duration::from_secs(60);
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
fn written(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}
/// Where every project lies that Pounce has opened or saved on this Mac.
fn remembered() -> Arc<Vec<At>> {
    let dir = support_dir().join("Projects");
    let changed = written(&dir);
    let mut g = KEPT.lock();
    let k = g.get_or_insert_default();
    if k.dir != dir {
        *k = Kept { dir: dir.clone(), ..Default::default() }
    }
    if k.changed == changed && k.whole.is_some_and(|t| t.elapsed() < WHOLE) {
        return k.all.clone();
    }
    let mut list = HashMap::new();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let (name, f) = (e.file_name(), e.path().join("path"));
        let at = written(&f);
        let one = match k.list.remove(&name).filter(|o| at.is_some() && o.0 == at) {
            Some(o) => o,
            None => (at, at.and_then(|_| std::fs::read_to_string(f).ok()).filter(|p| !p.is_empty()).map(|p| At::new(p.into()))),
        };
        list.insert(name, one);
    }
    k.all = Arc::new(list.values().filter_map(|o| o.1.clone()).collect());
    (k.list, k.changed, k.whole) = (list, changed, Some(Instant::now()));
    k.all.clone()
}
/// A project is remembered at another place from now on: whoever keeps the list looks again.
pub(crate) fn moved() {
    let dir = support_dir().join("Projects");
    if let Err(e) = std::fs::File::open(&dir).and_then(|d| d.set_modified(SystemTime::now())) {
        logw!("files", "{}: {e}", dir.display())
    }
}
/// Projects that are known on this Mac: those that Pounce has opened or saved, and those that lie around a file.
fn known(app: &App, f: &Path) -> Vec<At> {
    let mut near: Vec<PathBuf> = app.met.lock().iter().cloned().collect();
    let here = |d: &Path, out: &mut Vec<PathBuf>, below: &mut Vec<PathBuf>| {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten().take(2000) {
            let p = e.path();
            if file_ext(&p.to_string_lossy()) == "pounce" {
                out.push(p)
            } else if e.file_type().is_ok_and(|t| t.is_dir()) {
                below.push(p)
            }
        }
    };
    for (i, d) in f.ancestors().skip(1).take(6).enumerate().filter(|(_, d)| d.components().count() > 2) {
        let mut below = vec![];
        here(d, &mut near, &mut below);
        // and one level down, beside the file and beside its folder
        if i < 2 {
            below.iter().take(200).for_each(|b| here(b, &mut near, &mut vec![]))
        }
    }
    let own = guard::plain(Path::new(&app.project().path));
    let all = remembered();
    let mut seen = HashSet::from([own.as_path()]);
    let mut out: Vec<At> = all.iter().filter(|a| seen.insert(&a.plain)).cloned().collect();
    let near: Vec<At> = near.into_iter().map(At::new).collect();
    out.extend(near.iter().filter(|a| seen.insert(&a.plain)).cloned());
    out
}
/// What a project names (`guard::named`), as long as its file is as it was.
struct Names {
    seen: Seen,
    /// None: it cannot be read.
    names: Option<(Vec<PathBuf>, Vec<PathBuf>)>,
}
static NAMES: Mutex<Option<HashMap<PathBuf, Arc<Names>>>> = Mutex::new(None);
/// How many projects were read (tests).
#[doc(hidden)]
pub static READ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn load(f: &Path) -> Option<Project> {
    READ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // (it is asked whose files it names, and not opened for anybody)
    pn_model::fence::within(None, || pn_model::serialize::load_project(f)).ok()
}
fn names(at: &At) -> Option<Arc<Names>> {
    let seen = Seen::of(&at.path)?;
    if let Some(n) = NAMES.lock().get_or_insert_default().get(&at.plain).filter(|n| n.seen == seen) {
        return Some(n.clone());
    }
    let n = Arc::new(Names { seen, names: load(&at.path).map(|p| guard::named(&p)) });
    NAMES.lock().get_or_insert_default().insert(at.plain.clone(), n.clone());
    Some(n)
}
/// Why a file belongs to another project. `me`: the file as it is compared.
pub(crate) fn why(app: &App, f: &Path, me: &Path) -> Option<String> {
    let known = known(app, me);
    // a name of its own beside the one that a project knows
    let linked = guard::names(f) > 1;
    let dir = me.parent()?.to_path_buf();
    let mut first = true;
    for at in known {
        let Some(n) = names(&at).filter(|n| n.names.is_some()) else { continue };
        // (what is refused whatever a project names is said by the first one)
        let general = std::mem::take(&mut first) && guard::never(&Project::default(), f).or_else(|| guard::among_recordings(&Project::default(), f, |_| false)).is_some();
        let meant = n.names.as_ref().is_some_and(|(files, folders)| files.binary_search_by(|x| x.as_path().cmp(me)).is_ok() || folders.binary_search(&dir).is_ok());
        if !(general || linked || meant) {
            continue;
        }
        let Some(p) = load(&at.path) else { continue };
        if let Some(why) = guard::never(&p, f).or_else(|| guard::among_recordings(&p, f, |_| false)) {
            return Some(why.replace("this project", &format!("another project, '{}' ({})", p.name, at.path.display())).replace("the open project", "another project"));
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Which projects there are is read once and followed: one that comes, one that goes, and one that is saved under another name.
    #[test]
    fn the_list_is_followed() {
        let _home = Home::new();
        let dir = support_dir().join("Projects");
        let put = |k: &str, p: &str| {
            std::fs::create_dir_all(dir.join(k)).unwrap();
            std::fs::write(dir.join(k).join("path"), p).unwrap()
        };
        let list = || {
            let mut v: Vec<String> = remembered().iter().map(|a| a.path.to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };
        put("a", "/no/a.pounce");
        put("b", "/no/b.pounce");
        assert_eq!(list(), ["/no/a.pounce", "/no/b.pounce"]);
        let was = remembered();
        assert!(Arc::ptr_eq(&was, &remembered()), "it is not read again");
        std::thread::sleep(Duration::from_millis(20));
        put("c", "/no/c.pounce");
        assert_eq!(list().len(), 3);
        std::fs::write(dir.join("b/path"), "/no/elsewhere.pounce").unwrap();
        moved();
        assert_eq!(list(), ["/no/a.pounce", "/no/c.pounce", "/no/elsewhere.pounce"]);
        std::fs::remove_file(dir.join("a/path")).unwrap();
        moved();
        assert_eq!(list(), ["/no/c.pounce", "/no/elsewhere.pounce"]);
    }
}
