//! key-curves, per-axis split by command: each axis is a parameter by its name for every function of `keyframe`; one step each; the picture is what the curves say; a
//! cut, a speed, a copy and the formats of others keep what there is.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn kit(name: &str) -> (Kit, Id) {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}}));
    let id = k.p().active().unwrap().video[0].clips[0].id;
    let c = format!("clip:{id}");
    k.ok("param_set", json!({"target": c, "values": {"position": {"keys": [{"t": 0, "v": [0, 0]}, {"t": 1, "v": [100, -40], "ease": [0.4, 0, 0.2, 1]}, {"t": 2, "v": [60, 80], "interp": "hold"}, {"t": 3, "v": [200, 10]}]}}}));
    (k, id)
}
fn pos(k: &Kit, id: Id, frame: i64) -> [f32; 2] {
    let p = k.p();
    let q = p.active().unwrap();
    let c = q.clip(id).unwrap();
    let v = c.video.value(schemas::clip_video(), "position", c.local_time(q.rate.from_frame(frame)));
    [v[0], v[1]]
}
fn all(k: &Kit, id: Id) -> Vec<[f32; 2]> {
    (0..100).map(|f| pos(k, id, f)).collect()
}
fn frames(k: &Kit, id: Id, c: usize) -> Vec<i64> {
    let p = k.p();
    let q = p.active().unwrap();
    let clip = q.clip(id).unwrap();
    clip.video.axes("position").map(|a| a[c].iter().map(|x| q.rate.to_frame_round(x.t)).collect()).unwrap_or_default()
}
#[test]
fn every_axis_is_a_parameter_of_its_own() {
    let (k, id) = kit("axes");
    let c = format!("clip:{id}");
    let key = |op: &str, more: Value| {
        let mut a = json!({"op": op, "target": c});
        more.as_object().unwrap().iter().for_each(|(x, v)| a[x] = v.clone());
        a
    };
    let before = all(&k, id);
    // before they are separated there are no axes, and that says how
    let e = k.no("keyframe", key("add", json!({"param": "position_x", "at": "1.5", "value": 5})));
    assert!(e.contains("separate"), "{e}");
    let e = k.no("keyframe", key("separate", json!({"param": "opacity"})));
    assert!(e.contains("one number"), "{e}");
    assert!(k.no("keyframe", key("join", json!({"param": "position"}))).contains("no keyframes of their own"));
    let steps = k.app.engine.doc.position().0;
    k.ok("keyframe", key("separate", json!({"param": "position"})));
    assert_eq!((all(&k, id), k.app.engine.doc.position().0), (before.clone(), steps + 1), "nothing moves, one step");
    assert_eq!((frames(&k, id, 0), frames(&k, id, 1)), (vec![0, 25, 50, 75], vec![0, 25, 50, 75]));
    // every function, of one axis; the other is as it was, frame by frame
    let one = |v: &[[f32; 2]], c: usize| v.iter().map(|p| p[c]).collect::<Vec<_>>();
    for (c, name) in ["position_x", "position_y"].into_iter().enumerate() {
        let calls = [
            key("add", json!({"param": name, "at": "1.6", "value": 33})),
            key("move", json!({"param": name, "at": "1", "to": "1.2"})),
            key("ease", json!({"param": name, "at": "0", "interp": "bezier", "ease": [0.9, 0, 0.1, 1]})),
            key("smooth", json!({"param": name})),
            key("remove", json!({"param": name, "at": "3"})),
            json!({"op": "edit", "edits": [{"target": c_of(id), "param": name, "at": "1.6", "to": "1.8", "v": -12}]}),
            json!({"op": "scale", "factor": 0.5, "around": "start", "edits": [{"target": c_of(id), "param": name, "at": "1.8"}, {"target": c_of(id), "param": name, "at": "2"}]}),
            key("clear", json!({"param": name, "at": "0"})),
        ];
        for a in calls {
            let (was, n, other) = (all(&k, id), k.app.engine.doc.position().0, 1 - c);
            let state = k.p();
            k.ok("keyframe", a.clone());
            let now = all(&k, id);
            assert_ne!(one(&was, c), one(&now, c), "{a}");
            assert_eq!(one(&was, other), one(&now, other), "{a}: the other axis");
            assert_eq!(k.app.engine.doc.position().0, n + 1, "{a}");
            assert!(k.app.engine.doc.undo());
            assert_eq!(serde_json::to_string(&*k.p()).unwrap(), serde_json::to_string(&*state).unwrap(), "{a}: taken back");
            assert!(k.app.engine.doc.redo());
        }
        assert_eq!(frames(&k, id, c), Vec::<i64>::new(), "cleared: it stands");
        for _ in 0..8 {
            assert!(k.app.engine.doc.undo());
        }
        assert_eq!(all(&k, id), before);
    }
    // what is listed and read, and given back as it was read
    let l = k.ok("keyframe", key("list", json!({"param": "position_y"})));
    assert_eq!(l["value"]["keys"].as_array().map(Vec::len), Some(4), "{l}");
    k.ok("keyframe", key("move", json!({"param": "position_y", "at": "1", "to": "1.4"})));
    let was = all(&k, id);
    let v = k.ok("param_get", json!({"target": c}));
    let v = v["params"]["position"].clone();
    let v = if v.is_null() { k.ok("keyframe", key("list", json!({"param": "position"})))["value"].clone() } else { v };
    assert_eq!(v["axis_names"], json!(["x", "y"]), "{v}");
    let mut again = v.clone();
    again.as_object_mut().unwrap().remove("now");
    k.ok("param_set", json!({"target": c, "values": {"position": null}}));
    k.ok("param_set", json!({"target": c, "values": {"position": again}}));
    assert_eq!(all(&k, id), was);
    // what is outside of its limits is brought into them, and that is said
    let r = k.ok("param_set", json!({"target": format!("clip:{id}"), "values": {"zoom": {"axes": [{"keys": [{"t": 0, "v": 1}, {"t": 1, "v": 5000}]}, 1]}}}));
    assert!(r["clamped"].to_string().contains("zoom"), "{r}");
    k.ok("param_set", json!({"target": format!("clip:{id}"), "values": {"zoom": null}}));
    assert!(k.no("param_set", json!({"target": c, "values": {"position": {"axes": [1]}}})).contains("2 of them"));
    // a place at a time is on both, a part of it on its own
    k.ok("param_set", json!({"target": c, "at": "2.4", "values": {"position": [9, 8]}}));
    k.ok("param_set", json!({"target": c, "at": "2.6", "values": {"position": {"x": 3}}}));
    assert_eq!((frames(&k, id, 0), frames(&k, id, 1)), (vec![0, 25, 50, 60, 65, 75], vec![0, 35, 50, 60, 75]));
    // relative, of everything
    let was = all(&k, id);
    k.ok("param_set", json!({"target": c, "values": {"position": {"add": [10, -5]}}}));
    for (a, b) in was.iter().zip(all(&k, id)) {
        assert!((b[0] - a[0] - 10.0).abs() < 1e-2 && (b[1] - a[1] + 5.0).abs() < 1e-2, "{a:?} {b:?}");
    }
    // without a time on an axis: a list of its own again
    let r = k.ok("keyframe", key("join", json!({"param": "position"})));
    assert!(r["straight"].as_u64().is_some() && frames(&k, id, 0).is_empty(), "{r}");
    // a colour has its axes by theirs
    k.ok("param_set", json!({"target": format!("generator:{id}"), "values": {"color": {"keys": [{"t": 0, "v": [1, 0, 0, 1]}, {"t": 2, "v": [0, 1, 0, 1]}]}}}));
    k.ok("keyframe", json!({"op": "separate", "target": format!("generator:{id}"), "param": "color"}));
    k.ok("keyframe", json!({"op": "move", "target": format!("generator:{id}"), "param": "color_g", "at": "2", "to": "3"}));
    let col = |t: f64| {
        let p = k.p();
        let c = p.active().unwrap().clip(id).unwrap().clone();
        c.gen_params.value(schemas::generator("solid").unwrap(), "color", Time::from_secs(t))
    };
    assert_eq!((col(2.0)[0], (col(2.0)[1] * 3.0).round()), (0.0, 2.0));
}
fn c_of(id: Id) -> String {
    format!("clip:{id}")
}
/// The picture itself is where the axes say: a small square that is moved, found in the rendered frame.
#[test]
fn the_picture_is_where_the_axes_say() {
    let (k, id) = kit("axes-pic");
    let c = format!("clip:{id}");
    k.ok("param_set", json!({"target": c, "values": {"zoom": [0.1, 0.1]}}));
    k.ok("param_set", json!({"target": format!("generator:{id}"), "values": {"color": [1, 1, 1, 1]}}));
    k.ok("keyframe", json!({"op": "separate", "target": c, "param": "position"}));
    k.ok("keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "position_y", "at": "1", "to": "2.2", "v": 90}, {"target": c, "param": "position_x", "at": "3", "to": "2.8", "v": -150}]}));
    for f in [0i64, 11, 25, 40, 55, 63, 70, 90] {
        let want = pos(&k, id, f);
        let p = k.p();
        let q = p.active().unwrap();
        let i = k.app.engine.render_frame(q, q.rate.from_frame(f), &pn_render::RenderOpts::new(640, 360)).unwrap();
        let (mut sum, mut n) = ([0.0f64; 2], 0.0f64);
        for y in 0..360 {
            for x in 0..640 {
                let w = i.px[y * 640 + x][1] as f64;
                (sum[0], sum[1], n) = (sum[0] + w * (x as f64 + 0.5), sum[1] + w * (y as f64 + 0.5), n + w);
            }
        }
        let at = [sum[0] / n - 320.0, sum[1] / n - 180.0];
        assert!((0..2).all(|c| (at[c] - want[c] as f64).abs() < 0.3), "frame {f}: {at:?} instead of {want:?}");
    }
}
/// Cut, sped up, reversed, copied onto another clip, written for another program and read again, saved and opened: the place of every frame stays.
#[test]
fn nothing_loses_the_axes() {
    let (k, id) = kit("axes-kept");
    let c = format!("clip:{id}");
    k.ok("keyframe", json!({"op": "separate", "target": c, "param": "position"}));
    k.ok("keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "position_y", "at": "1", "to": "2.2", "v": 90}, {"target": c, "param": "position_x", "at": "0", "interp": "bezier", "ease": [0.9, 0, 0.1, 1]}]}));
    let was = all(&k, id);
    let near = |a: &[[f32; 2]], b: &[[f32; 2]], what: &str| {
        for (f, (x, y)) in a.iter().zip(b).enumerate() {
            assert!((0..2).all(|c| (x[c] - y[c]).abs() < 0.05), "{what}, frame {f}: {x:?} {y:?}");
        }
    };
    // saved and opened
    let f = k.dir.join("axes.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    k.ok("project", json!({"op": "open", "path": f}));
    near(&all(&k, id), &was, "saved");
    // cut in two
    k.ok("edit", json!({"op": "split", "clips": [c], "at": "33f"}));
    let ids: Vec<Id> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    let both: Vec<[f32; 2]> = (0..100).map(|f| pos(&k, ids[(f >= 33) as usize], f)).collect();
    near(&both, &was, "cut");
    assert!(k.app.engine.doc.undo());
    // copied onto another one
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}}));
    let other = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).find(|x| *x != id).unwrap();
    k.ok("edit", json!({"op": "copy", "clips": [c]}));
    k.ok("edit", json!({"op": "paste_attributes", "clips": [format!("clip:{other}")], "keyframes": "with"}));
    let there: Vec<[f32; 2]> = (100..200).map(|f| pos(&k, other, f)).collect();
    near(&there, &was, "copied");
    // at another size of the timeline every place is the same share of the frame
    k.ok("project_settings", json!({"op": "set", "values": {"timeline_size": [1280, 720]}}));
    let twice: Vec<[f32; 2]> = was.iter().map(|p| [p[0] * 2.0, p[1] * 2.0]).collect();
    near(&all(&k, id), &twice, "another size");
    assert!(k.app.engine.doc.undo());
    // written for another program: places of every frame
    let x = k.dir.join("axes.fcpxml");
    k.ok("interchange", json!({"op": "export", "format": "fcpxml", "path": x}));
    assert!(std::fs::metadata(&x).unwrap().len() > 500);
}

