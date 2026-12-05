//! Folders that Pounce writes into by itself (kept pictures, proxies) because a project names them: inside of the project's own folder, or chosen by somebody
//! on this Mac. A project that comes from elsewhere names no other place here.
use parking_lot::Mutex;
use pn_base::*;
use pn_model::Project;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Chosen = BTreeMap<String, Vec<String>>;
fn file() -> PathBuf {
    support_dir().join("Folders.json")
}
fn read() -> Chosen {
    // (asked for often, and it changes seldom)
    static KEPT: Mutex<Option<(PathBuf, SystemTime, u64, Chosen)>> = Mutex::new(None);
    let f = file();
    let Ok(m) = f.metadata() else { return Chosen::new() };
    let at = m.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let mut k = KEPT.lock();
    if let Some((of, t, n, v)) = &*k {
        if *of == f && *t == at && *n == m.len() {
            return v.clone();
        }
    }
    let v: Chosen = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("folders", "{}: {e}", f.display())).ok()).unwrap_or_default();
    *k = Some((f, at, m.len(), v.clone()));
    v
}
/// What an agent has chosen (the person was asked, for what Pounce writes there by itself) is kept beside, and gives agents nothing.
fn by_agents(p: &Project) -> String {
    format!("agent:{}", p.uuid)
}
/// The folder `f` of a project, when it may be written into: what a name leads to counts, through links as well.
pub fn folder(p: &Project, f: &str) -> Option<PathBuf> {
    chosen(p, f, true)
}
fn chosen(p: &Project, f: &str, agents: bool) -> Option<PathBuf> {
    let d = pn_model::places::folder(p, f)?;
    let plain = |d: &Path| pn_model::guard::plain(d);
    let base = Path::new(&p.path).parent().filter(|d| !d.as_os_str().is_empty()).map(plain);
    let within = base.is_some_and(|b| plain(&d).starts_with(b));
    let here = |k: &str| read().get(k).is_some_and(|v| v.iter().any(|c| Path::new(c) == d));
    (within || here(&p.uuid) || agents && here(&by_agents(p))).then_some(d)
}
/// A project was saved under another name: what it was written into goes on, for the copy as well.
pub fn carry(before: &Project, after: &Project) -> Result<()> {
    let same = |a: &str, b: &str| !b.is_empty() && folder(before, a).is_some() && pn_model::places::folder(before, a) == pn_model::places::folder(after, b);
    if same(&before.folders.cache, &after.folders.cache) || same(&before.folders.proxies, &after.folders.proxies) {
        // (as it was chosen)
        let (a, b) = (Some(&after.folders.cache).filter(|x| same(&before.folders.cache, x)), Some(&after.folders.proxies).filter(|x| same(&before.folders.proxies, x)));
        for agent in [false, true] {
            let its = |x: &Option<&String>| x.is_some_and(|x| chosen(before, x, false).is_none() == agent);
            keep(after, &[a.filter(|_| its(&a)), b.filter(|_| its(&b))], agent)?
        }
    }
    Ok(())
}
/// Somebody at this Mac chose these folders of a project (media, renders …), and no other one that it names. `agent`: an agent did.
pub fn choose<'a>(p: &Project, which: impl Iterator<Item = &'a str>, agent: bool) -> Result<()> {
    let f = &p.folders;
    let one = |k: &str| [("cache", &f.cache), ("proxies", &f.proxies), ("media", &f.media), ("stills", &f.stills), ("renders", &f.renders)].into_iter().find(|x| x.0 == k).map(|x| x.1).filter(|x| !x.is_empty());
    keep(p, &which.map(one).collect::<Vec<_>>(), agent)
}
/// The folders that a project works in and that the person has chosen here (or that lie in its own): agents write there as well.
pub fn all(p: &Project) -> Vec<PathBuf> {
    let f = &p.folders;
    [&f.cache, &f.proxies, &f.media, &f.stills, &f.renders].into_iter().filter(|x| !x.is_empty()).filter_map(|x| chosen(p, x, false)).collect()
}
fn keep(p: &Project, folders: &[Option<&String>], agent: bool) -> Result<()> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let mut all = read();
    let mut changed = false;
    for f in folders.iter().copied().flatten() {
        let Some(d) = pn_model::places::folder(p, f).map(|d| d.to_string_lossy().into_owned()) else { continue };
        if chosen(p, f, agent).is_none() {
            all.entry(if agent { by_agents(p) } else { p.uuid.clone() }).or_default().push(d);
            changed = true;
        }
    }
    if changed {
        write_atomic(&file(), &serde_json::to_vec_pretty(&all)?)?;
    }
    Ok(())
}
