//! Gate V-6, run 10 (target/scratch/review10-agent/agent-use-10.md): values of parameters with keys (U2), a LUT that changes on disk (U5), sizes, locked tracks,
//! keys that land on keys, times of subtitles (U6).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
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
/// Everything that is wrong at once, so that one run shows all of it.
#[derive(Default)]
struct Wrong(Vec<String>);
impl Wrong {
    fn no(&mut self, app: &App, tool: &str, a: Value, words: &[&str]) {
        let (rev, p) = (app.engine.doc.revision(), app.project());
        match run(app, tool, a.clone()) {
            Ok(o) => {
                self.0.push(format!("{tool} {a} was done: {}", o.to_string().chars().take(220).collect::<String>()));
                // what was done wrongly is not in the way of the next
                if app.project() != p {
                    app.engine.doc.undo();
                }
            }
            Err(e) => {
                let e = format!("{e:#}");
                self.0.extend(words.iter().filter(|w| !e.contains(**w)).map(|w| format!("{tool} {a}: no '{w}' in: {e}")));
                if app.engine.doc.revision() != rev {
                    self.0.push(format!("{tool} {a}: refused, and something changed"))
                }
            }
        }
    }
    fn check(&mut self, what: bool, text: &str) {
        if !what {
            self.0.push(text.into())
        }
    }
    fn end(self) {
        assert!(self.0.is_empty(), "{}: {:#?}", self.0.len(), self.0)
    }
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-use10-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn put(d: &Path, n: &str, s: &[u8]) -> PathBuf {
    let f = d.join(n);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, s).unwrap();
    f
}
/// 48 kHz stereo, a tone.
fn wav(d: &Path, n: &str, secs: usize) -> PathBuf {
    let pcm: Vec<u8> = (0..48000 * secs).flat_map(|i| { let x = ((i as f32 * 0.05).sin() * 9000.0) as i16; [x, x] }).flat_map(i16::to_le_bytes).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + pcm.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    put(d, n, &b)
}
fn png(d: &Path, n: &str) -> PathBuf {
    let mut i = pn_media::Image { w: 64, h: 36, px: vec![[0.2, 0.4, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() };
    (0..36).for_each(|y| (0..32).for_each(|x| i.px[y * 64 + x] = [0.8, 0.3, 0.1, 1.0]));
    put(d, n, &pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap())
}
/// A still and its length on V1, a tone on A1, a title on V2, a generator on V3, a subtitle; what is linked is the still and the tone.
struct Film {
    seq: Id,
    app: Arc<App>,
    dir: PathBuf,
    v: String,
    s: String,
    title: String,
    solid: String,
    sub: String,
    _home: Home,
}
impl Film {
    fn seq(&self) -> Id {
        self.seq
    }
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn film(n: &str) -> Film {
    let _home = Home::new();
    let dir = dir(n);
    let (tone, still) = (wav(&dir, "in/tone.wav", 4), png(&dir, "in/still.png"));
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "film", "rate": "25", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72], "video_tracks": 3, "audio_tracks": 2}));
    let m = ok(&app, "media_import", json!({"paths": [tone, still]}));
    let of = |x: &str| m["imported"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().contains(x)).unwrap()["id"].as_str().unwrap().to_string();
    let v = ok(&app, "place", json!({"source": {"media": of("still"), "duration": 4}, "mode": "overwrite", "at": 0, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let s = ok(&app, "place", json!({"source": {"media": of("tone")}, "mode": "overwrite", "at": 0, "audio_track": "A1"}))["audio"][0].as_str().unwrap().to_string();
    let title = ok(&app, "title", json!({"op": "add", "text": "t", "at": 1, "dur": 2, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    let solid = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 2}, "mode": "overwrite", "at": 1, "track": "V3"}))["video"][0].as_str().unwrap().to_string();
    let sub = ok(&app, "subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 2}))["clip"].as_str().unwrap_or("").to_string();
    let seq = app.project().active_sequence;
    Film { seq, app, dir, v, s, title, solid, sub, _home }
}
// ------------------------------------------------------------------ U2
/// The keys of a parameter: (seconds, value, interp, off).
type Keys = Vec<(f64, Vec<f64>, String, bool)>;
fn keys(app: &App, target: &str, param: &str) -> Keys {
    let o = ok(app, "keyframe", json!({"op": "list", "target": target, "param": param}));
    let list = o["value"]["keys"].as_array().cloned().unwrap_or_else(|| panic!("{o}"));
    let nums = |v: &Value| v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| v.as_f64().into_iter().collect());
    list.iter().map(|k| (k["t"].as_f64().unwrap_or(f64::NAN), nums(&k["v"]), k["interp"].as_str().unwrap_or("linear").to_string(), k["enabled"] == false)).collect()
}
/// Three keys of all kinds: what is in between and one that is off.
fn animate(app: &App, target: &str, param: &str, v: [Value; 3]) {
    let [a, b, c] = v;
    ok(app, "param_set", json!({"target": target, "values": {param: {"keys": [
        {"t": 0.0, "v": a, "interp": "bezier", "ease": [0.1, 0.2, 0.3, 0.9]}, {"t": 1.0, "v": b, "interp": "hold"}, {"t": 1.5, "v": c, "enabled": false}]}}}));
}
/// The first node of the still's grade.
fn node(f: &Film) -> String {
    let id = f.v.trim_start_matches("clip:");
    ok(&f.app, "param_set", json!({"target": format!("node:{id}/1"), "values": {"exposure": 0.1}}));
    let n = f.app.project().active().unwrap().clip(id.parse().unwrap()).unwrap().grade.as_ref().unwrap().nodes[0].id;
    format!("node:{id}/{n}")
}
/// An object with a parameter that can have keys, of every kind.
fn animated(f: &Film) -> Vec<(String, &'static str, [Value; 3])> {
    let app = &f.app;
    let node = node(f);
    let w = ok(app, "grade_node", json!({"op": "window_add", "clip": f.v, "node": node, "shape": "circle"}))["result"]["window"].as_str().map(str::to_string);
    let w = w.unwrap_or_else(|| format!("window:{}", f.app.project().active().unwrap().clip(f.v[5..].parse().unwrap()).unwrap().grade.as_ref().unwrap().nodes[0].windows[0].id));
    let fx = ok(app, "fx", json!({"op": "add", "clips": [f.v], "type": "gaussian_blur"}))["effects"][0].as_str().map(str::to_string);
    let fx = fx.unwrap_or_else(|| format!("fx:{}", f.app.project().active().unwrap().clip(f.v[5..].parse().unwrap()).unwrap().fx[0].id));
    let blur = pn_model::schemas::video_fx("gaussian_blur").unwrap().defs[0].id;
    let three = |a: f64, b: f64, c: f64| [json!(a), json!(b), json!(c)];
    vec![
        (f.s.clone(), "volume", three(-20.0, 0.0, -10.0)),
        (f.v.clone(), "opacity", three(20.0, 60.0, 40.0)),
        (f.v.clone(), "position", [json!([0, 0]), json!([10, 20]), json!([5, -5])]),
        (f.v.clone(), "zoom", [json!([1, 1]), json!([1.5, 1.25]), json!([2, 2])]),
        (node, "exposure", three(-1.0, 0.5, 1.0)),
        (w, "rotation", three(10.0, 20.0, 30.0)),
        (fx, blur, three(4.0, 8.0, 12.0)),
        (f.title.replace("clip:", "title:"), "size", three(40.0, 80.0, 60.0)),
        ("track:A1".into(), "volume", three(-6.0, -3.0, -9.0)),
        ("master".into(), "volume", three(-6.0, -3.0, -9.0)),
        ("track:A1".into(), "pan", three(-30.0, 30.0, 0.0)),
    ]
}
fn exposure(f: &Film) -> (String, Keys) {
    let node = node(f);
    animate(&f.app, &node, "exposure", [json!(-1), json!(0.5), json!(1)]);
    let k = keys(&f.app, &node, "exposure");
    (node, k)
}
/// Commands that find values by themselves do not take keys away unless it is said.
#[test]
fn u2_found_values_do_not_take_keys_away() {
    let f = film("found");
    let app = &f.app;
    let mut bad = Wrong::default();
    let (node, was) = exposure(&f);
    let id = &f.v[5..];
    let n = node.clone();
    animate(app, &n, "gain", [json!([1, 1, 1, 1]), json!([1.1, 1, 1, 1]), json!([1, 1, 1.1, 1])]);
    let cdl = put(&f.dir, "in/a.cdl", br#"<?xml version="1.0"?><ColorDecisionList xmlns="urn:ASC:CDL:v1.01"><ColorDecision><ColorCorrection id="still"><SOPNode><Slope>1.1 1 1</Slope><Offset>0 0 0</Offset><Power>1 1 1</Power></SOPNode><SatNode><Saturation>1</Saturation></SatNode></ColorCorrection></ColorDecision></ColorDecisionList>"#);
    for (tool, a, param) in [
        ("grade", json!({"op": "auto", "clip": f.v}), "exposure"),
        ("grade", json!({"op": "match", "clips": [f.v], "reference": f.solid}), "exposure"),
        ("grade", json!({"op": "cdl_set", "clip": f.v, "slope": [1.2, 1, 1]}), "gain"),
        ("grade", json!({"op": "cdl_import", "clip": f.v, "path": cdl}), "gain"),
    ] {
        let words = [param, &n, "3 keys", "t 0, 1, 1.5 s", "by a value", "force=true", "nothing was"];
        bad.no(app, tool, a.clone(), &words);
        let mut dry = a.clone();
        dry["dry_run"] = json!(true);
        bad.no(app, tool, dry, &words);
        bad.no(app, "batch", json!({"ops": [{"tool": tool, "args": a}]}), &words);
        bad.check(keys(app, &node, "exposure") == was, "they are there");
        // said so
        let o = ok(app, "batch", json!({"ops": [{"tool": tool, "args": a}], "force": true}));
        bad.check(o.to_string().contains(&format!("3 keys of {param} of {n}")), &format!("{a}: {o}"));
        let gone = !pn_model::Project::clone(&app.project()).active().unwrap().clip(id.parse().unwrap()).unwrap().grade.as_ref().unwrap().nodes[0].params.animated(param);
        bad.check(gone, &format!("{a}: done"));
        app.engine.doc.undo();
        // and it is of that batch only
        bad.no(app, tool, a.clone(), &words[..3]);
        // a person sees what they do
        let p = run_as(app, "person", tool, a.clone());
        bad.check(p.is_ok(), &format!("{a}: a person: {p:?}"));
        if p.is_ok() {
            app.engine.doc.undo();
        }
    }
    // without keys it is as it was
    for p in ["exposure", "gain"] {
        ok(app, "keyframe", json!({"op": "clear", "target": n, "param": p}));
    }
    for (tool, a) in [("grade", json!({"op": "auto", "clip": f.v})), ("grade", json!({"op": "cdl_set", "clip": f.v, "slope": [1.2, 1, 1]}))] {
        let o = ok(app, tool, a);
        bad.check(!o.to_string().contains("keys of"), &format!("{o}"));
    }
    // keys of what is not touched are nothing to ask about
    animate(app, &f.v, "opacity", [json!(10), json!(20), json!(30)]);
    ok(app, "grade", json!({"op": "auto", "clip": f.v}));
    // the main fader: all keys by one amount, its limiter's ceiling is not in the way unless it is needed
    animate(app, "master", "volume", [json!(-6), json!(-3), json!(-9)]);
    ok(app, "audio_process", json!({"op": "normalize", "target": "master", "mode": "lufs", "level": -23}));
    bad.check(keys(app, "master", "volume").len() == 3, "the main fader keeps its keys");
    animate(app, "master", "lim_ceiling", [json!(-2), json!(-3), json!(-4)]);
    bad.no(app, "audio_process", json!({"op": "normalize", "target": "master", "mode": "lufs", "level": -8, "max_true_peak": -14}), &["lim_ceiling", "master", "3 keys"]);
    bad.end()
}
/// Reframing makes keys of its own: those that are there are asked about, also its own, and also where it would put one at the same time.
#[test]
fn u2_reframing_asks_before_it_takes_keys() {
    let f = film("reframe");
    let app = &f.app;
    // a moving picture
    let shots: Vec<PathBuf> = (1..=48)
        .map(|i| {
            // a bright thing that goes from the left to the right
            let mut p = pn_media::Image { w: 128, h: 72, px: vec![[0.1, 0.1, 0.1, 1.0]; 128 * 72], color_space: "srgb".into() };
            let x = 4 + i * 2;
            (20..50).for_each(|y| (x..x + 20).for_each(|x| p.px[y * 128 + x] = if (x / 3 + y / 3) % 2 == 0 { [1.0, 0.8, 0.2, 1.0] } else { [0.9, 0.1, 0.1, 1.0] }));
            put(&f.dir, &format!("in/shot/s.{i:04}.png"), &pn_media::encode_image(&p, pn_media::ImageFormat::Png8, 1.0).unwrap())
        })
        .collect();
    let m = ok(app, "media_import", json!({"paths": [shots[0].parent().unwrap()], "as_sequence": true}));
    let m = m["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{m}")).to_string();
    ok(app, "timeline", json!({"op": "create", "name": "two", "rate": "25", "size": [72, 128]}));
    let v = ok(app, "place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let a = json!({"op": "reframe", "clips": [v]});
    // nothing to ask about
    ok(app, "stabilize", a.clone());
    let set = |app: &App| -> Vec<&str> { ["position", "zoom"].into_iter().filter(|p| app.project().active().unwrap().clip(v[5..].parse().unwrap()).unwrap().video.animated(p)).collect() };
    for p in set(app) {
        ok(app, "keyframe", json!({"op": "clear", "target": v, "param": p}));
    }
    let mut bad = Wrong::default();
    for keys in [json!([{"t": 0, "v": [0, 0]}, {"t": 1, "v": [9, 0]}]), json!([{"t": 0, "v": [0, 0]}])] {
        ok(app, "param_set", json!({"target": v, "values": {"position": {"keys": keys}}}));
        bad.no(app, "stabilize", a.clone(), &["position", &v, "key", "by other keys", "force=true", "nothing was"]);
        bad.no(app, "batch", json!({"ops": [{"tool": "stabilize", "args": a}]}), &["position", &v, "key"]);
    }
    let o = ok(app, "batch", json!({"ops": [{"tool": "stabilize", "args": a}], "force": true}));
    bad.check(o.to_string().contains("1 key of position of"), &format!("{o}"));
    let n = app.project().active().unwrap().clip(v[5..].parse().unwrap()).unwrap().video.keys("position").map_or(0, |k| k.len());
    bad.check(n > 1, &format!("{n} keys: what is to be seen here is that keys take the place of keys"));
    app.engine.doc.undo();
    let p = run_as(app, "person", "stabilize", a.clone());
    bad.check(p.is_ok(), &format!("a person: {p:?}"));
    bad.end()
}
/// A value that is given for the whole of a parameter with keys is what it is told to be, and it is said that the keys went.
#[test]
fn u2_keys_that_go_are_said() {
    let f = film("given");
    let app = &f.app;
    let mut bad = Wrong::default();
    let all = animated(&f);
    for (target, param, v) in &all {
        animate(app, target, param, v.clone());
        let o = ok(app, "param_set", json!({"target": target, "values": {*param: v[1]}}));
        let of = target.trim_start_matches("track:");
        bad.check(o["warnings"].to_string().contains(&format!("3 keys of {param} of")) && o["warnings"].to_string().contains(of), &format!("param_set {target} {param}: {o}"));
        bad.check(o["warnings"].to_string().contains("add"), "what changes all of them");
        app.engine.doc.undo();
        // meant: null, keys, other values, other keys, at
        for a in [
            json!({"target": target, "values": {*param: null}}),
            json!({"target": target, "values": {*param: {"keys": [{"t": 0, "v": v[0]}]}}}),
            json!({"target": target, "values": {*param: {"add": 0.01}}}),
        ] {
            let o = ok(app, "param_set", a.clone());
            bad.check(!o["warnings"].to_string().contains("keys of"), &format!("{a}: {o}"));
            app.engine.doc.undo();
        }
        let o = ok(app, "keyframe", json!({"op": "clear", "target": target, "param": param}));
        bad.check(!o["warnings"].to_string().contains("keys of"), &format!("cleared: {o}"));
        app.engine.doc.undo();
        let o = run_as(app, "person", "param_set", json!({"target": target, "values": {*param: v[1]}})).unwrap();
        bad.check(!o["warnings"].to_string().contains("keys of"), &format!("a person: {o}"));
        app.engine.doc.undo();
    }
    // the other ways to set one
    let w = all[5].0.clone();
    for (tool, a, param) in [
        ("title", json!({"op": "set", "clips": [f.title], "values": {"size": 50}}), "size"),
        ("grade_node", json!({"op": "set", "clip": f.v, "node": all[4].0, "values": {"exposure": 0.3}}), "exposure"),
        ("grade_node", json!({"op": "window_set", "clip": f.v, "window": w, "values": {"rotation": 5}}), "rotation"),
        ("project_settings", json!({"op": "set", "values": {"name": "x"}}), ""),
    ] {
        let o = ok(app, tool, a.clone());
        bad.check(param.is_empty() || o["warnings"].to_string().contains(&format!("3 keys of {param} of")), &format!("{tool} {a}: {o}"));
        app.engine.doc.undo();
    }
    // a whole that is put in the place of another says nothing of keys
    for (tool, a) in [("grade", json!({"op": "reset", "clip": f.v})), ("fx", json!({"op": "reset", "fx": all[6].0})), ("edit", json!({"op": "delete", "clips": [f.v]}))] {
        let o = ok(app, tool, a.clone());
        bad.check(!o["warnings"].to_string().contains("keys of"), &format!("{tool} {a}: {o}"));
        app.engine.doc.undo();
    }
    bad.end()
}
// ------------------------------------------------------------------ U5
/// The picture that is asked for after a LUT changed on the disk is of what the file holds now, also where its time and size are the same.
#[test]
fn u5_a_frame_is_of_the_lut_that_lies_there() {
    let f = film("lut");
    let app = &f.app;
    let lut = f.dir.join("look.cube");
    let cube = |k: f32| {
        let mut t = String::from("LUT_3D_SIZE 2\n");
        (0..8).for_each(|i| t += &format!("{:.3} {:.3} {:.3}\n", (i & 1) as f32 * k, (i >> 1 & 1) as f32 * k, (i >> 2) as f32 * k));
        t
    };
    let frame = |a: Value| -> Vec<u8> {
        let o = pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:alice", ..Ctx::none() }, "frame_get", a)).unwrap_or_else(|e| panic!("{e:#}"));
        o.images.into_iter().next().unwrap_or_else(|| panic!("no picture: {}", o.json)).bytes
    };
    let mut bad = Wrong::default();
    let media = format!("media:{}", app.project().active().unwrap().clip(f.v[5..].parse().unwrap()).unwrap().media);
    for (way, tool, choose) in [
        ("node", "lut", json!({"op": "apply", "clips": [f.v], "lut": lut})),
        ("look", "lut", json!({"op": "look", "clips": [f.v], "lut": lut})),
        ("media", "color_manage", json!({"op": "input_lut", "ids": [media], "lut": lut})),
    ] {
        put(&f.dir, "look.cube", cube(1.0).as_bytes());
        ok(app, tool, choose);
        let one = frame(json!({"op": "frame", "at": 0.2}));
        // written over
        put(&f.dir, "look.cube", cube(0.25).as_bytes());
        let two = frame(json!({"op": "frame", "at": 0.2}));
        bad.check(one != two, &format!("{way}: written over, and the picture is the old one"));
        // another file in its place
        let other = put(&f.dir, "other.cube", cube(0.6).as_bytes());
        std::fs::rename(other, &lut).unwrap();
        let three = frame(json!({"op": "frame", "at": 0.2}));
        bad.check(three != two && three != one, &format!("{way}: renamed over"));
        // of the same length and time
        let t = std::fs::metadata(&lut).unwrap().modified().unwrap();
        let other = put(&f.dir, "other.cube", cube(0.3).as_bytes());
        std::fs::File::options().write(true).open(&other).unwrap().set_modified(t).unwrap();
        std::fs::rename(other, &lut).unwrap();
        let four = frame(json!({"op": "frame", "at": 0.2}));
        bad.check(four != three, &format!("{way}: the same time and length"));
        // gone: not as it was, and that is said (G10 of round 16); and there again
        let keep = f.dir.join("keep.cube");
        std::fs::rename(&lut, &keep).unwrap();
        let without = frame(json!({"op": "frame", "at": 0.2}));
        bad.check(without != four, &format!("{way}: gone, and the picture is as it was"));
        bad.check(frame(json!({"op": "frame", "at": 0.2})) == without, &format!("{way}: gone, and the next picture is another one"));
        put(&f.dir, "look.cube", cube(0.25).as_bytes());
        bad.check(frame(json!({"op": "frame", "at": 0.2})) == two, &format!("{way}: there again with what it held before"));
        std::thread::sleep(std::time::Duration::from_millis(1200));
        bad.check(frame(json!({"op": "frame", "at": 0.2})) == two, &format!("{way}: later"));
        app.engine.doc.undo();
    }
    bad.end()
}
// ------------------------------------------------------------------ U6
fn size(app: &App) -> (u32, u32) {
    let p = app.project();
    let s = p.active().unwrap();
    (s.width, s.height)
}
/// A size has two numbers, whatever sets it; a number that is made even is said.
#[test]
fn u6_a_size_has_two_numbers() {
    let f = film("size");
    let app = &f.app;
    let mut bad = Wrong::default();
    let t = format!("timeline:{}", f.seq());
    for v in [json!([1920]), json!(1920), json!("1920"), json!([]), json!([1920, 1080, 1]), json!(null).to_string().into()] {
        for (target, what) in [(t.as_str(), "timeline"), ("timeline", "the timeline"), ("project", "project")] {
            let target = if what == "the timeline" { t.as_str() } else { target };
            bad.no(app, "param_set", json!({"target": target, "values": {"size": v}}), &["size", "[width, height]"]);
        }
        bad.no(app, "project_settings", json!({"op": "set", "values": {"timeline_size": v}}), &["size", "[width, height]"]);
    }
    // of a job it is the same: 0 is none of its own
    bad.no(app, "render", json!({"op": "set", "job": "job:0", "values": {"size": [1920]}}), &["size"]);
    bad.no(app, "param_set", json!({"target": f.v, "values": {"position": [10]}}), &["position"]);
    bad.check(size(app) == (128, 72), "nothing was done");
    // each of two, one that stays, a name, by an amount
    for (v, want) in [(json!([200, 100]), (200, 100)), (json!([300, null]), (300, 100)), (json!([null, 150]), (300, 150)), (json!({"mul": 2}), (600, 300)), (json!({"add": [0, 20]}), (600, 320))] {
        ok(app, "param_set", json!({"target": t, "values": {"size": v}}));
        bad.check(size(app) == want, &format!("{v}: {:?}", size(app)));
    }
    // even ones, said
    let said = |o: &Value| o["clamped"].to_string();
    for (tool, a, want) in [
        ("param_set", json!({"target": t, "values": {"size": [201, 100]}}), (200, 100)),
        ("project_settings", json!({"op": "set", "values": {"timeline_size": [301, 151]}}), (300, 150)),
        ("timeline", json!({"op": "create", "name": "odd", "size": [401, 201]}), (400, 200)),
    ] {
        let o = ok(app, tool, a.clone());
        bad.check(size(app) == want && said(&o).contains("size") && said(&o).contains(&(want.0 + 1).to_string()) && said(&o).contains(&want.0.to_string()), &format!("{tool} {a}: {:?} {o}", size(app)));
    }
    let o = ok(app, "param_set", json!({"target": "project", "values": {"size": [1921, 1080]}}));
    bad.check(said(&o).contains("1921"), &format!("{o}"));
    let o = ok(app, "project_settings", json!({"op": "set", "values": {"size": [1920, 1081]}}));
    bad.check(said(&o).contains("1081"), &format!("{o}"));
    let o = ok(app, "param_set", json!({"target": t, "values": {"size": [200, 100]}}));
    bad.check(said(&o) == "null", &format!("{o}"));
    bad.end()
}
/// Another frame size moves what lies on locked tracks in no way.
#[test]
fn u6_a_size_goes_not_past_a_locked_track() {
    let f = film("locked");
    let app = &f.app;
    let mut bad = Wrong::default();
    ok(app, "param_set", json!({"target": f.v, "values": {"position": [10, 5]}}));
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    let t = format!("timeline:{}", f.seq());
    for actor in ["agent:alice", "person"] {
        for (tool, a) in [
            ("param_set", json!({"target": t, "values": {"size": [256, 144]}})),
            ("project_settings", json!({"op": "set", "values": {"timeline_size": [256, 144]}})),
            ("project_settings", json!({"op": "set", "values": {"timeline_size": [256, 144], "timeline_rate": "50"}})),
            ("project_settings", json!({"op": "set", "values": {"timeline_size": [256, 144]}, "dry_run": true})),
            ("batch", json!({"ops": [{"tool": "project_settings", "args": {"op": "set", "values": {"timeline_size": [256, 144]}}}]})),
        ] {
            match run_as(app, actor, tool, a.clone()) {
                Ok(o) => {
                    bad.check(false, &format!("{actor} {tool} {a} was done: {o}"));
                    app.engine.doc.undo();
                }
                Err(e) => bad.check(format!("{e:#}").contains("locked"), &format!("{actor} {tool} {a}: {e:#}")),
            }
        }
    }
    // nothing on it that a size would move
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"locked": false}}));
    ok(app, "param_set", json!({"target": f.v, "values": {"position": null}}));
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    ok(app, "project_settings", json!({"op": "set", "values": {"timeline_size": [256, 144]}}));
    bad.check(size(app) == (256, 144), "nothing of it is locked");
    // a rate goes over locked tracks, as it did
    ok(app, "project_settings", json!({"op": "set", "values": {"timeline_rate": "50"}}));
    bad.end()
}
/// A key that is moved onto another one takes its place only when that is said.
#[test]
fn u6_a_key_is_not_moved_onto_another() {
    let f = film("onto");
    let app = &f.app;
    let mut bad = Wrong::default();
    let set = |app: &App| ok(app, "param_set", json!({"target": f.v, "values": {"opacity": {"keys": [{"t": 0, "v": 10}, {"t": 1, "v": 20}, {"t": 2, "v": 30}]}}}));
    let edit = |l: Value| -> Value {
        let l: Vec<Value> = l.as_array().unwrap().iter().map(|e| { let mut e = e.clone(); e["target"] = json!(f.v); e["param"] = json!("opacity"); e }).collect();
        json!({"op": "edit", "edits": l})
    };
    set(app);
    let at = |app: &App| keys(app, &f.v, "opacity").iter().map(|k| (k.0, k.1[0])).collect::<Vec<_>>();
    for (from, to, want) in [(0, 2, vec![(1.0, 20.0), (2.0, 10.0)]), (2, 0, vec![(0.0, 30.0), (1.0, 20.0)]), (1, 2, vec![(0.0, 10.0), (2.0, 20.0)])] {
        let one = json!({"op": "move", "target": f.v, "param": "opacity", "at": from, "to": to});
        let many = edit(json!([{"at": from, "to": to}]));
        for a in [one, many] {
            let words = ["opacity", "key", "there", &format!("t {to} s"), "force=true", "nothing was"];
            bad.no(app, "keyframe", a.clone(), &words);
            bad.no(app, "batch", json!({"ops": [{"tool": "keyframe", "args": a}]}), &words[..3]);
            let o = run(app, "batch", json!({"ops": [{"tool": "keyframe", "args": a}], "force": true}));
            bad.check(o.is_ok() && at(app) == want, &format!("{a}: {:?}, not {want:?}: {o:?}", at(app)));
            if o.is_ok() {
                app.engine.doc.undo();
            }
            // a person draws it there, and sees it
            let o = run_as(app, "person", "keyframe", a.clone());
            bad.check(o.is_ok() && at(app) == want, &format!("a person: {a}: {:?}, not {want:?}: {o:?}", at(app)));
            if o.is_ok() {
                app.engine.doc.undo();
            }
        }
    }
    // between them, its own place, and several that make room for each other
    ok(app, "keyframe", json!({"op": "move", "target": f.v, "param": "opacity", "at": 1, "to": 1.4}));
    bad.check(at(app) == [(0.0, 10.0), (1.4, 20.0), (2.0, 30.0)], &format!("{:?}", at(app)));
    ok(app, "keyframe", json!({"op": "move", "target": f.v, "param": "opacity", "at": 1.4, "to": 1.4}));
    ok(app, "keyframe", edit(json!([{"at": 0, "to": 1.4}, {"at": 1.4, "to": 2}, {"at": 2, "to": 3}])));
    bad.check(at(app) == [(1.4, 10.0), (2.0, 20.0), (3.0, 30.0)], &format!("{:?}", at(app)));
    ok(app, "keyframe", edit(json!([{"at": 1.4, "to": 2}, {"at": 2, "to": 1.4}])));
    bad.check(at(app) == [(1.4, 20.0), (2.0, 10.0), (3.0, 30.0)], &format!("swapped: {:?}", at(app)));
    // two to one place
    bad.no(app, "keyframe", edit(json!([{"at": 1.4, "to": 2.5}, {"at": 2, "to": 2.5}])), &["opacity", "t 2.5 s"]);
    // a value that is set where a key is means that key
    ok(app, "keyframe", edit(json!([{"at": 2, "v": 55, "add": true}])));
    ok(app, "keyframe", json!({"op": "add", "target": f.v, "param": "opacity", "at": 2, "value": 56}));
    bad.check(at(app) == [(1.4, 20.0), (2.0, 56.0), (3.0, 30.0)], &format!("{:?}", at(app)));
    // copied onto one
    bad.no(app, "keyframe", edit(json!([{"at": 1.4, "to": 3, "copy": true}])), &["opacity", "there"]);
    bad.end()
}
/// The times of subtitles are written like all times.
#[test]
fn u6_subtitles_take_every_way_to_write_a_time() {
    let f = film("times");
    let app = &f.app;
    let mut bad = Wrong::default();
    ok(app, "subtitle", json!({"op": "clear", "track": "S1"}));
    ok(app, "param_set", json!({"target": format!("timeline:{}", f.seq()), "values": {"start_timecode": "01:00:00:00"}}));
    ok(app, "marker", json!({"op": "add", "at": 3.6, "name": "last"}));
    ok(app, "subtitle", json!({"op": "add_many", "items": [
        {"text": "a", "start": 0, "end": 0.4},
        {"text": "b", "start": "15f", "end": "20f"},
        {"text": "c", "start": "01:00:01:00", "end": "01:00:01:12"},
        {"text": "d", "start": "2s", "end": "2.5s"},
        {"text": "e", "start": "2.6", "end": 2.8}]}));
    let at = |app: &App| -> Vec<(i64, i64)> {
        let p = app.project();
        let s = p.active().unwrap();
        s.subs.iter().flat_map(|t| &t.clips).map(|c| (s.rate.to_frame(c.start), s.rate.to_frame(c.end()))).collect()
    };
    bad.check(at(app) == [(0, 10), (15, 20), (25, 37), (50, 63), (65, 70)], &format!("{:?}", at(app)));
    ok(app, "subtitle", json!({"op": "add_many", "items": [{"text": "g", "start": "marker:last", "end": "100f"}]}));
    bad.check(at(app).last() == Some(&(90, 100)), &format!("{:?}", at(app)));
    for (item, words) in [
        (json!({"text": "x", "start": "20f", "end": "20f"}), vec!["items[0]", "after start"]),
        (json!({"text": "x", "start": "2s", "end": "20f"}), vec!["items[0]", "after start"]),
        (json!({"text": "x", "start": "soon", "end": "20f"}), vec!["items[0]", "start", "soon"]),
        (json!({"text": "x", "start": 1}), vec!["items[0]", "end"]),
        (json!({"text": "x", "start": -1, "end": 2}), vec!["items[0]", "start"]),
        (json!({"text": "x", "start": "00:00:01:00", "end": 2}), vec!["items[0]", "start"]),
        (json!({"text": "x", "start": 1e9, "end": 2e9}), vec!["items[0]", "start"]),
        (json!({"text": "x", "start": 3599999, "end": 3600001}), vec!["limit"]),
        (json!({"text": "x", "start": [1], "end": 2}), vec!["items[0]", "start"]),
        (json!({"start": 1, "end": 2}), vec!["items[0]", "text"]),
    ] {
        bad.no(app, "subtitle", json!({"op": "add_many", "items": [item]}), &words);
    }
    bad.end()
}
