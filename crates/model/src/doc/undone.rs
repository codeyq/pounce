//! Steps that were undone and are another's than whoever drops them: a step of one's own after undo, a jump, a revert, a restore or a recovery; what others
//! saved coming in; another project in the place of this one. Their furthest state is kept first, among the states of the film (where the project has no file,
//! as work in no file), and it is said: to whoever made the step (`kept_undone`), and once to the window (`Document::undone_news`).
use super::*;
use std::cell::RefCell;

/// What was kept of steps that were undone.
#[derive(Clone, Debug, PartialEq)]
pub struct Undone {
    /// A state among those of the film (`project op=versions`), or, where the project has no file, work in no file (`project op=recover`).
    pub path: PathBuf,
    /// It is a state of the film.
    pub film: bool,
    /// The film: that of the project in which they were made (empty without one).
    pub of: PathBuf,
    /// Whose they were, in the order of their steps: "person", "agent:…", "cli", "" (somebody in an earlier session).
    pub who: Vec<String>,
    /// The names of their steps, in their order.
    pub steps: Vec<String>,
}
thread_local! { static KEPT: RefCell<Vec<Undone>> = const { RefCell::new(vec![]) }; }
/// What the steps of this thread have kept since it was asked last.
pub fn kept_undone() -> Vec<Undone> {
    KEPT.with(|k| std::mem::take(&mut *k.borrow_mut()))
}
impl Hist {
    /// Of the steps that were undone and that a step drops: who else than `me` made them (what others saved and came in is in the film).
    fn undone_of_others(&self, me: &str) -> Vec<String> {
        let mut who: Vec<String> = vec![];
        for e in self.v.iter().skip(self.pos + 1).filter(|e| e.actor != me && e.actor != OTHERS) {
            if !who.contains(&e.actor) {
                who.push(e.actor.clone())
            }
        }
        who
    }
}
impl Document {
    /// Before a step of the history drops what was undone: where others than who makes it have steps among it, the furthest state that can be read is kept
    /// first. What cannot be kept is not dropped: the step is not made.
    pub(super) fn keep_undone_in(&self, h: &mut Hist) -> Result<()> {
        if h.pos + 1 >= h.v.len() || self.is_copy() {
            return Ok(());
        }
        let me = actor();
        let who = h.undone_of_others(&me);
        if who.is_empty() {
            return Ok(());
        }
        let steps: Vec<String> = h.v[h.pos + 1..].iter().filter(|e| e.actor != me && e.actor != OTHERS).map(|e| e.label.clone()).collect();
        // (a state that was put on the disk is read back; what cannot be read is lost already, and the one before it is kept)
        let mut state = None;
        for i in (h.pos + 1..h.v.len()).rev() {
            if let Some(p) = &h.v[i].p {
                state = Some(p.clone());
                break;
            }
            if let Some(p) = h.v[i].away.as_ref().and_then(|a| h.past.unpack(a).ok()) {
                state = Some(p);
                break;
            }
        }
        let Some(p) = state else { return Ok(()) };
        let names = who.iter().map(|w| whose(w)).collect::<Vec<_>>().join(", ");
        let film = !h.file.path.is_empty();
        let path = if film {
            shared::keep_of(&h.file.path, &h.file.uuid, h.file.sealed.clone(), &p)
        } else {
            // (work in no file of its own, beside that of this opening: nothing writes over it)
            let mut u = self.state_of(h);
            let serial = h.v.last().map_or(0, |e| e.serial);
            (u.p, u.own, u.edits) = (p, None, steps.len() as u64);
            u.opening = format!("{}-undone-{serial:x}", u.opening);
            u.who = who.iter().filter(|w| !w.is_empty()).cloned().collect();
            Self::prepare_of(u, None).and_then(Kept::commit)
        }
        .with_context(|| {
            format!("the steps of {names} that were undone could not be kept: nothing was changed. history(op=redo) brings them back")
        })?;
        let k = Undone { path, film, of: PathBuf::from(&h.file.path), who, steps };
        KEPT.with(|x| x.borrow_mut().push(k.clone()));
        *self.undone.lock() = Some(k);
        Ok(())
    }
    /// The same before another project takes the place of this one: `kept_undone` says it.
    pub fn keep_undone(&self) -> Result<()> {
        let mut h = self.hist.lock();
        self.keep_undone_in(&mut h)
    }
    /// What was kept last, said once: for the window.
    pub fn undone_news(&self) -> Option<Undone> {
        self.undone.lock().take()
    }
}
/// Whose a step is, in words.
pub fn whose(actor: &str) -> String {
    match actor {
        "person" => "the person".into(),
        "cli" => "the command line".into(),
        "" => "somebody in an earlier session".into(),
        x => x.into(),
    }
}
