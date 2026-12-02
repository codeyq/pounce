//! Keeps on disk what is not in the project's file (core-autosave: within a second of every edit). A thread of its own that waits for nothing
//! else: it is woken by the edit, its class is above all work that can wait, and the disk of the project is not asked for anything.
use crate::doc::Document;
use crate::lock;
use crate::model::ProjectRef;
use parking_lot::{Condvar, Mutex};
use pn_base::sys::{self, Qos};
use pn_base::*;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// The class of the thread. Not of those that make pictures and sound (`UserInteractive`): they never wait for it.
pub const CLASS: Qos = Qos::UserInitiated;
/// So long no further edit, and it is written.
const REST: Duration = Duration::from_millis(100);
/// Edit upon edit: it is written all the same. Also the least time from one write to the next.
const LIMIT: Duration = Duration::from_millis(250);
/// A write takes at most this part of the time, so that a large project is not written all the time: of the processor time that it needed
/// (waiting for a busy disk is no reason to wait longer). As long as every edit is on disk within `WITHIN` of it.
const PART: u32 = 10;
/// core-autosave: a second, less what the system may take to wake the thread and to move the bytes.
const WITHIN: Duration = Duration::from_millis(850);
/// After one that failed.
const AGAIN: Duration = Duration::from_secs(1);
/// How long the end of a process waits for the last one: what a write can take. A disk that does not answer holds up nothing.
pub const A_WRITE: Duration = Duration::from_secs(10);

