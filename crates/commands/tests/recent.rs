//! Projects opened on this Mac: in the order of opening, with what became of their files.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::PathBuf;

/// A home of its own, dropped last.
struct Mac {
    k: Kit,
    home: pn_base::Home,
}
fn mac(name: &str) -> Mac {
    let home = pn_base::Home::new();
    let k = empty(name);
    // projects are renamed and moved here
    k.app.allow("move").unwrap();
    Mac { k, home }
}
impl Mac {
    fn recent(&self) -> Vec<Value> {
        self.k.ok("project", json!({"op": "recent"}))["recent"].as_array().unwrap().clone()
    }
    fn names(&self) -> Vec<String> {
        self.recent().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    }
    /// A project of one title, saved as `name`.
    fn make(&self, name: &str) -> PathBuf {
        let path = self.k.dir.join(format!("{name}.pounce"));
        self.k.ok("project", json!({"op": "new", "name": name, "rate": "25", "size": [320, 180], "discard": true}));
        self.k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
        self.k.ok("project", json!({"op": "save_as", "path": path}));
        path
    }
    fn open(&self, p: &std::path::Path) {
        self.k.ok("project", json!({"op": "open", "path": p, "discard": true}));
    }
}
#[test]
fn the_list_follows_the_opening_and_flags_what_is_gone() {
    let m = mac("recent");
    assert!(m.recent().is_empty());
    // what was never in a file is not in the list
    m.k.ok("project", json!({"op": "new", "name": "Nowhere", "discard": true}));
    assert!(m.recent().is_empty());
    let (a, b, c) = (m.make("A"), m.make("B"), m.make("C"));
    assert_eq!(m.names(), ["C", "B", "A"]);
    // opening puts in front, whoever opens; each project is there once
    m.open(&a);
    assert_eq!(m.names(), ["A", "C", "B"]);
    m.open(&b);
    m.open(&a);
    m.open(&b);
    assert_eq!(m.names(), ["B", "A", "C"]);
    let r = m.recent();
    assert_eq!(r[0]["path"], json!(b));
    assert!(r[0]["open"] == true && r[1].get("open").is_none());
    assert!(r.iter().all(|x| x["missing"] == false && x["opened_unix"].as_u64().is_some_and(|t| t > 1_700_000_000)), "{r:?}");
    // saving what is open does not move anything; a new place is a new project
    m.k.ok("project", json!({"op": "save"}));
    assert_eq!(m.names(), ["B", "A", "C"]);
    m.k.ok("project", json!({"op": "save_as", "path": m.k.dir.join("B2.pounce")}));
    assert_eq!(m.recent()[0]["path"], json!(m.k.dir.join("B2.pounce")));
    // a file that cannot be opened is none that was opened
    std::fs::write(m.k.dir.join("bad.pounce"), "not a project").unwrap();
    m.k.no("project", json!({"op": "open", "path": m.k.dir.join("bad.pounce")}));
    assert_eq!(m.recent().len(), 4);
    // one that is gone stays, marked
    std::fs::remove_file(&c).unwrap();
    let r = m.recent();
    let of = |p: &PathBuf| r.iter().find(|x| x["path"] == json!(p)).unwrap()["missing"].clone();
    assert_eq!((of(&a), of(&c)), (json!(false), json!(true)));
    // another process has the same list (a new application on the same home)
    let other = empty("recent_other");
    assert_eq!(other.ok("project", json!({"op": "recent"}))["recent"].as_array().unwrap().iter().map(|x| &x["path"]).collect::<Vec<_>>(), r.iter().map(|x| &x["path"]).collect::<Vec<_>>());
    other.ok("project", json!({"op": "open", "path": a, "discard": true}));
    assert_eq!(m.recent()[0]["path"], json!(a));
    // renamed and moved projects are found where they are
    m.k.ok("project_manager", json!({"op": "rename", "path": b, "name": "B renamed"}));
    let d = m.k.dir.join("elsewhere");
    std::fs::create_dir_all(&d).unwrap();
    m.k.ok("project_manager", json!({"op": "move", "path": m.k.dir.join("B renamed.pounce"), "to": d}));
    let r = m.recent();
    let x = r.iter().find(|x| x["path"] == json!(d.join("B renamed.pounce"))).unwrap();
    assert!(x["missing"] == false && x["name"] == "B renamed", "{x}");
    assert!(!r.iter().any(|x| x["path"] == json!(b)));
    // taken off the list, the file stays
    m.k.ok("project", json!({"op": "recent_remove", "path": a}));
    assert!(a.is_file() && !m.recent().iter().any(|x| x["path"] == json!(a)));
    assert!(m.k.no("project", json!({"op": "recent_remove", "path": a})).contains("not in the list"));
    // reading the list can be rehearsed and leaves the project alone
    let rev = m.k.app.engine.doc.revision();
    m.k.ok("project", json!({"op": "recent"}));
    assert_eq!(m.k.app.engine.doc.revision(), rev);
}
#[test]
fn the_list_ends_somewhere_and_comes_from_older_settings() {
    let m = mac("recent_old");
    let old: Vec<Value> = (0..30).map(|i| json!({"path": format!("/nowhere/{i}.pounce"), "name": format!("{i}"), "at": 1_700_000_000 - i})).collect();
    let keep = json!({"language": 1, "recent": old});
    std::fs::write(pn_base::support_dir().join("settings.json"), keep.to_string()).unwrap();
    assert!(pn_base::support_dir().starts_with(m.home.path()));
    assert_eq!(m.names()[..3], ["0", "1", "2"]);
    // the settings are written again without it: it is in its own file by then
    assert!(pn_base::support_dir().join("Recent.json").is_file());
    let a = m.make("A");
    let r = m.recent();
    assert_eq!((r.len(), r[0]["path"].clone(), r[1]["name"].clone(), r[1]["missing"].clone()), (20, json!(a), json!("0"), json!(true)));
    // from here on it is a list of its own: what the settings say does not matter any more
    std::fs::write(pn_base::support_dir().join("settings.json"), "{}").unwrap();
    assert_eq!(empty("recent_old_again").ok("project", json!({"op": "recent"}))["recent"].as_array().unwrap().len(), 20);
    // a damaged list is no reason not to open a project
    std::fs::write(pn_base::support_dir().join("Recent.json"), "{").unwrap();
    m.open(&a);
    assert_eq!(m.names(), ["A"]);
}
/// Pictures come with the entry, change with it and go with it.
#[test]
fn pictures_of_projects() {
    let m = mac("recent_pictures");
    let (a, b) = (m.make("A"), m.make("B"));
    let list = &m.k.app.recent;
    let of = |p: &PathBuf| list.list().iter().find(|r| r.path == p.to_string_lossy()).and_then(|r| r.poster());
    assert!(m.recent()[0].get("poster").is_none());
    list.picture(&a.to_string_lossy(), b"one").unwrap();
    list.picture(&b.to_string_lossy(), b"two").unwrap();
    // one that is not in the list gets none
    list.picture("/nowhere.pounce", b"three").unwrap();
    assert_eq!(std::fs::read_dir(pn_commands::recent::posters()).unwrap().count(), 2);
    let first = of(&a).unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), b"one");
    assert_eq!(m.recent()[1]["poster"], json!(first));
    // the picture stays with it when it is opened again, and when it is renamed
    m.open(&a);
    assert_eq!(of(&a), Some(first.clone()));
    list.picture(&a.to_string_lossy(), b"later").unwrap();
    let second = of(&a).unwrap();
    assert!(second != first && !first.exists() && second.exists());
    m.k.ok("project", json!({"op": "open", "path": b, "discard": true}));
    m.k.ok("project_manager", json!({"op": "rename", "path": a, "name": "A2"}));
    assert_eq!(of(&m.k.dir.join("A2.pounce")), Some(second.clone()));
    m.k.ok("project", json!({"op": "recent_remove", "path": m.k.dir.join("A2.pounce")}));
    assert!(!second.exists() && of(&b).is_some_and(|p| p.exists()));
}
