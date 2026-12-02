//! G1 to G8 of V-6, round 16: what lies beside a film belongs to that film, by what it is and not by what it is called. The real server over stdio.
mod client;
use client::{Rig, Session};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The last of the markers of a state names it.
fn state(f: &Path) -> String {
    let v: Value = std::fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut names: Vec<String> = v["sequences"].as_object().into_iter().flat_map(|s| s.values()).flat_map(|s| s["markers"].as_array().cloned().unwrap_or_default()).filter_map(|m| Some(m["name"].as_str()?.to_string())).collect();
    names.sort_by_key(|n| n.rsplit('-').next().and_then(|k| k.parse::<u64>().ok()));
    names.pop().unwrap_or_default()
}
fn saves(s: &mut Session, who: &str, from: usize, n: usize) {
    for k in from..from + n {
        s.marks(k, 1, who);
        s.call("project", json!({"op": "save"}));
    }
}
fn open(s: &mut Session, f: &Path) -> Value {
    s.call("project", json!({"op": "open", "path": f}))
}
fn versions(s: &mut Session, f: &Path) -> BTreeSet<String> {
    let o = s.call("project", json!({"op": "versions", "path": f}));
    o["versions"].as_array().unwrap().iter().map(|v| state(Path::new(v["path"].as_str().unwrap()))).collect()
}
fn all(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|x| x.to_string()).collect()
}
/// Every state there is below a folder.
fn states(d: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { out.extend(states(&p)) } else { out.insert(state(&p)); }
    }
    out
}

