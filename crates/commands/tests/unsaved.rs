//! What is in no file, through the commands (F1 and F5 of V-6, round 15): it is named, had back, thrown away with a word, and no way of opening something
//! else loses any of it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::{load_project, saves_of};
use pn_model::unsaved;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-unsaved-commands-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn call(app: &App, who: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, who: &str, a: Value) -> Value {
    call(app, who, "project", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
}
fn no(app: &App, who: &str, a: Value) -> String {
    format!("{:#}", call(app, who, "project", a.clone()).err().unwrap_or_else(|| panic!("{a} was done")))
}
fn note(f: &Path) -> String {
    load_project(f).map(|p| p.notes.to_string()).unwrap_or_default()
}
fn edit(d: &Document, who: &str, text: &str) {
    acting_as(who, || d.edit("note", "", |p| { p.notes = text.into(); p.lut_dirs = vec![format!("/{text}")]; Ok(()) })).unwrap()
}
fn film(f: &Path) {
    let mut p = Project { name: "film".into(), ..Default::default() };
    p.add_sequence(Sequence::default());
    Document::new(p).save(Some(f)).unwrap();
}

/// Somebody edits while another one opens something else, over and over: what was done is in what is said to be kept.
#[test]
fn no_edit_is_lost_at_the_moment_of_a_switch() {
    let _home = Home::new();
    let app = Arc::new(App::new(Engine::new()));
    let (stop, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
    // (opened, the last edit that was made there)
    let last = Arc::new(Mutex::new(std::collections::BTreeMap::<u64, String>::new()));
    let t = {
        let (doc, stop, done, last) = (app.engine.doc.clone(), stop.clone(), done.clone(), last.clone());
        std::thread::spawn(move || {
            let mut n = 0;
            while !stop.load(Ordering::Acquire) {
                n += 1;
                let (o, text) = (doc.opened(), format!("edit {n}"));
                let made = acting_as("agent:b", || doc.edit_in(Some(o), None, "note", "", |p| { p.notes = text.clone(); Ok(()) })).is_ok();
                if made {
                    last.lock().unwrap().insert(o, text);
                    done.fetch_add(1, Ordering::AcqRel);
                }
            }
        })
    };
    // (the other one stops also when this one fails)
    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release)
        }
    }
    let _stop = Stop(stop.clone());
    let two_more = |k: usize| {
        let (before, end) = (done.load(Ordering::Acquire), std::time::Instant::now() + std::time::Duration::from_secs(60));
        while done.load(Ordering::Acquire) < before + 2 {
            assert!(std::time::Instant::now() < end, "{k}: the other one made no edit in a minute");
            std::thread::yield_now()
        }
    };
    for k in 0..60 {
        two_more(k);
        let opened = app.engine.doc.opened();
        // what agent:b made is given up with a word (280db4db8), and kept all the same
        let o = ok(&app, "agent:a", json!({"op": "new", "name": format!("p{k}"), "discard": true}));
        // (the other one writes down what it has done)
        two_more(k);
        let (did, kept) = (last.lock().unwrap().get(&opened).cloned().unwrap_or_default(), note(Path::new(o["previous_autosaved_to"].as_str().unwrap_or_else(|| panic!("{k}: {o}")))));
        assert_eq!(kept, did, "switch {k}");
    }
    stop.store(true, Ordering::Release);
    t.join().unwrap();
}

