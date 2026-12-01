//! A rehearsal (dry_run) is one to its end, whatever the calls inside of it say: nothing changes and nothing is written. And its parts see each other.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A film with two titles.
fn film() -> (Arc<App>, Vec<Value>) {
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "film", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    let c = (0..2).map(|i| ok(&app, "title", json!({"op": "add", "text": "t", "at": i * 2, "dur": 2}))["clip"].clone()).collect();
    (app, c)
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-rehearsal-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn files(d: &std::path::Path) -> usize {
    std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { files(&e.path()) } else { 1 }).sum()
}
/// Nothing but looking: the project, its revision and its history are the ones from before.
fn same(app: &App, what: &str, f: impl FnOnce()) {
    let (p, rev, n) = (app.project(), app.engine.doc.revision(), app.engine.doc.history().len());
    f();
    assert!(app.project() == p && app.engine.doc.revision() == rev && app.engine.doc.history().len() == n, "{what}: something changed");
}
#[test]
fn a_wrapper_that_rehearses_is_stronger_than_what_it_wraps() {
    let (app, c) = film();
    let del = |dry: Value| json!({"op": "delete", "clips": [c[0]], "dry_run": dry});
    for (what, tool, a) in [
        ("command_run", "command_run", json!({"id": "edit", "dry_run": true, "args": del(json!(false))})),
        ("command_run, in words", "command_run", json!({"id": "edit", "dry_run": "true", "args": del(json!("false"))})),
        ("batch", "batch", json!({"dry_run": true, "ops": [{"tool": "edit", "args": del(json!(false))}]})),
        ("command_run in a batch", "batch", json!({"dry_run": true, "ops": [{"tool": "command_run", "args": {"id": "edit", "dry_run": false, "args": del(json!(false))}}]})),
    ] {
        same(&app, what, || {
            let o = run(&app, tool, a.clone()).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            assert!(o.to_string().contains("\"dry_run\":true"), "{what}: {o}");
            assert!(o["diff"].is_object() || o["diff"].is_array() || o.to_string().contains("diff"), "{what}: {o}");
        });
    }
    // and without a rehearsal it is done
    ok(&app, "command_run", json!({"id": "edit", "args": del(json!(false))}));
    assert_eq!(app.project().sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum::<usize>(), 1);
}
#[test]
fn a_rehearsal_writes_nothing() {
    let _home = Home::new();
    let (app, c) = film();
    app.allow("all").unwrap();
    let d = dir("files");
    let stills = support_dir().join("Stills");
    for (tool, a) in [
        ("interchange", json!({"op": "export", "format": "fcpxml", "path": d.join("a.fcpxml"), "dry_run": false})),
        ("subtitle", json!({"op": "export_srt", "path": d.join("a.srt"), "dry_run": false})),
        ("still", json!({"op": "grab", "clip": c[0], "dry_run": false})),
        ("frame_save", json!({"op": "frame", "at": 1, "path": d.join("a.png"), "dry_run": false})),
        ("render", json!({"op": "add", "start": true, "path": d.join("a.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}, "dry_run": false})),
    ] {
        for (how, t, a) in [("command_run", "command_run", json!({"id": tool, "dry_run": true, "args": a})), ("batch", "batch", json!({"dry_run": true, "ops": [{"tool": tool, "args": a}]}))] {
            same(&app, tool, || drop(run(&app, t, a)));
            assert_eq!((files(&d), files(&stills)), (0, 0), "{tool} in {how} wrote");
            assert!(app.engine.exporter.list().is_empty(), "{tool} in {how} began a job");
        }
    }
    std::fs::remove_dir_all(d).unwrap();
}
#[test]
fn the_parts_of_a_rehearsal_see_each_other() {
    let (app, _) = film();
    same(&app, "a batch", || {
        for dry in [Value::Null, json!(false)] {
            let mut step = json!({"target": "$0.clip", "values": {"opacity": 50}});
            if !dry.is_null() {
                step["dry_run"] = dry
            }
            let ops = json!([{"tool": "title", "args": {"op": "add", "text": "new", "at": 10, "dur": 1}}, {"tool": "param_set", "args": step}, {"tool": "param_get", "args": {"target": "$0.clip", "params": ["opacity"]}}]);
            let o = ok(&app, "batch", json!({"dry_run": true, "ops": ops}));
            // the second step found what the first one made, the third one sees what the second one did
            assert_eq!(o["results"][2].pointer("/params/0/value"), Some(&json!(50)), "{o}");
        }
    });
}
/// A step that rehearses inside of a batch that is meant leaves nothing in it, whatever it wraps.
#[test]
fn a_rehearsed_step_of_a_real_batch_leaves_nothing() {
    let (app, c) = film();
    let clips = |app: &App| app.project().sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum::<usize>();
    for step in [
        json!({"tool": "edit", "args": {"op": "delete", "clips": [c[0]], "dry_run": true}}),
        json!({"tool": "command_run", "args": {"id": "edit", "dry_run": true, "args": {"op": "delete", "clips": [c[0]], "dry_run": false}}}),
        json!({"tool": "command_run", "args": {"id": "edit", "dry_run": true, "args": {"op": "delete", "clips": [c[0]]}}}),
    ] {
        let before = app.engine.doc.revision();
        let _ = run(&app, "batch", json!({"ops": [step, {"tool": "edit", "args": {"op": "rename", "clips": [c[1]], "name": format!("n{before}")}}]}));
        assert_eq!(clips(&app), 2, "{step}");
    }
}
