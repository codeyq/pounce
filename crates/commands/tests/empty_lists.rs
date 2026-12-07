//! A list that is given and empty names nothing: it is not everything, and not what is selected (`empties`). Every list of every command, from the
//! registry: a command that is new is in it by itself.
use pn_base::*;
use pn_commands::{App, Ctx, empties, tools};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Two of everything, and a queue that begins nothing.
struct Stage {
    p: Project,
    dir: PathBuf,
    files: BTreeMap<PathBuf, Vec<u8>>,
    folders: Vec<PathBuf>,
    beside: Vec<std::ffi::OsString>,
    _home: Home,
}
/// What lies where the tests stand (the folder of the crate): nothing may come there.
fn beside() -> Vec<std::ffi::OsString> {
    let mut v: Vec<_> = std::fs::read_dir(".").unwrap().map(|e| e.unwrap().file_name()).collect();
    v.sort();
    v
}
impl Drop for Stage {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert_eq!(beside(), self.beside, "left where the test stands")
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn as_(app: &App, actor: &str, tool: &str, a: Value) -> std::result::Result<Value, String> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
impl Stage {
    fn new(n: &str) -> Stage {
        let _home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-empty-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("shot")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let picture = |f: &Path, k: usize| {
            let px = (0..64 * 36).map(|i| [(i % 64) as f32 / 64.0, k as f32 / 12.0, 0.4, 1.0]).collect();
            pn_media::save_image(f, &pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
        };
        (0..2).for_each(|k| picture(&dir.join(format!("still{k}.png")), k));
        (0..12).for_each(|k| picture(&dir.join(format!("shot/s_{k:04}.png")), k));
        (0..2).for_each(|k| pn_media::write_wav(&dir.join(format!("tone{k}.wav")), 48_000, 1, 16, &vec![0.1; 96_000]).unwrap());
        pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
        let app = App::new(Engine::new());
        app.engine.exporter.close();
        let ok = |tool: &str, a: Value| as_(&app, "cli", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"));
        ok("timeline", json!({"op": "create", "name": "two", "rate": "25", "size": [64, 36]}));
        ok("timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 2}));
        let files = ["still0.png", "still1.png", "tone0.wav", "tone1.wav"].map(|f| dir.join(f));
        let m = ok("media_import", json!({"paths": files, "as_sequence": false}));
        ok("media_import", json!({"paths": [dir.join("shot/s_0000.png")], "as_sequence": true, "rate": "25"}));
        let of = |n: &str| m["imported"].as_array().unwrap().iter().find(|x| x["name"].as_str().unwrap().starts_with(n)).unwrap()["id"].clone();
        let mut v = vec![];
        for k in 0..2 {
            let a = ok("place", json!({"source": {"media": of(&format!("still{k}")), "duration": 2}, "mode": "append"}))["video"][0].clone();
            ok("place", json!({"source": {"media": of(&format!("tone{k}"))}, "mode": "overwrite", "at": 2 * k, "audio_track": "A1"}));
            ok("fx", json!({"op": "add", "clips": [a], "type": "sharpen"}));
            ok("keyframe", json!({"op": "add", "target": a, "param": "opacity", "at": 2 * k, "value": 50}));
            ok("grade_node", json!({"op": "add", "clip": a}));
            ok("grade_version", json!({"op": "add", "clips": [a]}));
            ok("marker", json!({"op": "add", "at": k, "name": format!("m{k}")}));
            ok("still", json!({"op": "grab", "clip": a, "name": format!("s{k}")}));
            ok("title", json!({"op": "add", "text": format!("t{k}"), "at": 2 * k, "dur": 1, "track": "V2"}));
            ok("subtitle", json!({"op": "add", "text": format!("u{k}"), "at": 2 * k, "dur": 1}));
            ok("media_set", json!({"op": "bin_create", "name": format!("bin{k}")}));
            ok("render", json!({"op": "add", "path": dir.join(format!("job{k}.wav")), "start": false, "settings": {"kind": "audio_only", "audio": "pcm16"}}));
            v.push(a);
        }
        ok("grade_group", json!({"op": "add", "clips": [v[0]], "name": "G0"}));
        ok("transition", json!({"op": "set", "clips": [v[1]], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
        // what a person keeps: two presets, and two that were removed; two LUTs, and one that was
        let own: Vec<Value> = (0..4).map(|k| ok("library", json!({"op": "save", "type": "fx:gaussian_blur", "values": {"radius": k}, "name": format!("p{k}")}))["key"].clone()).collect();
        ok("library", json!({"op": "remove", "keys": [own[2], own[3]]}));
        let cube = |k: usize| {
            let f = dir.join(format!("l{k}.cube"));
            let v: String = (0..8).map(|i| format!("{} {} {}\n", i & 1, i >> 1 & 1, i >> 2 & 1)).collect();
            std::fs::write(&f, format!("TITLE \"l{k}\"\nLUT_3D_SIZE 2\n{v}")).unwrap();
            f
        };
        let luts = ok("lut", json!({"op": "import", "paths": [cube(0), cube(1), cube(2)]}))["imported"].clone();
        ok("lut", json!({"op": "remove", "paths": [luts[2]]}));
        let p = (*app.project()).clone();
        let mut s = Stage { p, dir, files: BTreeMap::new(), folders: vec![], beside: beside(), _home };
        (s.files, s.folders) = (s.there(), s.folders());
        s
    }
    /// Every folder there is, the deepest first.
    fn folders(&self) -> Vec<PathBuf> {
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
                walk(&p, out);
                out.push(p)
            }
        }
        let mut v = vec![];
        walk(&self.dir, &mut v);
        walk(self._home.path(), &mut v);
        v
    }
    /// Every file there is, but for caches, which are nobody's, and the log that says which calls there were.
    fn there(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else { drop(out.insert(p.clone(), std::fs::read(&p).unwrap_or_default())) }
            }
        }
        let mut f = BTreeMap::new();
        walk(&self.dir, &mut f);
        walk(self._home.path(), &mut f);
        f.retain(|p, _| !p.to_string_lossy().contains("/cache") && !p.ends_with("calls.jsonl"));
        f
    }
    /// As they were.
    fn put_back(&self) {
        let now = self.there();
        for f in now.keys().filter(|f| !self.files.contains_key(*f)) {
            std::fs::remove_file(f).unwrap()
        }
        for d in self.folders().iter().filter(|d| !self.folders.contains(d)) {
            let _ = std::fs::remove_dir(d);
        }
        for (f, b) in self.files.iter().filter(|x| now.get(x.0) != Some(x.1)) {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b).unwrap()
        }
    }
    fn app(&self) -> Arc<App> {
        let app = App::new(Engine::with(Document::new(self.p.clone())));
        app.engine.exporter.close();
        app.engine.playback.set_sequence(self.p.active_sequence);
        app
    }
    /// What there is: the project, what is queued, and whether the files are as they were.
    fn state(&self, app: &App) -> (String, Vec<String>, bool) {
        (serde_json::to_string(&*app.project()).unwrap(), app.engine.exporter.list().into_iter().map(|j| j.path).collect(), self.there() == self.files)
    }
}
/// (tool, operation, list, its items): every list of every command, with every operation that takes it.
fn lists() -> Vec<(&'static str, &'static str, String, Value)> {
    let mut out = vec![];
    for t in tools::all() {
        let s = t.input_schema();
        for (k, p) in s["properties"].as_object().unwrap().iter().filter(|x| x.1["type"] == "array") {
            let ops: Vec<&str> = if t.ops.is_empty() { vec![""] } else { t.ops.iter().copied().filter(|o| empties::takes(t.name, o, k)).collect() };
            assert!(!ops.is_empty(), "{} {k}: no operation takes it", t.name);
            // (what opens a device is not called, not even to see it refused)
            out.extend(ops.into_iter().filter(|o| !pn_commands::examples::opens(t.name, &json!({"op": o}))).map(|o| (t.name, o, k.clone(), p.clone())));
        }
    }
    out
}
/// What else a call may say, so that it would do something if the list were none: an argument by its name, of things that are there. (One of another type
/// than this command has it is none: it would be refused for that.)
fn typical(s: &Stage, tool: &str, k: &str, p: &Value) -> Option<Value> {
    let fits = |t: &Value, v: &Value| match t.as_str() {
        Some("string") => v.is_string(),
        Some("boolean") => v.is_boolean(),
        Some("integer" | "number") => v.is_number(),
        Some("array") => v.is_array(),
        Some("object") => v.is_object(),
        _ => true,
    };
    sample(s, tool, k, p).filter(|v| fits(&p["type"], v) && v.as_array().into_iter().flatten().all(|x| fits(&p["items"]["type"], x)))
}
fn sample(s: &Stage, tool: &str, k: &str, p: &Value) -> Option<Value> {
    let q = s.p.active().unwrap();
    let clips: Vec<&ClipRef> = q.video[0].clips.iter().collect();
    let (a, b) = (format!("clip:{}", clips[0].id), format!("clip:{}", clips[1].id));
    let node = format!("node:{}/{}", clips[0].id, clips[0].grade.as_ref()?.nodes[0].id);
    let media = format!("media:{}", s.p.media.keys().next()?);
    let list = p["type"] == "array";
    let one = |v: String| Some(if list { json!([v]) } else { json!(v) });
    let number = matches!(p["type"].as_str(), Some("number" | "integer"));
    match k {
        "dry_run" | "expect_rev" => None,
        _ if p["enum"].is_array() => Some(p["enum"][0].clone()),
        // one that is in its range, and no more than there are
        _ if number => {
            let (lo, hi) = (p["minimum"].as_f64().unwrap_or(0.0), p["maximum"].as_f64().unwrap_or(1.0));
            let v = if lo > 0.0 { lo } else if hi < 1.0 { hi.max(lo) } else { 0.0 };
            Some(if p["type"] == "integer" { json!(v.ceil() as i64) } else { json!(v) })
        }
        // what a rehearsal, another project, a disk and the person's own files are about is not tried
        "eject" | "discard" | "force" | "timeline" | "version" | "start" => None,
        "label" | "name" | "text" | "note" => Some(json!("x")),
        "clips" => one(a),
        "clip" => Some(json!(a)),
        "reference" => Some(json!(b)),
        "ids" | "media" => one(media),
        "id" if tool == "still" => Some(json!(format!("still:{}", s.p.stills[0].id))),
        "id" => Some(json!(media)),
        "target" if matches!(tool, "audio_measure" | "audio_process") => Some(json!("track:A1")),
        "target" => Some(json!(a)),
        "targets" => one(if tool == "param_set" { a } else { node }),
        "node" => Some(json!(node)),
        "nodes" => one(clips[0].grade.as_ref()?.nodes[0].id.to_string()),
        "tracks" | "track" | "audio_track" => one(if k == "audio_track" { "A1".into() } else { "V1".into() }),
        "jobs" | "job" => one(format!("job:{}", s.p.queue[0].id)),
        "fxs" | "fx" => one(format!("fx:{}", clips[0].fx[0].id)),
        "from" if tool == "grade" || tool == "library" => Some(json!(a)),
        "at" | "from" | "in" | "dt" | "dur" | "duration" => one("0.4s".into()),
        // (a folder, of whatever command: below what is looked at, not where the test happens to stand)
        "to" | "out" if p["description"].as_str().is_some_and(|d| d.to_lowercase().contains("folder")) => one(s.dir.join("out").to_string_lossy().into_owned()),
        "to" | "out" => one(if tool == "media_transcode" || tool == "media_ingest" { s.dir.join("out").to_string_lossy().into_owned() } else { "1.2s".into() }),
        "path" => Some(json!(s.dir.join(format!("out/{}", if tool == "frame_save" { "x.png" } else { "x.edl" })))),
        "paths" => Some(json!([s.dir.join("still0.png")])),
        "folders" | "search" => Some(json!([s.dir])),
        "param" => Some(json!("opacity")),
        "params" => Some(json!(["opacity"])),
        "value" | "v" => Some(json!(50)),
        "values" if tool == "media_set" => Some(json!({"rating": 3})),
        "values" if tool == "prefs" => Some(json!({"language": "zh"})),
        "values" if tool == "color_manage" => Some(json!({"output": "hlg"})),
        "values" => Some(json!({"opacity": 50})),
        "type" => Some(json!(if tool == "transition" { "dip_black" } else { "gaussian_blur" })),
        "preset" => None,
        "lut" => Some(json!("builtin:mono")),
        "bin" | "parent" => Some(json!(format!("bin:{}", s.p.bins[0].id))),
        "keys" if tool == "prefs" => Some(json!(["language"])),
        "what" if list => Some(json!(["grade"])),
        "points" if tool == "speed" => Some(json!([{"t": 0.0, "src": 0.0}, {"t": 1.0, "src": 1.0}])),
        "points" => Some(json!([[0.0, 0.0], [1.0, 1.0]])),
        "curve" => Some(json!("y")),
        "space" => Some(json!("rec709")),
        "edge" => Some(json!("head")),
        "codec" => Some(json!("prores422")),
        "overwrite" => Some(json!(true)),
        "items" => Some(json!([{"text": "x", "start": 0.0, "end": 1.0}])),
        "edits" if matches!(tool, "trim" | "select") => Some(json!([{"clip": a, "edge": "head"}])),
        "edits" => Some(json!([{"target": a, "param": "opacity", "at": "0s", "v": 20}])),
        "source" => Some(json!({"kind": "generator", "generator": "solid", "duration": "1s"})),
        "sources" => Some(json!([{"kind": "generator", "generator": "solid", "duration": "1s"}])),
        _ if p["type"] == "boolean" => Some(json!(true)),
        _ => None,
    }
}
/// Calls with this list, and more and less of what else there may be in one.
fn calls(s: &Stage, tool: &str, op: &str, k: &str, v: Option<Value>) -> Vec<Value> {
    let sc = pn_commands::find(tool).unwrap().input_schema();
    let all: Vec<(String, Value)> = sc["properties"].as_object().unwrap().iter().filter(|x| x.0 != k && x.0 != "op" && empties::takes(tool, op, x.0)).filter_map(|(n, p)| Some((n.clone(), typical(s, tool, n, p)?))).collect();
    let must: Vec<&str> = sc["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ (tool.len() * 31 + op.len() * 7 + k.len()) as u64;
    let mut out = vec![];
    for n in 0..10 {
        let mut a = Map::new();
        if !op.is_empty() {
            a.insert("op".into(), json!(op));
        }
        if let Some(v) = &v {
            a.insert(k.into(), v.clone());
        }
        for (name, v) in &all {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // the least, everything, and parts of it
            if must.contains(&name.as_str()) || n == 1 || n > 1 && x % 100 < [35, 60][n % 2] {
                a.insert(name.clone(), v.clone());
            }
        }
        // what is required and has no example
        for m in &must {
            a.entry(m.to_string()).or_insert(json!("x"));
        }
        if !out.contains(&Value::Object(a.clone())) {
            out.push(Value::Object(a));
        }
    }
    out
}
const ACTORS: [&str; 3] = ["agent:t", "cli", "person"];
fn is_value(tool: &str, op: &str, k: &str) -> bool {
    empties::VALUES.iter().any(|v| (v.0, v.1, v.2) == (tool, op, k))
}
/// Runs calls, each where everything is there, and says which of them did something, and what.
struct Tries<'a> {
    s: &'a Stage,
    app: Arc<App>,
    before: (String, Vec<String>, bool),
    n: usize,
}
impl<'a> Tries<'a> {
    fn new(s: &'a Stage) -> Tries<'a> {
        let app = s.app();
        Tries { s, before: s.state(&app), app, n: 0 }
    }
    fn call(&mut self, actor: &str, tool: &str, a: &Value) -> (std::result::Result<Value, String>, String) {
        self.n += 1;
        let r = as_(&self.app, actor, tool, a.clone());
        let now = self.s.state(&self.app);
        let what = [(now.0 != self.before.0, "the project changed"), (now.1 != self.before.1, "QUEUED"), (now.2 != self.before.2, "files changed")];
        let what: Vec<&str> = what.iter().filter(|x| x.0).map(|x| x.1).collect();
        if !what.is_empty() {
            // (the files first: what an engine starts with is read from them)
            self.s.put_back();
            self.app = self.s.app();
        }
        (r, what.join(", "))
    }
}
/// Nobody's empty list reaches a command, whatever else the call says, and it is said which one was empty; nothing is changed, queued, made or removed.
#[test]
fn an_empty_list_is_not_everything() {
    let s = Stage::new("door");
    let mut t = Tries::new(&s);
    let mut bad: BTreeMap<String, Vec<String>> = Default::default();
    for (tool, op, k, p) in lists().into_iter().filter(|l| !is_value(l.0, l.1, &l.2)) {
        for a in calls(&s, tool, op, &k, Some(json!([]))) {
            for actor in ACTORS {
                let (r, done) = t.call(actor, tool, &a);
                let wrong = match r {
                    Ok(_) => "is taken".to_string(),
                    // (numbers of a vector have their length)
                    Err(e) if e.contains(&format!("'{k}' is an empty list")) || p["minItems"].is_number() && e.contains(&*k) => String::new(),
                    Err(e) => format!("says {}", e.chars().take(110).collect::<String>()),
                };
                if !wrong.is_empty() || !done.is_empty() {
                    bad.entry(format!("{actor} {tool} {op} {k}")).or_default().push(format!("{wrong} {done}: {a}"))
                }
            }
        }
    }
    println!("{} calls", t.n);
    // the worst of each
    let worst: Vec<String> = bad.iter().map(|(k, v)| format!("{k} ({}x): {}", v.len(), v.iter().max_by_key(|x| (x.contains("QUEUED"), x.contains("changed"), x.contains("taken"))).unwrap().chars().take(230).collect::<String>())).collect();
    assert!(bad.is_empty() && t.n > 3000, "{}; {}:\n{}", t.n, worst.len(), worst.join("\n"));
    // what is said to be a value is taken by an operation
    for (t, o, k, _) in empties::VALUES {
        assert!(lists().iter().any(|l| (l.0, l.1, &*l.2) == (*t, *o, *k)), "{t} {o} {k}");
    }
}
/// A list that is no list (an empty text), and one of something that is not there: nothing is done for either, and nothing for the rest of the call.
#[test]
fn nothing_is_done_for_what_is_not_there() {
    let s = Stage::new("unknown");
    let mut t = Tries::new(&s);
    let mut bad = BTreeMap::new();
    for (tool, op, k, p) in lists().into_iter().filter(|l| !is_value(l.0, l.1, &l.2)) {
        let item = p["items"]["type"].as_str().unwrap_or("").to_string();
        let unknown = match item.as_str() {
            "string" => json!(["nope:99999"]),
            "object" => json!([{"nope": 1}]),
            _ => json!(["nope"]),
        };
        for (what, v) in [("a text", json!("")), ("blank", json!([" "])), ("unknown", unknown)] {
            for a in calls(&s, tool, op, &k, Some(v.clone())).into_iter().take(5) {
                // (a keyword comes to be by being named)
                if (tool, k.as_str(), what) == ("keywords", "names", "unknown") && matches!(op, "add" | "favourite" | "apply") {
                    continue;
                }
                if (tool, op, k.as_str(), what) == ("photo", "tag", "add", "unknown") {
                    continue;
                }
                // (so does a word that is right)
                if (tool, op, k.as_str(), what) == ("title", "words", "words", "unknown") {
                    continue;
                }
                // (one that is named besides is meant; the window may send more than an operation needs)
                if a.get("job").is_some() && k == "jobs" {
                    continue;
                }
                for actor in ["agent:t", "cli"] {
                    let (r, done) = t.call(actor, tool, &a);
                    if !done.is_empty() {
                        bad.entry(format!("{actor} {tool} {op} {k} {what}")).or_insert(format!("{done}: {a} {}", r.map_or_else(|e| e, |_| "taken".into())));
                    }
                }
            }
        }
    }
    println!("{} calls", t.n);
    assert!(bad.is_empty() && t.n > 4000, "{}; {}:\n{}", t.n, bad.len(), bad.iter().map(|b| format!("{}: {}", b.0, b.1.chars().take(260).collect::<String>())).collect::<Vec<_>>().join("\n"));
}
/// null is a list that was left out, as in every other argument: the same is answered and done.
#[test]
fn null_is_a_list_that_is_left_out() {
    let s = Stage::new("null");
    let mut bad = vec![];
    let (mut t, mut done) = (Tries::new(&s), 0);
    for (tool, op, k, _) in lists() {
        for a in calls(&s, tool, op, &k, None).into_iter().take(3) {
            let mut b = a.clone();
            b[&k] = Value::Null;
            // (required and without an example)
            if a.get(&k).is_some() {
                continue;
            }
            let kind = |r: &std::result::Result<Value, String>| r.as_ref().map(|_| ()).map_err(|e| e.replace(&s.dir.to_string_lossy().into_owned(), ""));
            let ((x, what), (y, also)) = (t.call("agent:t", tool, &a), t.call("agent:t", tool, &b));
            done += x.is_ok() as usize;
            if kind(&x) != kind(&y) || what != also {
                bad.push(format!("{tool} {op} {k}: {:?} {what}, with null {:?} {also}: {a}", kind(&x), kind(&y)))
            }
        }
    }
    println!("{} calls, {done} done", t.n);
    assert!(bad.is_empty() && done > 100, "{done} of {}; {}:\n{}", t.n, bad.len(), bad.iter().take(30).map(|b| b.chars().take(300).collect::<String>()).collect::<Vec<_>>().join("\n"));
}
/// A list that is a value may be empty: what it is of has none then, for everybody. (The selection of the window: gestures.rs.)
#[test]
fn a_value_may_be_empty() {
    let s = Stage::new("value");
    for actor in ACTORS {
        let app = s.app();
        let clip = format!("clip:{}", s.p.active().unwrap().video[0].clips[0].id);
        let points = || app.project().active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes[0].curves.get(CurveKind::Y).len();
        as_(&app, actor, "grade", json!({"op": "set_curve", "clip": clip, "curve": "y", "points": [[0, 0], [0.4, 0.6], [1, 1]]})).unwrap();
        assert_eq!(points(), 3);
        as_(&app, actor, "grade", json!({"op": "set_curve", "clip": clip, "curve": "y", "points": []})).unwrap_or_else(|e| panic!("{actor}: {e}"));
        assert_eq!(points(), 0, "{actor}");
    }
    // what a list inside of values says is a value by itself: keywords are taken away with an empty one
    for actor in ACTORS {
        let app = s.app();
        let id = *app.project().media.keys().next().unwrap();
        let m = format!("media:{id}");
        let words = || app.project().media[&id].keywords.len();
        for (t, a) in [("media_set", json!({"op": "set", "ids": [m], "values": {"keywords": []}})), ("param_set", json!({"target": m, "values": {"keywords": []}}))] {
            as_(&app, actor, "media_set", json!({"op": "set", "ids": [m], "values": {"keywords": ["sea", "rain"]}})).unwrap();
            assert_eq!(words(), 2);
            as_(&app, actor, t, a).unwrap_or_else(|e| panic!("{actor} {t}: {e:#}"));
            assert_eq!(words(), 0, "{actor} {t}");
        }
    }
}
