//! Gate V-6, run 15 (target/scratch/review15-agent/agent-use-15.md), F6: tracks are called by their place. What is called otherwise after an operation is said,
//! and in a call of several operations a label that means another track by then.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    app.call(&Ctx { actor, ..Ctx::none() }, tool, a).map(|o| o.json)
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
fn film() -> (Arc<App>, [Id; 2]) {
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
    for n in ["zh", "en"] {
        ok(&app, "track", json!({"op": "add", "kind": "subtitle", "name": n}));
    }
    for t in ["S1", "S1", "S1"] {
        ok(&app, "subtitle", json!({"op": "add", "text": "x", "at": 0, "dur": 1, "track": t}));
    }
    let s = app.project().active().cloned().unwrap();
    (app, [s.subs[0].id, s.subs[1].id])
}
fn labels(o: &Value) -> Vec<(String, String, String)> {
    let s = |v: &Value| v.as_str().unwrap().to_string();
    o["labels"].as_array().into_iter().flatten().map(|l| (s(&l["track"]), s(&l["was"]), s(&l["is"]))).collect()
}
#[test]
fn tracks_that_are_called_otherwise_are_named() {
    let (app, [zh, en]) = film();
    let t = |i: Id, a: &str, b: &str| (format!("track:{i}"), a.to_string(), b.to_string());
    let moved = [t(zh, "S1", "S2"), t(en, "S2", "S1")];
    let d = ok(&app, "track", json!({"op": "move", "track": "S2", "index": 0, "dry_run": true}));
    assert_eq!(labels(&d), moved, "{d}");
    let o = ok(&app, "track", json!({"op": "move", "track": "S2", "index": 0}));
    assert_eq!(labels(&o), moved, "{o}");
    assert!(o["labels"][0]["name"] == "zh" && said(&o).is_empty(), "{o}");
    // one that goes, one that comes
    let o = ok(&app, "track", json!({"op": "remove", "track": format!("track:{en}")}));
    assert_eq!(labels(&o), [t(zh, "S2", "S1")], "{o}");
    let o = ok(&app, "track", json!({"op": "add", "kind": "subtitle", "index": 0, "name": "fr"}));
    assert!(labels(&o) == [t(zh, "S1", "S2")] && o["track"] == "S1", "{o}");
    let o = ok(&app, "track", json!({"op": "duplicate", "track": "S1"}));
    assert_eq!(labels(&o), [t(zh, "S2", "S3")], "{o}");
    // where all are called as before, nothing is said
    for a in [json!({"op": "add", "kind": "subtitle"}), json!({"op": "set", "track": "S1", "values": {"name": "x"}}), json!({"op": "move", "track": "S1", "index": 0})] {
        let o = ok(&app, "track", a);
        assert!(o["labels"].is_null(), "{o}");
    }
}
/// The case of the report: English (empty) is moved to the first place, and "S2" is removed after it.
#[test]
fn a_label_that_means_another_track_in_the_same_call_is_named() {
    let (app, [zh, en]) = film();
    let ops = |v: Vec<Value>, dry: bool| ok(&app, "batch", json!({"ops": v, "dry_run": dry}));
    let go = || vec![json!({"tool": "track", "args": {"op": "move", "track": "S2", "index": 0}}), json!({"tool": "track", "args": {"op": "remove", "track": "S2"}})];
    for dry in [true, false] {
        let o = ops(go(), dry);
        let w = said(&o);
        assert!(w.iter().any(|w| w.contains(&format!("S2 is track:{zh} 'zh', which was S1 when this call began (")) && w.contains("what was S2 'en' is S1 now")), "{o}");
        // the first S2 is what it was
        assert_eq!(w.iter().filter(|w| w.contains("when this call began")).count(), 1, "{o}");
    }
    assert!(app.project().active().unwrap().subs.iter().all(|t| t.id == en));
    ok(&app, "history", json!({"op": "undo"}));
    // by any command that takes a label, and by words of the selector; one that is gone, one that this call made
    for (next, words) in [
        (json!({"tool": "param_set", "args": {"target": "S1", "values": {"solo": true}}}), vec!["S1 is track:", "'en'", "which was S2", "what was S1 'zh' is S2 now"]),
        (json!({"tool": "track", "args": {"op": "set", "track": "s1", "values": {"muted": true}}}), vec!["S1 is track:", "which was S2"]),
        (json!({"tool": "select", "args": {"clips": "track:S2"}}), vec!["S2 is track:", "which was S1"]),
    ] {
        let o = ops(vec![json!({"tool": "track", "args": {"op": "move", "track": "S2", "index": 0}}), next.clone()], true);
        assert!(said(&o).iter().any(|w| words.iter().all(|x| w.contains(x))), "{next}: {o}");
    }
    let o = ops(vec![json!({"tool": "track", "args": {"op": "remove", "track": "S1"}}), json!({"tool": "track", "args": {"op": "set", "track": "S1", "values": {"muted": true}}})], true);
    assert!(said(&o).iter().any(|w| w.contains("which was S2 when this call began") && w.contains("what was S1 'zh' is gone")), "{o}");
    let o = ops(vec![json!({"tool": "track", "args": {"op": "add", "kind": "subtitle", "index": 0}}), json!({"tool": "track", "args": {"op": "set", "track": "S1", "values": {"muted": true}}})], true);
    assert!(said(&o).iter().any(|w| w.contains("which was made by this call") && w.contains("what was S1 'zh' is S2 now")), "{o}");
    // ids, labels that mean what they meant, and calls of their own
    for v in [
        vec![json!({"tool": "track", "args": {"op": "move", "track": "S2", "index": 0}}), json!({"tool": "track", "args": {"op": "remove", "track": format!("track:{en}")}})],
        vec![json!({"tool": "track", "args": {"op": "move", "track": "S2", "index": 0}}), json!({"tool": "track", "args": {"op": "set", "track": "V1", "values": {"muted": true}}})],
    ] {
        let o = ops(v, true);
        assert!(said(&o).iter().all(|w| !w.contains("when this call began")), "{o}");
    }
    ok(&app, "track", json!({"op": "move", "track": "S2", "index": 0}));
    let o = ok(&app, "track", json!({"op": "set", "track": "S2", "values": {"muted": true}}));
    assert!(said(&o).is_empty(), "the answer of the call before named it: {o}");
    let o = as_(&app, "person", "batch", json!({"ops": [{"tool": "track", "args": {"op": "move", "track": "S2", "index": 0}}, {"tool": "track", "args": {"op": "remove", "track": "S2"}}]})).unwrap();
    assert!(said(&o).is_empty(), "{o}");
}
