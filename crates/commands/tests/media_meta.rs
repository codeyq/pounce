//! The fields that people write about takes (media-metadata-editor): scene, shot, take, camera, reel, comments, keywords and fields of one's own, for
//! many items at once; what the file says stays underneath.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::json;

/// A batch of a hundred items is one step, comes back from the file, and is undone as one.
#[test]
fn a_batch_of_a_hundred_persists() {
    let k = empty("meta-batch");
    let mut p = Project::default();
    let ids: Vec<Id> = (0..100)
        .map(|i| {
            let mut m = MediaItem { name: format!("C{i:04}"), path: format!("/nowhere/C{i:04}.mov"), offline: true, ..Default::default() };
            m.info.reel = "A001".into();
            m.info.meta.insert("camera.model".into(), "ILCE-7RM5".into());
            if i % 2 == 0 {
                m.info.meta.insert("slate.scene".into(), "7".into());
            }
            p.add_media(m)
        })
        .collect();
    let path = k.dir.join("p.pounce");
    k.app.engine.doc.reset(p);
    let all: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
    let before = k.app.project();
    let steps = k.app.engine.doc.position().0;
    let meta = json!({"scene": "12", "shot": "B", "take": "3", "camera": "B cam", "reel": "B007", "comments": "use this", "keywords": ["beach", "风"], "field:mood": "calm"});
    k.ok("media_set", json!({"op": "set", "ids": all, "values": {"meta": meta}}));
    assert_eq!(k.app.engine.doc.position().0, steps + 1, "one step");
    let is = |p: &Project| {
        for i in &ids {
            let m = &p.media[i];
            let f = ["scene", "shot", "take", "camera", "reel", "mood"].map(|f| m.field(f));
            assert_eq!((f, m.notes.as_str(), m.keywords.join("|").as_str()), (["12", "B", "3", "B cam", "B007", "calm"], "use this", "beach|风"), "{}", m.name);
            assert_eq!(m.info, before.media[i].info, "the file's own stay");
        }
    };
    is(&k.app.project());
    k.ok("project", json!({"op": "save_as", "path": path}));
    let again = App::new(Engine::new());
    again.call(&Ctx::none(), "project", json!({"op": "open", "path": path})).unwrap();
    is(&again.project());
    assert_eq!(again.project().media.len(), 100);
    k.ok("history", json!({"op": "undo"}));
    assert!(k.app.project().media == before.media, "one undo takes all of it back");
}
/// What is seen is what was written, else the slate's, else the file's; taking it out shows that again. The inspector's parameters are the same fields.
#[test]
fn the_file_speaks_where_nobody_wrote() {
    let k = empty("meta-file");
    let mut p = Project::default();
    let mut m = MediaItem { name: "C".into(), path: "/nowhere/C.mov".into(), offline: true, ..Default::default() };
    m.info.reel = "A001".into();
    m.info.meta.insert("camera.model".into(), "ILCE-7RM5".into());
    m.info.meta.insert("slate.take".into(), "4".into());
    let id = p.add_media(m);
    k.app.engine.doc.reset(p);
    let t = format!("media:{id}");
    let get = |f: &str| k.ok("param_get", json!({"target": t, "params": [f]}))["params"][0]["value"].as_str().unwrap().to_string();
    let all = |k: &Kit| ["scene", "shot", "take", "camera", "reel"].map(|f| { let _ = k; get(f) });
    assert_eq!(all(&k), ["", "", "4", "ILCE-7RM5", "A001"]);
    k.ok("param_set", json!({"target": t, "values": {"take": "5", "reel": "B002", "scene": " 1A "}}));
    assert_eq!(all(&k), ["1A", "", "5", "ILCE-7RM5", "B002"]);
    // what the file says anyway is not written, and what is emptied shows it again
    k.ok("param_set", json!({"target": t, "values": {"take": "4", "reel": ""}}));
    k.ok("media_set", json!({"op": "set", "ids": [t], "values": {"scene": null}}));
    assert_eq!(all(&k), ["", "", "4", "ILCE-7RM5", "A001"]);
    assert!(k.app.project().media[&id].fields.is_empty());
    // the list of the pool shows the same
    k.ok("media_set", json!({"op": "set", "ids": [t], "values": {"reel": "R9", "field:look": "warm"}}));
    let o = k.ok("media_table", json!({"op": "rows", "columns": ["reel", "take", "camera", "field:look"]}));
    assert!(o.to_string().contains("R9") && o.to_string().contains("ILCE-7RM5") && o.to_string().contains("warm"), "{o}");
    for (v, says) in [(json!({"meta": {"colour": "x"}}), "unknown field 'colour'"), (json!({"meta": {"field:": "x"}}), "unknown field"), (json!({"meta": "x"}), "must be an object"), (json!({"scene": 3}), "must be a string")] {
        let e = k.no("media_set", json!({"op": "set", "ids": [t], "values": v}));
        assert!(e.contains(says), "{v}: {e}");
    }
}
