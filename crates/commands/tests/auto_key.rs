//! key-auto: in the mode a value that is set at a time sets a keyframe there, also the first; a move that was recorded while it played becomes the fewest
//! keyframes that play it back within a tolerance.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn film(name: &str) -> (Kit, Id) {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}));
    let c = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "mode": "append"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    (k, c)
}
fn clip(k: &Kit, c: Id) -> ClipRef {
    k.app.project().active().unwrap().clip(c).unwrap().clone()
}
/// By a person (the window says where its playhead is) or by a program.
fn by(k: &Kit, actor: &str, tool: &str, v: Value) -> Result<Value, String> {
    k.app.call(&pn_commands::Ctx { actor, ..pn_commands::Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
fn keys(c: &Clip, id: &str) -> Vec<(f64, f32)> {
    c.video.keys(id).map(|k| k.iter().map(|k| ((k.t - c.key_origin).secs(), k.v[0])).collect()).unwrap_or_default()
}
#[test]
fn what_is_set_at_a_time_is_a_keyframe_in_the_mode() {
    let (k, c) = film("auto-key");
    let addr = format!("clip:{c}");
    assert_eq!(k.ok("keyframe", json!({"op": "auto"}))["auto"], false);
    // not in the mode: the whole of it, or refused
    by(&k, "person", "param_set", json!({"target": addr, "values": {"rotation": 10}, "at": "2.4s"})).unwrap();
    assert!(keys(&clip(&k, c), "rotation").is_empty() && clip(&k, c).video.float(schemas::clip_video(), "rotation", Time::ZERO) == 10.0);
    let e = by(&k, "agent:a", "param_set", json!({"target": addr, "values": {"rotation": 10}, "at": "2.4s"})).unwrap_err();
    assert!(e.contains("has no keys"), "{e}");
    let steps = k.app.engine.doc.position();
    assert_eq!(k.ok("keyframe", json!({"op": "auto", "on": true}))["auto"], true);
    assert_eq!(k.app.engine.doc.position(), steps, "a mode is no step of the project");
    // in it: the first key, the next, and one that is there
    by(&k, "person", "param_set", json!({"target": addr, "values": {"rotation": 10}, "at": "2.4s"})).unwrap();
    by(&k, "agent:a", "param_set", json!({"target": addr, "values": {"rotation": 50}, "at": "4.4s"})).unwrap();
    by(&k, "person", "param_set", json!({"target": addr, "values": {"rotation": {"add": 5}}, "at": "4.4s"})).unwrap();
    assert_eq!(keys(&clip(&k, c), "rotation"), [(0.4, 10.0), (2.4, 55.0)]);
    assert_eq!(clip(&k, c).video.float(schemas::clip_video(), "rotation", clip(&k, c).key_origin + Time::from_secs(1.4)), 32.5);
    // of several components: what was not given stays
    by(&k, "person", "param_set", json!({"target": addr, "values": {"position": [null, 40]}, "at": "3s"})).unwrap();
    let p = clip(&k, c).video.keys("position").unwrap()[0];
    assert_eq!((p.v[0], p.v[1]), (0.0, 40.0));
    // nodes, windows and effects
    k.ok("grade_node", json!({"op": "add", "clip": addr}));
    let g = clip(&k, c).grade.clone().unwrap();
    let n = g.output;
    k.ok("grade_node", json!({"op": "window_add", "node": format!("node:{c}/{n}"), "shape": "circle"}));
    let w = clip(&k, c).grade.as_ref().unwrap().node(n).unwrap().windows[0].id;
    let f = k.ok("fx", json!({"op": "add", "target": addr, "type": "gaussian_blur"}))["fx"][0].clone();
    for (t, v) in [(json!(format!("node:{c}/{n}")), json!({"exposure": 1.0})), (json!(format!("window:{w}")), json!({"softness": [0.3, 0.3, 0.3, 0.3]})), (f, json!({"radius": 12}))] {
        by(&k, "person", "param_set", json!({"target": t, "values": v, "at": "3s"})).unwrap();
    }
    let c1 = clip(&k, c);
    let node = c1.grade.as_ref().unwrap().node(n).unwrap().clone();
    assert!(node.params.keys("exposure").is_some_and(|k| k.len() == 1) && node.windows[0].params.keys("softness").is_some_and(|k| k.len() == 1) && c1.fx[0].params.keys("radius").is_some_and(|k| k.len() == 1));
    // where the clip is not seen, a key would not be either; what cannot have keys has none; without a time it is the whole
    by(&k, "person", "param_set", json!({"target": addr, "values": {"zoom": 2}, "at": "0.4s"})).unwrap();
    by(&k, "person", "param_set", json!({"target": addr, "values": {"name": "X"}, "at": "3s"})).unwrap();
    by(&k, "agent:a", "param_set", json!({"target": addr, "values": {"opacity": 40}})).unwrap();
    let c1 = clip(&k, c);
    assert!(!c1.video.animated("zoom") && c1.name == "X" && !c1.video.animated("opacity"));
    // a track keeps its modes of automation
    let t = k.app.project().active().unwrap().audio.first().map(|t| t.id);
    if let Some(t) = t {
        by(&k, "person", "param_set", json!({"target": format!("track:{t}"), "values": {"volume": -6}, "at": "3s"})).unwrap();
        assert!(!k.app.project().active().unwrap().track(t).unwrap().style.animated("volume"));
    }
    k.ok("keyframe", json!({"op": "auto", "on": false}));
    by(&k, "person", "param_set", json!({"target": addr, "values": {"anchor": [3, 3]}, "at": "3s"})).unwrap();
    assert!(!clip(&k, c).video.animated("anchor"));
}
/// A hand of four seconds, 60 times a second, on parameters of one, two and four components: played back within the tolerance at every point, by few keys.
#[test]
fn a_recorded_trace_reproduces_within_its_tolerance() {
    let (k, c) = film("auto-record");
    k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}));
    let n = clip(&k, c).grade.as_ref().unwrap().output;
    let hand = |t: f64, i: usize| (t * (1.3 + 0.5 * i as f64)).sin() * 0.7 + (t * 6.0 + i as f64).cos() * 0.1;
    for (target, param, comps, size, tol) in [(format!("clip:{c}"), "rotation", 1, 40.0, None), (format!("clip:{c}"), "position", 2, 200.0, None), (format!("node:{c}/{n}"), "gain", 4, 0.3, Some(0.004)), (format!("node:{c}/{n}"), "exposure", 1, 2.0, Some(0.02))] {
        let at: Vec<f64> = (0..=200).map(|i| 2.3 + i as f64 / 60.0).collect();
        let value = |t: f64| -> Vec<f64> { (0..comps).map(|i| if comps == 4 { 1.0 } else { 0.0 } + size * hand(t, i)).collect() };
        let points: Vec<Value> = at.iter().map(|t| json!([t, if comps == 1 { json!(value(*t)[0]) } else { json!(value(*t)) }])).collect();
        let mut a = json!({"op": "record", "target": target, "param": param, "points": points});
        if let Some(t) = tol {
            a["tolerance"] = json!(t);
        }
        let before = k.app.engine.doc.position().0;
        let o = k.ok("keyframe", a);
        assert_eq!(k.app.engine.doc.position().0, before + 1, "one step");
        let c1 = clip(&k, c);
        let (set, s) = if target.starts_with("node") { (c1.grade.as_ref().unwrap().node(n).unwrap().params.clone(), schemas::node()) } else { (c1.video.clone(), schemas::clip_video()) };
        let tol = tol.unwrap_or_else(|| pn_model::recorded::tolerance(s.def(param).unwrap()) as f64);
        for t in &at {
            let got = set.value(s, param, c1.local_time(Time::from_secs(*t)));
            for (i, want) in value(*t).into_iter().enumerate() {
                assert!((got[i] as f64 - want).abs() <= tol + 1e-5, "{param}.{i} at {t}: {} for {want}", got[i]);
            }
        }
        let keys = set.keys(param).unwrap().len();
        assert!(o["keys"] == json!(keys) && o["points"] == json!(201) && keys < 120, "{param}: {o}, {keys} keys");
        // over it again: what lies between its ends is replaced, the rest stays
        k.ok("keyframe", json!({"op": "record", "target": target, "param": param, "points": [[3.0, points[0][1]], [4.0, points[0][1]]]}));
        let c1 = clip(&k, c);
        let set = if target.starts_with("node") { c1.grade.as_ref().unwrap().node(n).unwrap().params.clone() } else { c1.video.clone() };
        let (a, b) = (c1.local_time(Time::from_secs(3.0)), c1.local_time(Time::from_secs(4.0)));
        let k1 = set.keys(param).unwrap();
        assert!(k1.iter().filter(|k| k.t >= a && k.t <= b).count() == 2 && k1.iter().any(|k| k.t < a) && k1.iter().any(|k| k.t > b));
    }
    // points outside of the clip were not seen of it
    let o = k.ok("keyframe", json!({"op": "record", "target": format!("clip:{c}"), "param": "opacity", "points": [[0.5, 10], [2.5, 20], [3.0, 80]]}));
    assert_eq!((o["points"].clone(), o["keys"].clone()), (json!(2), json!(2)));
    for (a, says) in [
        (json!({"op": "record", "target": format!("clip:{c}"), "param": "opacity", "points": [[0.5, 10]]}), "none of the points"),
        (json!({"op": "record", "target": format!("clip:{c}"), "param": "opacity", "points": []}), "points"),
        (json!({"op": "record", "target": format!("clip:{c}"), "param": "opacity", "points": [[2.5]]}), "[seconds of the timeline, value]"),
        (json!({"op": "record", "target": format!("clip:{c}"), "param": "opacity", "points": [[2.5, 1]], "tolerance": 0}), "tolerance"),
        (json!({"op": "record", "target": "master", "param": "volume", "points": [[2.5, 1]]}), "audio_automation"),
        (json!({"op": "record", "target": format!("clip:{c}"), "param": "nothing", "points": [[2.5, 1]]}), "nothing"),
    ] {
        let e = k.no("keyframe", a);
        assert!(e.contains(says), "{says}: {e}");
    }
}
