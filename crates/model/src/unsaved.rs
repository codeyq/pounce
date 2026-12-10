//! Work that is in no file. It belongs to who made it, until that person or agent saves it, takes it up again, or throws it away: no other session
//! writes over it, moves it or removes it.
//!
//! - Servers keep it in `Autosave`, the window in the folder of the project (`Projects/…/journal*.pounce`). Every opening of a project has a file of its
//!   own; what it has saved, or undone, it removes itself.
//! - Who opens a project is told of the work that belongs to its file (`of_file`), whoever made it and however the session ended.
//! - Work that was taken up and saved, and what somebody has thrown away, lies in `Removed` for a month.
use crate::identity;
use crate::whose::{Begun, Whose};
use parking_lot::Mutex;
use pn_base::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Where servers keep it.
pub fn folder() -> PathBuf {
    support_dir().join("Autosave")
}
/// How long what was taken or thrown away is kept, days.
const MONTH: u64 = 30;

// ------------------------------------------------------------------ openings
static OPEN: Mutex<BTreeMap<String, Option<Held>>> = Mutex::new(BTreeMap::new());
/// A file that is locked as long as an opening lives: other processes see that it does. A process that ends lets go of it, however it ends.
struct Held(#[allow(dead_code)] std::fs::File, PathBuf);
impl Drop for Held {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.1);
    }
}
fn held(id: &str) -> PathBuf {
    support_dir().join("Open").join(id)
}
/// From now on others see that this opening lives. False: the volume cannot do that.
pub(crate) fn hold(id: &str) -> bool {
    let mut g = OPEN.lock();
    let Some(h) = g.get_mut(id) else { return false };
    if h.is_none() {
        let f = held(id);
        let made = f.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok());
        // what processes that ended have left, once
        static SWEPT: std::sync::Once = std::sync::Once::new();
        SWEPT.call_once(|| {
            for e in f.parent().into_iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()) {
                e.file_name().to_str().filter(|n| safe_name(n)).map(lives);
            }
        });
        // (locked before it has the name under which others look)
        let part = f.with_extension("part");
        let locked = || std::fs::File::create(&part).ok().filter(|x| x.try_lock().is_ok() && std::fs::rename(&part, &f).is_ok());
        *h = made.then(locked).flatten().map(|x| Held(x, f.clone()));
    }
    h.is_some()
}
/// An opening of another process.
fn lives(id: &str) -> bool {
    let f = held(id);
    let x = match std::fs::File::open(&f) {
        Ok(x) => x,
        Err(e) => return e.kind() != std::io::ErrorKind::NotFound,
    };
    match x.try_lock_shared() {
        Err(std::fs::TryLockError::WouldBlock) => true,
        // its process has ended
        Ok(()) => {
            let _ = std::fs::remove_file(&f);
            false
        }
        // what cannot be asked is not let go of
        Err(_) => true,
    }
}
/// One opening of a project in this process; its files carry the name.
#[derive(Debug, Default)]
pub(crate) struct Opening(String);
impl Opening {
    pub fn new() -> Opening {
        let o = Opening(format!("{:010x}", hash64(crate::new_uuid().as_bytes(), std::process::id() as u64) & 0xff_ffff_ffff));
        OPEN.lock().insert(o.0.clone(), None);
        o
    }
    pub fn id(&self) -> &str {
        &self.0
    }
}
impl Drop for Opening {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            let gone = OPEN.lock().remove(&self.0);
            drop(gone)
        }
    }
}

