//! V-6, W7 as commands: where a project goes whose file was renamed, moved or deleted while it was open, and what is said.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn kit(name: &str) -> Kit {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-mvc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("a")).unwrap();
    let k = Kit { app: App::new(Engine::new()), dir: dir.canonicalize().unwrap(), _home };
    k.ok("project", json!({"op": "new", "name": "film", "discard": true}));
    k.ok("project", json!({"op": "save_as", "path": k.at("a/film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "one", "rate": "25"}));
    k
}
impl Kit {
    fn at(&self, p: &str) -> PathBuf {
        self.dir.join(p)
    }
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        format!("{:#}", self.run(tool, a.clone()).map(|o| o.to_string()).expect_err(tool))
    }
    fn project(&self) -> Value {
        self.ok("project_get", json!({}))["project"].clone()
    }
}
#[test]
fn a_moved_project_is_saved_where_it_is() {
    let k = kit("moved");
    std::fs::rename(k.at("a/film.pounce"), k.at("a/mv2.pounce")).unwrap();
    let p = k.project();
    assert!(p["moved_to"] == json!(k.at("a/mv2.pounce")) && p["note"].as_str().unwrap().contains("renamed or moved"), "{p}");
    // what is expected is still so: nobody changed it
    let rev = k.ok("project_get", json!({}))["rev"].clone();
    k.ok("timeline", json!({"op": "create", "name": "two", "rate": "25", "expect_rev": rev}));
    let o = k.ok("project", json!({"op": "save"}));
    assert!(o["saved"] == json!(k.at("a/mv2.pounce")) && o["moved_from"] == json!(k.at("a/film.pounce")) && o["note"].as_str().unwrap().contains("is the project now"), "{o}");
    assert!(!k.at("a/film.pounce").exists());
    let p = k.project();
    assert!(p["path"] == json!(k.at("a/mv2.pounce")) && p["moved_to"].is_null() && p["unsaved"] == false, "{p}");
    // the next one says nothing
    k.ok("timeline", json!({"op": "create", "name": "three", "rate": "25"}));
    assert!(k.ok("project", json!({"op": "save"}))["moved_from"].is_null());
    // with its folder, which is not made again
    std::fs::rename(k.at("a"), k.at("b")).unwrap();
    k.ok("timeline", json!({"op": "create", "name": "four", "rate": "25"}));
    let o = k.ok("project", json!({"op": "save"}));
    assert!(o["saved"] == json!(k.at("b/mv2.pounce")) && !k.at("a").exists(), "{o}");
}
/// V-6, N9: put aside as a backup, or with a copy in its old place: it is asked about.
#[test]
fn a_project_that_was_put_aside_is_asked_about() {
    let k = kit("aside");
    for (to, copy) in [("a/film.pounce.bak", false), ("a/film.orig.pounce", true)] {
        std::fs::rename(k.at("a/film.pounce"), k.at(to)).unwrap();
        if copy {
            std::fs::copy(k.at(to), k.at("a/film.pounce")).unwrap();
        }
        let aside = std::fs::read(k.at(to)).unwrap();
        k.ok("timeline", json!({"op": "create", "name": to, "rate": "25"}));
        let p = k.project();
        assert!(p["file_gone"].as_str().unwrap().contains(to) && p["moved_to"].is_null() && p["note"].as_str().unwrap().contains("save_as"), "{p}");
        let e = k.no("project", json!({"op": "save"}));
        assert!(e.contains(to) && e.contains("not followed") && e.contains("project(op=save_as)") && e.contains("overwrite=true"), "{e}");
        assert_eq!((k.at("a/film.pounce").exists(), k.project()["unsaved"].clone()), (copy, json!(true)));
        k.ok("project", json!({"op": "autosave"}));
        let o = k.ok("project", json!({"op": "save", "overwrite": true}));
        assert!(o["saved"] == json!(k.at("a/film.pounce")) && std::fs::read(k.at(to)).unwrap() == aside, "{o}");
        assert!(k.project()["file_gone"].is_null());
    }
}
/// N8: where another project lies now nothing is saved, like with save_as, and it is said which one it is.
#[test]
fn another_project_in_its_place_is_refused() {
    let k = kit("other");
    let d = pn_model::Document::new(pn_model::Project { name: "Holiday".into(), ..Default::default() });
    d.save(Some(&k.at("a/holiday.pounce"))).unwrap();
    let bytes = std::fs::read(k.at("a/holiday.pounce")).unwrap();
    drop(d);
    let refused = |k: &Kit| {
        for a in [json!({"op": "save"}), json!({"op": "save", "overwrite": true})] {
            let e = k.no("project", a);
            assert!(e.contains("another project now ('Holiday')") && e.contains("project(op=save_as)") && !e.contains("overwrite"), "{e}");
        }
        let e = k.no("project", json!({"op": "save_as", "path": k.at("a/film.pounce"), "overwrite": true}));
        assert!(e.contains("Holiday") || e.contains("another project"), "{e}");
        let p = k.project();
        assert!(p["place_of"] == "Holiday" && p["note"].as_str().unwrap().contains("save_as"), "{p}");
    };
    std::fs::rename(k.at("a/film.pounce"), k.at("a/kept")).unwrap();
    std::os::unix::fs::symlink("holiday.pounce", k.at("a/film.pounce")).unwrap();
    refused(&k);
    std::fs::remove_file(k.at("a/film.pounce")).unwrap();
    std::fs::rename(k.at("a/kept"), k.at("a/film.pounce")).unwrap();
    k.ok("project", json!({"op": "save"}));
    k.ok("timeline", json!({"op": "create", "name": "two", "rate": "25"}));
    std::fs::rename(k.at("a/holiday.pounce"), k.at("a/film.pounce")).unwrap();
    refused(&k);
    assert_eq!(std::fs::read(k.at("a/film.pounce")).unwrap(), bytes);
    let o = k.ok("project", json!({"op": "save_as", "path": k.at("a/mine.pounce")}));
    assert_eq!(o["saved"], json!(k.at("a/mine.pounce")));
    // a link to the own file: the note names the file that was written
    std::fs::create_dir(k.at("b")).unwrap();
    std::fs::rename(k.at("a/mine.pounce"), k.at("b/real.pounce")).unwrap();
    std::os::unix::fs::symlink("../b/real.pounce", k.at("a/mine.pounce")).unwrap();
    k.ok("timeline", json!({"op": "create", "name": "three", "rate": "25"}));
    let o = k.ok("project", json!({"op": "save"}));
    let saved = PathBuf::from(o["saved"].as_str().unwrap());
    assert!(!std::fs::symlink_metadata(&saved).unwrap().file_type().is_symlink(), "the file, not the link: {o}");
    let saved = saved.canonicalize().unwrap();
    let note = o["note"].as_str().unwrap();
    assert!(saved == k.at("b/real.pounce") && note.contains(&format!("{} is a link to {}", k.at("a/mine.pounce").display(), o["saved"].as_str().unwrap())), "{o}");
    assert!(pn_model::serialize::load_project(&k.at("b/real.pounce")).unwrap().sequences.values().any(|s| s.name == "three"));
}
#[test]
fn a_project_that_is_not_there_is_asked_about() {
    let k = kit("gone");
    std::fs::remove_file(k.at("a/film.pounce")).unwrap();
    let p = k.project();
    assert!(p["file_gone"].as_str().unwrap().contains("deleted") && p["note"].as_str().unwrap().contains("save_as"), "{p}");
    let e = k.no("project", json!({"op": "save"}));
    assert!(e.contains("not there any more") && e.contains("project(op=save_as)") && e.contains("overwrite=true") && !k.at("a/film.pounce").exists(), "{e}");
    assert_eq!(k.project()["unsaved"], true);
    let o = k.ok("project", json!({"op": "save", "overwrite": true}));
    assert!(o["saved"] == json!(k.at("a/film.pounce")) && k.at("a/film.pounce").exists(), "{o}");
    // in the Trash
    k.ok("timeline", json!({"op": "create", "name": "two", "rate": "25"}));
    std::fs::create_dir_all(k.at(".Trash")).unwrap();
    std::fs::rename(k.at("a/film.pounce"), k.at(".Trash/film.pounce")).unwrap();
    let trashed = std::fs::read(k.at(".Trash/film.pounce")).unwrap();
    assert_eq!(k.project()["file_gone"], "in the Trash");
    assert!(k.no("project", json!({"op": "save"})).contains("in the Trash"));
    // another file; the one in the Trash stays
    let o = k.ok("project", json!({"op": "save_as", "path": k.at("a/new.pounce")}));
    assert!(o["saved"] == json!(k.at("a/new.pounce")) && std::fs::read(k.at(".Trash/film.pounce")).unwrap() == trashed, "{o}");
    assert!(k.project()["file_gone"].is_null());
    // the folder too: it is not made again
    k.ok("timeline", json!({"op": "create", "name": "three", "rate": "25"}));
    std::fs::remove_dir_all(k.at("a")).unwrap();
    k.no("project", json!({"op": "save"}));
    let e = k.no("project", json!({"op": "save", "overwrite": true}));
    assert!(e.contains("folder") && !k.at("a").exists(), "{e}");
}
