//! b-mend33: what a save of one who shares a film keeps of the others (`collab-shared-locks`). Two that have one film open, each in an engine of its own.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
fn does(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&person(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Ann and Bo, who share a film with a timeline.
fn two(name: &str) -> (Kit, Kit, PathBuf) {
    let a = empty(name);
    let f = a.dir.join("film.pounce");
    a.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    a.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36]}));
    does(&a, "project", json!({"op": "save"}));
    a.ok("collab", json!({"op": "share", "name": "Ann"}));
    let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
    does(&b, "project", json!({"op": "open", "path": f}));
    b.ok("collab", json!({"op": "share", "name": "Bo"}));
    (a, b, f)
}
fn save(k: &Kit) {
    does(k, "project", json!({"op": "save"}));
}
fn named(p: &Project) -> Vec<String> {
    p.snapshots.iter().map(|s| format!("{}{}", s.name, if s.note.is_empty() { String::new() } else { format!(" ({})", s.note) })).collect()
}
fn on_disk(f: &Path) -> Project {
    serialize::load_project(f).unwrap()
}
fn mark(k: &Kit, n: i64) {
    does(k, "marker", json!({"op": "add", "at": format!("{n}s"), "name": format!("m{n}")}));
}
fn markers(p: &Project) -> Vec<String> {
    let mut v: Vec<String> = p.sequences.values().flat_map(|s| s.markers.iter().map(|m| m.name.clone())).collect();
    v.sort();
    v
}
/// A state is given a name, each a second after the one before.
fn snap(k: &Kit, name: &str) -> String {
    static AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_700_000_000);
    let id = does(k, "snapshot", json!({"op": "add", "name": name}))["id"].as_str().unwrap().to_string();
    let at = AT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    k.app.engine.doc.edit("x", "", |p| { p.snapshots.last_mut().unwrap().at = at; Ok(()) }).unwrap();
    id
}
/// Whoever saves, and in whatever order: the states that each of them named are in the film and in what both have open, each is what it was when it was named, and one
/// that somebody renames, describes or removes is so for all.
#[test]
fn snapshots_of_everybody_stay() {
    let (a, b, f) = two("m33-snap");
    let snap = |k: &Kit, n: &str| snap(k, n);
    mark(&a, 1);
    let first = snap(&a, "first");
    save(&a);
    mark(&b, 2);
    snap(&b, "second");
    save(&b);
    assert_eq!(named(&on_disk(&f)), ["first", "second"]);
    assert_eq!(named(&b.p()), ["first", "second"], "in what he has open too");
    mark(&a, 3);
    snap(&a, "second");
    does(&a, "collab", json!({"op": "refresh"}));
    assert_eq!(named(&a.p()), ["first", "second", "second 2"], "a refresh brings them, and two of one name are told apart");
    save(&a);
    save(&b);
    for (who, k) in [("Ann", &a), ("Bo", &b)] {
        assert_eq!(named(&k.p()), ["first", "second", "second 2"], "{who}");
        for (n, want) in [("first", &["m1"][..]), ("second", &["m2"]), ("second 2", &["m1", "m3"])] {
            let to = k.dir.join(format!("{who}-{n}.pounce"));
            does(k, "snapshot", json!({"op": "branch", "id": n, "path": to}));
            assert_eq!(markers(&on_disk(&to)), want, "{who}: {n}");
        }
    }
    // one is renamed here, another one described there, a third one removed
    does(&a, "snapshot", json!({"op": "set", "id": first, "name": "the client's"}));
    does(&b, "snapshot", json!({"op": "set", "id": first, "note": "they liked it"}));
    does(&b, "snapshot", json!({"op": "remove", "id": "second"}));
    save(&b);
    save(&a);
    save(&b);
    for p in [&*a.p(), &*b.p(), &on_disk(&f)] {
        assert_eq!(named(p), ["the client's (they liked it)", "second 2"]);
        assert_eq!(markers(p), ["m1", "m2", "m3"]);
    }
    // both gave it another name: that is asked, and nothing is written over
    does(&a, "snapshot", json!({"op": "set", "id": first, "name": "A"}));
    does(&b, "snapshot", json!({"op": "set", "id": first, "name": "B"}));
    save(&b);
    let e = format!("{:#}", a.run_as(&person(), "project", json!({"op": "save"})).unwrap_err());
    assert!(e.contains("others have saved other values of project snapshots"), "{e}");
    does(&a, "collab", json!({"op": "refresh", "prefer": "theirs"}));
    save(&a);
    assert_eq!(named(&on_disk(&f)), ["B (they liked it)", "second 2"]);
}
/// A chain with a damaged one in it is no reason to lose the others, nor to refuse a save: it stays as it is, for `project op=check`.
#[test]
fn a_damaged_snapshot_takes_none_with_it() {
    let (a, b, f) = two("m33-hurt");
    for n in 1..4 {
        mark(&a, n);
        snap(&a, &format!("s{n}"));
    }
    a.app.engine.doc.edit("x", "", |p| { p.snapshots[1].hash = "0000000000000000".into(); Ok(()) }).unwrap();
    save(&a);
    mark(&b, 5);
    snap(&b, "Bo's");
    save(&b);
    let now = on_disk(&f);
    let mut have = named(&now);
    have.sort();
    assert_eq!(have, ["Bo's", "s1", "s2", "s3"]);
    let whole = pn_model::named::readable(&now.snapshots).len();
    assert_eq!((whole, named(&now)[..2].to_vec()), (2, vec!["s1".to_string(), "Bo's".into()]), "those that can be read are read");
    assert_eq!(markers(&now), ["m1", "m2", "m3", "m5"]);
}
/// A version before this one shares the film too. It writes the snapshots that it has itself: those that it leaves out are not removed here by that, and the next save
/// puts them back. One that somebody of this version removed is gone.
#[test]
fn a_version_before_takes_no_snapshot_away() {
    let (a, b, f) = two("m33-old");
    does(&a, "snapshot", json!({"op": "add", "name": "the cut"}));
    save(&a);
    // what Pounce 0.4 writes: its film with a marker more and without the snapshot, and its word in the folder
    let mut old = on_disk(&f);
    old.snapshots.clear();
    let s = old.active_sequence;
    old.seq_mut(s).unwrap().notes = "of the old one".into();
    let bytes = serialize::project_bytes(&old, f.parent()).unwrap();
    let h = hash64(bytes.as_bytes(), 0);
    let dir = pn_model::doc::shared::folder(&f);
    std::fs::write(dir.join(format!("saved-{h:016x}.pounce")), &bytes).unwrap();
    std::fs::write(dir.join("saved"), json!({"pounce": "saved", "hash": format!("{h:016x}"), "was": null}).to_string()).unwrap();
    std::fs::write(&f, &bytes).unwrap();
    does(&a, "collab", json!({"op": "refresh"}));
    assert_eq!((named(&a.p()), a.p().seq(s).unwrap().notes.as_str()), (vec!["the cut".to_string()], "of the old one"));
    save(&a);
    assert_eq!(named(&on_disk(&f)), ["the cut"]);
    does(&b, "collab", json!({"op": "refresh"}));
    assert_eq!(named(&b.p()), ["the cut"]);
    does(&b, "snapshot", json!({"op": "remove", "id": "the cut"}));
    save(&b);
    save(&a);
    assert!(named(&on_disk(&f)).is_empty() && named(&a.p()).is_empty());
}
/// What else a save takes from its own side alone (`merge3.rs` `rest`): where the film is and which it is, which timeline is open, who gave the numbers, what a newer
/// version wrote. Of none of them anything of the others is lost.
#[test]
fn what_is_of_one_side_takes_nothing_from_the_other() {
    let (a, b, f) = two("m33-rest");
    let uuid = on_disk(&f).uuid;
    // a hand-off of Ann's
    a.app.engine.doc.edit("x", "", |p| { p.handoffs.push(Handoff { uid: "abc".into(), name: "to Cleo".into(), at: 5 }); Ok(()) }).unwrap();
    // each opens a timeline of their own, and makes one
    does(&a, "timeline", json!({"op": "create", "name": "Ann's", "rate": "25", "size": [64, 36]}));
    save(&a);
    let of = |p: &Project, n: &str| p.sequences.values().find(|s| s.name == n).map(|s| s.id);
    does(&b, "timeline", json!({"op": "create", "name": "Bo's", "rate": "25", "size": [64, 36]}));
    save(&b);
    assert_eq!(on_disk(&f).handoffs.len(), 1, "after Bo has saved");
    save(&a);
    assert_eq!(a.p().active().unwrap().name, "Ann's");
    assert_eq!(b.p().active().unwrap().name, "Bo's");
    let now = on_disk(&f);
    assert_eq!((now.uuid.as_str(), now.handoffs.len(), now.sequences.len()), (uuid.as_str(), 1, 3));
    // the numbers of both are known by who gave them: what a third one, who was away, makes of the film before is joined with it
    for (who, k) in [("Ann", &a), ("Bo", &b)] {
        for n in ["Ann's", "Bo's"] {
            let (here, there) = (k.p(), &now);
            let (x, y) = (of(&here, n).unwrap(), of(there, n).unwrap());
            assert!(here.origins.of(x).is_some() && here.origins.of(x) == there.origins.of(y), "{who}: {n}: {:?} {:?}", here.origins.of(x), there.origins.of(y));
        }
    }
    // a newer version wrote something that this one does not know: a save of this one does not take it away, it is refused
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    v["what_comes_in_2030"] = json!({"of": "everybody"});
    let text = serde_json::to_string(&v).unwrap();
    let h = hash64(text.as_bytes(), 0);
    let dir = pn_model::doc::shared::folder(&f);
    std::fs::write(dir.join(format!("saved-{h:016x}.pounce")), &text).unwrap();
    std::fs::write(dir.join("saved"), json!({"pounce": "saved", "hash": format!("{h:016x}"), "was": null, "named": [format!("{h:016x}")]}).to_string()).unwrap();
    std::fs::write(&f, &text).unwrap();
    mark(&b, 7);
    let r = b.run_as(&person(), "project", json!({"op": "save"}));
    let there: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    assert_eq!(there["what_comes_in_2030"], json!({"of": "everybody"}), "{r:?}");
    assert!(r.is_err_and(|e| format!("{e:#}").contains("newer version")));
}
/// The same three states are joined when somebody's step is taken back from under those of others: a snapshot that the step made goes, one that it removed is back.
#[test]
fn a_step_with_a_snapshot_is_taken_back_from_under_others() {
    let k = empty("m33-undo");
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36]}));
    does(&k, "snapshot", json!({"op": "add", "name": "kept"}));
    k.ok("snapshot", json!({"op": "add", "name": "the agent's"}));
    mark(&k, 1);
    k.ok("history", json!({"op": "undo", "actor": "agent:t"}));
    assert_eq!((named(&k.p()), markers(&k.p())), (vec!["kept".to_string()], vec!["m1".to_string()]));
    k.ok("snapshot", json!({"op": "remove", "id": "kept"}));
    mark(&k, 2);
    does(&k, "snapshot", json!({"op": "add", "name": "another"}));
    k.ok("history", json!({"op": "undo", "actor": "agent:t"}));
    let mut have = named(&k.p());
    have.sort();
    assert_eq!((have, markers(&k.p())), (vec!["another".to_string(), "kept".into()], vec!["m1".to_string(), "m2".into()]));
    for n in ["kept", "another"] {
        does(&k, "snapshot", json!({"op": "compare", "id": n}));
    }
}
