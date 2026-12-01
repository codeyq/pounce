//! Keyframes of any parameters brought closer together or further apart by one command (key-editor): where each of them comes to lie, and what is refused.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// Two clips of 100 frames each, the second one trimmed at its head and at twice the speed; opacity, position and a blur are animated.
fn kit(name: &str) -> Kit {
    let k = empty(name);
    let mut p = Project { next_id: 100, ..Default::default() };
    let v = VideoStream { width: 64, height: 64, rate: R, frames: 5000, duration: f(5000), par: 1.0, ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: "/nowhere/m.mov".into(), offline: true, info: MediaInfo { video: vec![v], duration: f(5000), ..Default::default() }, ..Default::default() });
    let clip = |id: Id, at: i64| Clip { id, media: m, name: format!("c{id}"), start: f(at), dur: f(100), src_in: f(200), ..Default::default() };
    let (a, b) = (clip(11, 0), Clip { key_origin: f(30), ..clip(12, 100) });
    let t = Track { id: 5, clips: vec![a.into(), b.into()], ..Default::default() };
    let id = p.add_sequence(Sequence { rate: R, width: 64, height: 64, video: vec![t.into()], ..Default::default() });
    p.active_sequence = id;
    k.app.engine.doc.reset(p);
    for (t, param, at, v) in [("clip:11", "opacity", 10, json!(100)), ("clip:11", "opacity", 20, json!(50)), ("clip:11", "opacity", 50, json!(0)), ("clip:11", "position", 20, json!([1, 2])), ("clip:11", "position", 31, json!([5, 5])), ("clip:12", "opacity", 110, json!(10)), ("clip:12", "opacity", 150, json!(90))] {
        k.ok("keyframe", json!({"op": "add", "target": t, "param": param, "at": format!("{at}f"), "value": v}));
    }
    k.ok("speed", json!({"op": "set", "clips": ["clip:12"], "speed": 2, "ripple": false, "keep_duration": true}));
    k
}
/// Frames of the keyframes of a parameter on the timeline, with their first value.
fn keys(k: &Kit, c: Id, param: &str) -> Vec<(i64, f32)> {
    let c = k.p().active().unwrap().clip(c).unwrap().clone();
    c.video.keys(param).unwrap().iter().map(|x| (R.to_frame_round(c.start - c.key_origin + x.t), x.v[0])).collect()
}
fn pick(list: &[(&str, &str, i64)]) -> Value {
    json!(list.iter().map(|(t, p, at)| json!({"target": t, "param": p, "at": format!("{at}f")})).collect::<Vec<_>>())
}
#[test]
fn keyframes_are_scaled_about_a_place() {
    let k = kit("key-scale");
    let start = k.p();
    let all = [("clip:11", "opacity", 10), ("clip:11", "opacity", 20), ("clip:11", "opacity", 50), ("clip:11", "position", 20), ("clip:11", "position", 31)];
    for (more, opacity, position) in [
        (json!({"factor": 1.5}), [10, 25, 70], [25, 42]),
        (json!({"factor": 1.5, "around": "start"}), [10, 25, 70], [25, 42]),
        (json!({"factor": 0.5, "around": "end"}), [30, 35, 50], [35, 41]),
        (json!({"factor": 1.5, "around": "middle"}), [0, 15, 60], [15, 32]),
        (json!({"factor": 0.5, "around": "0f"}), [5, 10, 25], [10, 16]),
        (json!({"factor": 1}), [10, 20, 50], [20, 31]),
        (json!({"factor": 1.2, "around": "20f"}), [8, 20, 56], [20, 33]),
    ] {
        let n = k.app.engine.doc.position().0;
        let mut a = json!({"op": "scale", "edits": pick(&all)});
        more.as_object().unwrap().iter().for_each(|(i, v)| a[i] = v.clone());
        k.ok("keyframe", a);
        let frames = |p: &str| keys(&k, 11, p).iter().map(|x| x.0).collect::<Vec<_>>();
        // (0.5 of a frame goes away from zero)
        assert_eq!((frames("opacity").as_slice(), frames("position").as_slice()), (&opacity[..], &position[..]), "{more}");
        assert_eq!(keys(&k, 11, "opacity").iter().map(|x| x.1).collect::<Vec<_>>(), [100.0, 50.0, 0.0], "each has its value");
        if more["factor"] != 1 {
            assert_eq!(k.app.engine.doc.position().0, n + 1, "one step");
            assert!(k.app.engine.doc.undo());
        }
        assert!(*k.p() == *start, "{more}");
    }
    // the same as one change of every one of them
    k.ok("keyframe", json!({"op": "scale", "edits": pick(&all), "factor": 1.5}));
    let scaled = k.p();
    assert!(k.app.engine.doc.undo());
    k.ok("keyframe", json!({"op": "edit", "edits": [{"target": "clip:11", "param": "opacity", "at": "20f", "to": "25f"}, {"target": "clip:11", "param": "opacity", "at": "50f", "to": "70f"}, {"target": "clip:11", "param": "position", "at": "20f", "to": "25f"}, {"target": "clip:11", "param": "position", "at": "31f", "to": "42f"}]}));
    assert!(*k.p() == *scaled);
    assert!(k.app.engine.doc.undo());
    // those of several clips go by the time of the timeline, whatever the speed and the head of a clip are; what is not named stays
    let there = keys(&k, 12, "opacity");
    let (a, b) = (there[0].0, there[1].0);
    assert!(a > 100 && b > a + 10, "{there:?}");
    k.ok("keyframe", json!({"op": "scale", "edits": pick(&[("clip:11", "opacity", 50), ("clip:12", "opacity", a), ("clip:12", "opacity", b)]), "factor": 0.8, "around": "end"}));
    let to = |x: i64| (b as f64 + (x - b) as f64 * 0.8).round() as i64;
    assert_eq!((keys(&k, 11, "opacity"), keys(&k, 12, "opacity")), (vec![(10, 100.0), (20, 50.0), (to(50), 0.0)], vec![(to(a), 10.0), (b, 90.0)]));
    assert!(k.app.engine.doc.undo());
    // nothing by halves
    for (a, says) in [
        (json!({"edits": pick(&all), "factor": 0.02}), "in one place"),
        (json!({"edits": pick(&all), "factor": 2, "around": "middle"}), "before the start of the timeline"),
        (json!({"edits": pick(&all), "factor": 0}), "factor"),
        (json!({"edits": pick(&all), "factor": -1}), "factor"),
        (json!({"edits": pick(&all)}), "factor"),
        (json!({"factor": 2}), "needs edits"),
        (json!({"edits": pick(&[("clip:11", "opacity", 10), ("clip:11", "opacity", 33)]), "factor": 2}), "no keyframe there"),
        (json!({"edits": pick(&all), "factor": 2, "around": "soon"}), "around"),
        (json!({"edits": [{"target": "clip:11", "param": "opacity", "at": "10f", "to": "12f"}], "factor": 2}), "to"),
    ] {
        let mut x = a.clone();
        x["op"] = json!("scale");
        let e = k.no("keyframe", x);
        assert!(e.contains(says), "{a}: {e}");
        assert!(*k.p() == *start, "{a}");
    }
    let o = k.ok("keyframe", json!({"op": "scale", "edits": pick(&all), "factor": 3, "dry_run": true}));
    assert!(o["diff"].is_object() && *k.p() == *start);
}
#[test]
fn two_keyframes_are_not_made_one() {
    let k = kit("key-one");
    let before = k.p();
    let e = k.no("keyframe", json!({"op": "edit", "edits": [{"target": "clip:11", "param": "opacity", "at": "10f", "to": "30f"}, {"target": "clip:11", "param": "opacity", "at": "20f", "to": "30f"}]}));
    assert!(e.contains("in one place") && *k.p() == *before, "{e}");
    // on one that is not moved: a person's hand takes its place, an agent is told (agent_use10, U6)
    let onto = json!({"op": "edit", "edits": [{"target": "clip:11", "param": "opacity", "at": "10f", "to": "20f"}]});
    let e = k.no("keyframe", onto.clone());
    assert!(e.contains("there already") && *k.p() == *before, "{e}");
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, "keyframe", onto).unwrap();
    assert_eq!(keys(&k, 11, "opacity"), [(20, 100.0), (50, 0.0)]);
}