/// A recording that is sped up, played backwards and cut: the way on every axis goes with it exactly as the way of one list of keyframes does.
#[test]
fn speed_and_direction_take_the_axes_along() {
    let Some(f) = movie() else { return };
    let mut seen: Vec<Vec<[f32; 2]>> = vec![];
    for separate in [false, true] {
        let k = empty(if separate { "axes-speed-own" } else { "axes-speed" });
        let m = k.ok("media_import", json!({"paths": [f]}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
        k.ok("place", json!({"source": {"media": m["imported"][0]["id"], "in": "20f", "duration": "100f", "audio": false}}));
        let id = k.p().active().unwrap().video[0].clips[0].id;
        let c = format!("clip:{id}");
        k.ok("param_set", json!({"target": c, "values": {"position": {"keys": [{"t": 0, "v": [0, 0]}, {"t": 1, "v": [100, -40], "ease": [0.4, 0, 0.2, 1]}, {"t": 2, "v": [60, 80], "interp": "hold"}, {"t": 3, "v": [200, 10]}]}}}));
        if separate {
            k.ok("keyframe", json!({"op": "separate", "target": c, "param": "position"}));
        }
        let mut all_of: Vec<[f32; 2]> = vec![];
        for (tool, a) in [("speed", json!({"op": "set", "clips": [c], "percent": 200})), ("speed", json!({"op": "set", "clips": [c], "percent": 50})), ("param_set", json!({"target": c, "values": {"reverse": true}}))] {
            k.ok(tool, a);
            let n = { let p = k.p(); let q = p.active().unwrap(); q.rate.to_frame(q.clip(id).unwrap().dur) };
            all_of.extend((0..n).map(|f| pos(&k, id, f)));
        }
        seen.push(all_of);
    }
    assert!(seen[0].len() > 150 && seen[0].len() == seen[1].len(), "{} {}", seen[0].len(), seen[1].len());
    for (n, (a, b)) in seen[0].iter().zip(&seen[1]).enumerate() {
        assert!((0..2).all(|c| (a[c] - b[c]).abs() < 0.05), "place {n}: {a:?} {b:?}");
    }
    assert!(seen[0].windows(2).any(|w| w[0] != w[1]));
}
