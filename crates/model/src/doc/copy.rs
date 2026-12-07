//! A copy of a project to look at and to practise on (a replay): in memory and nowhere else. It has the name and the place of the film, so that what belongs to the
//! film is found, and it is never written: not saved, not autosaved, no lock, no state of it kept, no step of it put on the disk.
use super::*;

pub const NOT_WRITTEN: &str = "this is a copy of the project to look at and to practise on; it is not saved anywhere";

impl Document {
    pub fn copy(p: &Project) -> Document {
        let d = Document::new(p.clone());
        d.copy.store(true, Ordering::Release);
        d.hist.lock().past.set_limits(UndoLimits { window: usize::MAX / 8, ..Default::default() });
        d
    }
    pub fn is_copy(&self) -> bool {
        self.copy.load(Ordering::Acquire)
    }
    /// Another state takes the place of the one that a copy shows: no step, and what was practised on it is gone. Nothing of a document that is no copy.
    pub fn show(&self, p: &Project) {
        if !self.is_copy() {
            return;
        }
        let (p, rev, before) = {
            let mut h = self.hist.lock();
            let (begun, p) = Hist::begin(p.clone(), true, false, NEW, h.past.limits());
            let before = std::mem::replace(&mut *h, begun);
            self.past.store(h.past.clone());
            self.cur.store(p.clone());
            (p, self.bump(), before)
        };
        drop(before);
        self.notify(&p, rev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A copy is written nowhere: not by a save, not by itself, not at the end.
    #[test]
    fn a_copy_is_never_written() {
        let dir = std::env::temp_dir().join(format!("pn-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let film = dir.join("film.pounce");
        let own = Document::default();
        own.edit("a", "", |p| {
            p.notes = "the person's".into();
            Ok(())
        })
        .unwrap();
        own.save(Some(&film)).unwrap();
        let bytes = std::fs::read(&film).unwrap();
        let c = Arc::new(Document::copy(&own.snapshot()));
        assert!(c.is_copy() && !own.is_copy());
        c.edit("b", "", |p| {
            p.notes = "practised".into();
            Ok(())
        })
        .unwrap();
        assert!(!c.dirty(), "nobody is asked to save it");
        for r in [c.save(None), c.save_by_itself(), c.save_over(None), c.save(Some(&dir.join("other.pounce")))] {
            assert!(r.unwrap_err().to_string().contains("not saved anywhere"));
        }
        assert!(c.autosave().unwrap().is_none() && c.autosave_at_end(Duration::from_secs(20)).unwrap().is_none());
        assert_eq!(std::fs::read(&film).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(&dir).unwrap().filter(|f| f.as_ref().unwrap().file_name() == "other.pounce").count(), 0);
        // another state, as it is; not of what is no copy
        let (n, opened) = (own.history().len(), c.opened());
        c.show(&own.snapshot());
        assert!(c.snapshot().notes == "the person's" && c.history().len() == 1 && c.opened() == opened);
        own.show(&Project::default());
        assert!(own.snapshot().notes == "the person's" && own.history().len() == n);
        // steps of somebody else that were undone in it are not kept either
        acting_as("agent:x", || c.edit("c", "", |p| { p.notes = "c".into(); Ok(()) })).unwrap();
        c.undo();
        acting_as("person", || c.edit("d", "", |p| { p.notes = "d".into(); Ok(()) })).unwrap();
        assert!(kept_undone().is_empty());
        let _ = std::fs::remove_file(&film);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
