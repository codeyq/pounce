//! Gate V-6, run 10 (target/scratch/review10-agent/agent-use-10.md), U2: a relative value of a parameter with keys is of every key.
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
    let d = std::env::temp_dir().join(format!("pn-keys-{n}-{}", std::process::id()));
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
/// A still of four seconds on V1, a tone on A1, a title on V2.
struct Film {
    app: Arc<App>,
    dir: PathBuf,
    v: String,
    s: String,
    title: String,
    _home: Home,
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
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72], "video_tracks": 2, "audio_tracks": 2}));
    let m = ok(&app, "media_import", json!({"paths": [tone, still]}));
    let of = |x: &str| m["imported"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().contains(x)).unwrap()["id"].as_str().unwrap().to_string();
    let v = ok(&app, "place", json!({"source": {"media": of("still"), "duration": 4}, "mode": "overwrite", "at": 0, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let s = ok(&app, "place", json!({"source": {"media": of("tone")}, "mode": "overwrite", "at": 0, "audio_track": "A1"}))["audio"][0].as_str().unwrap().to_string();
    let title = ok(&app, "title", json!({"op": "add", "text": "t", "at": 1, "dur": 2, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    Film { app, dir, v, s, title, _home }
}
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
#[test]
fn a_relative_value_is_of_every_key() {
    let f = film("relative");
    let app = &f.app;
    let mut bad = Wrong::default();
    for (target, param, v) in animated(&f) {
        animate(app, &target, param, v);
        let was = keys(app, &target, param);
        assert_eq!(was.len(), 3, "{target} {param}");
        for (rel, fun) in [(json!({"add": 0.25}), Box::new(|x: f64| x + 0.25) as Box<dyn Fn(f64) -> f64>), (json!({"mul": 0.5}), Box::new(|x| x * 0.5)), (json!({"mul": 0.5, "add": 0.5}), Box::new(|x| (x + 0.5) * 0.5))] {
            for actor in ["agent:alice", "person"] {
                run_as(app, actor, "param_set", json!({"target": target, "values": {param: rel}})).unwrap();
                let is = keys(app, &target, param);
                let same = is.len() == 3 && is.iter().zip(&was).all(|(a, b)| a.0 == b.0 && a.2 == b.2 && a.3 == b.3 && a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(x, y)| (x - fun(*y)).abs() < 1e-3));
                bad.check(same, &format!("{target} {param} {rel} {actor}: {is:?}, it was {was:?}"));
                app.engine.doc.undo();
            }
        }
        // one key at a time with at: the others stay
        let t = if target.starts_with("track") || target == "master" { json!("25f") } else { json!(1.0) };
        let at = if target.contains(&f.title[5..]) { json!(2.0) } else { t };
        let o = ok(app, "param_set", json!({"target": target, "values": {param: {"add": 0.25}}, "at": at}));
        let is = keys(app, &target, param);
        bad.check(is.len() == 3 && is[0] == was[0] && is[2] == was[2] && (is[1].1[0] - was[1].1[0] - 0.25).abs() < 1e-3, &format!("{target} {param} at: {is:?}, it was {was:?}: {o}"));
        app.engine.doc.undo();
    }
    // components of their own
    animate(app, &f.v, "position", [json!([0, 0]), json!([10, 20]), json!([5, -5])]);
    ok(app, "param_set", json!({"target": f.v, "values": {"position": {"add": [1, null]}}}));
    bad.check(keys(app, &f.v, "position").iter().map(|k| k.1.clone()).collect::<Vec<_>>() == [[1.0, 0.0], [11.0, 20.0], [6.0, -5.0]], "one component");
    // in a batch and rehearsed
    let o = ok(app, "param_set", json!({"target": f.v, "values": {"position": {"mul": 2}}, "dry_run": true}));
    bad.check(o["diff"].to_string().contains("3 keys"), &format!("rehearsed: {o}"));
    bad.end()
}
/// Keys that cannot go along are named and nothing is done; what is at the end of its range already stays there.
#[test]
fn a_key_that_would_leave_its_range_is_named() {
    let f = film("leave");
    let app = &f.app;
    let mut bad = Wrong::default();
    animate(app, &f.s, "volume", [json!(-100), json!(10), json!(0)]);
    // silence stays silence, the others go
    ok(app, "param_set", json!({"target": f.s, "values": {"volume": {"add": -3}}}));
    bad.check(keys(app, &f.s, "volume").iter().map(|k| k.1[0]).collect::<Vec<_>>() == [-100.0, 7.0, -3.0], &format!("{:?}", keys(app, &f.s, "volume")));
    let top = pn_model::schemas::clip_audio().def("volume").unwrap().max as f64;
    bad.no(app, "param_set", json!({"target": f.s, "values": {"volume": {"add": top - 5.0}}}), &["volume", "1 of 3 keys", "t 1 s", "force=true", "nothing was done"]);
    bad.no(app, "batch", json!({"ops": [{"tool": "param_set", "args": {"target": f.s, "values": {"volume": {"add": top - 5.0}}}}]}), &["volume", "1 of 3 keys"]);
    let o = ok(app, "batch", json!({"ops": [{"tool": "param_set", "args": {"target": f.s, "values": {"volume": {"add": top - 5.0}}}}], "force": true}));
    bad.check(keys(app, &f.s, "volume").iter().map(|k| k.1[0]).collect::<Vec<_>>() == [-100.0 + top - 5.0, top, top - 8.0], &format!("{:?}: {o}", keys(app, &f.s, "volume")));
    bad.check(o.to_string().contains("\"asked\""), &format!("what was held is said: {o}"));
    // it was of that batch only
    app.engine.doc.undo();
    bad.no(app, "param_set", json!({"target": f.s, "values": {"volume": {"add": top - 5.0}}}), &["volume", "1 of 3 keys"]);
    // a person moves what is drawn: it stops at the end
    run_as(app, "person", "param_set", json!({"target": f.s, "values": {"volume": {"add": top - 5.0}}})).unwrap();
    bad.check(keys(app, &f.s, "volume")[1].1[0] == top, "a person's drag");
    // what is at the top already stays there, and goes down with the others
    ok(app, "param_set", json!({"target": f.s, "values": {"volume": {"add": 2}}}));
    bad.check(keys(app, &f.s, "volume")[1].1[0] == top, &format!("{:?}", keys(app, &f.s, "volume")));
    ok(app, "param_set", json!({"target": f.s, "values": {"volume": {"add": -2}}}));
    bad.check(keys(app, &f.s, "volume")[1].1[0] == top - 2.0, &format!("{:?}", keys(app, &f.s, "volume")));
    bad.end()
}
