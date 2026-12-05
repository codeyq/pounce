//! What takes the place of the open project is ready before anything is let go of: an operation that answers "refused" has changed nothing (Q-045),
//! neither the document nor its history, undo, unsaved state, autosave, lock or the viewer; nothing is left on disk.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One test at a time, in a home of its own: they look at the folder of autosaves, into which other programs save too.
fn alone() -> (Home, parking_lot::MutexGuard<'static, ()>) {
    static ALONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let one = ALONE.lock();
    (Home::new(), one)
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-switch-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // links resolved, as the product sees it
    d.canonicalize().unwrap()
}
fn home() -> PathBuf {
    support_dir()
}
fn call(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    call(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A saved project "mine" with a timeline, unsaved changes, a step that was undone, and the viewer playing.
fn mine(d: &Path) -> Arc<App> {
    // the first file that a process writes in a folder clears away what killed ones left there: before it is looked at
    std::fs::create_dir_all(home().join("Autosave")).unwrap();
    drop(pn_base::output::Output::own(&home().join("Autosave/swept"), pn_base::output::Taken::Number).unwrap());
    let app = App::new(Engine::new());
    // what is tested here fails for other reasons than a missing right
    app.allow("all").unwrap();
    ok(&app, "project", json!({"op": "new", "name": "mine", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "60s"}}));
    ok(&app, "project", json!({"op": "save_as", "path": d.join("mine.pounce")}));
    ok(&app, "marker", json!({"op": "add", "at": "1s", "name": "unsaved"}));
    ok(&app, "marker", json!({"op": "add", "at": "2s", "name": "undone"}));
    ok(&app, "history", json!({"op": "undo"}));
    app.engine.playback.set_sequence(app.project().active_sequence);
    app.engine.playback.play(1.0);
    assert!(app.engine.playback.is_playing());
    app
}
/// Every file below a folder with its content.
fn files(d: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.insert(p.clone(), vec![]);
            out.extend(files(&p))
        } else {
            let mut c = std::fs::read(&p).unwrap_or_default();
            // the lock says when it was last meant
            if p.to_string_lossy().ends_with(".lock") {
                c = format!("pid {}", serde_json::from_slice::<Value>(&c).unwrap_or_default()["pid"]).into_bytes()
            }
            out.insert(p, c);
        }
    }
    out
}
/// Everything that an operation which fails must leave as it was.
#[derive(PartialEq, Debug)]
struct Was {
    p: String,
    path: String,
    uuid: String,
    rev: u64,
    opened: u64,
    history: Vec<(String, bool)>,
    redo: Option<String>,
    dirty: bool,
    playing: bool,
    autosaves: BTreeMap<PathBuf, Vec<u8>>,
    disk: BTreeMap<PathBuf, Vec<u8>>,
}
fn was(app: &App, d: &Path) -> Was {
    let doc = &app.engine.doc;
    let p = doc.snapshot();
    Was {
        p: pn_model::serialize::project_bytes(&p, None).unwrap(),
        path: p.path.clone(),
        uuid: doc.uuid(),
        rev: doc.revision(),
        opened: doc.opened(),
        history: doc.history().iter().map(|h| (h.label.clone(), h.current)).collect(),
        redo: doc.redo_label(),
        dirty: doc.dirty(),
        playing: app.engine.playback.is_playing(),
        autosaves: files(&home().join("Autosave")),
        disk: files(d),
    }
}
/// The same, and where it is not, what.
fn same(before: &Was, after: &Was, what: &str) {
    for (name, a, b) in [("autosaves", &before.autosaves, &after.autosaves), ("files", &before.disk, &after.disk)] {
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "{what}: {name}");
        for (k, v) in a {
            assert!(b.get(k) == Some(v), "{what}: {} changed", k.display());
        }
    }
    let brief = |w: &Was| format!("{} {} rev {} opened {} {:?} redo {:?} dirty {} playing {}", w.path, w.uuid, w.rev, w.opened, w.history, w.redo, w.dirty, w.playing);
    assert_eq!(brief(before), brief(after), "{what}");
    assert!(before == after, "{what}: the project is not what it was");
}
/// The call fails, names the cause, and nothing else happens.
fn refused(app: &App, d: &Path, a: Value, cause: &str) {
    let before = was(app, d);
    let e = match call(app, "project", a.clone()) {
        Ok(v) => panic!("{a} was accepted: {v}"),
        Err(e) => format!("{e:#}"),
    };
    assert!(e.to_lowercase().contains(cause), "{a}: '{cause}' is not in: {e}");
    same(&before, &was(app, d), &format!("{a} ({e})"));
    // it can be worked on as before
    let doc = &app.engine.doc;
    assert!(doc.redo() && doc.undo(), "{a}: undo and redo");
}
fn read_only(d: &Path, on: bool) {
    std::fs::set_permissions(d, std::fs::Permissions::from_mode(if on { 0o555 } else { 0o755 })).unwrap();
}
/// Another process of this computer has the project open.
fn held(project: &Path, pid: u32) -> PathBuf {
    let f = project.with_file_name(format!(".{}.lock", file_name(&project.to_string_lossy())));
    let v = json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": pid, "role": "pounce mcp", "since": 1, "at": 1});
    std::fs::write(&f, v.to_string()).unwrap();
    f
}
/// As the QA lead found it; the cases behind are its relatives.
#[test]
fn a_refused_new_or_close_keeps_the_open_project() {
    let _one = alone();
    let d = dir("new");
    std::fs::write(d.join("file"), "x").unwrap();
    std::fs::create_dir(d.join("shut")).unwrap();
    std::fs::create_dir(d.join("full")).unwrap();
    std::fs::write(d.join("there.pounce"), "somebody's").unwrap();
    std::fs::write(d.join("theirs.pounce"), "somebody's").unwrap();
    std::fs::write(d.join("locked.pounce"), "somebody's").unwrap();
    assert!(std::process::Command::new("/usr/bin/chflags").arg("uchg").arg(d.join("locked.pounce")).status().unwrap().success());
    let mut other = std::process::Command::new("/bin/sleep").arg("120").spawn().unwrap();
    let app = mine(&d);
    // more autosaves of agents than stay, if they are in their file: these are in none
    let one = PathBuf::from(ok(&app, "project", json!({"op": "autosave"}))["autosaved"].as_str().unwrap());
    let more: Vec<PathBuf> = (0..30).map(|n| one.with_file_name(format!("older {n}.pounce"))).collect();
    more.iter().for_each(|f| drop(std::fs::copy(&one, f).unwrap()));
    std::fs::remove_file(&one).unwrap();
    held(&d.join("theirs.pounce"), other.id());
    read_only(&d.join("shut"), true);
    pn_base::output::simulate_full(&d.join("full"), Some(40));
    // (closing has no path: it is refused by its name)
    for op in ["new"] {
        for discard in [false, true] {
            let a = |f: PathBuf, over: bool| json!({"op": op, "name": "other", "path": f, "discard": discard, "overwrite": over});
            for (f, over, cause) in [
                (d.join("file/a.pounce"), false, "not a folder"),
                (d.join("file/deep/a.pounce"), false, "not a folder"),
                (home().join("a.pounce"), false, "keeps for itself"),
                (d.join("there.pounce"), false, "exists"),
                (d.join("theirs.pounce"), true, "another project"),
                (d.join("mine.pounce"), true, "open project"),
                (d.join("shut/a.pounce"), false, "permission denied"),
                (d.join("shut/deep/a.pounce"), false, "permission denied"),
                (d.join("full/a.pounce"), false, "storage space"),
                (d.join("full/deep/er/a.pounce"), false, "storage space"),
                (d.join("locked.pounce"), true, "another project"),
                (d.join("a.mov"), false, "ends in"),
            ] {
                refused(&app, &d, a(f, over), cause);
            }
            refused(&app, &d, json!({"op": op, "rate": "nonsense", "discard": discard}), "is not a frame rate");
            // who may replace another project (an agent may not) is stopped by its lock and by the file
            for (f, cause) in [("theirs.pounce", "is open in pounce mcp"), ("locked.pounce", "not permitted")] {
                let before = was(&app, &d);
                let e = pn_gpu::autorelease(|| app.call(&Ctx { actor: "cli", ..Ctx::none() }, "project", a(d.join(f), true))).err().unwrap_or_else(|| panic!("{f} was replaced"));
                assert!(format!("{e:#}").to_lowercase().contains(cause), "{f}: '{cause}' is not in: {e:#}");
                same(&before, &was(&app, &d), &format!("{f}: {e:#}"));
            }
        }
    }
    // unsaved work that cannot be kept is not given up
    pn_base::output::simulate_full(&home().join("Autosave"), Some(10));
    for a in [json!({"op": "new", "name": "other"}), json!({"op": "new", "name": "other", "path": d.join("new.pounce")}), json!({"op": "close"}), json!({"op": "open", "path": d.join("mine.pounce")})] {
        refused(&app, &d, a, "could not be kept");
    }
    pn_base::output::simulate_full(&home().join("Autosave"), None);
    pn_base::output::simulate_full(&d.join("full"), None);
    // and when it can be done, it is done: kept, written, opened, the lock moved along
    let o = ok(&app, "project", json!({"op": "new", "name": "other", "path": d.join("deep/new.pounce"), "rate": "30"}));
    let kept = PathBuf::from(o["previous_autosaved_to"].as_str().unwrap());
    let k = pn_model::serialize::load_project(&kept).unwrap();
    assert_eq!((k.name.as_str(), k.sequences.values().next().unwrap().markers.len()), ("mine", 1));
    let doc = &app.engine.doc;
    let p = doc.snapshot();
    let f = pn_model::serialize::load_project(&d.join("deep/new.pounce")).unwrap();
    assert_eq!((p.name.as_str(), p.uuid.as_str(), p.default_rate, p.sequences.len()), (f.name.as_str(), f.uuid.as_str(), FrameRate::new(30, 1), 0));
    assert!(!doc.dirty() && doc.changed_on_disk().is_none() && doc.history().len() == 1 && doc.history()[0].label == "New project", "{:?}", doc.history());
    assert!(d.join("deep/.new.pounce.lock").exists() && !d.join(".mine.pounce.lock").exists() && !app.engine.playback.is_playing());
    ok(&app, "timeline", json!({"op": "create", "name": "u"}));
    ok(&app, "project", json!({"op": "save"}));
    // a name without one takes that of its file, as with save_as; what was there goes into the backups
    let new = json!({"op": "new", "path": d.join("deep/new"), "overwrite": true, "discard": true, "name": "x"}).take_path(&d.join("there.pounce"));
    let o = pn_gpu::autorelease(|| app.call(&Ctx { actor: "cli", ..Ctx::none() }, "project", new)).unwrap().json;
    assert_eq!(o["path"].as_str(), d.join("there.pounce").to_str());
    assert_eq!(std::fs::read(d.join(".there.pounce.saves/1.pounce")).unwrap(), b"somebody's");
    let _ = std::fs::remove_file(kept);
    // (none of them made room)
    assert!(more.iter().all(|f| f.exists()));
    more.iter().for_each(|f| _ = std::fs::remove_file(f));
    assert!(std::process::Command::new("/usr/bin/chflags").arg("nouchg").arg(d.join("locked.pounce")).status().unwrap().success());
    other.kill().unwrap();
    other.wait().unwrap();
    read_only(&d.join("shut"), false);
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
trait TakePath {
    fn take_path(self, p: &Path) -> Value;
}
impl TakePath for Value {
    fn take_path(mut self, p: &Path) -> Value {
        self["path"] = json!(p);
        self
    }
}
/// Open and recover read the whole file before anything is let go of.
#[test]
fn what_cannot_be_opened_takes_nobodys_place() {
    let _one = alone();
    let d = dir("open");
    let whole = {
        std::fs::create_dir(d.join("first")).unwrap();
        let app = mine(&d.join("first"));
        std::fs::read_to_string(app.project().path.clone()).unwrap()
    };
    // its threads let go of it when they come round: the lock goes with the last of them
    let t = std::time::Instant::now();
    while d.join("first/.mine.pounce.lock").exists() && t.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for (f, s) in [("half.pounce", &whole[..whole.len() / 2]), ("empty.pounce", ""), ("other.pounce", "{\"format\":\"other\"}"), ("newer.pounce", "{\"format\":\"pounce\",\"version\":99}")] {
        std::fs::write(d.join(f), s).unwrap();
    }
    let app = mine(&d);
    for op in ["open", "recover"] {
        for discard in [false, true] {
            for (f, cause) in [("half.pounce", "not a valid project file"), ("empty.pounce", "not a valid project file"), ("other.pounce", "not a pounce project"), ("newer.pounce", "newer"), ("missing.pounce", "cannot open"), ("", "cannot open")] {
                refused(&app, &d, json!({"op": op, "path": d.join(f), "discard": discard}), cause);
            }
        }
    }
    refused(&app, &d, json!({"op": "restore", "path": d.join("half.pounce")}), "another project");
    refused(&app, &d, json!({"op": "restore", "path": d.join("missing.pounce")}), "not one of the versions");
    // a version of its own that is damaged
    let mine = std::fs::read_to_string(d.join("mine.pounce")).unwrap();
    std::fs::create_dir_all(d.join(".mine.pounce.saves")).unwrap();
    std::fs::write(d.join(".mine.pounce.saves/1.pounce"), &mine[..mine.len() / 2]).unwrap();
    refused(&app, &d, json!({"op": "restore", "path": "backup:1"}), "not a valid project file");
    refused(&app, &d, json!({"op": "open", "path": d.join("mine.pounce"), "version": "backup:1"}), "not a valid project file");
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// An older autosave of the very project that is open: keeping what is open does not write over what is asked for.
#[test]
fn an_autosave_of_the_open_project_is_recovered_as_it_is() {
    let _one = alone();
    let d = dir("recover");
    let app = mine(&d);
    let auto = PathBuf::from(ok(&app, "project", json!({"op": "autosave"}))["autosaved"].as_str().unwrap());
    ok(&app, "marker", json!({"op": "add", "at": "3s", "name": "later"}));
    let o = ok(&app, "project", json!({"op": "recover", "path": auto}));
    let markers = |p: &Project| p.sequences.values().next().unwrap().markers.len();
    assert_eq!(markers(&app.project()), 1, "the state that was asked for");
    assert!(app.engine.doc.dirty() && app.project().path.is_empty());
    let kept = PathBuf::from(o["previous_autosaved_to"].as_str().unwrap());
    assert_ne!(kept, auto);
    assert_eq!(markers(&pn_model::serialize::load_project(&kept).unwrap()), 2, "and the state that was left");
    assert_eq!(markers(&pn_model::serialize::load_project(&auto).unwrap()), 1);
    let _ = (std::fs::remove_file(kept), std::fs::remove_file(auto));
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// A save that fails leaves the file, its backups and the document as they were.
#[test]
fn a_save_that_fails_changes_nothing() {
    let _one = alone();
    let d = dir("save");
    std::fs::write(d.join("file"), "x").unwrap();
    std::fs::create_dir_all(d.join("full")).unwrap();
    std::fs::create_dir_all(d.join("shut")).unwrap();
    let app = mine(&d);
    // something is in the backups
    for i in 0..3 {
        ok(&app, "project_settings", json!({"op": "set", "values": {"name": format!("mine {i}")}}));
        ok(&app, "project", json!({"op": "save"}));
    }
    ok(&app, "marker", json!({"op": "add", "at": "1s", "name": "unsaved"}));
    ok(&app, "marker", json!({"op": "add", "at": "2s", "name": "undone"}));
    ok(&app, "history", json!({"op": "undo"}));
    read_only(&d.join("shut"), true);
    pn_base::output::simulate_full(&d, Some(40));
    for a in [json!({"op": "save"}), json!({"op": "save", "overwrite": true})] {
        refused(&app, &d, a, "storage space");
    }
    for op in ["save_as", "save_copy"] {
        for (f, cause) in [("full/deep/b.pounce", "storage space"), ("file/b.pounce", "not a folder"), ("shut/b.pounce", "permission denied")] {
            refused(&app, &d, json!({"op": op, "path": d.join(f)}), cause);
        }
    }
    refused(&app, &d, json!({"op": "archive", "path": d.join("full/archive")}), "storage space");
    refused(&app, &d, json!({"op": "archive", "path": d.join("file/archive")}), "not a");
    pn_base::output::simulate_full(&d, None);
    // what cannot be taken over is not said to be
    let mut other = std::process::Command::new("/bin/sleep").arg("120").spawn().unwrap();
    let lock = held(&d.join("mine.pounce"), other.id());
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o444)).unwrap();
    read_only(&d, true);
    refused(&app, &d, json!({"op": "take_over"}), "permission denied");
    read_only(&d, false);
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(ok(&app, "project", json!({"op": "take_over"}))["taken_over_from"].is_object());
    ok(&app, "project", json!({"op": "save"}));
    other.kill().unwrap();
    other.wait().unwrap();
    read_only(&d.join("shut"), false);
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
/// Before what is on disk is replaced on purpose, it is in the backups; if it cannot be kept, it is not replaced.
#[test]
fn what_is_replaced_is_kept_first() {
    let _one = alone();
    let d = dir("backup");
    let app = mine(&d);
    let f = d.join("mine.pounce");
    std::fs::write(&f, std::fs::read_to_string(&f).unwrap().replace("mine", "from elsewhere")).unwrap();
    let theirs = std::fs::read(&f).unwrap();
    // nothing can be made in the backups' place
    let saves = d.join(".mine.pounce.saves");
    std::fs::create_dir_all(saves.join("replaced.part/x")).unwrap();
    refused(&app, &d, json!({"op": "save", "overwrite": true}), "backup");
    std::fs::remove_dir_all(saves.join("replaced.part")).unwrap();
    // a folder that cannot be written: it is kept in another one
    read_only(&saves, true);
    let o = ok(&app, "project", json!({"op": "save", "overwrite": true}));
    read_only(&saves, false);
    assert_eq!(std::fs::read(o["replaced"]["path"].as_str().unwrap()).unwrap(), theirs);
    let newest = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path().join("1.pounce")).filter(|f| f.is_file() && !f.starts_with(&saves)).map(|f| std::fs::read(f).unwrap()).collect::<Vec<_>>();
    assert_eq!(newest, [theirs]);
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
