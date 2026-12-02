//! Presets of parts of a node: windows (color-window-combine) and zones (color-hdr-wheels) of one project put onto nodes of another give the same picture;
//! those that come with Pounce are there, and stay.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

fn film(k: &Kit, size: [u32; 2]) -> (Id, Id) {
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": size}));
    let c: Id = k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}))["node"].as_u64().unwrap();
    (c, n)
}
fn node(k: &Kit, (c, n): (Id, Id)) -> Node {
    k.app.project().active().unwrap().clip(c).unwrap().grade.as_ref().unwrap().node(n).unwrap().clone()
}
fn picture(k: &Kit, at: f64) -> Vec<[f32; 4]> {
    let q = k.app.engine.active().unwrap();
    k.app.engine.render_frame(&q, Time::from_secs(at), &pn_render::RenderOpts::new(64, 36)).unwrap().px
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0, f32::max)
}
#[test]
fn windows_and_zones_go_to_another_project() {
    let _home = pn_base::Home::new();
    let a = empty("node-presets-a");
    let (c, n) = film(&a, [640, 360]);
    let addr = format!("node:{c}/{n}");
    a.ok("param_set", json!({"target": addr, "values": {"exposure": 1.0, "hdr_light": [0.1, -0.05, 0.4, 1.2], "hdr_ranges": [-5, -2, 0.5, 0.4], "hdr_ranges2": [-0.5, 2, 4.5, 0]}}));
    a.ok("grade_node", json!({"op": "window_add", "node": addr, "shape": "circle", "values": {"center": [0.4, 0.5], "size": [0.6, 0.5], "softness": [0.1, 0.2, 0.1, 0.1]}, "name": "Face"}));
    a.ok("grade_node", json!({"op": "window_add", "node": addr, "shape": "linear", "values": {"center": [0.7, 0.4], "size": [0.3, 0.6]}, "combine": "subtract", "invert": true}));
    let want = picture(&a, 0.5);
    a.ok("grade_node", json!({"op": "preset_save", "node": addr, "name": "Two windows"}));
    a.ok("grade_node", json!({"op": "preset_save", "node": addr, "name": "My zones", "params": ["hdr"]}));
    let l = a.ok("grade_node", json!({"op": "presets"}))["presets"].as_array().unwrap().clone();
    assert_eq!(l[..2].iter().map(|p| (p["name"].as_str().unwrap(), p["delivered"].as_bool().unwrap(), p["windows"].as_u64().unwrap())).collect::<Vec<_>>(), [("Two windows", false, 2), ("My zones", false, 0)]);
    assert!(l.iter().filter(|p| p["delivered"] == true).count() >= 10);
    // another project of another size: the part, and nothing but it
    let b = empty("node-presets-b");
    let (d, m) = film(&b, [1280, 720]);
    let to = format!("node:{d}/{m}");
    b.ok("param_set", json!({"target": to, "values": {"exposure": 1.0, "saturation": 1.0}}));
    b.ok("grade_node", json!({"op": "preset_apply", "node": to, "name": "Two windows"}));
    b.ok("grade_node", json!({"op": "preset_apply", "targets": [to], "name": "My zones"}));
    assert!(far(&picture(&b, 0.5), &want) < 2e-3, "{}", far(&picture(&b, 0.5), &want));
    let (x, y) = (node(&a, (c, n)), node(&b, (d, m)));
    assert_eq!(x.windows.iter().map(|w| (w.name.clone(), w.kind, w.op, w.invert, w.params.clone())).collect::<Vec<_>>(), y.windows.iter().map(|w| (w.name.clone(), w.kind, w.op, w.invert, w.params.clone())).collect::<Vec<_>>());
    // put on again it takes the place of what is there; one step
    let steps = b.app.engine.doc.position().0;
    b.ok("grade_node", json!({"op": "preset_apply", "node": to, "name": "Vignette"}));
    assert_eq!((node(&b, (d, m)).windows.len(), b.app.engine.doc.position().0), (1, steps + 1));
    assert_eq!(node(&b, (d, m)).params.value(schemas::node(), "exposure", Time::ZERO)[0], 1.0);
    b.ok("grade_node", json!({"op": "preset_apply", "node": to, "name": "Zones for HDR"}));
    assert_eq!(node(&b, (d, m)).params.value(schemas::node(), "hdr_ranges", Time::ZERO), [-6.0, -3.0, 0.0, 0.75]);
    // the vignette is dark outside alone
    b.ok("param_set", json!({"target": to, "values": {"exposure": -2.0, "hdr_light": null}}));
    let with = picture(&b, 0.5);
    b.ok("grade_node", json!({"op": "set", "node": to, "values": {"enabled": false}}));
    let without = picture(&b, 0.5);
    let at = |p: &[[f32; 4]], x: usize, y: usize| p[y * 64 + x][1];
    let corners: Vec<(f32, f32)> = [(1, 1), (62, 1), (1, 34), (62, 34)].iter().map(|(x, y)| (at(&with, *x, *y), at(&without, *x, *y))).filter(|c| c.1 > 0.2).collect();
    assert!((at(&with, 32, 18) - at(&without, 32, 18)).abs() < 1e-3 && !corners.is_empty() && corners.iter().all(|c| c.0 < c.1 * 0.8), "{} {}; {corners:?}", at(&with, 32, 18), at(&without, 32, 18));
    // a window that moves is kept as it is at the head: what is kept holds still
    let w = node(&a, (c, n)).windows[0].id;
    for (t, v) in [("0s", [0.4, 0.5]), ("1s", [0.8, 0.5])] {
        a.ok("keyframe", json!({"op": "add", "target": format!("window:{w}"), "param": "center", "at": t, "value": v}));
    }
    a.ok("grade_node", json!({"op": "preset_save", "node": addr, "name": "Two windows", "overwrite": true}));
    b.ok("grade_node", json!({"op": "preset_apply", "node": to, "name": "Two windows"}));
    let got = node(&b, (d, m)).windows[0].params.clone();
    assert!(!got.animated("center") && got.value(schemas::window(), "center", Time::ZERO)[..2] == [0.4, 0.5]);
    // refused, with the reason
    for (v, says) in [
        (json!({"op": "preset_save", "node": addr, "name": "Two windows"}), "already"),
        (json!({"op": "preset_save", "node": addr, "name": "Vignette"}), "comes with Pounce"),
        (json!({"op": "preset_save", "node": addr, "name": "X", "params": ["nothing"]}), "no 'nothing'"),
        (json!({"op": "preset_apply", "node": addr, "name": "Nobody"}), "Presets: Two windows, My zones"),
        (json!({"op": "preset_remove", "name": "Vignette"}), "stays"),
        (json!({"op": "preset_remove", "name": "Nobody"}), "no preset 'Nobody'"),
    ] {
        let e = a.no("grade_node", v);
        assert!(e.contains(says), "{says}: {e}");
    }
    b.ok("grade_node", json!({"op": "window_remove", "window": format!("window:{}", node(&b, (d, m)).windows[0].id)}));
    b.ok("grade_node", json!({"op": "window_remove", "window": format!("window:{}", node(&b, (d, m)).windows[0].id)}));
    let e = b.no("grade_node", json!({"op": "preset_save", "node": to, "name": "None"}));
    assert!(e.contains("no windows"), "{e}");
    a.ok("grade_node", json!({"op": "preset_remove", "name": "My zones"}));
    let names: Vec<Value> = b.ok("grade_node", json!({"op": "presets"}))["presets"].as_array().unwrap().iter().filter(|p| p["delivered"] == false).map(|p| p["name"].clone()).collect();
    assert_eq!(names, [json!("Two windows")]);
}
