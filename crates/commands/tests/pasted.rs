//! N5 of round 14 (target/scratch/review14-agent/agent-use-14.md), F7 of round 15: what a paste of attributes leaves out of the copied clip is said (fades, transitions,
//! versions of its grade), and that it was pasted onto the other half.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
struct Film {
    app: Arc<App>,
    v: Vec<String>,
    a: String,
    _home: Home,
}
fn film() -> Film {
    let _home = Home::new();
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
    let v: Vec<String> = (0..3).map(|_| ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    let dir = std::env::temp_dir().join(format!("pn-pasted-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("t.wav");
    if !f.exists() {
        pn_media::write_wav(&f, 48_000, 1, 16, &vec![0.1; 96_000]).unwrap();
    }
    let m = ok(&app, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let a = ok(&app, "place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0}))["audio"][0].as_str().unwrap().to_string();
    Film { app, v, a, _home }
}
#[test]
fn what_is_left_out_is_said() {
    let f = film();
    let (app, v) = (&f.app, &f.v);
    ok(app, "param_set", json!({"target": v[0], "values": {"opacity": 50, "fade_in": "10f", "fade_out": "5f"}}));
    ok(app, "transition", json!({"op": "set", "clips": [v[0]], "edge": "head", "type": "cross_dissolve", "dur": "4f"}));
    ok(app, "grade_node", json!({"op": "add", "clip": v[0]}));
    ok(app, "grade_version", json!({"op": "add", "clips": [v[0]], "name": "2"}));
    ok(app, "edit", json!({"op": "copy", "clips": [v[0]]}));
    for dry in [true, false] {
        let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[2]], "dry_run": dry}));
        let w = said(&o);
        assert!(w.iter().any(|w| w.contains(&v[0]) && w.contains("fades (0.40 s in, 0.20 s out)") && w.contains("what=[\"fades\"]")), "{o}");
        assert!(w.iter().any(|w| w.contains("transitions (cross_dissolve at its head)")), "{o}");
        assert!(w.iter().any(|w| w.contains("1 other version of its grade, which was not pasted")), "{o}");
    }
    // where they are pasted, or the clip has none, nothing is said
    let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[2]], "what": ["fades"]}));
    assert!(!said(&o).iter().any(|w| w.contains("fades (") || w.contains("version")), "{o}");
    ok(app, "edit", json!({"op": "copy", "clips": [v[1]]}));
    let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[2]]}));
    assert!(said(&o).iter().all(|w| !w.contains("fades") && !w.contains("transitions") && !w.contains("version")), "{o}");
    // a person sees the dialog with the kinds
    ok(app, "edit", json!({"op": "copy", "clips": [v[0]]}));
    assert!(said(&as_(app, "person", "edit", json!({"op": "paste_attributes", "clips": [v[2]]})).unwrap()).is_empty());
}
#[test]
fn onto_the_other_half_nothing_is_pasted_and_that_is_said() {
    let f = film();
    let (app, v) = (&f.app, &f.v);
    ok(app, "param_set", json!({"target": v[0], "values": {"opacity": 50}}));
    ok(app, "param_set", json!({"target": f.a, "values": {"volume": -6}}));
    ok(app, "edit", json!({"op": "copy", "clips": [v[0]], "linked": false}));
    let e = as_(app, "agent:alice", "edit", json!({"op": "paste_attributes", "clips": [f.a]})).unwrap_err().to_string();
    assert!(e.contains("have no audio"), "{e}");
    let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[1], f.a]}));
    assert!(said(&o).iter().any(|w| w.contains(&format!("{} is sound, and what was copied is pictures: nothing was pasted there", f.a))), "{o}");
    let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[1], v[2], f.a], "what": ["volume"]}));
    assert!(said(&o).iter().any(|w| w.contains("and 1 more are pictures, and volume is of sound")), "{o}");
    ok(app, "edit", json!({"op": "copy", "clips": [f.a], "linked": false}));
    let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[1], f.a], "what": ["volume"]}));
    assert!(said(&o).iter().any(|w| w.contains(&format!("{} is a picture, and volume is of sound", v[1]))), "{o}");
    let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[2], f.a]}));
    assert!(said(&o).iter().any(|w| w.contains(&format!("{} is a picture, and what was copied is sound", v[2]))), "{o}");
    // both halves, each to its own; and one that has the same values already
    ok(app, "edit", json!({"op": "copy", "clips": [v[0], f.a]}));
    for _ in 0..2 {
        let o = ok(app, "edit", json!({"op": "paste_attributes", "clips": [v[1], f.a]}));
        assert!(!said(&o).iter().any(|w| w.contains("nothing was pasted there")), "{o}");
    }
}
