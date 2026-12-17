//! Several projects open at the same time: one has the place, the others lie beside it with everything that belongs to their opening (their history, what
//! their file was, the lock on it, what is kept of their unsaved work) and come back as they were. And those that are only looked at; and back to what is saved.
use super::*;

/// An open project that does not have the place.
pub(super) struct Parked {
    opened: u64,
    hist: Hist,
    lock: Lock,
    other: bool,
    unkept: Option<(String, bool)>,
    /// All that is in no file was kept when it went aside.
    kept: bool,
}
/// A project that is open, for lists.
#[derive(Clone, Debug, serde::Serialize)]
pub struct OpenProject {
    /// Which opening it is (`Document::opened`).
    pub id: u64,
    pub name: String,
    /// Empty: it has no file.
    pub path: String,
    pub uuid: String,
    /// It has the place.
    pub active: bool,
    /// Its file does not hold what is open.
    pub unsaved: bool,
    pub read_only: bool,
    pub timelines: usize,
    pub media: usize,
}
fn told(h: &Hist, id: u64, active: bool) -> OpenProject {
    let p = h.cur();
    OpenProject {
        id,
        name: h.file.name(&p.name),
        path: h.file.path.clone(),
        uuid: h.file.uuid.clone(),
        active,
        unsaved: h.pending.is_some() || h.changed(),
        read_only: h.file.reading,
        timelines: p.sequences.len(),
        media: p.media.len(),
    }
}
impl Document {
    /// Another project is seen: nobody reads the one under the number of the other. The history is locked.
    pub(super) fn takes_place(&self, p: &ProjectRef, opened: u64) {
        self.opening.fetch_add(1, Ordering::AcqRel);
        self.cur.store(p.clone());
        self.opened.store(opened, Ordering::Release);
        self.opening.fetch_add(1, Ordering::AcqRel);
    }
    /// All projects that are open; the one that has the place first, then the one that had it before.
    pub fn open_projects(&self) -> Vec<OpenProject> {
        let shelf = self.shelf.lock();
        let h = self.hist.lock();
        let mut v = vec![told(&h, self.opened(), true)];
        v.extend(shelf.iter().rev().map(|x| told(&x.hist, x.opened, false)));
        v
    }
    /// Whether that opening is still open, with the place or beside it.
    pub fn is_open(&self, id: u64) -> bool {
        id == self.opened() || self.shelf.lock().iter().any(|x| x.opened == id)
    }
    /// More than one project is open.
    pub fn several(&self) -> bool {
        !self.shelf.lock().is_empty()
    }
    /// How a project that is open looks.
    pub fn project_open(&self, id: u64) -> Option<ProjectRef> {
        if id == self.opened() {
            return Some(self.snapshot());
        }
        self.shelf.lock().iter().find(|x| x.opened == id).map(|x| x.hist.cur().clone())
    }
    /// The name of the project beside this one that has that file.
    pub fn beside_at(&self, path: &Path) -> Option<String> {
        self.shelf.lock().iter().find(|x| !x.hist.file.path.is_empty() && guard::same(Path::new(&x.hist.file.path), path)).map(|x| x.hist.file.name(&x.hist.cur().name))
    }
    /// The one that has that file, whether it has the place or not.
    pub fn open_at(&self, path: &Path) -> Option<u64> {
        let at = |f: &Session| !f.path.is_empty() && guard::same(Path::new(&f.path), path);
        let shelf = self.shelf.lock();
        let h = self.hist.lock();
        if at(&h.file) {
            return Some(self.opened());
        }
        shelf.iter().find(|x| at(&x.hist.file)).map(|x| x.opened)
    }
    /// The project that has the place goes beside, with all that it has, and `next` comes. What of it is in no file was kept before.
    pub fn open_beside(&self, next: Ready) {
        let _turn = self.saving.lock();
        let kept = self.keeping.lock();
        let Ready { p, saved, older, theirs, disk, taken, apart, from, looked, of, begun: film_was, label, reading } = next;
        let there = (disk.is_some() && !reading).then(|| PathBuf::from(&p.path)).filter(|p| !p.as_os_str().is_empty());
        let mut shelf = self.shelf.lock();
        let (p, rev) = {
            let mut h = self.hist.lock();
            let (mut begun, p) = Hist::begin(p, saved, older, label, h.past.limits());
            (begun.file.disk, begun.theirs, begun.file.reading) = (disk, theirs, reading);
            (begun.file.taken, begun.file.seen, begun.file.of, begun.file.apart, begun.file.from, begun.file.begun) = (taken, looked, of, apart, from, film_was);
            begun.file.ahead = begun.file.taken.is_some() && !begun.file.apart;
            let before = self.aside(&mut h, begun);
            shelf.push(before);
            self.takes_place(&p, self.openings.fetch_add(1, Ordering::AcqRel) + 1);
            (p, self.bump())
        };
        drop((shelf, kept));
        let shared = there.as_ref().is_some_and(|f| self.join_shared(f, ""));
        self.lock.lock().share(shared.then(|| self.opening()));
        let other = there.is_some_and(|f| self.lock.lock().take(&f).is_some());
        self.other.store(other, Ordering::Release);
        crate::fence::opened(&p);
        self.notify(&p, rev);
    }
    /// What has the place, and what belongs to it; `next` has it now.
    fn aside(&self, h: &mut Hist, next: Hist) -> Parked {
        // (a hand that still holds something lets go of it)
        if let Some(d) = h.drag.take() {
            h.revert(d)
        }
        let kept = self.kept(h);
        let hist = std::mem::replace(h, next);
        self.past.store(h.past.clone());
        Parked { kept, opened: self.opened(), hist, lock: std::mem::take(&mut *self.lock.lock()), other: self.other.swap(false, Ordering::AcqRel), unkept: self.unkept.lock().take() }
    }
    /// A project that is open beside takes the place, as it was; the one that has it goes beside. `false`: it has the place.
    pub fn activate(&self, id: u64) -> Result<bool> {
        let _turn = self.saving.lock();
        let kept = self.keeping.lock();
        let mut shelf = self.shelf.lock();
        if id == self.opened() {
            return Ok(false);
        }
        let i = shelf.iter().position(|x| x.opened == id).with_context(|| format!("no project with the id {id} is open"))?;
        let Parked { opened, hist, lock, other, unkept, kept: was } = shelf.remove(i);
        let (p, rev) = {
            let mut h = self.hist.lock();
            let before = self.aside(&mut h, hist);
            shelf.push(before);
            let p = h.restamp();
            self.takes_place(&p, opened);
            let rev = self.bump();
            if was {
                h.file.safe = rev
            }
            (p, rev)
        };
        *self.lock.lock() = lock;
        self.other.store(other, Ordering::Release);
        *self.unkept.lock() = unkept;
        drop((shelf, kept));
        self.notify(&p, rev);
        Ok(true)
    }
    /// A project beside is closed: nothing of it is held any more. What of it is in no file stays kept on the disk (where); it was before it went aside.
    pub fn close_beside(&self, id: u64) -> Result<Option<PathBuf>> {
        let x = {
            let mut shelf = self.shelf.lock();
            let i = shelf.iter().position(|x| x.opened == id).with_context(|| format!("no project with the id {id} is open beside this one"))?;
            shelf.remove(i)
        };
        let kept = x.hist.file.own.clone().filter(|_| x.hist.pending.is_some() || x.hist.changed());
        x.hist.past.end();
        drop(x);
        Ok(kept)
    }
    /// All that is in no file is kept elsewhere, as it is now.
    pub fn is_kept(&self) -> bool {
        self.kept(&self.hist.lock())
    }
    fn kept(&self, h: &Hist) -> bool {
        let rev = self.revision();
        h.file.safe >= rev || h.file.own_at == rev && h.file.own.as_ref().is_some_and(|f| f.is_file())
    }
    /// Those beside that hold work that is in no file.
    pub fn unsaved_beside(&self) -> Vec<OpenProject> {
        self.shelf.lock().iter().map(|x| told(&x.hist, x.opened, false)).filter(|x| x.unsaved).collect()
    }
    pub(super) fn shared_beside(&self) -> Vec<Arc<shared::Shared>> {
        self.shelf.lock().iter().filter_map(|x| x.hist.file.shared.clone()).collect()
    }
    /// Their files are still open here.
    pub(super) fn beat_beside(&self) {
        for x in self.shelf.lock().iter_mut().filter(|x| !x.hist.file.path.is_empty()) {
            let path = PathBuf::from(&x.hist.file.path);
            if let Some(h) = x.lock.beat(&path) {
                x.other = true;
                logw!("document", "{} was taken over by {h}", path.display());
            }
        }
    }
    // ---------------------------------------------------------------- looked at
    /// It was opened to be looked at: edits are refused, its file is not written.
    pub fn reading(&self) -> bool {
        self.hist.lock().file.reading
    }
    /// The key that its file is written with from the next save on; None: none.
    pub fn set_sealed(&self, key: Option<&str>) -> Result<()> {
        let (p, rev) = {
            let mut h = self.hist.lock();
            h.may_change()?;
            ensure!(!h.file.path.is_empty(), "the project has no file yet: save it first");
            h.file.sealed = key.map(Into::into);
            let p = h.restamp();
            self.cur.store(p.clone());
            (p, self.session_changed())
        };
        self.notify(&p, rev);
        Ok(())
    }
    /// The name of the key.
    pub fn sealed(&self) -> Option<Arc<str>> {
        self.hist.lock().file.sealed.clone()
    }
    // ---------------------------------------------------------------- back to what is saved
    /// The state that its file holds, as a step of the history: `true` when it went there, `false` when it was there. Refused when the history does not know it
    /// (then the file is read again).
    pub fn revert_to_saved(&self, expect: Option<u64>) -> Result<bool> {
        {
            let h = self.hist.lock();
            h.may_change()?;
            ensure!(!h.file.path.is_empty(), "the project was never saved: there is nothing to go back to");
            // (with the jobs that it has when somebody goes there)
            let at = h.v.iter().position(|e| e.serial == h.base).and_then(|n| Some(h.with_jobs(h.v[n].version, h.v[n].p.as_ref()?)));
            ensure!(h.pending.is_none() && at.as_ref().zip(h.saved.as_ref()).is_some_and(|(p, s)| !differs(p, s)), "the state that was saved is not in the history");
        }
        self.go(expect, true, |h| h.v.iter().position(|e| e.serial == h.base).filter(|n| *n != h.pos))
    }
}
