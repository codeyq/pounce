//! A damaged project for agents: what was repaired, why it counts as changed, the way out of a refusal. And the lock of a track, which has one
//! rule whoever sets it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-repaired-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn call(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    call(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn app() -> Arc<App> {
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "x", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));
    for _ in 0..2 {
        ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}));
    }
    app
}
fn damage(f: &Path, change: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    let q = v["sequences"].as_object().unwrap().keys().next().unwrap().clone();
    change(&mut v["sequences"][q.as_str()]["video"][0]["clips"][0]);
    std::fs::write(f, v.to_string()).unwrap();
}

/// A lone link on a locked track is nothing once the track is open again, whoever opens it.
#[test]
fn opening_a_locked_track_clears_lone_links_both_ways() {
    for how in ["track", "param_set"] {
        let app = app();
        ok(&app, "track", json!({"op": "add", "kind": "video"}));
        let clips = |app: &App| -> Vec<(Id, Id)> {
            app.project().active().unwrap().tracks().flat_map(|t| &t.clips).map(|c| (c.id, c.link)).collect()
        };
        let v = clips(&app);
        ok(&app, "edit", json!({"op": "move", "clips": [format!("clip:{}", v[1].0)], "to": "0s", "dtrack": 1}));
        ok(&app, "edit", json!({"op": "link", "clips": v.iter().map(|c| format!("clip:{}", c.0)).collect::<Vec<_>>()}));
        assert!(clips(&app).iter().all(|c| c.1 != 0), "linked");
        ok(&app, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
        ok(&app, "edit", json!({"op": "delete", "clips": [format!("clip:{}", v[1].0)], "linked": false}));
        let left = clips(&app);
        assert!(left.len() == 1 && left[0].1 != 0, "on the locked track nothing changes: {left:?}");
        // what else is set leaves it alone
        match how {
            "track" => ok(&app, how, json!({"op": "set", "track": "V1", "values": {"name": "n", "locked": false}})),
            _ => {
                ok(&app, how, json!({"target": "track:V1", "values": {"name": "n"}}));
                assert_eq!(clips(&app), left);
                ok(&app, how, json!({"target": "track:V1", "values": {"locked": false}}))
            }
        };
        assert_eq!(clips(&app)[0].1, 0, "{how}: the link means nothing any more");
        assert_eq!(app.project().active().unwrap().video[0].name, "n");
    }
}
#[test]
fn a_repaired_project_is_unsaved_and_says_why() {
    let d = dir("unsaved");
    let app = app();
    let f = d.join("a.pounce");
    ok(&app, "project", json!({"op": "save_as", "path": f}));
    damage(&f, |c| c["speed"] = json!(0.0));
    let o = ok(&app, "project", json!({"op": "open", "path": f}));
    assert!(
        o["notes"][0].as_str().unwrap().contains("its speed was 0") && o["unsaved_because"].as_str().unwrap().contains("damaged"),
        "{o}"
    );
    let g = ok(&app, "project_get", json!({}));
    assert!(g["project"]["unsaved"] == true && g["project"]["unsaved_because"].is_string(), "{g}");
    ok(&app, "project", json!({"op": "save"}));
    let g = ok(&app, "project_get", json!({}));
    assert!(g["project"]["unsaved"] == false && g["project"]["unsaved_because"].is_null(), "{g}");
    let o = ok(&app, "project", json!({"op": "open", "path": f}));
    assert!(o["notes"].is_null() && o["unsaved_because"].is_null(), "{o}");
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn a_refused_file_names_its_older_states_and_one_opens() {
    let d = dir("older");
    let app = app();
    let f = d.join("a.pounce");
    ok(&app, "project", json!({"op": "save_as", "path": f}));
    damage(&f, |c| c["speed"] = json!("fast"));
    let e = format!("{:#}", call(&app, "project", json!({"op": "open", "path": f})).unwrap_err());
    assert!(e.contains("damaged") && !e.contains("older states"), "there is none yet: {e}");
    ok(&app, "project", json!({"op": "save", "overwrite": true}));
    ok(&app, "marker", json!({"op": "add", "at": "1s", "name": "later"}));
    ok(&app, "project", json!({"op": "save"}));
    damage(&f, |c| c["speed"] = json!("fast"));
    let bad = std::fs::read(&f).unwrap();
    let other = App::new(Engine::new());
    let e = format!("{:#}", call(&other, "project", json!({"op": "open", "path": f})).unwrap_err());
    assert!(e.contains("speed") && e.contains("op=versions") && e.contains("version"), "{e}");
    let v = ok(&other, "project", json!({"op": "versions", "path": f}));
    let list: Vec<String> = v["versions"].as_array().unwrap().iter().map(|v| v["path"].as_str().unwrap().to_string()).collect();
    assert!(list.len() >= 2 && list.iter().any(|p| p.ends_with(".a.pounce.saves/1.pounce")), "{v}");
    let older = d.join(".a.pounce.saves/1.pounce");
    drop(app);
    let o = ok(&other, "project", json!({"op": "open", "path": f, "version": older}));
    assert!(o["unsaved_because"].as_str().unwrap().contains("older version"), "{o}");
    let p = other.project();
    assert!(p.path == f.to_string_lossy() && p.active().unwrap().markers.is_empty() && other.engine.doc.dirty());
    assert_eq!(std::fs::read(&f).unwrap(), bad, "nothing is written before it is saved");
    ok(&other, "project", json!({"op": "save"}));
    assert_eq!(std::fs::read(d.join(".a.pounce.saves/1.pounce")).unwrap(), bad);
    let _ = std::fs::remove_dir_all(d);
}
