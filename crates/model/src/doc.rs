//! Document: the live project + undo history. Readers take wait-free snapshots; edits are serialized and transactional:
//! the closure gets a private `&mut Project` (cheap Arc clone); if it fails nothing changes.
pub use crate::lock::Whereabouts;
use crate::backups::{self, Saver};
use crate::lock::{Disk, Holder, Lock};
use crate::model::*;
use crate::unsaved::{Opening, Taken as TakenUp};
use crate::whose::{Begun, How};
use crate::past::{Kept as Away, Past};
pub use crate::past::{Limits as UndoLimits, News as UndoNews, Room as UndoRoom};
use crate::{guard, lock, saves, serialize};
use arc_swap::ArcSwap;
use parking_lot::Mutex;
pub mod copy;
mod queued;
pub mod shared;
mod shelf;
mod undone;
pub use undone::{Undone, kept_undone, whose};
pub use shelf::OpenProject;
use serde_json::json;
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// One state of the project. `serial` names it while the document is open, also after older entries were dropped.
#[derive(Clone)]
struct Entry {
    /// None: the state is not in the window, but in `away`.
    p: Option<ProjectRef>,
    away: Option<Away>,
    /// It is being put away, or that cannot be done.
    stays: bool,
    label: String,
    key: String,
    when: Instant,
    at: u64,
    actor: String,
    serial: u64,
    /// Names the state: another one each time the step's state is replaced (a drag that goes on, a key that repeats).
    version: u64,
    cost: usize,
}
/// Who makes the steps with which the changes of other computers come in.
pub const OTHERS: &str = "others";
impl Entry {
    /// What others did: undo does not go behind it.
    fn barrier(&self) -> bool {
        self.actor == OTHERS
    }
    fn new(p: ProjectRef, label: &str, key: &str) -> Entry {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        Entry {
            p: Some(p),
            away: None,
            stays: false,
            label: label.into(),
            key: key.into(),
            when: Instant::now(),
            at,
            actor: ACTOR.with(|a| a.borrow().clone()),
            serial: {
                let n = SERIAL.fetch_add(1, Ordering::Relaxed);
                MADE.with_borrow_mut(|m| m.iter_mut().for_each(|m| m.push(n)));
                n
            },
            version: SERIAL.fetch_add(1, Ordering::Relaxed),
            cost: 0,
        }
    }
}
/// Serials and versions of entries.
static SERIAL: AtomicU64 = AtomicU64::new(1);
thread_local! { static ACTOR: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
/// Runs `f` with every edit made on this thread attributed to `who` ("person", "agent:claude-code", ...).
pub fn acting_as<R>(who: &str, f: impl FnOnce() -> R) -> R {
    struct Restore(String);
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTOR.with(|a| *a.borrow_mut() = std::mem::take(&mut self.0))
        }
    }
    let _old = Restore(ACTOR.with(|a| std::mem::replace(&mut *a.borrow_mut(), who.into())));
    f()
}
thread_local! { static MADE: std::cell::RefCell<Option<Vec<u64>>> = const { std::cell::RefCell::new(None) }; }
/// The numbers of the steps that `f` makes on this thread, of whatever project.
pub fn steps_made<R>(f: impl FnOnce() -> R) -> (R, Vec<u64>) {
    struct Back(Option<Vec<u64>>);
    impl Drop for Back {
        fn drop(&mut self) {
            MADE.set(self.0.take())
        }
    }
    let _back = Back(MADE.replace(Some(vec![])));
    let r = f();
    let made = MADE.with_borrow_mut(|m| m.take()).unwrap_or_default();
    (r, made)
}
/// The number that the next step gets, of whatever project: those that are made from now on have this one or a higher one.
pub fn next_serial() -> u64 {
    SERIAL.load(Ordering::Relaxed)
}
/// Who edits on this thread.
pub fn actor() -> String {
    ACTOR.with(|a| a.borrow().clone())
}
/// Why a project counts as changed although nobody changed anything: what is open is not what its file holds.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Unsaved {
    /// The file is damaged, and what is open is it as repaired (`Foreign::repairs` says what). The same file is repaired in the same way again.
    Repaired,
    /// An older state is open in the place of the file, which is as it was.
    Older,
}
struct Hist {
    v: Vec<Entry>,
    pos: usize,
    saved: Option<ProjectRef>,
    /// `saved` is what was opened, and that is not in the file yet.
    pending: Option<Unsaved>,
    drag: Option<Drag>,
    file: Session,
    /// The state before the first edit of an agent since the project was opened; it goes into the backups with the next save. `Some(None)`: it did.
    before_agent: Option<Option<ProjectRef>>,
    /// Since the last save an agent, a person changed something.
    theirs: bool,
    own: bool,
    /// The step that is in the file (its serial).
    base: u64,
    /// States that are not in the window.
    past: Arc<Past>,
    /// Whether these two differ: the current and the saved one, when it was asked last.
    known: std::cell::RefCell<Option<(Weak<Project>, Weak<Project>, bool)>>,
    /// States that were looked at without going there (by their version).
    looked: std::collections::VecDeque<(u64, ProjectRef)>,
    /// Who gives the numbers of this opening, and the next one that is free of those that were given so.
    giver: u64,
    free: Option<Id>,
    /// Its place in a film that is shared.
    lane: std::ops::Range<Id>,
    /// Jobs that came into the queue by no step (`queued`): states whose version is below the number have them too.
    came: Vec<(u64, crate::queue::Came)>,
    /// The first state as it was before they came into it.
    begun: Option<ProjectRef>,
}
/// What belongs to the open file and this machine, not to the project: never undone, never part of a comparison of work. Published
/// snapshots carry a copy for their readers (`Project::path`, `uuid`, a name taken from the file, `MediaItem::offline`).
#[derive(Default)]
struct Session {
    /// Absolute, "" = never saved.
    path: String,
    uuid: String,
    /// Paths of media whose file is missing.
    missing: HashSet<String>,
    /// Paths of small copies (proxies) that are missing, and those of them that nobody was told of.
    gone: HashSet<String>,
    lost: HashSet<String>,
    /// What lies under the paths of media now, where it is not what was imported (the path, and the stamp of what was).
    replaced: HashMap<(String, u64), Arc<Replaced>>,
    /// What was found since a person, and an agent, were told of it.
    news: [HashSet<(String, u64)>; 2],
    /// The time that the file had at the last look at it, by the same.
    looked: HashMap<(String, u64), i64>,
    /// Paths an edit spoke of since the last look at the disk began: it knows better than that look.
    told: HashSet<String>,
    /// Somebody called the project "Untitled" on purpose: it is not named after its file.
    untitled: bool,
    /// The file as it was read or written; None = there was none.
    disk: Option<Disk>,
    /// This opening: what it keeps of its unsaved work has a file of its own, which nobody else writes.
    opening: Opening,
    own: Option<PathBuf>,
    /// The revision that `own` holds, and the one that somebody else (the window) has kept, or that is not wanted.
    own_at: u64,
    safe: u64,
    /// The one that was given up.
    given: u64,
    /// Work of another session that this one goes on with, and the file that it belongs to.
    taken: Option<TakenUp>,
    /// The thing that is kept which this was read from: as long as both are as they were, it needs no other copy.
    seen: Option<TakenUp>,
    of: Option<PathBuf>,
    /// What the file holds is not what this was made from: an older state was opened in its place.
    apart: bool,
    /// What was opened is work that was not saved: it goes on from what its file holds.
    ahead: bool,
    /// The folder of states that it was read from.
    from: Option<PathBuf>,
    /// The step that brought a version back.
    restored: Option<u64>,
    /// What is noted of numbers in what it saved last (`synced`): those of its saves among them.
    saves: Option<crate::origins::Origins>,
    /// The mark of the film that this opening went on from (`synced::keep_base`).
    found: Option<String>,
    /// Copies of the film that were brought in (`synced`), and by which step: no save has said so yet.
    joined: Vec<(u64, Vec<u8>)>,
    /// A copy of a thing that is kept: what is known of the film that it is of.
    begun: Option<Begun>,
    /// It was opened to be looked at.
    reading: bool,
    /// The name of the key that its file is written with.
    sealed: Option<Arc<str>>,
    /// The film is open in several places at the same time.
    shared: Option<Arc<shared::Shared>>,
}
impl Session {
    fn of(p: &Project) -> Session {
        let uuid = if safe_uuid(&p.uuid) { p.uuid.clone() } else { new_uuid() };
        let missing = p.media.values().filter(|m| m.offline).map(|m| m.path.clone()).collect();
        let gone = p.media.values().filter(|m| m.proxy_gone).map(|m| m.proxy_path.clone()).collect();
        let replaced = p.media.values().filter_map(|m| Some((Session::key(m), m.replaced.clone()?))).collect();
        Session { path: p.path.clone(), sealed: p.sealed.clone(), uuid, missing, gone, replaced, opening: Opening::new(), ..Default::default() }
    }
    /// (parts of one file, and one that is read in two ways, have facts of their own)
    fn key(m: &MediaItem) -> (String, u64) {
        let d = m.decode.source();
        let way = if d == Default::default() { 0 } else { hash64(format!("{d:?}").as_bytes(), 1) };
        (m.path.clone(), m.imported().stamp() ^ way)
    }
    /// What lies there instead of what was imported.
    fn found(&self, m: &MediaItem) -> Option<&Arc<Replaced>> {
        if self.replaced.is_empty() { None } else { self.replaced.get(&Session::key(m)) }
    }
    /// The item says of its file what this session knows.
    fn knows(&self, m: &MediaItem) -> bool {
        m.offline == self.offline(m)
            && m.proxy_gone == self.proxy_gone(m)
            && match (self.found(m), &m.replaced) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
    fn offline(&self, m: &MediaItem) -> bool {
        !self.missing.is_empty() && self.missing.contains(&m.path)
    }
    fn proxy_gone(&self, m: &MediaItem) -> bool {
        !self.gone.is_empty() && !m.proxy_path.is_empty() && self.gone.contains(&m.proxy_path)
    }
    /// The name a project has in the interface: its own, else the one of its file.
    fn name(&self, own: &str) -> String {
        let chosen = own == "Untitled" && self.untitled;
        if unnamed(own) && !chosen && !self.path.is_empty() { file_stem(&self.path).into() } else { own.into() }
    }
    /// Puts the copy into a state that is about to be published.
    fn stamp(&self, p: &mut Project) {
        if p.path != self.path {
            p.path = self.path.clone()
        }
        if p.uuid != self.uuid {
            p.uuid = self.uuid.clone()
        }
        if p.sealed != self.sealed {
            p.sealed = self.sealed.clone()
        }
        if unnamed(&p.name) {
            p.name = self.name(&p.name)
        }
        // (asked first: the table is copied where one of them is changed)
        if p.media.values().all(|m| self.knows(m)) {
            return;
        }
        for m in p.media.values_mut().filter(|m| !self.knows(m)) {
            let (offline, gone, found) = (self.offline(m), self.proxy_gone(m), self.found(m).cloned());
            let m = Arc::make_mut(m);
            (m.offline, m.proxy_gone) = (offline, gone);
            m.becomes(found);
        }
    }
    fn stamped(&self, p: &ProjectRef) -> ProjectRef {
        let named = !unnamed(&p.name) || self.name(&p.name) == p.name;
        if p.path == self.path && p.uuid == self.uuid && p.sealed == self.sealed && named && p.media.values().all(|m| self.knows(m)) {
            return p.clone();
        }
        let mut q = Project::clone(p);
        self.stamp(&mut q);
        Arc::new(q)
    }
    /// The same for the result of an edit; media the edit did not touch keep their mark.
    fn stamp_edit(&self, base: &Project, p: &mut Project) {
        (p.path, p.uuid, p.sealed) = (self.path.clone(), self.uuid.clone(), self.sealed.clone());
        // "Untitled" can be chosen
        if unnamed(&p.name) && (p.name == base.name || p.name.is_empty()) {
            p.name = self.name(&p.name)
        }
        if p.media.same(&base.media) {
            return;
        }
        for (id, m) in p.media.iter_mut() {
            let gone = self.proxy_gone(m);
            if m.proxy_gone != gone && base.media.get(id).is_none_or(|o| !Arc::ptr_eq(o, m)) {
                Arc::make_mut(m).proxy_gone = gone
            }
        }
        for (id, m) in p.media.iter_mut() {
            let old = base.media.get(id);
            if old.is_some_and(|o| Arc::ptr_eq(o, m)) {
                continue;
            }
            match &m.replaced {
                // an edit that reads the file again, or names another one, says what the item is made of from now on
                Some(r) if m.info != r.now || old.is_some_and(|o| o.path != m.path) => Arc::make_mut(m).replaced = None,
                // from another project, or from an earlier state: what was imported, and what is known of it now
                Some(_) if !self.knows(m) => {
                    let found = self.found(m).cloned();
                    Arc::make_mut(m).becomes(found)
                }
                None if self.found(m).is_some() => {
                    let found = self.found(m).cloned();
                    Arc::make_mut(m).becomes(found)
                }
                _ => {}
            }
        }
    }
    /// What a look found under a path.
    fn learn_replaced(&mut self, f: Found) {
        let (mut change, now, why) = match f.what {
            Lies::Unknown => return,
            Lies::Imported => {
                self.replaced.remove(&f.key);
                self.looked.insert(f.key, f.item.imported().mtime_ns);
                return;
            }
            Lies::Replaced(c, i, w) => (c, i, w),
        };
        let was = self.looked.insert(f.key.clone(), now.mtime_ns);
        let old = self.replaced.get(&f.key);
        let before = old.is_some_and(|o| o.change == Change::Written);
        if change == Change::Touched && (before || was.is_some_and(|t| t != now.mtime_ns)) {
            change = Change::Written
        }
        if old.is_none_or(|o| (o.change, &o.why) != (change, &why) || o.now != now) {
            for n in self.news.iter_mut().filter(|_| change.told()) {
                n.insert(f.key.clone());
            }
            let r = Replaced::found(old.map(|o| &**o), change, now, f.item.imported(), why);
            self.replaced.insert(f.key, Arc::new(r));
        }
    }
    /// An edit that adds or relinks media knows whether the file is there.
    fn learn(&mut self, base: &Project, draft: &Project) {
        for (id, m) in &draft.media {
            if base.media.get(id).is_some_and(|o| Arc::ptr_eq(o, m)) {
                continue;
            }
            self.told.insert(m.path.clone());
            if m.offline {
                self.missing.insert(m.path.clone());
            } else {
                self.missing.remove(&m.path);
            }
        }
        self.untitled |= draft.name != base.name && draft.name == "Untitled";
    }
}
fn unnamed(name: &str) -> bool {
    name.is_empty() || name == "Untitled"
}
/// Used in file names: letters, digits and dashes only.
pub fn safe_uuid(s: &str) -> bool {
    (8..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
/// An open direct-manipulation gesture: every update is computed from `base`, so a drag never accumulates rounding and Escape restores exactly.
struct Drag {
    base: ProjectRef,
    label: String,
    pushed: bool,
    redo: Vec<Entry>,
    /// Where its numbers come from.
    numbers: Option<std::ops::Range<Id>>,
    /// Who pulls.
    by: std::thread::ThreadId,
}
/// Where the numbers of an edit began, and what the counter was.
struct Start {
    lane: crate::origins::Lane,
    next: Id,
}
impl Hist {
    fn begin(p: Project, saved: bool, older: bool, label: &str, limits: UndoLimits) -> (Hist, ProjectRef) {
        let file = Session::of(&p);
        let p = file.stamped(&Arc::new(p));
        let pending = match () {
            _ if older => Some(Unsaved::Older),
            _ if saved && !p.foreign.repairs().is_empty() => Some(Unsaved::Repaired),
            _ => None,
        };
        let first = Entry::new(p.clone(), label, "");
        (
            Hist {
                base: first.serial,
                v: vec![first],
                pos: 0,
                saved: (saved || older).then(|| p.clone()),
                pending,
                drag: None,
                file, before_agent: None, theirs: false, own: false, past: Past::new(limits), known: Default::default(), looked: Default::default(), giver: crate::origins::new_origin(), free: None, lane: 0..0, came: vec![], begun: None },
            p,
        )
    }
    /// Where the numbers of an edit come from. After an undo: behind all that were given. Where others edit the same film at the same time: from a place of one's own,
    /// so that all of them call things by one number.
    fn start(&mut self, base: &Project, p: &mut Project) -> Start {
        let lane = match (&self.file.shared, self.free) {
            (Some(_), _) => {
                if self.lane.start >= self.lane.end && base.next_id < crate::validate::MAX_ID / 2 {
                    self.lane = crate::origins::apart(base.next_id)
                }
                self.lane.clone()
            }
            (None, Some(n)) if n > base.next_id => n..n + crate::origins::BLOCK,
            _ => 0..0,
        };
        self.put(base, p, lane)
    }
    fn put(&self, base: &Project, p: &mut Project, lane: std::ops::Range<Id>) -> Start {
        p.lane = crate::origins::Lane { first: lane.start, next: lane.start, end: lane.end, below: base.next_id };
        p.next_id = base.next_id.max(lane.end);
        Start { lane: p.lane, next: p.next_id }
    }
    /// Who gave the numbers that it has given is noted. `again`: they are those of the same gesture, a moment ago.
    fn finish(&mut self, base: &Project, p: &mut Project, s: &Start, again: bool) {
        let lane = std::mem::take(&mut p.lane);
        if lane.end != 0 && (lane.first, lane.end) != (s.lane.first, s.lane.end) {
            // (a draft that was begun before others were given and undone: its numbers may be among them)
            let (first, gave) = (base.next_id.max(lane.end), lane.next > lane.first);
            if gave || p.next_id > first {
                self.giver = crate::origins::new_origin()
            }
            if gave {
                p.origins.lay(lane.first, lane.next, self.giver, lane.first)
            }
            match p.next_id > first {
                true => p.origins.lay(first, p.next_id, self.giver, first),
                false => p.next_id = base.next_id.max(lane.below).max(if gave { lane.next } else { 0 }),
            }
            return;
        }
        if s.lane.end == 0 || lane.end == 0 {
            // (as they follow each other; a draft that was made elsewhere may have some that were given already)
            if p.next_id > base.next_id && self.file.shared.is_some() {
                // (a state that was put in the place of this one: steps that were taken back, a version of before)
                p.gave(base.next_id, self.giver)
            } else if p.next_id > base.next_id {
                if !again && self.free.is_some_and(|n| base.next_id < n) {
                    self.giver = crate::origins::new_origin()
                }
                p.origins.settle(base.next_id, p.next_id, self.giver)
            }
            return;
        }
        let end = lane.next.max(s.lane.next);
        let more = p.next_id > s.next;
        if end > s.lane.next {
            match self.file.shared.is_some() {
                // (what came back has the numbers of who gave them)
                true => p.origins.lay_rest(s.lane.next, end, self.giver),
                // (those between are its own as well: what was undone)
                false => p.origins.settle(base.next_id, end, self.giver),
            }
        }
        match more {
            true if self.file.shared.is_some() => p.gave(s.next, self.giver),
            true => p.origins.lay_rest(s.next, p.next_id, self.giver),
            false => p.next_id = base.next_id.max(lane.below).max(if end > s.lane.next { end } else { 0 }),
        }
    }
    /// The state is there for all to see, with the numbers that it has.
    fn gave(&mut self, base: &Project, p: &Project, s: &Start) {
        if p.next_id > base.next_id {
            self.free = Some(self.free.unwrap_or(0).max(p.next_id))
        }
        if self.file.shared.is_some() && s.lane.end != 0 && self.lane.end == s.lane.end {
            // (the first of one's own that nothing has)
            self.lane.start = (self.lane.start..self.lane.end).find(|n| p.origins.of(*n).is_none_or(|o| o.0 != self.giver)).unwrap_or(self.lane.end)
        }
    }
    /// What is only looked at stays as it is.
    fn may_change(&self) -> Result<()> {
        ensure!(!self.file.reading, "'{}' is open read-only; nothing was changed. project(op=save_as) makes a copy that can be changed, project(op=open) without readonly opens it to be worked on", self.cur().name);
        Ok(())
    }
    /// The current state is always there.
    fn cur(&self) -> &ProjectRef {
        self.v[self.pos].p.as_ref().expect("the current state of the project")
    }
    fn changed(&self) -> bool {
        let (cur, Some(saved)) = (self.cur(), &self.saved) else { return true };
        if Arc::ptr_eq(saved, cur) {
            return false;
        }
        // (asked in every frame; a state that was read back shares less with the one that was saved)
        if let Some((a, b, r)) = &*self.known.borrow()
            && a.as_ptr() == Arc::as_ptr(cur)
            && b.as_ptr() == Arc::as_ptr(saved)
        {
            return *r;
        }
        let r = differs(saved, cur);
        *self.known.borrow_mut() = Some((Arc::downgrade(cur), Arc::downgrade(saved), r));
        r
    }
    /// Nobody has changed what was read from a thing that is kept, and that is there as it was.
    fn as_found(&self) -> bool {
        self.steps().is_empty() && self.came.is_empty() && self.file.seen.as_ref().is_some_and(|t| t.intact())
    }
    /// The step is one of those that are not in the file.
    fn after(&self, serial: u64) -> bool {
        let at = self.v.iter().position(|e| e.serial == self.base);
        self.v.iter().take(self.pos + 1).position(|e| e.serial == serial).is_some_and(|i| at.is_none_or(|b| i > b))
    }
    /// How many steps are between this state and the one in the file, and whose they are.
    fn steps(&self) -> &[Entry] {
        let at = self.v.iter().position(|e| e.serial == self.base).unwrap_or(0);
        &self.v[at.min(self.pos) + 1..=at.max(self.pos)]
    }
    fn unsaved(&self) -> (u64, std::collections::BTreeSet<String>) {
        let steps = self.steps();
        let mut who: std::collections::BTreeSet<String> = steps.iter().map(|e| e.actor.clone()).filter(|a| !a.is_empty()).collect();
        let t = self.file.taken.as_ref();
        who.extend(t.into_iter().flat_map(|t| t.who.iter().cloned()));
        ((steps.len() + self.jobs_unsaved()) as u64 + t.map_or(0, |t| t.edits), who)
    }
    /// Somebody changed something, or went to another state.
    fn touched(&mut self, actor: &str) {
        if actor.starts_with("agent:") { self.theirs = true } else { self.own = true }
    }
    fn push(&mut self, mut e: Entry) {
        self.touched(&e.actor);
        if self.before_agent.is_none() && e.actor.starts_with("agent:") {
            self.before_agent = Some(self.v.get(self.pos).and_then(|x| x.p.clone()).filter(|p| !p.sequences.is_empty() || !p.media.is_empty()));
        }
        e.cost = self.v.last().map_or(0, |l| cost(&e, l));
        self.held(e.cost as isize);
        self.v.push(e);
        self.pos = self.v.len() - 1;
        self.mark();
        self.forget();
    }
    /// The entry at `pos` in another state (a drag that goes on, a key that repeats): the same step.
    fn replace(&mut self, e: Entry) {
        self.touched(&e.actor);
        let pos = self.pos;
        let old = self.v[pos].cost;
        let cost = pos.checked_sub(1).filter(|b| self.v[*b].p.is_some()).map_or(old, |b| cost(&e, &self.v[b]));
        self.held(cost as isize - old as isize);
        self.v[pos] = Entry { serial: self.v[pos].serial, cost, ..e };
        self.mark();
        self.forget();
    }
    /// The window holds so much more.
    fn held(&self, n: isize) {
        let h = &self.past.held;
        h.store(h.load(Ordering::Relaxed).saturating_add_signed(n), Ordering::Relaxed)
    }
    /// Takes the steps from `n` on out.
    fn part(&mut self, n: usize) -> Vec<Entry> {
        let v = self.v.split_off(n.min(self.v.len()));
        self.held(-(v.iter().filter(|e| e.p.is_some()).map(|e| e.cost as isize).sum::<isize>()));
        v
    }
    fn rejoin(&mut self, v: Vec<Entry>) {
        self.held(v.iter().filter(|e| e.p.is_some()).map(|e| e.cost as isize).sum());
        self.v.extend(v)
    }
    /// The states to put away, the farthest ones first: where they are, and what they are known by. Whoever asks does it.
    fn far(&mut self, most: usize) -> Vec<Far> {
        let window = self.past.limits().window;
        // (the current one is there in any case)
        let mut held = self.past.more();
        let mut out = vec![];
        if held <= window {
            return out;
        }
        let (mut a, mut b) = (0, self.v.len() - 1);
        // (a little more than it takes: not for every step again)
        while held > window - window / 4 && out.len() < most {
            let there = |e: &Entry| e.p.is_some() && !e.stays;
            while a < self.pos && !there(&self.v[a]) {
                a += 1
            }
            while b > self.pos && !there(&self.v[b]) {
                b -= 1
            }
            if a == self.pos && b == self.pos {
                break;
            }
            let i = if self.pos - a >= b - self.pos { a } else { b };
            let e = &mut self.v[i];
            let Some(p) = e.p.clone() else { break };
            e.stays = true;
            out.push(Far { at: i, serial: e.serial, version: e.version, p, away: e.away.clone() });
            held = held.saturating_sub(e.cost);
            if i == a { a += 1 } else { b -= 1 }
        }
        out
    }
    /// They are put away. The states that are not held any more, for whoever drops them.
    fn put_away(&mut self, l: Vec<Far>) -> Vec<ProjectRef> {
        let mut out = vec![];
        for f in l {
            let same = |e: &Entry| (e.serial, e.version) == (f.serial, f.version);
            let i = if self.v.get(f.at).is_some_and(same) { Some(f.at) } else { self.v.iter().position(same) };
            let Some(i) = i else { continue };
            let current = i == self.pos;
            let e = &mut self.v[i];
            match f.away {
                None => {}
                Some(a) => {
                    (e.away, e.stays) = (Some(a), false);
                    if let Some(p) = e.p.take_if(|_| !current) {
                        let cost = e.cost;
                        self.held(-(cost as isize));
                        out.push(p)
                    }
                }
            }
        }
        out
    }
    /// The state at `n` is there again: it was read back.
    fn bring(&mut self, n: usize, p: ProjectRef) {
        let cost = unshared(&p, self.cur());
        (self.v[n].p, self.v[n].cost) = (Some(p), cost);
        self.held(cost as isize)
    }
    /// What the current state holds by itself: that is there in any case. Whoever moves it or puts another in its place says so.
    fn mark(&self) {
        self.past.own.store(self.v[self.pos].cost, Ordering::Relaxed)
    }
    /// A step whose state cannot be read back is none any more.
    fn strike(&mut self, n: usize, why: &AnyError) {
        logw!("undo", "step '{}': {why:#}", self.v[n].label);
        self.past.lost(&self.v[n].label, why);
        let e = self.v.remove(n);
        if e.p.is_some() {
            self.held(-(e.cost as isize))
        }
        if n < self.pos {
            self.pos -= 1
        }
    }
    /// The oldest steps go when neither the memory nor the disk takes more, as many as it takes.
    fn forget(&mut self) {
        let (mut n, mut held) = (0, 0);
        while n < self.pos && self.past.over(held) && !(n > 0 && self.past.frees()) {
            let e = &mut self.v[n];
            let p = e.p.take();
            held += if p.is_some() { e.cost } else { 0 };
            e.away = None;
            n += 1
        }
        if n > 0 {
            self.v.drain(..n);
            self.pos -= n;
            self.held(-(held as isize));
            self.past.went(n)
        }
    }
    /// The session changed (or an older state is shown): what is shown now, what a drag starts from and what was saved carry it.
    fn restamp(&mut self) -> ProjectRef {
        let p = self.file.stamped(self.cur());
        self.v[self.pos].p = Some(p.clone());
        if let Some(d) = &mut self.drag {
            d.base = self.file.stamped(&d.base)
        }
        // compared with the saved state: both carry the same session
        if let Some(s) = &mut self.saved {
            *s = self.file.stamped(s)
        }
        p
    }
    /// The current state with what a move in the history did to it noted, as a step of whoever moved (`by_ai::note`): an agent that goes past the
    /// steps of others, back or forth, changes the film as an edit would. Another version of the state; the same one where nothing is noted.
    fn noted(&mut self, was: &Project) -> ProjectRef {
        let p = self.cur().clone();
        let mut x = (*p).clone();
        if !crate::by_ai::note(was, &mut x) {
            return p;
        }
        let x = Arc::new(x);
        let more = unshared(&x, &p);
        let e = &mut self.v[self.pos];
        (e.p, e.away, e.stays, e.version, e.cost) = (Some(x.clone()), None, false, SERIAL.fetch_add(1, Ordering::Relaxed), e.cost + more);
        self.held(more as isize);
        self.mark();
        x
    }
    /// Takes the open gesture's entry back, as if it had never started.
    fn revert(&mut self, d: Drag) {
        if !d.pushed {
            return;
        }
        let pos = self.pos;
        self.part(pos);
        self.rejoin(d.redo);
        self.pos = pos - 1;
        if self.v[pos - 1].p.replace(d.base).is_none() {
            self.held(self.v[pos - 1].cost as isize)
        }
        self.mark()
    }
}
/// A state that is to be put away.
struct Far {
    at: usize,
    serial: u64,
    version: u64,
    p: ProjectRef,
    away: Option<Away>,
}
/// About how many bytes a step holds that the one before does not.
fn cost(e: &Entry, before: &Entry) -> usize {
    e.p.as_ref().zip(before.p.as_ref()).map_or(0, |(a, b)| unshared(a, b))
}
/// Puts states away for which there is no room in the window: `most` at once, as long as `go` says so and there are any.
fn make_room(hist: &Mutex<Hist>, past: &Arc<Past>, alone: bool, most: usize, go: impl Fn() -> bool) {
    let _in = past.enter(alone);
    // (what nothing needs any more goes first)
    past.write_out();
    while go() {
        let mut far = {
            let mut h = hist.lock();
            if !Arc::ptr_eq(&h.past, past) {
                return;
            }
            h.far(most)
        };
        if far.is_empty() {
            return;
        }
        for f in far.iter_mut().filter(|f| !f.away.as_ref().is_some_and(|a| past.sound(a))) {
            match past.pack(&f.p) {
                Ok(a) => f.away = Some(a),
                Err(e) => {
                    f.away = None;
                    logw!("undo", "a step stays as it is: {e:#}")
                }
            }
        }
        let gone = hist.lock().put_away(far);
        // (large ones, and not under the lock)
        drop(gone);
        past.write_out();
    }
}
type Listener = Arc<dyn Fn(&ProjectRef, u64) + Send + Sync>;
type KeptTold = Box<dyn Fn(Option<&str>) + Send + Sync>;
pub struct Document {
    cur: ArcSwap<Project>,
    rev: AtomicU64,
    changes: AtomicU64,
    opened: AtomicU64,
    /// The last of them.
    openings: AtomicU64,
    /// Odd while another project takes the place.
    opening: AtomicU64,
    /// Others that are open beside it, the last one that was seen at the end.
    shelf: Mutex<Vec<shelf::Parked>>,
    guard: std::sync::OnceLock<shared::Guard>,
    watching: AtomicBool,
    /// It is a copy, in memory and nowhere else (`copy`).
    copy: AtomicBool,
    hist: Arc<Mutex<Hist>>,
    /// That of `hist`.
    past: ArcSwap<Past>,
    listeners: Mutex<Vec<(u64, Listener)>>,
    saving: Mutex<()>,
    /// On the file of this document.
    lock: Mutex<Lock>,
    /// Another process has the file, as far as it is known. `holder` asks the disk of the project, which may not answer.
    other: AtomicBool,
    /// Autosaves take turns: the newest state is the one that stays.
    pub(crate) keeping: Mutex<()>,
    /// Why what is not in the file cannot be kept elsewhere either; `true` = nobody has been told.
    unkept: Mutex<Option<(String, bool)>>,
    kept_told: std::sync::OnceLock<KeptTold>,
    /// What the last save has put apart.
    apart: Mutex<Option<PathBuf>>,
    looker: std::sync::OnceLock<Arc<dyn Looker>>,
    /// One look at the disk at a time.
    looking: Mutex<()>,
    /// Of this opening: the items of which the last look found, and the session knows, that their files are what was imported.
    known: Mutex<(u64, KnownItems)>,
    last_look: Mutex<Turns>,
    /// The thread that looks for agents, for as long as there is one.
    asks: Mutex<Option<std::sync::mpsc::Sender<Ask>>>,
    /// What was kept last of steps that were undone and were another's, until the window has said it.
    undone: Mutex<Option<Undone>>,
}
/// (by their addresses, which no other item has for as long as they are held)
type KnownItems = HashMap<usize, Arc<MediaItem>>;
/// A look that somebody waits for: how, how long at most, and who is told.
type Ask = (Looked, Duration, std::sync::mpsc::Sender<()>, Vec<Id>);
/// A look at all media that goes on beside an edit (`Document::refresh_beside`).
pub struct Beside {
    doc: Arc<Document>,
    over: std::sync::mpsc::Receiver<()>,
    how: Looked,
    most: Duration,
}
impl Beside {
    /// Waits until everything was looked at, no longer than such a look may hold up an agent.
    pub fn over(self) {
        self.doc.wait_for(self.over, self.how, self.most)
    }
}
/// The thread that looks waits this long for the next one who asks: a thread is not made for every call of an agent.
const ASKS: Duration = Duration::from_secs(2);
/// The looks at the disk: the one that is under way, when the last one was over, and how long the last three took.
#[derive(Copy, Clone, Default)]
struct Turns {
    began: Option<Instant>,
    over: Option<Instant>,
    took: [Duration; 3],
}
/// How closely files are looked at.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Looked {
    /// What the folder says of them: number, size, times. The content is read of those that were touched since the last look.
    Glance,
    /// Also the ends of all others, once.
    Closely,
}
/// What a look at the file of an item found.
#[derive(Clone, Debug, PartialEq)]
pub enum Lies {
    /// It cannot be told.
    Unknown,
    /// The file that was imported.
    Imported,
    /// Another one; `Change::Written` is decided by who knows what it was before.
    Replaced(Change, MediaInfo, String),
}
pub trait Looker: Send + Sync {
    fn look(&self, m: &MediaItem, how: Looked) -> Lies;
}
struct Found {
    key: (String, u64),
    there: Option<bool>,
    /// Its small copy, if it is to have one.
    proxy: Option<bool>,
    what: Lies,
    item: Arc<MediaItem>,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct HistoryItem {
    pub label: String,
    pub current: bool,
    /// Who made the change: "person", "agent:<client>", "cli"; empty when unknown.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub actor: String,
    /// Seconds since 1970.
    pub at: u64,
    #[serde(skip)]
    pub serial: u64,
    /// Changes when the step's state is replaced (a drag that goes on, a key that repeats); the serial stays.
    #[serde(skip)]
    pub version: u64,
}
/// A step of an earlier session: the state it led to.
#[derive(Clone, Debug)]
pub struct Step {
    pub p: Project,
    pub label: String,
    pub actor: String,
    pub at: u64,
}
/// Roughly how many bytes of `a` are not shared with `b`. Snapshots share everything an edit did not touch.
fn unshared(a: &Project, b: &Project) -> usize {
    let grade = |g: &Grade| {
        size_of::<Grade>()
            + g.nodes
                .iter()
                .map(|n| size_of::<Node>() + 256 + 8 * n.windows.iter().map(|w| 32 + w.points.len()).sum::<usize>())
                .sum::<usize>()
    };
    // an edited clip shares its grades with what it was
    let clip = |c: &Clip, was: Option<&ClipRef>| {
        let known = |g: &Arc<Grade>| was.is_some_and(|w| w.grade.iter().chain(&w.versions).any(|o| Arc::ptr_eq(o, g)));
        let grades = c.grade.iter().chain(&c.versions).filter(|g| !known(g)).map(|g| grade(g)).sum::<usize>();
        size_of::<Clip>() + 256 + c.name.len() + 64 * (c.fx.len() + c.afx.len()) + 16 * c.remap.len() + grades
    };
    // lists every snapshot holds a copy of
    let mut n = size_of::<Project>() + if a.media.same(&b.media) { 0 } else { 40 * a.media.len() } + 160 * (a.bins.len() + a.stills.len() + a.groups.len() + a.queue.len() + a.comps.len());
    for (id, g) in &a.comps {
        if !b.comps.get(id).is_some_and(|o| Arc::ptr_eq(o, g)) {
            n += g.all_nodes().len() * 512
        }
    }
    for (g, o) in a.stills.iter().map(|s| (&s.grade, b.stills.iter().any(|o| Arc::ptr_eq(&o.grade, &s.grade)))) {
        if !o {
            n += grade(g)
        }
    }
    // (a timeline that is not read holds nothing but its place in the text of its file)
    for s in a.sequences.others(&b.sequences).filter_map(|id| a.sequences.read_get(id)) {
        let old = b.sequences.read_get(&s.id);
        n += size_of::<Sequence>();
        for t in s.tracks() {
            let was = old.and_then(|o| o.track(t.id));
            if was.is_some_and(|o| Arc::ptr_eq(o, t)) {
                continue;
            }
            n += size_of::<Track>() + size_of::<ClipRef>() * t.clips.len();
            // both lists are in time order: a merge finds the shared clips without a table
            let mut o = was.map_or([].as_slice(), |o| &o.clips);
            for c in &t.clips {
                match o.iter().take(4).position(|x| Arc::ptr_eq(x, c)) {
                    Some(i) => o = &o[i + 1..],
                    None => {
                        n += clip(c, o.first().filter(|w| w.id == c.id));
                        if !o.is_empty() {
                            o = &o[1..]
                        }
                    }
                }
            }
        }
    }
    for (id, m) in a.media.iter().filter(|_| !a.media.same(&b.media)) {
        if !b.media.get(id).is_some_and(|o| Arc::ptr_eq(o, m)) {
            n += size_of::<MediaItem>() + 512;
            let old = |t: &Arc<crate::Transcript>| b.media.get(id).is_some_and(|o| o.transcripts.iter().any(|x| Arc::ptr_eq(x, t)));
            n += m.transcripts.iter().filter(|t| !old(t)).map(|t| t.words.len() * (size_of::<crate::Word>() + 16)).sum::<usize>();
            let old = |s: &Arc<crate::seen::Seen>| b.media.get(id).is_some_and(|o| o.seen.iter().any(|x| Arc::ptr_eq(x, s)));
            n += m.seen.iter().filter(|s| !old(s)).map(|s| s.sights.len() * (size_of::<crate::seen::Sight>() + 64)).sum::<usize>()
        }
    }
    n
}

const NEW: &str = "New project";
/// A project that is ready to take a document's place: it was read or written, and nothing can go wrong any more.
pub struct Ready {
    p: Project,
    saved: bool,
    older: bool,
    /// An agent's work that no person has touched.
    theirs: bool,
    disk: Option<Disk>,
    /// Unsaved work of another session.
    taken: Option<TakenUp>,
    /// What its file holds is not what this was made from.
    apart: bool,
    /// The folder of states that it was read from.
    from: Option<PathBuf>,
    /// What is kept, and was read.
    looked: Option<TakenUp>,
    /// The film that this is work, or a state, of.
    of: Option<PathBuf>,
    begun: Option<Begun>,
    label: &'static str,
    reading: bool,
}
impl Ready {
    /// As it is; with a path, the file that is there now is taken for its file.
    pub fn new(p: Project) -> Ready {
        let label = if p.path.is_empty() { NEW } else { "Open" };
        Ready { disk: Disk::of(Path::new(&p.path)), p, saved: true, older: false, theirs: false, taken: None, apart: false, from: None, looked: None, of: None, begun: None, label, reading: false }
    }
    /// The project in a file. What Pounce keeps (a backup, a version, what is not saved or was thrown away) is opened as a copy without a file.
    pub fn read(path: &Path) -> Result<Ready> {
        // a link is the file it points to
        let path = &guard::real(path).with_context(|| format!("cannot open {}", path.display()))?;
        if saves::kept(path).is_some() {
            return Ready::unsaved(path);
        }
        // what is known of its file is of the text that is read, once: a change since is found later
        let text = serialize::text_of(path)?;
        let disk = Disk::of_bytes(path, text.as_bytes());
        let p = serialize::load_text(path, path, text)?;
        saves::remember(path, &p.uuid);
        if let Some(d) = &disk {
            saves::seen(path, &p.uuid, d.seen(), None)
        }
        Ok(Ready { p, saved: true, older: false, theirs: false, disk, taken: None, apart: false, from: None, looked: None, of: None, begun: None, label: "Open", reading: false })
    }
    /// What will be open.
    pub fn project(&self) -> &Project {
        &self.p
    }
    /// To be looked at: nothing that it holds is changed, its file is not written and stays for others to open.
    pub fn reading(self) -> Ready {
        Ready { reading: true, ..self }
    }
    /// An older state of the file at `path` (a backup, a kept version) in its place: not written there before it is changed or saved.
    pub fn older(path: &Path, version: &Path) -> Result<Ready> {
        let path = &guard::real(path).with_context(|| format!("cannot open {}", path.display()))?;
        let disk = Disk::of(path);
        let from = version.parent().filter(|_| saves::inside(version)).map(Path::to_path_buf);
        Ok(Ready { p: serialize::load_as(version, path)?, saved: false, older: true, theirs: false, disk, taken: None, apart: true, from, looked: None, of: None, begun: None, label: "Open", reading: false })
    }
    /// The work in an autosave, or another thing that is kept: without a file of its own.
    pub fn unsaved(path: &Path) -> Result<Ready> {
        let mut p = serialize::load_project(path)?;
        p.path.clear();
        let w = crate::unsaved::read(path);
        let theirs = crate::identity::journal(path).is_some_and(|j| j["by"] == "agent");
        // (of several that it can be none: it is said, and somebody chooses)
        let (kept, film) = saves::found(path).map(|f| (f.kept, f.film.or(f.was))).unzip();
        let begun = film.as_ref().and_then(|f| f.as_ref()).filter(|_| kept == Some(saves::Kept::Backup)).and_then(|f| Begun::of(f, How::Copy));
        let from = path.parent().filter(|_| kept == Some(saves::Kept::Backup)).map(Path::to_path_buf);
        // (what was thrown away stays where it is, kept for a while as it is; and what somebody has put elsewhere is theirs)
        let taken = w.as_ref().filter(|_| kept == Some(saves::Kept::Work)).map(|_| TakenUp::new(path));
        Ok(Ready { p, saved: false, older: false, theirs, disk: None, taken, apart: false, from, looked: Some(TakenUp::new(path)), of: film.flatten().or_else(|| w.and_then(|w| w.of)), begun, label: "Open", reading: false })
    }
    /// The work in an autosave or a journal, in its file: not written there before it is saved.
    pub fn again(work: &Path, file: &Path) -> Result<Ready> {
        let Ready { mut p, theirs, taken, .. } = Ready::unsaved(work)?;
        p.path = file.to_string_lossy().into_owned();
        let base = taken.as_ref().and_then(|t| t.base);
        let ahead = Ready::ahead(p);
        let apart = ahead.disk.as_ref().is_some_and(|d| base != Some(d.seen().hash));
        Ok(Ready { theirs, taken, apart, ..ahead })
    }
    /// Work that belongs into a file and is not in it yet.
    pub fn ahead(p: Project) -> Ready {
        Ready { saved: false, ..Ready::new(p) }
    }
}
/// A new project whose file is written but for its name. Dropped, nothing is left of it.
pub struct Draft {
    p: Project,
    file: serialize::Prepared,
}
impl Draft {
    /// The file takes its name.
    pub fn commit(self) -> Result<Ready> {
        let path = self.file.path().to_path_buf();
        self.file.commit(true)?;
        Ok(Ready { disk: Disk::of(&path), p: self.p, saved: true, older: false, theirs: false, taken: None, apart: false, from: None, looked: None, of: None, begun: None, label: NEW, reading: false })
    }
}
/// The unsaved state of a document, written but for its name. Dropped, nothing is left of it.
pub struct Kept {
    out: Output,
    /// The first of its opening: older ones that are in their file make room for it, but for `not`.
    first: bool,
    not: Option<PathBuf>,
    opening: String,
    rev: u64,
}
/// What an opening has not saved, with everything that is said of it.
pub struct Unkept {
    pub p: ProjectRef,
    pub rev: u64,
    /// The name of the opening, for what is kept of it.
    pub opening: String,
    own: Option<PathBuf>,
    /// The file that work without one belongs to, and what its film held when it was begun.
    pub of: Option<PathBuf>,
    base: Option<u64>,
    begun: Option<Begun>,
    /// Edits since the last save, and who made them.
    pub edits: u64,
    pub who: std::collections::BTreeSet<String>,
    by: Option<&'static str>,
}
impl Unkept {
    /// What stands at the beginning of the file, where a list reads it. The states of one opening are in the order of `rev`.
    pub fn header(&self) -> serde_json::Value {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        // (`minor`: what is in it is of this version, `older::MARK`)
        let mut about = serde_json::json!({"path": self.p.path, "at": at, "pid": std::process::id(), "boot": sys::boot_id(), "session": self.opening, "rev": self.rev, "edits": self.edits, "who": self.who, "held": crate::unsaved::hold(&self.opening), crate::older::MARK: crate::model::FORMAT_MINOR});
        if let Some(of) = self.of.as_ref().filter(|_| self.p.path.is_empty()) {
            about["of"] = serde_json::json!(of)
        }
        if let Some(by) = self.by {
            about["by"] = serde_json::json!(by)
        }
        if let Some(b) = self.base {
            about["base"] = serde_json::json!(format!("{b:016x}"))
        }
        if let Some(b) = &self.begun {
            if let (Some(dev), Some(ino)) = (b.dev, b.number) {
                about["file"] = serde_json::json!([dev, ino])
            }
            about["from"] = b.header()
        }
        about
    }
}
/// Unsaved changes of a project that is not open any more, which nobody has kept yet.
pub struct Behind(Unkept);
impl Kept {
    /// Takes its name, or another one when it cannot have that.
    pub fn commit(self) -> Result<PathBuf> {
        // (not before it is wanted: what is dropped takes nobody's place)
        if self.first {
            crate::unsaved::thin(self.not.as_deref())
        }
        self.out.commit()
    }
}
impl Drop for Document {
    fn drop(&mut self) {
        // (somebody may still be putting states away)
        self.end_undo()
    }
}
impl Default for Document {
    fn default() -> Self {
        Self::new(Project::for_new())
    }
}
impl Document {
    pub fn new(p: Project) -> Self {
        let (h, p) = Hist::begin(p, true, false, NEW, Default::default());
        Document {
            past: ArcSwap::new(h.past.clone()),
            cur: ArcSwap::new(p),
            rev: AtomicU64::new(1),
            changes: AtomicU64::new(1),
            opened: AtomicU64::new(1),
            openings: AtomicU64::new(1),
            opening: AtomicU64::new(0),
            shelf: Mutex::default(),
            guard: Default::default(),
            watching: Default::default(),
            copy: Default::default(),
            hist: Arc::new(Mutex::new(h)),
            listeners: Mutex::new(vec![]),
            saving: Mutex::new(()),
            lock: Mutex::default(),
            other: AtomicBool::new(false),
            keeping: Mutex::new(()),
            unkept: Mutex::new(None),
            kept_told: Default::default(),
            apart: Mutex::new(None),
            looker: Default::default(),
            looking: Default::default(),
            known: Default::default(),
            last_look: Default::default(),
            asks: Default::default(),
            undone: Mutex::new(None),
        }
    }
    pub fn snapshot(&self) -> ProjectRef {
        self.cur.load_full()
    }
    /// Increments with every state of the project (edits, undo, redo, another project), not when it is saved or media comes and goes.
    pub fn revision(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }
    /// Increments whenever `snapshot`, `path` or `dirty` may answer differently: every revision, saves, offline marks.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }
    /// The state and its revision.
    pub fn now(&self) -> (ProjectRef, u64) {
        let h = self.hist.lock();
        (h.cur().clone(), self.revision())
    }
    /// Which opening it is: another number when another project takes this one's place (a Save As is still the same), and the one that it had when one comes back
    /// that was open beside it.
    pub fn opened(&self) -> u64 {
        self.opened.load(Ordering::Acquire)
    }
    /// Called with the history locked: nobody sees a new state under the old revision.
    fn bump(&self) -> u64 {
        self.changes.fetch_add(1, Ordering::AcqRel);
        self.rev.fetch_add(1, Ordering::AcqRel) + 1
    }
    /// The same when only the session changed.
    fn session_changed(&self) -> u64 {
        self.changes.fetch_add(1, Ordering::AcqRel);
        self.revision()
    }
    /// `coalesce` non-empty merges with the previous entry when it has the same key and is younger than 1 s (a key that repeats).
    pub fn edit<R>(&self, label: &str, coalesce: &str, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
        self.edit_if(None, label, coalesce, f).map(|x| x.0)
    }
    /// `edit`, refused when the revision is not `expect` any more. Compared under the lock of the edit: of several editors that saw the
    /// same revision one succeeds. Also returns the revision after the edit.
    pub fn edit_if<R>(
        &self,
        expect: Option<u64>,
        label: &str,
        coalesce: &str,
        f: impl FnOnce(&mut Project) -> Result<R>,
    ) -> Result<(R, u64)> {
        self.edit_in(None, expect, label, coalesce, f)
    }
    /// `opened` and how that project looks, of one moment.
    pub fn here(&self) -> (u64, ProjectRef) {
        loop {
            let began = self.opening.load(Ordering::Acquire);
            let (n, p) = (self.opened(), self.snapshot());
            if began % 2 == 0 && self.opening.load(Ordering::Acquire) == began {
                return (n, p);
            }
            // another project is taking its place
            std::thread::yield_now();
        }
    }
    /// The project that was open at `opened` is open now, and this is how it looks; else `Elsewhere`. None = whichever is open.
    pub fn snapshot_in(&self, opened: Option<u64>) -> Result<ProjectRef> {
        let (now, p) = self.here();
        match opened.filter(|o| *o != now) {
            Some(_) => Err(Elsewhere { now: Elsewhere::which(&p) }.into()),
            None => Ok(p),
        }
    }
    /// A draft of a state, to be edited elsewhere and then put in its place (`*p = draft`): its numbers are given as those of an edit.
    pub fn draft_of(&self, base: &Project) -> Project {
        let mut p = base.clone();
        let mut h = self.hist.lock();
        // (a gesture goes on giving the numbers that it gave)
        match h.drag.as_ref().filter(|d| std::ptr::eq(&*d.base, base)).and_then(|d| d.numbers.clone()) {
            Some(lane) => _ = h.put(base, &mut p, lane),
            None => _ = h.start(base, &mut p),
        }
        p
    }
    /// Something is being pulled by another thread, the window's. An edit from elsewhere (a photo from the camera, what was made in the background) would end that, and nothing would follow the
    /// hand any more: it waits until it is let go, as an agent's does (`PULL` at most).
    fn after_the_pull(&self) {
        const PULL: std::time::Duration = std::time::Duration::from_secs(60);
        let (me, began) = (std::thread::current().id(), std::time::Instant::now());
        while self.hist.lock().drag.as_ref().is_some_and(|d| d.by != me) && began.elapsed() < PULL {
            std::thread::sleep(std::time::Duration::from_millis(10))
        }
    }
    /// `edit_if` of the project that was open at `opened` (`Document::opened`): refused (`Elsewhere`) when another one has taken its place,
    /// also the same file opened again or a copy of it with the same ids.
    pub fn edit_in<R>(
        &self,
        opened: Option<u64>,
        expect: Option<u64>,
        label: &str,
        coalesce: &str,
        f: impl FnOnce(&mut Project) -> Result<R>,
    ) -> Result<(R, u64)> {
        self.after_the_pull();
        // (what was undone and is replaced now may be a lot: it is dropped when the step was told)
        let mut gone = vec![];
        let began = std::time::Instant::now();
        let (r, p, rev) = {
            let mut h = self.hist.lock();
            if opened.is_some_and(|o| o != self.opened()) {
                return Err(Elsewhere { now: Elsewhere::which(h.cur()) }.into());
            }
            let cur = self.revision();
            if let Some(e) = expect {
                ensure!(
                    e == cur,
                    "project changed: expected revision {e} but it is {cur}. Re-read the state (timeline_get / project_get) and retry."
                )
            }
            let base = h.cur().clone();
            let mut draft = (*base).clone();
            let start = h.start(&base, &mut draft);
            let r = f(&mut draft)?;
            if h.file.reading {
                // (another timeline is looked at: no step, and nothing to save)
                let mut looked = Project { active_sequence: draft.active_sequence, ui: draft.ui.clone(), ..(*base).clone() };
                draft.lane = Default::default();
                draft.next_id = base.next_id;
                if differs(&draft, &looked) || !looked.sequences.contains_key(&looked.active_sequence) {
                    h.may_change()?
                }
                if looked.active_sequence == base.active_sequence {
                    return Ok((r, cur));
                }
                h.file.stamp_edit(&base, &mut looked);
                let p = Arc::new(looked);
                let pos = h.pos;
                h.v[pos].p = Some(p.clone());
                h.saved = Some(p.clone());
                self.cur.store(p.clone());
                let rev = self.bump();
                drop(h);
                self.notify(&p, rev);
                return Ok((r, rev));
            }
            something_open(&mut draft);
            crate::edit::spread_photos(&base, &mut draft);
            crate::edit::spread_nodes(&base, &mut draft, false)?;
            crate::linked::spread(&base, &mut draft);
            crate::edit::spread(&base, &mut draft);
            crate::own_spaces::settle(&mut draft);
            crate::by_ai::note(&base, &mut draft);
            crate::went::note_rest(&base, &mut draft);
            h.file.stamp_edit(&base, &mut draft);
            h.finish(&base, &mut draft, &start, false);
            if !differs(&draft, &base) {
                return Ok((r, cur));
            }
            let errs = crate::validate::validate_edit(&base, &draft);
            ensure!(errs.is_empty(), "'{label}' would break the project: {}", errs.join("; "));
            in_range(&base, &draft)?;
            crate::fence::check(&base, &draft)?;
            crate::decisions::check(&base, &draft)?;
            self.guarded(&h, &base, &draft)?;
            // (what was undone and was another's is kept before it goes)
            self.keep_undone_in(&mut h)?;
            let p = Arc::new(draft);
            // (one whose request was cancelled meanwhile is not made)
            let rev = life::commit(|| {
                h.gave(&base, &p, &start);
                h.file.learn(&base, &p);
                // an edit from elsewhere (an agent, a shortcut) ends an open gesture and keeps what it did
                h.drag = None;
                let pos = h.pos;
                gone = h.part(pos + 1);
                let merge = !coalesce.is_empty() && pos > 0 && {
                    let e = &h.v[pos];
                    // a pass (live switching) goes on until something else is done; nobody's step goes on as somebody else's
                // (nobody's step goes on as somebody else's)
                    e.key == coalesce && e.actor == actor() && (coalesce.starts_with("pass:") || e.when.elapsed().as_secs_f32() < 1.0)
                };
                if merge {
                    h.replace(Entry::new(p.clone(), label, coalesce))
                } else {
                    h.push(Entry::new(p.clone(), label, coalesce))
                }
                self.cur.store(p.clone());
                self.bump()
            })?;
            life::did(|| format!("the step '{label}' of the project"));
            (r, p, rev)
        };
        // (what an edit takes until it is the state: perf_stats scope=project)
        static COMMIT: std::sync::OnceLock<Arc<pn_base::perf::Stat>> = std::sync::OnceLock::new();
        COMMIT.get_or_init(|| pn_base::perf::stat("edit.commit")).add(began.elapsed().as_secs_f32() * 1e3);
        self.notify(&p, rev);
        Ok((r, rev))
    }
    /// Another timeline is looked at: that is no step, what was undone can still be redone, and there is no more to save than before.
    pub fn look(&self, seq: Id) -> Result<()> {
        let (p, rev) = {
            let mut h = self.hist.lock();
            ensure!(h.drag.is_none(), "something is being dragged");
            let base = h.cur().clone();
            // (0: none, as on the pages of film where there is none yet)
            ensure!(seq == 0 || base.sequences.contains_key(&seq), "timeline:{seq} is not in this project");
            if base.active_sequence == seq {
                return Ok(());
            }
            let clean = !h.changed();
            let mut looked = Project { active_sequence: seq, ..(*base).clone() };
            h.file.stamp_edit(&base, &mut looked);
            let p = Arc::new(looked);
            let pos = h.pos;
            h.v[pos].p = Some(p.clone());
            if clean {
                h.saved = Some(p.clone())
            }
            self.cur.store(p.clone());
            (p, self.bump())
        };
        self.notify(&p, rev);
        Ok(())
    }
    /// Puts what was found out about a step into the step itself, when it is still the last thing that happened: `rev` is its revision, nothing was undone and
    /// no gesture is open. One undo entry as before, with its name and whose it is; another revision. `false`: something else happened, nothing is done.
    pub fn amend(&self, rev: u64, f: impl FnOnce(&mut Project) -> Result<()>) -> Result<bool> {
        let (p, rev) = {
            let mut h = self.hist.lock();
            if self.revision() != rev || h.drag.is_some() || h.pos + 1 != h.v.len() || h.pos == 0 {
                return Ok(false);
            }
            h.may_change()?;
            let base = h.cur().clone();
            let mut draft = (*base).clone();
            let start = h.start(&base, &mut draft);
            f(&mut draft)?;
            crate::by_ai::note(&base, &mut draft);
            crate::went::note_rest(&base, &mut draft);
            h.file.stamp_edit(&base, &mut draft);
            h.finish(&base, &mut draft, &start, false);
            if !differs(&draft, &base) {
                return Ok(true);
            }
            let errs = crate::validate::validate_edit(&base, &draft);
            ensure!(errs.is_empty(), "{}", errs.join("; "));
            in_range(&base, &draft)?;
            crate::fence::check(&base, &draft)?;
            crate::decisions::check(&base, &draft)?;
            self.guarded(&h, &base, &draft)?;
            h.file.learn(&base, &draft);
            let p = Arc::new(draft);
            h.gave(&base, &p, &start);
            let top = &h.v[h.pos];
            let e = Entry { key: String::new(), when: top.when, at: top.at, actor: top.actor.clone(), ..Entry::new(p.clone(), &top.label.clone(), "") };
            h.replace(e);
            self.cur.store(p.clone());
            (p, self.bump())
        };
        self.notify(&p, rev);
        Ok(true)
    }
    /// The newest step becomes part of the one before it, whose serial is `into` (what was done at once with what came): one undo entry, with the name, the
    /// time and whose it is of that one. `false`: the steps are not so (another one came between, something was undone, a gesture is open), nothing is done.
    pub fn fold_into(&self, into: u64) -> bool {
        let mut h = self.hist.lock();
        let n = h.v.len();
        if h.drag.is_some() || n < 3 || h.pos + 1 != n || h.v[n - 2].serial != into || h.v[n - 1].p.is_none() || h.v[n - 1].barrier() || h.v[n - 2].barrier() {
            return false;
        }
        let top = h.part(n - 1).remove(0);
        h.pos = n - 2;
        let below = &h.v[n - 2];
        let e = Entry { label: below.label.clone(), key: String::new(), when: below.when, at: below.at, actor: below.actor.clone(), ..top };
        h.replace(e);
        drop(h);
        self.session_changed();
        true
    }
    /// What others have locked stays as it is.
    fn guarded(&self, h: &Hist, before: &Project, after: &Project) -> Result<()> {
        match (&h.file.shared, self.guard.get()) {
            (Some(s), Some(g)) => g(s, before, after),
            _ => Ok(()),
        }
    }
    /// Start a direct-manipulation gesture. Until commit/cancel, use `gesture`.
    pub fn gesture_begin(&self, label: &str) {
        let mut h = self.hist.lock();
        let base = h.cur().clone();
        h.drag = Some(Drag { base, label: label.into(), pushed: false, redo: vec![], numbers: None, by: std::thread::current().id() });
    }
    /// The state before the open gesture.
    pub fn gesture_base(&self) -> Option<ProjectRef> {
        self.hist.lock().drag.as_ref().map(|d| d.base.clone())
    }
    /// Recompute the project from the state before the gesture. A failing closure leaves the last good state in place.
    pub fn gesture<R>(&self, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
        let (r, p, rev) = {
            let mut h = self.hist.lock();
            h.may_change()?;
            let d = h.drag.as_ref().context("no gesture is open")?;
            let (base, label, pushed) = (d.base.clone(), d.label.clone(), d.pushed);
            // (one gesture gives the same numbers as long as it goes on)
            let numbers = d.numbers.clone();
            let again = numbers.is_some();
            let mut draft = (*base).clone();
            let start = match numbers {
                Some(lane) => h.put(&base, &mut draft, lane),
                None => h.start(&base, &mut draft),
            };
            let r = f(&mut draft)?;
            something_open(&mut draft);
            crate::edit::spread_photos(&base, &mut draft);
            crate::edit::spread_nodes(&base, &mut draft, false)?;
            crate::linked::spread(&base, &mut draft);
            crate::edit::spread(&base, &mut draft);
            crate::own_spaces::settle(&mut draft);
            crate::by_ai::note(&base, &mut draft);
            crate::went::note_rest(&base, &mut draft);
            h.file.stamp_edit(&base, &mut draft);
            h.finish(&base, &mut draft, &start, again);
            let errs = crate::validate::validate_edit(&base, &draft);
            ensure!(errs.is_empty(), "{}", errs.join("; "));
            in_range(&base, &draft)?;
            crate::fence::check(&base, &draft)?;
            crate::decisions::check(&base, &draft)?;
            self.guarded(&h, &base, &draft)?;
            h.file.learn(&base, &draft);
            let p = Arc::new(draft);
            h.gave(&base, &p, &start);
            let e = Entry::new(p.clone(), &label, "");
            if pushed {
                h.replace(e)
            } else {
                self.keep_undone_in(&mut h)?;
                let pos = h.pos;
                let redo = h.part(pos + 1);
                h.push(e);
                if let Some(d) = h.drag.as_mut() {
                    (d.pushed, d.redo) = (true, redo)
                }
            }
            if let Some(d) = h.drag.as_mut() {
                d.numbers.get_or_insert(start.lane.next..start.lane.end);
            }
            self.cur.store(p.clone());
            (r, p, self.bump())
        };
        self.notify(&p, rev);
        Ok(r)
    }
    /// Keep the result as one undo entry (dropped when nothing changed).
    pub fn gesture_commit(&self) {
        let mut h = self.hist.lock();
        let Some(d) = h.drag.take() else { return };
        if d.pushed && !differs(h.cur(), &d.base) {
            self.cur.store(d.base.clone());
            h.revert(d);
        }
    }
    /// The last step, called `was`, is called `label`: what it came to is known when it is done. False: that is another step.
    pub fn rename_step(&self, was: &str, label: &str) -> bool {
        let mut h = self.hist.lock();
        let pos = h.pos;
        let is = h.drag.is_none() && h.v[pos].label == was;
        if is {
            h.v[pos].label = label.into()
        }
        is
    }
    /// Restore the state before the gesture; no history entry remains.
    pub fn gesture_cancel(&self) {
        let (p, rev) = {
            let mut h = self.hist.lock();
            let Some(d) = h.drag.take() else { return };
            if !d.pushed {
                return;
            }
            let base = d.base.clone();
            h.revert(d);
            self.cur.store(base.clone());
            (base, self.bump())
        };
        self.notify(&p, rev);
    }
    /// Closes coalescing (mouse up).
    pub fn end_gesture(&self) {
        let mut h = self.hist.lock();
        let pos = h.pos;
        h.v[pos].key.clear()
    }
    /// Compared under the lock of the move, like `edit_if`: a step that somebody makes meanwhile is not passed over. `exact`: there or nowhere; else a
    /// state that cannot be read back is passed over for the one behind it. What has to be read back is read while others go on, and it is looked again
    /// where to go. One move is one revision, however many states could not be read.
    fn go(&self, expect: Option<u64>, exact: bool, f: impl Fn(&Hist) -> Option<usize>) -> Result<bool> {
        let mut read: Option<(u64, Result<ProjectRef>)> = None;
        let mut lost = false;
        loop {
            let mut h = self.hist.lock();
            let cur = self.revision();
            if let Some(e) = expect.filter(|e| *e != cur) {
                bail!("project changed: expected revision {e} but it is {cur}. Re-read the state (timeline_get / project_get) and retry.")
            }
            let Some(n) = f(&h).filter(|n| *n < h.v.len()) else {
                // none of those that were asked for can be read
                if lost {
                    let (p, rev) = (h.cur().clone(), self.bump());
                    drop(h);
                    self.notify(&p, rev);
                }
                return Ok(false);
            };
            if h.v[n].p.is_none() {
                match read.take().filter(|r| r.0 == h.v[n].version) {
                    Some((_, Ok(p))) => h.bring(n, p),
                    Some((_, Err(e))) => {
                        // another place in the list than the one that was asked about
                        let label = h.v[n].label.clone();
                        h.strike(n, &e);
                        if exact {
                            let (p, rev) = (h.cur().clone(), self.bump());
                            drop(h);
                            self.notify(&p, rev);
                            return Err(e.context(format!("the state after '{label}' cannot be read back and is no longer in the history; nothing was changed")));
                        }
                        lost = true;
                        continue;
                    }
                    None => {
                        let (past, away, version) = (h.past.clone(), h.v[n].away.clone(), h.v[n].version);
                        drop(h);
                        read = Some((version, away.context("it is nowhere").and_then(|a| past.unpack(&a))));
                        continue;
                    }
                }
            }
            let from = h.pos;
            if let Some(b) = (n + 1..=from).rev().find(|i| h.v[*i].barrier()) {
                bail!("what others have saved came in with step {b}: undo does not go behind it. history(op=revert, index) takes back single steps of before")
            }
            // (jobs that came into the queue by no step stay in it)
            h.jobs_come(n);
            // (the person's decisions are theirs, wherever in the history somebody else goes)
            crate::decisions::check(h.cur(), h.v[n].p.as_deref().context("the state")?)?;
            if self.guard.get().is_some() && h.file.shared.is_some() {
                let (a, b) = (h.cur().clone(), h.v[n].p.clone().context("the state")?);
                self.guarded(&h, &a, &b)?
            }
            // (the steps that are gone past are whose)
            let (a, b) = if n < from { (n + 1, from) } else { (from + 1, n) };
            let others = actor().starts_with("agent:") && h.v[a..=b].iter().any(|e| e.actor != actor()) || crate::by_ai::behind_some();
            let was = h.cur().clone();
            // (the person's own undo of a word about a voice is their word: each step of those, as it goes back or comes again)
            let mut words: Vec<usize> = if crate::decisions::by_hand() { (a..=b).filter(|i| crate::decisions::ACTS.contains(&h.v[*i].label.as_str())).collect() } else { vec![] };
            if n < from {
                words.reverse()
            }
            let state = |i: usize| (h.v[i].p.clone(), h.v[i].away.clone());
            let words: Vec<_> = words.into_iter().map(|i| if n < from { (state(i), state(i - 1)) } else { (state(i - 1), state(i)) }).collect();
            let past = h.past.clone();
            let (p, rev) = life::commit(|| {
                h.touched(&actor());
                h.pos = n;
                h.v[n].key.clear();
                // undo during a drag ends the drag
                h.drag = None;
                let mut p = h.restamp();
                if others {
                    p = h.noted(&was)
                }
                h.mark();
                self.cur.store(p.clone());
                (p, self.bump())
            })?;
            life::did(|| format!("{} of {} steps of the project", if n < from { "undo" } else { "redo" }, n.abs_diff(from)));
            drop(h);
            let read = |(p, away): (Option<ProjectRef>, Option<_>)| p.or_else(|| away.and_then(|k| past.unpack(&k).ok()));
            words.into_iter().filter_map(|(x, y)| read(x).zip(read(y))).for_each(|(x, y)| crate::voice_words::moved(&x, &y));
            self.notify(&p, rev);
            return Ok(true);
        }
    }
    pub fn undo(&self) -> bool {
        self.go(None, false, |h| h.pos.checked_sub(1)).unwrap_or(false)
    }
    pub fn redo(&self) -> bool {
        self.go(None, false, |h| Some(h.pos + 1)).unwrap_or(false)
    }
    pub fn jump_to(&self, pos: usize) -> bool {
        self.jump_if(None, pos).unwrap_or(false)
    }
    /// `jump_to`, refused when the revision is not `expect` any more.
    pub fn jump_if(&self, expect: Option<u64>, pos: usize) -> Result<bool> {
        self.go(expect, true, |h| (pos != h.pos).then_some(pos))
    }
    /// So many steps back (negative) or forward at once, as far as there are steps; how many it were. Refused when the revision is not
    /// `expect` any more.
    pub fn step_if(&self, expect: Option<u64>, n: i64) -> Result<usize> {
        let done = std::cell::Cell::new(0);
        let went = self.go(expect, false, |h| {
            let stop = h.v[..=h.pos].iter().rposition(Entry::barrier).unwrap_or(0) as i64;
            let to = (h.pos as i64).saturating_add(n).clamp(stop, h.v.len() as i64 - 1) as usize;
            done.set(to.abs_diff(h.pos));
            (done.get() > 0).then_some(to)
        })?;
        Ok(if went { done.get() } else { 0 })
    }
    /// The state that its file holds, as far as it is known here.
    pub fn saved_state(&self) -> Option<ProjectRef> {
        self.hist.lock().saved.clone()
    }
    pub fn can_undo(&self) -> bool {
        let h = self.hist.lock();
        h.pos > 0 && !h.v[h.pos].barrier()
    }
    /// The step that undo would take back is what others did.
    pub fn undo_stops(&self) -> bool {
        let h = self.hist.lock();
        h.v[h.pos].barrier()
    }
    pub fn can_redo(&self) -> bool {
        let h = self.hist.lock();
        h.pos + 1 < h.v.len()
    }
    pub fn undo_label(&self) -> Option<String> {
        let h = self.hist.lock();
        (h.pos > 0 && !h.v[h.pos].barrier()).then(|| h.v[h.pos].label.clone())
    }
    pub fn redo_label(&self) -> Option<String> {
        let h = self.hist.lock();
        h.v.get(h.pos + 1).map(|e| e.label.clone())
    }
    pub fn history(&self) -> Vec<HistoryItem> {
        let h = self.hist.lock();
        h.v.iter()
            .enumerate()
            .map(|(i, e)| HistoryItem {
                label: e.label.clone(),
                current: i == h.pos,
                actor: e.actor.clone(),
                at: e.at,
                serial: e.serial,
                version: e.version,
            })
            .collect()
    }
    /// Who has given numbers in this project, as far as its history goes (also what was undone), and those states of it that are in memory, the first one among them.
    pub fn line(&self) -> (std::collections::BTreeSet<u64>, Vec<ProjectRef>) {
        let first = self.state(0);
        let h = self.hist.lock();
        let mut states: Vec<ProjectRef> = first.into_iter().collect();
        states.extend(h.v.iter().filter_map(|e| e.p.clone()));
        let mut g: std::collections::BTreeSet<u64> = states.iter().flat_map(|p| p.origins.givers().collect::<Vec<_>>()).collect();
        g.insert(h.giver);
        (g, states)
    }
    /// What was opened is work that was not saved when its session ended, and goes on from what that had done before.
    pub fn opened_ahead(&self) -> bool {
        self.hist.lock().file.ahead
    }
    /// Position in the history and the serial of the state there.
    pub fn position(&self) -> (usize, u64) {
        let h = self.hist.lock();
        (h.pos, h.v[h.pos].serial)
    }
    /// The project as it was at a history entry (previews, what a step changed).
    pub fn state(&self, pos: usize) -> Option<ProjectRef> {
        self.state_at(pos).ok()
    }
    /// The same; Err: why it cannot be given. A state that cannot be read back is no step any more.
    pub fn state_at(&self, pos: usize) -> Result<ProjectRef> {
        let (past, away, serial, version) = {
            let mut h = self.hist.lock();
            ensure!(pos < h.v.len(), "the history changed meanwhile: list it again");
            if let Some(p) = h.looked_at(pos) {
                return Ok(p);
            }
            let e = &h.v[pos];
            // (the same object as long as somebody looks at it)
            if let Some(p) = h.looked.iter().find(|l| l.0 == e.version) {
                return Ok(h.with_jobs(e.version, &h.file.stamped(&p.1)));
            }
            (h.past.clone(), e.away.clone().context("it is nowhere")?, e.serial, e.version)
        };
        match past.unpack(&away) {
            Ok(p) => {
                let mut h = self.hist.lock();
                if !Arc::ptr_eq(&h.past, &past) {
                    return Ok(p);
                }
                let p = h.with_jobs(version, &h.file.stamped(&p));
                h.keep_looked(version, &p);
                Ok(p)
            }
            Err(e) => {
                let mut h = self.hist.lock();
                let Some(n) = h.v.iter().position(|x| x.serial == serial && x.p.is_none()) else { return Err(e) };
                let e = e.context(format!("the state after '{}' cannot be read back and is no longer in the history", h.v[n].label));
                h.strike(n, &e);
                let (p, rev) = (h.cur().clone(), self.bump());
                drop(h);
                self.notify(&p, rev);
                Err(e)
            }
        }
    }
    /// The same, only looked at: one that cannot be read back is None, and stays in the history until somebody goes there.
    pub fn peek_at(&self, pos: usize) -> Option<ProjectRef> {
        let (past, away, version) = {
            let mut h = self.hist.lock();
            if pos >= h.v.len() {
                return None;
            }
            if let Some(p) = h.looked_at(pos) {
                return Some(p);
            }
            (h.past.clone(), h.v[pos].away.clone()?, h.v[pos].version)
        };
        let p = past.unpack(&away).ok()?;
        let h = self.hist.lock();
        Some(if Arc::ptr_eq(&h.past, &past) { h.with_jobs(version, &h.file.stamped(&p)) } else { p })
    }
    /// Whether a project in the history has no name of its own.
    pub fn any_unnamed(&self) -> bool {
        let h = self.hist.lock();
        h.v.iter().any(|e| unnamed(e.p.as_ref().map_or_else(|| e.away.as_ref().map_or("", |a| a.name()), |p| &p.name)))
    }
    /// What there is of the history, and where.
    pub fn undo_room(&self) -> UndoRoom {
        let h = self.hist.lock();
        let (steps, window) = (h.v.len(), h.v.iter().filter(|e| e.p.is_some()).count());
        let past = h.past.clone();
        drop(h);
        UndoRoom { steps, window, ..past.room() }
    }
    /// The same without counting: what is not there any more, and what cannot be written.
    pub fn undo_trouble(&self) -> UndoRoom {
        let past = self.hist.lock().past.clone();
        past.room()
    }
    /// The files that older steps are in.
    pub fn undo_files(&self) -> Vec<PathBuf> {
        let past = self.hist.lock().past.clone();
        past.files()
    }
    /// How much of the history is kept where, from now on.
    pub fn set_undo_limits(&self, l: UndoLimits) {
        self.hist.lock().past.set_limits(l);
        self.make_room(true)
    }
    /// What is to be known of it, said once: older steps cannot be put on the disk, a state could not be read back.
    pub fn undo_news(&self) -> Option<UndoNews> {
        let past = self.hist.lock().past.clone();
        past.news()
    }
    /// The process ends: what was put on the disk for undo goes.
    pub fn end_undo(&self) {
        let past = self.hist.lock().past.clone();
        past.end()
    }
    /// The window of states is not larger than it may be, soon or (`now`) when this returns.
    fn make_room(&self, now: bool) {
        // (not under the lock of the history: whoever has made a step does not wait for what others do)
        let past = self.past.load_full();
        let window = past.limits().window;
        let held = || past.more();
        if held() <= window && !past.frees() {
            return;
        }
        if now {
            past.wait();
            let _one = past.turn.lock();
            return make_room(&self.hist, &past, false, 16, || true);
        }
        // when nobody gets to do it (a busy machine), whoever makes the steps does some of it
        if held() > 2 * window {
            past.wait();
            let much = 2 * window + window / 2;
            if held() > much {
                make_room(&self.hist, &past, false, 2, || held() > much);
            }
            if held() <= window {
                return;
            }
        }
        if past.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        struct Done(Arc<Past>);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.busy.store(false, Ordering::Release)
            }
        }
        let (hist, done) = (self.hist.clone(), Done(past));
        sys::spawn("pounce.undo", sys::Qos::Utility, move || {
            let _one = done.0.turn.lock();
            make_room(&hist, &done.0, true, 16, || true)
        });
    }
    /// Puts the steps of earlier sessions around the state that was opened: `past` led to it, `own` names the step that made it, `next` was
    /// undone. Refused (false) when the history does not begin with `serial` any more; `next` is dropped when something was edited since.
    pub fn adopt(&self, serial: u64, past: Vec<Step>, own: Step, next: Vec<Step>) -> bool {
        let rev = {
            let mut h = self.hist.lock();
            if h.v[0].serial != serial || h.drag.is_some() {
                return false;
            }
            // (jobs that have come meanwhile are in these as well)
            let came: Vec<_> = h.came.iter().map(|c| c.1.clone()).collect();
            let entry = |mut s: Step| {
                came.iter().for_each(|c| _ = c.put(&mut s.p));
                Entry { at: s.at, actor: s.actor, ..Entry::new(Arc::new(s.p), &s.label, "") }
            };
            let n = past.len();
            if n > 0 {
                (h.v[0].label, h.v[0].actor, h.v[0].at) = (own.label, own.actor, own.at)
            }
            let mut v: Vec<Entry> = past.into_iter().map(entry).collect();
            let lone = h.v.len() == 1;
            v.append(&mut h.part(0));
            if lone {
                v.extend(next.into_iter().map(entry))
            }
            for i in 1..v.len() {
                v[i].cost = cost(&v[i], &v[i - 1])
            }
            h.rejoin(v);
            h.pos += n;
            h.begun = None;
            h.mark();
            self.bump()
        };
        self.notify(&self.snapshot(), rev);
        true
    }
    /// New / open: clears history.
    pub fn reset(&self, p: Project) {
        self.switch(Ready::new(p))
    }
    /// Another project takes the place of this one. Nothing of it can fail any more.
    pub fn switch(&self, next: Ready) {
        self.switch_from(next, u64::MAX);
    }
    /// The same. What was not saved is kept, or not wanted, up to revision `seen`: what somebody has changed after that is handed over (`keep_behind`).
    pub fn switch_from(&self, next: Ready, seen: u64) -> Option<Behind> {
        let Ready { p, saved, older, theirs, disk, taken, apart, from, looked, of, begun: film_was, label, reading } = next;
        // a save that is still writing belongs to the project before
        let _turn = self.saving.lock();
        // (what is only looked at is nobody's to write)
        let there = (disk.is_some() && !reading).then(|| PathBuf::from(&p.path)).filter(|p| !p.as_os_str().is_empty());
        let (p, rev, behind, before) = {
            let mut h = self.hist.lock();
            let behind = (self.revision() > seen && h.pending.is_none_or(|_| h.changed())).then(|| self.unkept_of(&h)).flatten();
            let (begun, p) = Hist::begin(p, saved, older, label, h.past.limits());
            let before = std::mem::replace(&mut *h, begun);
            self.past.store(h.past.clone());
            (h.file.disk, h.theirs) = (disk, theirs);
            (h.file.taken, h.file.seen, h.file.of, h.file.apart, h.file.from, h.file.begun) = (taken, looked, of, apart, from, film_was);
            h.file.reading = reading;
            h.file.ahead = h.file.taken.is_some() && !h.file.apart;
            self.takes_place(&p, self.openings.fetch_add(1, Ordering::AcqRel) + 1);
            (p, self.bump(), behind.map(Behind), before)
        };
        // (it may be large, and have files; somebody may still be putting its states away)
        before.past.end();
        drop(before);
        let shared = there.as_ref().is_some_and(|f| self.join_shared(f, ""));
        self.lock.lock().share(shared.then(|| self.opening()));
        let other = match there {
            Some(f) => self.lock.lock().take(&f).is_some(),
            None => {
                self.lock.lock().release();
                false
            }
        };
        self.other.store(other, Ordering::Release);
        crate::fence::opened(&p);
        self.notify(&p, rev);
        behind
    }
    // ---------------------------------------------------------------- other processes
    /// Who else has the file of this document open: it can be read here, not written.
    pub fn holder(&self) -> Option<Holder> {
        lock::holder(&self.path()?)
    }
    /// Takes the file over from another process, which notices at its next save. Returns who had it.
    pub fn take_over(&self) -> Result<Option<Holder>> {
        let path = self.path().context("the project has no file yet")?;
        // (what is only looked at is nobody's to write: whoever has it keeps it)
        ensure!(!self.reading(), "'{}' is open read-only; nothing was changed. project(op=save_as) makes a copy that can be changed, project(op=open) without readonly opens it to be worked on", self.snapshot().name);
        let had = lock::holder(&path);
        self.lock.lock().seize(&path).with_context(|| format!("cannot take {} over: its lock cannot be written", path.display()))?;
        self.other.store(false, Ordering::Release);
        Ok(had)
    }
    /// Says that the file is still open here; returns who took it over meanwhile. Every `lock::BEAT`.
    pub fn beat(&self) -> Option<Holder> {
        {
            let _turn = self.saving.lock();
            self.follow();
        }
        self.beat_beside();
        let h = self.lock.lock().beat(&self.path()?);
        self.taken_by(h)
    }
    /// Another process took the file away from this one: from now on it is only read here. Asked with every call, so cheap.
    pub fn lock_lost(&self) -> Option<Holder> {
        let h = self.lock.lock().lost(&self.path()?);
        self.taken_by(h)
    }
    fn taken_by(&self, h: Option<Holder>) -> Option<Holder> {
        if h.is_some() {
            self.other.store(true, Ordering::Release);
        }
        h
    }
    /// Another process may have the file (quitting).
    pub fn unlock(&self) {
        self.lock.lock().release()
    }
    /// Where its file is now.
    pub fn whereabouts(&self) -> Whereabouts {
        let (path, disk) = self.file();
        match disk.filter(|_| !path.as_os_str().is_empty()).map_or(Whereabouts::There, |d| d.whereabouts(&path)) {
            Whereabouts::Gone(None) => self.shared().and_then(|s| s.renamed(&path)).map_or(Whereabouts::Gone(None), Whereabouts::Moved),
            w => w,
        }
    }
    fn file(&self) -> (PathBuf, Option<Disk>) {
        let h = self.hist.lock();
        (h.file.path.clone().into(), h.file.disk.clone())
    }
    /// The file was renamed or moved while it was open: it is this project's file where it is now, with its lock and (renamed alone, with nothing
    /// in its old place) its backups. `saving` is held.
    fn follow(&self) {
        let Whereabouts::Moved(to) = self.whereabouts() else { return };
        let (was, _) = self.file();
        let (p, told, rev) = {
            let mut h = self.hist.lock();
            if Path::new(&h.file.path) != was {
                return;
            }
            h.file.path = to.to_string_lossy().into_owned();
            let p = h.restamp();
            let told = !Arc::ptr_eq(&p, &self.cur.load());
            self.cur.store(p.clone());
            (p, told, self.session_changed())
        };
        logi!("doc", "{} is {} now", was.display(), to.display());
        let uuid = self.uuid();
        saves::follow(&was, &saves::Film { seen: self.file().1.map(|d| d.seen()), ..saves::Film::at(&to, &uuid) });
        saves::remember(&to, &self.uuid());
        let other = self.lock.lock().take(&to).is_some();
        self.other.store(other, Ordering::Release);
        if told {
            self.notify(&p, rev);
        }
    }
    /// The name of another project that is in this one's place now (also behind a link that was put there).
    pub fn other_in_place(&self) -> Option<String> {
        let path = self.path().filter(|p| !matches!(self.whereabouts(), Whereabouts::Moved(to) if to != *p))?;
        crate::identity::identity(&path).filter(|(u, _)| *u != self.uuid()).map(|x| x.1)
    }
    /// The file is not the one that was read or written here last: what happened.
    pub fn changed_on_disk(&self) -> Option<String> {
        let (path, disk) = self.file();
        let path = match disk.as_ref().map(|_| self.whereabouts())? {
            Whereabouts::Moved(to) | Whereabouts::Aside { at: to, .. } => to,
            _ => path,
        };
        let path = path.as_path();
        let at = disk?.changed(path)?;
        let by = lock::holder(path).map(|h| format!(" by {h}")).unwrap_or_default();
        Some(format!("{} changed on disk{by} at {}", path.display(), sys::local_time(at as i64)))
    }
    /// The file this document is saved in; None = never saved.
    pub fn path(&self) -> Option<PathBuf> {
        let h = self.hist.lock();
        (!h.file.path.is_empty()).then(|| PathBuf::from(&h.file.path))
    }
    /// Names the file beside caches, versions and journals; a Save As gets a new one.
    pub fn uuid(&self) -> String {
        self.hist.lock().file.uuid.clone()
    }
    /// Looks at the disk again: media whose file came or went is marked in what is published from now on. True when something changed.
    pub fn refresh_offline(&self) -> bool {
        self.refresh_media(Looked::Glance)
    }
    /// The same, and whether what lies there is what was imported. One look at a time.
    pub fn refresh_media(&self, how: Looked) -> bool {
        let _one = self.looking.lock();
        self.look_at(how, true)
    }
    /// The same for whoever must not wait long: an agent that asks something. The look goes on when the time is over (a volume that does not
    /// answer), and what it finds is known then. Looks that took long are not made for every question.
    pub fn refresh_soon(self: &Arc<Self>, how: Looked, most: Duration) {
        if self.looks_now(how, most) {
            let over = self.ask(how, most, vec![]);
            self.wait_for(over, how, most)
        }
    }
    /// The same for an edit that names the media that it uses (`these`): those are looked at before it begins, all the others beside it, and its answer waits for
    /// that (`Beside::over`): it is told of everything that a look before it would have found.
    pub fn refresh_beside(self: &Arc<Self>, how: Looked, most: Duration, these: Vec<Id>) -> Option<Beside> {
        if !self.looks_now(how, most) {
            return None;
        }
        if !these.is_empty() {
            let over = self.ask(how, most, these);
            self.wait_for(over, how, most)
        }
        Some(Beside { over: self.ask(how, most, vec![]), doc: self.clone(), how, most })
    }
    /// A look makes sense now: there is something to look at, no volume keeps it waiting, and it is not all that is done.
    fn looks_now(&self, how: Looked, most: Duration) -> bool {
        // (of what was never read nobody can tell what became of it: no thread is asked where there is nothing else)
        let known = |m: &Arc<MediaItem>| !m.path.is_empty() && { let i = m.imported(); (i.file_size, i.mtime_ns, i.fingerprint) != (0, 0, 0) };
        if !self.snapshot().media.values().any(known) {
            return false;
        }
        let g = *self.last_look.lock();
        // it waits for a volume that does not answer
        if g.began.is_some_and(|t| t.elapsed() > most) {
            return false;
        }
        // three in a row that took long: it is the disk, or how many there are, and not the moment. What was looked at a moment ago is not looked
        // at again: at most half of the time goes into looking, and less where a disk is slow
        let took = g.took.into_iter().min().unwrap_or_default();
        let pause = if took > Duration::from_millis(100) { took * 5 } else { took };
        !(how == Looked::Glance && took > Duration::from_millis(1) && g.over.is_some_and(|t| t.elapsed() < pause))
    }
    fn wait_for(self: &Arc<Self>, mut over: std::sync::mpsc::Receiver<()>, how: Looked, most: Duration) {
        // (a thread that was just leaving has not heard it)
        for _ in 0..3 {
            if over.recv_timeout(most) != Err(std::sync::mpsc::RecvTimeoutError::Disconnected) {
                return;
            }
            over = self.ask(how, most, vec![])
        }
    }
    /// `these`: only those.
    fn ask(self: &Arc<Self>, how: Looked, most: Duration, these: Vec<Id>) -> std::sync::mpsc::Receiver<()> {
        let (done, over) = std::sync::mpsc::channel();
        let mut g = self.asks.lock();
        let Some(ask) = (match g.as_ref() {
            Some(tx) => tx.send((how, most, done, these)).err().map(|e| e.0),
            None => Some((how, most, done, these)),
        }) else {
            return over;
        };
        let (tx, rx) = std::sync::mpsc::channel::<Ask>();
        let _ = tx.send(ask);
        *g = Some(tx);
        drop(g);
        let me = Arc::downgrade(self);
        sys::spawn("pounce.media-look", sys::Qos::UserInitiated, move || {
            while let Ok(first) = rx.recv_timeout(ASKS) {
                let Some(me) = me.upgrade() else { return };
                // whoever asked before it begins is answered by one look (who asks for a few alone waits for no other)
                let (few, all): (Vec<Ask>, Vec<Ask>) = [first].into_iter().chain(rx.try_iter()).partition(|a| !a.3.is_empty());
                few.into_iter().for_each(|a| {
                    me.look_at_these(a.0, &a.3);
                    drop(a.2.send(()))
                });
                if all.is_empty() {
                    continue;
                }
                let how = if all.iter().any(|a| a.0 != Looked::Glance) { Looked::Closely } else { Looked::Glance };
                let most = all.iter().map(|a| a.1).max().unwrap_or_default();
                // whoever looks already has seen nothing that came later than its beginning
                if let Some(_one) = me.looking.try_lock_for(most) {
                    me.look_at(how, false);
                }
                all.into_iter().for_each(|a| drop(a.2.send(())))
            }
        });
        over
    }
    /// A look at some items, as `look_at` without `marks`.
    fn look_at_these(&self, how: Looked, these: &[Id]) {
        let Some(l) = self.looker.get().cloned() else { return };
        let (snap, opened) = (self.snapshot(), self.opened());
        let is_known = |m: &Arc<MediaItem>| {
            let k = self.known.lock();
            k.0 == opened && k.1.contains_key(&(Arc::as_ptr(m) as usize))
        };
        let items = these.iter().filter_map(|i| snap.media.get(i)).filter(|m| !m.path.is_empty());
        let found: Vec<Found> = items
            .filter_map(|m| match l.look(m, how) {
                Lies::Unknown => None,
                Lies::Imported if is_known(m) => None,
                what => Some(Found { key: Session::key(m), there: None, proxy: None, what, item: m.clone() }),
            })
            .collect();
        if !found.is_empty() {
            self.learn_found(found);
        }
    }
    /// `marks`: also what came and went.
    fn look_at(&self, how: Looked, marks: bool) -> bool {
        let began = Instant::now();
        self.last_look.lock().began = Some(began);
        let snap = {
            let mut h = self.hist.lock();
            if marks {
                h.file.told.clear()
            }
            h.cur().clone()
        };
        let looker = self.looker.get().cloned();
        let opened = self.opened();
        let known = std::mem::take(&mut *self.known.lock());
        let known = if known.0 == opened { known.1 } else { Default::default() };
        let one = |m: &Arc<MediaItem>| {
            let there = !m.path.is_empty() && (!marks || m.lies_there());
            let what = match &looker {
                Some(l) if there => l.look(m, how),
                _ => Lies::Unknown,
            };
            // (an agent asks thousands of times, and of hardly any item there is something to learn)
            let same = matches!(what, Lies::Imported).then(|| m.clone());
            let told = same.is_some() && known.contains_key(&(Arc::as_ptr(m) as usize));
            if !marks && (told || matches!(what, Lies::Unknown)) {
                return (same, None);
            }
            let proxy = (marks && !m.proxy_path.is_empty()).then(|| std::path::Path::new(&m.proxy_path).exists());
            (same, Some(Box::new(Found { key: Session::key(m), there: marks.then_some(there), proxy, what, item: m.clone() })))
        };
        // an agent waits for this: thousands of files are looked at side by side
        let items: Vec<&Arc<MediaItem>> = snap.media.values().collect();
        let side = if marks { 1 } else { (items.len() / 256).clamp(1, 6) };
        let found = std::thread::scope(|s| {
            let parts: Vec<_> = items.chunks(items.len().div_ceil(side).max(1)).collect();
            let (first, rest) = parts.split_first().map_or((&[][..], &[][..]), |(f, r)| (*f, r));
            let others: Vec<_> = rest.iter().map(|p| s.spawn(|| p.iter().map(|m| one(m)).collect::<Vec<_>>())).collect();
            let mut v: Vec<(Option<Arc<MediaItem>>, Option<Box<Found>>)> = first.iter().map(|m| one(m)).collect();
            for o in others {
                v.extend(o.join().unwrap_or_default())
            }
            v
        });
        // what was found to be what was imported, item by item as it is now (one that is edited is another one, and is learned again)
        let (same, found): (Vec<_>, Vec<_>) = found.into_iter().unzip();
        let same = same.into_iter().flatten().map(|m| (Arc::as_ptr(&m) as usize, m)).collect();
        let found: Vec<Found> = found.into_iter().flatten().map(|f| *f).collect();
        let r = !found.is_empty() && self.learn_found(found);
        *self.known.lock() = (opened, same);
        let mut g = self.last_look.lock();
        *g = Turns { began: None, over: Some(Instant::now()), took: [g.took[1], g.took[2], began.elapsed()] };
        r
    }
    /// Items of which it was found since the last time that another file is there; each is told of once to a person and once to agents.
    pub fn replaced_news(&self, agent: bool) -> Vec<Arc<MediaItem>> {
        let mut h = self.hist.lock();
        let mut news = std::mem::take(&mut h.file.news[agent as usize]);
        if news.is_empty() {
            return vec![];
        }
        let p = h.cur();
        p.media.values().filter(|m| m.replaced.as_ref().is_some_and(|r| r.change.told()) && !m.offline && news.remove(&Session::key(m))).cloned().collect()
    }
    /// Items whose small copy was found missing since the last time.
    pub fn proxy_news(&self) -> Vec<Arc<MediaItem>> {
        let mut h = self.hist.lock();
        let lost = std::mem::take(&mut h.file.lost);
        if lost.is_empty() {
            return vec![];
        }
        h.cur().media.values().filter(|m| m.proxy_gone && !m.offline && lost.contains(&m.proxy_path)).cloned().collect()
    }
    /// Who can tell what lies under a path (the engine, which can read media).
    pub fn set_looker(&self, l: Arc<dyn Looker>) {
        let _ = self.looker.set(l);
    }
    /// Somebody who read a file found another one than the one that was open: it is looked at now, not at the next turn.
    pub fn look_soon(self: &Arc<Self>) {
        let me = self.clone();
        sys::spawn("pounce.media-look", sys::Qos::UserInitiated, move || drop(me.refresh_media(Looked::Glance)));
    }
    /// What a look at the disk found, as far as no edit said something else meanwhile.
    fn learn_found(&self, found: Vec<Found>) -> bool {
        let (p, rev) = {
            let mut h = self.hist.lock();
            for f in found {
                match f.there.filter(|_| !h.file.told.contains(&f.key.0)) {
                    Some(true) => drop(h.file.missing.remove(&f.key.0)),
                    Some(false) => drop(h.file.missing.insert(f.key.0.clone())),
                    None => {}
                }
                let file = &mut h.file;
                match f.proxy {
                    Some(true) => drop(file.gone.remove(&f.item.proxy_path)),
                    Some(false) if file.gone.insert(f.item.proxy_path.clone()) => drop(file.lost.insert(f.item.proxy_path.clone())),
                    _ => {}
                }
                h.file.learn_replaced(f)
            }
            let p = h.restamp();
            if Arc::ptr_eq(&p, &self.cur.load()) {
                return false;
            }
            self.cur.store(p.clone());
            (p, self.session_changed())
        };
        self.notify(&p, rev);
        true
    }
    /// Keeps the offline marks true while the document lives, from a thread of its own (a volume that does not answer holds nobody up).
    pub fn watch_media(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        sys::spawn("pounce.media-watch", sys::Qos::Utility, move || {
            let mut opened = 0;
            while let Some(d) = me.upgrade() {
                let t = Instant::now();
                // what was opened is looked at closely once, then whether something was touched
                let closely = std::mem::replace(&mut opened, d.opened()) != opened;
                d.refresh_media(if closely { Looked::Closely } else { Looked::Glance });
                // a file that is still being written is looked at every second, however long a look takes (media-growing)
                let growing = d.snapshot().media.values().any(|m| m.growing && !m.offline);
                drop(d);
                // at most a five-hundredth of one core, however many files there are: an idle application does not work
                let pause = (t.elapsed() * 500).clamp(Duration::from_secs(1), Duration::from_secs(60));
                std::thread::sleep(if growing { pause.min(Duration::from_secs(1)) } else { pause });
            }
        });
    }
    /// The file does not hold what is open: something was changed, or was repaired when it was opened, or an older state was opened.
    pub fn dirty(&self) -> bool {
        let h = self.hist.lock();
        !self.is_copy() && (h.pending.is_some() || h.changed())
    }
    /// Nobody changed anything, and this is why it counts as changed all the same. Nothing is written by itself then: saving writes it.
    pub fn untouched(&self) -> Option<Unsaved> {
        let h = self.hist.lock();
        h.pending.filter(|_| !h.changed())
    }
    /// The file does not hold what was opened, whatever else has changed since.
    pub fn opened_unsaved(&self) -> Option<Unsaved> {
        self.hist.lock().pending
    }
    /// Saves to `path` or the file the document has. Another file than before (Save As) is another project: it gets a uuid of its own.
    /// Saves take turns, so that the newest state is the one that stays on disk. Never over a file that is open in another process, or that
    /// is not the one that was read here.
    pub fn save(&self, path: Option<&Path>) -> Result<PathBuf> {
        self.write(path, false, false, false)
    }
    /// A film that is shared, by itself: what is made here goes to the others. `spare`: not where what they have saved has to come in first while something that was undone can be redone
    /// (`shared::UndoneWaits`: nothing was written).
    pub fn go_out(&self, spare: bool) -> Result<PathBuf> {
        self.write(None, false, false, spare)
    }
    /// The same when nobody asked for it (a while after an edit, when it is left): it is saved by those who made the edits since the last save, an
    /// agent among them counts.
    pub fn save_by_itself(&self) -> Result<PathBuf> {
        self.write(None, false, true, false)
    }
    /// The same over a file that changed on disk meanwhile: what was there goes into the backups.
    pub fn save_over(&self, path: Option<&Path>) -> Result<PathBuf> {
        self.write(path, true, false, false)
    }
    /// Begun, it is done to its end: the file, the backups and what is known of it belong together.
    fn write(&self, path: Option<&Path>, over: bool, itself: bool, spare: bool) -> Result<PathBuf> {
        life::whole(|| {
            for n in 0..12u64 {
                match self.write_all(path, over, itself, spare) {
                    // (somebody without a turn wrote in this very moment, or took the turn away: that comes in as well)
                    Err(e) if e.is::<serialize::Meanwhile>() => std::thread::sleep(Duration::from_millis(n * 10 + std::process::id() as u64 % 10)),
                    r => return r,
                }
            }
            bail!("somebody else writes the file all the time; nothing was written")
        })
    }
    fn write_all(&self, path: Option<&Path>, over: bool, itself: bool, spare: bool) -> Result<PathBuf> {
        ensure!(!self.is_copy(), "{}", copy::NOT_WRITTEN);
        let _turn = self.saving.lock();
        self.follow();
        let (snap, was, serial) = {
            let h = self.hist.lock();
            (h.cur().clone(), h.file.path.clone(), h.v[h.pos].serial)
        };
        let path = match path {
            Some(p) => guard::real(p)?,
            None => {
                if let Some(f) = self.hist.lock().file.of.clone().filter(|_| was.is_empty()) {
                    let puts = format!("project(op=save_as, path={}, overwrite=true) puts it there (the file as it is goes into the backups)", f.display());
                    bail!("this is a copy without a file of its own, of {}; nothing was written. {puts}, another path keeps both", f.display());
                }
                ensure!(!was.is_empty(), "project has never been saved: give a path with project(op=save_as)");
                // somebody may have put a link there
                guard::real(Path::new(&was))?
            }
        };
        let same = !was.is_empty() && guard::same(Path::new(&was), &path);
        // what others have saved is in what is written, and nobody else writes meanwhile
        let shared = self.shared().filter(|_| same && self.whereabouts() != Whereabouts::Gone(None));
        let turn = shared.as_ref().map(|s| self.begin_turn(s, over, spare)).transpose()?.flatten();
        let (snap, serial) = {
            let h = self.hist.lock();
            if turn.is_some() { (h.cur().clone(), h.v[h.pos].serial) } else { (snap, serial) }
        };
        ensure!(!same || !self.reading(), "{} is open read-only; nothing was written. project(op=save_as) writes another file", path.display());
        if let Some(name) = self.beside_at(&path) {
            bail!("{} is open here as well ('{name}'); nothing was written. choose another name, or close that one first (project op=close, id)", path.display())
        }
        let gone = match self.whereabouts() {
            Whereabouts::Gone(trash) if same => Some(if trash.is_some() { "is in the Trash".to_string() } else { "is not there any more: it was deleted, or moved to another volume".into() }),
            Whereabouts::Aside { at, taken } if same => {
                let why = if taken { "another file is in its place" } else { "that is no name of a project" };
                Some(format!("was renamed to {}, which is not followed ({why})", at.display()))
            }
            _ => None,
        };
        // another project was put there: never written over, whatever was agreed to
        if let Some(name) = self.other_in_place().filter(|_| same) {
            let own = match self.whereabouts() {
                Whereabouts::Aside { at, .. } => format!(", the file of this one is {}", at.display()),
                _ => String::new(),
            };
            bail!("{} is another project now ('{name}'){own}; nothing was written. project(op=save_as) writes this one into another file", path.display());
        }
        if let Some(what) = gone {
            ensure!(
                over,
                "{} {what}; nothing was written. project(op=save_as) writes another file, project(op=save, overwrite=true) makes it again in its place",
                path.display()
            );
            let dir = path.parent().unwrap_or(Path::new("/"));
            ensure!(dir.is_dir(), "{} {what}, and its folder {} is gone as well; nothing was written. project(op=save_as) writes another file", path.display(), dir.display());
        }
        if let Some(h) = lock::holder(&path) {
            let how = if same {
                "project(op=save_as) writes another file, project(op=open) reads it again, project(op=take_over) takes it over from there"
            } else {
                "choose another name"
            };
            bail!("{} is open in {h}; nothing was written. {how}", path.display());
        }
        if same {
            let names = guard::names(&path);
            ensure!(
                over || names < 2,
                "{} has {names} names (hard links): saving would give this one a file of its own and leave the others as they are; nothing was written. project(op=save_as) writes another file, project(op=save, overwrite=true) separates them",
                path.display()
            );
            if let Some(what) = self.changed_on_disk().filter(|_| !over) {
                // (with the turn: somebody who has none wrote in this moment, which is brought in when it begins anew)
                if turn.is_some() {
                    return Err(serialize::Meanwhile.into());
                }
                bail!(
                    "{what}, after it was read here; nothing was written. project(op=open) reads it again, project(op=save_as) writes another file, project(op=save, overwrite=true) replaces it (what is there goes into the backups)"
                );
            }
        } else if let Some(why) = guard::never(&snap, &path) {
            bail!("cannot save to {}: {why}", path.display());
        }
        let mut file = Session { path: path.to_string_lossy().into_owned(), uuid: self.uuid(), ..Default::default() };
        if !was.is_empty() && !same {
            file.uuid = new_uuid()
        }
        let mut out = Project::clone(&snap);
        // (in a folder that a service keeps in step: where this one and others parted can be told later)
        let mut noted = None;
        if same && shared.is_none() && crate::synced::keeper(&path).is_some() {
            // (an opening goes on from what it found: once)
            let first = self.hist.lock().file.saves.is_none();
            let found = if first { crate::synced::keep_base(&path, &self.opening()) } else { Ok(None) };
            let changed = self.changed_on_disk().is_some();
            let mut h = self.hist.lock();
            match found {
                // (what lies there is what this was made from: neither what others wrote and is replaced, nor what an older state was opened in place of)
                Ok(Some(m)) if !changed && !h.file.apart && h.file.taken.is_none() => h.file.found = Some(m),
                Ok(_) => {}
                Err(e) => logw!("document", "{}: {e}", path.display()),
            }
            let giver = h.giver;
            if let Some(was) = &h.file.saves {
                out.hears_of(was)
            }
            // (what was undone since is in none of it)
            let (here, later) = std::mem::take(&mut h.file.joined).into_iter().partition(|j: &(u64, Vec<u8>)| h.v.iter().take(h.pos + 1).any(|e| e.serial == j.0));
            h.file.joined = later;
            let here: Vec<Vec<u8>> = Vec::into_iter(here).map(|j: (u64, Vec<u8>)| j.1).collect();
            noted = Some((out.saved_by(giver), h.file.found.clone(), here));
            h.file.saves = Some(out.origins.clone())
        }
        (out.path, out.uuid, out.name) = (file.path.clone(), file.uuid.clone(), file.name(&out.name));
        let file_uuid = file.uuid.clone();
        // what stands there was not what this was made from: it is not one of the states that make room
        let (apart, disk, from, restored) = {
            let h = self.hist.lock();
            let restored = same && h.file.restored.is_some_and(|s| h.after(s));
            let base = h.file.taken.as_ref().and_then(|t| t.base).map(|hash| saves::Seen { ino: 0, hash });
            let disk = if same { h.file.disk.as_ref().map(|d| d.seen()) } else { base.filter(|_| was.is_empty()) };
            let from = h.file.from.clone().filter(|_| same || was.is_empty());
            let other = || crate::identity::identity(&path).is_some_and(|i| i.0 == file_uuid) && pn_base::bounded::read(&path, pn_base::bounded::PROJECT).is_ok_and(|b| h.file.taken.as_ref().and_then(|t| t.base) != Some(hash64(&b, 0)));
            (if same { h.file.apart } else { was.is_empty() && other() }, disk, from, restored)
        };
        // (its file goes on under another name, and something else has the place: that is made from something else as well)
        let another = over && same && matches!(self.whereabouts(), Whereabouts::Aside { taken: true, .. });
        let apart = apart || restored || another || over && same && self.changed_on_disk().is_some();
        let file_now = match serialize::prepare_at(&out, &path, Taken::Replace, turn.as_ref().map(|t| t.film())) {
            // (the turn was taken away, and what was made in it with it)
            Err(_) if turn.as_ref().is_some_and(|t| !t.still()) => return Err(serialize::Meanwhile.into()),
            r => r?,
        };
        if let Some((save, found, joined)) = noted
            && let Err(e) = crate::synced::note(&path, &self.opening(), found.as_deref(), save, file_now.bytes(), &joined)
        {
            logw!("document", "{}: {e}", path.display())
        }
        // (a save of those who share it: the film as it is written lies beside it first, for whoever has not seen it, and it says that it is going to be that)
        let copy = match (&shared, &turn) {
            (Some(_), Some(t)) if !t.still() => return Err(serialize::Meanwhile.into()),
            (Some(s), Some(_)) => Some(s.saving(file_now.bytes())?),
            _ => None,
        };
        let (before, theirs, own) = {
            let mut h = self.hist.lock();
            // what is edited from now on is for the next save
            (h.before_agent.clone().flatten(), std::mem::take(&mut h.theirs), std::mem::take(&mut h.own))
        };
        let by = if itself { Saver { agent: theirs, asked: false } } else { Saver::now() };
        if turn.as_ref().is_some_and(|t| !t.still()) {
            if let (Some(s), Some((hash, was))) = (&shared, copy) {
                s.not_saved(hash, was, false)
            }
            let mut h = self.hist.lock();
            (h.theirs, h.own) = (h.theirs || theirs, h.own || own);
            // (it was not heard of for a while: what the others have saved since comes in first)
            return Err(serialize::Meanwhile.into());
        }
        fault::step("turn");
        // what changed on disk is replaced only when it could be kept
        let disk = match file_now.commit_by(over && same || apart, by, Some(serialize::Own { seen: disk, another, from, apart, exactly: turn.is_some() })) {
            Ok((to, disk)) => {
                *self.apart.lock() = to;
                disk
            }
            Err(e) => {
                if let (Some(s), Some((hash, was))) = (&shared, copy) {
                    s.not_saved(hash, was, turn.as_ref().is_some_and(|t| t.still()))
                }
                let mut h = self.hist.lock();
                (h.theirs, h.own) = (h.theirs || theirs, h.own || own);
                return Err(e);
            }
        };
        // (and says that the film is what it wrote)
        if let (Some(s), Some((hash, _)), true) = (&shared, copy, turn.as_ref().is_some_and(|t| t.still())) {
            s.saved(hash)
        }
        // what it was before an agent began is kept, however often is saved after; a save that fails has turned nothing out, and the next one tries again
        let mut kept = false;
        if let Some(b) = &before {
            let mut p = Project::clone(b);
            (p.path, p.uuid, p.name) = (file.path.clone(), file.uuid.clone(), file.name(&p.name));
            match backups::keep_before(&p, &path) {
                Ok(()) => kept = true,
                Err(e) => logw!("project", "the state before the agent is not kept beside {}: {e:#}", path.display()),
            }
            if by.asked {
                backups::settled(&saves::Film::at(&path, &file_uuid))
            }
        }
        // (what was written here: what somebody else has written since is found at the next look)
        let disk = disk.or_else(|| Disk::of(&path));
        let other = self.lock.lock().take(&path).is_some();
        self.other.store(other, Ordering::Release);
        let mut h = self.hist.lock();
        if by.asked {
            // the next agent begins anew
            h.before_agent = None
        } else if kept && h.before_agent.is_some() {
            h.before_agent = Some(None)
        }
        (h.file.path, h.file.uuid, h.file.disk, h.file.reading) = (file.path, file.uuid, disk, false);
        if !same {
            (h.file.saves, h.file.found) = (None, None)
        }
        // what was taken up from others is in the file
        (h.base, h.file.of) = (serial, None);
        let taken = h.file.taken.take();
        (h.file.seen, h.file.apart, h.file.from, h.file.restored) = (None, false, None, None);
        // edited while the file was written: the newer state only learns the file and stays dirty
        let current = Arc::ptr_eq(h.cur(), &snap);
        let p = h.restamp();
        h.pending = None;
        if let Some(s) = shared.as_ref().filter(|_| turn.is_some()) {
            s.was(h.saved.take())
        }
        h.saved = Some(if current { p.clone() } else { h.file.stamped(&Arc::new(out)) });
        let told = !Arc::ptr_eq(&p, &self.cur.load());
        self.cur.store(p.clone());
        let rev = self.session_changed();
        drop(h);
        if told {
            self.notify(&p, rev);
        }
        fault::step("saved");
        drop(turn);
        self.drop_own();
        if let Some(t) = taken {
            t.done()
        }
        Ok(path)
    }
    /// Nothing is unsaved any more (it is in the file, or was undone): what this opening has kept goes.
    fn drop_own(&self) {
        let _turn = self.keeping.lock();
        if !self.dirty() {
            self.remove_own()
        }
    }
    fn remove_own(&self) {
        let own = self.hist.lock().file.own.take();
        if let Some(f) = own {
            fault::step("own");
            let _ = std::fs::remove_file(f);
            fault::step("own");
        }
    }
    /// What this opening has kept of its unsaved work is not wanted: it is out of sight, and kept for a month. Where; None: there was nothing.
    pub fn give_up(&self) -> Result<Option<PathBuf>> {
        let _turn = self.keeping.lock();
        // to its last edit
        let rev = self.revision();
        if std::mem::replace(&mut self.hist.lock().file.given, rev) != rev
            && let Some(k) = self.prepare_autosave(None)?
        {
            self.commit_kept(k)?;
        }
        let own = self.hist.lock().file.own.take();
        own.map(|f| crate::unsaved::put_aside(&f)).transpose().map(Option::flatten)
    }
    /// What was not saved up to this revision is kept elsewhere, or not wanted.
    pub fn kept_to(&self, opening: &str, rev: u64) {
        let f = &mut self.hist.lock().file;
        if f.opening.id() == opening {
            f.safe = f.safe.max(rev)
        }
    }
    /// Up to where.
    pub fn kept_rev(&self) -> u64 {
        self.hist.lock().file.safe
    }
    /// The film with the numbers of its saves, which no state of its history has (`synced`), and the hashes of what it is made from: the file that it was read from or written to last,
    /// copies that were brought in.
    pub fn for_joining(&self) -> (Project, Vec<u64>) {
        let h = self.hist.lock();
        let mut p = Project::clone(h.cur());
        if let Some(was) = &h.file.saves {
            p.hears_of(was)
        }
        let file = h.file.disk.as_ref().map(|d| d.seen().hash).filter(|_| !h.file.apart && h.file.taken.is_none());
        let joined = h.file.joined.iter().filter(|j| h.v.iter().take(h.pos + 1).any(|e| e.serial == j.0)).map(|j| hash64(&j.1, 0));
        (p, file.into_iter().chain(joined).collect())
    }
    /// A copy of the film (its bytes) was brought in by the step that is the last one now: the next save says so (`synced`).
    pub fn joined(&self, copy: Vec<u8>) {
        let mut h = self.hist.lock();
        let at = h.v[h.pos].serial;
        h.file.joined.push((at, copy))
    }
    /// The name of this opening, for what else is kept of it.
    pub fn opening(&self) -> String {
        self.hist.lock().file.opening.id().to_string()
    }
    /// What was taken up is all in what this opening keeps itself now: the one that it was taken from is not offered any more.
    pub fn superseded(&self) {
        let t = self.hist.lock().file.taken.as_mut().and_then(|t| t.over());
        if let Some(t) = t {
            t.done()
        }
    }
    /// The last step brought a version back: what stands in the file was not what the project is made from now, until that is undone.
    pub fn brought_back(&self) {
        let h = &mut *self.hist.lock();
        h.file.restored = Some(h.v[h.pos].serial)
    }
    /// What the last save has replaced, when this was not made from it: where it is kept apart from the states that make room.
    pub fn kept_apart(&self) -> Option<PathBuf> {
        self.apart.lock().take()
    }
    /// The unsaved work of another session that is being gone on with.
    pub fn taken_up(&self) -> Option<PathBuf> {
        self.hist.lock().file.taken.as_ref().map(|t| t.file.clone())
    }
    /// Who else has made edits that are not in the file (what was taken up is still where it was).
    pub fn unsaved_of_others(&self, me: &str) -> Vec<String> {
        let h = self.hist.lock();
        // (what was undone behind the state of the file is in the file)
        if h.v.iter().position(|e| e.serial == h.base).is_some_and(|at| h.pos < at) {
            return vec![];
        }
        // (what others saved and was brought in is in the file)
        let who: std::collections::BTreeSet<&str> = h.steps().iter().map(|e| e.actor.as_str()).filter(|a| !a.is_empty() && *a != me && *a != OTHERS).collect();
        who.into_iter().map(String::from).collect()
    }
    pub fn open(&self, path: &Path) -> Result<()> {
        self.switch(Ready::read(path)?);
        Ok(())
    }
    /// Continues from an autosave: unsaved work without a file of its own, so that a save never writes into the autosave.
    pub fn recover(&self, path: &Path) -> Result<()> {
        self.switch(Ready::unsaved(path)?);
        Ok(())
    }
    /// A project that gets a file of its own before it takes the place of this one: everything is written but the name. `over`: a file that
    /// has the name may be replaced.
    pub fn prepare(&self, mut p: Project, path: &Path, over: bool) -> Result<Draft> {
        let path = &guard::real(path)?;
        if let Some(h) = lock::holder(path) {
            bail!("{} is open in {h}; nothing was written. choose another name", path.display());
        }
        if let Some(why) = guard::never(&self.snapshot(), path) {
            bail!("cannot write {}: {why}; choose another place", path.display());
        }
        (p.path, p.uuid) = (path.to_string_lossy().into_owned(), new_uuid());
        let mut written = p.clone();
        written.name = Session { path: p.path.clone(), ..Default::default() }.name(&p.name);
        let file = serialize::prepare(&written, path, if over { Taken::Replace } else { Taken::Fail })?;
        Ok(Draft { p, file })
    }
    pub fn autosave(&self) -> Result<Option<PathBuf>> {
        let _turn = self.keeping.lock();
        self.prepare_autosave(None)?.map(|k| self.commit_kept(k)).transpose()
    }
    /// What was prepared takes its name; this opening goes on in that file.
    pub fn keep_now(&self, k: Kept) -> Result<PathBuf> {
        let _turn = self.keeping.lock();
        self.commit_kept(k)
    }
    fn commit_kept(&self, k: Kept) -> Result<PathBuf> {
        let (of, not, rev) = (k.opening.clone(), k.not.clone(), k.rev);
        // an older state than the one that is kept: that one stays
        let newer = {
            let h = self.hist.lock();
            h.file.own.clone().filter(|f| h.file.opening.id() == of && h.file.own_at > rev && f.is_file() && !not.as_ref().is_some_and(|n| guard::same(n, f)))
        };
        if let Some(f) = newer {
            return Ok(f);
        }
        let f = k.commit()?;
        let before = {
            let mut h = self.hist.lock();
            if h.file.opening.id() == of {
                h.file.own_at = rev;
                h.file.own.replace(f.clone())
            } else {
                None
            }
        };
        // two that were prepared at the same time: the state before this one (but for one that is being read)
        if let Some(b) = before.filter(|b| *b != f && !not.is_some_and(|n| guard::same(&n, b))) {
            let _ = std::fs::remove_file(b);
        }
        Ok(f)
    }
    /// `autosave` for the thread that does it all the time (`keeper`): nothing is asked of the disk of the project.
    pub(crate) fn autosave_kept(&self) -> Result<Option<PathBuf>> {
        let _turn = self.keeping.lock();
        // what was given up as it is now: another project is about to take its place
        if self.hist.lock().file.given == self.revision() {
            return Ok(None);
        }
        // (also when it is what it was taken up from again)
        if !self.dirty() || self.hist.lock().as_found() {
            self.remove_own()
        }
        self.prepare_autosave(None)?.map(|k| self.commit_kept(k)).transpose()
    }
    /// The unsaved state, written but for the name. `not`: a file that it does not replace.
    pub fn prepare_autosave(&self, not: Option<&Path>) -> Result<Option<Kept>> {
        let u = self.unkept_of(&self.hist.lock());
        u.map(|u| Self::prepare_of(u, not)).transpose()
    }
    /// What was changed while something else took its place is kept as well. Where.
    pub fn keep_behind(b: Behind) -> Result<PathBuf> {
        Self::prepare_of(b.0, None)?.commit()
    }
    /// What is open and in no file, if anything is.
    fn unkept_of(&self, h: &Hist) -> Option<Unkept> {
        let changed = h.changed();
        if self.is_copy() || !changed && h.pending.is_none_or(|p| p == Unsaved::Repaired) || h.as_found() {
            return None;
        }
        Some(self.state_of(h))
    }
    fn state_of(&self, h: &Hist) -> Unkept {
        let (edits, who) = h.unsaved();
        // (a version that was opened and left as it is: a copy of one that is kept)
        let older = h.pending == Some(Unsaved::Older);
        let by = (!h.own && (h.theirs || older)).then_some(if h.theirs { "agent" } else { "nobody" });
        let f = &h.file;
        let restored = f.restored.is_some_and(|s| h.after(s));
        let (base, begun) = match (&f.taken, &f.disk) {
            _ if f.path.is_empty() => (f.taken.as_ref().and_then(|t| t.base), f.taken.as_ref().and_then(|t| t.begun.clone()).or_else(|| f.begun.clone())),
            (t, Some(d)) => {
                let how = if f.apart { How::Older } else if restored { How::Restored } else { t.as_ref().and_then(|t| t.begun.as_ref()).map_or(How::Film, |b| b.how) };
                ((how == How::Film).then(|| d.seen().hash), Some(d.begun(how)))
            }
            _ => (None, None),
        };
        Unkept { base, begun, p: h.cur().clone(), rev: self.revision(), opening: f.opening.id().into(), own: f.own.clone(), of: f.of.clone(), edits, who, by }
    }
    /// The state that is open, but for a drag that has not ended, and whether it is in no file: somebody changed it, or it never had a file.
    pub fn unsaved_state(&self) -> (Unkept, Option<Unsaved>, bool) {
        let h = self.hist.lock();
        let mut s = self.state_of(&h);
        if let Some(d) = &h.drag {
            s.p = d.base.clone()
        }
        let copy = || (h.file.taken.is_none() && h.as_found()).then_some(Unsaved::Older);
        (s, h.pending.filter(|_| !h.changed()).or_else(copy), h.pending.is_some() || h.changed())
    }
    fn prepare_of(u: Unkept, not: Option<&Path>) -> Result<Kept> {
        let about = u.header();
        let Unkept { p: s, rev, opening, own, .. } = u;
        let dir = crate::unsaved::folder();
        std::fs::create_dir_all(&dir)?;
        // any name makes a file name: the system allows 255 bytes, no NUL and no slash
        let mut name: String = s.name.chars().map(|c| if c.is_control() || "/:".contains(c) { '_' } else { c }).collect();
        while name.len() > 120 {
            name.pop();
        }
        if name.starts_with('.') {
            name.replace_range(..1, "_")
        }
        // two copies of a project have one uuid
        let place = if s.path.is_empty() { String::new() } else { format!("-{:06x}", hash64(s.path.as_bytes(), 0) & 0xff_ffff) };
        // and every opening has a file of its own: what the one before has not saved is not written over, whoever it was
        let own = own.filter(|f| f.parent() == Some(&dir) && !not.is_some_and(|n| guard::same(n, f)));
        let named = || dir.join(format!("{name}-{}{place}-{opening}.pounce", s.uuid.chars().take(8).collect::<String>()));
        let first = own.is_none();
        let path = own.unwrap_or_else(named);
        let out = Output::own(&path, if first { Taken::Number } else { Taken::Replace })?;
        out.write_all_at(&serialize::journal_bytes(&about, &s)?, 0).with_context(|| format!("cannot write {}", path.display()))?;
        out.settle()?;
        Ok(Kept { out, first, not: not.map(Path::to_path_buf), opening, rev })
    }
    /// What is not in the file cannot be kept elsewhere either: why, said once until it works again.
    pub fn unkept_news(&self) -> Option<String> {
        let mut u = self.unkept.lock();
        let (why, new) = u.as_mut()?;
        std::mem::take(new).then(|| why.clone())
    }
    /// The file in which this opening keeps what is not saved, if anything is.
    pub fn kept_at(&self) -> Option<PathBuf> {
        self.hist.lock().file.own.clone().filter(|f| f.is_file())
    }
    /// The same for whoever wants to know now.
    pub fn unkept(&self) -> Option<String> {
        self.unkept.lock().as_ref().map(|u| u.0.clone())
    }
    /// True when it is news.
    pub(crate) fn set_unkept(&self, why: Option<String>) -> bool {
        let mut u = self.unkept.lock();
        let news = match &why {
            Some(w) if u.as_ref().is_none_or(|u| u.0 != *w) => {
                *u = Some((w.clone(), true));
                true
            }
            Some(_) => false,
            None => u.take().is_some(),
        };
        drop(u);
        if news && let Some(f) = self.kept_told.get() {
            f(why.as_deref())
        }
        news
    }
    /// `f` is told when what is not in the file cannot be kept elsewhere, and why, and when it can again.
    pub fn on_kept(&self, f: impl Fn(Option<&str>) + Send + Sync + 'static) {
        let _ = self.kept_told.set(Box::new(f));
    }
    /// Listeners run on the editing thread after commit, outside the lock.
    pub fn listen(&self, f: impl Fn(&ProjectRef, u64) + Send + Sync + 'static) -> u64 {
        static N: AtomicU64 = AtomicU64::new(1);
        let t = N.fetch_add(1, Ordering::Relaxed);
        self.listeners.lock().push((t, Arc::new(f)));
        t
    }
    pub fn unlisten(&self, token: u64) {
        self.listeners.lock().retain(|l| l.0 != token)
    }
    fn notify(&self, p: &ProjectRef, rev: u64) {
        let l: Vec<Listener> = self.listeners.lock().iter().map(|l| l.1.clone()).collect();
        for f in l {
            f(p, rev)
        }
        // (afterwards: what waits for the history here would tell edits later, and in another order)
        self.make_room(false);
    }
}
/// Another project is open than the one an edit was meant for.
#[derive(Clone, Debug, PartialEq)]
pub struct Elsewhere {
    /// The one that is open.
    pub now: String,
}
impl Elsewhere {
    /// A project by its name and its file: a copy has the same name.
    pub fn which(p: &Project) -> String {
        if p.path.is_empty() { format!("'{}'", p.name) } else { format!("'{}' in {}", p.name, p.path) }
    }
}
impl std::fmt::Display for Elsewhere {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "another project is open ({}), nothing was changed in it", self.now)
    }
}
impl std::error::Error for Elsewhere {}
/// Inequality of two snapshots, quick for the usual case of changed clips: what is shared between snapshots is the same allocation.
fn differs(a: &Project, b: &Project) -> bool {
    let clips =
        |x: &Track, y: &Track| x.clips.len() != y.clips.len() || x.clips.iter().zip(&y.clips).any(|(x, y)| !Arc::ptr_eq(x, y) && x != y);
    let tracks = |x: &Sequence, y: &Sequence| x.tracks().zip(y.tracks()).any(|(x, y)| !Arc::ptr_eq(x, y) && clips(x, y));
    let quick = a.sequences.differ(&b.sequences).any(|((_, x), y)| !Arc::ptr_eq(x, y) && tracks(x, y));
    quick || a != b
}
/// Where there are timelines one of them is the open one, as after opening the file.
fn something_open(p: &mut Project) {
    if p.active_sequence == 0 {
        p.active_sequence = p.sequences.keys().next().copied().unwrap_or(0);
    }
}
/// What an edit stores is what its file may hold: nothing is stored that opening would have to repair.
pub fn in_range(before: &Project, after: &Project) -> Result<()> {
    let errs = crate::load::beyond(before, after);
    ensure!(errs.is_empty(), "out of range: {}; nothing was changed", errs.join("; "));
    Ok(())
}
pub fn new_uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let a = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    format!("{:016x}{:016x}", a, hash64(&t.to_le_bytes(), a))
}
