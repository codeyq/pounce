//! Gate V-6, run 10, U1 (target/scratch/review10-agent/agent-use-10.md): a job of the render queue has the range that it had when it was added, always.
//! Marks that are set or cleared later, edits of the timeline, other jobs, and reopening the project change nothing of it; the answers say what it is and
//! where it came from; a timeline that is shorter or longer now is said.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::{Engine, job as jobs};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

fn run_as(app: &App, actor: &'static str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    run_as(app, "agent:alice", tool, a)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// A timeline of 250 frames, 25 a second: ten solids of a second.
fn rig(n: &str) -> Rig {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-queue-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "queue", "rate": "25", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [64, 36]}));
    for i in 0..10 {
        solid(&app, i as f64, 1.0);
    }
    Rig { app, dir, _home }
}
fn solid(app: &App, at: f64, secs: f64) {
    ok(app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": secs}, "mode": "overwrite", "at": at, "track": "V1"}));
}
fn add(r: &Rig, n: &str, more: Value) -> (String, Value) {
    let mut a = json!({"op": "add", "path": r.dir.join(format!("{n}.mov")), "start": false});
    for (k, v) in more.as_object().unwrap() {
        a[k] = v.clone()
    }
    let o = ok(&r.app, "render", a);
    (o["job"].as_str().unwrap().to_string(), o)
}
/// The frames that a job renders, as its timeline is now.
fn frames(app: &App, job: &str) -> std::result::Result<(i64, i64), String> {
    let p = app.project();
    let j = p.queue.iter().find(|j| format!("job:{}", j.id) == job).unwrap_or_else(|| panic!("no {job}"));
    jobs::range(j, jobs::sequence(&p, j).unwrap()).map_err(|e| format!("{e:#}"))
}
fn marks(app: &App, i: f64, o: f64) {
    ok(app, "timeline", json!({"op": "set_range", "in": i.to_string(), "out": o.to_string()}));
}
#[test]
fn a_waiting_job_keeps_its_range() {
    let r = rig("keeps");
    let app = &r.app;
    let whole = add(&r, "whole", json!({})).0;
    marks(app, 1.0, 4.0);
    let marked = add(&r, "marked", json!({})).0;
    let all = add(&r, "all", json!({"values": {"range": "all"}})).0;
    let given = add(&r, "given", json!({"from": "2s", "to": "3s"})).0;
    let half = add(&r, "half", json!({"from": "2s"})).0;
    let preset = add(&r, "preset", json!({"preset": "master_prores"})).0;
    let want = [(&whole, (0, 250)), (&marked, (25, 100)), (&all, (0, 250)), (&given, (50, 75)), (&half, (50, 100)), (&preset, (25, 100))];
    let mut bad = vec![];
    let mut look = |what: &str, app: &App| {
        bad.extend(want.iter().filter_map(|(j, w)| {
            let f = frames(app, j);
            (f != Ok(*w)).then(|| format!("{what}: {j} renders {f:?}, not {w:?}"))
        }))
    };
    look("added", app);
    for (what, tool, a) in [
        ("other marks", "timeline", json!({"op": "set_range", "in": "5", "out": "9"})),
        ("only an in mark", "timeline", json!({"op": "set_range", "out": ""})),
        ("no marks", "timeline", json!({"op": "clear_range"})),
        ("marks of a person", "timeline", json!({"op": "set_range", "in": "7"})),
        ("another job", "render", json!({"op": "add", "path": r.dir.join("z.mov"), "start": false, "from": "8s"})),
        ("disabled", "render", json!({"op": "set", "job": marked, "enabled": false})),
        ("enabled", "render", json!({"op": "set", "job": marked, "enabled": true})),
        ("a name", "render", json!({"op": "set", "job": marked, "name": "n"})),
        ("other values", "render", json!({"op": "set", "job": marked, "values": {"audio": "none"}})),
        ("a preset", "render", json!({"op": "set", "job": marked, "preset": "master_prores"})),
        ("its place", "render", json!({"op": "move", "job": marked, "index": 0})),
        ("the draft", "render", json!({"op": "set", "job": "job:0", "from": "1s", "to": "2s"})),
        ("the draft's range", "param_set", json!({"target": "job:0", "values": {"range": "all"}})),
        ("a parameter", "param_set", json!({"target": marked, "values": {"file_name": "x"}})),
        ("another timeline", "timeline", json!({"op": "create", "name": "two", "rate": "25"})),
        ("more of the timeline", "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}, "mode": "overwrite", "at": 12, "track": "V1", "timeline": "one"})),
        ("another start", "param_set", json!({"target": "timeline", "values": {"start_timecode": "01:00:00:00"}, "timeline": "one"})),
        ("its name", "timeline", json!({"op": "rename", "name": "uno", "timeline": "one"})),
    ] {
        let mut a = a;
        if matches!(tool, "timeline" | "param_set") && what != "another timeline" && a["timeline"].is_null() {
            a["timeline"] = json!("one");
            if what == "the draft's range" || what == "a parameter" {
                a.as_object_mut().unwrap().remove("timeline");
            }
        }
        if a["target"] == "timeline" {
            a["target"] = json!(format!("timeline:{}", app.project().sequences.values().find(|s| s.name == "one").unwrap().id));
        }
        if let Err(e) = run_as(app, if what == "marks of a person" { "person" } else { "agent:alice" }, tool, a.clone()) {
            panic!("{what}: {tool} {a}: {e:#}")
        }
        look(what, app);
    }
    // a copy is a copy
    let d = ok(app, "render", json!({"op": "duplicate", "job": marked}))["job"].as_str().unwrap().to_string();
    look("duplicated", app);
    assert_eq!(frames(app, &d), Ok((25, 100)), "a copy has the range of what it is a copy of");
    // the steps of a batch see what the ones before them did
    let o = ok(app, "batch", json!({"ops": [
        {"tool": "timeline", "args": {"op": "set_range", "in": "1", "out": "2", "timeline": "uno"}},
        {"tool": "render", "args": {"op": "add", "path": r.dir.join("b1.mov"), "start": false, "timeline": "uno", "values": {"range": "in_out"}}},
        {"tool": "timeline", "args": {"op": "set_range", "in": "3", "out": "5", "timeline": "uno"}},
        {"tool": "render", "args": {"op": "add", "path": r.dir.join("b2.mov"), "start": false, "timeline": "uno", "values": {"range": "in_out"}}},
        {"tool": "render", "args": {"op": "duplicate", "job": "$1.job"}},
        {"tool": "timeline", "args": {"op": "clear_range", "timeline": "uno"}}]}));
    for (k, w) in [(1, (25, 50)), (3, (75, 125)), (4, (25, 50))] {
        let j = o["results"][k]["job"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
        assert_eq!(frames(app, &j), Ok(w), "{k} of the batch");
    }
    // saved, opened again, in another session
    let file = r.dir.join("q.pounce");
    ok(app, "project", json!({"op": "save_as", "path": file}));
    app.engine.doc.unlock();
    let again = App::new(Engine::new());
    ok(&again, "project", json!({"op": "open", "path": file, "discard": true}));
    let seq = again.project().sequences.values().find(|s| s.name == "uno").unwrap().id;
    marks(&again, 1.5, 2.5);
    look("opened again", &again);
    ok(&again, "timeline", json!({"op": "clear_range", "timeline": format!("timeline:{seq}")}));
    look("opened again, no marks", &again);
    // undone and done again
    while again.engine.doc.undo() {}
    look("undone", &again);
    while again.engine.doc.redo() {}
    look("done again", &again);
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
/// What it is and where it came from stands in the answer of whatever adds or changes a job, and of whatever shows one.
#[test]
fn a_range_is_said() {
    let r = rig("said");
    let app = &r.app;
    let mut bad = vec![];
    let mut says = |what: &str, o: &Value, from: &str, to: &str, n: i64, of: &str| {
        let x = &o["range"];
        let fits = x["from"]["tc"] == from && x["to"]["tc"] == to && x["frames"] == n && (x["seconds"].as_f64().unwrap_or(-1.0) - n as f64 / 25.0).abs() < 1e-6 && x["of"].as_str().is_some_and(|s| s.contains(of));
        bad.extend((!fits).then(|| format!("{what}: {x}, not {from} to {to}, {n} frames, {of}")));
    };
    let (w, o) = add(&r, "w", json!({}));
    says("the whole", &o, "00:00:00:00", "00:00:10:00", 250, "whole timeline");
    marks(app, 1.0, 4.0);
    let (m, o) = add(&r, "m", json!({}));
    says("the marks", &o, "00:00:01:00", "00:00:04:00", 75, "in and out marks");
    let (_, o) = add(&r, "g", json!({"from": "2s", "to": "3s"}));
    says("given", &o, "00:00:02:00", "00:00:03:00", 25, "from and to");
    let (_, o) = add(&r, "h", json!({"from": "2s"}));
    says("half given", &o, "00:00:02:00", "00:00:04:00", 50, "from");
    let (_, o) = add(&r, "a", json!({"values": {"range": "all"}}));
    says("all", &o, "00:00:00:00", "00:00:10:00", 250, "whole timeline");
    let o = ok(app, "render", json!({"op": "add", "path": r.dir.join("dry.mov"), "start": false, "dry_run": true}));
    says("rehearsed", &o, "00:00:01:00", "00:00:04:00", 75, "in and out marks");
    ok(app, "timeline", json!({"op": "set_range", "out": ""}));
    let (_, o) = add(&r, "i", json!({}));
    says("an in mark", &o, "00:00:01:00", "00:00:10:00", 225, "in mark");
    ok(app, "timeline", json!({"op": "clear_range"}));
    for (what, o) in [
        ("job get", ok(app, "job", json!({"op": "get", "job": m}))),
        ("check", ok(app, "render", json!({"op": "check", "job": m}))),
        ("duplicate", ok(app, "render", json!({"op": "duplicate", "job": m}))),
        ("set name", ok(app, "render", json!({"op": "set", "job": m, "name": "n"}))),
    ] {
        says(what, &o, "00:00:01:00", "00:00:04:00", 75, "");
    }
    let l = ok(app, "job", json!({"op": "list"}));
    says("job list", l["jobs"].as_array().unwrap().iter().find(|x| x["job"] == m.as_str()).unwrap(), "00:00:01:00", "00:00:04:00", 75, "");
    // changed by somebody who says so
    says("set from", &ok(app, "render", json!({"op": "set", "job": m, "from": "2s"})), "00:00:02:00", "00:00:04:00", 50, "from");
    let d = ok(app, "render", json!({"op": "set", "job": m, "to": "00:00:08:00"}))["diff"].to_string();
    assert!(d.contains("range 00:00:02:00 to 00:00:04:00→00:00:02:00 to 00:00:08:00"), "{d}");
    says("set to", &ok(app, "render", json!({"op": "set", "job": m, "to": "00:00:09:00"})), "00:00:02:00", "00:00:09:00", 175, "to");
    says("set all", &ok(app, "render", json!({"op": "set", "job": m, "values": {"range": "all"}})), "00:00:00:00", "00:00:10:00", 250, "whole timeline");
    marks(app, 3.0, 5.0);
    says("set to the marks", &ok(app, "render", json!({"op": "set", "job": m, "values": {"range": "in_out"}})), "00:00:03:00", "00:00:05:00", 50, "in and out marks");
    marks(app, 4.0, 5.0);
    // the same again: the marks as they are now; its end taken away: the mark
    says("set to the marks again", &ok(app, "render", json!({"op": "set", "job": m, "values": {"range": "in_out"}})), "00:00:04:00", "00:00:05:00", 25, "in and out marks");
    says("set from and to", &ok(app, "render", json!({"op": "set", "job": m, "from": "1s", "to": "2s"})), "00:00:01:00", "00:00:02:00", 25, "from and to");
    says("set without an end", &ok(app, "render", json!({"op": "set", "job": m, "to": ""})), "00:00:01:00", "00:00:05:00", 100, "out mark");
    assert_eq!(frames(app, &w), Ok((0, 250)));
    // of another timeline: that one's
    ok(app, "timeline", json!({"op": "create", "name": "two", "rate": "25"}));
    solid(app, 0.0, 3.0);
    says("another timeline", &ok(app, "render", json!({"op": "set", "job": m, "timeline": "two"})), "00:00:00:00", "00:00:03:00", 75, "whole timeline");
    ok(app, "timeline", json!({"op": "create", "name": "three", "rate": "25"}));
    solid(app, 0.0, 8.0);
    ok(app, "render", json!({"op": "set", "job": m, "from": "1s", "to": "2s"}));
    says("another timeline, the same ends", &ok(app, "render", json!({"op": "set", "job": m, "timeline": "three", "from": "1s", "to": "2s"})), "00:00:01:00", "00:00:02:00", 25, "from and to");
    says("the marks are those of its timeline", &ok(app, "render", json!({"op": "set", "job": m, "timeline": "two"})), "00:00:00:00", "00:00:03:00", 75, "whole timeline");
    ok(app, "timeline", json!({"op": "activate", "timeline": "two"}));
    // from the window, by the parameter
    for (v, f) in [("in_out", (0, 75)), ("all", (0, 75))] {
        run_as(app, "person", "param_set", json!({"target": m, "values": {"range": v}})).unwrap();
        bad.extend((frames(app, &m) != Ok(f)).then(|| format!("param_set range {v}: {:?}", frames(app, &m))));
    }
    marks(app, 1.0, 2.0);
    bad.extend((frames(app, &m) != Ok((0, 75))).then(|| format!("marks after it: {:?}", frames(app, &m))));
    run_as(app, "person", "param_set", json!({"target": m, "values": {"range": "in_out"}})).unwrap();
    bad.extend((frames(app, &m) != Ok((25, 50))).then(|| format!("param_set range in_out: {:?}", frames(app, &m))));
    marks(app, 0.0, 2.0);
    bad.extend((frames(app, &m) != Ok((25, 50))).then(|| format!("marks after param_set: {:?}", frames(app, &m))));
    let o = run_as(app, "person", "param_set", json!({"target": m, "values": {"range": "in_out"}, "dry_run": true})).unwrap();
    bad.extend((!o["diff"].to_string().contains("range 00:00:01:00 to 00:00:02:00→00:00:00:00 to 00:00:02:00")).then(|| format!("rehearsed: {o}")));
    run_as(app, "person", "param_set", json!({"target": m, "values": {"range": "in_out"}})).unwrap();
    bad.extend((frames(app, &m) != Ok((0, 50))).then(|| format!("param_set range in_out, the same again: {:?}", frames(app, &m))));
    // an empty one, and one of nothing
    ok(app, "timeline", json!({"op": "create", "name": "none", "rate": "25"}));
    for a in [json!({"op": "set", "job": m, "from": "2s"}), json!({"op": "set", "job": m, "timeline": "none"})] {
        let e = run(app, "render", a.clone()).map(|o| o.to_string()).unwrap_or_else(|e| format!("{e:#}"));
        bad.extend((!e.contains("is empty")).then(|| format!("{a}: {e}")));
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
/// The draft is what would be added now: its range follows the marks until it is, also where it was set.
#[test]
fn the_draft_follows_the_marks() {
    let r = rig("draft");
    let app = &r.app;
    let span = |app: &App| {
        let o = ok(app, "job", json!({"op": "get", "job": "job:0"}));
        (o["range"]["from"]["f"].as_i64().unwrap(), o["range"]["to"]["f"].as_i64().unwrap(), o["frames"].as_i64().unwrap())
    };
    for (what, a, want) in [
        ("as it is", json!({"op": "set", "job": "job:0", "name": ""}), [(25, 100), (50, 150), (0, 250)]),
        ("its beginning", json!({"op": "set", "job": "job:0", "from": "1.2s"}), [(30, 100), (30, 150), (30, 250)]),
        ("its range", json!({"op": "set", "job": "job:0", "values": {"range": "in_out"}}), [(25, 100), (50, 150), (0, 250)]),
        ("its end", json!({"op": "set", "job": "job:0", "to": "3.2s"}), [(25, 80), (50, 80), (0, 80)]),
        ("all", json!({"op": "set", "job": "job:0", "values": {"range": "all"}}), [(0, 250), (0, 250), (0, 250)]),
        ("another timeline", json!({"op": "set", "job": "job:0", "timeline": "one", "from": "1s"}), [(25, 250), (25, 250), (25, 250)]),
    ] {
        ok(app, "render", a);
        for (k, (x, y)) in want.into_iter().enumerate() {
            match k {
                0 => marks(app, 1.0, 4.0),
                1 => marks(app, 2.0, 6.0),
                _ => drop(ok(app, "timeline", json!({"op": "clear_range"}))),
            }
            assert_eq!(span(app), (x, y, y - x), "{what}, {k}");
            // what is added or copied from it has that, and keeps it
            let c = ok(app, "render", json!({"op": "duplicate", "job": "job:0"}));
            assert_eq!((c["range"]["from"]["f"].as_i64(), c["range"]["to"]["f"].as_i64()), (Some(x), Some(y)), "{what}, {k}: {c}");
            let j = c["job"].as_str().unwrap();
            let p = app.project();
            let j = p.queue.iter().find(|q| format!("job:{}", q.id) == j).unwrap();
            assert!(j.mark_in.is_some() && j.mark_out.is_some(), "{what}, {k}: {j:?}");
        }
    }
    // the same from the window
    run_as(app, "person", "param_set", json!({"target": "job:0", "values": {"range": "in_out"}})).unwrap();
    marks(app, 2.0, 4.0);
    assert_eq!(span(app), (50, 100, 50));
}
/// A timeline that ends before the job does, or goes on behind it, is said by the check and by the job.
#[test]
fn a_timeline_of_another_length_is_said() {
    let r = rig("length");
    let app = &r.app;
    let (w, _) = add(&r, "w", json!({}));
    let (g, _) = add(&r, "g", json!({"from": "8s", "to": "10s"}));
    let (h, _) = add(&r, "h", json!({"from": "2s", "to": "3s"}));
    let found = |j: &str| -> Vec<(String, String, String)> {
        let c = ok(app, "render", json!({"op": "check", "job": j}));
        c["findings"].as_array().unwrap().iter().filter(|f| matches!(f["kind"].as_str(), Some("cut" | "longer" | "behind" | "empty"))).map(|f| (f["level"].as_str().unwrap().to_string(), f["message"].as_str().unwrap().to_string(), f["kind"].as_str().unwrap().to_string())).collect()
    };
    for j in [&w, &g, &h] {
        assert!(found(j).is_empty(), "{j}: {:?}", found(j));
    }
    let last = app.project().active().unwrap().video[0].clips.last().unwrap().id;
    ok(app, "edit", json!({"op": "delete", "clips": [format!("clip:{last}")]}));
    for (j, f) in [(&w, (0, 225)), (&g, (200, 225))] {
        assert_eq!(frames(app, j), Ok(f));
        let x = found(j);
        assert!(x.len() == 1 && x[0].0 == "warning" && x[0].2 == "cut" && x[0].1.contains("25 frames") && x[0].1.contains("00:00:10:00") && x[0].1.contains("00:00:09:00"), "{j}: {x:?}");
        let o = ok(app, "job", json!({"op": "get", "job": j}));
        assert!(o["range"]["cut_frames"] == 25 && o["range"]["frames"] == f.1 - f.0, "{}", o["range"]);
    }
    assert!(found(&h).is_empty() && ok(app, "job", json!({"op": "get", "job": h}))["range"]["cut_frames"].is_null());
    // nothing of it is left
    let rest: Vec<String> = app.project().active().unwrap().video[0].clips[7..].iter().map(|c| format!("clip:{}", c.id)).collect();
    ok(app, "edit", json!({"op": "delete", "clips": rest}));
    let x = found(&g);
    assert!(x.len() == 1 && x[0].0 == "error" && x[0].2 == "behind" && x[0].1.contains("behind the end") && x[0].1.contains("00:00:08:00"), "{x:?}");
    assert!(frames(app, &g).unwrap_err().contains("behind the end"));
    let o = ok(app, "job", json!({"op": "get", "job": g}));
    assert!(o["range"]["note"].as_str().is_some_and(|n| n.contains("behind the end")), "{o}");
    match run(app, "render", json!({"op": "start", "job": g})) {
        Err(e) if format!("{e:#}").contains("behind the end") => {}
        x => panic!("{x:?}"),
    }
    // and back again as it was
    while frames(app, &g) != Ok((200, 250)) {
        assert!(app.engine.doc.undo());
    }
    // longer: what was the whole of it is said not to be any more
    solid(app, 10.0, 2.0);
    assert_eq!((frames(app, &w), frames(app, &g)), (Ok((0, 250)), Ok((200, 250))));
    let x = found(&w);
    assert!(x.len() == 1 && x[0].0 == "warning" && x[0].2 == "longer" && x[0].1.contains("50 frames") && x[0].1.contains("range"), "{x:?}");
    assert!(found(&h).is_empty() && found(&g).is_empty(), "a part was never the whole");
    ok(app, "render", json!({"op": "set", "job": w, "values": {"range": "all"}}));
    assert!(frames(app, &w) == Ok((0, 300)) && found(&w).is_empty());
}
/// Jobs of older projects have the range that they have when the file is opened; that is said once.
#[test]
fn jobs_of_older_files() {
    let r = rig("older");
    let app = &r.app;
    let (w, _) = add(&r, "w", json!({}));
    marks(app, 1.0, 4.0);
    let (m, _) = add(&r, "m", json!({}));
    let (g, _) = add(&r, "g", json!({"from": "2s", "to": "3s"}));
    let file = r.dir.join("old.pounce");
    ok(app, "project", json!({"op": "save_as", "path": file}));
    app.engine.doc.unlock();
    // as they were written: without a range of their own
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    v["minor"] = json!(3);
    for j in v["queue"].as_array_mut().unwrap().iter_mut().filter(|j| format!("job:{}", j["id"]) != g) {
        let j = j.as_object_mut().unwrap();
        j.remove("mark_in");
        j.remove("mark_out");
        if let Some(p) = j.get_mut("params").and_then(Value::as_object_mut) {
            p.remove("range");
        }
    }
    std::fs::write(&file, v.to_string()).unwrap();
    let again = App::new(Engine::new());
    let o = ok(&again, "project", json!({"op": "open", "path": file, "discard": true}));
    let said = o["notes"].to_string();
    assert!(said.contains("2 job(s)") && said.contains("range"), "{o}");
    let want = [(&w, (25, 100)), (&m, (25, 100)), (&g, (50, 75))];
    for _ in 0..2 {
        for (j, f) in &want {
            assert_eq!(frames(&again, j), Ok(*f), "{j}");
        }
        marks(&again, 6.0, 7.0);
    }
    ok(&again, "project", json!({"op": "save"}));
    again.engine.doc.unlock();
    let third = App::new(Engine::new());
    let o = ok(&third, "project", json!({"op": "open", "path": file, "discard": true}));
    assert!(!o["notes"].to_string().contains("range"), "said once: {o}");
    for (j, f) in &want {
        assert_eq!(frames(&third, j), Ok(*f), "{j}");
    }
}
/// What the window does is the same: its add, its copy, what it starts.
#[test]
fn the_window_acts_on_the_same_rule() {
    let r = rig("window");
    let app = &r.app;
    let person = |tool: &str, a: Value| run_as(app, "person", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
    marks(app, 1.0, 4.0);
    ok(app, "render", json!({"op": "set", "job": "job:0", "values": {"location": r.dir}}));
    let a = person("render", json!({"op": "add", "start": false, "label": "Add"}))["job"].as_str().unwrap().to_string();
    person("timeline", json!({"op": "set_range", "in": "5", "out": "6"}));
    let b = person("render", json!({"op": "add", "start": false, "label": "Add"}))["job"].as_str().unwrap().to_string();
    // the draft is what would be added now
    let d = ok(app, "job", json!({"op": "get", "job": "job:0"}));
    assert_eq!(d["frames"], 25, "{d}");
    person("timeline", json!({"op": "clear_range"}));
    assert_eq!(ok(app, "job", json!({"op": "get", "job": "job:0"}))["frames"], 250);
    let c = person("render", json!({"op": "duplicate", "job": a}))["job"].as_str().unwrap().to_string();
    for (j, f) in [(&a, (25, 100)), (&b, (125, 150)), (&c, (25, 100))] {
        assert_eq!(frames(app, j), Ok(f), "{j}");
    }
}
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}
/// Random edits of marks, jobs and the timeline: every job renders what it was told when it was added or last changed, cut by the end of the timeline.
#[test]
fn the_queue_against_an_oracle() {
    let r = rig("oracle");
    let app = &r.app;
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    // what each job was told, in frames
    let mut told: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    let mut mark: (Option<i64>, Option<i64>) = (None, None);
    let (mut n, mut cut, mut gone) = (0, 0, 0);
    let end = |app: &App| app.project().active().unwrap().frame_count();
    let now = |app: &App, mark: (Option<i64>, Option<i64>), all: bool| if all { (0, end(app)) } else { (mark.0.unwrap_or(0), mark.1.unwrap_or(end(app))) };
    for step in 0..700 {
        let any = |rng: &mut Rng, told: &BTreeMap<String, (i64, i64)>| told.keys().nth(rng.below(told.len().max(1) as u64) as usize).cloned();
        let what = rng.below(13);
        match what {
            0 | 1 => {
                let len = end(app);
                let (a, b) = (rng.below(len as u64 - 1) as i64, 0);
                let b = b + a + 1 + rng.below((len - a - 1).max(1) as u64) as i64;
                let (a, b) = match rng.below(3) {
                    0 => (Some(a), Some(b)),
                    1 => (Some(a), None),
                    _ => (None, Some(b)),
                };
                let t = |x: Option<i64>| json!(x.map_or(String::new(), |x| format!("{x}f")));
                ok(app, "timeline", json!({"op": "set_range", "in": t(a), "out": t(b)}));
                mark = (a, b);
            }
            2 => {
                ok(app, "timeline", json!({"op": "clear_range"}));
                mark = (None, None);
            }
            3..=5 => {
                let mut a = json!({"op": "add", "path": r.dir.join(format!("{step}.mov")), "start": false});
                let all = rng.below(4) == 0;
                if all {
                    a["values"] = json!({"range": "all"});
                }
                let mut w = now(app, mark, all);
                // a mark may lie behind the end by now
                if rng.below(3) == 0 {
                    let f = rng.below(end(app) as u64 - 1) as i64;
                    a["from"] = json!(format!("{f}f"));
                    w.0 = f;
                    let t = f + 1 + rng.below((end(app) - f).max(1) as u64) as i64;
                    let t = t.min(end(app));
                    a["to"] = json!(format!("{t}f"));
                    w.1 = t;
                }
                match run(app, "render", a.clone()) {
                    Ok(o) => {
                        assert!(w.0 < w.1.min(end(app)), "{a} was taken: {w:?} of {}", end(app));
                        told.insert(o["job"].as_str().unwrap().into(), w);
                    }
                    Err(e) => assert!(w.0 >= w.1.min(end(app)), "{a}: {e:#}; {w:?} of {}", end(app)),
                }
            }
            6 => {
                if let Some(j) = any(&mut rng, &told) {
                    let d = ok(app, "render", json!({"op": "duplicate", "job": j}))["job"].as_str().unwrap().to_string();
                    told.insert(d, told[&j]);
                }
            }
            7 => {
                if let Some(j) = any(&mut rng, &told) {
                    let all = rng.below(2) == 0;
                    let w = now(app, mark, all);
                    let a = json!({"op": "set", "job": j, "values": {"range": if all { "all" } else { "in_out" }}});
                    match run(app, "render", a.clone()) {
                        Ok(_) => drop(told.insert(j, w)),
                        Err(e) => assert!(w.0 >= w.1.min(end(app)), "{a}: {e:#}"),
                    }
                }
            }
            8 => {
                if let Some(j) = any(&mut rng, &told) {
                    let f = rng.below(end(app) as u64 - 1) as i64;
                    let a = json!({"op": "set", "job": j, "from": format!("{f}f")});
                    let w = (f, told[&j].1);
                    match run(app, "render", a.clone()) {
                        Ok(_) => drop(told.insert(j, w)),
                        Err(e) => assert!(w.0 >= w.1.min(end(app)), "{a}: {e:#}; {w:?}"),
                    }
                }
            }
            9 => {
                if let Some(j) = any(&mut rng, &told) {
                    let more = [json!({"name": "x"}), json!({"enabled": false}), json!({"preset": "master_prores"}), json!({"values": {"audio": "none"}})][rng.below(4) as usize].clone();
                    let mut a = json!({"op": "set", "job": j});
                    more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
                    ok(app, "render", a);
                }
            }
            10 => {
                if let Some(j) = any(&mut rng, &told).filter(|_| told.len() > 12) {
                    ok(app, "render", json!({"op": "remove", "jobs": [j]}));
                    told.remove(&j);
                }
            }
            11 => {
                // longer, up to 600 frames
                let e = end(app);
                if e < 600 {
                    solid(app, e as f64 / 25.0 + rng.below(3) as f64 * 0.2, 0.2 + rng.below(40) as f64 / 25.0);
                }
            }
            _ => {
                // shorter, never less than 40
                let p = app.project();
                let c = p.active().unwrap().video[0].clips.last().unwrap().clone();
                if p.active().unwrap().rate.to_frame(c.start) > 40 {
                    ok(app, "edit", json!({"op": "delete", "clips": [format!("clip:{}", c.id)]}));
                }
            }
        }
        let e = end(app);
        for (j, w) in &told {
            n += 1;
            let f = frames(app, j);
            let want = (w.0, w.1.min(e));
            if want.0 < want.1 {
                assert_eq!(f, Ok(want), "step {step} ({what}): {j} was told {w:?}, the timeline has {e}");
                let o = ok(app, "job", json!({"op": "get", "job": j}));
                assert_eq!(o["range"]["cut_frames"].as_i64().unwrap_or(0), (w.1 - e).max(0), "step {step}: {o}");
                cut += (w.1 > e) as usize;
            } else {
                assert!(f.clone().is_err_and(|e| e.contains("behind the end")), "step {step} ({what}): {j} was told {w:?}, the timeline has {e}: {f:?}");
                gone += 1;
            }
        }
        // now and then it is closed and opened again
        if step % 97 == 96 {
            let file = r.dir.join("oracle.pounce");
            ok(app, "project", json!({"op": "save_as", "path": file, "overwrite": true}));
            let o = ok(app, "project", json!({"op": "open", "path": file, "discard": true}));
            assert!(!o["notes"].to_string().contains("range"), "{o}");
        }
    }
    assert!(n > 2000 && cut > 20 && gone > 0, "{n} looked at, {cut} cut, {gone} behind the end");
}