// ------------------------------------------------------------------ what there is
/// A state of a project that a session has not saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub file: PathBuf,
    /// The project file that it belongs to.
    pub of: Option<PathBuf>,
    pub uuid: String,
    pub name: String,
    /// "person", "agent:<client>"; empty: an earlier version wrote it.
    pub who: Vec<String>,
    /// Edits since the last save; None: an earlier version wrote it.
    pub edits: Option<u64>,
    /// Seconds since 1970.
    pub at: u64,
    pub bytes: u64,
    /// The process that has it open.
    pub open: Option<u32>,
    /// Its file was written after it.
    pub file_is_newer: bool,
    /// Of the window.
    pub window: bool,
    /// An older version that was opened and not changed: a copy of what is kept.
    pub copy: bool,
    /// The opening that wrote it, and which of its states this is.
    pub session: String,
    pub rev: u64,
    /// What it says of the film that it was begun from.
    pub begun: Begun,
    /// What that held, when the work was made from it.
    pub base: Option<u64>,
    /// Told of a film: it is known that it is of this one, and not of another copy of the same template.
    pub sure: bool,
}
impl Work {
    pub(crate) fn from(&self) -> Option<crate::whose::From<'_>> {
        Some(crate::whose::From { uuid: &self.uuid, path: self.of.as_deref()?, begun: &self.begun })
    }
}
fn safe_name(s: &str) -> bool {
    s.len() == 10 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
/// The header, wherever it stands: earlier versions of the window wrote it at the end.
fn header(file: &Path, window: bool) -> Option<Value> {
    identity::journal(file).or_else(|| {
        let v: Value = window.then(|| serde_json::from_slice(&pn_base::bounded::read(file, pn_base::bounded::PROJECT).ok()?).ok())??;
        v.get("journal").filter(|j| j.is_object()).cloned()
    })
}
fn written(f: &Path) -> Option<std::time::Duration> {
    std::fs::metadata(f).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()
}
/// None: it is no such work.
pub fn read(file: &Path) -> Option<Work> {
    let plain = std::fs::symlink_metadata(file).ok().filter(|m| m.is_file())?;
    let window = file.file_name().is_some_and(|n| n.to_string_lossy().starts_with("journal"));
    let (uuid, name) = identity::identity(file)?;
    let id = uuid.clone();
    let j = header(file, window)?;
    let path = |k: &str| j[k].as_str().filter(|p| !p.is_empty()).map(PathBuf::from);
    let of = path("path").or_else(|| path("of"));
    let pid = j["pid"].as_i64().unwrap_or(0) as i32;
    let alive = || j["boot"] == sys::boot_id() && pid > 0 && sys::process_alive(pid);
    let open = match j["session"].as_str() {
        Some(s) if pid as u32 == std::process::id() => OPEN.lock().contains_key(s),
        Some(s) if j["held"] == true && safe_name(s) => lives(s),
        // of a version before: it has the project, or it has no file that could say so
        Some(_) => alive() && of.as_ref().is_none_or(|f| crate::lock::holder(f).is_some_and(|h| h.pid == pid)),
        None => false,
    };
    let t = written(file).unwrap_or_default();
    Some(Work {
        file: file.into(),
        uuid,
        name,
        who: j["who"].as_array().into_iter().flatten().filter_map(|w| Some(w.as_str()?.to_string())).collect(),
        edits: j["edits"].as_u64(),
        at: j["at"].as_u64().unwrap_or(t.as_secs()),
        bytes: plain.len(),
        open: open.then_some(pid as u32),
        // (another film may have the place now)
        file_is_newer: of.as_deref().filter(|f| identity::identity(f).is_none_or(|i| i.0 == id)).and_then(written).is_some_and(|f| f > t),
        of,
        window,
        copy: j["by"] == "nobody",
        session: j["session"].as_str().unwrap_or("").into(),
        rev: j["rev"].as_u64().unwrap_or(0),
        begun: Begun::read(&j),
        base: j["base"].as_str().and_then(|b| u64::from_str_radix(b, 16).ok()),
        sure: true,
    })
}
/// Everything, the newest first; what is newer than its file before what is not. Of one opening the newest state (the window has a journal, and what
/// was left for something else lies in `Autosave`).
pub fn all() -> Vec<Work> {
    let mut v = files();
    let mut newest = BTreeMap::<String, ((u64, bool), PathBuf)>::new();
    for w in v.iter().filter(|w| !w.session.is_empty()) {
        // (of two that are the same the one that an agent was told of)
        let t = ((w.rev, !w.window), w.file.clone());
        let n = newest.entry(w.session.clone()).or_insert_with(|| t.clone());
        if t > *n {
            *n = t
        }
    }
    v.retain(|w| newest.get(&w.session).is_none_or(|n| n.1 == w.file));
    v
}
fn entries(d: &Path) -> Vec<PathBuf> {
    let v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    crate::saves::look(v.len() + 1);
    v
}
/// The journals in a folder of a project.
fn journals_in(d: &Path) -> Vec<PathBuf> {
    entries(d).into_iter().filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("journal"))).collect()
}
fn pointers() -> PathBuf {
    support_dir().join("Unsaved")
}
/// So long a pointer stays without a journal, seconds.
const EMPTY: u64 = 86_400;
fn age(f: &Path) -> u64 {
    std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(0, |a| a.as_secs())
}
/// Says that there are journals in the folder of a project, before one is written: those that there are, are found without a look into the folder of
/// every project there ever was.
pub fn point(home: &Path) -> Result<()> {
    let f = pointers().join(format!("{:016x}", hash64(home.as_os_str().as_encoded_bytes(), 0)));
    if std::fs::read_to_string(&f).is_ok_and(|s| Path::new(&s) == home) && age(&f) < EMPTY / 2 {
        return Ok(());
    }
    std::fs::create_dir_all(pointers())?;
    write_atomic(&f, home.as_os_str().as_encoded_bytes())
}
/// There is work of a project of this identity: its file is called after it, or lies in a folder that is.
pub(crate) fn any(uuid: &str) -> bool {
    let mark = format!("-{}", uuid.chars().take(8).collect::<String>());
    entries(&folder()).iter().any(|f| f.file_name().is_some_and(|n| n.to_string_lossy().contains(&mark))) || crate::saves::projects_of(uuid).iter().any(|d| !journals_in(d).is_empty())
}
/// The journals of windows. One whose folder was moved is looked for by the project. In all folders once a day: a version before may have left one.
fn journals() -> Vec<PathBuf> {
    let all = pointers().join("all");
    let mut v = BTreeSet::new();
    if std::fs::symlink_metadata(&all).is_err() || age(&all) > EMPTY || std::fs::read_dir(pointers()).is_err() {
        let dir = support_dir().join("Projects");
        let homes: Vec<(PathBuf, Vec<PathBuf>)> = crate::saves::projects().iter().map(|n| dir.join(n)).map(|d| (d.clone(), journals_in(&d))).filter(|x| !x.1.is_empty()).collect();
        if homes.iter().all(|h| point(&h.0).is_ok()) {
            let _ = std::fs::create_dir_all(pointers()).and_then(|()| std::fs::write(&all, ""));
        }
        v.extend(homes.into_iter().flat_map(|h| h.1))
    }
    for p in entries(&pointers()).into_iter().filter(|p| *p != all) {
        // (one that is being written has another name until it is whole: nobody reads it, and it is left to who writes it)
        if !p.file_name().is_some_and(|n| n.len() == 16 && n.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit)) {
            if age(&p) > EMPTY {
                let _ = std::fs::remove_file(&p);
            }
            continue;
        }
        let Ok(d) = std::fs::read_to_string(&p).map(PathBuf::from) else { continue };
        let here = journals_in(&d);
        if here.is_empty() && crate::saves::gone(&d) {
            // (a folder that came along with its film)
            let name = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let moved: Vec<PathBuf> = crate::saves::projects_of(name.split('-').next().unwrap_or_default()).into_iter().filter(|d| !journals_in(d).is_empty()).collect();
            if moved.iter().all(|d| point(d).is_ok()) {
                let _ = std::fs::remove_file(&p);
            }
            v.extend(moved.iter().flat_map(|d| journals_in(d)))
        } else if here.is_empty() && age(&p) > EMPTY && std::fs::read_dir(&d).is_ok() {
            let _ = std::fs::remove_file(&p);
        }
        v.extend(here)
    }
    v.into_iter().collect()
}
/// And older states of the same opening.
fn all_files() -> impl Iterator<Item = PathBuf> {
    entries(&folder()).into_iter().chain(journals()).filter(|f| f.extension().is_some_and(|x| x == "pounce"))
}
/// What lies where work is kept and cannot be read: nobody can say whether it is work, and of which film. Files, and folders that cannot be looked into.
pub fn unread() -> Vec<PathBuf> {
    let shut = |d: &PathBuf| std::fs::read_dir(d).is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound);
    let homes = entries(&pointers()).into_iter().filter_map(|p| std::fs::read_to_string(p).ok()).filter(|d| !d.is_empty()).map(PathBuf::from);
    let mut v: Vec<PathBuf> = [folder(), pointers()].into_iter().chain(homes).filter(shut).collect();
    v.extend(all_files().filter(|f| read(f).is_none() && identity::identity(f).is_none() && f.symlink_metadata().is_ok_and(|m| m.is_file())));
    v
}
fn files() -> Vec<Work> {
    let mut v: Vec<Work> = all_files().filter_map(|f| read(&f)).collect();
    let time = |w: &Work| written(&w.file).unwrap_or_default();
    v.sort_by_cached_key(|w| (w.file_is_newer, std::cmp::Reverse(time(w))));
    v
}
/// What belongs to a project file and is not in it; not what this process has open.
pub fn of_file(file: &Path) -> Vec<Work> {
    let file = &crate::guard::real(file).unwrap_or_else(|_| file.into());
    let uuid = identity::identity(file).map(|i| i.0);
    let mut v = all();
    let mut look = Look::new();
    v.retain_mut(|w| {
        let Some(of) = &w.of else { return false };
        let here = of == file || crate::guard::same(of, file);
        // a file that was moved (perhaps another one is there now), and one that cannot be read
        let mine = uuid.as_ref().is_none_or(|u| *u == w.uuid);
        let moved = || uuid.is_some() && identity::identity(of).map_or_else(|| crate::saves::gone(of), |i| i.0 != w.uuid);
        if !here && mine {
            w.file_is_newer = written(file) > written(&w.file)
        }
        // (of several films of one identity it is told of the one that it is of)
        if !mine || w.open == Some(std::process::id()) || w.copy {
            return false;
        }
        let whose = w.from().filter(|_| uuid.is_some()).map(|x| crate::whose::whose(&x, file));
        w.sure = uuid.is_none() || whose == Some(Whose::This);
        let told = whose.map_or_else(|| here || moved(), |w| w != Whose::Another);
        told && !look.saved(w, file)
    });
    v
}
/// What nobody has open and is in no file, for the start panel.
pub fn lost() -> Vec<Work> {
    let mut look = Look::new();
    let mut v = all();
    v.retain(|w| w.open.is_none() && !w.copy && !w.of.as_deref().is_some_and(|f| look.saved(w, f)));
    v
}
/// The project in a file, without what only says where it lies, as a number.
pub(crate) fn state(file: &Path) -> Option<[u64; 2]> {
    state_of(&pn_base::bounded::read(file, pn_base::bounded::PROJECT).ok()?)
}
pub(crate) fn state_of(bytes: &[u8]) -> Option<[u64; 2]> {
    let b = what_it_is(bytes)?;
    Some([hash64(b.as_bytes(), 1), hash64(b.as_bytes(), 2)])
}
/// What a project (its file, or a state as JSON) is, as text: without what only says where it lies or who gave its numbers, in one order. Two
/// projects are the same work where this is the same; what compares a project made in two ways (by hand and by a command, in two openings) uses it.
pub fn what_it_is(bytes: &[u8]) -> Option<String> {
    let sealed = std::str::from_utf8(bytes).ok().map(crate::sealed::opened)?.ok()?;
    let mut v: Value = serde_json::from_slice(sealed.as_ref().map_or(bytes, |t| t.0.as_bytes())).ok()?;
    let o = v.as_object_mut()?;
    o.remove("journal");
    o.remove("name");
    // (who gave which number is not what the project is: the same work, done again in another opening, is in the film)
    o.remove("origins");
    for m in o.get_mut("media").and_then(Value::as_object_mut).into_iter().flat_map(|m| m.values_mut()) {
        if let Some(m) = m.as_object_mut() {
            m.remove("rel");
        }
    }
    // (in whatever order it was written)
    v.sort_all_objects();
    serde_json::to_string(&v).ok()
}
/// How much is read at a time to find out that work is in its file, bytes: what is not read counts as not in it.
const LOOK: u64 = 48 << 20;
/// What was read is known for a while.
type Known = BTreeMap<PathBuf, (u64, std::time::Duration, Option<[u64; 2]>)>;
static KNOWN: Mutex<Known> = Mutex::new(BTreeMap::new());
/// Compares work with its file.
struct Look {
    room: u64,
    of: BTreeMap<PathBuf, Vec<PathBuf>>,
}
impl Look {
    fn new() -> Look {
        Look { room: LOOK, of: BTreeMap::new() }
    }
    fn state(&mut self, f: &Path) -> Option<[u64; 2]> {
        let (n, t) = (std::fs::metadata(f).ok()?.len(), written(f)?);
        if let Some(k) = KNOWN.lock().get(f).filter(|k| (k.0, k.1) == (n, t)) {
            return k.2;
        }
        self.room = self.room.checked_sub(n)?;
        let s = state(f);
        let mut g = KNOWN.lock();
        if g.len() >= 4096 {
            g.clear()
        }
        g.insert(f.into(), (n, t, s));
        s
    }
    /// Its state is the one in the file, or one that the file had before: of a session that ended between its save and the end of it, or of an earlier
    /// version, which left it.
    fn saved(&mut self, w: &Work, file: &Path) -> bool {
        if !w.file_is_newer {
            return false;
        }
        let Some(mine) = self.state(&w.file) else { return false };
        let states = self.of.entry(file.into()).or_insert_with(|| {
            let older = crate::saves::all(file, Some(&w.uuid)).into_iter().flat_map(|d| std::fs::read_dir(d.0).into_iter().flatten().flatten()).map(|e| e.path());
            let mut v: Vec<PathBuf> = older.filter(|f| f.extension().is_some_and(|x| x == "pounce")).collect();
            v.sort_by_cached_key(|f| std::cmp::Reverse(written(f).unwrap_or_default()));
            v.insert(0, file.into());
            v
        });
        states.clone().iter().any(|f| self.state(f) == Some(mine)) || crate::saves::all(file, Some(&w.uuid)).into_iter().any(|d| d.1 && crate::line::has_held(&d.0, mine))
    }
}