/// F1: named with whose it is, had back with a text that is right, and in its file with what was there in the backups.
#[test]
fn it_is_named_and_had_back() {
    let _home = Home::new();
    let d = dir("named");
    let f = d.join("film.pounce");
    film(&f);
    let app = App::new(Engine::new());
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": f}));
    assert!(o["unsaved_work"].is_null() && o["autosaves"].is_null() && o["warnings"].is_null(), "{o}");
    let x = Document::default();
    x.open(&f).unwrap();
    edit(&x, "agent:lin", "one");
    edit(&x, "person", "two");
    let a = x.autosave().unwrap().unwrap();
    // while another one has it
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": f}));
    assert!(o["unsaved_work"].is_null(), "{o}");
    drop(x);
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": f}));
    let w = &o["unsaved_work"][0];
    assert!(w["autosave"] == json!(a) && w["who"] == json!(["agent:lin", "person"]) && w["edits"] == 2 && w["unix"].as_u64() > Some(1_700_000_000) && w["bytes"].as_u64() > Some(100), "{o}");
    assert!(w["recover"] == json!(format!("project(op=recover, path={})", a.display())) && w["file_is_newer"].is_null(), "{o}");
    assert!(o["warnings"].to_string().contains("agent:lin, person, 2 edits"), "{o}");
    // its own work has another name, and what it leaves is that state later as well
    edit(&app.engine.doc, "agent:mo", "mo");
    let k = ok(&app, "agent:mo", json!({"op": "new"}))["previous_autosaved_to"].as_str().map(PathBuf::from).unwrap();
    assert!(k != a && note(&a) == "two" && note(&k) == "mo");
    ok(&app, "agent:mo", json!({"op": "open", "path": f}));
    edit(&app.engine.doc, "agent:mo", "mo again");
    let k2 = ok(&app, "agent:mo", json!({"op": "new"}))["previous_autosaved_to"].as_str().map(PathBuf::from).unwrap();
    assert!(k2 != k && note(&k) == "mo" && note(&k2) == "mo again");
    // had back
    let before = std::fs::read(&f).unwrap();
    let o = ok(&app, "agent:mo", json!({"op": "recover", "path": a}));
    let t = o["note"].as_str().unwrap();
    assert!(o["belongs_to"] == json!(f) && o["file_is_newer"].is_null() && t.starts_with("unsaved work of") && t.contains("backups") && a.exists() && std::fs::read(&f).unwrap() == before, "{o}");
    let o = ok(&app, "agent:mo", json!({"op": "save_as", "path": f, "overwrite": true}));
    assert!(o["no_longer_unsaved"] == json!(a) && !a.exists() && note(&f) == "two" && std::fs::read(saves_of(&f).join("1.pounce")).unwrap() == before, "{o}");
    // the file is newer now than the others: it says so, and does not call the older one the state to put there without a word
    std::fs::File::options().write(true).open(&f).unwrap().set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": f}));
    assert!(o["unsaved_work"].as_array().unwrap().len() == 2 && o["unsaved_work"].as_array().unwrap().iter().all(|w| w["file_is_newer"] == true), "{o}");
    let o = ok(&app, "agent:mo", json!({"op": "recover", "path": k}));
    let t = o["note"].as_str().unwrap();
    assert!(o["file_is_newer"] == true && t.contains("the file is newer") && t.contains("may hold other work that is not here") && t.contains("another path keeps both") && !t.starts_with("unsaved work of"), "{o}");
    let e = format!("{:#}", call(&app, "agent:mo", "project", json!({"op": "save"})).unwrap_err());
    assert!(e.contains("path") || e.contains("save_as"), "{e}");
    assert!(note(&f) == "two");
    // the list: how many, how much
    let o = ok(&app, "agent:mo", json!({"op": "recover"}));
    let all = o["autosaves"].as_array().unwrap();
    assert!(o["count"] == all.len() && o["bytes"].as_u64() == Some(all.iter().map(|x| x["bytes"].as_u64().unwrap()).sum()), "{o}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Thrown away: with the word of who made it, and it is said where it is.
#[test]
fn it_is_thrown_away_by_who_made_it() {
    let _home = Home::new();
    let app = App::new(Engine::new());
    let left = |who: &str, text: &str| {
        edit(&app.engine.doc, who, text);
        ok(&app, who, json!({"op": "new"}))["previous_autosaved_to"].as_str().map(PathBuf::from).unwrap()
    };
    let (lin, ana) = (left("agent:lin", "lin"), left("person", "ana"));
    for (who, f, of) in [("agent:mo", &lin, "agent:lin"), ("agent:mo", &ana, "person"), ("agent:lin", &ana, "person")] {
        let e = no(&app, who, json!({"op": "forget", "path": f}));
        assert!(e.contains(&format!("the work of {of}")) && e.contains("discard=true") && f.exists(), "{e}");
    }
    let o = ok(&app, "agent:lin", json!({"op": "forget", "path": lin}));
    assert!(!lin.exists() && note(Path::new(o["kept_in"].as_str().unwrap())) == "lin" && o["kept_for"] == "30 days", "{o}");
    ok(&app, "agent:lin", json!({"op": "forget", "path": ana, "discard": true}));
    assert!(!ana.exists());
    let e = no(&app, "agent:lin", json!({"op": "forget", "path": "/nothing.pounce"}));
    assert!(e.contains("project(op=recover) lists"), "{e}");
    let ana = left("person", "ana");
    ok(&app, "person", json!({"op": "forget", "path": ana}));
    // one's own, in the open project
    edit(&app.engine.doc, "agent:lin", "mine");
    let a = app.engine.doc.autosave().unwrap().unwrap();
    let o = ok(&app, "agent:lin", json!({"op": "new", "discard": true}));
    assert!(o["previous_autosaved_to"].is_null() && !a.exists() && note(Path::new(o["discarded_to"].as_str().unwrap())) == "mine", "{o}");
    // and what is also somebody else's is kept
    edit(&app.engine.doc, "person", "ana's");
    edit(&app.engine.doc, "agent:lin", "both");
    let o = ok(&app, "agent:lin", json!({"op": "new", "discard": true}));
    assert!(note(Path::new(o["previous_autosaved_to"].as_str().unwrap())) == "both" && o["warnings"].to_string().contains("also the work of person"), "{o}");
    // a person may
    edit(&app.engine.doc, "agent:lin", "lin's");
    let o = ok(&app, "cli", json!({"op": "new", "discard": true}));
    assert!(o["previous_autosaved_to"].is_null(), "{o}");
}
/// A film that was deleted: what there is of it is said, and it comes back to its own place as what it is.
#[test]
fn a_deleted_film_comes_back() {
    for how in ["work", "backup", "version", "nothing"] {
        let _home = Home::new();
        let d = dir("back");
        let f = d.join("film.pounce");
        film(&f);
        let app = App::new(Engine::new());
        ok(&app, "agent:lin", json!({"op": "open", "path": f}));
        for n in 0..4 {
            edit(&app.engine.doc, "agent:lin", &format!("saved {n}"));
            ok(&app, "agent:lin", json!({"op": "save"}));
        }
        edit(&app.engine.doc, "agent:lin", "work");
        let w = ok(&app, "agent:lin", json!({"op": "new"}))["previous_autosaved_to"].as_str().unwrap().to_string();
        let own = || pn_commands::versions::of_file(&f).own.iter().map(|p| note(&p.path)).collect::<std::collections::BTreeSet<_>>();
        std::fs::remove_file(&f).unwrap();
        let e = no(&app, "agent:lin", json!({"op": "open", "path": f}));
        assert!(e.contains("is not there") && e.contains("op=versions") && e.contains(&format!("op=recover, path={w}")), "{e}");
        if how == "nothing" {
            // without backups the work is named all the same
            std::fs::remove_dir_all(saves_of(&f)).unwrap();
            let e = no(&app, "agent:lin", json!({"op": "open", "path": f}));
            assert!(!e.contains("op=versions") && e.contains(&format!("op=recover, path={w}")), "{e}");
            continue;
        }
        let o = match how {
            "work" => {
                ok(&app, "agent:lin", json!({"op": "recover", "path": w}));
                ok(&app, "agent:lin", json!({"op": "save_as", "path": f}))
            }
            "backup" => {
                let o = ok(&app, "agent:lin", json!({"op": "open", "path": saves_of(&f).join("1.pounce")}));
                assert!(o["note"].to_string().contains("not there any more"), "{o}");
                ok(&app, "agent:lin", json!({"op": "save_as", "path": f}))
            }
            _ => {
                ok(&app, "agent:lin", json!({"op": "open", "path": f, "version": "backup:1"}));
                ok(&app, "agent:lin", json!({"op": "save", "overwrite": true}))
            }
        };
        assert!(o["warnings"].is_null(), "{how}: {o}");
        // and goes on with its states, in its folder
        edit(&app.engine.doc, "agent:lin", "next");
        ok(&app, "agent:lin", json!({"op": "save"}));
        let v = own();
        assert!(["saved 1", "saved 2"].iter().all(|t| v.contains(*t)) && v.contains(if how == "work" { "work" } else { "saved 2" }), "{how}: {v:?}");
        let folders = std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".saves")).count();
        assert!(folders == 1 && pn_commands::versions::of_file(&f).others.is_empty(), "{how}");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
/// What cannot be reached was not deleted: no rights, a disk that is not connected.
#[test]
fn what_cannot_be_reached_is_not_gone() {
    use std::os::unix::fs::PermissionsExt;
    let _home = Home::new();
    let d = dir("reach");
    let (shut, f, g) = (d.join("shut"), d.join("shut/film.pounce"), d.join("copy.pounce"));
    std::fs::create_dir(&shut).unwrap();
    film(&f);
    std::fs::copy(&f, &g).unwrap();
    let x = Document::default();
    x.open(&f).unwrap();
    edit(&x, "agent:lin", "work");
    x.autosave().unwrap().unwrap();
    drop(x);
    let app = App::new(Engine::new());
    let mode = |m: u32| std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    let e = no(&app, "agent:mo", json!({"op": "open", "path": f}));
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": g}));
    let gone = pn_model::saves::gone(&f);
    mode(0o755);
    assert!(e.contains("ermission denied") && !e.contains("is not there") && !gone, "{e}");
    assert!(o["unsaved_work"].is_null(), "the work of the other one is not offered for its copy: {o}");
    // moved, it may be this one
    std::fs::rename(&f, d.join("moved.pounce")).unwrap();
    assert!(pn_model::saves::gone(&f));
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": d.join("moved.pounce")}));
    assert!(o["unsaved_work"].as_array().is_some_and(|v| v.len() == 1 && v[0]["perhaps"].is_null()), "{o}");
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": g}));
    assert!(o["unsaved_work"].is_null(), "{o}");
    let far = Path::new("/Volumes/pn no such disk/film.pounce");
    assert!(!pn_model::saves::gone(far) && pn_model::saves::now(&app.engine.doc.uuid(), far).is_empty());
    let e = no(&app, "agent:mo", json!({"op": "open", "path": far}));
    assert!(!e.contains("is not there"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Renamed, and another film has the name now: the work is named where the film is, and whether that is newer is asked of it.
#[test]
fn another_film_has_the_name_now() {
    let _home = Home::new();
    let d = dir("name");
    let (f, g) = (d.join("film.pounce"), d.join("renamed.pounce"));
    film(&f);
    let x = Document::default();
    x.open(&f).unwrap();
    edit(&x, "agent:lin", "work");
    let w = x.autosave().unwrap().unwrap();
    drop(x);
    std::fs::rename(&f, &g).unwrap();
    film(&f);
    let app = App::new(Engine::new());
    let o = ok(&app, "agent:mo", json!({"op": "recover"}));
    assert!(o["autosaves"][0]["path"] == json!(w) && o["autosaves"][0]["file_is_newer"].is_null(), "{o}");
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": f}));
    assert!(o["unsaved_work"].is_null(), "{o}");
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": g}));
    assert!(o["unsaved_work"][0]["autosave"] == json!(w) && o["unsaved_work"][0]["file_is_newer"].is_null(), "{o}");
    edit(&app.engine.doc, "agent:mo", "mo");
    std::thread::sleep(std::time::Duration::from_millis(20));
    ok(&app, "agent:mo", json!({"op": "save"}));
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": g}));
    assert!(o["unsaved_work"][0]["file_is_newer"] == true, "{o}");
    let o = ok(&app, "agent:mo", json!({"op": "recover", "path": w}));
    assert!(o["belongs_to"] == json!(g) && o["belonged_to"] == json!(f) && o["file_is_newer"] == true && o["note"].to_string().contains("the file is newer"), "{o}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// Work that can be of two films: it is said, none of them is taken in silence, and none of them is an agent's to write.
#[test]
fn nobody_can_tell_which() {
    let _home = Home::new();
    let d = dir("which");
    let (f, a, b) = (d.join("film.pounce"), d.join("a.pounce"), d.join("b.pounce"));
    film(&f);
    let x = Document::default();
    x.open(&f).unwrap();
    edit(&x, "agent:lin", "work");
    let w = x.autosave().unwrap().unwrap();
    drop(x);
    std::fs::copy(&f, &a).unwrap();
    std::fs::copy(&f, &b).unwrap();
    std::fs::remove_file(&f).unwrap();
    let app = App::new(Engine::new());
    let o = ok(&app, "agent:mo", json!({"op": "recover", "path": w}));
    assert!(o["note"].to_string().contains("nobody can tell") && o["belongs_to"].is_null(), "{o}");
    for x in [&a, &b] {
        let bytes = std::fs::read(x).unwrap();
        let e = no(&app, "agent:mo", json!({"op": "save_as", "path": x, "overwrite": true}));
        assert!(e.contains("a person decides") && std::fs::read(x).unwrap() == bytes, "{e}");
    }
    // what is made of it is work on the film that it was
    edit(&app.engine.doc, "agent:mo", "more");
    let k = ok(&app, "agent:mo", json!({"op": "autosave"}))["autosaved"].as_str().unwrap().to_string();
    assert_eq!(unsaved::read(Path::new(&k)).unwrap().of, Some(f.clone()));
    // one of them is left: a copy as it was, and not the film that was moved
    ok(&app, "agent:mo", json!({"op": "new"}));
    std::fs::remove_file(&b).unwrap();
    let o = ok(&app, "agent:mo", json!({"op": "recover", "path": w}));
    assert!(o["belongs_to"].is_null() && o["note"].to_string().contains("nobody can tell whether"), "{o}");
    no(&app, "agent:mo", json!({"op": "save_as", "path": a, "overwrite": true}));
    // it is named with the film all the same, as what it is
    let o = ok(&app, "agent:mo", json!({"op": "open", "path": a}));
    assert!(o["unsaved_work"].as_array().unwrap().iter().any(|x| x["autosave"] == json!(w) && x["perhaps"].is_string()), "{o}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// A copy of an autosave that somebody has put elsewhere goes back into its film as before.
#[test]
fn a_copy_of_an_autosave_elsewhere() {
    let _home = Home::new();
    let d = dir("elsewhere");
    let f = d.join("film.pounce");
    film(&f);
    let x = Document::default();
    x.open(&f).unwrap();
    edit(&x, "agent:lin", "work");
    let w = x.autosave().unwrap().unwrap();
    drop(x);
    let c = d.join("from the mail.pounce");
    std::fs::copy(&w, &c).unwrap();
    let app = App::new(Engine::new());
    let o = ok(&app, "agent:mo", json!({"op": "recover", "path": c}));
    assert!(o["belongs_to"] == json!(f), "{o}");
    ok(&app, "agent:mo", json!({"op": "save_as", "path": f, "overwrite": true}));
    assert!(note(&f) == "work" && note(&c) == "work");
    std::fs::remove_dir_all(&d).unwrap();
}
/// A state that was put apart is thrown away, also when the film is on another volume than the library.
#[test]
fn it_is_thrown_away_from_another_volume() {
    let _home = Home::new();
    let d = dir("volume");
    let f = d.join("film.pounce");
    film(&f);
    let app = App::new(Engine::new());
    ok(&app, "person", json!({"op": "open", "path": f}));
    for n in 0..3 {
        edit(&app.engine.doc, "person", &format!("saved {n}"));
        ok(&app, "person", json!({"op": "save"}));
    }
    ok(&app, "person", json!({"op": "open", "path": f, "version": "backup:2"}));
    let o = ok(&app, "person", json!({"op": "save"}));
    let kept = PathBuf::from(o["replaced"]["path"].as_str().unwrap());
    let t = o["replaced"]["note"].as_str().unwrap();
    assert!(note(&kept) == "saved 2" && t.contains(&format!("op=forget, path={}", kept.display())), "{t}");
    fault::arm(&format!("another volume {}", kept.display()), 1);
    let o = ok(&app, "person", json!({"op": "forget", "path": kept}));
    let to = PathBuf::from(o["kept_in"].as_str().unwrap());
    assert!(!kept.exists() && note(&to) == "saved 2" && to.starts_with(support_dir().join("Removed")), "{o}");
    assert_eq!(std::fs::read_dir(support_dir().join("Removed")).unwrap().count(), 1, "nothing unfinished stays");
    // and work in the library, as ever
    edit(&app.engine.doc, "person", "work");
    let w = ok(&app, "cli", json!({"op": "new"}))["previous_autosaved_to"].as_str().unwrap().to_string();
    fault::arm(&format!("another volume {w}"), 1);
    let o = ok(&app, "person", json!({"op": "forget", "path": w}));
    assert!(note(Path::new(o["kept_in"].as_str().unwrap())) == "work" && !Path::new(&w).exists(), "{o}");
    std::fs::remove_dir_all(&d).unwrap();
}
/// F5: how many there are, and how much on the disk, is said when there are many.
#[test]
fn many_are_said() {
    let _home = Home::new();
    let app = App::new(Engine::new());
    let mut last = Value::Null;
    for k in 0..120 {
        edit(&app.engine.doc, "agent:lin", &format!("p{k}"));
        last = ok(&app, "agent:lin", json!({"op": "new"}));
        assert!(last["autosaves"].is_null() == (k < unsaved::AUTOSAVES), "{k}: {last}");
    }
    let n = std::fs::read_dir(unsaved::folder()).unwrap().count();
    let bytes: u64 = std::fs::read_dir(unsaved::folder()).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum();
    assert!(n == 120 && last["autosaves"]["count"] == 120 && last["autosaves"]["bytes"] == bytes && last["autosaves"]["note"].to_string().contains("op=forget"), "{last}");
    let o = ok(&app, "agent:lin", json!({"op": "recover"}));
    assert!(o["autosaves"].as_array().unwrap().len() == 100 && o["count"] == 120 && o["bytes"] == bytes && o["note"].to_string().contains("of 120"), "{o}");
}
