//! H3 to H12 of V-6, round 17: whose the states beside a film are, and whose unsaved work is, where there are copies of one template, other volumes and
//! things that cannot be read. The real server over stdio.
mod client;
use client::{Rig, Session};
use serde_json::{Value, json};
use std::collections::BTreeSet;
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
fn versions(s: &mut Session, f: &Path) -> BTreeSet<String> {
    let o = s.call("project", json!({"op": "versions", "path": f}));
    o["versions"].as_array().unwrap().iter().map(|v| state(Path::new(v["path"].as_str().unwrap()))).collect()
}
fn chmod(f: &Path, mode: u32) {
    std::fs::set_permissions(f, std::fs::Permissions::from_mode(mode)).unwrap()
}
/// Every state there is below a folder, also without its ending.
fn all(d: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(all(&p)) } else { out.insert(state(&p)); }
    }
    out
}

/// H3: the film goes on under another name, and a copy of the same template (or of the film) has the old one.
#[test]
fn work_is_told_of_the_film_that_it_is_of() {
    for (how, copied) in [("template", "template"), ("finder", "film"), ("not saved", "template"), ("saved since", "template")] {
        let r = Rig::new(&format!("whose-{}", how.replace(' ', "-")));
        let (job, done) = (r.dir.join("films/job.pounce"), r.dir.join("films/job-done.pounce"));
        std::fs::copy(&r.film, &job).unwrap();
        let mut s = r.session("lin");
        open(&mut s, &job);
        if how != "not saved" {
            saves(&mut s, "one", 0, 2);
        }
        s.marks(5, 1, "lin");
        let work = s.kept("lin-5");
        s.end("client gone");
        std::fs::rename(&job, &done).unwrap();
        if how == "saved since" {
            let mut s = r.session("ana");
            open(&mut s, &done);
            saves(&mut s, "ana", 8, 1);
            s.end("client gone");
        }
        std::fs::copy(if copied == "film" { &done } else { &r.film }, &job).unwrap();
        let mut s = r.session("mo");
        open(&mut s, &job);
        saves(&mut s, "two", 10, 2);
        s.end("client gone");
        let mut s = r.session("mo");
        let o = open(&mut s, &job);
        assert!(o["unsaved_work"].is_null(), "{how}: {o}");
        let o = open(&mut s, &done);
        assert!(o["unsaved_work"][0]["autosave"] == json!(work), "{how}: {o}");
        let o = s.call("project", json!({"op": "recover", "path": work}));
        assert!(o["belongs_to"] == json!(done), "{how}: {o}");
        let bytes = std::fs::read(&job).unwrap();
        s.refused("project", json!({"op": "save_as", "path": job, "overwrite": true}));
        assert_eq!(std::fs::read(&job).unwrap(), bytes, "{how}");
        s.call("project", json!({"op": "save_as", "path": done, "overwrite": true}));
        assert!(state(&done) == "lin-5" && state(&job) == "two-11", "{how}");
    }
}
/// H12: a film was deleted while its work is kept, and there is a copy of it.
#[test]
fn work_of_a_deleted_film_is_not_that_of_a_copy() {
    for copy_saved in [false, true] {
        let r = Rig::new(&format!("deleted-{copy_saved}"));
        let (f, c) = (r.film.clone(), r.dir.join("elsewhere/copy.pounce"));
        std::fs::create_dir_all(c.parent().unwrap()).unwrap();
        let mut s = r.session("lin");
        open(&mut s, &f);
        saves(&mut s, "a", 0, 2);
        std::fs::copy(&f, &c).unwrap();
        s.marks(3, 1, "lin");
        let work = s.kept("lin-3");
        s.end("client gone");
        if copy_saved {
            let mut s = r.session("ana");
            open(&mut s, &c);
            saves(&mut s, "c", 5, 2);
            s.end("client gone");
        }
        std::fs::remove_file(&f).unwrap();
        let mut s = r.session("mo");
        open(&mut s, &c);
        let o = s.call("project", json!({"op": "recover", "path": work}));
        assert!(o["belongs_to"] != json!(c) && o["note"].to_string().contains("nobody can tell"), "{copy_saved}: {o}");
        let bytes = std::fs::read(&c).unwrap();
        s.refused("project", json!({"op": "save_as", "path": c, "overwrite": true}));
        assert_eq!(std::fs::read(&c).unwrap(), bytes);
        // back to its own place
        s.call("project", json!({"op": "save_as", "path": f}));
        assert_eq!(state(&f), "lin-3");
    }
}
/// H4: many jobs of one template, always called the same and renamed when they are done.
#[test]
fn the_twenty_sixth_job_is_not_the_third() {
    let r = Rig::new("many");
    let job = r.dir.join("films/job.pounce");
    let mut s = r.session("lin");
    let done = |k: usize| r.dir.join(format!("films/done-{k}.pounce"));
    for k in 0..29 {
        std::fs::copy(&r.film, &job).unwrap();
        open(&mut s, &job);
        saves(&mut s, &format!("job{k}x"), 0, 3);
        s.call("project", json!({"op": "close"}));
        std::fs::rename(&job, done(k)).unwrap();
    }
    let want = |k: usize| ["".to_string(), format!("job{k}x-0"), format!("job{k}x-1")].into_iter().collect::<BTreeSet<_>>();
    for k in [0, 3, 22, 23, 24, 25, 26, 28] {
        assert_eq!(versions(&mut s, &done(k)), want(k), "job {k}");
    }
    let unsaid: Vec<PathBuf> = std::fs::read_dir(r.dir.join("films")).unwrap().flatten().map(|e| e.path()).filter(|d| d.is_dir() && !d.join("of").is_file()).collect();
    assert!(unsaid.is_empty(), "{unsaid:?}");
    // one of them goes on
    open(&mut s, &done(3));
    saves(&mut s, "job3x", 3, 1);
    assert_eq!(versions(&mut s, &done(3)), want(3).into_iter().chain(["job3x-2".to_string()]).collect());
    for k in [25, 26, 28] {
        assert_eq!(versions(&mut s, &done(k)), want(k), "job {k}");
    }
}
/// H6: forty others of one template were opened since, and the film is moved alone.
#[test]
fn the_place_of_a_film_is_not_forgotten() {
    let r = Rig::new("places");
    let one = r.dir.join("films/one.pounce");
    std::fs::copy(&r.film, &one).unwrap();
    let mut s = r.session("lin");
    open(&mut s, &one);
    saves(&mut s, "one", 0, 2);
    std::fs::create_dir_all(r.dir.join("many")).unwrap();
    for k in 0..45 {
        let f = r.dir.join(format!("many/j{k}.pounce"));
        std::fs::copy(&r.film, &f).unwrap();
        open(&mut s, &f);
    }
    s.call("project", json!({"op": "close"}));
    let to = r.dir.join("archive/one.pounce");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::rename(&one, &to).unwrap();
    assert!(versions(&mut s, &to).contains("one-0"));
}
/// H7: a version that was restored and saved is saved over what stood there, as one that was opened.
#[test]
fn what_a_restored_version_is_saved_over_stays() {
    let r = Rig::new("restore");
    let mut s = r.session("lin");
    r.open(&mut s);
    saves(&mut s, "a", 0, 3);
    // undone before it is saved: an ordinary save
    s.call("project", json!({"op": "restore", "path": "backup:2"}));
    s.call("history", json!({"op": "undo"}));
    s.marks(5, 1, "a");
    let o = s.call("project", json!({"op": "save"}));
    assert!(o["replaced"].is_null(), "{o}");
    s.call("project", json!({"op": "restore", "path": "backup:3"}));
    s.marks(7, 1, "b");
    let o = s.call("project", json!({"op": "save"}));
    let kept = PathBuf::from(o["replaced"]["path"].as_str().unwrap_or_else(|| panic!("{o}")));
    assert_eq!(state(&kept), "a-5");
    let o = s.call("project", json!({"op": "save"}));
    assert!(o["replaced"].is_null(), "{o}");
    s.end("client gone");
    for who in ["mo", "ana"] {
        let mut s = r.session(who);
        r.open(&mut s);
        saves(&mut s, "later", 20, 10);
        s.end("client gone");
    }
    assert_eq!(state(&kept), "a-5");
}
/// H8: the film was renamed and another one of the same template has the name; it is made again in its place with a word.
#[test]
fn another_job_that_is_replaced_is_kept_and_told() {
    let r = Rig::new("again");
    let (a, older, aside) = (r.dir.join("films/job.pounce"), r.dir.join("films/older.pounce"), r.dir.join("films/aside.pounce"));
    let mut s = r.session("lin");
    for (f, who) in [(&older, "old"), (&a, "new")] {
        std::fs::copy(&r.film, f).unwrap();
        open(&mut s, f);
        saves(&mut s, who, 0, 3);
    }
    std::fs::rename(&a, &aside).unwrap();
    std::fs::rename(&older, &a).unwrap();
    s.marks(9, 1, "new");
    let e = s.refused("project", json!({"op": "save"}));
    assert!(e.contains("which is not followed"), "{e}");
    let o = s.call("project", json!({"op": "save", "overwrite": true}));
    let kept = PathBuf::from(o["replaced"]["path"].as_str().unwrap_or_else(|| panic!("{o}")));
    assert!(state(&kept) == "old-2" && state(&a) == "new-9" && state(&aside) == "new-2", "{o}");
    s.end("client gone");
    let mut s = r.session("lin");
    let v = versions(&mut s, &aside);
    assert!(v.contains("new-1") && v.iter().all(|t| !t.starts_with("old")), "the renamed film has its own: {v:?}");
    open(&mut s, &a);
    saves(&mut s, "new", 10, 12);
    assert_eq!(state(&kept), "old-2");
    assert!(all(&r.dir.join("films")).is_superset(&["old-0", "old-1", "new-0", "new-1"].map(String::from).into()));
}
/// H9: what cannot be read is not the same as anything.
#[test]
fn what_cannot_be_read_is_not_removed() {
    let r = Rig::new("unread");
    let mut s = r.session("lin");
    r.open(&mut s);
    saves(&mut s, "a", 0, 2);
    s.end("client gone");
    let d = r.dir.join("films/.film.pounce.saves");
    let before = d.join("before-agent.pounce");
    let bytes = std::fs::read(&before).unwrap();
    for (f, b) in [("9.pounce", &b""[..]), ("8.pounce", &bytes[..])] {
        std::fs::write(d.join(f), b).unwrap();
    }
    std::fs::remove_file(d.join("8.pounce")).unwrap();
    chmod(&before, 0o000);
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_pounce"))
        .args(["call", "marker", r#"{"op":"add","at":"99f","name":"person-99"}"#, "-p"])
        .arg(&r.film)
        .env("POUNCE_HOME", &r.home)
        .env("POUNCE_AUDIO", "null")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(state(&r.film), "person-99");
    let mut there = false;
    for e in std::fs::read_dir(&d).unwrap().flatten() {
        if e.metadata().unwrap().permissions().mode() & 0o777 == 0 {
            chmod(&e.path(), 0o644);
            there |= std::fs::read(e.path()).unwrap() == bytes;
        }
    }
    assert!(there, "the state before the agent is gone");
}
/// H10: the folder of states cannot be read: they are kept beside it, it is said, and they are there when it can be read again.
#[test]
fn a_folder_that_cannot_be_read_is_said() {
    let r = Rig::new("shut");
    let mut s = r.session("lin");
    r.open(&mut s);
    saves(&mut s, "a", 0, 3);
    let d = r.dir.join("films/.film.pounce.saves");
    chmod(&d, 0o000);
    s.marks(5, 1, "b");
    let o = s.call("project", json!({"op": "save"}));
    let said = o.to_string();
    saves(&mut s, "b", 6, 7);
    let v = versions(&mut s, &r.film);
    chmod(&d, 0o755);
    assert!(said.contains(".film.pounce.saves") && said.contains("cannot be read"), "{said}");
    assert!(["b-6", "b-9", "b-11"].iter().all(|t| v.contains(*t)), "{v:?}");
    let v = versions(&mut s, &r.film);
    assert!(["a-0", "a-1", "b-11"].iter().all(|t| v.contains(*t)), "{v:?}");
    // folders that cannot be written: the states go into another one, which is said, and are versions like the others (J5 of round 18)
    let dir = r.dir.join("films");
    let folders = || std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|d| d.to_string_lossy().ends_with(".saves")).collect::<Vec<_>>();
    let shut = folders();
    shut.iter().for_each(|d| chmod(d, 0o555));
    s.marks(20, 1, "c");
    let o = s.call("project", json!({"op": "save"}));
    assert!(o["warnings"].to_string().contains("cannot be written"), "{o}");
    saves(&mut s, "c", 21, 2);
    shut.iter().for_each(|d| chmod(d, 0o755));
    let v = versions(&mut s, &r.film);
    assert!(["a-0", "a-1", "b-11", "c-20", "c-21"].iter().all(|t| v.contains(*t)), "{v:?}");
    // nothing can be kept at all: the save is said to have no backup
    folders().iter().for_each(|d| std::fs::create_dir_all(d.join("replaced.part/x")).unwrap());
    s.marks(30, 1, "d");
    let o = s.call("project", json!({"op": "save"}));
    assert!(o["warnings"].to_string().contains("no backup"), "{o}");
}
/// H11: a state that was kept apart and is in Removed now is still that of its film.
#[test]
fn what_was_kept_apart_and_thrown_away_is_of_its_film() {
    let r = Rig::new("removed");
    let mut s = r.session("lin");
    r.open(&mut s);
    saves(&mut s, "a", 0, 3);
    s.call("project", json!({"op": "open", "path": r.film, "version": "backup:2"}));
    let o = s.call("project", json!({"op": "save"}));
    let kept = o["replaced"]["path"].as_str().unwrap().to_string();
    let o = s.call("project", json!({"op": "forget", "path": kept, "discard": true}));
    let gone = PathBuf::from(o["kept_in"].as_str().unwrap());
    assert!(gone.file_name().unwrap().to_string_lossy().starts_with("film "), "{}", gone.display());
    let o = open(&mut s, &gone);
    assert!(o["copy_of"]["film"] == json!(r.film) && !o["note"].to_string().contains("not there any more"), "{o}");
}
