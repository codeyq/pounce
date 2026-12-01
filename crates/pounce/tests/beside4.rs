//! J1 to J7 of V-6, round 18: whose work that is in no file is, after many saves, with copies beside the film; work on a version that was brought back;
//! things that cannot be read; the word of a person. The real server over stdio.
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

/// J1 and J2: a safety copy, or the template, lies beside the film.
#[test]
fn work_stays_the_films() {
    for (case, copies, n) in [("one save", 1, 1), ("seven saves", 1, 7), ("two copies", 2, 7), ("template", 1, 7)] {
        let r = Rig::new(&format!("j1-{}", case.replace(' ', "-")));
        let d = r.dir.join("films");
        std::fs::create_dir_all(&d).unwrap();
        let (f, c) = (d.join("f.pounce"), [d.join("f copy.pounce"), d.join("f copy 2.pounce")]);
        std::fs::copy(&r.film, &f).unwrap();
        for c in &c[..copies] {
            std::fs::copy(&f, c).unwrap();
        }
        let w = left(&r, &f, 500);
        sessions(&r, &f, 0, n);
        assert_eq!(told(&r, &f, &w), Some(true), "{case}");
        for c in &c[..copies] {
            assert_eq!(told(&r, c, &w), None, "{case}");
        }
        assert_eq!(told(&r, &r.film, &w), None, "{case}: the template");
        // and it can be put there, over what was saved meanwhile, which stays
        let mut s = r.session("ann");
        let o = s.call("project", json!({"op": "recover", "path": w}));
        assert!(o["belongs_to"] == json!(f), "{case}: {o}");
        let before: Vec<Vec<u8>> = c[..copies].iter().map(|c| std::fs::read(c).unwrap()).collect();
        for c in &c[..copies] {
            s.refused("project", json!({"op": "save_as", "path": c, "overwrite": true}));
        }
        let o = s.call("project", json!({"op": "save_as", "path": f, "overwrite": true}));
        let kept = PathBuf::from(o["replaced"]["path"].as_str().unwrap_or_else(|| panic!("{case}: {o}")));
        assert!(state(&kept) == format!("mo-{}", n - 1) && state(&f) == "lin-500", "{case}");
        assert_eq!(before, c[..copies].iter().map(|c| std::fs::read(c).unwrap()).collect::<Vec<_>>());
        s.end("client gone");
        assert_eq!(told(&r, &f, &w), None, "{case}: it is in the film");
    }
}
/// The film lies in the Trash and a copy of it has its place: nobody can tell, and a person's word decides, with a right and without.
#[test]
fn a_person_says_which() {
    let r = Rig::new("j2-word");
    let d = r.dir.join("films");
    std::fs::create_dir_all(r.dir.join(".Trash")).unwrap();
    std::fs::create_dir_all(&d).unwrap();
    let (f, c) = (d.join("f.pounce"), d.join("f copy.pounce"));
    std::fs::copy(&r.film, &f).unwrap();
    let w = left(&r, &f, 500);
    sessions(&r, &f, 0, 2);
    std::fs::copy(&f, &c).unwrap();
    std::fs::rename(&f, r.dir.join(".Trash/f.pounce")).unwrap();
    std::fs::rename(&c, &f).unwrap();
    assert_eq!(told(&r, &f, &w), Some(false));
    let mut s = r.session("ann");
    let o = s.call("project", json!({"op": "recover", "path": w}));
    assert!(o["belongs_to"].is_null() && o["note"].to_string().contains("when a person says that it is that one"), "{o}");
    // without the right it is refused, and said how
    let bytes = std::fs::read(&f).unwrap();
    let e = s.refused("project", json!({"op": "save_as", "path": f, "overwrite": true}));
    assert!(e.contains("a person decides") && e.contains("--allow replace") && std::fs::read(&f).unwrap() == bytes, "{e}");
    // another film of that identity is nobody's to replace
    let e = s.refused("project", json!({"op": "save_as", "path": r.film, "overwrite": true}));
    assert!(e.contains("another copy of the same template"), "{e}");
    s.end("client gone");
    let mut s = Session::with(&r.home, "ann", &["--allow", "replace"]);
    s.call("project", json!({"op": "recover", "path": w}));
    let e = s.refused("project", json!({"op": "save_as", "path": r.film, "overwrite": true}));
    assert!(e.contains("another copy of the same template"), "{e}");
    let o = s.call("project", json!({"op": "save_as", "path": f, "overwrite": true}));
    assert!(state(Path::new(o["replaced"]["path"].as_str().unwrap_or_else(|| panic!("{o}")))) == "mo-1" && state(&f) == "lin-500", "{o}");
}
/// J3: work on a version that was brought back and not saved, taken up by another session.
#[test]
fn a_restore_that_was_not_saved() {
    let r = Rig::new("j3");
    let mut s = r.session("ana");
    r.open(&mut s);
    saves(&mut s, "ana", 0, 3);
    s.end("client gone");
    let mut s = r.session("lin");
    r.open(&mut s);
    s.call("project", json!({"op": "restore", "path": "backup:2"}));
    s.marks(500, 1, "lin");
    let w = s.kept("lin-500");
    s.end("client gone");
    let mut s = r.session("mo");
    s.call("project", json!({"op": "recover", "path": w}));
    let o = s.call("project", json!({"op": "save_as", "path": r.film, "overwrite": true}));
    let kept = PathBuf::from(o["replaced"]["path"].as_str().unwrap_or_else(|| panic!("{o}")));
    assert_eq!(state(&kept), "ana-2");
    saves(&mut s, "mo", 10, 9);
    assert_eq!(state(&kept), "ana-2");
}
/// J4 and J7: what cannot be read is said to be that.
#[test]
fn what_cannot_be_read_is_said() {
    let chmod = |f: &Path, m: u32| std::fs::set_permissions(f, std::fs::Permissions::from_mode(m)).unwrap();
    let r = Rig::new("j4");
    let w = left(&r, &r.film, 500);
    chmod(&w, 0);
    let mut s = r.session("mo");
    let o = r.open(&mut s);
    assert!(o["unreadable_work"]["count"] == 1 && o["unreadable_work"]["places"][0] == json!(w), "{o}");
    let o = s.call("project", json!({"op": "recover"}));
    assert!(o["unreadable_work"]["count"] == 1 && o["count"] == 0, "{o}");
    chmod(&w, 0o644);
    let o = r.open(&mut s);
    assert!(o["unreadable_work"].is_null() && o["unsaved_work"][0]["autosave"] == json!(w), "{o}");
    // a film that cannot be read is no other project
    s.call("project", json!({"op": "close"}));
    chmod(&r.film, 0);
    let o = s.call("project", json!({"op": "recover", "path": w}));
    chmod(&r.film, 0o644);
    let note = o["note"].to_string();
    assert!(note.contains("cannot be read now") && !note.contains("another project") && !note.contains("not there any more"), "{o}");
}
/// J6 and H11: many copies of one template under one name; what was thrown away of a film that was renamed.
#[test]
fn many_of_one_name() {
    let r = Rig::new("j6");
    let d = r.dir.join("films");
    std::fs::create_dir_all(&d).unwrap();
    let job = d.join("job.pounce");
    let mut s = r.session("lin");
    for k in 0..24 {
        std::fs::copy(&r.film, &job).unwrap();
        open(&mut s, &job);
        saves(&mut s, &format!("j{k}x"), 0, 3);
        s.call("project", json!({"op": "close"}));
        if k < 23 {
            std::fs::remove_file(&job).unwrap();
        }
    }
    let o = s.call("project", json!({"op": "versions", "path": job}));
    assert!(o["other_projects"].as_array().is_some_and(|v| v.len() == 20) && o["other_projects_in_all"].as_u64().is_some_and(|n| n > 40) && o["versions"].as_array().unwrap().len() >= 3, "{o}");
    open(&mut s, &job);
    s.marks(500, 1, "lin");
    let w = s.kept("lin-500");
    s.call("project", json!({"op": "new", "name": "x"}));
    let o = s.call("project", json!({"op": "forget", "path": w}));
    let done = d.join("done.pounce");
    std::fs::rename(&job, &done).unwrap();
    open(&mut s, &done);
    let o = s.call("project", json!({"op": "open", "path": o["kept_in"]}));
    assert!(o["copy_of"]["film"] == json!(done) && !o["note"].to_string().contains("not there any more"), "{o}");
}