// ------------------------------------------------------------------ what is done with it
/// With older states of the same opening.
fn put_all_aside(w: &Work) -> Result<Option<PathBuf>> {
    for x in files().into_iter().filter(|x| !w.session.is_empty() && x.session == w.session && x.file != w.file && x.rev <= w.rev) {
        put_aside(&x.file)?;
    }
    put_aside(&w.file)
}
/// What was put aside, a line for each file: its number, its length, its name there. What is not in it somebody else put there, and it stays.
const ASIDE: &str = "put-aside";
fn aside_line(p: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::symlink_metadata(p).ok().filter(std::fs::Metadata::is_file)?;
    Some(format!("{} {} {}", m.ino(), m.len(), p.file_name()?.to_str()?))
}
/// Whatever has been there for a month goes.
fn month_is_over(dir: &Path) {
    let list = support_dir().join(ASIDE);
    let text = pn_base::bounded::text(&list, pn_base::bounded::DOCUMENT).unwrap_or_default();
    let mut lines: Vec<&str> = text.lines().collect();
    let n = lines.len();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > MONTH * 86_400);
        let Some(me) = aside_line(&e.path()).filter(|_| old) else { continue };
        if let Some(i) = lines.iter().position(|l| *l == me)
            && std::fs::remove_file(e.path()).is_ok()
        {
            lines.remove(i);
        }
    }
    if lines.len() < n {
        let _ = write_atomic(&list, lines.iter().map(|l| format!("{l}\n")).collect::<String>().as_bytes());
    }
}
/// Out of sight, but kept for a month in a folder of its own. Returns where; None: it was not there.
pub fn put_aside(p: &Path) -> Result<Option<PathBuf>> {
    let dir = support_dir().join("Removed");
    std::fs::create_dir_all(&dir)?;
    month_is_over(&dir);
    // a journal is called like its project's folder
    let journal = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("journal"));
    let n = if journal { p.parent().and_then(|d| d.file_name()) } else { p.file_stem() };
    let mut n = n.context("no name")?.to_string_lossy().into_owned();
    // what was kept apart beside a film is called like that
    if crate::backups::put_apart(p).is_some() && crate::saves::inside(p) {
        let film = p.parent().map(crate::saves::film_of).unwrap_or_default();
        n = format!("{} {n}", film.file_stem().unwrap_or_default().to_string_lossy().chars().take(60).collect::<String>())
    }
    // beside what was put aside of the same project before; the month begins now
    for k in 1..10_000 {
        let to = dir.join(if k == 1 { format!("{n}.pounce") } else { format!("{n} {k}.pounce") });
        match aside(p, &to) {
            Ok(()) => {
                fault::step("aside");
                // (the month begins before it is said that it ends)
                let begun = std::fs::File::options().write(true).open(&to).and_then(|f| f.set_modified(std::time::SystemTime::now()));
                if let Some(l) = aside_line(&to).filter(|_| begun.is_ok()) {
                    let _ = std::fs::File::options().append(true).create(true).open(support_dir().join(ASIDE)).and_then(|mut f| std::io::Write::write_all(&mut f, format!("{l}\n").as_bytes()));
                }
                return Ok(Some(to));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("cannot put {} aside", p.display())),
        }
    }
    bail!("cannot put {} aside: too many of that name", p.display())
}
/// Gives it that name, when nothing has it, also on another volume: copied first, and removed when the copy is there.
fn aside(from: &Path, to: &Path) -> std::io::Result<()> {
    let r = if fault::any() && fault::take(&format!("another volume {}", from.display())) { Err(std::io::Error::from_raw_os_error(18)) } else { sys::rename_new(from, to) };
    match r {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
        r => return r,
    }
    let part = to.with_extension(format!("{}.part", std::process::id()));
    let done = sys::copy_file(from, &part, &|| true).and_then(|()| std::fs::File::open(&part)?.sync_all()).and_then(|()| {
        fault::step("aside");
        sys::rename_new(&part, to)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
        return done;
    }
    fault::step("aside");
    std::fs::remove_file(from)
}
/// Somebody throws work away. Not what is open, and nothing else.
pub fn forget(file: &Path) -> Result<PathBuf> {
    let at = |f: &Path| f.canonicalize().unwrap_or_else(|_| f.into());
    let w = files().into_iter().find(|w| at(&w.file) == at(file)).with_context(|| format!("{} is not unsaved work that is kept here: project(op=recover) lists it", file.display()))?;
    if let Some(pid) = w.open {
        bail!("{} is open in process {pid}: it is being worked on", file.display());
    }
    put_all_aside(&w)?.with_context(|| format!("{} is gone", file.display()))
}

// ------------------------------------------------------------------ one session
/// Work of another session that this one goes on with. It stays where it is until it is saved here.
#[derive(Clone, Debug)]
pub(crate) struct Taken {
    pub file: PathBuf,
    stamp: Option<(u64, std::time::Duration)>,
    pub who: BTreeSet<String>,
    pub edits: u64,
    /// What its film held when it was begun, if it was made from that, and what is known of that film.
    pub base: Option<u64>,
    pub begun: Option<Begun>,
}
impl Taken {
    pub fn new(file: &Path) -> Taken {
        let w = read(file);
        let base = w.as_ref().and_then(|w| w.base);
        Taken { base, begun: w.as_ref().map(|w| w.begun.clone()), file: file.into(), stamp: Taken::stamp(file), who: w.iter().flat_map(|w| w.who.iter().cloned()).collect(), edits: w.and_then(|w| w.edits).unwrap_or(0) }
    }
    /// It is there as it was.
    pub fn intact(&self) -> bool {
        self.stamp.is_some() && self.stamp == Taken::stamp(&self.file)
    }
    fn stamp(f: &Path) -> Option<(u64, std::time::Duration)> {
        Some((std::fs::metadata(f).ok()?.len(), written(f)?))
    }
    /// Somebody else has all of it: what is left is whose it was.
    pub fn over(&mut self) -> Option<Taken> {
        self.stamp.is_some().then(|| {
            let t = self.clone();
            self.stamp = None;
            t
        })
    }
    /// It is in a file now. (What somebody has written there since was not taken.)
    pub fn done(&self) {
        if self.intact()
            && let Some(w) = read(&self.file).filter(|w| w.open.is_none())
        {
            match put_all_aside(&w) {
                Ok(to) => logi!("project", "{} is saved: {to:?}", self.file.display()),
                Err(e) => logw!("project", "{e:#}"),
            }
        }
    }
}

// ------------------------------------------------------------------ how much there is
/// How many, and how much on the disk.
pub fn total(v: &[Work]) -> (usize, u64) {
    (v.len(), v.iter().map(|w| w.bytes).sum())
}
/// Autosaves that nobody misses, whose state is in the file they belong to: as many of the newest ones stay.
pub const AUTOSAVES: usize = 20;
/// Before a new one takes its name: older ones that are certainly in their file make room. Nothing else is ever removed for room.
pub(crate) fn thin(not: Option<&Path>) {
    let mut v: Vec<Work> = all();
    v.retain(|w| !w.window && w.open.is_none() && w.file_is_newer && not.is_none_or(|n| !crate::guard::same(n, &w.file)));
    let time = |w: &Work| written(&w.file).unwrap_or_default();
    v.sort_by_cached_key(|w| std::cmp::Reverse(time(w)));
    // (each is read as a whole: some of them, others every time)
    let mut rest: Vec<&Work> = v.iter().skip(AUTOSAVES).collect();
    let n = rest.len().max(1);
    let at = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.subsec_nanos() as usize);
    rest.rotate_left(at % n);
    let mut look = Look::new();
    for w in rest.into_iter().take(16) {
        if w.of.as_deref().is_some_and(|f| identity::identity(f).is_some_and(|i| i.0 == w.uuid) && look.saved(w, f)) {
            for x in files().into_iter().filter(|x| !w.session.is_empty() && x.session == w.session && x.file != w.file) {
                let _ = put_aside(&x.file);
            }
            let _ = std::fs::remove_file(&w.file);
            fault::step("thinned");
        }
    }
}
