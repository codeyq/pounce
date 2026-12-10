//! The window's side of F1 of V-6, round 15: what a person has not saved is in the journal of that session, whoever comes next: after a crash, with two
//! windows, beside agents. No other session writes over it, it is named when its file is opened, and it goes back into the file with what was there in
//! the backups. Real processes that are killed at every step.
use pn_base::*;
use pn_commands::{App, Ctx, versions};
use pn_engine::Engine;
use pn_model::serialize::{load_project, saves_of};
use pn_model::unsaved::{self, Work};
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::files::{self, FileEvent, Files, Then};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(60);
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-unsaved-window-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn film(f: &Path, name: &str) {
    let mut p = Project { name: name.into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    Document::new(p).save(Some(f)).unwrap();
}
fn note(f: &Path) -> String {
    load_project(f).map(|p| p.notes.to_string()).unwrap_or_default()
}
fn edit(d: &Document, who: &str, text: &str) {
    acting_as(who, || d.edit("note", "", |p| { p.notes = text.into(); p.lut_dirs = vec![format!("/{text}")]; Ok(()) })).unwrap()
}
fn texts(v: &[Work]) -> BTreeMap<String, PathBuf> {
    v.iter().map(|w| (note(&w.file), w.file.clone())).collect()
}
fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < LIMIT, "{what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}
/// The window without what is on screen: what a crash left is back, the journal and the thread for files are there.
struct Win {
    app: Arc<App>,
    files: Files,
    restored: bool,
}
impl Win {
    fn start() -> Win {
        let app = App::new(Engine::new());
        let restored = files::crashed().is_some_and(|c| files::recover(&app, &c).is_ok());
        let mut files = Files::new(app.clone());
        files.journal = true;
        files.mark_running();
        files.tick(false, false, 60.0);
        assert!(files.flush(LIMIT));
        Win { app, files, restored }
    }
    fn doc(&self) -> &Arc<Document> {
        &self.app.engine.doc
    }
    fn go(&self, then: Then) -> Vec<FileEvent> {
        self.files.leave(then, true, false);
        assert!(self.files.flush(LIMIT));
        self.files.events()
    }
    fn open(&self, f: &Path) -> Vec<Work> {
        self.go(Then::Open { path: f.into(), any_version: false, recovery: None }).into_iter().find_map(|e| if let FileEvent::Unsaved(v) = e { Some(v) } else { None }).unwrap_or_default()
    }
    /// And until it is in the journal.
    fn edit(&mut self, text: &str) -> PathBuf {
        edit(self.doc(), "person", text);
        self.files.tick(false, false, 60.0);
        self.kept(text)
    }
    fn kept(&self, text: &str) -> PathBuf {
        let home = versions::home(&self.doc().snapshot());
        let mut found = None;
        let t = Instant::now();
        while found.is_none() {
            assert!(t.elapsed() < LIMIT, "{text} is not kept");
            found = std::fs::read_dir(&home).into_iter().flatten().flatten().map(|e| e.path()).find(|f| f.file_name().unwrap().to_string_lossy().starts_with("journal") && note(f) == text);
            std::thread::sleep(Duration::from_millis(3));
        }
        found.unwrap()
    }
    fn save(&mut self) {
        self.files.save(None);
        assert!(self.files.flush(LIMIT));
    }
    /// In order.
    fn quit(self) {
        self.files.clean();
        assert!(self.files.flush(LIMIT));
        self.crash()
    }
    /// Without an end; until nothing of it runs any more.
    fn crash(self) {
        let (doc, opening) = (Arc::downgrade(&self.app.engine.doc), self.app.engine.doc.opening());
        drop(self);
        // (the last owner is gone a moment before what it owned)
        until("it runs on", || doc.strong_count() == 0 && unsaved::all().iter().all(|w| w.session != opening || w.open.is_none()));
    }
}
fn server(f: &Path) -> Arc<Document> {
    let d = Arc::new(Document::default());
    d.open(f).unwrap();
    d
}

#[test]
fn what_a_crash_left_goes_into_its_file() {
    let _home = Home::new();
    let d = dir("crash");
    let f = d.join("film.pounce");
    film(&f, "film");
    let mut w = Win::start();
    w.open(&f);
    let before = std::fs::read(&f).unwrap();
    let j = w.edit("not saved");
    w.crash();
    let w = Win::start();
    assert!(w.restored && note(&f) == "not saved" && !w.doc().dirty() && !j.exists());
    assert_eq!(std::fs::read(saves_of(&f).join("1.pounce")).unwrap(), before);
    assert!(unsaved::all().is_empty() && files::left_behind().is_empty());
    w.quit();
    assert!(files::crashed().is_none());
    // the session that has it is alive
    let mut w = Win::start();
    w.open(&f);
    w.edit("mine");
    until("marked", || std::fs::read_to_string(support_dir().join("session.json")).is_ok_and(|s| s.contains("\"journal\"")));
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(support_dir().join("session.json")).unwrap()).unwrap();
    assert!(files::crashed().is_some(), "this very process asks: it has begun again");
    v["pid"] = json!(std::os::unix::process::parent_id());
    std::fs::write(support_dir().join("session.json"), v.to_string()).unwrap();
    assert!(files::crashed().is_none(), "it is no crash while the process lives");
    // older than its file: the file is opened, and the work is named
    drop(w);
    std::fs::File::options().write(true).open(&f).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(5)).unwrap();
    v["pid"] = json!(std::process::id());
    std::fs::write(support_dir().join("session.json"), v.to_string()).unwrap();
    let w = Win::start();
    assert!(note(&f) == "not saved" && w.doc().snapshot().notes == "not saved");
    let e = w.files.events();
    assert!(e.iter().any(|e| matches!(e, FileEvent::Unsaved(v) if v.len() == 1 && v[0].file_is_newer && note(&v[0].file) == "mine")), "{e:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Two windows write into one mark of what is open: the one that it does not name is not lost either.
#[test]
fn two_windows_that_crash() {
    let _home = Home::new();
    let d = dir("two");
    let (f, g) = (d.join("film.pounce"), d.join("other.pounce"));
    film(&f, "film");
    film(&g, "other");
    let (mut a, mut b) = (Win::start(), Win::start());
    a.open(&f);
    let ja = a.edit("of a");
    b.open(&g);
    b.edit("of b");
    let state = std::fs::read(&ja).unwrap();
    a.crash();
    b.crash();
    let mut c = Win::start();
    assert!(note(&g) == "of b" && note(&f).is_empty());
    // on the start panel
    let l = files::left_behind();
    assert!(l.len() == 1 && l[0].file == ja && l[0].of.as_ref() == Some(&f), "{l:?}");
    // and when its file is opened
    let v = c.open(&f);
    assert!(v.len() == 1 && v[0].file == ja && v[0].edits == Some(1) && v[0].who == ["person"], "{v:?}");
    let jc = c.edit("of c");
    assert!(jc != ja && std::fs::read(&ja).unwrap() == state);
    c.save();
    assert!(!jc.exists() && note(&f) == "of c" && std::fs::read(&ja).unwrap() == state);
    let v = c.open(&f);
    assert!(v.len() == 1, "{v:?}");
    // had back: in its file, which is not written before it is saved
    let file = std::fs::read(&f).unwrap();
    c.go(Then::Journal(ja.clone()));
    assert!(c.doc().snapshot().notes == "of a" && c.doc().path() == Some(f.clone()) && c.doc().dirty() && std::fs::read(&f).unwrap() == file && ja.exists());
    c.save();
    assert!(note(&f) == "of a" && !ja.exists() && std::fs::read(saves_of(&f).join("1.pounce")).unwrap() == file);
    assert!(c.open(&f).is_empty() && unsaved::all().is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}
/// Two persons, one after the other, on one film: each crashed before it was saved. The last one is back in the file, the other one is there as it was.
#[test]
fn two_persons_on_one_file() {
    let _home = Home::new();
    let d = dir("persons");
    let f = d.join("film.pounce");
    film(&f, "film");
    let mut a = Win::start();
    a.open(&f);
    let ja = a.edit("ana");
    a.crash();
    // Ben starts another copy that knows nothing of it
    std::fs::remove_file(support_dir().join("session.json")).unwrap();
    let mut b = Win::start();
    let v = b.open(&f);
    assert!(!b.restored && v.len() == 1 && v[0].file == ja, "{v:?}");
    let state = std::fs::read(&ja).unwrap();
    let jb = b.edit("ben");
    assert!(ja != jb && std::fs::read(&ja).unwrap() == state);
    b.crash();
    let c = Win::start();
    assert!(c.restored && note(&f) == "ben" && !jb.exists() && std::fs::read(&ja).unwrap() == state);
    let e = c.files.events();
    assert!(e.iter().any(|e| matches!(e, FileEvent::Unsaved(v) if v.len() == 1 && v[0].file == ja && v[0].file_is_newer)), "{e:?}");
    // Ana has hers back: Ben's is in the backups
    c.go(Then::Journal(ja.clone()));
    c.files.save(None);
    assert!(c.files.flush(LIMIT));
    assert!(note(&f) == "ana" && note(&saves_of(&f).join("1.pounce")) == "ben" && !ja.exists());
    // which was not what hers was made from: no save of hers turns it out
    let e = c.files.events();
    assert!(e.iter().any(|e| matches!(e, FileEvent::Apart(f) if note(f) == "ben")), "{e:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// A person's work in the window is named to agents, theirs to the person.
#[test]
fn the_window_and_agents() {
    let _home = Home::new();
    let d = dir("agents");
    let f = d.join("film.pounce");
    film(&f, "film");
    let x = server(&f);
    for n in 0..3 {
        edit(&x, "agent:lin", &format!("lin {n}"));
    }
    let a = x.autosave().unwrap().unwrap();
    drop(x);
    let mut w = Win::start();
    let v = w.open(&f);
    assert!(v.len() == 1 && v[0].who == ["agent:lin"] && v[0].edits == Some(3) && !v[0].window, "{v:?}");
    let j = w.edit("ana 1");
    let state = std::fs::read(&j).unwrap();
    w.crash();
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx { actor: "agent:mo", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let o = call("project", json!({"op": "open", "path": f}));
    let all = o["unsaved_work"].as_array().unwrap();
    assert!(all.len() == 2 && all.iter().any(|x| x["who"] == json!(["person"]) && x["edits"] == 1) && o["warnings"].to_string().contains("in no file") || o.to_string().contains("in no file"), "{o}");
    edit(&app.engine.doc, "agent:mo", "mo 1");
    app.engine.doc.autosave().unwrap().unwrap();
    assert!(std::fs::read(&j).unwrap() == state && note(&a) == "lin 2");
    // a person's work is had back by an agent, in the file with the next save
    let o = call("project", json!({"op": "recover", "path": j}));
    assert!(o["belongs_to"] == json!(f) && o["note"].to_string().contains("save_as"), "{o}");
    call("project", json!({"op": "save_as", "path": f, "overwrite": true}));
    assert!(note(&f) == "ana 1" && !j.exists());
    let names: Vec<String> = unsaved::of_file(&f).iter().map(|w| note(&w.file)).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    // the start panel: what a person had a part in comes first
    let mut w = Win::start();
    w.go(Then::New("untitled".into()));
    edit(w.doc(), "person", "untitled 1");
    w.files.tick(false, false, 60.0);
    w.kept("untitled 1");
    w.crash();
    let l: Vec<String> = files::left_behind().iter().map(|w| note(&w.file)).collect();
    assert!(l[0] == "untitled 1" && l.len() == 3, "{l:?}");
    let x = server(&f);
    edit(&x, "agent:lin", "newer");
    x.autosave().unwrap().unwrap();
    drop(x);
    let l: Vec<String> = files::left_behind().iter().map(|w| note(&w.file)).collect();
    assert!(l[0] == "untitled 1" && l.contains(&"newer".to_string()) && l.len() == 4, "{l:?}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Work without a file: goes on in the session that takes it up, and is there once.
#[test]
fn work_without_a_file() {
    let _home = Home::new();
    let mut w = Win::start();
    w.go(Then::New("untitled".into()));
    let j = w.edit("one");
    w.crash();
    let mut w = Win::start();
    assert!(w.restored && w.doc().snapshot().notes == "one" && w.doc().dirty());
    let k = w.edit("two");
    assert!(k != j && files::left_behind().iter().all(|x| note(&x.file) != "two"), "it is open");
    until("a person goes on with it: it is all in the new one", || !j.exists());
    assert_eq!(texts(&unsaved::all()).into_keys().collect::<Vec<_>>(), ["two"]);
    // in order: it is offered, once
    w.quit();
    let l = files::left_behind();
    assert!(l.len() == 1 && l[0].of.is_none() && note(&l[0].file) == "two");
    let w = Win::start();
    assert!(!w.restored);
    w.go(Then::Journal(l[0].file.clone()));
    assert!(w.doc().snapshot().notes == "two");
    // and not wanted: out of sight, kept for a month
    w.files.leave(Then::Close, false, true);
    assert!(w.files.flush(LIMIT));
    until("thrown away", || unsaved::all().iter().all(|x| x.open.is_some() || note(&x.file) != "two") || files::left_behind().len() <= 1);
    w.quit();
    std::fs::read_dir(support_dir().join("Removed")).unwrap().flatten().find(|e| note(&e.path()) == "one").expect("kept for a month");
}
/// What is taken back, and what is saved, leaves nothing that is offered later.
#[test]
fn what_is_done_with_is_not_offered() {
    let _home = Home::new();
    let d = dir("done");
    let f = d.join("film.pounce");
    film(&f, "film");
    let mut w = Win::start();
    w.open(&f);
    let j = w.edit("one");
    assert!(w.doc().undo());
    w.files.tick(false, false, 60.0);
    until("taken back", || !j.exists());
    let j = w.edit("two");
    w.save();
    assert!(!j.exists());
    // left without saving is saved, as ever
    w.edit("three");
    w.go(Then::New("next".into()));
    assert!(note(&f) == "three" && files::left_behind().is_empty());
    w.quit();
    assert!(unsaved::all().is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}

/// Left at once after the edit: the last of it is in the journal. And what an agent leaves in the window is there once.
#[test]
fn what_is_left_is_kept_to_its_last_edit() {
    let _home = Home::new();
    let d = dir("left");
    let f = d.join("film.pounce");
    film(&f, "film");
    for n in 0..20 {
        let w = Win::start();
        w.go(Then::New("untitled".into()));
        let text = format!("untitled {n}");
        edit(w.doc(), "person", &text);
        w.go(Then::Open { path: f.clone(), any_version: false, recovery: None });
        assert!(texts(&unsaved::all()).contains_key(&text), "{text}");
        let there = unsaved::all().len();
        // not wanted: gone to the place of what is thrown away, also when it was not in the journal yet
        w.go(Then::New("untitled".into()));
        let text = format!("thrown away {n}");
        edit(w.doc(), "person", &text);
        if n % 2 == 0 {
            w.kept(&text);
        }
        w.files.leave(Then::Open { path: f.clone(), any_version: false, recovery: None }, false, true);
        assert!(w.files.flush(LIMIT));
        assert!(!texts(&unsaved::all()).contains_key(&text), "{text}");
        assert!(std::fs::read_dir(support_dir().join("Removed")).unwrap().flatten().any(|e| note(&e.path()) == text), "{text}: to its last edit");
        assert!(unsaved::all().len() == there, "{n}");
        w.quit();
        assert!(unsaved::all().len() == there, "{n}: the end {:?}", texts(&unsaved::all()));
    }
    assert_eq!(unsaved::all().len(), 20);
    let in_autosave = std::fs::read_dir(unsaved::folder()).map_or(0, |d| d.count());
    assert_eq!(in_autosave, 0, "it is in the journal, and nowhere else");
    unsaved::all().iter().for_each(|w| drop(unsaved::forget(&w.file).unwrap()));
    // an agent opens something else in the window: what the person made and did not save is given up with their word only (nothing is changed
    // without it), and is kept
    let mut w = Win::start();
    w.open(&f);
    let j = w.edit("ana");
    let (agent, opened) = (Ctx { actor: "agent:lin", ..Ctx::none() }, w.doc().opened());
    let e = w.app.call(&agent, "project", json!({"op": "new"})).map(drop).unwrap_err();
    assert!(format!("{e:#}").contains("discard=true") && w.doc().opened() == opened && w.doc().snapshot().notes.to_string() == "ana", "{e:#}");
    let o = w.app.call(&agent, "project", json!({"op": "new", "discard": true})).unwrap().json;
    let kept = PathBuf::from(o["previous_autosaved_to"].as_str().unwrap());
    let v = unsaved::of_file(&f);
    assert!(v.len() == 1 && v[0].file == kept && note(&kept) == "ana" && v[0].who == ["person"], "{v:?}");
    let v = w.open(&f);
    assert!(v.len() == 1 && v[0].file == kept);
    // the next opening in the same window has a journal of its own
    let k = w.edit("again");
    assert!(k != j && note(&j) == "ana" && note(&k) == "again");
    w.save();
    assert!(note(&f) == "again" && note(&j) == "ana" && !k.exists());
    w.go(Then::Journal(kept.clone()));
    w.save();
    assert!(note(&f) == "ana" && unsaved::all().is_empty(), "{:?}", unsaved::all());
    // "Don't Save" of what could not be written into its file
    w.edit("thrown away");
    w.files.forget();
    assert!(w.files.flush(LIMIT));
    w.quit();
    assert!(note(&f) == "ana" && unsaved::all().is_empty(), "{:?}", unsaved::all());
    assert!(std::fs::read_dir(support_dir().join("Removed")).unwrap().flatten().any(|e| note(&e.path()) == "thrown away"));
    std::fs::remove_dir_all(&d).unwrap();
}
/// G3, G6 and G15 of round 16 in the window: what is kept is opened as a copy, work of a film that was moved goes back into it, and what an older state is
/// saved over stays.
#[test]
fn what_is_kept_is_a_copy() {
    let _home = Home::new();
    let d = dir("copy");
    let (f, g) = (d.join("film.pounce"), d.join("other/moved.pounce"));
    film(&f, "film");
    let mut w = Win::start();
    w.open(&f);
    for n in 0..4 {
        w.edit(&format!("saved {n}"));
        w.save();
    }
    let backup = saves_of(&f).join("1.pounce");
    let bytes = std::fs::read(&backup).unwrap();
    assert_eq!(note(&backup), "saved 2");
    let e = w.go(Then::Open { path: backup.clone(), any_version: false, recovery: None });
    assert!(e.iter().any(|e| matches!(e, FileEvent::Copied(n) if n == "film.pounce")), "{e:?}");
    assert!(w.doc().path().is_none() && w.doc().snapshot().notes == "saved 2" && files::left_behind().is_empty());
    w.save();
    let e = w.files.events();
    assert!(e.iter().any(|e| matches!(e, FileEvent::SaveFailed { reason, .. } if reason.contains("film.pounce"))), "{e:?}");
    assert!(std::fs::read(&backup).unwrap() == bytes && note(&f) == "saved 3");
    // an older one in its place, and saved: what stood there stays, whatever is saved after it
    w.go(Then::Version { path: f.clone(), version: backup.clone() });
    w.edit("from an older one");
    w.save();
    let e = w.files.events();
    let Some(FileEvent::Apart(apart)) = e.iter().find(|e| matches!(e, FileEvent::Apart(_))) else { panic!("{e:?}") };
    for n in 0..12 {
        w.edit(&format!("later {n}"));
        w.save();
    }
    assert!(note(apart) == "saved 3" && w.files.events().iter().all(|e| !matches!(e, FileEvent::Apart(_))));
    // work of a film that was moved while it was closed
    let x = server(&f);
    edit(&x, "agent:lin", "lin");
    let a = x.autosave().unwrap().unwrap();
    drop(x);
    w.go(Then::New("untitled".into()));
    std::fs::create_dir_all(g.parent().unwrap()).unwrap();
    std::fs::rename(&f, &g).unwrap();
    let v = w.open(&g);
    assert!(v.len() == 1 && v[0].file == a, "{v:?}");
    w.go(Then::Journal(a.clone()));
    assert!(w.doc().path() == Some(g.clone()) && w.doc().snapshot().notes == "lin");
    w.save();
    assert!(note(&g) == "lin" && !a.exists() && note(&saves_of(&g).join("1.pounce")) == "later 11");
    assert!(std::fs::read_dir(saves_of(&g)).unwrap().flatten().any(|e| note(&e.path()) == "saved 3"), "its versions came along");
    std::fs::remove_dir_all(&d).unwrap();
}
/// An agent edits while a person opens something else in the window.
#[test]
fn no_edit_of_an_agent_is_lost_at_the_moment_of_a_switch() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    let _home = Home::new();
    let d = dir("moment");
    let files: Vec<PathBuf> = (0..2).map(|k| d.join(format!("f{k}.pounce"))).collect();
    files.iter().for_each(|f| film(f, "film"));
    let w = Win::start();
    w.open(&files[0]);
    let (stop, done, last) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), Arc::new(std::sync::Mutex::new(BTreeMap::<u64, String>::new())));
    let t = {
        let (doc, stop, done, last) = (w.doc().clone(), stop.clone(), done.clone(), last.clone());
        std::thread::spawn(move || {
            let mut n = 0;
            while !stop.load(Ordering::Acquire) {
                n += 1;
                let (o, text) = (doc.opened(), format!("edit {n}"));
                if acting_as("agent:b", || doc.edit_in(Some(o), None, "note", "", |p| { p.notes = text.clone(); Ok(()) })).is_ok() {
                    last.lock().unwrap().insert(o, text);
                    done.fetch_add(1, Ordering::AcqRel);
                }
                std::thread::yield_now();
            }
        })
    };
    let two = || {
        let before = done.load(Ordering::Acquire);
        until("edits", || done.load(Ordering::Acquire) >= before + 2)
    };
    for k in 0..30 {
        two();
        let opened = w.doc().opened();
        match k % 4 {
            0 => drop(w.go(Then::New("untitled".into()))),
            1 => {
                let x = server(&files[1]);
                edit(&x, "agent:out", &format!("work {k}"));
                let a = x.autosave().unwrap().unwrap();
                drop(x);
                drop(w.go(Then::Journal(a)))
            }
            _ => drop(w.open(&files[k % 2])),
        }
        two();
        assert!(w.doc().opened() > opened, "{k}");
        let did = last.lock().unwrap().get(&opened).cloned().unwrap();
        let there = texts(&unsaved::all());
        assert!(there.contains_key(&did) || files.iter().any(|f| note(f) == did), "switch {k}: {did} {there:?} {:?} {:?}", files.iter().map(|f| note(f)).collect::<Vec<_>>(), std::fs::read_dir(support_dir().join("Autosave")).into_iter().flatten().flatten().map(|e| { let s = std::fs::read_to_string(e.path()).unwrap(); (e.path(), s[..700.min(s.len())].to_string(), note(&e.path())) }).collect::<Vec<_>>());
    }
    stop.store(true, Ordering::Release);
    t.join().unwrap();
    std::fs::remove_dir_all(&d).unwrap();
}

// ------------------------------------------------------------------ at random
struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}
/// A window that is opened and closed and crashes, with an agent in it, beside sessions of agents without a window: what was left in no file is there.
#[test]
fn a_window_and_agents_at_random() {
    let seeds: u64 = std::env::var("PN_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(8);
    let mut seen: BTreeMap<&'static str, usize> = Default::default();
    for seed in 1..=seeds {
        let _home = Home::new();
        let d = dir(&format!("random-{seed}"));
        let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let files: Vec<PathBuf> = (0..2).map(|k| d.join(format!("f{k}.pounce"))).collect();
        files.iter().enumerate().for_each(|(k, f)| film(f, &format!("f{k}")));
        let (mut win, mut other): (Option<Win>, Option<Arc<Document>>) = (None, None);
        // what was left somewhere, and was not seen in a file since; what was thrown away with a word
        let (mut out, mut words, mut n, mut log) = (BTreeSet::<String>::new(), BTreeSet::<String>::new(), 0, vec![]);
        // what a person took up: it is out of sight when it was saved, or all in the journal
        let mut taken = BTreeSet::<String>::new();
        let now = |d: &Document| d.dirty().then(|| d.snapshot().notes.to_string()).filter(|t| !t.is_empty());
        for step in 0..200 {
            let op = ["start", "edit", "edit", "agent's edit", "open", "new", "save", "undo", "thrown away", "agent opens", "agent throws away", "take up", "quit", "crash", "other edits", "other crashes", "other saves", "remove"][g.n(18)];
            let f = files[g.n(2)].clone();
            n += 1;
            let text = format!("{seed}.{n}");
            match (op, &mut win, &mut other) {
                ("start", w @ None, _) => {
                    let x = Win::start();
                    taken.insert(x.doc().snapshot().notes.to_string());
                    *w = Some(x)
                }
                ("edit", Some(w), _) => drop(w.edit(&text)),
                ("agent's edit", Some(w), _) => {
                    edit(w.doc(), "agent:in", &text);
                    if g.n(2) == 0 {
                        w.kept(&text);
                    }
                }
                ("open" | "new", Some(w), _) => {
                    let t = now(w.doc());
                    let opened = w.doc().opened();
                    w.go(if op == "open" { Then::Open { path: f, any_version: false, recovery: None } } else { Then::New("untitled".into()) });
                    if w.doc().opened() > opened {
                        out.extend(t);
                    }
                }
                ("save", Some(w), _) if w.doc().path().is_some() => w.save(),
                ("undo", Some(w), _) => {
                    w.doc().undo();
                    w.files.tick(false, false, 60.0);
                }
                ("thrown away", Some(w), _) => {
                    let (t, opened) = (now(w.doc()), w.doc().opened());
                    w.files.leave(Then::Open { path: f, any_version: false, recovery: None }, false, true);
                    assert!(w.files.flush(LIMIT));
                    if w.doc().opened() > opened {
                        words.extend(t);
                    }
                }
                ("agent opens" | "agent throws away", Some(w), _) => {
                    let (t, others, opened) = (now(w.doc()), w.doc().unsaved_of_others("agent:in"), w.doc().opened());
                    let discard = op == "agent throws away";
                    let r = w.app.call(&Ctx { actor: "agent:in", ..Ctx::none() }, "project", json!({"op": "open", "path": f, "discard": discard}));
                    // what others made here and did not save is given up with their word only (discard=true): without it nothing changes
                    if !discard && !others.is_empty() {
                        let e = r.map(drop).unwrap_err();
                        assert!(format!("{e:#}").contains("discard=true") && w.doc().opened() == opened && now(w.doc()) == t, "seed {seed} step {step}: {e:#}");
                    } else {
                        let o = r.unwrap().json;
                        match t {
                            Some(t) if discard && others.is_empty() => drop(words.insert(t)),
                            Some(t) => {
                                assert!(o["previous_autosaved_to"].as_str().is_some_and(|k| note(Path::new(k)) == t), "seed {seed} step {step}: {t} {o}");
                                out.insert(t);
                            }
                            None => {}
                        }
                    }
                }
                ("take up", Some(w), _) => {
                    let v: Vec<Work> = unsaved::all().into_iter().filter(|x| x.open.is_none()).collect();
                    if !v.is_empty() {
                        let (t, opened) = (now(w.doc()), w.doc().opened());
                        w.go(Then::Journal(v[g.n(v.len())].file.clone()));
                        if w.doc().opened() > opened {
                            taken.insert(w.doc().snapshot().notes.to_string());
                            out.extend(t);
                        }
                    }
                }
                ("quit" | "crash", w @ Some(_), _) => {
                    let w = w.take().unwrap();
                    let t = now(w.doc());
                    if op == "quit" {
                        w.quit()
                    } else {
                        if let Some(t) = &t {
                            // (a quarter of a second after the last edit)
                            until("kept", || texts(&unsaved::all()).contains_key(t));
                        }
                        w.crash()
                    }
                    out.extend(t);
                }
                ("other edits", _, o) => {
                    let x = o.get_or_insert_with(|| server(&f));
                    edit(x, "agent:out", &text);
                    x.autosave().unwrap().unwrap();
                }
                ("other crashes", _, o @ Some(_)) => out.extend(now(&o.take().unwrap())),
                ("other saves", _, Some(x)) => _ = acting_as("agent:out", || x.save(None)),
                ("remove", _, _) if g.n(3) == 0 => {
                    let v: Vec<Work> = unsaved::all().into_iter().filter(|x| x.open.is_none()).collect();
                    if !v.is_empty() {
                        let w = &v[g.n(v.len())];
                        words.insert(note(&w.file));
                        assert!(files::remove(&w.file));
                    }
                }
                _ => continue,
            }
            *seen.entry(op).or_default() += 1;
            log.push(op);
            let there = texts(&unsaved::all());
            let open: BTreeSet<String> = win.iter().map(|w| w.doc()).chain(&other).map(|d| d.snapshot().notes.to_string()).collect();
            let aside: BTreeSet<String> = std::fs::read_dir(support_dir().join("Removed")).into_iter().flatten().flatten().map(|e| note(&e.path())).collect();
            out.retain(|t| {
                let gone_on_with = taken.contains(t) && aside.contains(t);
                let in_file = files.iter().any(|f| note(f) == *t || std::fs::read_dir(saves_of(f)).into_iter().flatten().flatten().any(|e| note(&e.path()) == *t));
                assert!(in_file || gone_on_with || there.contains_key(t) || words.contains(t) || open.contains(t), "seed {seed} step {step} ({op}): {t} is gone\n{there:?}\n{log:?}");
                !in_file && !gone_on_with && !words.contains(t)
            });
            // with what is open and not saved, by the way: in the journal within a moment
            if let Some(t) = win.as_ref().and_then(|w| now(w.doc())).filter(|t| !words.contains(t)) {
                let end = log.len().saturating_sub(12);
                until(&format!("seed {seed} step {step}: {t} is not in the journal, after {:?}", &log[end..]), || texts(&unsaved::all()).contains_key(&t));
            }
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    assert!(seen.len() == 17 && seen.values().all(|n| *n > 1), "{seen:?}");
}

// ------------------------------------------------------------------ killed
fn act(d: &Path) {
    let (f, g) = (d.join("film.pounce"), d.join("other.pounce"));
    let say = |l: &str| {
        use std::io::Write;
        writeln!(std::fs::File::options().append(true).create(true).open(d.join("said")).unwrap(), "{l}").unwrap()
    };
    let mut w = Win::start();
    w.open(&f);
    w.edit("ana 0");
    say("+ana 0");
    say("-ana 0 saved");
    w.save();
    w.edit("ana 1");
    say("+ana 1");
    say("-ana 1");
    w.doc().undo();
    w.files.tick(false, false, 60.0);
    until("taken back", || unsaved::all().iter().all(|x| note(&x.file) != "ana 1"));
    w.edit("ana 2");
    say("+ana 2");
    // left: it is saved, then the other one opens, and work without a file
    say("-ana 2 saved");
    w.open(&g);
    w.go(Then::New("untitled".into()));
    w.edit("untitled");
    say("+untitled");
    // and what an agent left is taken up and saved
    let s = server(&g);
    edit(&s, "agent:lin", "lin");
    s.autosave().unwrap().unwrap();
    drop(s);
    say("+lin");
    let v = w.open(&g);
    let x = v.iter().find(|x| note(&x.file) == "lin").unwrap();
    w.go(Then::Journal(x.file.clone()));
    say("-lin saved g");
    w.save();
    w.edit("last");
    say("+last");
}
#[test]
fn the_child() {
    let (Some(d), Ok(n)) = (std::env::var_os("PN_KILL_DIR"), std::env::var("PN_KILL_AT")) else { return };
    fault::die_at(n.parse().unwrap());
    act(Path::new(&d));
    fault::die_at(0);
}
#[test]
fn killed_at_every_step() {
    let mut steps = 0;
    // every fifth of them; PN_KILL_ALL: every one (two minutes)
    let by = if std::env::var_os("PN_KILL_ALL").is_some() { 1 } else { 5 };
    for at in (1..2000u64).step_by(by) {
        let d = dir("kill");
        let home = Home::new();
        let (f, g) = (d.join("film.pounce"), d.join("other.pounce"));
        film(&f, "film");
        film(&g, "other");
        let s = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "the_child", "--quiet"])
            .env("PN_KILL_DIR", &d)
            .env("PN_KILL_AT", at.to_string())
            .env("POUNCE_HOME", home.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        let (mut out, mut last) = (BTreeSet::new(), String::new());
        for l in std::fs::read_to_string(d.join("said")).unwrap_or_default().lines() {
            last = l.to_string();
            let t = l[1..].split(" saved").next().unwrap().to_string();
            if l.starts_with('+') { drop(out.insert(t)) } else { drop(out.remove(&t)) }
        }
        let there = texts(&unsaved::all());
        for t in &out {
            assert!(there.contains_key(t), "step {at}: {t} is gone; {last}; {there:?}");
        }
        if let Some((t, at_g)) = last.strip_prefix('-').and_then(|l| l.split_once(" saved")) {
            let file = if at_g.is_empty() { &f } else { &g };
            assert!(there.contains_key(t) || note(file) == t, "step {at}: {t} is neither in the file nor kept");
        }
        // the next start: what the last session had is back; everything else is still there; and an edit and a save of it write over nothing
        let others: BTreeMap<PathBuf, Vec<u8>> = unsaved::all().iter().map(|w| (w.file.clone(), std::fs::read(&w.file).unwrap())).collect();
        let mut w = Win::start();
        let back = w.doc().snapshot().notes.to_string();
        w.open(&g);
        w.edit("next");
        w.save();
        let there = texts(&unsaved::all());
        let aside: BTreeSet<String> = std::fs::read_dir(support_dir().join("Removed")).into_iter().flatten().flatten().map(|e| note(&e.path())).collect();
        for t in &out {
            let in_file = [&f, &g].iter().any(|f| note(f) == *t || std::fs::read_dir(saves_of(f)).into_iter().flatten().flatten().any(|e| note(&e.path()) == *t));
            assert!(there.contains_key(t) || in_file, "step {at}: {t} is gone after the next session; back: {back}; {there:?} {aside:?}");
        }
        for (p, b) in &others {
            let now = std::fs::read(p).ok();
            assert!(now.is_none() || now.as_ref() == Some(b), "step {at}: {} is written over", p.display());
        }
        drop(w);
        std::fs::remove_dir_all(&d).unwrap();
        if s.signal() != Some(9) {
            assert!(s.success(), "step {at}: {s}");
            break;
        }
        steps = at;
    }
    assert!(steps > 60, "{steps}");
}

// ------------------------------------------------------------------ on screen
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(lang: Lang) -> (Rig, PathBuf) {
        set_thread_lang(Some(lang));
        let _home = Home::new();
        let d = dir(&format!("screen-{lang:?}"));
        let f = d.join("Trip.pounce");
        film(&f, "Trip");
        film(&d.join("empty.pounce"), "empty");
        let app = App::new(Engine::new());
        app.engine.doc.open(&d.join("empty.pounce")).unwrap();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir: d, _home };
        r.settle();
        (r, f)
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        for _ in 0..1000 {
            if f(self) {
                return;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}: {}", self.h.tree().dump());
    }
    fn open(&mut self, f: &Path) {
        let opened = self.sh.s.app.engine.doc.opened();
        let Rig { sh, h, .. } = self;
        pn_views::verbs::document::open(&mut sh.s, &mut h.ui, f.to_path_buf());
        self.until("open", |r| r.sh.s.app.engine.doc.opened() > opened && !r.sh.s.files.busy());
        self.settle();
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}
#[test]
fn a_person_is_told_once_and_has_it_back() {
    for (lang, one, two, have, remove, older) in [
        (Lang::En, "Work on this project is in no file: lin, 3 edits, ", "Work on this project is in no file: 2 times, last mo, one edit, ", "Restore", "Remove", "The file was saved after this"),
        (Lang::Zh, "此项目有未存储的改动：lin, 3 处改动，", "此项目有 2 份未存储的改动，最近一份：mo, 1 处改动，", "恢复", "移除", "文件在此之后存储过"),
    ] {
        let (mut r, f) = Rig::new(lang);
        let work = |who: &str, n: usize| {
            let x = server(&f);
            (0..n).for_each(|k| edit(&x, who, &format!("{who} {k}")));
            x.autosave().unwrap().unwrap()
        };
        let a = work("agent:lin", 3);
        let n = r.said().len();
        r.open(&f);
        let t = r.said()[n..].to_vec();
        assert!(t.iter().filter(|t| t.starts_with(one)).count() == 1, "{t:?}");
        // the list: whose it is; had back, in the file, which is not written before it is saved
        let file = std::fs::read(&f).unwrap();
        r.cmd("unsaved.show");
        let d = r.h.tree().dump();
        assert!(d.contains("lin") && d.contains(have) && d.contains(remove) && !d.contains(older), "{d}");
        r.run(&format!("click {have}"));
        r.until("had back", |r| r.sh.s.app.engine.doc.snapshot().notes == "agent:lin 2" && !r.sh.s.files.busy());
        r.settle();
        assert!(r.sh.s.app.engine.doc.dirty() && r.sh.s.app.engine.doc.path() == Some(f.clone()) && std::fs::read(&f).unwrap() == file && a.exists());
        r.cmd("project.save");
        r.until("saved", |r| !r.sh.s.files.unsaved() && !r.sh.s.files.busy());
        assert!(note(&f) == "agent:lin 2" && !a.exists() && std::fs::read(saves_of(&f).join("1.pounce")).unwrap() == file);
        // two of them; one is older than the file, and is removed
        let (b, c) = (work("agent:lin", 1), work("agent:mo", 1));
        let back = |f: &Path, secs: u64| std::fs::File::options().write(true).open(f).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(secs)).unwrap();
        back(&b, 5000);
        let e = r.dir.join("empty.pounce");
        r.open(&e);
        let n = r.said().len();
        r.open(&f);
        let t = r.said()[n..].to_vec();
        assert!(t.iter().filter(|t| t.starts_with(two)).count() == 1, "{t:?}");
        r.cmd("unsaved.show");
        assert!(r.h.tree().dump().contains(older), "{}", r.h.tree().dump());
        let rows = r.h.tree().nodes.iter().filter(|n| n.path.contains("popup") && n.path.ends_with("row")).count();
        assert!(rows >= 2, "{}", r.h.tree().dump());
        // (the first row is the newest)
        r.run(&format!("click {remove}"));
        assert!(!c.exists() && b.exists(), "{}", r.h.tree().dump());
        r.run("key escape");
        // opened again: the other one
        r.open(&e);
        let n = r.said().len();
        r.open(&f);
        assert!(r.said()[n..].iter().any(|t| t.contains("lin")), "{:?}", &r.said()[n..]);
        // nothing is unsaved: nothing is said
        unsaved::forget(&b).unwrap();
        r.open(&e);
        let n = r.said().len();
        r.open(&f);
        assert!(r.said()[n..].iter().all(|t| !t.contains("lin")), "{:?}", &r.said()[n..]);
    }
}
