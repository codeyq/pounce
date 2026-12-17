//! The project on disk (7.8, 7.10): open, save, continuous saving, restore points, recovery after a crash. One thread does everything that
//! touches the disk, but for the journal, which waits for nobody; the interface asks and reads the state, and never waits.
mod journal;
use journal::Journal;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::steps::Steps;
use pn_commands::versions::{modified, unix_now};
use pn_commands::{App, Ctx, versions};
use pn_model::unsaved::{self, Work};
use pn_model::{Document, Project, ProjectRef, Unsaved, guard, lock, serialize};
use pn_ui::prelude::Waker;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// "14:32" today, "11-24 14:32" on other days.
pub fn clock(unix: u64) -> String {
    let (t, now) = (sys::local_time(unix as i64), sys::local_time(unix_now() as i64));
    if t.get(..10) == now.get(..10) { t.get(11..16).unwrap_or("").into() } else { pn_ui::i18n::written(t.get(5..16).unwrap_or("")) }
}

/// What happened on disk, for the interface.
#[derive(Clone, Debug, PartialEq)]
pub enum FileEvent {
    Opened(PathBuf),
    /// Made by a newer version: what would be lost when it is opened for editing (G-58).
    Newer {
        path: PathBuf,
        lost: Vec<String>,
    },
    /// `older`: what else there is of a file that is damaged.
    OpenFailed {
        path: PathBuf,
        reason: String,
        older: Vec<versions::Point>,
    },
    /// `explicit`: the user asked.
    Saved {
        path: PathBuf,
        explicit: bool,
    },
    SaveFailed {
        path: PathBuf,
        reason: String,
    },
    /// The file was renamed or moved while it was open: this is the project now.
    Moved(PathBuf),
    /// The state of the last session is back; seconds since 1970 of the last change.
    Restored(u64),
    Archived(PathBuf),
    ArchiveFailed(String),
    /// Neither in its file nor in the journal: why. Said once.
    Unkept(String),
    /// A restore point was kept, or why not.
    Kept(std::result::Result<(), String>),
    /// The project before this one was written before it was left.
    Left {
        name: String,
    },
    /// An empty project took its place.
    Begun,
    Closed,
    /// The project is open somewhere else: nothing is written here.
    Locked(String),
    /// It was taken over from there.
    TakenOver,
    /// There is work on the project that was opened and is in no file.
    Unsaved(Vec<Work>),
    /// What was opened is kept by Pounce (a backup, a thing in Removed): a copy of it is open, without a file. Of which film it is.
    Copied(String),
    /// What was saved was not made from what stood in the file: that is kept among its versions.
    Apart(PathBuf),
}
/// What comes after a project was left.
pub enum Then {
    New(String),
    Close,
    Open {
        path: PathBuf,
        any_version: bool,
        /// The code of a locked project whose key is not in this keychain (`project op=open recovery`).
        recovery: Option<String>,
    },
    /// An older state of a file, in its place.
    Version {
        path: PathBuf,
        version: PathBuf,
    },
    /// Work that has no file yet, from its journal.
    Journal(PathBuf),
    /// Beside the project that is open.
    Beside { path: PathBuf, readonly: bool },
    /// Another one of those that are open.
    Activate(u64),
}
enum Job {
    Save {
        path: Option<PathBuf>,
        explicit: bool,
        copy: bool,
        steps: bool,
    },
    /// What was done, for later sessions.
    Steps,
    /// The project is left: written first (when it may be), and only then something else takes its place.
    Leave {
        then: Then,
        write: bool,
        drop: bool,
        steps: bool,
    },
    /// What the project without a file holds is not wanted.
    Forget,
    Clean,
    Restore(PathBuf),
    Write(PathBuf, Vec<u8>),
    Archive {
        dir: PathBuf,
        media: bool,
    },
    Keep,
    Mark,
    Unlock,
    /// Over a file that another program changed.
    SaveOver,
    TakeOver,
    /// Runs when everything before is done.
    Sync(Sender<()>),
}
#[derive(Default)]
struct State {
    busy: bool,
    saved_at: Option<u64>,
    /// Why the project could not be written; cleared by the next success.
    error: Option<(PathBuf, String)>,
    events: Vec<FileEvent>,
}
/// Which opening it is, its file, its revision, and where in the history it stands.
#[derive(Clone, Debug, Default, PartialEq)]
struct Seen {
    opened: u64,
    path: String,
    revision: u64,
    at: (usize, u64),
}
impl Seen {
    fn of(doc: &Document) -> Seen {
        Seen { opened: doc.opened(), path: doc.snapshot().path.clone(), revision: doc.revision(), at: doc.position() }
    }
    /// Somebody has done something since, or saved it elsewhere. That another one was opened is nothing of it, nor that the steps of earlier sessions came before it.
    fn went_on(&self, was: &Seen) -> bool {
        self.opened == was.opened && (self.path != was.path || self.at.1 != was.at.1 || self.revision != was.revision && self.at == was.at)
    }
}
pub struct Files {
    /// With whether the person asked for it (or somebody who operates the window).
    tx: Sender<(Job, bool)>,
    st: Arc<Mutex<State>>,
    app: Arc<App>,
    wake: Arc<Mutex<Waker>>,
    /// Never written: opened read-only.
    pub read_only: bool,
    rev: u64,
    dirty: bool,
    untouched: Option<Unsaved>,
    changed: Option<Instant>,
    /// The steps of the last changes are written.
    stepped: bool,
    /// What the last pass saw.
    seen: Seen,
    changed_at: u64,
    /// Write a journal of unsaved changes (the application does, tests do not).
    pub journal: bool,
    kept: Arc<Journal>,
    keeping: bool,
}
impl Files {
    pub fn new(app: Arc<App>) -> Files {
        let (tx, rx) = channel::<(Job, bool)>();
        let st = Arc::new(Mutex::new(State::default()));
        let wake: Arc<Mutex<Waker>> = Arc::default();
        let kept: Arc<Journal> = Arc::default();
        let (a, s, waker, journal) = (app.clone(), st.clone(), wake.clone(), kept.clone());
        sys::spawn("pounce.files", sys::Qos::UserInitiated, move || {
            let mut w = Worker { steps: Steps::default(), journal };
            loop {
                let (job, theirs) = match rx.recv_timeout(lock::BEAT) {
                    Ok(j) => j,
                    Err(RecvTimeoutError::Timeout) => {
                        // taken over by another process: from now on it is only read here
                        if let Some(h) = a.engine.doc.beat() {
                            push(&s, FileEvent::Locked(h.to_string()));
                            waker.lock().clone().wake();
                        }
                        a.engine.health.film(&a.engine.doc);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                if let Job::Sync(tx) = job {
                    let _ = tx.send(());
                    continue;
                }
                s.lock().busy = true;
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pn_gpu::autorelease(|| ground::by(if theirs { ground::Hand::Person } else { ground::Hand::Nobody }, || run(&a, &s, &mut w, job)))));
                if r.is_err() {
                    loge!("files", "internal error");
                }
                a.engine.health.film(&a.engine.doc);
                s.lock().busy = false;
                let wake = waker.lock().clone();
                wake.wake();
            }
        });
        // a project that was open before the window and is not in its file (recovery whose write failed) is looked at in the first pass
        let doc = &app.engine.doc;
        let ahead = doc.dirty() && doc.path().is_some();
        let rev = if ahead { u64::MAX } else { doc.changes() };
        Files {
            tx,
            st,
            app,
            wake,
            read_only: false,
            rev,
            dirty: false,
            untouched: None,
            changed: None,
            stepped: true,
            seen: Default::default(),
            changed_at: unix_now(),
            journal: false,
            kept,
            keeping: false,
        }
    }
    /// Whom to wake when something happened.
    pub fn set_waker(&self, w: Waker) {
        *self.wake.lock() = w
    }
    fn send(&self, j: Job) {
        let _ = self.tx.send((j, self.app.activity.operated_by().is_empty()));
    }
    /// Write now; a project without a file needs a path.
    pub fn save(&self, path: Option<PathBuf>) {
        self.send(Job::Save { path, explicit: true, copy: false, steps: self.journal })
    }
    /// Write although the file changed on disk; what is there goes into the backups.
    pub fn save_over(&self) {
        self.send(Job::SaveOver)
    }
    /// The project is written here from now on; whoever has it open notices at its next save.
    pub fn take_over(&self) {
        self.send(Job::TakeOver)
    }
    /// A second file; the project stays where it is.
    pub fn save_copy(&self, path: PathBuf) {
        self.send(Job::Save { path: Some(path), explicit: true, copy: true, steps: false })
    }
    /// Write now without remembering it as something the person asked for.
    pub fn save_quietly(&self) {
        self.send(Job::Save { path: None, explicit: false, copy: false, steps: self.journal })
    }
    /// Leave the project for another one. With `write` what was changed is on disk before (G-62), and if that fails nothing is left; with `drop`
    /// the work without a file is not wanted.
    pub fn leave(&self, then: Then, write: bool, drop: bool) {
        self.send(Job::Leave { then, write, drop, steps: self.journal })
    }
    pub fn forget(&self) {
        self.send(Job::Forget)
    }
    /// The session ends in order.
    pub fn clean(&self) {
        self.send(Job::Clean)
    }
    /// Told when everything asked so far is done.
    pub fn done(&self) -> Receiver<()> {
        let (tx, rx) = channel();
        self.send(Job::Sync(tx));
        rx
    }
    /// Bring a restore point back as one undoable step.
    pub fn restore(&self, path: PathBuf) {
        self.send(Job::Restore(path))
    }
    /// Keep the state of now as a restore point.
    pub fn keep_point(&self) {
        self.send(Job::Keep)
    }
    pub fn archive(&self, dir: PathBuf, media: bool) {
        self.send(Job::Archive { dir, media })
    }
    pub fn write(&self, path: PathBuf, bytes: Vec<u8>) {
        self.send(Job::Write(path, bytes))
    }
    /// Wait until everything asked so far is on disk (quitting).
    pub fn flush(&self, limit: Duration) -> bool {
        self.done().recv_timeout(limit).is_ok()
    }
    pub fn events(&self) -> Vec<FileEvent> {
        std::mem::take(&mut self.st.lock().events)
    }
    pub fn busy(&self) -> bool {
        self.st.lock().busy
    }
    pub fn saved_at(&self) -> Option<u64> {
        self.st.lock().saved_at
    }
    pub fn error(&self) -> Option<(PathBuf, String)> {
        self.st.lock().error.clone()
    }
    /// Seconds since 1970 of the last change.
    pub fn changed_at(&self) -> u64 {
        self.changed_at
    }
    /// The file (or, without one, nothing) is older than the project.
    pub fn unsaved(&self) -> bool {
        self.dirty
    }
    /// Nobody changed anything: why it counts as unsaved all the same.
    pub fn untouched(&self) -> Option<Unsaved> {
        self.untouched
    }
    /// Once per frame: notices changes and starts saving when its time has come. Returns when to look again.
    pub fn tick(&mut self, gesture: bool, autosave: bool, after: f32) -> Option<f32> {
        let doc = &self.app.engine.doc;
        self.kept.off.store(self.read_only || !self.journal, std::sync::atomic::Ordering::Release);
        if self.journal && !self.keeping {
            self.keeping = true;
            self.kept.begin(doc, &self.st, &self.wake);
        }
        let rev = doc.changes();
        if rev != self.rev {
            self.rev = rev;
            let p = doc.snapshot();
            // a project that was never saved is unsaved as soon as there is something in it
            self.dirty = doc.dirty() || (p.path.is_empty() && !(p.media.is_empty() && p.sequences.is_empty()));
            self.untouched = doc.untouched();
            let late = self.late();
            self.seen = Seen::of(doc);
            if self.untouched.is_some() {
                // nobody changed anything: the file stays as it is until somebody does or saves
                (self.changed, self.stepped) = (None, true);
            } else if self.dirty {
                self.changed = Some(Instant::now());
                self.changed_at = unix_now();
                self.stepped = false;
            } else if late {
                // (it was saved by another way than this one before its steps were written, by the command of an agent: the film is in its history all the same)
                (self.changed, self.stepped) = (None, true);
                self.send(Job::Steps);
            }
        }
        if !self.dirty || self.read_only || gesture {
            return None;
        }
        let age = self.changed?.elapsed().as_secs_f32();
        if !self.stepped && self.journal {
            if age < 0.25 {
                return Some(0.26 - age);
            }
            self.stepped = true;
            self.send(Job::Steps);
        }
        if !autosave || doc.snapshot().path.is_empty() {
            return None;
        }
        if age < after {
            return Some(after - age + 0.01);
        }
        if self.changed.take().is_some() {
            self.send(Job::Save { path: None, explicit: false, copy: false, steps: self.journal });
        }
        None
    }
    /// Something was done in the film that is open, or it was saved elsewhere, and nobody has been asked to write its steps yet.
    fn late(&self) -> bool {
        let doc = &self.app.engine.doc;
        self.journal && !self.read_only && doc.path().is_some() && (!self.stepped || Seen::of(doc).went_on(&self.seen))
    }
    /// The program ends: the steps of what was done in the last quarter of a second are written too.
    pub fn last_steps(&mut self) {
        if self.late() {
            self.stepped = true;
            self.send(Job::Steps)
        }
    }
    /// Remember that this session is running, so that a crash is noticed at the next start.
    pub fn mark_running(&self) {
        self.send(Job::Mark)
    }
    /// The project is not open here any more (quitting).
    pub fn unlock(&self) {
        self.send(Job::Unlock)
    }
}
// ------------------------------------------------------------------ worker
fn push(s: &Mutex<State>, e: FileEvent) {
    s.lock().events.push(e)
}
/// A file that could not be opened, and what else there is of it.
fn failed(path: PathBuf, reason: String) -> FileEvent {
    let older = if pn_commands::refused::damage(&reason) { versions::points_at(&path) } else { vec![] };
    FileEvent::OpenFailed { path, reason, older }
}
struct Worker {
    steps: Steps,
    journal: Arc<Journal>,
}
fn run(app: &Arc<App>, s: &Mutex<State>, w: &mut Worker, job: Job) {
    let doc = &app.engine.doc;
    let Worker { steps, journal } = w;
    let person = Ctx { actor: "person", ..Ctx::none() };
    match job {
        Job::Save { path, explicit, copy, steps: keep } => {
            let p = doc.snapshot();
            let path_given = path.clone();
            let to = path.clone().unwrap_or_else(|| PathBuf::from(&p.path));
            let r = if copy {
                match guard::never(&p, &to) {
                    Some(why) => Err(anyhow!("cannot save to {}: {why}", to.display())),
                    None => {
                        let mut c = (*p).clone();
                        c.path = to.to_string_lossy().into_owned();
                        c.uuid = pn_model::saves::copy_uuid(&to, &p.uuid);
                        serialize::save_project(&c, &to).map(|_| {
                            pn_model::saves::copied(&c.uuid, &p.uuid);
                            app.past.copied(&c);
                            to.clone()
                        })
                    }
                }
            } else if explicit || path.is_some() {
                doc.save(path.as_deref())
            } else {
                doc.save_by_itself()
            };
            let mut g = s.lock();
            match r {
                Ok(path) => {
                    if !copy {
                        g.saved_at = Some(unix_now());
                        g.error = None;
                    }
                    if !copy && to.as_os_str() != "" && path_given.is_none() && path != to {
                        g.events.push(FileEvent::Moved(path.clone()));
                    }
                    g.events.push(FileEvent::Saved { path, explicit });
                    drop(g);
                    if !copy {
                        saved(app, journal, steps, keep, explicit);
                        s.lock().events.extend(doc.kept_apart().map(FileEvent::Apart));
                        journal.mark(&doc.snapshot());
                    }
                }
                Err(e) => {
                    let reason = format!("{e:#}");
                    logw!("files", "cannot save {}: {reason}", to.display());
                    if !copy {
                        g.error = Some((to.clone(), reason.clone()));
                    }
                    g.events.push(FileEvent::SaveFailed { path: to, reason });
                }
            }
        }
        Job::Steps => {
            // taken over meanwhile: said with the first edit after it, not at the next save
            if let Some(h) = doc.beat() {
                push(s, FileEvent::Locked(h.to_string()));
            }
            if let Err(e) = steps.write(doc) {
                logw!("files", "cannot write the history: {e:#}");
            }
            journal.mark(&doc.snapshot());
        }
        Job::Leave { then, write, drop: unwanted, steps: keep } => {
            app.past.catch_up();
            let ((p, seen), opening) = (doc.now(), doc.opening());
            // an older state that was only looked at is not written over the file
            if doc.dirty() && doc.untouched() != Some(Unsaved::Older) && !p.path.is_empty() && write {
                match doc.save_by_itself() {
                    Ok(path) => {
                        saved(app, journal, steps, keep, false);
                        s.lock().events.extend(doc.kept_apart().map(FileEvent::Apart));
                        logi!("files", "left {}", path.display());
                        push(s, FileEvent::Left { name: doc.snapshot().name.clone() });
                    }
                    // nothing but repairs, and those are made again at the next opening
                    Err(e) if doc.untouched() == Some(Unsaved::Repaired) => logw!("files", "the repaired {} is not written: {e:#}", p.path),
                    Err(e) => {
                        // what cannot be written is not left
                        let (to, reason) = (PathBuf::from(&p.path), format!("{e:#}"));
                        logw!("files", "cannot save {}: {reason}", to.display());
                        let mut g = s.lock();
                        g.error = Some((to.clone(), reason.clone()));
                        g.events.push(FileEvent::SaveFailed { path: to, reason });
                        return;
                    }
                }
            }
            // what is left without being written is in the journal, to its last edit
            if keep {
                if let Err(e) = journal.write(doc) {
                    logw!("files", "cannot write the journal: {e:#}");
                }
            }
            // what takes its place may fail: then this project is still open, and everything that belongs to it is as it was
            let not = if unwanted && keep {
                doc.kept_to(&opening, seen);
                journal.unwanted(doc, &p)
            } else {
                None
            };
            let stayed = |path: PathBuf, reason: String| {
                journal.wanted();
                logw!("files", "{}: {reason}", path.display());
                push(s, if path.as_os_str().is_empty() { FileEvent::SaveFailed { path: PathBuf::from(&p.path), reason } } else { failed(path, reason) });
            };
            let empty = |name: &str, op: &str| app.call(&person, "project", json!({"op": op, "name": name, "discard": keep})).map(drop);
            match then {
                Then::New(name) => match empty(&name, "new") {
                    Ok(()) => push(s, FileEvent::Begun),
                    Err(e) => return stayed(PathBuf::new(), format!("{e:#}")),
                },
                Then::Close => match empty(&name_of_none(), "close") {
                    // (of several the one before is worked in now)
                    Ok(()) if doc.path().is_some() || doc.open_projects().len() > 1 || !doc.snapshot().sequences.is_empty() => push(s, FileEvent::Opened(doc.path().unwrap_or_default())),
                    Ok(()) => push(s, FileEvent::Closed),
                    Err(e) => return stayed(PathBuf::new(), format!("{e:#}")),
                },
                Then::Journal(path) => match take_up(doc, &path) {
                    Ok(()) => {
                        push(s, FileEvent::Begun);
                        if let Some(h) = doc.holder() {
                            push(s, FileEvent::Locked(h.to_string()));
                        }
                    }
                    Err(e) => return stayed(path, format!("{e:#}")),
                },
                Then::Beside { path, readonly } => {
                    let mut args = json!({"op": "open", "path": path.to_string_lossy(), "beside": !readonly, "readonly": readonly});
                    if readonly {
                        args["discard"] = json!(keep)
                    }
                    match app.call(&person, "project", args) {
                        Ok(_) => {
                            s.lock().saved_at = modified(&path);
                            push(s, FileEvent::Opened(path.clone()));
                            if let Some(h) = doc.holder().filter(|_| !readonly) {
                                push(s, FileEvent::Locked(h.to_string()));
                            }
                            tell(s, &path);
                        }
                        Err(e) => return stayed(path, format!("{e:#}")),
                    }
                }
                Then::Activate(id) => match app.call(&person, "project", json!({"op": "activate", "id": format!("project:{id}")})) {
                    Ok(_) => {
                        let path = doc.path().unwrap_or_default();
                        s.lock().saved_at = modified(&path);
                        push(s, FileEvent::Opened(path));
                        if let Some(h) = doc.holder() {
                            push(s, FileEvent::Locked(h.to_string()));
                        }
                        // (its steps are known)
                        if keep {
                            journal.mark(&doc.snapshot());
                        }
                        return;
                    }
                    Err(e) => return stayed(PathBuf::new(), format!("{e:#}")),
                },
                Then::Version { path, version } => {
                    let args = json!({"op": "open", "path": path.to_string_lossy(), "version": version.to_string_lossy(), "discard": keep});
                    match app.call(&person, "project", args) {
                        Ok(_) => {
                            s.lock().saved_at = modified(&path);
                            let other = doc.holder();
                            tell(s, &path);
                            push(s, FileEvent::Opened(path));
                            if let Some(h) = other {
                                push(s, FileEvent::Locked(h.to_string()));
                            }
                        }
                        Err(e) => return stayed(version, format!("{e:#}")),
                    }
                }
                Then::Open { path, any_version, recovery } => {
                    let mut args = json!({"op": "open", "path": path.to_string_lossy(), "discard": keep});
                    if let Some(c) = recovery {
                        args["recovery"] = json!(c)
                    }
                    let r =
                        if any_version { load_newer(&path).map(|p| from_here(doc, pn_model::Ready::new(p))) } else { app.call(&person, "project", args).map(drop) };
                    match r {
                        Ok(()) => {
                            s.lock().saved_at = modified(&path);
                            let other = doc.holder();
                            push(s, FileEvent::Opened(path.clone()));
                            if doc.path().is_none() {
                                let film = pn_model::saves::found(&path).and_then(|f| f.film.or(f.was)).unwrap_or_else(|| path.clone());
                                push(s, FileEvent::Copied(file_name(&film.to_string_lossy()).to_string()));
                            }
                            if let Some(h) = other {
                                push(s, FileEvent::Locked(h.to_string()));
                            }
                            if keep {
                                versions::settle(&doc.snapshot());
                            }
                            tell(s, &path);
                        }
                        Err(e) if !any_version && newer(&path) => {
                            logi!("files", "{}: {e:#}", path.display());
                            journal.wanted();
                            push(s, FileEvent::Newer { lost: lost(&path), path });
                            return;
                        }
                        Err(e) => return stayed(path, format!("{e:#}")),
                    }
                }
            }
            if let Some(f) = not {
                put_aside(&f);
            }
            s.lock().error = None;
            if keep {
                journal.mark(&doc.snapshot());
            }
            past(app, steps);
        }
        Job::Forget => {
            // (what is thrown away is kept for a while, to its last edit)
            if let Err(e) = journal.write(doc) {
                logw!("files", "cannot write the journal: {e:#}");
            }
            if let Some(f) = journal.unwanted(doc, &doc.snapshot()) {
                put_aside(&f)
            }
        }
        Job::Clean => {
            journal.end(doc);
            doc.unlock();
        }
        Job::Restore(path) => match app.call(&person, "project", json!({"op": "restore", "path": path.to_string_lossy()})) {
            Ok(_) => push(s, FileEvent::Restored(modified(&path).unwrap_or(0))),
            Err(e) => push(s, failed(path, format!("{e:#}"))),
        },
        Job::Write(path, bytes) => {
            if let Err(e) = write_atomic(&path, &bytes) {
                logw!("files", "{e:#}");
            }
        }
        Job::Archive { dir, media } => {
            match app.call(&person, "project", json!({"op": "archive", "path": dir.to_string_lossy(), "media": media})) {
                Ok(_) => push(s, FileEvent::Archived(dir)),
                Err(e) => push(s, FileEvent::ArchiveFailed(format!("{e:#}"))),
            }
        }
        Job::Keep => push(s, FileEvent::Kept(versions::keep(&doc.snapshot(), true).map(drop).map_err(|e| format!("{e:#}")))),
        Job::Mark => {
            let mut p = doc.snapshot();
            if !p.path.is_empty() {
                if let Some(h) = doc.beat().or_else(|| doc.holder()) {
                    push(s, FileEvent::Locked(h.to_string()));
                }
                let now = doc.snapshot();
                if now.path != p.path {
                    push(s, FileEvent::Moved(PathBuf::from(&now.path)));
                    p = now;
                }
                versions::settle(&p);
                // also after a crash: of other sessions, or older than the file
                tell(s, Path::new(&p.path));
                s.lock().events.extend(doc.kept_apart().map(FileEvent::Apart));
            }
            journal.mark(&doc.snapshot());
            past(app, steps);
        }
        Job::Unlock => doc.unlock(),
        Job::SaveOver => match doc.save_over(None) {
            Ok(path) => {
                let mut g = s.lock();
                (g.saved_at, g.error) = (Some(unix_now()), None);
                g.events.push(FileEvent::Saved { path, explicit: true });
            }
            Err(e) => {
                let (path, reason) = (PathBuf::from(&doc.snapshot().path), format!("{e:#}"));
                let mut g = s.lock();
                g.error = Some((path.clone(), reason.clone()));
                g.events.push(FileEvent::SaveFailed { path, reason });
            }
        },
        Job::TakeOver => match doc.take_over() {
            Ok(_) => {
                s.lock().error = None;
                push(s, FileEvent::TakenOver);
            }
            Err(e) => push(s, FileEvent::SaveFailed { path: PathBuf::from(&doc.snapshot().path), reason: format!("{e:#}") }),
        },
        Job::Sync(_) => {}
    }
}
/// The project file is current: the journal is not needed any more, the history and a restore point are kept.
fn saved(app: &App, journal: &Journal, steps: &mut Steps, keep: bool, explicit: bool) {
    let now = app.engine.doc.snapshot();
    journal.saved(&app.engine.doc);
    if keep {
        versions::settle(&now);
        if let Err(e) = steps.write(&app.engine.doc) {
            logw!("files", "cannot write the history: {e:#}");
        }
    }
    if explicit {
        app.project_event("project.saved")
    }
    // single timelines have copies of their own
    pn_commands::tools::keep_changed(&Project::default(), &now);
    if let Err(e) = versions::keep(&now, explicit) {
        logw!("files", "restore point: {e:#}");
    }
}
/// What somebody has not saved of the project that is open.
fn tell(s: &Mutex<State>, file: &Path) {
    let mut v = unsaved::of_file(file);
    v.retain(|w| w.open.is_none());
    if !v.is_empty() {
        push(s, FileEvent::Unsaved(v))
    }
}
fn name_of_none() -> String {
    "Untitled".into()
}
/// The steps of earlier sessions (G-62).
fn past(app: &App, steps: &mut Steps) {
    match steps.bring_back(&app.engine.doc) {
        Ok(n) if n > 0 => logi!("files", "{n} steps of earlier sessions"),
        Ok(_) => {}
        Err(e) => logd!("files", "no earlier steps: {e:#}"),
    }
}
// ------------------------------------------------------------------ recovery
/// State left behind by a session that did not end in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Crash {
    pub journal: Option<PathBuf>,
    /// Project file, "" when it was never saved.
    pub path: String,
    pub at: u64,
}
/// The last session ended in order, or there was none.
pub fn ended_well() -> bool {
    let v = std::fs::read(support_dir().join("session.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    v.is_none_or(|v| v["clean"] != false)
}
pub fn crashed() -> Option<Crash> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(support_dir().join("session.json")).ok()?).ok()?;
    let pid = v["pid"].as_i64().unwrap_or(0) as i32;
    if v["clean"].as_bool() != Some(false) || v["boot"] == sys::boot_id() && pid != std::process::id() as i32 && sys::process_alive(pid) {
        return None;
    }
    let path = v["path"].as_str().unwrap_or("").to_string();
    // (earlier versions had one journal for each project, whoever wrote it)
    let j = v["journal"].as_str().map_or_else(|| Path::new(v["home"].as_str().unwrap_or("")).join("journal.pounce"), PathBuf::from);
    let at = modified(&j);
    let journal = at.map(|_| j);
    (journal.is_some() || Path::new(&path).is_file()).then(|| Crash { journal, at: at.or(v["at"].as_u64()).unwrap_or(0), path })
}
/// Open what a crash left: the journal when it is newer than the file, else the file. What was in the file goes into the backups.
pub fn recover(app: &App, c: &Crash) -> Result<u64> {
    let (doc, file) = (&app.engine.doc, Path::new(&c.path));
    if let Some(j) = &c.journal {
        if c.path.is_empty() {
            doc.recover(j)?;
            return Ok(c.at);
        }
        if !file.is_file() || modified(j) >= modified(file) {
            // ahead of its file until that is written: what cannot be written now is still unsaved work, and its journal stays
            doc.switch(pn_model::Ready::again(j, file)?);
            if file.parent().is_some_and(|d| d.is_dir()) {
                if let Err(e) = doc.save_by_itself() {
                    logw!("files", "recovered, but not written: {e:#}");
                }
            }
            return Ok(c.at);
        }
    }
    doc.open(file)?;
    Ok(modified(file).unwrap_or(c.at))
}
/// Taken off the start panel: kept in a folder of its own for a month, in case it was a mistake. Not what somebody has open.
pub fn remove(p: &Path) -> bool {
    unsaved::forget(p).inspect_err(|e| logw!("files", "{e:#}")).is_ok()
}
/// The same with what this session has kept.
fn put_aside(p: &Path) {
    if unsaved::forget(p).is_err() && let Err(e) = unsaved::put_aside(p) {
        logw!("files", "{e:#}")
    }
}
/// What nobody has open and is in no file, for the start panel: what a person did first, then that of agents. `None` as its file: it never had one.
pub fn left_behind() -> Vec<Work> {
    let mut v = unsaved::lost();
    v.sort_by_key(|w| (!person(w), w.file_is_newer, std::cmp::Reverse(w.at)));
    v
}
/// A person has a part in it.
pub fn person(w: &Work) -> bool {
    w.window || w.who.iter().any(|a| !a.starts_with("agent:"))
}
/// Unsaved work is taken up: in its file, which is not written before it is saved, or without one.
fn take_up(doc: &Document, work: &Path) -> Result<()> {
    let w = unsaved::read(work);
    // where its film is now, when it is known which one that is
    let home = pn_model::saves::found(work).and_then(|f| f.film);
    from_here(doc, match home {
        Some(f) => pn_model::Ready::again(work, &f)?,
        None => pn_model::Ready::unsaved(work)?,
    });
    Ok(())
}
/// Another project takes the place of this one. What was edited since it was written or kept (by an agent, while the other was read) is kept.
fn from_here(doc: &Document, next: pn_model::Ready) {
    if let Some(b) = doc.switch_from(next, doc.kept_rev()) {
        match Document::keep_behind(b) {
            Ok(f) => logi!("files", "what was edited meanwhile is kept in {}", f.display()),
            Err(e) => logw!("files", "what was edited meanwhile could not be kept: {e:#}"),
        }
    }
}
// ------------------------------------------------------------------ files of newer versions
const VERSION: u64 = 1;
fn newer(p: &Path) -> bool {
    let v: Option<Value> = pn_base::bounded::text(p, pn_base::bounded::PROJECT).ok().and_then(|s| serde_json::from_str(&s).ok());
    // (one that is locked is no newer one)
    v.is_some_and(|v| v["format"] == "pounce" && v["version"].as_u64().unwrap_or(0) > VERSION && v["sealed"].is_null())
}
fn load_newer(p: &Path) -> Result<Project> {
    let mut v: Value = serde_json::from_str(&pn_base::bounded::text(p, pn_base::bounded::PROJECT)?)?;
    v["version"] = json!(VERSION);
    let mut q = serialize::project_from_str(&v.to_string(), p.parent())?;
    q.path = p.to_string_lossy().into_owned();
    Ok(q)
}
/// What this version does not know: keys of the file that do not survive loading and saving, at most eight.
fn lost(p: &Path) -> Vec<String> {
    fn walk(a: &Value, b: &Value, path: &str, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for (k, v) in x {
                    let here = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                    match y.get(k) {
                        Some(w) => walk(v, w, &here, out),
                        None if !["rel", "journal"].contains(&k.as_str()) && !out.contains(&here) => out.push(here),
                        None => {}
                    }
                }
            }
            (Value::Array(x), Value::Array(y)) => x.iter().zip(y).for_each(|(a, b)| walk(a, b, path, out)),
            _ => {}
        }
    }
    let read = || -> Option<Vec<String>> {
        let v: Value = serde_json::from_str(&pn_base::bounded::text(p, pn_base::bounded::PROJECT).ok()?).ok()?;
        let q = load_newer(p).ok()?;
        // (as a file says it)
        let q = pn_model::twin::file(|| serde_json::to_value(q)).ok()?;
        let mut out = vec![];
        walk(&v, &q, "", &mut out);
        // ids make no sense to a reader: "media.12.x" is one entry "media.x"
        let mut seen: Vec<String> =
            out.into_iter().map(|s| s.split('.').filter(|p| p.parse::<u64>().is_err()).collect::<Vec<_>>().join(".")).collect();
        seen.dedup();
        seen.truncate(8);
        Some(seen)
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pn-files-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    /// Untitled work, with its journal.
    fn untitled() -> (Arc<App>, Files) {
        let app = App::new(Engine::new());
        let c = Ctx { actor: "person", ..Ctx::none() };
        app.call(&c, "project", json!({"op": "new", "name": "work", "discard": true})).unwrap();
        app.call(&c, "timeline", json!({"op": "create", "name": "t"})).unwrap();
        let mut f = Files::new(app.clone());
        f.journal = true;
        f.kept.write(&app.engine.doc).unwrap();
        (app, f)
    }
    fn edit(app: &App, note: &str) {
        app.engine
            .doc
            .edit("x", "", |p| {
                p.notes = note.into();
                Ok(())
            })
            .unwrap()
    }
    /// The only journal of the project.
    fn journal_of(p: &Project) -> Option<PathBuf> {
        let v: Vec<PathBuf> = std::fs::read_dir(versions::home(p)).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("journal"))).collect();
        assert!(v.len() < 2, "{v:?}");
        v.into_iter().next()
    }
    fn journaled(app: &App) -> Option<String> {
        let t = std::fs::read_to_string(journal_of(&app.engine.doc.snapshot())?).ok()?;
        Some(serde_json::from_str::<Value>(&t).unwrap()["notes"].as_str().unwrap_or("").to_string())
    }
    /// Until it is so; on no machine does it take that long (nothing is measured).
    fn until(what: &str, f: impl Fn() -> bool) {
        for _ in 0..12_000 {
            if f() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}");
    }
    /// The journal is written while the thread for everything else has work (a save to a slow disk, an archive), and without a frame of the
    /// window.
    #[test]
    fn the_journal_waits_for_nobody() {
        let _home = Home::new();
        let (app, mut f) = untitled();
        f.tick(false, false, 60.0);
        let st = f.st.clone();
        // whatever it is asked for, the other thread stands at the first thing that it needs
        let held = st.lock();
        f.save(Some(dir("busy").join("film.pounce")));
        for n in 1..=3 {
            edit(&app, &n.to_string());
            until("the journal waits behind a save", || journaled(&app).as_deref() == Some(&n.to_string()));
        }
        drop(held);
        assert!(f.flush(Duration::from_secs(60)));
        until("in its file", || !app.engine.doc.dirty());
        assert_eq!(journaled(&app), None, "what is in the file needs no journal");
    }
    /// What is edited while the file is written stays in the journal.
    #[test]
    fn a_save_leaves_the_journal_of_what_came_after_it() {
        let _home = Home::new();
        let (app, f) = untitled();
        let (doc, d) = (&app.engine.doc, dir("after"));
        doc.save(Some(&d.join("film.pounce"))).unwrap();
        edit(&app, "after the save");
        f.kept.write(doc).unwrap();
        f.kept.saved(doc);
        assert_eq!(journaled(&app).as_deref(), Some("after the save"));
        doc.save(None).unwrap();
        f.kept.saved(doc);
        assert_eq!(journaled(&app), None);
    }
    /// Quitting keeps the last edit of work without a file; what is not wanted does not come back.
    #[test]
    fn the_end_of_a_session_keeps_the_last_edit() {
        let _home = Home::new();
        let (app, f) = untitled();
        let clean = || {
            let t = std::fs::read_to_string(support_dir().join("session.json")).unwrap();
            serde_json::from_str::<Value>(&t).unwrap()["clean"].as_bool()
        };
        edit(&app, "a moment before");
        f.clean();
        assert!(f.flush(Duration::from_secs(60)));
        assert_eq!((journaled(&app).as_deref(), clean()), (Some("a moment before"), Some(true)));
        edit(&app, "late");
        // not wanted
        f.forget();
        f.clean();
        assert!(f.flush(Duration::from_secs(60)));
        f.kept.write(&app.engine.doc).unwrap();
        assert_eq!(journaled(&app), None);
        // the thread that keeps work may still be at it, with another project: an ended session stays ended
        let other = App::new(Engine::new());
        edit(&other, "another project");
        f.kept.write(&other.engine.doc).unwrap();
        assert!(journaled(&other).as_deref() == Some("another project") && clean() == Some(true));
    }
    #[test]
    fn what_is_only_read_has_no_journal() {
        let _home = Home::new();
        let (app, mut f) = untitled();
        std::fs::remove_file(journal_of(&app.engine.doc.snapshot()).unwrap()).unwrap();
        f.read_only = true;
        f.tick(false, false, 60.0);
        edit(&app, "x");
        f.kept.write(&app.engine.doc).unwrap();
        assert_eq!(journaled(&app), None);
        // the window keeps none: nothing is started
        assert!(!Files::new(app.clone()).keeping);
    }
    /// A disk that is full is said once, and what was kept before stays.
    #[test]
    fn a_journal_that_cannot_be_written_is_said_once() {
        let _home = Home::new();
        let (app, mut f) = untitled();
        edit(&app, "kept");
        f.tick(false, false, 60.0);
        until("kept", || journaled(&app).as_deref() == Some("kept"));
        pn_base::output::simulate_full(&support_dir(), Some(10));
        for n in 0..3 {
            edit(&app, &format!("lost {n}"));
        }
        until("said", || f.events().iter().any(|e| matches!(e, FileEvent::Unkept(_))));
        until("and to agents", || app.engine.doc.unkept().is_some());
        assert_eq!(journaled(&app).as_deref(), Some("kept"), "the old one is whole");
        pn_base::output::simulate_full(&support_dir(), None);
        until("tried again", || journaled(&app).as_deref() == Some("lost 2"));
        until("over", || app.engine.doc.unkept().is_none());
        let (full, j) = (|| Err(anyhow!("full")), Journal::default());
        let said: Vec<bool> = [full(), full(), Ok(()), full(), full()].iter().map(|r| j.news(r).is_some()).collect();
        assert_eq!(said, [true, false, false, true, false], "once, and again when it had worked meanwhile");
    }
    /// It is kept for a month from the day it was put aside, however old it is, and beside what was put aside before.
    #[test]
    fn what_is_put_aside_is_kept() {
        let _home = Home::new();
        let j = support_dir().join("Projects/one/journal.pounce");
        let removed = support_dir().join("Removed");
        let old = std::time::SystemTime::now() - Duration::from_secs(100 * 86400);
        let put = |text: &str| {
            std::fs::create_dir_all(j.parent().unwrap()).unwrap();
            std::fs::write(&j, text).unwrap();
            std::fs::File::options().write(true).open(&j).unwrap().set_modified(old).unwrap();
            put_aside(&j);
            assert!(!j.exists());
        };
        put("first");
        put("second");
        put("third");
        let read = |n: &str| std::fs::read_to_string(removed.join(n)).unwrap_or_default();
        assert_eq!((read("one.pounce"), read("one 2.pounce"), read("one 3.pounce")), ("first".into(), "second".into(), "third".into()));
        // a month later it goes, and nothing that Pounce did not put there
        for n in ["one.pounce", "note.txt"] {
            let f = std::fs::File::options().create(true).append(true).open(removed.join(n)).unwrap();
            f.set_modified(old).unwrap();
        }
        put("fourth");
        assert!(read("one.pounce") == "fourth" && removed.join("note.txt").exists());
    }
    /// What was not wanted is given up when something else has taken its place, not before.
    #[test]
    fn a_journal_goes_when_the_next_project_is_there() {
        let d = dir("leave");
        std::fs::write(d.join("bad.pounce"), "{").unwrap();
        let (app, f) = untitled();
        let (p, j) = (app.engine.doc.snapshot(), journal_of(&app.engine.doc.snapshot()).unwrap());
        assert!(j.exists());
        for then in [
            Then::Open { path: d.join("missing.pounce"), any_version: false, recovery: None },
            Then::Open { path: d.join("bad.pounce"), any_version: false, recovery: None },
            Then::Open { path: d.join("bad.pounce"), any_version: true, recovery: None },
            Then::Journal(d.join("bad.pounce")),
        ] {
            f.leave(then, false, true);
            assert!(f.flush(Duration::from_secs(20)));
            assert!(f.events().iter().any(|e| matches!(e, FileEvent::OpenFailed { .. })));
            let now = app.engine.doc.snapshot();
            assert!(now.uuid == p.uuid && now.sequences.len() == 1 && app.engine.doc.dirty() && j.exists(), "it is still open, with its journal");
        }
        f.leave(Then::New("next".into()), false, true);
        assert!(f.flush(Duration::from_secs(20)));
        assert!(f.events().contains(&FileEvent::Begun) && app.engine.doc.uuid() != p.uuid && !j.exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// What a crash left and cannot be written into its file now is unsaved work, not work that is done with.
    #[test]
    fn what_is_recovered_and_not_written_stays_unsaved() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("crash");
        let f = d.join("film.pounce");
        let (app, files) = untitled();
        files.save(Some(f.clone()));
        assert!(files.flush(Duration::from_secs(20)));
        let mut p = (*app.engine.doc.snapshot()).clone();
        p.lut_dirs.push("/unsaved".into());
        std::thread::sleep(Duration::from_millis(1100));
        // as an earlier version wrote it
        let j = versions::home(&p).join("journal.pounce");
        let mut v: Value = serde_json::from_str(&serialize::project_bytes(&p, None).unwrap()).unwrap();
        v["journal"] = json!({"path": p.path, "at": unix_now()});
        std::fs::write(&j, v.to_string()).unwrap();
        app.engine.doc.unlock();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
        let next = App::new(Engine::new());
        let r = recover(&next, &Crash { journal: Some(j.clone()), path: f.to_string_lossy().into_owned(), at: 1 });
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(r.is_ok(), "{r:?}");
        assert!(next.engine.doc.dirty() && next.engine.doc.snapshot().lut_dirs == ["/unsaved"], "unsaved, and there");
        Journal::default().end(&next.engine.doc);
        assert!(j.exists(), "its journal is not thrown away");
        next.engine.doc.save(None).unwrap();
        assert!(!next.engine.doc.dirty() && serialize::load_project(&f).unwrap().lut_dirs == ["/unsaved"]);
        let _ = std::fs::remove_file(j);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