/// When what was changed is written. Times are counted from anywhere.
#[derive(Default)]
struct Pace {
    /// The first and the last edit that are not on disk.
    first: Option<Duration>,
    last: Duration,
    /// Not before.
    next: Duration,
}
impl Pace {
    fn changed(&mut self, now: Duration) {
        self.changed_since(now, now)
    }
    /// Found now; it may have been then.
    fn changed_since(&mut self, then: Duration, now: Duration) {
        self.first.get_or_insert(then);
        self.last = now;
    }
    fn due(&self) -> Option<Duration> {
        self.first.map(|f| (self.last + REST).min(f + LIMIT).max(self.next))
    }
    /// A write begins: what comes from now on is for the next one.
    fn begin(&mut self, now: Duration) {
        (self.first, self.next) = (None, now + LIMIT);
    }
    /// It needed so much.
    fn ended(&mut self, begun: Duration, work: Duration) {
        // (what was edited just after it began waits for the next one, and for what that one takes)
        self.next = begun + LIMIT.max((work * PART).min(WITHIN.saturating_sub(work)))
    }
    /// Nothing is on disk: tried again.
    fn failed(&mut self, now: Duration) {
        self.changed(now);
        self.next = now + AGAIN
    }
}
/// What the thread has of the world; tests have one without a clock.
trait World {
    fn now(&self) -> Duration;
    /// Processor time of this thread so far.
    fn worked(&self) -> Duration;
    /// Until then or until something is changed; None = only that. False = that was all.
    fn wait(&self, at: Option<Duration>) -> bool;
}
/// Rung by every change. It stays rung until it is heard: what changes while a state is written is not missed. (A parked thread would lose it
/// to whatever the write waits for.)
#[derive(Default)]
struct Bell {
    rung: Mutex<bool>,
    cv: Condvar,
}
impl Bell {
    fn ring(&self) {
        *self.rung.lock() = true;
        self.cv.notify_one();
    }
}
struct Here {
    began: Instant,
    bell: Arc<Bell>,
}
impl World for Here {
    fn now(&self) -> Duration {
        self.began.elapsed()
    }
    fn worked(&self) -> Duration {
        sys::thread_cpu()
    }
    fn wait(&self, at: Option<Duration>) -> bool {
        let mut rung = self.bell.rung.lock();
        if !*rung {
            match at {
                Some(t) => _ = self.bell.cv.wait_until(&mut rung, self.began + t),
                None => self.bell.cv.wait(&mut rung),
            }
        }
        *rung = false;
        true
    }
}
/// Writes the state that it is given. What it writes is nobody's any more: the document goes on meanwhile.
type Write<'a> = dyn FnMut(&Document, &ProjectRef) -> Result<()> + 'a;
/// Until the document is gone.
fn run(doc: Weak<Document>, w: &dyn World, write: &mut Write<'_>) {
    let (mut pace, mut seen, mut done) = (Pace::default(), u64::MAX, None::<ProjectRef>);
    while let Some(d) = doc.upgrade() {
        let (rev, now) = (d.changes(), w.now());
        if rev != seen {
            seen = rev;
            pace.changed(now);
        }
        if pace.due().is_some_and(|at| at <= now) {
            let drag = d.gesture_base();
            let open = drag.is_some();
            // a drag is no edit before it has ended
            let p = drag.unwrap_or_else(|| d.snapshot());
            pace.begin(now);
            if done.as_ref().is_none_or(|o| !Arc::ptr_eq(o, &p)) {
                let work = w.worked();
                match write(&d, &p) {
                    Ok(()) => {
                        done = Some(p);
                        pace.ended(now, w.worked().saturating_sub(work));
                        if d.set_unkept(None) {
                            logi!("document", "unsaved work is kept again");
                        }
                    }
                    Err(e) => {
                        let e = format!("{e:#}");
                        if d.set_unkept(Some(e.clone())) {
                            logw!("document", "unsaved work cannot be kept: {e}");
                        }
                        pace.failed(w.now());
                    }
                }
                // what was changed while it was written may have been so at its beginning
                let rev = d.changes();
                if rev != seen {
                    seen = rev;
                    pace.changed_since(now, w.now());
                }
            }
            if open {
                pace.changed(w.now());
            }
        }
        let at = pace.due();
        drop(d);
        if !w.wait(at) {
            break;
        }
    }
}
/// The last write. Nobody has the project open on account of this any more when it is answered: whoever waited may close it next, and what was kept is
/// then work that is told of.
fn last(doc: Arc<Document>, answer: impl FnOnce(Result<Option<PathBuf>>)) {
    let r = doc.autosave_kept();
    drop(doc);
    answer(r)
}
/// Held by the document: wakes the thread when it is gone.
struct Rope(Arc<Bell>);
impl Drop for Rope {
    fn drop(&mut self) {
        self.0.ring()
    }
}
impl Document {
    /// Calls `write` after every change, from a thread of its own, as long as the document lives: a quarter of a second after the first edit
    /// that is not written at the latest, with the newest state.
    pub fn keep(self: &Arc<Self>, mut write: impl FnMut(&Document, &ProjectRef) -> Result<()> + Send + 'static) {
        let me = Arc::downgrade(self);
        let bell: Arc<Bell> = Arc::default();
        let rope = Rope(bell.clone());
        self.listen(move |_, _| rope.0.ring());
        sys::spawn("pounce.autosave", CLASS, move || run(me, &Here { began: Instant::now(), bell }, &mut write));
    }
    /// Keeps unsaved work on disk. For sessions without a window (the application has a journal of its own).
    pub fn keep_safe(self: &Arc<Self>) {
        self.keep(|d, _| d.autosave_kept().map(drop));
        // the disk of the project may take its time, so nobody waits for this
        let me = Arc::downgrade(self);
        sys::spawn("pounce.lock", Qos::Utility, move || {
            loop {
                std::thread::sleep(lock::BEAT);
                let Some(d) = me.upgrade() else { break };
                if let Some(h) = d.beat() {
                    logw!("document", "the project was taken over by {h}");
                }
            }
        });
    }
    /// The last autosave before the process ends. Waits for it, but no longer than a write can take.
    pub fn autosave_at_end(self: &Arc<Self>, limit: Duration) -> Result<Option<PathBuf>> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let me = self.clone();
        sys::spawn("pounce.autosave", CLASS, move || last(me, |r| _ = tx.send(r)));
        rx.recv_timeout(limit)
            .unwrap_or_else(|_| Err(anyhow!("the disk of {} did not answer for {} s", support_dir().display(), limit.as_secs())))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::sync::mpsc::{Receiver, channel};

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    /// Far longer than anything takes on the slowest machine: nothing here is a measurement.
    const EVER: Duration = Duration::from_secs(60);
    fn edit(d: &Document, n: u64) {
        d.edit("x", "", |p| {
            p.notes = n.to_string();
            Ok(())
        })
        .unwrap()
    }
    type Does = Box<dyn FnOnce(&Document)>;
    /// A world whose time is what is said: what happens in it, and when.
    struct Said {
        doc: Arc<Document>,
        now: Cell<Duration>,
        worked: Cell<Duration>,
        script: RefCell<VecDeque<(Duration, Does)>>,
        end: Duration,
    }
    impl World for Said {
        fn now(&self) -> Duration {
            self.now.get()
        }
        fn worked(&self) -> Duration {
            self.worked.get()
        }
        fn wait(&self, at: Option<Duration>) -> bool {
            let next = self.script.borrow().front().map(|s| s.0);
            let t = [at, next].into_iter().flatten().min().unwrap_or(self.end).max(self.now.get());
            self.now.set(t.min(self.end));
            if next.is_some_and(|n| n <= t) {
                let (_, f) = self.script.borrow_mut().pop_front().unwrap();
                f(&self.doc);
            }
            t < self.end
        }
    }
    /// Runs the thread's loop over a script; every write takes `wall` and `work`, and fails while `fails` says so. (begun, state, worked).
    fn play(
        script: Vec<(Duration, Does)>,
        end: Duration,
        wall: Duration,
        work: Duration,
        fails: impl Fn(Duration) -> bool,
    ) -> (Arc<Document>, Vec<(Duration, String)>) {
        let doc = Arc::new(Document::default());
        let w = Said { doc: doc.clone(), now: Cell::default(), worked: Cell::default(), script: RefCell::new(script.into()), end };
        let out = RefCell::new(vec![]);
        {
            let mut write = |_: &Document, p: &ProjectRef| {
                let t = w.now.get();
                (w.now.set(t + wall), w.worked.set(w.worked.get() + work));
                // (the document goes on meanwhile)
                while w.script.borrow().front().is_some_and(|s| s.0 <= t + wall) {
                    let (_, f) = w.script.borrow_mut().pop_front().unwrap();
                    f(&doc);
                }
                ensure!(!fails(t), "the disk is full");
                out.borrow_mut().push((t, p.notes.clone()));
                Ok(())
            };
            run(Arc::downgrade(&doc), &w, &mut write);
        }
        (doc, out.into_inner())
    }
    fn edits(from: u64, to: u64, every: u64) -> Vec<(Duration, Does)> {
        (from..to).step_by(every as usize).map(|t| (ms(t), Box::new(move |d: &Document| edit(d, t)) as Does)).collect()
    }
    const NONE: fn(Duration) -> bool = |_| false;

