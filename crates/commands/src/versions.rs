//! Restore points of a project (kept states on disk) and its archive: one folder with the project and everything it uses.
use crate::*;
use pn_engine::carry::looked::{self, Is};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
pub fn modified(p: &Path) -> Option<u64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_secs())
}
/// A state of the project kept on disk.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Point {
    /// "backup:1" (beside the file), "older:1" (the same, by a version before), "kept:1795662571" (in the library): what commands call it.
    pub id: String,
    pub path: PathBuf,
    /// Seconds since 1970.
    pub at: u64,
    pub bytes: u64,
}
/// Name of a project's folder. Its id alone is not enough: a copy made in the Finder has the same one.
fn key(uuid: &str, path: &str) -> String {
    if path.is_empty() { uuid.to_string() } else { format!("{uuid}-{:08x}", hash64(path.as_bytes(), 0) as u32) }
}
/// (Only said where it is, for every call that asks what is kept there: whoever writes there makes it.)
fn projects() -> PathBuf {
    support_path().join("Projects")
}
/// Folder for what belongs to a project but not into its file: journal, steps, restore points, view.
pub fn home(p: &Project) -> PathBuf {
    projects().join(key(&p.uuid, &p.path))
}
/// The project was opened, or saved for the first time or under another name. What was kept for it under its old place comes along when that
/// place is gone; a copy that still exists keeps its own.
pub fn settle(p: &Project) {
    let h = home(p);
    if !h.exists() && !p.path.is_empty() {
        // (what cannot be read, or looked at, is not free)
        let of = |d: &Path| match std::fs::read_to_string(d.join("path")) {
            Ok(p) => Some(p),
            Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then(String::new),
        };
        let old = pn_model::saves::projects_of(&p.uuid).into_iter().find(|d| of(d).is_some_and(|p| p.is_empty() || pn_model::saves::gone(Path::new(&p))));
        if let Some(d) = old {
            let _ = std::fs::rename(d, &h);
        }
    }
    if std::fs::create_dir_all(&h).is_ok() && std::fs::read_to_string(h.join("path")).unwrap_or_default() != p.path {
        let _ = write_atomic(&h.join("path"), p.path.as_bytes());
        crate::others::moved()
    }
}
/// What happened beside the edits of a project and cannot be undone: an agent replaced a file, a project changed hands. Newest first.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Notice {
    /// Seconds since 1970.
    pub at: u64,
    pub actor: String,
    pub text: String,
}
pub fn notices(p: &Project) -> Vec<Notice> {
    std::fs::read(home(p).join("notices")).ok().and_then(|b| read_notices(&b)).unwrap_or_default()
}
/// (Of a project that is locked they are so too.)
fn read_notices(b: &[u8]) -> Option<Vec<Notice>> {
    let v: serde_json::Value = serde_json::from_slice(b).ok()?;
    match v["sealed"].is_object() {
        true => serde_json::from_str(&pn_model::sealed::line_opened(&v)?).ok(),
        false => serde_json::from_value(v).ok(),
    }
}
fn write_notices(p: &Project, all: &[Notice]) -> Result<()> {
    let text = json!(all).to_string();
    let text = p.sealed.as_ref().map_or(Ok(text.clone()), |id| pn_model::sealed::line(&text, id, &p.uuid))?;
    write_atomic(&home(p).join("notices"), text.as_bytes())
}
/// The project was locked with a key: whatever Pounce has kept of it up to now is locked with it, as of the moment that it is of (its older states, copies of its
/// timelines, work that is in no file or was thrown away and is still there, what happened beside its edits); its steps are in no file then. How many were, and
/// what could not be.
pub(crate) fn lock(p: &Project, key: &str) -> (usize, Vec<PathBuf>) {
    let points = of_project(p);
    let mut files: std::collections::BTreeSet<PathBuf> = points.own.into_iter().map(|x| x.path).chain(points.others.into_iter().filter(|o| o.same_origin).map(|o| o.path)).collect();
    fn walk(d: &Path, deep: u32, out: &mut std::collections::BTreeSet<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() && deep < 6 => walk(&e.path(), deep + 1, out),
                Ok(t) if t.is_file() => _ = out.insert(e.path()),
                _ => {}
            }
        }
    }
    let all = pn_base::support_path();
    for d in [home(p), all.join("Autosave"), all.join("Unsaved"), all.join("Removed")] {
        walk(&d, 0, &mut files)
    }
    let (mut n, mut left) = (0, vec![]);
    for f in files.into_iter().filter(|f| identity(f).is_some_and(|i| i.0 == p.uuid) && !pn_model::sealed::is(f)) {
        match pn_model::sealed::lock(&f, key) {
            Ok(()) => n += 1,
            Err(e) => {
                logw!("versions", "{}: {e:#}", f.display());
                left.push(f)
            }
        }
    }
    let said = notices(p);
    if !said.is_empty() && let Err(e) = write_notices(p, &said) {
        logw!("versions", "notices: {e:#}");
        left.push(home(p).join("notices"))
    }
    let steps = home(p).join("steps");
    if std::fs::remove_file(&steps).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound) {
        left.push(steps)
    }
    (n, left)
}
pub(crate) fn notice(p: &Project, actor: &str, texts: &[String]) {
    let new = texts.iter().map(|t| Notice { at: unix_now(), actor: actor.into(), text: t.clone() });
    let f = home(p).join("notices");
    if f.exists() && std::fs::read(&f).ok().and_then(|b| read_notices(&b)).is_none() {
        // (what cannot be read is not written over)
        if let Err(e) = sys::rename_new(&f, &f.with_extension(format!("unread-{}", unix_now()))) {
            return logw!("versions", "notices: {e:#}");
        }
    }
    let all: Vec<Notice> = new.chain(notices(p)).take(200).collect();
    settle(p);
    if let Err(e) = write_notices(p, &all) {
        logw!("versions", "notices: {e:#}")
    }
}
const KEPT: &str = "Versions";
/// How often a restore point is made, seconds, and which stay.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Keeping {
    pub every: u64,
    pub sets: pn_model::backups::Sets,
}
impl Default for Keeping {
    fn default() -> Self {
        Keeping { every: 600, sets: pn_model::backups::Sets { newest: 50, hours: 24, days: pn_model::backups::DAYS, weeks: pn_model::backups::WEEKS } }
    }
}
/// As the settings of this Mac have it.
static KEEPING: Mutex<Option<Keeping>> = Mutex::new(None);
pub fn keeping() -> Keeping {
    KEEPING.lock().unwrap_or_default()
}
pub fn set_keeping(k: Keeping) {
    *KEEPING.lock() = Some(k)
}
fn dir_of(p: &Project) -> PathBuf {
    home(p).join(KEPT)
}
/// The kept states of a project, newest first, and what lies among them that is of another project (it was replaced by this one): never a
/// version, whatever it is called.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Points {
    pub own: Vec<Point>,
    pub others: Vec<Other>,
}
/// A state among them that is no version of this project.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Other {
    pub path: PathBuf,
    pub name: String,
    /// Of another copy of the same template (or of what was here before this file came back from elsewhere): it has the same identity, and it is not
    /// known that it is this film.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub same_origin: bool,
}
/// Newest first: kept points and the backups next to the project file.
pub fn points(p: &Project) -> Vec<Point> {
    of_project(p).own
}
pub fn of_project(p: &Project) -> Points {
    let beside = if p.path.is_empty() { vec![] } else { backups(Path::new(&p.path), Some(&p.uuid)) };
    sorted(scan(&[vec![(dir_of(p), "kept".into(), true)], beside].concat()), Some(p.uuid.clone()))
}
/// The same of a file that is not open and perhaps cannot be read.
pub fn points_at(file: &Path) -> Vec<Point> {
    of_file(file).own
}
pub fn of_file(file: &Path) -> Points {
    let file = &pn_model::guard::real(file).unwrap_or_else(|_| file.into());
    let of = |d: &Path| std::fs::read_to_string(d.join("path")).is_ok_and(|p| Path::new(&p) == file);
    // (a folder is called after the project and its place)
    let here = format!("-{:08x}", hash64(file.as_os_str().as_encoded_bytes(), 0) as u32);
    let homes: Vec<PathBuf> = pn_model::saves::projects().iter().filter(|n| n.ends_with(&here)).map(|n| projects().join(n)).filter(|d| of(d)).collect();
    let kept: Vec<Place> = homes.iter().map(|d| (d.join(KEPT), "kept".to_string(), true)).collect();
    // which project it is: what the file says, else what its folder in the library is called, else what its newest state says
    let home = || homes.iter().max_by_key(|d| modified(&d.join(KEPT))).and_then(|d| Some(d.file_name()?.to_str()?.rsplit_once('-')?.0.to_string()));
    let uuid = identity(file).map(|i| i.0).or_else(home).or_else(|| scan(&backups(file, None)).iter().find_map(|p| identity(&p.0.path)).map(|i| i.0));
    sorted(scan(&[kept, backups(file, uuid.as_deref())].concat()), uuid)
}
fn sorted(all: Vec<(Point, bool)>, uuid: Option<String>) -> Points {
    let mut out = Points::default();
    for (p, mine) in all {
        match identity(&p.path) {
            Some((id, _)) if Some(&id) == uuid.as_ref() && mine => out.own.push(p),
            Some((id, name)) => out.others.push(Other { path: p.path, name, same_origin: Some(&id) == uuid.as_ref() }),
            // what does not say whose it is belongs to nobody
            None => {}
        }
    }
    out
}
pub use pn_model::identity::{belongs_to, identity};
/// What another project (than `uuid`) has left where one begins: it stays, and this one does not write into it.
pub fn left_here(file: &Path, uuid: Option<&str>) -> Option<String> {
    let Points { own, others } = of_file(file);
    let all = others.into_iter().map(|o| o.path).chain(own.into_iter().map(|p| p.path));
    let v: Vec<(PathBuf, String)> = all.filter_map(|p| Some((identity(&p)?, p))).filter(|((u, _), _)| Some(u.as_str()) != uuid).map(|((_, n), p)| (p, n)).collect();
    let (first, name) = v.first()?;
    let n = v.iter().filter(|x| x.1 == *name).count();
    let more = if n < v.len() { " and others" } else { "" };
    let f = file.display();
    Some(format!("backups of another project that was here ('{name}', {n} state{}{more}) stay in {}; project(op=versions, path={f}) lists them as other_projects, project(op=open, path) opens one as a copy", if n == 1 { "" } else { "s" }, first.parent().unwrap_or(first).display()))
}
/// A thing that is kept was opened as a copy: what it is, of which film, and how it is put back. The film, when it is there.
pub fn copy_told(o: &mut Value, path: &Path) -> Option<pn_model::saves::Found> {
    use pn_model::saves::{self, Kept};
    let Some(f) = saves::found(path) else { return None };
    let when = sys::local_time(f.at as i64);
    let film = f.film.as_ref();
    let id = film.and_then(|x| of_file(x).own.into_iter().find(|p| pn_model::guard::same(&p.path, path))).map(|p| p.id);
    let (kind, what) = match f.kept {
        Kept::Backup => ("backup", format!("a backup of {{film}}, as it was saved at {when}")),
        Kept::Version => ("version", format!("a version of {{film}} that was kept at {when}")),
        Kept::Work => ("work", format!("unsaved work of {{film}}, of {when}")),
        Kept::Removed => ("removed", "what was thrown away, or saved by who took it up: it is kept for 30 days from then".to_string()),
    };
    let was = f.was.as_ref().map_or_else(|| format!("'{}'", f.name), |w| w.display().to_string());
    let what = what.replace("{film}", &film.map_or(was.clone(), |x| x.display().to_string()));
    let back = match (film, &f.maybe[..]) {
        (Some(x), _) => {
            let x = x.display();
            let place = id.as_ref().map_or(String::new(), |i| format!("project(op=open, path={x}, version={i}) opens it in the place of the film; "));
            format!("{place}project(op=save_as, path={x}, overwrite=true) puts it there (the film as it is goes into the backups), another path keeps both")
        }
        (None, []) if f.was.as_ref().is_some_and(|w| !saves::gone(w) && identity(w).is_none()) => format!("{was} cannot be read now; project(op=save_as, path) into another file makes it a film"),
        (None, []) => "the film is not there any more; project(op=save_as, path) makes it a film again".into(),
        (None, v) => {
            let of = match v {
                [x] => format!("whether {} is its film or a copy of it", x.display()),
                v => format!("of which film it is, of {}", v.iter().map(|x| x.display().to_string()).collect::<Vec<_>>().join(" or ")),
            };
            let word = if f.kept == Kept::Work { "when a person says that it is that one, project(op=save_as, path, overwrite=true) puts it there (it needs their right to replace the file; what stands there is kept apart)" } else { "a person can put it there" };
            format!("nobody can tell {of}: project(op=save_as, path) into another file keeps all; {word}")
        }
    };
    o["copy_of"] = json!({"kind": kind, "file": path, "film": film, "version": id, "unix": f.at});
    o["note"] = json!(format!("{what}. it is opened as a copy without a file, and nothing is saved into it. {back}"));
    Some(f)
}
/// The version that a caller means, of those there are: by path, by id, or "1" for "backup:1". Nothing else is one.
pub fn version_of(file: &Path, p: &Points, given: &str) -> Result<PathBuf> {
    let path = abs_path(given);
    let id = |x: &Point| x.id == given || x.id == format!("backup:{given}");
    if let Some(x) = p.own.iter().find(|x| id(x) || pn_model::guard::same(&x.path, &path)) {
        return Ok(x.path.clone());
    }
    let name = file_name(&file.to_string_lossy()).to_string();
    let there = p.own.iter().take(8).map(|x| format!("{} ({})", x.id, sys::local_time(x.at as i64))).collect::<Vec<_>>().join(", ");
    let list = if there.is_empty() { "there are none".into() } else { format!("there are {there}; project(op=versions) lists them") };
    let mine: Vec<String> = p.own.iter().filter_map(|x| identity(&x.path)).map(|i| i.0).chain(identity(file).map(|i| i.0)).collect();
    if let Some((_, other)) = identity(&path).filter(|(u, _)| !mine.contains(u)) {
        bail!("{} is another project ('{other}'), not a version of {name}: {list}. project(op=open, path={}) opens it as what it is", path.display(), path.display());
    }
    bail!("{given} is not one of the versions of {name}: {list}")
}
/// A folder, what its states are called, and whether they are of this film.
type Place = (PathBuf, String, bool);
/// The folders with states of a project beside its file, and where it was before, with what their states are called: the one that it writes into, others
/// by the name that it had there; and the one that it shared with files of the same stem in versions before (which may hold a state that was not turned
/// in when a process died).
fn backups(file: &Path, uuid: Option<&str>) -> Vec<Place> {
    let file = &pn_model::guard::real(file).unwrap_or_else(|_| file.into());
    let mut used: Vec<String> = vec![];
    let mut named = |(d, mine): (PathBuf, bool)| {
        let kind = if d.to_string_lossy().ends_with(".backups") { "older" } else { "backup" };
        let film = pn_model::saves::film_of(&d);
        let film = file_name(&film.to_string_lossy()).to_string();
        let mut n = kind.to_string();
        for k in 1.. {
            if !used.contains(&n) {
                break;
            }
            n = if k == 1 { format!("{kind}@{film}") } else { format!("{kind}@{film} {k}") };
        }
        used.push(n.clone());
        (d, n, mine)
    };
    pn_model::saves::all(file, uuid).into_iter().map(&mut named).collect()
}
fn scan(dirs: &[Place]) -> Vec<(Point, bool)> {
    let mut v: Vec<(Point, bool)> = vec![];
    for (d, called, mine) in dirs {
        // (one that was not turned in when a process died)
        let saves = !called.starts_with("kept");
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "pounce") || saves && path.file_name().is_some_and(|n| n == "replaced") {
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let named = pn_model::backups::named(&path);
                let id = format!("{called}:{stem}");
                v.push((Point { id, at: named.or(modified(&path)).unwrap_or(0), bytes: e.metadata().map_or(0, |m| m.len()), path }, *mine));
            }
        }
    }
    // of the same second in the order in which they were turned
    let place = |p: &Point| p.id.rsplit(':').next().and_then(|n| n.parse::<u64>().ok()).filter(|n| *n < 1_000_000).unwrap_or(0);
    v.sort_by_key(|p| (std::cmp::Reverse(p.0.at), place(&p.0)));
    v
}
/// Keep a restore point: `always`, or only when the newest one is old enough (ten minutes), and never one that is like the newest. So many of the newest
/// stay, and of what is older the last one of an hour, of a day and of a week (`Keeping`, `backups::aged_by`).
pub fn keep(p: &Project, always: bool) -> Result<Option<PathBuf>> {
    keep_at(p, always, unix_now(), &keeping())
}
fn keep_at(p: &Project, always: bool, now: u64, k: &Keeping) -> Result<Option<PathBuf>> {
    let d = dir_of(p);
    let mut have: Vec<u64> =
        std::fs::read_dir(&d).into_iter().flatten().flatten().filter_map(|e| e.path().file_stem()?.to_str()?.parse().ok()).collect();
    have.sort_unstable();
    if have.last().is_some_and(|l| *l >= now || (!always && l + k.every > now)) {
        return Ok(None);
    }
    std::fs::create_dir_all(&d)?;
    let base = Path::new(&p.path).parent().filter(|b| !b.as_os_str().is_empty());
    let text = pn_model::serialize::project_bytes(p, base)?;
    if have.last().is_some_and(|l| std::fs::read(d.join(format!("{l}.pounce"))).is_ok_and(|b| b == text.as_bytes())) {
        return Ok(None);
    }
    let to = d.join(format!("{now}.pounce"));
    write_atomic(&to, text.as_bytes())?;
    pn_model::older::note_written(&to, text.as_bytes(), p.next_id);
    have.push(now);
    have.reverse();
    let stays = pn_model::backups::aged_by(&have, &k.sets);
    for (old, _) in have.iter().zip(stays).filter(|x| !x.1) {
        let _ = std::fs::remove_file(d.join(format!("{old}.pounce")));
    }
    Ok(Some(to))
}
/// Contents of `old` in the place of `p`: same file, same identity, ids never reused. The person's records of whose voice may be used go back with the person
/// alone; where anybody else brings a state back, they stay as they are.
pub fn bring_back(p: &mut Project, old: Project) {
    let (path, uuid, next, lane) = (p.path.clone(), p.uuid.clone(), p.next_id, p.lane);
    let (origins, last) = (p.origins.behind(&old.origins, old.next_id), old.next_id);
    let words = (!pn_model::decisions::by_hand()).then(|| p.consents.clone());
    *p = old;
    if let Some(w) = words {
        p.consents = w
    }
    (p.path, p.uuid, p.next_id, p.origins, p.lane) = (path, uuid, next, origins, lane);
    p.come_back(last);
}
/// What an archive has made so far; dropped before it is complete, all of it goes.
struct Made {
    /// Which files they are: what has the name of one by then may be another's.
    files: Vec<(PathBuf, Seen)>,
    /// In the order they were made.
    dirs: Vec<PathBuf>,
}
impl Made {
    fn dir(&mut self, d: &Path) -> Result<()> {
        let missing: Vec<&Path> = d.ancestors().take_while(|d| !d.exists()).collect();
        pn_base::ground::file(d)?;
        for d in missing.into_iter().rev() {
            std::fs::create_dir(d).with_context(|| format!("cannot create {}", d.display()))?;
            self.dirs.push(d.into());
        }
        ensure!(d.is_dir(), "cannot create {}: there is a file of that name", d.display());
        Ok(())
    }
}
impl Drop for Made {
    fn drop(&mut self) {
        for (f, is) in self.files.drain(..) {
            let _ = is.remove_exactly(&f);
        }
        // only what is empty then
        for d in self.dirs.drain(..).rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
}
/// Copies the project and the media it uses into `dir` (created, must be empty). Returns (project file, files copied, bytes). When it fails or
/// is cancelled, nothing of it is left.
pub fn archive(p: &Project, dir: &Path, media: bool, ctx: &Ctx) -> Result<(PathBuf, usize, u64)> {
    let mut made = Made { files: vec![], dirs: vec![] };
    let r = archive_into(p, dir, media, ctx, &mut made)?;
    made.files.clear();
    made.dirs.clear();
    Ok(r)
}
/// What an archive of the project does not have, in words.
pub fn not_archived(p: &Project, media: bool) -> Vec<String> {
    let mut out = vec![];
    let some = |l: &[String]| l.iter().take(12).cloned().collect::<Vec<_>>().join(", ") + if l.len() > 12 { ", ..." } else { "" };
    let are = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one} is") } else { format!("{n} {many} are") };
    if !media {
        out.push(format!("media are not in it, as asked ({})", p.media.len()))
    } else {
        let gone: Vec<String> = (p.media.values())
            .filter(|m| !m.path.is_empty() && (m.offline || pn_engine::relink::pictures_of(m).is_empty() && !Path::new(&m.path).is_file()))
            .map(|m| format!("{} (media:{})", m.name, m.id))
            .collect();
        if !gone.is_empty() {
            out.push(format!("{} not there and not in it: {}", are(gone.len(), "media", "media"), some(&gone)))
        }
        // (whoever wrote the film: what it calls a recording and is none stays where it is)
        for m in p.media.values().filter(|m| !m.offline) {
            let run = pn_engine::relink::pictures_of(m);
            let own = if run.is_empty() { vec![PathBuf::from(&m.path)] } else { run };
            let all = own.iter().map(|f| (f, Is::Recording(m)));
            let proxy = PathBuf::from(&m.proxy_path);
            for (f, is) in all.chain([(&proxy, Is::Proxy)]).filter(|x| x.0.is_file()) {
                if let Err(e) = looked::at(is, f) {
                    out.push(format!("{} of {} (media:{}): {e:#}", file_name(&f.to_string_lossy()), m.name, m.id))
                }
            }
        }
        for m in p.media.values().filter(|m| !m.offline) {
            let there = pn_engine::relink::pictures_of(m).len();
            if let (Pictures::Run { frames, .. }, true) = (m.pictures(), there > 0) {
                let n = (frames as usize).saturating_sub(there);
                if n > 0 {
                    out.push(format!("{} of {} (media:{}) are not there and not in it", if n == 1 { "1 picture".into() } else { format!("{n} pictures") }, m.name, m.id))
                }
            }
        }
    }
    let luts: Vec<String> = pn_engine::luts::files(p, true).into_iter().map(String::from).collect();
    if !luts.is_empty() {
        out.push(format!("{} not in it: {}", are(luts.len(), "LUT file", "LUT files"), some(&luts)))
    }
    if !p.stills.is_empty() {
        out.push(format!("the picture of {} still{} not in it (the grades are)", p.stills.len(), if p.stills.len() == 1 { " is" } else { "s are" }))
    }
    let mut fonts: Vec<String> = vec![];
    for s in p.sequences.values() {
        let all = s.subs.iter().map(|t| t.style.text("font")).chain(s.tracks().flat_map(|t| &t.clips).map(|c| c.gen_params.text("font")));
        for f in all.filter(|f| !f.is_empty()) {
            if !fonts.iter().any(|x| x == f) {
                fonts.push(f.into())
            }
        }
    }
    if !fonts.is_empty() {
        out.push(format!("fonts are not in it: {}", some(&fonts)))
    }
    let gone: Vec<String> = pn_engine::carry::along::of(p).missing.into_iter().map(|m| m.0).collect();
    if !gone.is_empty() {
        out.push(format!("{} not in the library of this Mac and not in it: {}", are(gone.len(), "template of a graphic", "templates of graphics"), some(&gone)))
    }
    out
}
/// One file, as long as it is wanted.
fn copy(f: &Path, to: &Path, dir: &Path, ctx: &Ctx, made: &mut Made) -> Result<()> {
    let was = std::fs::symlink_metadata(to).is_ok();
    let r = sys::copy_file(f, to, &|| !(ctx.cancelled)());
    // (also a part of one; never what lay there)
    if !was && r.as_ref().err().is_none_or(|e| e.kind() != std::io::ErrorKind::AlreadyExists) {
        made.files.extend(Seen::of(to).map(|s| (to.into(), s)))
    }
    ensure!(r.is_ok() || !(ctx.cancelled)(), "cancelled; nothing is left in {}", dir.display());
    r.with_context(|| format!("cannot copy {}", f.display()))
}
fn archive_into(p: &Project, dir: &Path, media: bool, ctx: &Ctx, made: &mut Made) -> Result<(PathBuf, usize, u64)> {
    let taken = std::fs::read_dir(dir).is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.'))));
    ensure!(!taken, "{} is not empty; choose another folder", dir.display());
    let mut files: Vec<(PathBuf, u64)> = vec![];
    if media {
        for m in p.media.values().filter(|m| !m.offline) {
            let own = if pn_engine::relink::pictures_of(m).is_empty() { &m.path } else { "" };
            for (f, is) in [(own, Is::Recording(m)), (&m.proxy_path, Is::Proxy)].into_iter().filter(|f| !f.0.is_empty()) {
                let f = PathBuf::from(f);
                if let Ok(x) = std::fs::metadata(&f) {
                    if x.is_file() && !files.iter().any(|y| y.0 == f) && looked::at(is, &f).is_ok() {
                        files.push((f, x.len()))
                    }
                }
            }
        }
    }
    // the pictures of a sequence keep their names, so each has a folder of its own
    let runs: Vec<(Id, Vec<PathBuf>)> =
        p.media.values().filter(|m| media && !m.offline).map(|m| (m.id, pn_engine::relink::pictures_of(m).into_iter().filter(|f| looked::at(Is::Recording(m), f).is_ok()).collect::<Vec<_>>())).filter(|r| !r.1.is_empty()).collect();
    let size = |f: &PathBuf| std::fs::metadata(f).map_or(0, |m| m.len());
    let total: u64 = files.iter().map(|f| f.1).sum::<u64>() + runs.iter().flat_map(|r| &r.1).map(size).sum::<u64>();
    if let Some(free) = sys::free_space(dir) {
        ensure!(free > total + (64 << 20), "{} needs {} GB but only {} GB are free", dir.display(), total >> 30, free >> 30);
    }
    made.dir(dir)?;
    let store = dir.join("Media");
    let mut q = p.clone();
    let mut done = 0u64;
    let mut placed: Vec<(PathBuf, PathBuf)> = vec![];
    for (f, n) in &files {
        ensure!(!(ctx.cancelled)(), "cancelled; nothing is left in {}", dir.display());
        (ctx.progress)(done as f64 / total.max(1) as f64, file_name(&f.to_string_lossy()));
        made.dir(&store)?;
        let name = file_name(&f.to_string_lossy()).to_string();
        // under a name of its own first: what comes into the folder meanwhile is not written over
        let part = store.join(format!(".{}.part", pn_model::new_uuid()));
        copy(f, &part, dir, ctx, made)?;
        let mut to = store.join(&name);
        let mut k = 2;
        loop {
            match sys::rename_new(&part, &to) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => to = store.join(format!("{} {k}.{}", file_stem(&name), file_ext(&name))),
                Err(e) => return Err(e).with_context(|| format!("cannot write {}", to.display())),
            }
            k += 1;
        }
        if let Some(l) = made.files.last_mut() {
            l.0 = to.clone()
        }
        done += n;
        placed.push((f.clone(), to));
    }
    let mut count = placed.len();
    for (id, pictures) in &runs {
        let Some(m) = q.media.get_mut(id) else { continue };
        let name = file_stem(&m.path).trim_end_matches(|c: char| c.is_ascii_digit() || "%#.".contains(c)).to_string();
        let name = if name.is_empty() { "sequence".to_string() } else { name };
        let mut to = store.join(&name);
        let mut k = 2;
        while to.exists() {
            to = store.join(format!("{name} {k}"));
            k += 1;
        }
        made.dir(&store)?;
        made.dir(&to)?;
        for f in pictures {
            ensure!(!(ctx.cancelled)(), "cancelled; nothing is left in {}", dir.display());
            (ctx.progress)(done as f64 / total.max(1) as f64, file_name(&f.to_string_lossy()));
            let Some(n) = f.file_name() else { continue };
            copy(f, &to.join(n), dir, ctx, made)?;
            done += size(f);
            count += 1;
        }
        let m = Arc::make_mut(m);
        m.path = to.join(file_name(&m.path)).to_string_lossy().into_owned();
    }
    for m in q.media.values_mut() {
        let m = Arc::make_mut(m);
        for f in [&mut m.path, &mut m.proxy_path] {
            if let Some((_, to)) = placed.iter().find(|x| x.0 == Path::new(f.as_str())) {
                *f = to.to_string_lossy().into_owned()
            }
        }
    }
    // the templates of graphics, as the library of graphics keeps them: what a graphic draws on another Mac (title-html)
    for (to, from) in pn_engine::carry::along::of(&q).files {
        ensure!(!(ctx.cancelled)(), "cancelled; nothing is left in {}", dir.display());
        let at = dir.join(to);
        made.dir(at.parent().unwrap_or(dir))?;
        copy(&from, &at, dir, ctx, made)?;
        count += 1;
    }
    let file = dir.join(format!("{}.pounce", part_of(&p.name, "Project")));
    q.path = file.to_string_lossy().into_owned();
    pn_model::serialize::prepare(&q, &file, Taken::Fail)?.commit(false)?;
    Ok((file, count, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archive_is_self_contained() {
        let d = std::env::temp_dir().join(format!("pounce-archive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        for s in ["a", "b"] {
            std::fs::write(d.join(s).join("x.mov"), format!("\0\0\0\x08ftyp{s}")).unwrap();
        }
        let mut p = Project { name: "P/1".into(), ..Default::default() };
        for s in ["a", "b"] {
            p.add_media(MediaItem { path: d.join(s).join("x.mov").to_string_lossy().into_owned(), name: "x".into(), ..Default::default() });
        }
        let (f, n, bytes) = archive(&p, &d.join("out"), true, &Ctx::none()).unwrap();
        assert_eq!((n, bytes), (2, 18));
        let q = pn_model::serialize::load_project(&f).unwrap();
        let mut texts: Vec<String> = q.media.values().map(|m| std::fs::read_to_string(&m.path).unwrap()).collect();
        texts.sort();
        assert_eq!(texts, ["\0\0\0\x08ftypa", "\0\0\0\x08ftypb"], "files with the same name stay apart");
        assert!(q.media.values().all(|m| m.path.contains("/out/Media/")));
        assert!(archive(&p, &d.join("out"), true, &Ctx::none()).unwrap_err().to_string().contains("not empty"));
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Two projects beside each other, whatever their names end with, have restore points of their own; those of versions before, which shared a
    /// folder, are found and read.
    #[test]
    fn every_project_file_has_its_own_restore_points() {
        let d = std::env::temp_dir().join(format!("pounce-saves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let files = ["film.v1", "film.v2", "film.pounce", "film", "film.pounce.v2"].map(|n| d.join(n));
        let docs: Vec<_> = files
            .iter()
            .map(|f| {
                let doc = pn_model::Document::new(Project { name: "n".into(), ..Default::default() });
                doc.save(Some(f)).unwrap();
                doc
            })
            .collect();
        // what a version before left: one folder for the files of a stem, with states of all of them and one that was not turned in
        let shared = d.join(".film.backups");
        std::fs::create_dir(&shared).unwrap();
        for (i, f) in files[..4].iter().enumerate() {
            std::fs::copy(f, shared.join(format!("{}.pounce", i + 1))).unwrap();
        }
        std::fs::copy(&files[1], shared.join("replaced")).unwrap();
        let was: Vec<_> = std::fs::read_dir(&shared).unwrap().flatten().map(|e| (e.path(), std::fs::read(e.path()).unwrap())).collect();
        // more saves of one than there are places, and one of each other
        for (k, n) in [(0, 1), (1, 1), (2, 1), (3, 1), (4, 1), (1, 9)] {
            for i in 0..n {
                docs[k].edit("x", "", |p| Ok(p.notes = format!("{k} {i}"))).unwrap();
                docs[k].save(None).unwrap();
            }
        }
        for (k, f) in files.iter().enumerate() {
            let p = of_file(f);
            assert_eq!(p, of_project(&docs[k].snapshot()), "{}", f.display());
            let ids: Vec<&str> = p.own.iter().map(|x| x.id.as_str()).collect();
            let want = |n: usize| -> Vec<String> { (1..=n).map(|i| format!("backup:{i}")).collect() };
            for w in want(if k == 1 { 5 } else { 1 }) {
                assert!(ids.contains(&w.as_str()), "{}: {ids:?}", f.display());
            }
            let old: Vec<&&str> = ids.iter().filter(|i| i.starts_with("older:")).collect();
            assert_eq!(old.len(), [1, 2, 1, 1, 0][k], "{}: {ids:?}", f.display());
            // every one is a state of this very project, and opens as a version of it
            let uuid = identity(f).unwrap().0;
            for x in &p.own {
                assert_eq!(identity(&x.path).unwrap().0, uuid, "{}", x.path.display());
                assert_eq!(version_of(f, &p, &x.id).unwrap(), x.path);
                docs[k].switch(pn_model::Ready::older(f, &x.path).unwrap());
            }
        }
        // what there was stays as it was
        for (f, bytes) in was {
            assert!(std::fs::read(&f).unwrap() == bytes, "{}", f.display());
        }
        drop(docs);
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Somebody puts files into the folder while it is copied: they stay as they are.
    #[test]
    fn an_archive_writes_over_nothing_that_comes_meanwhile() {
        let d = std::env::temp_dir().join(format!("pounce-archive-meanwhile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // (as movies begin)
        std::fs::write(d.join("x.mov"), "\0\0\0\x08ftypx").unwrap();
        std::fs::write(d.join("y.mov"), "\0\0\0\x08ftypy").unwrap();
        let mut p = Project { name: "P".into(), ..Default::default() };
        for n in ["x.mov", "y.mov"] {
            p.add_media(MediaItem { path: d.join(n).to_string_lossy().into_owned(), name: n.into(), ..Default::default() });
        }
        let out = d.join("out");
        let come = |_: f64, n: &str| {
            std::fs::create_dir_all(out.join("Media")).unwrap();
            std::fs::write(out.join("Media").join(n), "theirs").unwrap();
        };
        let (f, n, _) = archive(&p, &out, true, &Ctx { progress: &come, ..Ctx::none() }).unwrap();
        let read = |n: &str| std::fs::read_to_string(out.join("Media").join(n)).unwrap();
        assert_eq!((n, read("x.mov").as_str(), read("y.mov").as_str(), read("x 2.mov").as_str(), read("y 2.mov").as_str()), (2, "theirs", "theirs", "\0\0\0\x08ftypx", "\0\0\0\x08ftypy"));
        assert!(pn_model::serialize::load_project(&f).unwrap().media.values().all(|m| m.path.ends_with(" 2.mov")));
        assert!(std::fs::read_dir(out.join("Media")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));
        // the name of the project is taken in the last moment: all that was copied goes, what came stays
        let out = d.join("second");
        let come = |_: f64, _: &str| std::fs::write(out.join("P.pounce"), "theirs").unwrap();
        assert!(archive(&p, &out, true, &Ctx { progress: &come, ..Ctx::none() }).is_err());
        assert_eq!((std::fs::read_to_string(out.join("P.pounce")).unwrap().as_str(), out.join("Media").exists()), ("theirs", false));
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Cancelled or failed half way: what it copied goes, what was there stays.
    #[test]
    fn an_archive_that_fails_leaves_nothing() {
        let d = std::env::temp_dir().join(format!("pounce-archive-no-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("there")).unwrap();
        std::fs::write(d.join("there/.hidden"), "theirs").unwrap();
        let mut p = Project { name: "P".into(), ..Default::default() };
        for s in ["a.mov", "b.mov"] {
            std::fs::write(d.join(s), format!("\0\0\0\x08ftyp{s}")).unwrap();
            p.add_media(MediaItem { path: d.join(s).to_string_lossy().into_owned(), name: s.into(), ..Default::default() });
        }
        let n = std::sync::atomic::AtomicUsize::new(0);
        let second = || n.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0;
        let cx = Ctx { cancelled: &second, ..Ctx::none() };
        for to in ["there", "new/deep"] {
            n.store(0, std::sync::atomic::Ordering::SeqCst);
            assert!(archive(&p, &d.join(to), true, &cx).unwrap_err().to_string().contains("nothing is left"));
        }
        pn_base::output::simulate_full(&d, Some(10));
        assert!(archive(&p, &d.join("there"), true, &Ctx::none()).is_err());
        pn_base::output::simulate_full(&d, None);
        let mut left: Vec<String> = std::fs::read_dir(d.join("there")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert!(left == [".hidden"] && !d.join("new").exists(), "{left:?}");
        assert!(d.join("a.mov").exists() && d.join("b.mov").exists(), "the media themselves");
        archive(&p, &d.join("there"), true, &Ctx::none()).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Restore points: none that is like the one before, the newest of them, and of what is older one of a day and of a week.
    #[test]
    fn restore_points_grow_old() {
        let _home = Home::new();
        let mut p = Project { uuid: pn_model::new_uuid(), path: "/nowhere/film.pounce".into(), ..Default::default() };
        let d = dir_of(&p);
        assert!(keep(&p, true).unwrap().is_some());
        let first = std::fs::read_dir(&d).unwrap().flatten().next().unwrap().path();
        std::fs::rename(&first, d.join("1795000000.pounce")).unwrap();
        assert!(keep(&p, true).unwrap().is_none(), "nothing has changed");
        // four months, five a day
        let start = 1_784_000_000u64;
        for day in 0..120u64 {
            for h in 0..5 {
                std::fs::write(d.join(format!("{}.pounce", start + day * 86_400 + h * 3600)), format!("{day} {h}")).unwrap();
            }
        }
        p.notes = "x".into();
        keep(&p, true).unwrap().unwrap();
        let mut left: Vec<u64> = std::fs::read_dir(&d).unwrap().flatten().map(|e| pn_model::backups::named(&e.path()).unwrap()).collect();
        left.sort();
        left.reverse();
        const KEEP: usize = 50;
        assert!(left.len() <= KEEP + pn_model::backups::DAYS + pn_model::backups::WEEKS && left.len() > KEEP + 8, "{}", left.len());
        assert!(left[KEEP..].windows(2).all(|w| w[0] - w[1] >= 6 * 86_400), "weeks: {:?}", &left[KEEP..]);
        assert_eq!(left[0] - left[1] > 86_400, true, "the one of now");
    }
    /// (core-backups) A clock of three days, a save every seven minutes of the working hours, some of which change nothing: what is kept at the end, and at
    /// every moment before it, are exactly the sets that are configured: so many of the newest, the last one of so many hours, of so many days. What is kept
    /// is whole and opens as a copy that is nobody's.
    #[test]
    fn three_days_leave_exactly_their_sets() {
        use pn_model::backups::Sets;
        let _home = Home::new();
        // (a Monday noon, whatever the zone is)
        let start = 1_784_548_800u64;
        for (n, k) in [
            Keeping { every: 600, sets: Sets { newest: 12, hours: 20, days: 3, weeks: 0 } },
            Keeping { every: 60, sets: Sets { newest: 3, hours: 6, days: 2, weeks: 1 } },
            Keeping { every: 1800, sets: Sets { newest: 1, hours: 0, days: 0, weeks: 0 } },
            Keeping { every: 600, sets: Sets { newest: 0, hours: 100, days: 0, weeks: 0 } },
            Keeping::default(),
        ]
        .into_iter()
        .enumerate()
        {
            let mut p = Project { uuid: pn_model::new_uuid(), path: format!("/nowhere/film {n}.pounce"), ..Default::default() };
            let d = dir_of(&p);
            let on_disk = || -> Vec<u64> {
                let mut v: Vec<u64> = std::fs::read_dir(&d).into_iter().flatten().flatten().filter_map(|e| pn_model::backups::named(&e.path())).collect();
                v.sort_by_key(|t| std::cmp::Reverse(*t));
                v
            };
            // what ought to be there of everything that was made, newest first, worked out from the words of the sets
            let want = |made: &[u64]| -> Vec<u64> {
                let local = |t: u64| sys::local_time(t as i64);
                let all: Vec<u64> = made.iter().rev().copied().collect();
                let last_of = |of: &dyn Fn(u64) -> String, n: usize| -> Vec<u64> {
                    let mut seen: Vec<String> = vec![];
                    let mut v = vec![];
                    for t in &all {
                        if !seen.contains(&of(*t)) && seen.len() < n {
                            seen.push(of(*t));
                            v.push(*t)
                        }
                    }
                    v
                };
                let hours = last_of(&|t| local(t)[..13].to_string(), k.sets.hours);
                let days = last_of(&|t| local(t)[..10].to_string(), k.sets.days);
                let kept: Vec<String> = days.iter().map(|t| local(*t)[..10].to_string()).collect();
                // of one week there is at most one day more than those
                let weeks = all.iter().find(|t| !kept.contains(&local(**t)[..10].to_string())).copied().filter(|_| k.sets.weeks > 0);
                all.iter().copied().enumerate().filter(|(i, t)| *i < k.sets.newest || hours.contains(t) || days.contains(t) || weeks == Some(*t)).map(|x| x.1).collect()
            };
            let (mut made, mut asked): (Vec<u64>, u64) = (vec![], 0);
            for i in 0..(3 * 24 * 60 / 7) as u64 {
                let now = start + i * 7 * 60 + i % 5;
                // nobody works at night
                if !(8..20).contains(&((now - start) / 3600 % 24)) {
                    continue;
                }
                asked += 1;
                if i % 3 != 0 {
                    p.notes = format!("change {i}");
                }
                let had = made.last().copied();
                if keep_at(&p, false, now, &k).unwrap().is_some() {
                    assert!(had.is_none_or(|l| now - l >= k.every), "{n}: two within {} s", k.every);
                    made.push(now);
                } else {
                    // it was too soon, or nothing had changed
                    let same = || std::fs::read_to_string(d.join(format!("{}.pounce", had.unwrap()))).is_ok_and(|t| t.contains(&p.notes) || p.notes.is_empty());
                    assert!(had.is_some_and(|l| now - l < k.every) || k.sets.newest == 0 || same(), "{n}: {now} was not kept");
                }
                if i % 50 == 0 {
                    assert_eq!(on_disk(), want(&made), "{n} after {} h", (now - start) / 3600);
                }
            }
            assert_eq!(on_disk(), want(&made), "{n}");
            assert!(made.len() > 40 && (made.len() as u64) < asked, "{n}: {} of {asked}", made.len());
            for t in on_disk() {
                let q = pn_model::serialize::load_project(&d.join(format!("{t}.pounce"))).unwrap();
                assert_eq!(q.uuid, p.uuid);
            }
        }
    }
    #[test]
    fn a_copy_has_a_place_of_its_own() {
        let d = std::env::temp_dir().join(format!("pounce-home-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let at = |n: &str| d.join(n).to_string_lossy().into_owned();
        let mut a = Project { uuid: pn_model::new_uuid(), ..Default::default() };
        // without a file, then saved: the same folder under another name
        settle(&a);
        std::fs::write(home(&a).join("steps"), "x").unwrap();
        a.path = at("a.pounce");
        std::fs::write(&a.path, "").unwrap();
        settle(&a);
        assert_eq!(std::fs::read_to_string(home(&a).join("steps")).unwrap(), "x");
        // a copy beside it begins anew
        let b = Project { path: at("b.pounce"), ..a.clone() };
        std::fs::write(&b.path, "").unwrap();
        settle(&b);
        assert_ne!(home(&a), home(&b));
        assert!(!home(&b).join("steps").exists() && home(&a).join("steps").exists());
        // the file was moved: what was kept comes along
        let c = Project { path: at("c.pounce"), ..a.clone() };
        std::fs::rename(&a.path, &c.path).unwrap();
        settle(&c);
        assert!(home(&c).join("steps").exists() && !home(&a).exists());
        for p in [&b, &c] {
            let _ = std::fs::remove_dir_all(home(p));
        }
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn bringing_back_keeps_identity() {
        let mut now = Project { path: "/x/p.pounce".into(), uuid: "u".into(), next_id: 90, name: "now".into(), ..Default::default() };
        bring_back(&mut now, Project { name: "old".into(), next_id: 12, ..Default::default() });
        assert_eq!((now.path.as_str(), now.uuid.as_str(), now.next_id, now.name.as_str()), ("/x/p.pounce", "u", 90, "old"));
    }
}
