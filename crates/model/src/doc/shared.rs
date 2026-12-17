//! One film on storage that several computers share, open in several of them at the same time (collab-shared-locks). Beside the film lies a folder in which every one
//! that has it open says so (presence), and what it has locked: whole timelines, bins, clips. Whoever saves has the turn, brings in what others have saved since (a
//! join of three, object by object, `ways`) and writes the film as a whole; a machine that dies in the middle leaves the film as it was or as it will be, and its
//! turn and its locks to the others. What is saved is never written over: not seen, it is joined; not joined, nothing is written.
use super::*;
use crate::claims::{self, Claim, Turn, Who};
use crate::merge3::{Conflict, Side};
use crate::named;
use crate::origins::Origin;
use crate::ways;
use std::collections::BTreeMap;

/// So long it waits for the turn.
const TURN: Duration = Duration::from_secs(20);
/// So long a refresh waits for a save of another one who shares the film to end.
const BUSY: Duration = Duration::from_secs(2);
/// What the last save of those who share the film wrote: `{"pounce": "saved", "hash", "was"}`, the hash of its bytes (and, while it is not over, of what it
/// replaces: a save that dies in the middle leaves one of the two). Beside it the film as that save wrote it
/// (`saved-<hash>.pounce`), for whoever has not seen it. Anything else in the place of the film was written by something that does not share it (an older copy
/// that was put back, a version before, another program): it is a state of its own, and what it changed of that save is asked.
/// `named`: which of these saves kept the snapshots of everybody. Versions up to 0.4 write those of their own only: that one is missing in what they saved says nothing.
const SAVED: &str = "saved";
fn copy_of(dir: &Path, hash: u64) -> PathBuf {
    dir.join(format!("saved-{hash:016x}.pounce"))
}
/// A state of the project of the film at `path` (whose `uuid` it is, sealed with that key) that something else takes the place of: among the states of the film,
/// and no save turns it out.
pub(super) fn keep_of(path: &str, uuid: &str, sealed: Option<Arc<str>>, p: &Project) -> Result<PathBuf> {
    ensure!(!path.is_empty(), "the project has no file");
    let mut p = p.clone();
    (p.path, p.uuid, p.sealed) = (path.into(), uuid.into(), sealed);
    let real = guard::real(Path::new(path))?;
    backups::keep_lost(&saves::Film::at(&real, uuid), serialize::project_bytes(&p, real.parent())?.as_bytes())
}