/// G1: renamed and moved while it is closed.
#[test]
fn backups_follow_a_film_that_was_renamed_while_it_was_closed() {
    for to in ["films/new.pounce", "elsewhere/film.pounce", "elsewhere/deep/other name.pounce"] {
        let r = Rig::new(&format!("renamed-{}", to.replace('/', "-")));
        let mut s = r.session("lin");
        r.open(&mut s);
        saves(&mut s, "a", 0, 4);
        s.end("client gone");
        let new = r.dir.join(to);
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::rename(&r.film, &new).unwrap();
        let mut s = r.session("lin");
        let o = open(&mut s, &new);
        assert!(o["warnings"].is_null(), "{o}");
        assert_eq!(versions(&mut s, &new), all(&["", "a-0", "a-1", "a-2"]), "{to}");
        // one of them opens in its place
        let o = s.call("project", json!({"op": "open", "path": new, "version": "backup:1"}));
        assert!(o["path"] == json!(new), "{o}");
        s.call("project", json!({"op": "open", "path": new, "discard": true}));
        // and they come along with the first save
        saves(&mut s, "a", 4, 2);
        assert_eq!(versions(&mut s, &new), all(&["", "a-0", "a-1", "a-2", "a-3", "a-4"]), "{to}");
        let old = r.dir.join("films/.film.pounce.saves");
        assert!(!old.exists(), "{to}: {:?}", states(&old));
    }
}
/// G2: the name is used again, after a rename and after the film was deleted.
#[test]
fn another_film_at_the_old_name_rotates_nothing() {
    for how in ["renamed", "deleted"] {
        let r = Rig::new(&format!("again-{how}"));
        let mut s = r.session("lin");
        r.open(&mut s);
        saves(&mut s, "a", 0, 4);
        s.end("client gone");
        let was = states(&r.dir.join("films/.film.pounce.saves"));
        assert!(was.contains("a-0") && was.contains("a-2"), "{was:?}");
        let v1 = r.film.with_file_name("film v1.pounce");
        if how == "renamed" { std::fs::rename(&r.film, &v1).unwrap() } else { std::fs::remove_file(&r.film).unwrap() }
        let mut s = r.session("mo");
        let o = s.call("project", json!({"op": "new", "name": "film", "path": r.film}));
        let text = o.to_string();
        assert!(text.contains("backups of another project") && text.contains(".film.pounce.saves"), "{how}: {o}");
        s.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        saves(&mut s, "b", 0, 14);
        assert!(versions(&mut s, &r.film).iter().all(|x| !x.starts_with('a')));
        assert!(versions(&mut s, &r.film).contains("b-11"));
        let now = states(&r.dir.join("films"));
        assert!(was.is_subset(&now), "{how}: {was:?} {now:?}");
        if how == "renamed" {
            assert_eq!(versions(&mut s, &v1), all(&["", "a-0", "a-1", "a-2"]));
            open(&mut s, &v1);
            saves(&mut s, "a", 4, 1);
            assert_eq!(versions(&mut s, &v1), all(&["", "a-0", "a-1", "a-2", "a-3"]));
            assert!(versions(&mut s, &r.film).contains("b-11"));
        }
    }
}
/// G3: a backup, an autosave and a thing in Removed that are opened by their path.
#[test]
fn what_is_kept_is_not_saved_into() {
    let r = Rig::new("kept");
    let mut s = r.session("lin");
    r.open(&mut s);
    saves(&mut s, "a", 0, 4);
    s.marks(4, 1, "a");
    let work = s.kept("a-4");
    s.end("killed");
    let mut s = r.session("lin");
    s.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    s.marks(0, 1, "gone");
    let o = s.call("project", json!({"op": "new", "discard": true}));
    let gone = PathBuf::from(o["discarded_to"].as_str().unwrap_or_else(|| panic!("{o}")));
    let film = std::fs::read(&r.film).unwrap();
    for (f, what, has) in [(r.dir.join("films/.film.pounce.saves/1.pounce"), "backup", "a-2"), (work.clone(), "work", "a-4"), (gone.clone(), "thrown away", "gone-0")] {
        let bytes = std::fs::read(&f).unwrap();
        let o = open(&mut s, &f);
        let text = o.to_string();
        assert!(text.contains(what) && text.contains("save_as"), "{what}: {o}");
        if what != "thrown away" {
            assert!(text.contains(r.film.to_str().unwrap()), "{o}");
        }
        assert!(s.names().last().is_some_and(|n| n == has), "{what}");
        s.marks(30, 1, "edit");
        let e = s.refused("project", json!({"op": "save"}));
        assert!(e.contains("save_as"), "{what}: {e}");
        for a in [json!({"op": "save", "path": f, "overwrite": true}), json!({"op": "save_as", "path": f, "overwrite": true}), json!({"op": "save_copy", "path": f, "overwrite": true}), json!({"op": "save_as", "path": f.with_file_name("mine.pounce")})] {
            s.refused("project", a);
        }
        s.end("client gone");
        assert!(std::fs::read(&f).unwrap() == bytes && std::fs::read(&r.film).unwrap() == film, "{what}");
        s = r.session("lin");
    }
    // what was thrown away is as it was, also when a copy of it was saved
    let bytes = std::fs::read(&gone).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400 * 20);
    let time = || std::fs::metadata(&gone).unwrap().modified().unwrap();
    std::fs::File::options().write(true).open(&gone).unwrap().set_modified(old).unwrap();
    let old = time();
    open(&mut s, &gone);
    s.call("project", json!({"op": "save_as", "path": r.dir.join("films/again.pounce")}));
    assert!(time() == old, "its month goes on");
    assert!(std::fs::read(&gone).unwrap() == bytes && state(&r.dir.join("films/again.pounce")) == "gone-0");
    // put back, as it says
    open(&mut s, &r.dir.join("films/.film.pounce.saves/1.pounce"));
    s.call("project", json!({"op": "save_as", "path": r.film, "overwrite": true}));
    assert_eq!(state(&r.film), "a-2");
    assert_eq!(state(&r.dir.join("films/.film.pounce.saves/1.pounce")), "a-3");
}
/// G6: work of a film that was moved goes back into it; looking at it leaves nothing.
#[test]
fn work_of_a_moved_film_goes_back() {
    let r = Rig::new("moved-work");
    let mut s = r.session("lin");
    r.open(&mut s);
    s.marks(0, 3, "a");
    s.kept("a-2");
    s.end("killed");
    let new = r.dir.join("elsewhere/other.pounce");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::rename(&r.film, &new).unwrap();
    let mut s = r.session("mo");
    let o = open(&mut s, &new);
    let w = o["unsaved_work"][0]["autosave"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    for _ in 0..3 {
        let o = s.call("project", json!({"op": "recover", "path": w}));
        assert!(o["belongs_to"] == json!(new) && o["note"].to_string().contains(new.to_str().unwrap()), "{o}");
        s.call("project", json!({"op": "new"}));
        assert_eq!(s.autosaves().len(), 1, "a look leaves no copy");
    }
    s.call("project", json!({"op": "recover", "path": w}));
    s.call("project", json!({"op": "save_as", "path": new, "overwrite": true}));
    assert!(state(&new) == "a-2" && s.autosaves().is_empty());
    // of two films made from one template each has its own
    let (a, b) = (r.dir.join("films/a.pounce"), r.dir.join("films/b.pounce"));
    std::fs::copy(&new, &a).unwrap();
    std::fs::copy(&new, &b).unwrap();
    open(&mut s, &a);
    s.marks(5, 1, "t");
    let w = s.kept("t-5");
    s.end("killed");
    let mut s = r.session("mo");
    s.call("project", json!({"op": "recover", "path": w}));
    let e = s.refused("project", json!({"op": "save_as", "path": b, "overwrite": true}));
    assert!(e.contains("another copy of the same template"), "{e}");
    s.call("project", json!({"op": "save_as", "path": a, "overwrite": true}));
    assert_eq!(state(&a), "t-5");
}
/// G7: whoever is alive has it open, also when he only reads.
#[test]
fn work_of_a_living_session_is_open() {
    let r = Rig::new("living");
    let (mut lin, mut mo, mut ana) = (r.session("lin"), Session::with(&r.home, "mo", &["--allow", "take_over"]), r.session("ana"));
    r.open(&mut lin);
    r.open(&mut mo);
    lin.marks(0, 1, "lin");
    mo.marks(0, 2, "mo");
    let (a, b) = (lin.kept("lin-0"), mo.kept("mo-1"));
    let check = |s: &mut Session, what: &str| {
        let o = r.open(s);
        let v = o["unsaved_work"].as_array().cloned().unwrap_or_default();
        assert!(v.len() == 2 && v.iter().all(|w| w["open_in"].is_string() && w["recover"].is_null()), "{what}: {o}");
        for f in [&a, &b] {
            let e = s.refused("project", json!({"op": "forget", "path": f, "discard": true}));
            assert!(e.contains("being worked on") && f.exists(), "{what}: {e}");
        }
    };
    check(&mut ana, "one reads only");
    mo.call("project", json!({"op": "take_over"}));
    check(&mut ana, "taken over");
    // one that goes to something else, and lives on, has it open no more
    lin.call("project", json!({"op": "new"}));
    let o = r.open(&mut ana);
    let v = o["unsaved_work"].as_array().unwrap();
    assert!(v.len() == 2 && v.iter().filter(|w| w["open_in"].is_string()).count() == 1, "{o}");
    mo.end("killed");
    let o = r.open(&mut ana);
    assert!(o["unsaved_work"].as_array().unwrap().iter().all(|w| w["open_in"].is_null()), "{o}");
}
/// G15: an older state is opened and saved, and work is put back over a newer film: what stood there stays, however much is saved after it.
#[test]
fn what_an_older_state_was_saved_over_stays() {
    for how in ["version", "recover", "backup by its path", "on disk"] {
        let r = Rig::new(&format!("over-{}", how.replace(' ', "-")));
        let mut s = r.session("lin");
        r.open(&mut s);
        saves(&mut s, "a", 0, 3);
        s.marks(3, 1, "work");
        let work = s.kept("work-3");
        s.end("killed");
        // another one goes on from the film
        let mut ana = r.session("ana");
        r.open(&mut ana);
        saves(&mut ana, "ana", 10, 2);
        let mut s = r.session("lin");
        let backup = r.dir.join("films/.film.pounce.saves/1.pounce");
        let o = match how {
            "version" => {
                ana.end("client gone");
                s.call("project", json!({"op": "open", "path": r.film, "version": "backup:2"}));
                s.call("project", json!({"op": "save"}))
            }
            "on disk" => {
                let mut mo = r.session("mo");
                r.open(&mut mo);
                saves(&mut ana, "ana", 12, 1);
                ana.end("client gone");
                mo.marks(20, 1, "mo");
                let o = mo.call("project", json!({"op": "save", "overwrite": true}));
                mo.end("client gone");
                o
            }
            _ => {
                ana.end("client gone");
                s.call("project", json!({"op": if how == "recover" { "recover" } else { "open" }, "path": if how == "recover" { &work } else { &backup }}));
                s.call("project", json!({"op": "save_as", "path": r.film, "overwrite": true}))
            }
        };
        let was = if how == "on disk" { "ana-12" } else { "ana-11" };
        let kept = PathBuf::from(o["replaced"]["path"].as_str().unwrap_or_else(|| panic!("{how}: {o}")));
        let id = o["replaced"]["version"].as_str().unwrap_or_else(|| panic!("{how}: {o}")).to_string();
        assert!(state(&kept) == was && o["replaced"]["note"].to_string().contains(&id), "{how}: {o}");
        s.end("client gone");
        let mut s = r.session("lin");
        r.open(&mut s);
        for k in 30..50 {
            s.marks(k, 1, "later");
            let o = s.call("project", json!({"op": "save"}));
            assert!(o["replaced"].is_null(), "{how}: {o}");
        }
        assert!(state(&kept) == was && versions(&mut s, &r.film).contains(was), "{how}");
        // and is had back
        s.call("project", json!({"op": "open", "path": r.film, "version": id}));
        let o = s.call("project", json!({"op": "save"}));
        assert!(state(&r.film) == was && state(Path::new(o["replaced"]["path"].as_str().unwrap())) == "later-49", "{how}: {o}");
        // thrown away with a word only
        let e = s.refused("project", json!({"op": "forget", "path": kept}));
        assert!(e.contains("discard=true") && kept.exists(), "{e}");
        let o = s.call("project", json!({"op": "forget", "path": kept, "discard": true}));
        assert!(!kept.exists() && state(Path::new(o["kept_in"].as_str().unwrap())) == was, "{o}");
    }
}
/// What was made from what stands there is an ordinary save: work that is put back into the film that it was begun from.
#[test]
fn an_ordinary_save_keeps_nothing_apart() {
    let r = Rig::new("ordinary");
    let mut s = r.session("lin");
    r.open(&mut s);
    saves(&mut s, "a", 0, 2);
    s.marks(2, 1, "a");
    let work = s.kept("a-2");
    s.end("killed");
    let mut s = r.session("lin");
    s.call("project", json!({"op": "recover", "path": work}));
    let o = s.call("project", json!({"op": "save_as", "path": r.film, "overwrite": true}));
    assert!(o["replaced"].is_null() && state(&r.film) == "a-2", "{o}");
    saves(&mut s, "a", 3, 2);
    let names: Vec<String> = std::fs::read_dir(r.dir.join("films/.film.pounce.saves")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().all(|n| !n.starts_with("replaced")), "{names:?}");
}
/// G2: the job is always called the same and begins as a copy of one template: one identity, and different films.
#[test]
fn copies_of_one_template_are_different_films() {
    for how in ["renamed", "deleted", "moved"] {
        let r = Rig::new(&format!("template-{how}"));
        let job = r.dir.join("films/job.pounce");
        let begin = || std::fs::copy(&r.film, &job).unwrap();
        begin();
        let mut s = r.session("lin");
        open(&mut s, &job);
        saves(&mut s, "one", 0, 3);
        s.end("client gone");
        let one = states(&r.dir.join("films/.job.pounce.saves"));
        assert!(one.contains("one-1"), "{one:?}");
        let old = match how {
            "renamed" => Some(r.dir.join("films/job one.pounce")),
            "moved" => Some(r.dir.join("done/job.pounce")),
            _ => None,
        };
        match &old {
            Some(to) => {
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::rename(&job, to).unwrap()
            }
            None => std::fs::remove_file(&job).unwrap(),
        }
        begin();
        let mut s = r.session("lin");
        open(&mut s, &job);
        let o = s.call("project", json!({"op": "versions", "path": job}));
        assert!(o["versions"].as_array().unwrap().is_empty(), "{how}: {o}");
        assert!(o["other_projects"].as_array().unwrap().iter().all(|x| x["same_origin"] == true) && o["note"].to_string().contains("template"), "{how}: {o}");
        s.refused("project", json!({"op": "open", "path": job, "version": "backup:1"}));
        saves(&mut s, "two", 0, 12);
        assert!(versions(&mut s, &job).iter().all(|x| !x.starts_with("one")) && versions(&mut s, &job).contains("two-10"), "{how}");
        assert!(one.is_subset(&states(&r.dir)), "{how}: {one:?} {:?}", states(&r.dir));
        if let Some(old) = &old {
            assert_eq!(versions(&mut s, old), all(&["", "one-0", "one-1"]), "{how}");
            open(&mut s, old);
            saves(&mut s, "one", 3, 1);
            assert_eq!(versions(&mut s, old), all(&["", "one-0", "one-1", "one-2"]), "{how}");
            assert!(versions(&mut s, &job).contains("two-10"), "{how}");
        }
    }
}
/// G8: to the last edit.
#[test]
fn what_is_discarded_is_kept_to_its_last_edit() {
    let r = Rig::new("discard");
    for first in [true, false] {
        for op in ["new", "close", "open"] {
            let mut s = r.session("lin");
            s.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
            if !first {
                s.marks(0, 1, "kept");
                s.kept("kept-0");
            }
            s.marks(1, 1, "last");
            let mut a = json!({"op": op, "discard": true});
            if op == "open" {
                a["path"] = json!(r.film)
            }
            let o = s.call("project", a);
            let f = PathBuf::from(o["discarded_to"].as_str().unwrap_or_else(|| panic!("{op} {first}: {o}")));
            let (was, left) = (state(&f), s.autosaves());
            assert!(was == "last-1" && left.is_empty(), "{op} {first}: discarded '{was}', kept beside it {left:?}: {o}");
        }
    }
}
