//! Gate V-6, run 4 (target/scratch/review4-agent/agent-use-4.md): what was done silently wrong. Z2, Z3, Z4, Z5, Z9 and the small ones.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ALICE: &str = "agent:alice";
fn run_as(app: &App, actor: &'static str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    run_as(app, ALICE, tool, a)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Refused with these words, and nothing changed.
fn no(app: &App, tool: &str, a: Value, words: &[&str]) {
    let (p, rev) = (app.project(), app.engine.doc.revision());
    match run(app, tool, a.clone()) {
        Ok(o) => panic!("{tool} {a} was done: {o}"),
        Err(e) => {
            let e = format!("{e:#}");
            for w in words {
                assert!(e.contains(w), "{tool} {a}: no '{w}' in: {e}");
            }
        }
    }
    assert!(app.project() == p && app.engine.doc.revision() == rev, "{tool} {a}: refused, and something changed");
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-use4-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
/// Two recordings that are not there, with picture and sound.
fn stock() -> Project {
    let r = FrameRate::new(25, 1);
    let dur = Time::SECOND * 60;
    let mut p = Project { name: "film".into(), uuid: "0123456789abcdef0123456789abcdef".into(), ..Default::default() };
    for n in ["a", "b"] {
        let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
        let audio = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
        let info = MediaInfo { duration: dur, video: vec![video], audio: vec![audio], ..Default::default() };
        p.add_media(MediaItem { name: n.into(), path: format!("/nowhere/{n}.mov"), offline: true, info, color_space_override: "nlog".into(), ..Default::default() });
    }
    p
}
fn open(p: Project) -> Arc<App> {
    App::new(Engine::with(Document::new(p)))
}
/// V1: four shots of 4 s at 0, 4, 8 and 14 s with their sound on A1; a title on V2, music on A2, a marker, a subtitle. Ids are the same every time.
struct Film {
    app: Arc<App>,
    /// Picture and sound of the shots.
    v: Vec<String>,
    s: Vec<String>,
    title: String,
    music: String,
    media: [String; 2],
    tl: String,
}
fn film() -> Film {
    let app = open(stock());
    let media: Vec<String> = app.project().media.keys().map(|m| format!("media:{m}")).collect();
    let tl = ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [64, 64], "video_tracks": 3, "audio_tracks": 3}))["timeline"].as_str().unwrap().to_string();
    let (mut v, mut s) = (vec![], vec![]);
    for (i, at) in [0, 4, 8, 14].iter().enumerate() {
        let o = ok(&app, "place", json!({"source": {"media": media[i % 2], "in": 10 + i, "out": 14 + i}, "mode": "overwrite", "at": at}));
        v.push(o["video"][0].as_str().unwrap().to_string());
        s.push(o["audio"][0].as_str().unwrap().to_string());
    }
    let title = ok(&app, "title", json!({"op": "add", "text": "t", "at": 1, "dur": 2, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    let music = ok(&app, "place", json!({"source": {"media": media[1], "in": 0, "out": 20, "video": false}, "mode": "overwrite", "at": 0, "audio_track": "A2"}))["audio"][0].as_str().unwrap().to_string();
    ok(&app, "marker", json!({"op": "add", "at": 2, "name": "m"}));
    ok(&app, "subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 2}));
    Film { app, v, s, title, music, media: [media[0].clone(), media[1].clone()], tl }
}
fn clips(app: &App) -> usize {
    app.project().sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum()
}
// ------------------------------------------------------------------ Z2
/// Beside `tool` and `args` an operation of a batch has nothing: what stands there would be ignored.
#[test]
fn z2_nothing_stands_beside_the_arguments_of_an_operation() {
    let f = film();
    let del = json!({"op": "delete", "clips": [f.v[0]]});
    for (key, v) in [("dry_run", json!(true)), ("expect_rev", json!(1)), ("foo", json!(1)), ("label", json!("x")), ("op", json!("delete")), ("clips", json!([f.v[0]])), ("timeline", json!(f.tl))] {
        let mut o = json!({"tool": "edit", "args": del});
        o[key] = v.clone();
        for ops in [json!([o]), json!([{"tool": "marker", "args": {"op": "add", "at": 3}}, o])] {
            let n = ops.as_array().unwrap().len() - 1;
            for dry in [false, true] {
                no(&f.app, "batch", json!({"ops": ops, "dry_run": dry}), &[&format!("ops[{n}]"), &format!("'{key}'"), "args"]);
            }
        }
        // where it stands instead of the arguments
        let mut o = json!({"tool": "edit"});
        o[key] = v;
        no(&f.app, "batch", json!({"ops": [o]}), &["ops[0]", &format!("'{key}'")]);
    }
    for ops in [json!(["edit"]), json!([{"args": {}}]), json!([{"tool": 5}]), json!([{"tool": "edit", "args": []}]), json!([{"tool": "edit", "args": "x"}])] {
        no(&f.app, "batch", json!({"ops": ops}), &["ops[0]"]);
    }
    // in a wrapper in a batch as well
    no(&f.app, "batch", json!({"ops": [{"tool": "command_run", "args": {"id": "edit", "args": del, "foo": 1}}]}), &["foo"]);
    no(&f.app, "command_run", json!({"id": "edit", "args": del, "op": "delete"}), &["op"]);
    no(&f.app, "command_run", json!({"id": "edit", "args": {"op": "delete", "clips": [f.v[0]], "foo": 1}}), &["foo"]);
    // in its place it means what it says
    let rev = f.app.engine.doc.revision();
    let mut dry = del.clone();
    dry["dry_run"] = json!(true);
    ok(&f.app, "batch", json!({"ops": [{"tool": "edit", "args": dry}]}));
    assert_eq!((clips(&f.app), f.app.engine.doc.revision() >= rev), (11, true));
    let mut old = del;
    old["expect_rev"] = json!(1);
    no(&f.app, "batch", json!({"ops": [{"tool": "edit", "args": old}]}), &["revision"]);
}
// ------------------------------------------------------------------ Z3
/// Every operation that changes the project, with arguments that it takes on `film`.
fn calls(f: &Film) -> Vec<(&'static str, Value)> {
    let (v, s, m, title) = (&f.v, &f.s, &f.media, &f.title);
    let node = |k: usize| format!("node:{}/1", &v[k][5..]);
    let mk = f.app.project().sequences.values().next().unwrap().markers[0].id;
    vec![
        ("project_settings", json!({"op": "set", "values": {"notes": "n"}})),
        ("media_set", json!({"op": "set", "ids": [m[0]], "values": {"rating": 3}})),
        ("media_set", json!({"op": "mark", "ids": [m[0]], "in": 1, "out": 2})),
        ("media_set", json!({"op": "transform", "ids": [m[0]], "mode": "bypass"})),
        ("media_set", json!({"op": "trash", "ids": [m[0]]})),
        ("media_set", json!({"op": "duplicate", "ids": [m[0]]})),
        ("media_set", json!({"op": "remove", "ids": [m[0]], "force": true})),
        ("media_set", json!({"op": "bin_create", "name": "b"})),
        ("timeline", json!({"op": "create", "name": "two"})),
        ("timeline", json!({"op": "from_media", "name": "three", "media": [m[0]]})),
        ("timeline", json!({"op": "rename", "timeline": f.tl, "name": "x"})),
        ("timeline", json!({"op": "duplicate", "timeline": f.tl})),
        ("timeline", json!({"op": "set_range", "in": 1, "out": 2})),
        ("timeline", json!({"op": "clear_range"})),
        ("place", json!({"source": {"media": m[0], "in": 1, "out": 2}})),
        ("place", json!({"source": {"media": m[0], "in": 1, "out": 2}, "mode": "insert", "at": 4})),
        ("edit", json!({"op": "split", "at": 2})),
        ("edit", json!({"op": "delete", "clips": [v[1]]})),
        ("edit", json!({"op": "ripple_delete", "clips": [v[1]]})),
        ("edit", json!({"op": "lift", "from": 1, "to": 2})),
        ("edit", json!({"op": "extract", "from": 1, "to": 2})),
        ("edit", json!({"op": "move", "clips": [v[3]], "dt": 1})),
        ("edit", json!({"op": "duplicate", "clips": [v[3]], "dt": 5})),
        ("edit", json!({"op": "enable", "clips": [v[1]]})),
        ("edit", json!({"op": "disable", "clips": [v[1]]})),
        ("edit", json!({"op": "unlink", "clips": [v[1]]})),
        ("edit", json!({"op": "rename", "clips": [v[1]], "name": "n"})),
        ("edit", json!({"op": "label", "clips": [v[1]], "value": "blue"})),
        ("edit", json!({"op": "close_gap", "track": "V1", "at": 13})),
        ("edit", json!({"op": "close_all_gaps"})),
        ("edit", json!({"op": "insert_gap", "at": 4, "dur": 1})),
        ("edit", json!({"op": "swap", "clips": [v[0], v[1]]})),
        ("edit", json!({"op": "freeze", "clips": [v[0]], "at": 1, "dur": 1})),
        ("edit", json!({"op": "nudge", "clips": [v[3]], "dt": "1f"})),
        ("trim", json!({"op": "resize", "clip": v[3], "edge": "tail", "delta": "-10f"})),
        ("trim", json!({"op": "ripple", "clip": v[0], "edge": "tail", "delta": "-10f"})),
        ("trim", json!({"op": "roll", "clip": v[1], "delta": "5f"})),
        ("trim", json!({"op": "slip", "clip": v[1], "delta": "5f"})),
        ("trim", json!({"op": "slide", "clip": v[1], "delta": "5f"})),
        ("trim", json!({"op": "to_playhead", "clips": [v[0]], "edge": "tail", "at": 2})),
        ("trim", json!({"op": "set_source", "clip": v[0], "in": 11})),
        ("track", json!({"op": "add", "kind": "video"})),
        ("track", json!({"op": "remove", "track": "V3"})),
        ("track", json!({"op": "move", "track": "V3", "index": 0})),
        ("track", json!({"op": "set", "track": "V1", "values": {"name": "n"}})),
        ("track", json!({"op": "duplicate", "track": "V1"})),
        ("marker", json!({"op": "add", "at": 3})),
        ("marker", json!({"op": "set", "id": format!("marker:{mk}"), "name": "x"})),
        ("marker", json!({"op": "remove", "id": format!("marker:{mk}")})),
        ("speed", json!({"op": "set", "clips": [v[3]], "speed": 2})),
        ("speed", json!({"op": "points", "clip": v[3], "points": [{"t": 0, "src": 13}, {"t": 2, "src": 15}]})),
        ("speed", json!({"op": "freeze", "clip": v[3], "at": 15})),
        ("speed", json!({"op": "quality", "clips": [v[3]], "mode": "blend"})),
        ("compound", json!({"op": "create", "clips": [v[0], s[0]], "name": "c"})),
        ("compound", json!({"op": "multicam", "media": m.to_vec(), "offsets": [0, 0], "name": "cam"})),
        ("param_set", json!({"target": v[0], "values": {"opacity": 50}})),
        ("param_set", json!({"target": node(1), "values": {"exposure": 0.5}})),
        ("keyframe", json!({"op": "add", "target": v[0], "param": "opacity", "at": 1, "value": 20})),
        ("fx", json!({"op": "add", "target": v[0], "type": "gaussian_blur"})),
        ("fx", json!({"op": "clear", "target": v[0]})),
        ("transition", json!({"op": "set", "clips": [v[1]], "type": "cross_dissolve", "dur": "10f"})),
        ("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "10f"})),
        ("title", json!({"op": "add", "text": "x", "at": 10, "dur": 1})),
        ("title", json!({"op": "set", "clips": [title], "text": "y"})),
        ("subtitle", json!({"op": "add", "text": "two", "at": 5, "dur": 1})),
        ("subtitle", json!({"op": "add_many", "items": [{"text": "x", "start": 8, "end": 9}]})),
        ("subtitle", json!({"op": "style", "values": {"size": 0.1}})),
        ("subtitle", json!({"op": "clear"})),
        ("color_manage", json!({"op": "set", "values": {"drt": "filmic"}})),
        ("color_manage", json!({"op": "input", "ids": [m[0]], "space": "slog3"})),
        ("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "bypass"})),
        ("lut", json!({"op": "look", "clips": [v[0]], "lut": "builtin:teal_orange"})),
        ("lut", json!({"op": "apply", "clips": [v[0]], "lut": "builtin:teal_orange"})),
        ("grade", json!({"op": "set_curve", "clip": v[0], "curve": "y", "points": [[0, 0], [1, 0.9]]})),
        ("grade", json!({"op": "pipeline", "clips": [v[0]], "mode": "bypass"})),
        ("grade", json!({"op": "cdl_set", "clip": v[0], "slope": [1.1, 1, 1]})),
        ("grade_node", json!({"op": "add", "clip": v[0], "kind": "corrector"})),
        ("grade_node", json!({"op": "window_add", "clip": v[0], "shape": "circle"})),
        ("grade_version", json!({"op": "add", "clips": [v[0]], "name": "two"})),
        ("grade_group", json!({"op": "add", "clips": [v[0], v[1]], "name": "g"})),
        ("render", json!({"op": "add", "start": false, "path": std::env::temp_dir().join("pn-use4-never-rendered.wav"), "settings": {"kind": "audio_only", "audio": "pcm24"}})),
    ]
}
/// What a batch answers, without what must differ: the revision, and that it was one.
fn answer(mut o: Value) -> Value {
    fn clean(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.retain(|k, _| !["rev", "dry_run"].contains(&k.as_str()));
                m.values_mut().for_each(clean)
            }
            Value::Array(l) => l.iter_mut().for_each(clean),
            _ => {}
        }
    }
    // a rehearsal says in advance what it touches and costs (sa_core.rs)
    if let Some(m) = o.as_object_mut().filter(|m| m.get("dry_run") == Some(&json!(true))) {
        m.remove("affected");
        m.remove("cost");
    }
    clean(&mut o);
    o
}
/// A rehearsal answers what the call itself answers, whatever it is wrapped in, and leaves nothing: revision, project and history are what they were.
/// What comes after an operation sees what it did, in both.
#[test]
fn z3_a_rehearsal_answers_what_the_batch_does() {
    let first = film();
    let n = calls(&first).len();
    assert!(n > 80);
    let mut bad = vec![];
    for i in 0..n {
        let (tool, args) = calls(&first)[i].clone();
        let direct = json!([{"tool": tool, "args": args}, {"tool": "project_get", "args": {"fields": ["timelines"]}}, {"tool": "timeline_get", "args": {}}]);
        let wrapped = json!([{"tool": "command_run", "args": {"id": tool, "args": args}}, {"tool": "command_run", "args": {"id": "project_get", "args": {"fields": ["timelines"]}}}, {"tool": "timeline_get", "args": {}}]);
        let mut real: Vec<Value> = vec![];
        for ops in [&direct, &wrapped] {
            // ids are given in the same order in every one of them
            let f = film();
            let (p, rev, steps) = (f.app.project(), f.app.engine.doc.revision(), f.app.engine.doc.history().len());
            let mut dry = vec![];
            for inner in [Value::Null, json!(false)] {
                let mut ops = ops.clone();
                if !inner.is_null() {
                    for k in ["/0/args/dry_run", "/0/args/args/dry_run"] {
                        if let Some(m) = ops.pointer_mut(k.rsplit_once('/').unwrap().0).and_then(Value::as_object_mut) {
                            m.insert("dry_run".into(), inner.clone());
                        }
                    }
                }
                match run(&f.app, "batch", json!({"ops": ops, "dry_run": true})) {
                    Ok(o) => dry.push(answer(o)),
                    Err(e) => bad.push(format!("{tool} {args}: the rehearsal fails: {e:#}")),
                }
                if f.app.project() != p || f.app.engine.doc.revision() != rev || f.app.engine.doc.history().len() != steps {
                    bad.push(format!("{tool} {args}: the rehearsal changed something"))
                }
            }
            match run(&f.app, "batch", json!({"ops": ops})) {
                Ok(o) => {
                    let o = answer(o);
                    for d in &dry {
                        if *d != o {
                            bad.push(format!("{tool} {args}\n   rehearsed {}\n   done      {}", &d.to_string()[..d.to_string().len().min(700)], &o.to_string()[..o.to_string().len().min(700)]))
                        }
                    }
                    real.push(o)
                }
                Err(e) => bad.push(format!("{tool} {args}: {e:#}")),
            }
        }
        // wrapped or not is the same thing
        if real.len() == 2 && real[0]["diff"] != real[1]["diff"] {
            bad.push(format!("{tool} {args}: wrapped it is another edit"))
        }
    }
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}
#[test]
fn z3_later_operations_see_the_draft() {
    let f = film();
    let ops = json!([
        {"tool": "command_run", "args": {"id": "place", "args": {"source": {"media": f.media[0], "in": 1, "out": 2}}}},
        {"tool": "param_set", "args": {"target": "$0.video.0", "values": {"opacity": 33}}},
        {"tool": "command_run", "args": {"id": "param_get", "args": {"target": "$0.video.0", "params": ["opacity"]}}},
    ]);
    let rev = f.app.engine.doc.revision();
    let dry = ok(&f.app, "batch", json!({"ops": ops, "dry_run": true}));
    assert_eq!((dry["results"][2].pointer("/params/0/value"), f.app.engine.doc.revision()), (Some(&json!(33)), rev), "{dry}");
    assert_eq!(answer(dry), answer(ok(&f.app, "batch", json!({"ops": ops}))));
    // one operation that rehearses in a batch that is meant: alone, and nothing of it stays
    let n = clips(&f.app);
    let del = json!({"op": "delete", "clips": [f.v[1]]});
    let mut inner = del.clone();
    inner["dry_run"] = json!(true);
    for op in [json!({"tool": "edit", "args": inner}), json!({"tool": "command_run", "args": {"id": "edit", "dry_run": true, "args": del}}), json!({"tool": "command_run", "args": {"id": "edit", "args": inner}})] {
        let o = ok(&f.app, "batch", json!({"ops": [op, {"tool": "edit", "args": {"op": "rename", "clips": [f.v[0]], "name": "r"}}]}));
        assert!(o["results"][0].to_string().contains("dry_run"), "{op}: {o}");
        assert_eq!(clips(&f.app), n, "{op}");
    }
}
// ------------------------------------------------------------------ Z4
fn put(d: &Path, n: &str, text: &str) -> PathBuf {
    let f = d.join(n);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, text).unwrap();
    f
}
/// A folder is not the project's because an agent saved a project into it.
#[test]
fn z4_a_folder_is_not_won_by_saving_into_it() {
    let _home = Home::new();
    let d = dir("won");
    for how in ["save_as", "new"] {
        let f = film();
        let cam = d.join(how).join("cam");
        let side = put(&cam, "C0014M01.XML", "somebody's");
        let deep = put(&cam, "sub/list.edl", "somebody's");
        let other = put(&cam, "other.pounce", &std::fs::read_to_string({
            let x = d.join(format!("{how}-x.pounce"));
            ok(&f.app, "project", json!({"op": "save_copy", "path": x}));
            x
        }).unwrap());
        let was = std::fs::read(&other).unwrap();
        ok(&f.app, "project", if how == "new" { json!({"op": "new", "name": "n", "path": cam.join("agent.pounce"), "discard": true}) } else { json!({"op": "save_as", "path": cam.join("agent.pounce")}) });
        if how == "new" {
            ok(&f.app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
            ok(&f.app, "title", json!({"op": "add", "text": "t", "at": 0, "dur": 1}));
        }
        let export = |p: &Path| json!({"op": "export", "path": p, "overwrite": true});
        let tries: Vec<(&str, Value)> = vec![
            ("interchange", json!({"op": "export", "format": "fcpxml", "path": cam.join("sub/list.fcpxml"), "overwrite": true})),
            ("project", json!({"op": "save_copy", "path": other, "overwrite": true})),
            ("project", json!({"op": "save_as", "path": other, "overwrite": true})),
            ("render", json!({"op": "add", "start": false, "path": put(&cam, "mix.wav", "somebody's"), "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}})),
        ];
        put(&cam, "sub/list.fcpxml", "somebody's");
        for (tool, a) in tries {
            no(&f.app, tool, a, &[if tool == "project" { "another project" } else { "--allow replace" }]);
        }
        // the folder again after it was opened from there by the same session
        ok(&f.app, "project", json!({"op": "open", "path": cam.join("agent.pounce"), "discard": true}));
        no(&f.app, "project", json!({"op": "save_copy", "path": other, "overwrite": true}), &["another project"]);
        assert!(std::fs::read(&side).unwrap() == b"somebody's" && std::fs::read(&deep).unwrap() == b"somebody's" && std::fs::read(&other).unwrap() == was);
        // its own file it may write, and what it made itself
        ok(&f.app, "project", json!({"op": "save"}));
        let mine = cam.join("mine.fcpxml");
        for _ in 0..2 {
            if f.app.project().active().is_some() {
                ok(&f.app, "interchange", export(&mine));
            }
        }
    }
    // a project that was there: its folder is no more its own (run 5: what an agent opens does not decide what it may replace)
    let p = d.join("theirs/film.pounce");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let person = film();
    run_as(&person.app, "person", "project", json!({"op": "save_as", "path": p})).unwrap();
    drop(person);
    let f = open(Project::default());
    ok(&f, "project", json!({"op": "open", "path": p, "discard": true}));
    let x = put(&d.join("theirs"), "list.fcpxml", "an export of yesterday");
    no(&f, "interchange", json!({"op": "export", "path": x, "overwrite": true}), &["--allow replace"]);
    assert_eq!(std::fs::read(&x).unwrap(), b"an export of yesterday");
    std::fs::remove_dir_all(d).unwrap();
}
/// What is asked about are the names that will be written, not the one that is named.
#[test]
fn z4_the_names_that_are_written_are_asked_about() {
    let _home = Home::new();
    let d = dir("names");
    let f = film();
    std::fs::create_dir_all(d.join("home")).unwrap();
    ok(&f.app, "project", json!({"op": "save_as", "path": d.join("home/film.pounce")}));
    let out = d.join("out");
    // two picture tracks: k.V1.edl and k.V2.edl
    let edl = json!({"op": "export", "path": out.join("k.edl"), "overwrite": true});
    let o = ok(&f.app, "interchange", json!({"op": "export", "path": out.join("probe.edl")}));
    let names: Vec<String> = o["files"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().replace("probe", "k")).collect();
    assert!(names.len() > 1, "{o}");
    let theirs = put(&out, Path::new(&names[1]).file_name().unwrap().to_str().unwrap(), "somebody's");
    no(&f.app, "interchange", edl.clone(), &["--allow replace", theirs.file_name().unwrap().to_str().unwrap()]);
    no(&f.app, "batch", json!({"ops": [{"tool": "command_run", "args": {"id": "interchange", "args": edl}}]}), &["--allow replace"]);
    assert_eq!(std::fs::read(&theirs).unwrap(), b"somebody's");
    assert!(!Path::new(&names[0]).exists(), "all of it or nothing");
    // pictures of a sequence: every frame
    let frame = put(&out, "shot.000013.png", "somebody's");
    let seq = json!({"op": "add", "start": false, "path": out.join("shot.png"), "overwrite": true, "settings": {"kind": "image_sequence", "image_format": "png8"}});
    no(&f.app, "render", seq, &["--allow replace", "shot.000013.png"]);
    assert_eq!(std::fs::read(&frame).unwrap(), b"somebody's");
    std::fs::remove_dir_all(d).unwrap();
}
/// What this session made and a person changed since is the person's.
#[test]
fn z4_a_file_that_was_changed_since_is_not_ones_own() {
    let _home = Home::new();
    let d = dir("changed");
    let f = film();
    std::fs::create_dir_all(d.join("home")).unwrap();
    ok(&f.app, "project", json!({"op": "save_as", "path": d.join("home/film.pounce")}));
    let x = d.join("out/list.fcpxml");
    std::fs::create_dir_all(x.parent().unwrap()).unwrap();
    let export = json!({"op": "export", "path": x, "overwrite": true});
    ok(&f.app, "interchange", export.clone());
    ok(&f.app, "interchange", export.clone());
    std::fs::write(&x, "what a person made of it").unwrap();
    no(&f.app, "interchange", export.clone(), &["--allow replace"]);
    assert_eq!(std::fs::read(&x).unwrap(), b"what a person made of it");
    std::fs::remove_file(&x).unwrap();
    ok(&f.app, "interchange", export);
    std::fs::remove_dir_all(d).unwrap();
}
// ------------------------------------------------------------------ Z5
/// An argument that the operation does not use is refused by its name; so are two of which one would win, and calls with nothing to do.
#[test]
fn z5_no_argument_is_dropped() {
    let f = film();
    let (v, c) = (&f.v, &f.v[1]);
    for (tool, a, words) in [
        // (a time without a mode is read as above what is there; on a track where something is, it is not)
        ("place", json!({"source": f.media[0], "at": "2", "track": "V1"}), &["at", "mode"][..]),
        ("place", json!({"source": f.media[0], "at": "10", "mode": "append"}), &["at", "append"]),
        ("edit", json!({"op": "delete", "clips": [c], "from": 6, "to": 7}), &["clips or a range", "from", "to", "not both"]),
        ("edit", json!({"op": "delete", "clips": [c], "tracks": ["A1"]}), &["tracks"]),
        ("edit", json!({"op": "lift", "clips": [c], "from": 6, "to": 7}), &["op=lift", "clips"]),
        ("edit", json!({"op": "extract", "clips": [c], "from": 6, "to": 7}), &["clips"]),
        ("edit", json!({"op": "split", "clips": [c], "tracks": ["V2"], "at": 6}), &["clips or tracks"]),
        ("edit", json!({"op": "insert_gap", "track": "V1", "at": 2, "dur": 1}), &["track"]),
        ("edit", json!({"op": "duplicate", "clips": [c]}), &["dt"]),
        ("edit", json!({"op": "enable", "clips": [c], "value": "false"}), &["value", "op=label"]),
        ("edit", json!({"op": "move", "clips": [v[3]], "dt": 1, "to": 20}), &["dt or to"]),
        ("edit", json!({"op": "nudge", "clips": [v[3]], "dt": "1f", "to": 20}), &["to"]),
        ("trim", json!({"op": "ripple", "clip": c, "edge": "tail", "delta": "-5f", "to": 7}), &["delta or to"]),
        ("trim", json!({"op": "slip", "clip": c, "to": "5"}), &["to"]),
        ("trim", json!({"op": "roll", "clip": c, "edge": "head", "delta": "3f", "to": "5"}), &["delta or to"]),
        ("trim", json!({"op": "slide", "clip": c, "delta": "5f", "edge": "head"}), &["edge"]),
        ("color_manage", json!({"op": "input_lut", "ids": [f.media[0]], "lut": "", "look": "builtin:noir"}), &["nothing else"]),
        ("audio_process", json!({"op": "normalize", "clips": [f.s[0]], "target": "master"}), &["clips or target"]),
        ("speed", json!({"op": "set", "clips": [c]}), &["speed"]),
        ("speed", json!({"op": "points", "clip": c}), &["points"]),
        ("speed", json!({"op": "reset", "clips": [c], "speed": 2}), &["speed"]),
        ("color_manage", json!({"op": "input_lut", "ids": [f.media[0]], "lut": "", "space": "nlog"}), &["space", "op=input"]),
        ("color_manage", json!({"op": "get", "values": {"drt": "filmic"}}), &["values"]),
        ("marker", json!({"op": "list", "at": 3}), &["at"]),
        ("track", json!({"op": "remove", "track": "V3", "index": 0}), &["index"]),
        ("timeline", json!({"op": "rename", "timeline": f.tl, "name": "x", "rate": "50"}), &["rate"]),
        ("history", json!({"op": "undo", "index": 0}), &["index", "jump"]),
        ("subtitle", json!({"op": "set", "clips": [f.title], "text": "x", "dur": 2}), &["dur"]),
        ("frame_get", json!({"op": "contact_sheet", "at": [1]}), &["at"]),
        ("transition", json!({"op": "remove", "clips": [v[1]], "dur": 1}), &["dur"]),
        ("grade", json!({"op": "copy", "clip": c, "strength": 0.5}), &["strength"]),
        ("project", json!({"op": "close", "path": "/nowhere/x.pounce"}), &["path"]),
        ("job", json!({"op": "list", "job": "job:1"}), &["job"]),
        // what the sweep found besides: looked at by nobody, or only beside another argument
        ("grade", json!({"op": "disable", "node": "node:1/1"}), &["op=disable", "node", "grade_node op=set"]),
        ("grade", json!({"op": "cdl_set", "clip": c, "node": "node:1/1", "sat": 0.5}), &["node"]),
        ("grade", json!({"op": "look", "clips": [c], "node": 2, "lut": "builtin:noir"}), &["is for the clip"]),
        ("grade", json!({"op": "look", "clips": [c], "look": "builtin:noir", "lut": "builtin:noir"}), &["lut or look"]),
        ("grade", json!({"op": "auto", "clips": [c], "at": 5}), &["at"]),
        ("grade", json!({"op": "reset", "clips": [c], "clip": v[2]}), &["clip or clips"]),
        ("grade", json!({"op": "set_curve", "clip": c, "targets": ["node:1/1"], "curve": "y", "points": [[0, 0], [1, 1]]}), &["targets, or"]),
        ("grade_version", json!({"op": "add", "clips": [c], "clip": v[2]}), &["clip or clips"]),
        ("grade_node", json!({"op": "paste", "clip": c, "pos": [1, 1]}), &["pos", "op=add"]),
        ("grade_node", json!({"op": "duplicate", "clip": c, "node": 1, "pos": [1, 1]}), &["pos"]),
        ("grade_node", json!({"op": "copy", "clip": c, "nodes": ["1"], "windows": ["window:1"]}), &["windows or nodes"]),
        ("lut", json!({"op": "apply", "clips": [c], "lut": "builtin:noir", "lut_input": "nlog"}), &["stage=camera"]),
        ("lut", json!({"op": "apply", "lut": "builtin:noir", "stage": "camera", "targets": ["node:1/1"]}), &["not both"]),
        ("lut", json!({"op": "apply", "clips": [c], "lut": "builtin:noir", "targets": ["node:1/1"]}), &["targets, or"]),
        ("keyframe", json!({"op": "add", "target": c, "param": "opacity", "at": 1, "value": 1, "v": 2}), &["one of value, v and vec"]),
        ("fx", json!({"op": "list", "clips": [c], "text": "blur"}), &["not both"]),
        ("library", json!({"op": "save", "from": "fx:1", "type": "fx:gaussian_blur"}), &["from or type"]),
        ("library", json!({"op": "save", "type": "fx:gaussian_blur", "edge": "head"}), &["edge"]),
        ("audio_process", json!({"op": "normalize", "clips": [f.s[0]], "from": 0, "to": 1}), &["from and to"]),
        ("audio_process", json!({"op": "normalize", "target": "master", "relative": true}), &["relative"]),
        ("frame_get", json!({"op": "before_after", "at": [1], "raw": true}), &["raw"]),
        ("frame_get", json!({"op": "media", "ids": [f.media[0]], "stats": true}), &["stats"]),
        ("media_relink", json!({"op": "suggest", "loose": true}), &["loose", "op=auto"]),
        // animated or not: a key is set on what has keys
        ("param_set", json!({"target": v[0], "values": {"opacity": 20}, "at": 1}), &["opacity", "keys", "keyframe"]),
        ("param_set", json!({"target": v[0], "values": {"opacity": 20}, "at": 60}), &["opacity"]),
        ("param_set", json!({"targets": [v[0], v[1]], "values": {"opacity": 20, "zoom": 2}, "at": 1}), &["keys"]),
        ("param_set", json!({"target": f.media[0], "values": {"rating": 2}, "at": 1}), &["rating"]),
        ("param_set", json!({"target": v[0], "values": {"opacity": {"add": 5, "foo": 2}}}), &["foo"]),
    ] {
        no(&f.app, tool, a, words);
    }
    // with a key it is one more, inside of the clip; outside it is refused
    ok(&f.app, "param_set", json!({"target": v[0], "values": {"opacity": {"keys": [{"t": 0, "v": 0}, {"t": 2, "v": 80}]}}}));
    ok(&f.app, "param_set", json!({"target": v[0], "values": {"opacity": 10}, "at": 1}));
    let o = ok(&f.app, "param_get", json!({"target": v[0], "params": ["opacity"], "at": 1}));
    assert_eq!(o.pointer("/params/0/value"), Some(&json!(10)), "{o}");
    no(&f.app, "param_set", json!({"target": v[0], "values": {"opacity": 10}, "at": 60}), &["00:01:00:00", "outside of clip:"]);
    // a roll goes to a time as a trim does, and without an edge it is the cut at the head
    let start = |c: &str| f.app.project().sequences.values().next().unwrap().clip(c[5..].parse().unwrap()).unwrap().start.secs();
    for (edge, to) in [(Some("head"), 5.0), (None, 4.6), (Some("tail"), 7.0)] {
        let mut a = json!({"op": "roll", "clip": c, "to": to});
        if let Some(e) = edge {
            a["edge"] = json!(e)
        }
        ok(&f.app, "trim", a);
        assert_eq!(if edge == Some("tail") { start(&v[2]) } else { start(c) }, to, "{edge:?}");
    }
    // what a key is cleared at stays as the value
    ok(&f.app, "keyframe", json!({"op": "add", "target": c, "param": "zoom", "at": 5, "value": 3}));
    ok(&f.app, "keyframe", json!({"op": "clear", "target": c, "param": "zoom", "at": 5}));
    // every one of several is taken
    for n in ["x", "y"] {
        ok(&f.app, "media_set", json!({"op": "bin_create", "name": n}));
    }
    let bins: Vec<String> = f.app.project().bins.iter().filter(|b| b.name == "x" || b.name == "y").map(|b| format!("bin:{}", b.id)).collect();
    ok(&f.app, "media_set", json!({"op": "bin_remove", "ids": bins}));
    assert!(f.app.project().bins.iter().all(|b| b.name != "x" && b.name != "y"));
    let one = ok(&f.app, "grade_version", json!({"op": "list", "clips": [c]}));
    assert_eq!(one, ok(&f.app, "grade_version", json!({"op": "list", "clip": c})));
    // what was meant is there
    ok(&f.app, "place", json!({"source": {"media": f.media[0], "in": 1, "out": 2}, "at": "40", "mode": "overwrite"}));
    ok(&f.app, "edit", json!({"op": "duplicate", "clips": [v[3]], "dt": 10}));
}
/// Several effects are moved in their order, to a place among those that stay; one that the target does not take stays where it is.
#[test]
fn effects_are_not_lost_on_the_way() {
    let f = film();
    let add = |t: &str, k: &str| ok(&f.app, "fx", json!({"op": "add", "target": t, "type": k}))["fx"][0].as_str().unwrap().to_string();
    let on = |c: &str| -> Vec<String> {
        let p = f.app.project();
        let c = p.sequences.values().find_map(|s| s.clip(c[5..].parse().unwrap()).cloned()).unwrap();
        c.fx.iter().chain(&c.afx).map(|e| format!("fx:{}", e.id)).collect()
    };
    let (blur, comp) = (add(&f.v[0], "gaussian_blur"), add(&f.s[0], "compressor"));
    let o = ok(&f.app, "fx", json!({"op": "move", "fxs": [blur, comp], "target": f.s[1]}));
    assert!(o["warnings"].to_string().contains("gaussian_blur"), "{o}");
    assert_eq!((on(&f.v[0]), on(&f.s[0]), on(&f.s[1])), (vec![blur], vec![], vec![comp]));
    let l: Vec<String> = ["compressor", "limiter", "reverb", "gate"].iter().map(|k| add(&f.s[2], k)).collect();
    ok(&f.app, "fx", json!({"op": "move", "fxs": [l[0], l[2]], "target": f.s[2], "index": 2}));
    assert_eq!(on(&f.s[2]), [&l[1], &l[3], &l[0], &l[2]].map(String::clone));
}
// ------------------------------------------------------------------ Z9
/// A step belongs to who made it: undo takes back one's own, says which, and refuses somebody else's by name.
#[test]
fn z9_undo_takes_back_ones_own() {
    let f = film();
    let mark = |who: &'static str, n: &str| run_as(&f.app, who, "marker", json!({"op": "add", "at": 5, "name": n})).unwrap();
    let names = || -> Vec<String> { f.app.project().sequences.values().next().unwrap().markers.iter().map(|m| m.name.clone()).collect() };
    mark(ALICE, "a1");
    mark("agent:mallory", "m1");
    let e = format!("{:#}", run(&f.app, "history", json!({"op": "undo"})).unwrap_err());
    assert!(e.contains("mallory") && e.contains("jump"), "{e}");
    assert!(names().contains(&"m1".to_string()));
    // two of one's own and one of somebody else's in between
    let o = run_as(&f.app, "agent:mallory", "history", json!({"op": "undo"})).unwrap();
    assert_eq!((&o["undone"][0]["actor"], o["undone"].as_array().unwrap().len()), (&json!("agent:mallory"), 1), "{o}");
    assert!(o["undone"][0]["label"].is_string(), "{o}");
    let e = format!("{:#}", run_as(&f.app, "agent:mallory", "history", json!({"op": "undo"})).unwrap_err());
    assert!(e.contains("alice"), "{e}");
    // and what mallory took back is mallory's to bring again
    no(&f.app, "history", json!({"op": "redo"}), &["mallory"]);
    mark("person", "p1");
    let e = format!("{:#}", run(&f.app, "history", json!({"op": "undo"})).unwrap_err());
    assert!(e.contains("the person"), "{e}");
    // with the place it is meant, and it is said whose steps went
    let at = |n: i64| f.app.engine.doc.position().0 as i64 + n;
    let o = ok(&f.app, "history", json!({"op": "jump", "index": at(-1)}));
    assert_eq!(o["undone"][0]["actor"], "person", "{o}");
    // (it is a step of the agent's, on top of theirs: one undo, and everything is there)
    assert!(!names().contains(&"p1".to_string()));
    let o = run_as(&f.app, "person", "history", json!({"op": "undo"})).unwrap();
    assert!(o["steps"] == 1 && names().contains(&"p1".to_string()), "{o}");
    // the person and the terminal take back whatever is last
    for who in ["person", "cli"] {
        run_as(&f.app, who, "history", json!({"op": "undo"})).unwrap();
    }
    assert!(!names().contains(&"a1".to_string()));
    // several at once: as many as are one's own, or none
    mark("agent:mallory", "m2");
    mark(ALICE, "a2");
    mark(ALICE, "a3");
    no(&f.app, "history", json!({"op": "undo", "count": 3}), &["mallory", "2"]);
    assert_eq!(ok(&f.app, "history", json!({"op": "undo", "count": 2}))["undone"].as_array().unwrap().len(), 2);
    // where one is already
    let here = at(0);
    assert_eq!(ok(&f.app, "history", json!({"op": "jump", "index": here}))["steps"], 0);
}
// ------------------------------------------------------------------ Z10
#[test]
fn z10_the_small_ones() {
    let f = film();
    // a compound of sound alone: the clip that was made
    let o = ok(&f.app, "compound", json!({"op": "create", "clips": [f.music], "name": "c"}));
    let made = o["clip"].as_str().unwrap_or("").to_string();
    assert!(made != "clip:0" && f.app.project().sequences.values().any(|s| s.clip(made[5..].parse().unwrap_or(0)).is_some()), "{o}");
    let f = film();
    no(&f.app, "color_manage", json!({"op": "input_lut", "clips": [f.s[0]], "lut": "builtin:teal_orange"}), &["sound"]);
    no(&f.app, "edit", json!({"op": "split", "at": 40}), &["nothing", "40"]);
    no(&f.app, "project_get", json!({"fields": ["nope"]}), &["nope", "timelines"]);
    for (text, words) in [("foo:bar", ["foo", "cam"]), ("rating:>=abc", ["rating", "abc"])] {
        let o = ok(&f.app, "media_get", json!({"text": text}));
        assert!(words.iter().all(|w| o["warnings"].to_string().contains(w)), "{text}: {o}");
    }
    let o = ok(&f.app, "media_get", json!({"camera": "nope"}));
    assert!(o["warnings"].to_string().contains("nope"), "{o}");
    for rate in ["59", "1001", "0", "abc"] {
        no(&f.app, "project_settings", json!({"op": "set", "values": {"timeline_rate": rate}}), &["timeline_rate", rate]);
        assert!(!format!("{:#}", run(&f.app, "project_settings", json!({"op": "set", "values": {"timeline_rate": rate}})).unwrap_err()).contains("corrupt"), "{rate}");
    }
    let e = format!("{:#}", run(&f.app, "param_set", json!({"target": "track:V1", "values": {"opacity": 50}})).unwrap_err());
    assert!(!e.contains("track:V1 and audio") && e.contains("track:V1 and video"), "{e}");
    // subtitles that lie on each other are told, in many as in one
    let o = ok(&f.app, "subtitle", json!({"op": "add_many", "items": [{"text": "x", "start": 20, "end": 24}, {"text": "y", "start": 22, "end": 25}]}));
    assert!(o["warnings"].as_array().is_some_and(|w| !w.is_empty()), "{o}");
    // a timeline that does not begin at zero: a time before it, and one that can be read in two ways, are refused
    ok(&f.app, "project_settings", json!({"op": "set", "values": {"start_timecode": "01:00:00:00"}}));
    let at = |t: &str| run(&f.app, "timeline_get", json!({"from": t, "to": "end"}));
    assert!(at("01:00:06:00").is_ok());
    let e = format!("{:#}", at("00:00:06:00").unwrap_err());
    assert!(e.contains("01:00:00:00"), "{e}");
    let e = format!("{:#}", at("01:00:06").unwrap_err());
    assert!(e.contains("01:00:06") && e.contains("hh:mm:ss:ff"), "{e}");
}
/// A trim that takes away what a dissolve needs says so, as setting the dissolve does.
#[test]
fn z10_a_trim_that_eats_the_handles_of_a_dissolve_says_so() {
    let f = film();
    let o = ok(&f.app, "transition", json!({"op": "set", "clips": [f.v[1]], "type": "cross_dissolve", "dur": 2}));
    assert!(o["warnings"].is_null(), "{o}");
    // the outgoing shot begins at 10 s of its media, which has 60 s: slipped to its very end there is nothing behind the cut
    let o = ok(&f.app, "trim", json!({"op": "slip", "clip": f.v[0], "delta": 46}));
    assert!(o["warnings"].to_string().contains("0 of 25 frames of media after the cut that its transition needs"), "{o}");
    // told once: what had too little before is not told again
    let o = ok(&f.app, "edit", json!({"op": "rename", "clips": [f.v[0]], "name": "x"}));
    assert!(o["warnings"].is_null(), "{o}");
}
/// A file that is another one now under the name that was imported.
#[test]
fn z10_a_replaced_file_is_noticed_when_it_is_imported_again() {
    let _home = Home::new();
    let d = dir("again");
    let app = open(Project::default());
    let wav = |n: usize| {
        let data = vec![0u8; 96000 * n];
        let mut w = b"RIFF".to_vec();
        w.extend((36 + data.len() as u32).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend([1, 0, 1, 0]);
        w.extend(48000u32.to_le_bytes());
        w.extend(96000u32.to_le_bytes());
        w.extend([2, 0, 16, 0]);
        w.extend(b"data");
        w.extend((data.len() as u32).to_le_bytes());
        w.extend(data);
        w
    };
    let f = d.join("a.wav");
    std::fs::write(&f, wav(2)).unwrap();
    ok(&app, "media_import", json!({"paths": [f]}));
    let o = ok(&app, "media_import", json!({"paths": [f]}));
    assert!(!o.to_string().contains("another"), "{o}");
    std::fs::write(&f, wav(5)).unwrap();
    let o = ok(&app, "media_import", json!({"paths": [f]}));
    assert!(o["warnings"].to_string().contains("a.wav"), "{o}");
    std::fs::remove_dir_all(d).unwrap();
}