/// The folder beside a film that is shared.
pub fn folder(film: &Path) -> PathBuf {
    let film = guard::real(film).unwrap_or_else(|_| film.into());
    film.with_file_name(saves::beside(file_name(&film.to_string_lossy()), ".shared"))
}
pub fn is_shared(film: &Path) -> bool {
    claims::is_mark(&folder(film).join(MARK))
}
const MARK: &str = "shared";
/// Films that this process has open and shares.
static HERE: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
fn real(film: &Path) -> PathBuf {
    guard::real(film).unwrap_or_else(|_| film.into())
}
pub(crate) fn here(film: &Path) -> bool {
    let h = HERE.lock();
    !h.is_empty() && h.contains(&real(film))
}
/// Somebody who has it open, of those that are there.
pub(crate) fn somebody(film: &Path) -> Option<Who> {
    if !is_shared(film) {
        return None;
    }
    entries(&folder(film), "who-").into_iter().filter_map(|f| claims::look(&f)).find(|s| s.there).map(|s| s.who)
}
/// Another opening that has the shared film open and is there (not `not`): the lock beside the film is given to it, not given up, when one closes it.
pub(crate) fn heir(film: &Path, not: &str) -> Option<serde_json::Value> {
    if !is_shared(film) {
        return None;
    }
    entries(&folder(film), "who-").into_iter().filter_map(|f| claims::look(&f)).find(|s| s.there && s.who.token != not).map(|s| s.who.as_lock())
}
fn entries(dir: &Path, begin: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(begin) && !n.to_string_lossy().ends_with(".taking"))).collect();
    v.sort();
    v
}
/// What can be locked.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct Thing {
    /// "timeline", "bin", "clip", "media".
    pub kind: String,
    /// The number in this project.
    pub id: Id,
    /// Who gave it, where that was noted: the others know it by that.
    #[serde(skip)]
    origin: Option<Origin>,
}
impl Thing {
    pub fn of(p: &Project, kind: &str, id: Id) -> Thing {
        Thing { kind: kind.into(), id, origin: p.origins.of(id) }
    }
    fn file(&self) -> String {
        match self.origin {
            Some((o, i)) => format!("lock-{}-{o:016x}-{i}", self.kind),
            None => format!("lock-{}-0-{}", self.kind, self.id),
        }
    }
    /// From the name of a file.
    fn named(p: &Project, name: &str) -> Option<Thing> {
        let mut w = name.strip_prefix("lock-")?.split('-');
        let (kind, o, i) = (w.next()?, u64::from_str_radix(w.next()?, 16).ok()?, w.next()?.parse::<Id>().ok()?);
        if o == 0 {
            return Some(Thing { kind: kind.into(), id: i, origin: None });
        }
        Some(Thing { kind: kind.into(), id: p.origins.number((o, i))?, origin: Some((o, i)) })
    }
}
/// A lock that somebody has.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Held {
    #[serde(flatten)]
    pub thing: Thing,
    pub name: String,
    pub by: Who,
    pub mine: bool,
}
/// Somebody who has the film open.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Present {
    #[serde(flatten)]
    pub who: Who,
    pub me: bool,
    /// Where they work, as they say it.
    pub at: String,
}
/// A film that is open here and shared.
pub struct Shared {
    film: PathBuf,
    dir: PathBuf,
    pub(super) me: Mutex<Who>,
    presence: Mutex<Option<Claim>>,
    at: Mutex<String>,
    locks: Mutex<BTreeMap<String, (Claim, String)>>,
    /// The locks of others, when they were looked at last.
    others: Mutex<(Option<Instant>, Vec<(String, Who, String)>)>,
    lately: Mutex<(Option<Instant>, Vec<Present>, Vec<Held>)>,
    /// Somebody looks again and again.
    watched: AtomicBool,
    /// What is to be told to whoever works here: locks that were lost.
    news: Mutex<Vec<String>>,
    /// What the film held before, as it was known here, the last ones.
    before: Mutex<std::collections::VecDeque<ProjectRef>>,
    /// The last save of those who share it that is in what is open here; a film that something else wrote which was brought in here; the last save that was kept
    /// as a state because something else wrote over it.
    known: Mutex<(Option<u64>, Option<u64>, Option<(u64, PathBuf, ProjectRef)>)>,
}
const BEFORE: usize = 8;
impl Drop for Shared {
    fn drop(&mut self) {
        let mut h = HERE.lock();
        if let Some(i) = h.iter().position(|f| *f == self.film) {
            h.remove(i);
        }
    }
}
impl Shared {
    fn join(film: &Path, token: &str, name: &str) -> Result<Arc<Shared>> {
        let film = real(film);
        let dir = folder(&film);
        let me = Who::me(token, name);
        let s = Arc::new(Shared { film: film.clone(), dir: dir.clone(), me: Mutex::new(me.clone()), presence: Mutex::new(None), at: Mutex::default(), locks: Mutex::default(), others: Mutex::default(), lately: Mutex::default(), watched: AtomicBool::new(false), news: Mutex::default(), before: Mutex::default(), known: Mutex::default() });
        HERE.lock().push(film);
        let c = claims::take(&dir.join(format!("who-{token}")), &me, &json!({"at": ""})).with_context(|| format!("cannot write in {}", dir.display()))?;
        *s.presence.lock() = c.ok();
        // (of those who are long gone: first what they died in, which is in the way of taking away what they had)
        claims::sweep(&dir);
        for f in entries(&dir, "who-").into_iter().chain(entries(&dir, "lock-")) {
            claims::clear(&f);
        }
        Ok(s)
    }
    pub fn film(&self) -> &Path {
        &self.film
    }
    /// Says that all of it is still meant; what it had and somebody else has now, or nobody. Who was not heard of for a while (asleep) is there again.
    pub fn beat(&self) -> Vec<String> {
        let there = self.presence.lock().as_ref().is_some_and(Claim::beat);
        if !there && claims::is_mark(&self.dir.join(MARK)) {
            let at = self.at.lock().clone();
            self.say(&at)
        }
        let mut l = self.locks.lock();
        let lost: Vec<String> = l.iter().filter(|(_, c)| !c.0.beat()).map(|x| x.0.clone()).collect();
        let names: Vec<String> = lost.iter().filter_map(|k| l.remove(k).map(|c| c.1)).collect();
        if !names.is_empty() {
            self.news.lock().push(format!("not locked for others any more, because this computer was not heard of for a while: {}", names.join(", ")));
        }
        lost
    }
    /// The film holds something else from now on.
    pub(super) fn was(&self, p: Option<ProjectRef>) {
        let mut b = self.before.lock();
        b.extend(p);
        while b.len() > BEFORE {
            b.pop_front();
        }
    }
    /// What the film was made from that is there now, where it was written by somebody who has not seen what it held last (a version before, another program): the newest
    /// state that says so. Not an older copy, which says nothing new.
    fn made_from(&self, cur: &Project, theirs: &Project) -> Option<ProjectRef> {
        let b = self.before.lock().iter().rev().find(|b| ways::comes_from(b, theirs) && ways::comes_from(b, cur)).cloned()?;
        let j = ways::join(&b, &b, theirs, &|_| None).ok()?;
        (!j.open.is_empty() || !j.p.is_as(&b)).then_some(b)
    }
    /// The hash of what the last save of those who share it wrote, and of what it replaces while it is not over.
    fn last_save(&self) -> Option<(u64, Option<u64>)> {
        let v: serde_json::Value = serde_json::from_str(&claims::text_of(&self.dir.join(SAVED))?).ok()?;
        let h = |k: &str| v[k].as_str().and_then(|x| u64::from_str_radix(x, 16).ok());
        Some((h("hash")?, h("was")))
    }
    /// Where the film that was at `was` is now: one of those who share it has renamed it and saved it since, so that the file that was read here is no more. It lies beside its old
    /// name, and holds what they saved last.
    pub(super) fn renamed(&self, was: &Path) -> Option<PathBuf> {
        let last = self.last_save()?.0;
        let is = |f: &PathBuf| f.extension().is_some_and(|x| x == "pounce") && std::fs::symlink_metadata(f).is_ok_and(|m| m.is_file()) && pn_base::bounded::read(f, pn_base::bounded::PROJECT).is_ok_and(|b| hash64(&b, 0) == last);
        let mut all = std::fs::read_dir(was.parent()?).ok()?.flatten().map(|e| e.path()).filter(is);
        // (a copy of it beside it: nobody knows which)
        all.next().filter(|_| all.next().is_none())
    }
    /// `own`: a save of this version.
    fn say_saved(&self, hash: u64, was: Option<u64>, own: bool) -> std::io::Result<()> {
        let hex = |x: u64| format!("{x:016x}");
        let named: Vec<String> = [Some(hash), was].into_iter().flatten().filter(|h| own && *h == hash || self.keeps_named(*h)).map(hex).collect();
        claims::put(&self.dir.join(SAVED), json!({"pounce": "saved", "hash": hex(hash), "was": was.map(hex), "named": named}).to_string().as_bytes())
    }
    /// Who saved this brought in the snapshots of the others first: what is missing in it was removed.
    fn keeps_named(&self, hash: u64) -> bool {
        let v: Option<serde_json::Value> = claims::text_of(&self.dir.join(SAVED)).and_then(|t| serde_json::from_str(&t).ok());
        v.is_some_and(|v| v["named"].as_array().is_some_and(|l| l.iter().any(|x| x.as_str() == Some(&format!("{hash:016x}")))))
    }
    /// Before a save of those who share it takes the place of the film: the film as it is written, for whoever has not seen it, and that it is going to be that
    /// (beside what their last save wrote, which it is while this one is not over). Returns both.
    pub(super) fn saving(&self, bytes: &[u8]) -> Result<(u64, Option<u64>)> {
        let hash = hash64(bytes, 0);
        let was = self.last_save().map(|l| l.0);
        let put = || -> std::io::Result<()> {
            claims::put(&copy_of(&self.dir, hash), bytes)?;
            fault::step("saved");
            self.say_saved(hash, was, true)
        };
        put().with_context(|| format!("cannot save {}: {} cannot be written", self.film.display(), self.dir.display()))?;
        fault::step("saved");
        Ok((hash, was))
    }
    /// The save (`hash`) did not take the place of the film: what was saved last is what it was, and what it wrote beside goes.
    pub(super) fn not_saved(&self, hash: u64, was: Option<u64>, turn: bool) {
        if let Some(w) = was.filter(|_| turn) {
            let _ = self.say_saved(w, None, false);
        }
        if self.last_save().is_none_or(|l| l.0 != hash && l.1 != Some(hash)) {
            let _ = std::fs::remove_file(copy_of(&self.dir, hash));
        }
    }
    /// A save of those who share it wrote this: it has put its copy beside the film before (something else puts none there).
    fn of_ours(&self, hash: u64) -> bool {
        std::fs::symlink_metadata(copy_of(&self.dir, hash)).is_ok_and(|m| m.is_file())
    }
    /// The film with this hash is what one of those who share it saved, the last time or before.
    fn of_those(&self, hash: u64) -> bool {
        self.last_save().is_some_and(|l| l.0 == hash || l.1 == Some(hash)) || self.of_ours(hash)
    }
    /// Under the turn: a save that did not come to its end, or two that wrote at once (somebody took the turn away from a sleeper), are told by what the film
    /// holds.
    fn settle_saved(&self, hash: u64) {
        if let Some((h, w)) = self.last_save()
            && (w.is_some() || h != hash)
            && (hash == h || Some(hash) == w || self.of_ours(hash))
        {
            let _ = self.say_saved(hash, None, false);
        }
    }
    /// The film is what a save of those who share it wrote (`hash`; its copy is there): it says so, and what earlier ones wrote goes.
    pub(super) fn saved(&self, hash: u64) {
        if self.say_saved(hash, None, true).is_ok() {
            self.known.lock().0 = Some(hash);
            fault::step("saved");
            for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
                let (f, n) = (e.path(), e.file_name().to_string_lossy().into_owned());
                let copy = n.strip_prefix("saved-").and_then(|n| n.strip_suffix(".pounce")).is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()));
                if copy && f != copy_of(&self.dir, hash) && std::fs::symlink_metadata(&f).is_ok_and(|m| m.is_file()) {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
    }
    /// The film as it is is what those who share it have (when it is shared, or again).
    fn saved_as_it_is(&self) {
        if let Ok(b) = pn_base::bounded::read(&self.film, pn_base::bounded::PROJECT)
            && let Ok((h, _)) = self.saving(&b)
        {
            self.saved(h)
        }
    }
    /// The film holds `hash`, which no save of those who share it wrote, and which was not brought in here: what their last save wrote (None: it was read here
    /// already), and its hash.
    fn strange(&self, hash: u64) -> Option<(Option<Vec<u8>>, u64)> {
        let (last, was) = self.last_save()?;
        if last == hash || was == Some(hash) || self.known.lock().1 == Some(hash) || self.of_ours(hash) {
            return None;
        }
        if self.known.lock().2.as_ref().is_some_and(|k| k.0 == last && k.1.is_file()) {
            return Some((None, last));
        }
        let b = pn_base::bounded::read(&copy_of(&self.dir, last), pn_base::bounded::PROJECT).ok().filter(|b| hash64(b, 0) == last);
        if b.is_none() {
            logw!("document", "{} was written by something that does not share it, and what was saved last by those who do is not in {}: it is joined as it was seen here", self.film.display(), self.dir.display());
        }
        Some((Some(b?), last))
    }
    /// What was not told yet.
    pub fn news(&self) -> Vec<String> {
        std::mem::take(&mut *self.news.lock())
    }
    /// Somebody has ended the sharing, or has taken the folder away, while this one was not heard of: the film is where it was, and nothing says that it is shared.
    fn ended(&self) -> bool {
        self.film.is_file() && !claims::is_mark(&self.dir.join(MARK))
    }
    /// It is shared again.
    fn again(&self) -> Result<()> {
        std::fs::create_dir_all(&self.dir).and_then(|_| claims::put_mark(&self.dir.join(MARK), file_name(&self.film.to_string_lossy()))).with_context(|| format!("cannot write in {}", self.dir.display()))?;
        let at = self.at.lock().clone();
        self.say(&at);
        self.saved_as_it_is();
        Ok(())
    }
    /// Where one works, for the others.
    pub fn say(&self, at: &str) {
        *self.at.lock() = at.into();
        let me = self.me.lock().clone();
        let mut p = self.presence.lock();
        let there = p.as_mut().is_some_and(|c| c.say(&me, &json!({"at": at})));
        if !there {
            // (the old one lets go before the new one is taken: it has the same name)
            drop(p.take());
            *p = claims::take(&self.dir.join(format!("who-{}", me.token)), &me, &json!({"at": at})).ok().and_then(Result::ok)
        }
    }
    pub fn call(&self, name: &str) {
        self.me.lock().name = name.into();
        let at = self.at.lock().clone();
        self.say(&at)
    }
    pub fn present(&self) -> Vec<Present> {
        let me = self.me.lock().token.clone();
        entries(&self.dir, "who-").into_iter().filter_map(|f| claims::look(&f)).filter(|s| s.there).map(|s| Present { me: s.who.token == me, at: s.what["at"].as_str().unwrap_or("").into(), who: s.who }).collect()
    }
    pub fn lock(&self, p: &Project, t: &Thing, name: &str) -> Result<()> {
        let me = self.me.lock().clone();
        let key = Thing::of(p, &t.kind, t.id).file();
        let f = self.dir.join(&key);
        // (asked for again by who has it: they have it)
        let mut l = self.locks.lock();
        if l.get(&key).is_some_and(|c| c.0.still()) {
            return Ok(());
        }
        l.remove(&key);
        let c = claims::take(&f, &me, &json!({"name": name})).with_context(|| format!("cannot lock {}:{}: {} cannot be written", t.kind, t.id, f.display()))?;
        match c {
            Ok(c) => {
                l.insert(key, (c, name.into()));
                Ok(())
            }
            Err(w) => bail!("{}:{} '{name}' is locked by {w}: nothing was locked", t.kind, t.id),
        }
    }
    /// Gives back; `false`: it was not one's own.
    pub fn unlock(&self, p: &Project, t: &Thing) -> bool {
        self.locks.lock().remove(&Thing::of(p, &t.kind, t.id).file()).is_some()
    }
    pub fn unlock_all(&self) -> usize {
        std::mem::take(&mut *self.locks.lock()).len()
    }
    /// All locks, also one's own.
    pub fn locks(&self, p: &Project) -> Vec<Held> {
        let me = self.me.lock().token.clone();
        let one = |f: PathBuf| {
            let s = claims::look(&f).filter(|s| s.there)?;
            let thing = Thing::named(p, &f.file_name()?.to_string_lossy())?;
            Some(Held { thing, name: s.what["name"].as_str().unwrap_or("").into(), mine: s.who.token == me, by: s.who })
        };
        entries(&self.dir, "lock-").into_iter().filter_map(one).collect()
    }
    /// The locks of others: asked by every edit. They are looked at again and again by whoever watches (`watch_shared`), else here, every second at most.
    pub fn of_others(&self, p: &Project) -> Vec<Held> {
        let far = if self.watched.load(Ordering::Relaxed) { 10 } else { 1 };
        if self.others.lock().0.is_none_or(|t| t.elapsed() > Duration::from_secs(far)) {
            self.look()
        }
        self.others.lock().1.iter().filter_map(|(f, w, n)| Some(Held { thing: Thing::named(p, f)?, name: n.clone(), by: w.clone(), mine: false })).collect()
    }
    fn look(&self) {
        let me = self.me.lock().token.clone();
        let one = |f: PathBuf| {
            let s = claims::look(&f).filter(|s| s.there && s.who.token != me)?;
            Some((f.file_name()?.to_string_lossy().into_owned(), s.who, s.what["name"].as_str().unwrap_or("").to_string()))
        };
        let v = entries(&self.dir, "lock-").into_iter().filter_map(one).collect();
        *self.others.lock() = (Some(Instant::now()), v)
    }
    /// Who is there and what is locked, as it was at the last look: for what is drawn.
    pub fn lately(&self, p: &Project) -> (Vec<Present>, Vec<Held>) {
        let mut l = self.lately.lock();
        if l.0.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            *l = (Some(Instant::now()), self.present(), self.locks(p))
        }
        (l.1.clone(), l.2.clone())
    }
    /// The next look is at what is there.
    pub fn look_again(&self) {
        self.others.lock().0 = None
    }
    /// One after the other.
    fn turn(&self) -> Result<Turn> {
        let (me, t0) = (self.me.lock().clone(), Instant::now());
        loop {
            match claims::turn(&self.dir, &me) {
                Ok(Ok(c)) => return Ok(c),
                Ok(Err(w)) if t0.elapsed() > TURN => bail!("{w} is saving {} at the moment; nothing was written. try again", self.film.display()),
                Err(e) if e.kind() != std::io::ErrorKind::WouldBlock => return Err(e).with_context(|| format!("cannot save {}: {} cannot be written", self.film.display(), self.dir.display())),
                _ if t0.elapsed() > TURN => bail!("{} is being saved all the time; nothing was written. try again", self.film.display()),
                _ => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }
}
/// What bringing in the changes of others came to.
#[derive(Clone, Debug, Default)]
pub struct Refreshed {
    /// The film held something else than was read.
    pub changed: bool,
    /// Both changed these, and nobody has decided: nothing was done.
    pub open: Vec<Conflict>,
    pub settled: Vec<(Conflict, Side)>,
    pub mended: Vec<String>,
    /// What lost is kept as a state of the film: whose it was, and where.
    pub kept: Vec<(Side, PathBuf)>,
    /// What came in was written by something that does not share the film: what it changed of their last save is asked.
    pub strange: bool,
}
/// What is in the place of the film does not come from what it was, as far as anybody here knows it.
#[derive(Debug)]
pub struct NoCommonState(String);
impl std::fmt::Display for NoCommonState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for NoCommonState {}
/// What others have saved would come in by itself, and what was undone here could not be redone any more: nothing was done.
#[derive(Debug)]
pub struct UndoneWaits;
impl std::fmt::Display for UndoneWaits {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("others have saved, and what was undone here can be redone as long as that does not come in")
    }
}
impl std::error::Error for UndoneWaits {}
pub(crate) type Guard = Arc<dyn Fn(&Shared, &Project, &Project) -> Result<()> + Send + Sync>;
impl Document {
    /// Asked by every edit of a film that is shared.
    pub fn guard_shared(&self, f: impl Fn(&Shared, &Project, &Project) -> Result<()> + Send + Sync + 'static) {
        let _ = self.guard.set(Arc::new(f));
    }
    /// The film of this document is shared.
    pub fn shared(&self) -> Option<Arc<Shared>> {
        self.hist.lock().file.shared.clone()
    }
    /// The film can be open in several places at the same time from now on.
    pub fn share(&self, name: &str) -> Result<Arc<Shared>> {
        if let Some(s) = self.shared() {
            s.call(name);
            return Ok(s);
        }
        let path = self.path().context("the project has no file yet: project(op=save_as) gives it one, on the storage that is shared")?;
        ensure!(!self.reading(), "it is open read-only");
        if let Some(h) = lock::holder(&path) {
            bail!("{} is open in {h}: whoever has it begins to share it", path.display())
        }
        ensure!(self.changed_on_disk().is_none(), "{} changed on disk after it was read here: project(op=open) reads it again", path.display());
        let dir = folder(&path);
        let made = std::fs::create_dir(&dir).is_ok();
        std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
        // (what is made in it takes the place of the film in one step)
        let volume = |p: &Path| std::fs::metadata(p).ok().map(|m| std::os::unix::fs::MetadataExt::dev(&m));
        ensure!(path.parent().and_then(volume) == volume(&dir), "{} lies on another volume than the project: it has to lie beside it", dir.display());
        claims::put_mark(&dir.join(MARK), file_name(&path.to_string_lossy())).with_context(|| format!("{} is not Pounce's, or cannot be written: nothing was shared", dir.join(MARK).display()))?;
        self.join_shared(&path, name);
        let Some(s) = self.shared() else {
            if made {
                claims::remove_all(&dir)
            }
            bail!("cannot write in {}", dir.display())
        };
        s.saved_as_it_is();
        let mut l = self.lock.lock();
        l.share(Some(self.opening()));
        let _ = l.seize(&path);
        Ok(s)
    }
    /// Where the film that was opened is shared, it is from here as well. Whether it is.
    pub(super) fn join_shared(&self, film: &Path, name: &str) -> bool {
        if !is_shared(film) {
            return false;
        }
        let token = self.opening();
        match Shared::join(film, &token, name) {
            Ok(s) => {
                let mut h = self.hist.lock();
                if h.file.opening.id() == token {
                    // (what was read is what those who share it saved last, or something else wrote it)
                    s.known.lock().0 = h.file.disk.as_ref().map(|d| d.seen().hash).filter(|x| s.last_save().is_some_and(|l| l.0 == *x));
                    h.file.shared = Some(s);
                    return true;
                }
                false
            }
            Err(e) => {
                logw!("document", "{e:#}");
                false
            }
        }
    }
    /// Says that it is open here, again and again, as long as a film that is shared is; and tells it here when others have saved.
    pub fn watch_shared(self: &Arc<Self>) {
        if self.watching.swap(true, Ordering::AcqRel) {
            return;
        }
        let me = Arc::downgrade(self);
        sys::spawn("pounce.shared", sys::Qos::Utility, move || {
            let (mut at, mut known) = (Instant::now(), None);
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let Some(d) = me.upgrade() else { break };
                let all: Vec<Arc<Shared>> = d.shared().into_iter().chain(d.shared_beside()).collect();
                if all.is_empty() {
                    d.watching.store(false, Ordering::Release);
                    // (one that was opened in this very moment)
                    if d.shared().is_none() || d.watching.swap(true, Ordering::AcqRel) {
                        break;
                    }
                }
                for s in &all {
                    s.watched.store(true, Ordering::Relaxed);
                    s.look();
                }
                if at.elapsed() >= claims::BEAT {
                    at = Instant::now();
                    for s in &all {
                        for k in s.beat() {
                            logw!("document", "{} is not locked here any more: this computer was not heard of for a while", k)
                        }
                        // (who died while this one is open)
                        claims::sweep(&s.dir)
                    }
                }
                // (what the disk says is asked here, and not by whoever draws)
                let now = d.changed_on_disk();
                if now != known {
                    known = now;
                    let (p, rev) = { (d.snapshot(), d.session_changed()) };
                    d.notify(&p, rev);
                }
            }
        });
    }
    /// Nobody else has it open: it is not shared any more.
    pub fn stop_sharing(&self) -> Result<()> {
        let s = self.shared().context("the project is not shared")?;
        let others: Vec<String> = s.present().into_iter().filter(|p| !p.me).map(|p| p.who.to_string()).collect();
        ensure!(others.is_empty(), "it is open in {} as well", others.join(", "));
        let (dir, film) = (s.dir.clone(), s.film.clone());
        // (who opens it from now on has it alone; who has opened it in this moment has it with the others)
        ensure!(claims::is_ours(&dir.join(MARK)) || !dir.join(MARK).exists(), "{} is not Pounce's", dir.join(MARK).display());
        let _ = std::fs::remove_file(dir.join(MARK));
        let late: Vec<String> = s.present().into_iter().filter(|p| !p.me).map(|p| p.who.to_string()).collect();
        if !late.is_empty() {
            s.again()?;
            bail!("it is open in {} as well", late.join(", "))
        }
        self.hist.lock().file.shared = None;
        drop(s);
        // (what Pounce has put there, and nothing else)
        claims::remove_all(&dir);
        let mut l = self.lock.lock();
        l.share(None);
        let _ = l.seize(&film);
        Ok(())
    }
    /// What others have saved comes in, as a step that undo does not go behind.
    pub fn refresh(&self, decide: &dyn Fn(&Conflict) -> Option<Side>) -> Result<Refreshed> {
        let _turn = self.saving.lock();
        let s = self.shared().context("the project is not shared: collab(op=share) lets several have it open at the same time")?;
        self.go_on(&s)?;
        self.refresh_turn(&s, decide, false, false)
    }
    /// The same by itself, when nobody asked for it. `spare`: not while something that was undone can be redone (`UndoneWaits`).
    pub fn come_in(&self, spare: bool) -> Result<Refreshed> {
        let _turn = self.saving.lock();
        let s = self.shared().context("the project is not shared")?;
        self.go_on(&s)?;
        self.refresh_turn(&s, &|_| None, false, spare)
    }
    /// The sharing was ended while this one was not heard of: where nobody else has the film, it is shared again. `false`: somebody has it alone.
    fn go_on(&self, s: &Shared) -> Result<bool> {
        if !s.ended() {
            return Ok(true);
        }
        if lock::holder(&s.film).is_some() {
            return Ok(false);
        }
        s.again()?;
        let mut l = self.lock.lock();
        l.share(Some(self.opening()));
        let _ = l.seize(&s.film);
        Ok(true)
    }
    /// `saving` is held; `turn`: and the turn. `spare`: nothing comes in while something can be redone.
    pub(super) fn refresh_turn(&self, s: &Shared, decide: &dyn Fn(&Conflict) -> Option<Side>, turn: bool, spare: bool) -> Result<Refreshed> {
        let path = self.path().context("the project has no file")?;
        // what is read while another one who shares it has the turn may be their save, half told: nothing comes in until it has ended
        let t0 = Instant::now();
        let (bytes, disk) = loop {
            if let Some(w) = (!turn).then(|| claims::turn_held(&s.dir)).flatten() {
                ensure!(t0.elapsed() < BUSY, "{w} is saving {} at the moment; nothing was brought in. collab(op=refresh) again in a moment", path.display());
                std::thread::sleep(Duration::from_millis(15));
                continue;
            }
            let bytes = pn_base::bounded::read(&path, pn_base::bounded::PROJECT).with_context(|| format!("cannot read {}", path.display()))?;
            let disk = Disk::of_bytes(&path, &bytes).with_context(|| format!("cannot read {}", path.display()))?;
            // (and nobody began while it was read)
            if turn || claims::turn_held(&s.dir).is_none() {
                break (bytes, disk);
            }
        };
        // (work that is gone on with after a crash, or an older state, was made from something else than what is there)
        let (apart, from) = {
            let h = self.hist.lock();
            (h.file.apart, h.file.taken.as_ref().and_then(|t| t.base))
        };
        let base = if apart { Some(self.begun_from(&path, from).map_err(|e| AnyError::from(NoCommonState(format!("{e:#}"))))?) } else { None };
        let hash = disk.seen().hash;
        if turn {
            s.settle_saved(hash)
        }
        // (written by something that does not share it)
        if let Some((last, at)) = base.is_none().then(|| s.strange(hash)).flatten() {
            return self.bring_in_strange(s, bytes, disk, last, at, decide, spare);
        }
        let last = s.last_save().is_some_and(|l| l.0 == hash);
        if base.is_none() && self.hist.lock().file.disk.as_ref().is_some_and(|d| d.seen().hash == hash) {
            // (the same, written anew)
            self.hist.lock().file.disk = Some(disk);
            if last {
                s.known.lock().0 = Some(hash)
            }
            return Ok(Refreshed::default());
        }
        let text = String::from_utf8(bytes).ok().with_context(|| format!("{} is damaged", path.display()))?;
        let theirs = serialize::project_of(&text, &path)?;
        ensure!(theirs.foreign.damage().is_empty(), "{} is damaged: it is not brought in, and nothing was written. project(op=versions) shows what it was before", path.display());
        // (what a version before 8 did there, and how it is put right, is said: a pair whose right recording it removed is parted)
        let older = older_of(&theirs);
        let mut r = self.bring_in(s, theirs, text, disk, base, None, decide, spare)?;
        if r.changed && r.open.is_empty() {
            r.mended.extend(older)
        }
        if last && r.open.is_empty() {
            s.known.lock().0 = Some(hash)
        }
        Ok(r)
    }
    /// The film was written by something that does not share it (an older copy put back, a version before, another program): it is a state of its own. What those
    /// who share it saved last (`last`, of hash `at`) is kept first and is in what is open here; what the film holds is joined with it, and whatever it changed or
    /// took away of it is a conflict, also where nobody here changed it.
    fn bring_in_strange(&self, s: &Shared, bytes: Vec<u8>, disk: Disk, last: Option<Vec<u8>>, at: u64, decide: &dyn Fn(&Conflict) -> Option<Side>, spare: bool) -> Result<Refreshed> {
        let path = self.path().context("the project has no file")?;
        let hash = disk.seen().hash;
        let damaged = || format!("{} is damaged: it is not brought in, and nothing was written. project(op=versions) shows what it was before", path.display());
        // (kept and read once: somebody may write the film again and again)
        let memo = s.known.lock().2.clone();
        let (kept, l) = match (memo, &last) {
            (Some(k), None) => (k.1, k.2),
            (_, last) => {
                let last = last.as_deref().context("what those who share it saved last is not there")?;
                let kept = self.keep_bytes(last).context("what those who share it saved last could not be kept: nothing was changed")?;
                let l: ProjectRef = Arc::new(serialize::project_of(std::str::from_utf8(last).ok().with_context(damaged)?, &path)?);
                s.known.lock().2 = Some((at, kept.clone(), l.clone()));
                (kept, l)
            }
        };
        let mut first = Refreshed::default();
        if s.known.lock().0 != Some(at) {
            let text = match last {
                Some(b) => String::from_utf8(b).ok().with_context(damaged)?,
                None => pn_base::bounded::read(&copy_of(&s.dir, at), pn_base::bounded::PROJECT).ok().and_then(|b| String::from_utf8(b).ok()).with_context(damaged)?,
            };
            first = self.bring_in(s, (*l).clone(), text, disk.clone(), None, None, decide, spare)?;
            if !first.open.is_empty() {
                first.kept.push((Side::Ours, kept));
                first.strange = true;
                return Ok(first);
            }
            s.known.lock().0 = Some(at);
        }
        let text = String::from_utf8(bytes).ok().with_context(damaged)?;
        let theirs = serialize::project_of(&text, &path)?;
        ensure!(theirs.foreign.damage().is_empty(), "{}", damaged());
        let older = older_of(&theirs);
        let mut r = self.bring_in(s, theirs, text, disk, None, Some(&l), decide, spare)?;
        if r.open.is_empty() {
            r.mended.extend(older)
        }
        if r.open.is_empty() {
            s.known.lock().1 = Some(hash)
        }
        r.settled.splice(0..0, first.settled);
        r.mended.splice(0..0, first.mended);
        r.kept.splice(0..0, first.kept);
        r.kept.push((Side::Ours, kept));
        (r.changed, r.strange) = (true, true);
        for c in &mut r.open {
            c.text = format!("{} (the film was written by something that does not share it: an older copy, a version before, another program)", c.text)
        }
        Ok(r)
    }
    /// The film as it was when the work was begun that is open now: among its states that are kept.
    fn begun_from(&self, film: &Path, hash: Option<u64>) -> Result<Project> {
        let uuid = self.uuid();
        let other = || format!("what is open here was not made from what {} holds now, and others have it open: nothing was written. project(op=save_as) writes another file, project(op=merge) brings the two together, project(op=restore) goes back to an older state as an edit", film.display());
        let hash = hash.with_context(other)?;
        let dirs: Vec<PathBuf> = saves::all(film, Some(&uuid)).into_iter().map(|d| d.0).collect();
        let files = dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pounce"));
        let text = files.filter_map(|f| pn_base::bounded::read(&f, pn_base::bounded::PROJECT).ok()).find(|b| hash64(b, 0) == hash).and_then(|b| String::from_utf8(b).ok()).with_context(other)?;
        serialize::project_of(&text, film)
    }
    /// `strange`: `theirs` was written by something that does not share the film; this is what those who do saved last.
    #[allow(clippy::too_many_arguments)]
    fn bring_in(&self, s: &Shared, mut theirs: Project, text: String, disk: Disk, from: Option<Project>, strange: Option<&ProjectRef>, decide: &dyn Fn(&Conflict) -> Option<Side>, spare: bool) -> Result<Refreshed> {
        // (numbers that a program has given which notes nothing of it: all who read them say the same of them)
        if !theirs.origins.is_empty() {
            let (end, of) = (theirs.origins.end(), hash64(theirs.uuid.as_bytes(), 0x15).max(1));
            for n in ways::numbers_of(&theirs).range(end..) {
                theirs.origins.lay(*n, n + 1, of, *n)
            }
        }
        // what others have locked stays as they have it: nobody decides otherwise. (Nothing else is decided by a lock: it keeps others from changing a thing from then
        // on, and what was made before it is as any other change.)
        let held: Vec<Held> = s.locks(&self.snapshot()).into_iter().filter(|h| !h.mine).collect();
        for _ in 0..16 {
            let (cur, base, rev) = {
                let h = self.hist.lock();
                ensure!(h.drag.is_none(), "something is being dragged: let go of it first");
                let base = from.clone().map(Arc::new).or_else(|| h.saved.clone()).context("what is open is not what the film holds (an older state, repaired work): save it under another name, or open the film again")?;
                (h.cur().clone(), base, self.revision())
            };
            // (those who share it have saved it: it was made from what it was before, as what is open here was, also where something was saved, undone and saved again)
            let known = from.is_none() && strange.is_none() && s.of_those(disk.seen().hash);
            let cur = match known && !ways::comes_from(&base, &cur) {
                true => {
                    let mut c = (*cur).clone();
                    c.knows(&base);
                    Arc::new(c)
                }
                false => cur,
            };
            let of = |c: &Conflict| held.iter().find(|h| holds(&cur, &theirs, h, c));
            let refused = std::cell::RefCell::new(None);
            let who = |c: &Conflict| match (decide(c), of(c)) {
                (Some(Side::Ours), Some(h)) => {
                    refused.borrow_mut().get_or_insert_with(|| format!("{}:{} '{}' is locked by {}: what they have saved of {} holds until they unlock it; nothing was changed. theirs keeps yours as a state of the film", h.thing.kind, h.thing.id, h.name, h.by, c.object));
                    None
                }
                (d, _) => d,
            };
            // (somebody has written over what was saved, without having seen it: it is joined from what they have seen)
            // (written by something that does not share it: from what was saved last, where the numbers of what it wrote can be read against it; a program that notes
            // nothing of numbers, from the newest state that it can have been made from)
            let base = match strange {
                Some(l) if ways::comes_from(l, &theirs) => l.clone(),
                None if known || ways::comes_from(&base, &theirs) => base,
                _ => s.made_from(&cur, &theirs).unwrap_or(base),
            };
            if !known && !(ways::comes_from(&base, &cur) && ways::comes_from(&base, &theirs)) {
                let film = self.path().unwrap_or_default();
                return Err(NoCommonState(format!("what is in {} now does not come from what it was: an older copy, or another project, was put in its place. Nothing was written. project(op=save, overwrite=true) puts what is open there (what is there is kept), project(op=save_as) writes another file, project(op=open) reads it again", film.display())).into());
            }
            // (who does not bring in the snapshots of others has removed none: the film has lost them, and what is open here has not)
            let there = (strange.is_some() || !s.keeps_named(disk.seen().hash)).then(|| Project { snapshots: named::lent(&theirs.snapshots, &base.snapshots), ..theirs.clone() });
            let there = there.as_ref().unwrap_or(&theirs);
            let mut j = if known { ways::join_known(&base, &cur, there, &who, false)? } else { ways::join_as(&base, &cur, there, &who, strange.is_some())? };
            if let Some(e) = refused.into_inner() {
                bail!(e)
            }
            if !j.open.is_empty() {
                for c in &mut j.open {
                    if let Some(h) = of(c) {
                        c.text = format!("{} (locked by {})", c.text, h.by)
                    }
                }
                return Ok(Refreshed { changed: true, open: j.open, settled: j.settled, mended: j.mended, kept: vec![], strange: false });
            }
            // what loses is kept first
            let lost = |side: Side| j.settled.iter().any(|x| x.1 != side);
            let mut kept = vec![];
            if lost(Side::Ours) {
                kept.push((Side::Ours, self.keep_state(&cur).context("what you have made and is not saved could not be kept: nothing was changed")?))
            }
            if lost(Side::Theirs) {
                kept.push((Side::Theirs, self.keep_bytes(text.as_bytes()).context("what others have saved could not be kept: nothing was changed")?))
            }
            let (p, told) = {
                let mut h = self.hist.lock();
                if self.revision() != rev {
                    continue;
                }
                let mut draft = j.p;
                (draft.path, draft.uuid) = (cur.path.clone(), cur.uuid.clone());
                h.file.stamp_edit(&cur, &mut draft);
                // (what joining them gave a number: a track for what lay over something. Not all below the next one that is free: others give theirs among those)
                draft.gave(cur.next_id, h.giver);
                // (what the film holds, in the numbers that its things have here)
                let mut film = ways::in_numbers_of(&draft, &theirs);
                (film.next_id, film.origins) = (draft.next_id, draft.origins.clone());
                let theirs = h.file.stamped(&Arc::new(film));
                let next = h.file.stamped(&Arc::new(draft));
                // (a place of one's own in which numbers were given that are not one's own is none any more)
                let place = h.lane.clone();
                if ways::numbers_of(&next).range(place).any(|n| cur.origins.of(*n).is_none_or(|o| o.0 != h.giver)) {
                    h.lane = 0..0
                }
                let saved = if differs(&cur, &base) { theirs } else { next.clone() };
                let told = if differs(&next, &cur) {
                    if spare && h.pos + 1 < h.v.len() {
                        return Err(UndoneWaits.into());
                    }
                    h.file.learn(&cur, &next);
                    h.free = Some(h.free.unwrap_or(0).max(next.next_id));
                    self.keep_undone_in(&mut h)?;
                    let pos = h.pos;
                    drop(h.part(pos + 1));
                    let e = acting_as(OTHERS, || Entry::new(next.clone(), "Changes of others", ""));
                    let mine = (h.theirs, h.own);
                    h.push(e);
                    (h.theirs, h.own) = mine;
                    self.cur.store(next.clone());
                    true
                } else {
                    false
                };
                if !differs(&next, &saved) {
                    h.base = h.v[h.pos].serial
                }
                s.was(h.saved.take());
                h.saved = Some(saved);
                // (what it was made from is in it now)
                h.file.apart = false;
                h.file.disk = Some(disk);
                (h.cur().clone(), told.then(|| self.bump()))
            };
            if let Some(rev) = told {
                self.notify(&p, rev);
            }
            return Ok(Refreshed { changed: true, open: vec![], settled: j.settled, mended: j.mended, kept, strange: false });
        }
        bail!("the project changes faster than what others did can be brought in; nothing was done")
    }
    /// A state of this project that something else takes the place of: it is among the states of the film, and no save turns it out.
    pub fn keep_state(&self, p: &Project) -> Result<PathBuf> {
        let (path, uuid, sealed) = { let h = self.hist.lock(); (h.file.path.clone(), h.file.uuid.clone(), h.file.sealed.clone()) };
        keep_of(&path, &uuid, sealed, p)
    }
    fn keep_bytes(&self, bytes: &[u8]) -> Result<PathBuf> {
        let (path, uuid) = { let h = self.hist.lock(); (PathBuf::from(&h.file.path), h.file.uuid.clone()) };
        backups::keep_lost(&saves::Film::at(&guard::real(&path)?, &uuid), bytes)
    }
    /// Whose steps, of those that are in no file, have changed an object ("clip:12", "project"): not one's own.
    pub fn unsaved_by_others(&self, me: &str, object: &str) -> Vec<String> {
        let (at, n) = {
            let h = self.hist.lock();
            let base = h.v.iter().position(|e| e.serial == h.base).unwrap_or(0);
            (base.min(h.pos)..base.max(h.pos), h.v.len())
        };
        let mut who = std::collections::BTreeSet::new();
        let steps = self.history();
        for i in at.filter(|_| steps.len() == n) {
            let actor = &steps[i + 1].actor;
            if actor == me || actor == OTHERS || who.contains(actor) {
                continue;
            }
            // (what cannot be read back may be theirs)
            let differs = match (self.state_at(i), self.state_at(i + 1)) {
                (Ok(a), Ok(b)) => object_of(&a, object) != object_of(&b, object),
                _ => true,
            };
            if differs {
                who.insert(actor.clone());
            }
        }
        // (work that was taken up is of those who made it)
        who.extend(self.hist.lock().file.taken.iter().flat_map(|t| t.who.iter().cloned()).filter(|w| w != me));
        who.into_iter().map(|w| if w.is_empty() { "somebody else".into() } else { w }).collect()
    }
    /// Before the film is written: what others have saved is in what is written. The turn, as long as it is held; None: the film is shared no more, and somebody has it.
    /// `over`: what is there is replaced also where it does not come from what it was; `spare`: nothing comes in while something can be redone.
    pub(super) fn begin_turn(&self, s: &Shared, over: bool, spare: bool) -> Result<Option<Turn>> {
        if !self.go_on(s)? {
            return Ok(None);
        }
        let turn = s.turn()?;
        let r = self.refresh_turn(s, &|_| None, true, spare);
        // (what is there is replaced, and kept apart)
        if over && r.as_ref().map_or_else(|e| e.is::<NoCommonState>(), |r| r.strange && !r.open.is_empty()) {
            let disk = self.path().and_then(|p| Disk::of(&p));
            let mut h = self.hist.lock();
            (h.file.disk, h.file.apart) = (disk, true);
            return Ok(Some(turn));
        }
        let r = r?;
        if !r.open.is_empty() {
            let l: Vec<String> = r.open.iter().take(4).map(|c| format!("{}{}", c.object, if c.field.is_empty() { String::new() } else { format!(" {}", c.field) })).collect();
            let more = r.open.len().saturating_sub(4);
            bail!("others have saved other values of {}{}; nothing was written. collab(op=refresh, prefer=mine|theirs or resolve) says which ones hold, then save again", l.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() });
        }
        if !r.mended.is_empty() {
            pn_base::output::say(format!("what others have saved and what is open did not fit together everywhere, and was mended: {}", r.mended.iter().take(6).cloned().collect::<Vec<_>>().join("; ")))
        }
        Ok(Some(turn))
    }
}
/// What was put right in a film that a version before 8 did there by what it may do (`Foreign::damage` leaves it out).
fn older_of(p: &Project) -> Vec<String> {
    p.foreign.repairs()[p.foreign.damage().len()..].to_vec()
}
/// What a project says of one object.
fn object_of(p: &Project, object: &str) -> serde_json::Value {
    let (kind, id) = object.split_once(':').map_or((object, 0), |(k, i)| (k, i.split(['.', '/']).next().and_then(|i| i.parse::<Id>().ok()).unwrap_or(0)));
    let v = |x: serde_json::Result<serde_json::Value>| x.unwrap_or_default();
    match kind {
        "clip" => p.sequences.values().find_map(|s| s.find(id)).map_or(json!(null), |(t, _, c)| json!([t.id, v(serde_json::to_value(&**c))])),
        "track" => p.sequences.values().find_map(|s| s.track(id)).map_or(json!(null), |t| v(serde_json::to_value(&**t))),
        "timeline" => p.sequences.get(&id).map_or(json!(null), |s| v(serde_json::to_value(&**s))),
        "media" => p.media.get(&id).map_or(json!(null), |m| v(serde_json::to_value(&**m))),
        _ => v(serde_json::to_value(Project { media: Default::default(), sequences: Default::default(), ui: Default::default(), ..p.clone() })),
    }
}
/// A bin and those in it, however deep.
pub fn bins_in(p: &Project, id: Id) -> std::collections::BTreeSet<Id> {
    let mut all = std::collections::BTreeSet::from([id]);
    loop {
        let more: Vec<Id> = p.bins.iter().filter(|b| all.contains(&b.parent) && !all.contains(&b.id)).map(|b| b.id).collect();
        if more.is_empty() {
            return all;
        }
        all.extend(more)
    }
}
/// What the conflict is of is what is locked, or in it (a locked bin: all that is in it however deep).
fn holds(p: &Project, other: &Project, h: &Held, c: &Conflict) -> bool {
    // (bins and compositions are members of the project)
    let member = || {
        let (list, rest) = c.field.split_once('.')?;
        let kind = match list {
            "bins" => "bin",
            "comps" => "comp",
            _ => return None,
        };
        Some((kind, rest.split('.').next()?.parse::<Id>().ok()?))
    };
    let Some((kind, id)) = c.object.split_once(':').and_then(|(k, i)| Some((k, i.parse::<Id>().ok()?))).or_else(|| (c.object == "project").then(member).flatten()) else { return false };
    let in_timeline = |s: &Sequence| match kind {
        "timeline" => s.id == id,
        "track" => s.track(id).is_some(),
        "clip" => s.clip(id).is_some(),
        _ => false,
    };
    let any = |f: &dyn Fn(&Project) -> bool| f(p) || f(other);
    match h.thing.kind.as_str() {
        "bin" => any(&|p| {
            let all = bins_in(p, h.thing.id);
            let of = |b: Id| b != 0 && all.contains(&b);
            match kind {
                "bin" => all.contains(&id),
                "media" => p.media.get(&id).is_some_and(|m| of(m.bin)),
                "comp" => p.comps.get(&id).is_some_and(|k| of(k.bin)),
                _ => p.sequences.values().any(|s| of(s.bin) && in_timeline(s)),
            }
        }),
        "timeline" => any(&|p| p.sequences.get(&h.thing.id).is_some_and(|s| in_timeline(s))),
        k => k == kind && h.thing.id == id,
    }
}
