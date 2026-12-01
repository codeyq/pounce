//! K1 to K7 of round 19: a place that is filled anew, work that was done again, copies that are made again, words. The real server over stdio.
mod client;
use client::{Rig, Session};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn state(f: &Path) -> String {
    let v: Value = std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut names: Vec<String> = v["sequences"].as_object().into_iter().flat_map(|s| s.values()).flat_map(|s| s["markers"].as_array().cloned().unwrap_or_default()).filter_map(|m| Some(m["name"].as_str()?.to_string())).collect();
    names.sort_by_key(|n| n.rsplit('-').next().and_then(|k| k.parse::<u64>().ok()));
    names.pop().unwrap_or_default()
}
fn open(s: &mut Session, f: &Path) -> Value {
    s.call("project", json!({"op": "open", "path": f}))
}
fn saves(s: &mut Session, who: &str, from: usize, n: usize) {
    for k in from..from + n {
        s.marks(k, 1, who);
        s.call("project", json!({"op": "save"}));
    }
}
/// The work of a session that ends without saving.
fn left(r: &Rig, f: &Path, k: usize) -> PathBuf {
    let mut s = r.session("lin");
    open(&mut s, f);
    s.marks(k, 1, "lin");
    let w = s.kept(&format!("lin-{k}"));
    s.end("client gone");
    w
}
/// A session for each save.
fn sessions(r: &Rig, f: &Path, from: usize, n: usize) {
    for k in from..from + n {
        let mut s = r.session("mo");
        open(&mut s, f);
        saves(&mut s, "mo", k, 1);
        s.end("client gone");
    }
}
/// The work that is told of a film, and whether it is sure.
fn told(r: &Rig, f: &Path, w: &Path) -> Option<bool> {
    let mut s = r.session("eve");
    let o = open(&mut s, f);
    o["unsaved_work"].as_array().into_iter().flatten().find(|x| x["autosave"] == json!(w)).map(|x| x["perhaps"].is_null())
}

/// K1: This week is filled anew from the template; nobody has opened the film where it went. An agent without a right puts nothing there.
#[test]
fn this_week() {
    for (case, after, how) in [("renamed", false, "renamed"), ("saved first", true, "renamed"), ("away", false, "away")] {
        let r = Rig::new(&format!("week-{}", case.replace(' ', "-")));
        let (t, week, f) = (r.film.clone(), r.dir.join("This week"), r.dir.join("This week/film.pounce"));
        std::fs::create_dir_all(&week).unwrap();
        std::fs::copy(&t, &f).unwrap();
        if after {
            sessions(&r, &f, 0, 1);
        }
        let w = left(&r, &f, 500);
        sessions(&r, &f, 10, 1);
        if how == "away" { std::fs::remove_dir_all(&week).unwrap() } else { std::fs::rename(&week, r.dir.join("Week 47")).unwrap() }
        std::fs::create_dir_all(&week).unwrap();
        std::fs::copy(&t, &f).unwrap();
        assert_eq!(told(&r, &f, &w), if how == "away" { Some(false) } else { None }, "{case}");
        let mut s = r.session("ann");
        let o = s.call("project", json!({"op": "recover", "path": w}));
        assert!(o["belongs_to"] != json!(f), "{case}: {o}");
        let bytes = std::fs::read(&f).unwrap();
        s.refused("project", json!({"op": "save_as", "path": f, "overwrite": true}));
        assert_eq!(std::fs::read(&f).unwrap(), bytes, "{case}");
        s.end("client gone");
        if how != "away" {
            let old = r.dir.join("Week 47/film.pounce");
            assert_eq!((told(&r, &old, &w), told(&r, &f, &w)), (Some(true), None), "{case}");
            let mut s = r.session("ann");
            let o = s.call("project", json!({"op": "recover", "path": w}));
            assert!(o["belongs_to"] == json!(old), "{case}: {o}");
            s.call("project", json!({"op": "save_as", "path": old, "overwrite": true}));
            assert_eq!(state(&old), "lin-500", "{case}");
        }
    }
}
/// K3: what was refused and kept is done again and saved: it is in the film, however often it is saved since.
#[test]
fn done_again() {
    let r = Rig::new("again");
    let edit = |s: &mut Session| s.call("marker", json!({"op": "add", "at": "3", "name": "same"}));
    let mut s = r.session("lin");
    r.open(&mut s);
    edit(&mut s);
    let w = s.kept("same");
    s.end("client gone");
    let mut s = r.session("mo");
    r.open(&mut s);
    edit(&mut s);
    s.call("project", json!({"op": "save"}));
    s.end("client gone");
    assert_eq!(told(&r, &r.film, &w), None);
    sessions(&r, &r.film, 0, 9);
    assert_eq!(told(&r, &r.film, &w), None);
}
/// K6: a copy that is made again and again onto one path has one folder of states, which does not grow without end.
#[test]
fn a_copy_that_is_made_again() {
    let r = Rig::new("copies");
    let c = r.dir.join("films/backup.pounce");
    let mut s = r.session("lin");
    r.open(&mut s);
    for k in 0..12 {
        s.marks(k, 1, "lin");
        s.call("project", json!({"op": "save"}));
        s.call("project", json!({"op": "save_copy", "path": c, "overwrite": true}));
        assert_eq!(state(&c), format!("lin-{k}"));
    }
    let folders: Vec<PathBuf> = std::fs::read_dir(r.dir.join("films")).unwrap().flatten().map(|e| e.path()).filter(|d| d.to_string_lossy().contains(".backup.pounce.")).collect();
    assert_eq!(folders.len(), 1, "{folders:?}");
    assert!(std::fs::read_dir(&folders[0]).unwrap().count() < 20);
    // another project has another copy there
    s.end("client gone");
    let mut s = r.session("mo");
    s.call("project", json!({"op": "new", "name": "n", "path": r.dir.join("films/n.pounce"), "rate": "25", "size": [320, 180]}));
    let e = s.refused("project", json!({"op": "save_copy", "path": c, "overwrite": true}));
    assert!(e.contains("another project"), "{e}");
}
/// K7: the words.
#[test]
fn words() {
    let r = Rig::new("words");
    let d = r.dir.join("films");
    let (f, c) = (d.join("f.pounce"), d.join("f copy.pounce"));
    std::fs::copy(&r.film, &f).unwrap();
    let w = left(&r, &f, 500);
    std::fs::copy(&f, &c).unwrap();
    // a copy that the work is not of
    let mut s = r.session("ann");
    s.call("project", json!({"op": "recover", "path": w}));
    let e = s.refused("project", json!({"op": "save_as", "path": c, "overwrite": true}));
    assert!(e.contains("the work that is open is not of it") && !e.contains("another project"), "{e}");
    s.call("project", json!({"op": "close"}));
    // nobody can tell: the warning does not say more than the entry
    std::fs::remove_file(&f).unwrap();
    let o = open(&mut s, &c);
    assert!(o["unsaved_work"][0]["perhaps"].is_string() && o["warnings"].to_string().contains("there may be work"), "{o}");
    // what cannot be read is thrown away with a word
    std::fs::set_permissions(&w, std::fs::Permissions::from_mode(0)).unwrap();
    let e = s.refused("project", json!({"op": "forget", "path": w}));
    assert!(e.contains("cannot be read"), "{e}");
    let o = s.call("project", json!({"op": "forget", "path": w, "discard": true}));
    assert!(!w.exists() && Path::new(o["kept_in"].as_str().unwrap()).exists(), "{o}");
    let o = open(&mut s, &c);
    assert!(o["unreadable_work"].is_null(), "{o}");
}
