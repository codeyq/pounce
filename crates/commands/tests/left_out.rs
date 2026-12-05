//! What an operation makes of something has all of it, or its answer says what is missing (audit after V-6, rounds 10 to 12: ranges, presets, timelines, CDLs).
//!
//! A matrix: one state (every parameter of every object, its keys, and what is no parameter) by one operation that makes a thing of another one. The
//! state is set on the source, the operation runs, and what came out is compared with what comes out without the state: when the state is nowhere in it
//! and the answer says nothing more than without it, it was lost silently.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:alice", ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Addresses of one of everything.
struct Film {
    app: Arc<App>,
    dir: PathBuf,
    base: ProjectRef,
    film: String,
    other: String,
    shot: String,
    a: String,
    b: String,
    x: String,
    y: String,
    node: String,
    window: String,
    fx: String,
    afx: String,
    title: String,
    grad: String,
    sub: String,
    marker: String,
    far: String,
    _home: Home,
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn picture(p: &Path, i: usize) {
    let mut m = pn_media::Image { w: 64, h: 36, px: vec![[0.2, 0.4, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() };
    (4..30).for_each(|y| (i % 40..i % 40 + 20).for_each(|x| m.px[y * 64 + x] = [0.8, 0.3, 0.1 + 0.01 * (x % 7) as f32, 1.0]));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, pn_media::encode_image(&m, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}
fn film(n: &str) -> Film {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-left-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    (0..100).for_each(|i| picture(&dir.join(format!("in/shot/s.{:04}.png", i + 1)), i));
    picture(&dir.join("in/still.png"), 3);
    let v: Vec<f32> = (0..48000 * 2 * 8).map(|i| ((i / 2) as f32 * 0.05).sin() * 0.2).collect();
    pn_media::write_wav(&dir.join("in/tone.wav"), 48000, 2, 16, &v).unwrap();
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "left", "rate": "25", "discard": true}));
    let m = ok(&app, "media_import", json!({"paths": [dir.join("in/shot")], "as_sequence": true}));
    let shot = m["imported"][0]["id"].as_str().unwrap().to_string();
    let m = ok(&app, "media_import", json!({"paths": [dir.join("in/tone.wav"), dir.join("in/still.png")]}));
    let of = |x: &str| m["imported"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().contains(x)).unwrap()["id"].as_str().unwrap().to_string();
    let (tone, still) = (of("tone"), of("still"));
    let put = |a: Value| -> String {
        let o = ok(&app, "place", a);
        o["video"].get(0).or(o["audio"].get(0)).unwrap().as_str().unwrap().to_string()
    };
    ok(&app, "timeline", json!({"op": "create", "name": "other", "rate": "30", "size": [256, 144], "video_tracks": 3, "audio_tracks": 2}));
    let other = format!("timeline:{}", app.project().active_sequence);
    let far = put(json!({"source": {"media": still, "duration": 2}, "mode": "overwrite", "at": 4, "track": "V1"}));
    ok(&app, "timeline", json!({"op": "create", "name": "film", "rate": "25", "size": [128, 72], "video_tracks": 4, "audio_tracks": 3}));
    let film = format!("timeline:{}", app.project().active_sequence);
    let a = put(json!({"source": {"media": shot, "in": 0.5, "duration": 1}, "mode": "overwrite", "at": 0, "track": "V1"}));
    let b = put(json!({"source": {"media": shot, "in": 2, "duration": 1}, "mode": "overwrite", "at": 1, "track": "V1"}));
    let x = put(json!({"source": {"media": tone, "in": 1, "duration": 1}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let y = put(json!({"source": {"media": tone, "in": 3, "duration": 1}, "mode": "overwrite", "at": 1, "audio_track": "A1"}));
    let title = ok(&app, "title", json!({"op": "add", "text": "Title", "at": 0.2, "dur": 1, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    let grad = put(json!({"source": {"kind": "generator", "generator": "gradient", "duration": 1}, "mode": "overwrite", "at": 0.4, "track": "V3"}));
    ok(&app, "subtitle", json!({"op": "add", "text": "one", "at": 0.1, "dur": 0.5}));
    ok(&app, "subtitle", json!({"op": "add", "text": "two", "at": 0.8, "dur": 0.5}));
    ok(&app, "marker", json!({"op": "add", "at": 0.5, "name": "here"}));
    ok(&app, "grade_node", json!({"op": "window_add", "clip": a, "shape": "circle"}));
    ok(&app, "fx", json!({"op": "add", "clips": [a], "type": "gaussian_blur"}));
    ok(&app, "fx", json!({"op": "add", "clips": [x], "type": "eq"}));
    ok(&app, "transition", json!({"op": "set", "clip": b, "edge": "head", "type": "cross_dissolve", "dur": 0.4}));
    let base = app.project();
    let s = base.active().unwrap();
    let id = |c: &str| c[5..].parse::<Id>().unwrap();
    let ca = s.clip(id(&a)).unwrap().clone();
    let n = ca.grade.as_ref().unwrap().nodes.iter().find(|n| !n.windows.is_empty()).unwrap();
    let (node, window) = (format!("node:{}/{}", ca.id, n.id), format!("window:{}", n.windows[0].id));
    let (fx, afx) = (format!("fx:{}", ca.fx[0].id), format!("fx:{}", s.clip(id(&x)).unwrap().afx[0].id));
    let sub = format!("clip:{}", s.subs[0].clips[0].id);
    let marker = format!("marker:{}", s.markers[0].id);
    let base = app.project();
    Film { app, dir, base, film, other, shot, a, b, x, y, node, window, fx, afx, title, grad, sub, marker, far, _home }
}
/// One thing that can be set on the source.
#[derive(Clone)]
struct State {
    /// Of which kind of object: what an operation is asked about.
    of: &'static str,
    name: String,
    calls: Vec<(&'static str, Value)>,
}
fn other_than(p: &Value) -> Option<Value> {
    let (def, now) = (&p["default"], &p["value"]);
    let near = |x: f64, lo: f64, hi: f64| -> f64 {
        let step = if hi - lo > 1000.0 { 7.0 } else { ((hi - lo) / 5.0).min(7.0) };
        let v = if x + step <= hi { x + step } else { x - step };
        (v * 1000.0).round() / 1000.0
    };
    let (lo, hi) = (p["min"].as_f64().unwrap_or(-1.0), p["max"].as_f64().unwrap_or(1.0));
    Some(match p["type"].as_str()? {
        "bool" => json!(now.as_bool()? ^ true),
        "choice" => p["choices"].as_array()?.iter().map(|c| c.get("id").cloned().unwrap_or(c.clone())).find(|c| c != now && c.as_str() != Some("custom"))?,
        "float" | "angle" => json!(near(now.as_f64().or(def.as_f64())?, lo, hi)),
        "int" => json!(near(now.as_f64().or(def.as_f64())?, lo, hi).round()),
        "vec2" | "vec3" | "vec4" | "color" => {
            let v = now.as_array().or(def.as_array())?;
            let (lo, hi) = if p["type"] == "color" { (0.0, 1.0) } else { (lo, hi) };
            json!(v.iter().map(|x| near(x.as_f64().unwrap_or(0.0), lo, hi)).collect::<Vec<_>>())
        }
        "str" => json!(match p["id"].as_str()? {
            "name" | "note" | "text" | "label" | "comment" => "probe",
            _ => return None,
        }),
        _ => return None,
    })
}
/// Every parameter of an object with another value, and the first that can have keys with two.
fn of_object(f: &Film, of: &'static str, target: &str, out: &mut Vec<State>) {
    let o = ok(&f.app, "param_get", json!({"target": target, "all": true}));
    let mut keyed = 0;
    let one = [o.clone(), o["own"].clone()];
    for s in o["sets"].as_array().into_iter().flatten().chain(&one) {
        let schema = s["schema"].as_str().unwrap_or("");
        for p in s["params"].as_array().into_iter().flatten() {
            let id = p["id"].as_str().unwrap();
            let Some(v) = other_than(p) else { continue };
            out.push(State { of, name: format!("{schema}.{id}"), calls: vec![("param_set", json!({"target": target, "values": {id: v}}))] });
            if matches!(p["type"].as_str(), Some("float" | "vec2" | "angle")) && keyed < 2 {
                let keys = json!({"keys": [{"t": 0.0, "v": p["value"], "interp": "bezier"}, {"t": 0.6, "v": v}]});
                if run(&f.app, "param_set", json!({"target": target, "values": {id: keys}, "dry_run": true})).is_ok() {
                    keyed += 1;
                    out.push(State { of, name: format!("{schema}.{id} keys"), calls: vec![("param_set", json!({"target": target, "values": {id: keys}}))] });
                }
            }
        }
    }
}
fn states(f: &Film) -> Vec<State> {
    let mut out = vec![];
    for (of, t) in [
        ("clip", &f.a),
        ("sound", &f.x),
        ("node", &f.node),
        ("window", &f.window),
        ("fx", &f.fx),
        ("afx", &f.afx),
        ("title", &f.title.replace("clip:", "title:")),
        ("title", &f.title),
        ("generator", &f.grad.replace("clip:", "generator:")),
        ("generator", &f.grad),
        ("transition", &format!("transition:{}.head", &f.b[5..])),
        ("caption", &f.sub),
        ("marker", &f.marker),
        ("video track", &"track:V1".to_string()),
        ("audio track", &"track:A1".to_string()),
        ("caption track", &"track:S1".to_string()),
        ("master", &"master".to_string()),
        ("timeline", &f.film),
        ("media", &f.shot),
        ("project", &"project".to_string()),
    ] {
        of_object(f, of, t, &mut out)
    }
    let mut more = |of: &'static str, name: &str, calls: Vec<(&'static str, Value)>| out.push(State { of, name: name.into(), calls });
    more("clip", "disabled", vec![("edit", json!({"op": "disable", "clips": [f.a]}))]);
    more("clip", "renamed", vec![("edit", json!({"op": "rename", "clips": [f.a], "name": "renamed"}))]);
    more("clip", "label", vec![("edit", json!({"op": "label", "clips": [f.a], "value": "pink"}))]);
    more("clip", "linked", vec![("edit", json!({"op": "link", "clips": [f.a, f.x]}))]);
    more("clip", "speed", vec![("speed", json!({"op": "set", "clips": [f.a], "speed": 0.5, "keep_duration": true}))]);
    more("clip", "reverse", vec![("speed", json!({"op": "set", "clips": [f.a], "speed": 1, "reverse": true}))]);
    more("clip", "frozen", vec![("speed", json!({"op": "freeze", "clip": f.a, "at": 0.4}))]);
    more("clip", "ramp", vec![("speed", json!({"op": "points", "clip": f.a, "ripple": false, "points": [{"t": 0, "src": 0.5}, {"t": 0.5, "src": 0.7}, {"t": 1, "src": 1.6}]}))]);
    more("clip", "retime quality", vec![("speed", json!({"op": "quality", "clips": [f.a], "mode": "blend"}))]);
    more("clip", "second effect", vec![("fx", json!({"op": "add", "clips": [f.a], "type": "vignette"}))]);
    more("clip", "effect off", vec![("fx", json!({"op": "disable", "fx": f.fx}))]);
    more("clip", "tail transition", vec![("transition", json!({"op": "set", "clip": f.a, "edge": "head", "type": "dip_to_black", "dur": 0.2}))]);
    more("clip", "grade version", vec![("grade_version", json!({"op": "add", "clip": f.a, "name": "v2"}))]);
    more("clip", "grade group", vec![("grade_group", json!({"op": "add", "clips": [f.a], "name": "g"}))]);
    more("clip", "input space", vec![("grade", json!({"op": "pipeline", "clips": [f.a], "mode": "managed", "input": "slog3-sgamut3cine"}))]);
    more("clip", "look", vec![("lut", json!({"op": "look", "clips": [f.a], "lut": "builtin:teal_orange"}))]);
    more("node", "second node", vec![("grade_node", json!({"op": "add", "clip": f.a, "connect": "serial", "kind": "corrector"})), ("param_set", json!({"target": f.node, "values": {"contrast": 1.3}}))]);
    more("node", "effect node", vec![("grade_node", json!({"op": "add", "clip": f.a, "kind": "fx", "fx": "mosaic"}))]);
    more("node", "curve", vec![("grade", json!({"op": "set_curve", "clips": [f.a], "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}))]);
    more("node", "node off", vec![("grade_node", json!({"op": "set", "clip": f.a, "node": f.node, "values": {"enabled": false}}))]);
    more("node", "node label", vec![("grade_node", json!({"op": "set", "clip": f.a, "node": f.node, "values": {"label": "named"}}))]);
    more("node", "node lut", vec![("lut", json!({"op": "apply", "clips": [f.a], "lut": "builtin:teal_orange"}))]);
    more("node", "grade off", vec![("grade", json!({"op": "disable", "clips": [f.a]}))]);
    more("window", "polygon", vec![("grade_node", json!({"op": "window_add", "clip": f.a, "node": f.node, "shape": "polygon", "points": [[0.2, 0.2], [0.8, 0.2], [0.5, 0.8]]}))]);
    more("window", "window off", vec![("grade_node", json!({"op": "window_set", "window": f.window, "enabled": false}))]);
    more("window", "window inverted", vec![("grade_node", json!({"op": "window_set", "window": f.window, "invert": true}))]);
    more("window", "window named", vec![("grade_node", json!({"op": "window_set", "window": f.window, "name": "face"}))]);
    more("sound", "sound disabled", vec![("edit", json!({"op": "disable", "clips": [f.x]}))]);
    more("sound", "sound speed", vec![("speed", json!({"op": "set", "clips": [f.x], "speed": 0.5, "keep_duration": true}))]);
    more("sound", "second sound effect", vec![("fx", json!({"op": "add", "clips": [f.x], "type": "reverb"}))]);
    more("sound", "sound effect off", vec![("fx", json!({"op": "disable", "fx": f.afx}))]);
    more("sound", "sound transition", vec![("transition", json!({"op": "set", "clip": f.y, "edge": "head", "dur": 0.2}))]);
    more("audio track", "track effect", vec![("fx", json!({"op": "add", "target": "track:A1", "type": "eq"}))]);
    more("audio track", "track muted", vec![("track", json!({"op": "set", "track": "A1", "values": {"muted": true}}))]);
    more("audio track", "track solo", vec![("track", json!({"op": "set", "track": "A1", "values": {"solo": true}}))]);
    more("audio track", "track ducks", vec![("param_set", json!({"target": "track:A1", "values": {"duck_on": true, "duck_source": "A2"}}))]);
    more("audio track", "automation", vec![("param_set", json!({"target": "track:A1", "values": {"volume": {"keys": [{"t": 0, "v": -20}, {"t": 1, "v": 0}]}}}))]);
    more("video track", "track hidden", vec![("track", json!({"op": "set", "track": "V1", "values": {"muted": true}}))]);
    more("video track", "track locked", vec![("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}))]);
    more("video track", "track named", vec![("track", json!({"op": "set", "track": "V1", "values": {"name": "Main"}}))]);
    more("caption track", "caption style", vec![("subtitle", json!({"op": "style", "values": {"size": 20, "bold": true}}))]);
    more("caption track", "caption track hidden", vec![("track", json!({"op": "set", "track": "S1", "values": {"muted": true}}))]);
    more("caption", "second caption track", vec![("track", json!({"op": "add", "kind": "subtitle"})), ("subtitle", json!({"op": "add", "text": "deux", "at": 0.3, "dur": 0.5, "track": "S2"}))]);
    more("caption", "caption disabled", vec![("edit", json!({"op": "disable", "clips": [f.sub]}))]);
    more("master", "master effect", vec![("fx", json!({"op": "add", "target": "master", "type": "eq"}))]);
    more("timeline", "marks", vec![("timeline", json!({"op": "set_range", "in": 0.2, "out": 1.4}))]);
    more("timeline", "timeline grade", vec![("grade_node", json!({"op": "add", "clip": f.film, "kind": "corrector"}))]);
    more("marker", "marker off", vec![("marker", json!({"op": "set", "id": f.marker, "enabled": false}))]);
    more("marker", "marker colour", vec![("marker", json!({"op": "set", "id": f.marker, "color": "pink"}))]);
    more("marker", "marker length", vec![("marker", json!({"op": "set", "id": f.marker, "dur": 0.4}))]);
    more("media", "media marks", vec![("media_set", json!({"op": "mark", "ids": [f.shot], "in": 0.4, "out": 2.4}))]);
    more("media", "media input", vec![("color_manage", json!({"op": "input", "ids": [f.shot], "space": "slog3-sgamut3cine"}))]);
    out
}
/// A JSON of the model without what tells one object from another: ids become their order.
fn plain(v: &Value) -> Value {
    fn walk(v: &Value, ids: &mut BTreeMap<u64, u64>, key: &str) -> Value {
        match v {
            Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| !matches!(k.as_str(), "id" | "inputs" | "output" | "key_in" | "start" | "next_id" | "uuid" | "revision" | "minor" | "link" | "pos" | "key_origin")).map(|(k, x)| (k.clone(), walk(x, ids, k))).collect::<Map<_, _>>()),
            Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, ids, key)).collect()),
            Value::Number(n) if matches!(key, "group" | "sequence" | "bin") && n.is_u64() => {
                let (n, k) = (n.as_u64().unwrap(), ids.len() as u64 + 1);
                if n == 0 { json!(0) } else { json!(*ids.entry(n).or_insert(k)) }
            }
            Value::String(t) if t.starts_with("track:") => json!("track"),
            x => x.clone(),
        }
    }
    walk(v, &mut BTreeMap::new(), "")
}
/// What differs: the last names of the place, and the new value.
fn diff(a: &Value, b: &Value, at: &str, out: &mut BTreeSet<(String, String)>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
                diff(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), &format!("{at}.{k}"), out)
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() && !x.iter().chain(y).all(Value::is_number) => x.iter().zip(y).for_each(|(p, q)| diff(p, q, at, out)),
        _ if a == b => {}
        _ => {
            let names: Vec<&str> = at.split('.').collect();
            out.insert((names[names.len().saturating_sub(2)..].join("."), b.to_string()));
        }
    }
}
/// What an answer says beside what it did: its warnings and the like, without numbers.
fn said(o: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    fn walk(v: &Value, inside: bool, out: &mut BTreeSet<String>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, x)| {
                let tells = ["warnings", "warning", "notes", "note", "left", "left_out", "left_alone", "skipped", "dropped", "not_carried", "lost", "clamped", "stayed", "followed", "findings", "missing", "kept", "reset", "unsupported", "not_applied", "held"];
                walk(x, inside || tells.contains(&k.as_str()), out)
            }),
            Value::Array(a) => a.iter().for_each(|x| walk(x, inside, out)),
            x if inside => {
                out.insert(x.to_string().chars().filter(|c| !c.is_ascii_digit()).collect());
            }
            _ => {}
        }
    }
    walk(o, false, &mut out);
    out
}
/// An operation: the kinds of state it is asked about; what of the project is its source and what came out of it.
struct Op {
    name: &'static str,
    of: &'static [&'static str],
    run: fn(&Film) -> Result<(Value, Value, Value)>,
}
fn clip(app: &App, c: &str) -> Value {
    let p = app.project();
    let id: Id = c[5..].parse().unwrap();
    p.sequences.values().find_map(|s| s.clip(id)).map_or(Value::Null, |c| json!(**c))
}
fn seq(app: &App, t: &str) -> Value {
    let p = app.project();
    p.seq(t.rsplit(':').next().unwrap().parse().unwrap()).map_or(Value::Null, |s| json!(**s))
}
fn track(app: &App, t: &str, name: &str) -> Value {
    let p = app.project();
    let s = p.seq(t.rsplit(':').next().unwrap().parse().unwrap()).unwrap();
    let t = s.tracks().find(|t| s.track_label(t.id) == name).map_or(Value::Null, |t| json!(**t));
    t
}
/// The clips on a timeline that were not there before, in order.
fn fresh(app: &App, t: &str, before: &BTreeSet<Id>) -> Vec<String> {
    let p = app.project();
    let s = p.seq(t.rsplit(':').next().unwrap().parse().unwrap()).unwrap();
    s.tracks().flat_map(|t| &t.clips).filter(|c| !before.contains(&c.id)).map(|c| format!("clip:{}", c.id)).collect()
}
fn ids(app: &App) -> BTreeSet<Id> {
    app.project().sequences.values().flat_map(|s| s.tracks().flat_map(|t| t.clips.iter().map(|c| c.id)).collect::<Vec<_>>()).collect()
}
/// The source clips and what became of them on another place.
fn copied(f: &Film, clips: &[&String], run_it: impl FnOnce(&App) -> Result<Value>, t: &str) -> Result<(Value, Value, Value)> {
    let src = Value::Array(clips.iter().map(|c| clip(&f.app, c)).collect());
    let before = ids(&f.app);
    let o = run_it(&f.app)?;
    let out = Value::Array(fresh(&f.app, t, &before).iter().map(|c| clip(&f.app, c)).collect());
    Ok((src, out, o))
}
const CLIPS: &[&str] = &["clip", "node", "window", "fx"];
const ALL: &[&str] = &["clip", "node", "window", "fx", "sound", "afx", "title", "generator", "transition", "caption", "marker", "video track", "audio track", "caption track", "master", "timeline", "media", "project"];
fn round(f: &Film, o: Value, path: &Path) -> Result<(Value, Value, Value)> {
    let src = json!(*f.app.project());
    ok(&f.app, "project", json!({"op": "new", "name": "x", "discard": true}));
    let b = ok(&f.app, "project", json!({"op": "open", "path": path, "discard": true}));
    Ok((src, json!(*f.app.project()), json!([o, b])))
}
/// Out as a document and in again.
fn through(f: &Film, format: &str, ext: &str) -> Result<(Value, Value, Value)> {
    let src = seq(&f.app, &f.film);
    let path = f.dir.join(format!("doc.{ext}"));
    let o = run(&f.app, "interchange", json!({"op": "export", "path": path, "format": format, "overwrite": true}))?;
    let file = o["path"].as_str().or(o["files"][0].as_str()).map_or(path, PathBuf::from);
    let before: BTreeSet<Id> = f.app.project().sequences.keys().copied().collect();
    run(&f.app, "timeline", json!({"op": "create", "name": "in", "rate": "25", "size": [128, 72]}))?;
    let o2 = run(&f.app, "interchange", json!({"op": "import", "path": file, "kind": format}))?;
    let p = f.app.project();
    let out: Vec<Value> = p.sequences.iter().filter(|(id, s)| !before.contains(id) && (s.frame_count() > 0 || !s.markers.is_empty() || s.subs.iter().any(|t| !t.clips.is_empty()))).map(|s| json!(**s.1)).collect();
    Ok((src, Value::Array(out), json!([o, o2])))
}
fn ops() -> Vec<Op> {
    vec![
        Op { name: "edit duplicate", of: CLIPS, run: |f| copied(f, &[&f.a], |app| run(app, "edit", json!({"op": "duplicate", "clips": [f.a], "dt": 5})), &f.film) },
        Op { name: "edit duplicate sound", of: &["sound", "afx"], run: |f| copied(f, &[&f.x], |app| run(app, "edit", json!({"op": "duplicate", "clips": [f.x], "dt": 5})), &f.film) },
        Op { name: "edit duplicate title", of: &["title"], run: |f| copied(f, &[&f.title], |app| run(app, "edit", json!({"op": "duplicate", "clips": [f.title], "dt": 5})), &f.film) },
        Op { name: "edit duplicate generator", of: &["generator"], run: |f| copied(f, &[&f.grad], |app| run(app, "edit", json!({"op": "duplicate", "clips": [f.grad], "dt": 5})), &f.film) },
        Op { name: "edit duplicate caption", of: &["caption"], run: |f| copied(f, &[&f.sub], |app| run(app, "edit", json!({"op": "duplicate", "clips": [f.sub], "dt": 5})), &f.film) },
        Op { name: "edit duplicate with transition", of: &["transition"], run: |f| copied(f, &[&f.a, &f.b], |app| run(app, "edit", json!({"op": "duplicate", "clips": [f.a, f.b], "dt": 5})), &f.film) },
        Op { name: "edit copy, paste", of: CLIPS, run: |f| copied(f, &[&f.a], |app| { run(app, "edit", json!({"op": "copy", "clips": [f.a]}))?; run(app, "edit", json!({"op": "paste", "at": 8})) }, &f.film) },
        Op { name: "edit copy, paste elsewhere", of: CLIPS, run: |f| copied(f, &[&f.a], |app| { run(app, "edit", json!({"op": "copy", "clips": [f.a]}))?; run(app, "edit", json!({"op": "paste", "at": 8, "timeline": f.other})) }, &f.other) },
        Op { name: "edit copy, paste elsewhere sound", of: &["sound", "afx"], run: |f| copied(f, &[&f.x], |app| { run(app, "edit", json!({"op": "copy", "clips": [f.x]}))?; run(app, "edit", json!({"op": "paste", "at": 8, "timeline": f.other})) }, &f.other) },
        Op { name: "edit copy, paste elsewhere title", of: &["title"], run: |f| copied(f, &[&f.title], |app| { run(app, "edit", json!({"op": "copy", "clips": [f.title]}))?; run(app, "edit", json!({"op": "paste", "at": 8, "timeline": f.other})) }, &f.other) },
        Op { name: "edit copy, paste elsewhere caption", of: &["caption"], run: |f| copied(f, &[&f.sub], |app| { run(app, "edit", json!({"op": "copy", "clips": [f.sub]}))?; run(app, "edit", json!({"op": "paste", "at": 8, "timeline": f.other})) }, &f.other) },
        Op { name: "edit copy, paste elsewhere transition", of: &["transition"], run: |f| copied(f, &[&f.a, &f.b], |app| { run(app, "edit", json!({"op": "copy", "clips": [f.a, f.b]}))?; run(app, "edit", json!({"op": "paste", "at": 8, "timeline": f.other})) }, &f.other) },
        Op { name: "edit cut, paste", of: CLIPS, run: |f| copied(f, &[&f.a], |app| { run(app, "edit", json!({"op": "cut", "clips": [f.a]}))?; run(app, "edit", json!({"op": "paste", "at": 8})) }, &f.film) },
        Op { name: "edit paste_attributes", of: CLIPS, run: |f| { let src = clip(&f.app, &f.a); run(&f.app, "edit", json!({"op": "copy", "clips": [f.a]}))?; let o = run(&f.app, "edit", json!({"op": "paste_attributes", "clips": [f.b]}))?; Ok((src, clip(&f.app, &f.b), o)) } },
        Op { name: "edit paste_attributes sound", of: &["sound", "afx"], run: |f| { let src = clip(&f.app, &f.x); run(&f.app, "edit", json!({"op": "copy", "clips": [f.x]}))?; let o = run(&f.app, "edit", json!({"op": "paste_attributes", "clips": [f.y]}))?; Ok((src, clip(&f.app, &f.y), o)) } },
        Op { name: "edit move up and back", of: CLIPS, run: |f| { let src = clip(&f.app, &f.a); let o = run(&f.app, "edit", json!({"op": "move", "clips": [f.a], "dt": 4, "dtrack": 3}))?; Ok((src, clip(&f.app, &f.a), o)) } },
        Op { name: "edit split, right half", of: CLIPS, run: |f| copied(f, &[&f.a], |app| run(app, "edit", json!({"op": "split", "at": 0.4, "clips": [f.a]})), &f.film) },
        Op { name: "edit split sound, right half", of: &["sound", "afx"], run: |f| copied(f, &[&f.x], |app| run(app, "edit", json!({"op": "split", "at": 0.4, "clips": [f.x]})), &f.film) },
        Op { name: "edit split, join", of: CLIPS, run: |f| { let src = clip(&f.app, &f.a); run(&f.app, "edit", json!({"op": "split", "at": 0.4, "clips": [f.a]}))?; let o = run(&f.app, "edit", json!({"op": "join", "clips": [f.a]}))?; Ok((src, clip(&f.app, &f.a), o)) } },
        Op { name: "edit swap", of: CLIPS, run: |f| { let src = clip(&f.app, &f.a); let o = run(&f.app, "edit", json!({"op": "swap", "clips": [f.a, f.b]}))?; Ok((src, clip(&f.app, &f.a), o)) } },
        Op { name: "edit freeze", of: CLIPS, run: |f| copied(f, &[&f.a], |app| run(app, "edit", json!({"op": "freeze", "clips": [f.a], "at": 0.4, "dur": 0.4})), &f.film) },
        Op { name: "timeline duplicate", of: ALL, run: |f| { let src = seq(&f.app, &f.film); let o = run(&f.app, "timeline", json!({"op": "duplicate", "timeline": f.film}))?; let t = format!("timeline:{}", f.app.project().sequences.keys().max().unwrap()); let t = o["timeline"].as_str().map_or(t, String::from); Ok((src, seq(&f.app, &t), o)) } },
        Op { name: "track duplicate V1", of: &["clip", "node", "window", "fx", "video track", "transition"], run: |f| { let src = track(&f.app, &f.film, "V1"); let o = run(&f.app, "track", json!({"op": "duplicate", "track": "V1"}))?; Ok((src, track(&f.app, &f.film, "V2"), o)) } },
        Op { name: "track duplicate A1", of: &["sound", "afx", "audio track"], run: |f| { let src = track(&f.app, &f.film, "A1"); let o = run(&f.app, "track", json!({"op": "duplicate", "track": "A1"}))?; Ok((src, track(&f.app, &f.film, "A2"), o)) } },
        Op { name: "track duplicate S1", of: &["caption", "caption track"], run: |f| { let src = track(&f.app, &f.film, "S1"); let o = run(&f.app, "track", json!({"op": "duplicate", "track": "S1"}))?; Ok((src, track(&f.app, &f.film, "S2"), o)) } },
        Op { name: "compound create", of: &["clip", "node", "window", "fx", "sound", "afx", "title", "generator", "transition", "video track", "audio track", "marker", "caption", "caption track"], run: |f| {
            let src = seq(&f.app, &f.film);
            let o = run(&f.app, "compound", json!({"op": "create", "clips": [f.a, f.b, f.x, f.y, f.title, f.grad], "name": "c"}))?;
            let t = format!("timeline:{}", f.app.project().sequences.values().find(|s| s.name == "c").map_or(0, |s| s.id));
            Ok((src, json!([seq(&f.app, &t), seq(&f.app, &f.film)]), o))
        } },
        Op { name: "compound create, decompose", of: &["clip", "node", "window", "fx", "sound", "afx", "title", "generator", "transition", "video track", "audio track"], run: |f| {
            let src = seq(&f.app, &f.film);
            let o = run(&f.app, "compound", json!({"op": "create", "clips": [f.a, f.b, f.x, f.y, f.title, f.grad], "name": "c"}))?;
            let p = f.app.project();
            let c = p.active().unwrap().tracks().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Compound).map(|c| format!("clip:{}", c.id)).unwrap();
            let o2 = run(&f.app, "compound", json!({"op": "decompose", "clip": c}))?;
            Ok((src, seq(&f.app, &f.film), json!([o, o2])))
        } },
        Op { name: "grade copy, apply", of: &["node", "window"], run: |f| { let src = clip(&f.app, &f.a)["grade"].clone(); run(&f.app, "grade", json!({"op": "copy", "clip": f.a}))?; let o = run(&f.app, "grade", json!({"op": "apply", "clips": [f.b]}))?; Ok((src, clip(&f.app, &f.b)["grade"].clone(), o)) } },
        Op { name: "grade copy, apply elsewhere", of: &["node", "window"], run: |f| { let src = clip(&f.app, &f.a)["grade"].clone(); run(&f.app, "grade", json!({"op": "copy", "clip": f.a}))?; let o = run(&f.app, "grade", json!({"op": "apply", "clips": [f.far], "timeline": f.other}))?; Ok((src, clip(&f.app, &f.far)["grade"].clone(), o)) } },
        Op { name: "grade copy, apply (clip states)", of: &["clip"], run: |f| { let src = clip(&f.app, &f.a)["grade"].clone(); run(&f.app, "grade", json!({"op": "copy", "clip": f.a}))?; let o = run(&f.app, "grade", json!({"op": "apply", "clips": [f.b]}))?; Ok((src, clip(&f.app, &f.b)["grade"].clone(), o)) } },
        Op { name: "grade save, load", of: &["node", "window", "clip"], run: |f| { let src = clip(&f.app, &f.a)["grade"].clone(); let o = run(&f.app, "grade", json!({"op": "save", "clip": f.a, "name": "g"}))?; let o2 = run(&f.app, "grade", json!({"op": "load", "clips": [f.b], "path": o["path"]}))?; Ok((src, clip(&f.app, &f.b)["grade"].clone(), json!([o, o2]))) } },
        Op { name: "still grab, apply", of: &["node", "window", "clip"], run: |f| { let src = clip(&f.app, &f.a)["grade"].clone(); let o = run(&f.app, "still", json!({"op": "grab", "clip": f.a, "name": "s"}))?; let s = f.app.project().stills.last().map(|s| format!("still:{}", s.id)).unwrap(); let o2 = run(&f.app, "still", json!({"op": "apply", "id": s, "clips": [f.b]}))?; Ok((src, clip(&f.app, &f.b)["grade"].clone(), json!([o, o2]))) } },
        Op { name: "grade_version add, select", of: &["node", "window"], run: |f| { let src = clip(&f.app, &f.a)["grade"].clone(); let o = run(&f.app, "grade_version", json!({"op": "add", "clip": f.a, "name": "v"}))?; Ok((src, clip(&f.app, &f.a)["grade"].clone(), o)) } },
        Op { name: "grade_node copy_to", of: &["node", "window"], run: |f| { let src = clip(&f.app, &f.a)["grade"]["nodes"][0].clone(); let o = run(&f.app, "grade_node", json!({"op": "copy_to", "from": f.node, "targets": [f.b.replace("clip:", "node:") + "/1"]}))?; Ok((src, clip(&f.app, &f.b)["grade"].clone(), o)) } },
        Op { name: "grade_node duplicate", of: &["node", "window"], run: |f| { let src = clip(&f.app, &f.a)["grade"]["nodes"][0].clone(); let o = run(&f.app, "grade_node", json!({"op": "duplicate", "node": f.node}))?; let g = clip(&f.app, &f.a)["grade"]["nodes"].clone(); Ok((src, g.as_array().and_then(|a| a.last()).cloned().unwrap_or_default(), o)) } },
        Op { name: "fx copy", of: &["fx"], run: |f| { let src = clip(&f.app, &f.a)["fx"].clone(); let o = run(&f.app, "fx", json!({"op": "copy", "fx": f.fx, "target": f.b}))?; Ok((src, clip(&f.app, &f.b)["fx"].clone(), o)) } },
        Op { name: "fx copy sound", of: &["afx"], run: |f| { let src = clip(&f.app, &f.x)["afx"].clone(); let o = run(&f.app, "fx", json!({"op": "copy", "fx": f.afx, "target": "track:A2"}))?; Ok((src, track(&f.app, &f.film, "A2")["afx"].clone(), o)) } },
        Op { name: "media_set duplicate", of: &["media"], run: |f| { let id: Id = f.shot[6..].parse().unwrap(); let src = json!(*f.app.project().media[&id].clone()); let before: BTreeSet<Id> = f.app.project().media.keys().copied().collect(); let o = run(&f.app, "media_set", json!({"op": "duplicate", "ids": [f.shot]}))?; let p = f.app.project(); let out = p.media.iter().find(|m| !before.contains(m.0)).map_or(Value::Null, |m| json!(**m.1)); Ok((src, out, o)) } },
        Op { name: "timeline from_media", of: &["media"], run: |f| { let id: Id = f.shot[6..].parse().unwrap(); let src = json!(*f.app.project().media[&id].clone()); let o = run(&f.app, "timeline", json!({"op": "from_media", "media": [f.shot], "name": "fm"}))?; let t = format!("timeline:{}", f.app.project().active_sequence); Ok((src, seq(&f.app, &t), o)) } },
        Op { name: "place", of: &["media"], run: |f| { let id: Id = f.shot[6..].parse().unwrap(); let src = json!(*f.app.project().media[&id].clone()); copied(f, &[], |app| run(app, "place", json!({"source": {"media": f.shot}, "mode": "overwrite", "at": 9, "track": "V4"})), &f.film).map(|(_, a, b)| (src, a, b)) } },
        Op { name: "place replace", of: CLIPS, run: |f| { let src = clip(&f.app, &f.a); let before = ids(&f.app); let o = run(&f.app, "place", json!({"source": {"media": f.shot, "in": 3}, "mode": "replace", "at": 0.5, "track": "V1"}))?; let c = fresh(&f.app, &f.film, &before).first().cloned().unwrap_or(f.a.clone()); Ok((src, clip(&f.app, &c), o)) } },
        Op { name: "project save, open", of: ALL, run: |f| { let path = f.dir.join("p.pounce"); let o = run(&f.app, "project", json!({"op": "save_as", "path": path, "overwrite": true}))?; round(f, o, &path) } },
        Op { name: "project save_copy, open", of: ALL, run: |f| { let path = f.dir.join("c.pounce"); let o = run(&f.app, "project", json!({"op": "save_copy", "path": path, "overwrite": true}))?; round(f, o, &path) } },
        Op { name: "project archive, open", of: &["media", "project", "timeline", "marker", "video track"], run: |f| { let path = f.dir.join("arch"); let _ = std::fs::remove_dir_all(&path); std::fs::create_dir_all(&path).unwrap(); let o = run(&f.app, "project", json!({"op": "archive", "path": path.join("z.pounce")}))?; let file = o["path"].as_str().map(PathBuf::from).unwrap_or(path.join("z.pounce")); let file = if file.is_dir() { std::fs::read_dir(&file)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "pounce")).unwrap_or(file) } else { file }; round(f, o, &file) } },
        Op { name: "otio", of: ALL, run: |f| through(f, "otio", "otio") },
        Op { name: "xmeml", of: ALL, run: |f| through(f, "xmeml", "xml") },
        Op { name: "fcpxml", of: ALL, run: |f| through(f, "fcpxml", "fcpxml") },
        Op { name: "edl", of: ALL, run: |f| through(f, "edl", "edl") },
        Op { name: "srt", of: &["caption", "caption track", "timeline"], run: |f| through(f, "srt", "srt") },
        Op { name: "ass", of: &["caption", "caption track", "timeline"], run: |f| through(f, "ass", "ass") },
        Op { name: "vtt", of: &["caption", "caption track", "timeline"], run: |f| through(f, "vtt", "vtt") },
        Op { name: "ttml", of: &["caption", "caption track", "timeline"], run: |f| through(f, "ttml", "ttml") },
        Op { name: "subtitle export_srt, import_srt", of: &["caption", "caption track", "timeline"], run: |f| { let src = seq(&f.app, &f.film)["subs"].clone(); let path = f.dir.join("s.srt"); let o = run(&f.app, "subtitle", json!({"op": "export_srt", "path": path, "overwrite": true}))?; run(&f.app, "timeline", json!({"op": "create", "name": "in", "rate": "25"}))?; let o2 = run(&f.app, "subtitle", json!({"op": "import_srt", "path": path}))?; let t = format!("timeline:{}", f.app.project().active_sequence); Ok((src, seq(&f.app, &t)["subs"].clone(), json!([o, o2]))) } },
        Op { name: "marker_edl", of: &["marker", "timeline"], run: |f| through(f, "marker_edl", "edl") },
        Op { name: "timeline larger", of: ALL, run: |f| { let src = seq(&f.app, &f.film); let o = run(&f.app, "param_set", json!({"target": f.film, "values": {"size": [256, 144]}}))?; Ok((src, seq(&f.app, &f.film), o)) } },
        Op { name: "timeline of another shape", of: ALL, run: |f| { let src = seq(&f.app, &f.film); let o = run(&f.app, "param_set", json!({"target": f.film, "values": {"size": [72, 128]}}))?; Ok((src, seq(&f.app, &f.film), o)) } },
        Op { name: "timeline of another rate", of: ALL, run: |f| { let src = seq(&f.app, &f.film); let o = run(&f.app, "param_set", json!({"target": f.film, "values": {"rate": "50"}}))?; Ok((src, seq(&f.app, &f.film), o)) } },
        Op { name: "speed set", of: CLIPS, run: |f| { let src = clip(&f.app, &f.a); let o = run(&f.app, "speed", json!({"op": "set", "clips": [f.a], "speed": 2}))?; Ok((src, clip(&f.app, &f.a), o)) } },
        Op { name: "trim set_source", of: CLIPS, run: |f| { let src = clip(&f.app, &f.a); let o = run(&f.app, "trim", json!({"op": "set_source", "clip": f.a, "in": 1, "out": 1.8}))?; Ok((src, clip(&f.app, &f.a), o)) } },
    ]
}
/// What a state did to the source and what the operation made of it.
enum Found {
    Lost,
    /// Something else came out, or it could not be set.
    Other,
}
fn matrix(f: &Film, ops: &[Op], states: &[State]) -> (usize, Vec<(String, String, Found)>) {
    let app = &f.app;
    let mut base = BTreeMap::new();
    for op in ops {
        app.engine.doc.reset((*f.base).clone());
        match (op.run)(f) {
            Ok(x) => drop(base.insert(op.name, x)),
            Err(e) => panic!("{}: {e:#}", op.name),
        }
    }
    let (mut n, mut out) = (0, vec![]);
    for (k, st) in states.iter().enumerate() {
        app.engine.doc.reset((*f.base).clone());
        if st.calls.iter().any(|(t, a)| run(app, t, a.clone()).is_err()) {
            out.push(("(not set)".into(), format!("{}: {}", st.of, st.name), Found::Other));
            continue;
        }
        let set = app.project();
        // a document is long in the making: of the many controls of a node every third
        let some = |o: &Op| !(st.of == "node" && k % 3 != 0 && ["edl", "fcpxml", "xmeml", "otio"].contains(&o.name));
        for op in ops.iter().filter(|o| o.of.contains(&st.of) && some(o)) {
            app.engine.doc.reset((*set).clone());
            let Some((s0, r0, o0)) = base.get(op.name) else { continue };
            let (s1, r1, o1) = match (op.run)(f) {
                Ok(x) => x,
                // refused is said
                Err(_) => continue,
            };
            let (mut ds, mut dr) = (BTreeSet::new(), BTreeSet::new());
            diff(&plain(s0), &plain(&s1), "", &mut ds);
            diff(&plain(r0), &plain(&r1), "", &mut dr);
            if ds.is_empty() {
                continue;
            }
            n += 1;
            if said(&o1).difference(&said(o0)).next().is_some() {
                continue;
            }
            // the whole kind is not carried, and that is said of what is there already
            let words: &[&str] = match st.of {
                "node" | "window" => &["grade", "grading"],
                "fx" => &["effect"],
                "afx" => &["effect", "processing"],
                "generator" => &["generator"],
                "title" => &["title"],
                "caption" | "caption track" => &["subtitle", "caption"],
                "transition" => &["transition"],
                "marker" => &["marker"],
                "timeline" if st.name.contains("mark") => &["in and out"],
                "timeline" => &["timeline grade"],
                _ => &[],
            };
            if dr.is_empty() && said(&o1).iter().any(|t| words.iter().any(|w| t.to_lowercase().contains(w))) {
                continue;
            }
            if dr.is_empty() {
                out.push((op.name.into(), format!("{}: {}", st.of, st.name), Found::Lost));
            } else if ds.iter().any(|x| !dr.contains(x)) {
                out.push((op.name.into(), format!("{}: {}", st.of, st.name), Found::Other));
            }
        }
    }
    (n, out)
}
/// What is lost and is not said, on purpose.
fn kept(op: &str, st: &str) -> bool {
    let (of, name) = st.split_once(": ").unwrap_or(("", st));
    let captions = ["srt", "ass", "vtt", "ttml", "subtitle export_srt, import_srt"].contains(&op);
    let document = captions || ["edl", "fcpxml", "xmeml", "marker_edl", "otio"].contains(&op);
    let any = |l: &[&str]| l.contains(&name);
    // a document is of what lies on the timeline
    document && of == "timeline" && any(&["timeline.name", "timeline.size", "timeline.pixel_aspect", "timeline.sample_rate", "timeline.enabled", "timeline.decompose", "timeline.position_lock", "timeline.ripple_markers"])
        // what a delivery of it aims at; scaling where the shapes are the same (else it is spelled out on the clips: size, settings)
        || document && of == "timeline" && any(&["timeline.peak_nits", "timeline.loudness_lufs", "timeline.true_peak", "timeline.scaling"])
        // what it is to Pounce: an album, one of both eyes, one of everything around (what its clips have of that is said of them)
        || document && of == "timeline" && any(&["timeline.album", "timeline.stereo", "timeline.sphere"])
        || (captions || op == "marker_edl") && of == "timeline" && (any(&["marks", "timeline grade", "timeline.note", "timeline.mode"]) || name.starts_with("output_sizing."))
        // how Pounce shows it
        || captions && any(&["clip.name", "clip.label", "clip.note", "clip.keys_go", "track.name", "track.label", "track.locked", "track.position_lock", "track.solo", "track.sync_lock", "track.target", "track.auto_select", "track.height"])
        || document && of == "caption" && name == "clip.name"
        // nothing to be seen of it: a fade's curve without a fade, a shadow and a stroke that are not there, scaling where the shapes are the same
        || name.contains("fade_curve") || name.contains("fade_in_curve") || name.contains("fade_out_curve")
        || document && any(&["title.stroke_color", "title.shadow_offset", "title.shadow_blur", "title.shadow_color", "clip_video.fit"])
        // said of what is there already (effects, grades)
        || document && any(&["second effect", "effect off", "second sound effect", "sound effect off", "look"])
        // of a node that changes nothing, as that of the matrix: the list has what is seen of a grade, as a CDL (of one that changes something it is said)
        || op == "edl" && (of == "window" || of == "node" && any(&["node_object.lut_mix", "node_object.label", "node_object.label_color", "node_object.enabled", "node label", "node off", "grade off"]))
        // of the media, which is the same
        || ["place", "timeline from_media"].contains(&op) && of == "media"
        // in the diff of the same clip
        || op == "place replace" && any(&["clip.color_space", "clip.range", "clip.name", "renamed", "clip.reverse", "reverse", "speed", "clip.freeze", "frozen", "ramp"])
        || op == "speed set" && any(&["clip.reverse", "reverse"])
        // no attributes, and no parts of a grade
        || op.starts_with("edit paste_attributes") && any(&["clip.name", "clip.enabled", "clip.label", "clip.note", "clip.keys_go", "clip.retime", "clip.flow_range", "clip.flow_quality", "clip.preserve_pitch", "disabled", "renamed", "label", "retime quality", "sound disabled", "grade group"])
        || op == "grade_node copy_to" && any(&["node_object.label", "node_object.label_color", "node_object.enabled", "node off", "node label", "grade off"])
        || op == "timeline duplicate" && name == "timeline.name"
}
#[test]
fn what_is_made_of_something_has_all_of_it() {
    let f = film("matrix");
    let all = states(&f);
    let (n, found) = matrix(&f, &ops(), &all);
    let lost: Vec<String> = found.iter().filter(|(op, st, x)| matches!(x, Found::Lost) && !kept(op, st)).map(|(op, st, _)| format!("{op}: {st}")).collect();
    assert!(lost.is_empty(), "{} of {n} lost, and nothing is said: {lost:#?}", lost.len());
    let unset = found.iter().filter(|x| x.0 == "(not set)").count();
    assert!(all.len() > 450 && n > 5000 && unset < 20, "{} states, {n} looked at, {unset} could not be set", all.len());
}