    #[test]
    fn one_edit_is_written_a_moment_later() {
        let (_, v) = play(edits(1000, 1001, 10), ms(5000), ms(5), ms(1), NONE);
        // (the empty document that it begins with first)
        let v: Vec<_> = v.into_iter().filter(|x| !x.1.is_empty()).collect();
        assert_eq!(v, [(ms(1000) + REST, "1000".to_string())]);
    }
    #[test]
    fn edit_upon_edit_is_written_all_the_same() {
        // no rest of 100 ms in three seconds
        let (_, v) = play(edits(1000, 4000, 10), ms(9000), ms(5), ms(1), NONE);
        let v: Vec<_> = v.into_iter().filter(|x| !x.1.is_empty()).collect();
        assert!(v[0].0 <= ms(1000) + LIMIT, "{v:?}");
        assert!(v.windows(2).all(|w| w[1].0 - w[0].0 >= LIMIT && w[1].0 - w[0].0 <= LIMIT * 2), "{v:?}");
        assert!(v.len() >= 6 && v.last().unwrap().1 == "3990", "{v:?}");
    }
    #[test]
    fn a_large_project_is_not_written_all_the_time() {
        for (work, apart) in [(ms(20), LIMIT), (ms(40), ms(400)), (ms(70), ms(700)), (ms(100), ms(750)), (ms(300), ms(550))] {
            let (_, v) = play(edits(1000, 9000, 10), ms(20_000), work, work, NONE);
            let v: Vec<_> = v.into_iter().filter(|x| !x.1.is_empty()).collect();
            assert!(v.windows(2).all(|w| w[1].0 - w[0].0 >= apart), "{work:?}: {v:?}");
            assert_eq!(v.last().unwrap().1, "8990", "the last state");
        }
    }
    /// core-autosave: every edit is on disk a second after it, also of a project that takes long to write, whatever comes before and after it.
    #[test]
    fn every_edit_is_kept_within_a_second() {
        for work in [1, 40, 80, 100, 150, 200, 300, 400].map(ms) {
            for (every, from) in [(10, 1000), (170, 1003), (700, 1011), (1300, 1007)] {
                let (_, v) = play(edits(from, 9000, every), ms(20_000), work, work, NONE);
                for t in (from..9000).step_by(every as usize) {
                    // (the state that has it is the one of the last edit before that write began)
                    let (begun, _) = v.iter().find(|x| x.1.parse::<u64>().is_ok_and(|n| n >= t)).unwrap_or_else(|| panic!("{work:?}: {t} was never written"));
                    assert!(*begun + work <= ms(t) + ms(1000), "{work:?}, an edit every {every} ms: that of {t} was on disk at {:?}", *begun + work);
                }
            }
        }
    }
    #[test]
    fn waiting_for_a_busy_disk_is_no_work() {
        let (_, v) = play(edits(1000, 6000, 10), ms(20_000), ms(1500), ms(1), NONE);
        let v: Vec<_> = v.into_iter().filter(|x| !x.1.is_empty()).collect();
        assert!(v.windows(2).all(|w| w[1].0 - w[0].0 <= ms(1500) + LIMIT), "{v:?}");
        assert_eq!(v.last().unwrap().1, "5990");
    }
    #[test]
    fn what_fails_is_said_once_and_tried_again() {
        let (doc, v) = play(edits(1000, 1001, 10), ms(7000), ms(5), ms(1), |t| t < ms(6000) && t >= ms(1000));
        assert_eq!(v.last().map(|x| x.1.as_str()), Some("1000"), "{v:?}");
        assert!(doc.unkept().is_none() && doc.unkept_news().is_none());
        let tries = Cell::new(0);
        let (doc, v) = play(edits(1000, 1300, 100), ms(7000), ms(5), ms(1), |t| {
            tries.set(tries.get() + (t >= ms(1000)) as u32);
            t >= ms(1000)
        });
        assert!(v.iter().all(|x| x.1.is_empty()), "{v:?}");
        assert!((4..=6).contains(&tries.get()), "again every second: {}", tries.get());
        assert_eq!(doc.unkept_news().as_deref(), Some("the disk is full"));
        assert!(doc.unkept_news().is_none() && doc.unkept().is_some(), "once");
    }
    /// A drag is an edit when it has ended; what was edited before it is not held back by it.
    #[test]
    fn a_drag_holds_nothing_back() {
        let mut s: Vec<(Duration, Does)> = edits(1000, 1001, 10);
        s.push((ms(1010), Box::new(|d| d.gesture_begin("drag"))));
        // and rests a second before it ends
        for t in (1020..4000).step_by(20) {
            let move_to = move |d: &Document| {
                d.gesture(|p| {
                    p.notes = format!("drag {t}");
                    Ok(())
                })
                .unwrap()
            };
            s.push((ms(t), Box::new(move_to)));
        }
        s.push((ms(5000), Box::new(|d| d.gesture_commit())));
        let (_, v) = play(s, ms(9000), ms(5), ms(1), NONE);
        let v: Vec<_> = v.into_iter().filter(|x| !x.1.is_empty()).collect();
        assert!(v.len() == 2 && v[0].0 <= ms(1000) + LIMIT && v[0].1 == "1000", "{v:?}");
        assert!(v[1].0 <= ms(5000) + LIMIT * 2 && v[1].1 == "drag 3980", "{v:?}");
    }
    fn kept(d: &Arc<Document>) -> Receiver<(String, Qos)> {
        let (tx, rx) = channel();
        d.keep(move |_, p| {
            tx.send((p.notes.clone(), sys::thread_qos())).unwrap();
            Ok(())
        });
        rx
    }
    /// The thread has the class of what protects work, and the edit wakes it: it sleeps without an end.
    #[test]
    fn the_thread_is_woken_by_the_edit() {
        let d = Arc::new(Document::default());
        let rx = kept(&d);
        for n in 1..=5 {
            edit(&d, n);
            loop {
                let (state, class) = rx.recv_timeout(EVER).unwrap_or_else(|_| panic!("edit {n} was not written"));
                assert_eq!(class, Qos::UserInitiated);
                if state == n.to_string() {
                    break;
                }
            }
        }
        // it is gone with the document, and what it holds
        drop(d);
        assert_eq!(rx.recv_timeout(EVER), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }
    /// The document goes on while its state is written: nothing of it is locked.
    #[test]
    fn an_edit_goes_on_while_it_is_written() {
        let d = Arc::new(Document::default());
        let (began, begins) = channel();
        let (go, goes) = channel::<()>();
        d.keep(move |_, p| {
            let _ = began.send(p.notes.clone());
            let _ = goes.recv_timeout(EVER);
            Ok(())
        });
        edit(&d, 1);
        while begins.recv_timeout(EVER).unwrap() != "1" {
            go.send(()).unwrap();
        }
        let (tx, rx) = channel();
        let other = d.clone();
        std::thread::spawn(move || {
            edit(&other, 2);
            let x = (other.dirty(), other.undo(), other.redo(), other.snapshot().notes.clone());
            tx.send(x).unwrap();
        });
        assert_eq!(rx.recv_timeout(EVER).expect("held up by the write"), (true, true, true, "2".into()));
        (0..9).for_each(|_| _ = go.send(()));
        // and what came meanwhile is written after it
        while begins.recv_timeout(EVER).unwrap() != "2" {}
    }
    #[test]
    fn a_disk_that_does_not_answer_holds_up_nothing() {
        let _home = Home::new();
        let d = Arc::new(Document::default());
        edit(&d, 1);
        let hung = d.keeping.lock();
        let (tx, rx) = channel();
        let me = d.clone();
        sys::spawn("test", CLASS, move || tx.send(me.autosave_at_end(ms(1)).unwrap_err().to_string()).unwrap());
        let e = rx.recv_timeout(EVER).expect("the end of the process waits for a disk that does not answer");
        assert!(e.contains("did not answer"), "{e}");
        drop(hung);
        assert!(d.autosave_at_end(EVER).unwrap().is_some());
    }
    /// A full disk: the file that is there stays, and the next write that works takes its place.
    #[test]
    fn a_full_disk_keeps_what_is_there() {
        let _home = Home::new();
        let d = Document::default();
        edit(&d, 1);
        let f = d.autosave_kept().unwrap().unwrap();
        let one = std::fs::read(&f).unwrap();
        pn_base::output::simulate_full(f.parent().unwrap(), Some(10));
        edit(&d, 2);
        assert!(d.autosave_kept().is_err());
        assert_eq!(std::fs::read(&f).unwrap(), one);
        pn_base::output::simulate_full(f.parent().unwrap(), None);
        assert_eq!(d.autosave_kept().unwrap().unwrap(), f);
        let two = crate::serialize::load_project(&f).unwrap();
        assert!(two.notes == "2" && std::fs::read_dir(f.parent().unwrap()).unwrap().count() == 1);
    }
    #[test]
    fn the_pace_is_what_the_definition_wants() {
        // core-autosave: a second, with room for the write itself
        assert!(LIMIT <= ms(250) && REST < LIMIT && LIMIT + LIMIT < WITHIN && WITHIN < ms(1000) && CLASS == Qos::UserInitiated);
        assert!(Project::default().notes.is_empty());
    }
    /// Whoever waits for the last write closes the project as soon as it is answered, whichever of the two threads is faster.
    #[test]
    fn who_has_the_answer_may_close() {
        let _home = Home::new();
        let d = Arc::new(Document::new(Project { name: "end".into(), ..Default::default() }));
        edit(&d, 1);
        let me = d.clone();
        let mut open = None;
        last(me, |r| {
            let f = r.unwrap().unwrap();
            drop(d);
            open = Some(crate::unsaved::read(&f).unwrap().open)
        });
        assert_eq!(open, Some(None));
    }
}
