//! Grades of groups: a key on a node of one, and a group that lost its last clip (seen on the way in round 16).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
#[track_caller]
fn no(app: &App, tool: &str, a: Value) -> String {
    match as_(app, "agent:alice", tool, a.clone()) {
        Ok(o) => panic!("{tool} {a}: {o}"),
        Err(e) => format!("{e:#}"),
    }
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
fn film() -> (std::sync::Arc<App>, Vec<Value>) {
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
    let v = (0..3).map(|k| ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "mode": "overwrite", "at": k * 4}))["video"][0].clone()).collect();
    (app, v)
}
fn node(app: &App, c: &[Value], name: &str) -> (Value, Value) {
    let g = ok(app, "grade_group", json!({"op": "add", "clips": c, "name": name}))["group"].clone();
    let n = ok(app, "grade_group", json!({"op": "grade", "group": g}))["nodes"][0].clone();
    (g, n)
}
#[test]
fn a_node_of_a_group_has_keys() {
    let _home = Home::new();
    let (app, v) = film();
    let (g, n) = node(&app, &v[..2], "day");
    // one second into the second clip: that of every clip of the group
    ok(&app, "keyframe", json!({"op": "add", "target": n, "param": "exposure", "at": 5, "value": 1.0}));
    ok(&app, "keyframe", json!({"op": "add", "target": n, "param": "exposure", "at": 3, "value": 2.0}));
    let keys = |n: &Value| ok(&app, "keyframe", json!({"op": "list", "target": n, "param": "exposure"}))["value"]["keys"].as_array().unwrap().iter().map(|k| (k["t"].as_f64().unwrap(), k["v"].as_f64().unwrap())).collect::<Vec<_>>();
    assert_eq!(keys(&n), [(1.0, 1.0), (3.0, 2.0)]);
    ok(&app, "param_set", json!({"target": n, "values": {"exposure": 0.5}, "at": 6}));
    assert_eq!(keys(&n), [(1.0, 1.0), (2.0, 0.5), (3.0, 2.0)]);
    ok(&app, "keyframe", json!({"op": "move", "target": n, "param": "exposure", "at": 5, "to": 0}));
    ok(&app, "keyframe", json!({"op": "remove", "target": n, "param": "exposure", "at": 3}));
    assert_eq!(keys(&n), [(0.0, 1.0), (2.0, 0.5)]);
    // where no clip of it lies there is no time of it, and nothing is done
    for (tool, a) in [
        ("keyframe", json!({"op": "add", "target": n, "param": "exposure", "at": 9, "value": 1.0})),
        ("keyframe", json!({"op": "remove", "target": n, "param": "exposure", "at": 10})),
        ("keyframe", json!({"op": "move", "target": n, "param": "exposure", "at": 0, "to": 9})),
        ("param_set", json!({"target": n, "values": {"exposure": 3.0}, "at": 9})),
    ] {
        let e = no(&app, tool, a);
        assert!(e.contains("no clip of group:") && e.contains(g.as_str().unwrap()) && e.contains("'t'") && !e.contains("at is required"), "{tool}: {e}");
    }
    assert_eq!(keys(&n), [(0.0, 1.0), (2.0, 0.5)]);
    // without a time it is said that there is none
    let e = no(&app, "keyframe", json!({"op": "add", "target": n, "param": "exposure", "value": 1.0}));
    assert!(e.contains("at is required"), "{e}");
    ok(&app, "keyframe", json!({"op": "clear", "target": n, "param": "exposure", "at": 9}));
    // the one on top, where two lie over each other
    let top = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "overwrite", "at": 1, "track": "V2"}))["video"][0].clone();
    ok(&app, "grade_group", json!({"op": "add", "clips": [top], "group": g}));
    ok(&app, "keyframe", json!({"op": "add", "target": n, "param": "exposure", "at": 2, "value": 1.0}));
    assert_eq!(keys(&n), [(1.0, 1.0)]);
}
#[test]
fn a_group_without_clips_is_gone() {
    let _home = Home::new();
    let (app, v) = film();
    let (day, _) = node(&app, &v[..2], "day");
    let name = |app: &App| app.project().groups.iter().map(|g| g.name.clone()).collect::<Vec<_>>();
    // one clip stays in it
    let o = ok(&app, "grade_group", json!({"op": "add", "clips": [v[0]], "name": "night"}));
    let night = o["group"].clone();
    assert!(name(&app) == ["day", "night"], "{o}");
    // the last one goes: in a dry run too
    for dry in [true, false] {
        let o = ok(&app, "grade_group", json!({"op": "add", "clips": [v[1]], "group": night, "dry_run": dry}));
        assert!(o["diff"]["project"].to_string().contains(&format!("removed {} day", day.as_str().unwrap())), "{o}");
    }
    assert_eq!(name(&app), ["night"]);
    ok(&app, "history", json!({"op": "undo"}));
    assert_eq!(name(&app), ["day", "night"]);
    // one that another timeline uses stays
    ok(&app, "timeline", json!({"op": "duplicate", "name": "u"}));
    let o = ok(&app, "grade_group", json!({"op": "add", "clips": [v[1]], "group": night}));
    assert!(name(&app) == ["day", "night"], "{o}");
    // to the group it is in already
    let o = ok(&app, "grade_group", json!({"op": "add", "clips": [v[0], v[1]], "group": night}));
    assert!(name(&app) == ["day", "night"], "{o}");
    // one that is new and has no clips yet is not touched by what others do
    app.engine.doc.edit("g", "", |p| { let id = p.new_id(); p.groups.push(pn_model::GradeGroup { id, name: "kept".into(), ..Default::default() }); Ok(()) }).unwrap();
    ok(&app, "grade_group", json!({"op": "add", "clips": [v[2]], "group": night}));
    assert_eq!(name(&app), ["day", "night", "kept"]);
}
