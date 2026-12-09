//! Jobs that come into the render queue by no step of the history: undo takes back what was edited last and leaves them in the queue. They are part of the project as
//! every other job is (saved with it, shared, changed and removed by steps); the states of the history from before they came have them as well.
use super::*;
use crate::queue::Came;

impl Hist {
    fn misses_jobs(&self, version: u64, p: &Project) -> bool {
        self.came.iter().any(|(at, c)| *at > version && c.is_missing(p))
    }
    /// A state of the history, the one that `version` names, with the jobs that came since it was made.
    pub(super) fn with_jobs(&self, version: u64, p: &ProjectRef) -> ProjectRef {
        if !self.misses_jobs(version, p) {
            return p.clone();
        }
        let mut x = Project::clone(p);
        self.came.iter().filter(|c| c.0 > version).for_each(|c| _ = c.1.put(&mut x));
        Arc::new(x)
    }
    /// The same of a step whose state is in the window, to be looked at; None: it is not there.
    pub(super) fn looked_at(&mut self, n: usize) -> Option<ProjectRef> {
        let (version, p) = (self.v[n].version, self.v[n].p.clone()?);
        if !self.misses_jobs(version, &p) {
            return Some(p);
        }
        // (the same object as long as somebody looks at it)
        let known = self.looked.iter().position(|l| l.0 == version);
        let q = self.with_jobs(version, known.map_or(&p, |i| &self.looked[i].1));
        match known {
            Some(i) => self.looked[i].1 = q.clone(),
            None => self.keep_looked(version, &q),
        }
        Some(q)
    }
    pub(super) fn keep_looked(&mut self, version: u64, p: &ProjectRef) {
        self.looked.push_back((version, p.clone()));
        while self.looked.len() > 2 {
            self.looked.pop_front();
        }
    }
    /// The same of a step that somebody goes to: its state is that one from now on, and another than the one that is kept of it elsewhere.
    pub(super) fn jobs_come(&mut self, n: usize) {
        let version = self.v[n].version;
        let Some(p) = self.v[n].p.clone().filter(|_| self.came.last().is_some_and(|c| c.0 > version)) else { return };
        let q = self.with_jobs(version, &p);
        self.put_jobs(n, q, SERIAL.fetch_add(1, Ordering::Relaxed))
    }
    fn put_jobs(&mut self, n: usize, p: ProjectRef, version: u64) {
        if n == 0 {
            self.begun = self.begun.take().or_else(|| self.v[0].p.clone())
        }
        let more = self.v[n].p.as_ref().map_or(0, |was| unshared(&p, was));
        let e = &mut self.v[n];
        (e.p, e.away, e.stays, e.version, e.cost) = (Some(p), None, false, version, e.cost + more);
        self.held(more as isize)
    }
    /// How many of them the file does not hold.
    pub(super) fn jobs_unsaved(&self) -> usize {
        self.came.iter().filter(|c| self.saved.as_ref().is_none_or(|s| c.1.is_missing(s))).count()
    }
}
impl Document {
    /// `f` puts jobs into the queue, and whatever else it does to the project is not done: no step. What was undone can still be redone, undo takes back the step that it
    /// would have taken back before, and the jobs stay through both. There is something to save. Otherwise as `edit_in`.
    pub fn queue_in<R>(&self, opened: Option<u64>, expect: Option<u64>, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<(R, u64)> {
        let (r, p, rev) = {
            let mut h = self.hist.lock();
            if opened.is_some_and(|o| o != self.opened()) {
                return Err(Elsewhere { now: Elsewhere::which(h.cur()) }.into());
            }
            let cur = self.revision();
            if let Some(e) = expect.filter(|e| *e != cur) {
                bail!("project changed: expected revision {e} but it is {cur}. Re-read the state (timeline_get / project_get) and retry.")
            }
            h.may_change()?;
            let base = h.cur().clone();
            let mut made = (*base).clone();
            let start = h.start(&base, &mut made);
            let r = f(&mut made)?;
            let mut draft = Project { queue: made.queue, next_id: made.next_id, lane: made.lane, origins: made.origins, ..(*base).clone() };
            crate::own_spaces::settle(&mut draft);
            crate::by_ai::note(&base, &mut draft);
            crate::went::note_rest(&base, &mut draft);
            h.file.stamp_edit(&base, &mut draft);
            h.finish(&base, &mut draft, &start, false);
            let new: Vec<RenderJob> = draft.queue.iter().filter(|j| base.queue.iter().all(|b| b.id != j.id)).cloned().collect();
            if new.is_empty() {
                return Ok((r, cur));
            }
            let errs = crate::validate::validate_edit(&base, &draft);
            ensure!(errs.is_empty(), "the job would break the project: {}", errs.join("; "));
            in_range(&base, &draft)?;
            crate::fence::check(&base, &draft)?;
            crate::decisions::check(&base, &draft)?;
            self.guarded(&h, &base, &draft)?;
            let p = Arc::new(draft);
            let names = new.iter().map(|j| format!("job:{}", j.id)).collect::<Vec<_>>().join(", ");
            let rev = life::commit(|| {
                h.gave(&base, &p, &start);
                h.touched(&actor());
                // (a gesture ends as with every edit from elsewhere, and what it did is kept)
                h.drag = None;
                let at = SERIAL.fetch_add(1, Ordering::Relaxed);
                h.came.extend(new.into_iter().map(|job| (at, Came { job, origins: p.origins.clone() })));
                let pos = h.pos;
                h.put_jobs(pos, p.clone(), at);
                h.mark();
                self.cur.store(p.clone());
                self.bump()
            })?;
            life::did(|| format!("{names} in the queue"));
            (r, p, rev)
        };
        self.notify(&p, rev);
        Ok((r, rev))
    }
    /// The first state of the history as it was before such jobs came into it.
    pub fn begun(&self) -> Option<ProjectRef> {
        let first = { let h = self.hist.lock(); h.begun.clone().or_else(|| h.v[0].p.clone()) };
        first.or_else(|| self.state(0))
    }
    /// The jobs that came by no step since the project was opened, in their order.
    pub fn came(&self) -> Vec<Came> {
        self.hist.lock().came.iter().map(|c| c.1.clone()).collect()
    }
}
