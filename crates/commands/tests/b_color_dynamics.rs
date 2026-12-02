//! color-dynamics, color-roto, color-mesh-warp by commands: keys of curves, of the points of a window and of a whole node; they are moved, removed, retimed, copied
//! and taken back like every other; warps are set, told, and read from the picture.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

struct F {
    k: Kit,
    c: Id,
    n: Id,
    _home: pn_base::Home,
}
fn made(name: &str) -> F {
    let _home = pn_base::Home::new();
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    let c: Id = k.ok("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "4s"}, "mode": "append"}))["video"][0].as_str().unwrap()[5..].parse().unwrap();
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{c}")}))["node"].as_u64().unwrap();
    F { k, c, n, _home }
}
impl F {
    fn addr(&self) -> String {
        format!("node:{}/{}", self.c, self.n)
    }
    fn node(&self) -> Node {
        self.k.p().active().unwrap().clip(self.c).unwrap().grade.as_ref().unwrap().node(self.n).unwrap().clone()
    }
    fn picture(&self, at: f64) -> Vec<[f32; 4]> {
        let q = self.k.app.engine.active().unwrap();
        self.k.app.engine.render_frame(&q, Time::from_secs(at), &pn_render::RenderOpts::new(64, 36)).unwrap().px
    }
    fn steps(&self) -> usize {
        self.k.app.engine.doc.position().0
    }
    fn keys(&self, id: &str) -> Vec<f64> {
        self.node().params.keys(id).map(|k| k.iter().map(|k| k.t.secs()).collect()).unwrap_or_default()
    }
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0, f32::max)
}
#[test]
fn curves_have_keys() {
    let f = made("curve-keys");
    let k = &f.k;
    let set = |at: Option<&str>, pts: Value| {
        let mut a = json!({"op": "set_curve", "targets": [f.addr()], "curve": "y", "points": pts});
        if let Some(t) = at {
            a["at"] = json!(t)
        }
        k.ok("grade", a)
    };
    let line = |a: f64, b: f64| json!([[0, a], [1, b]]);
    // the picture of one line that stands still
    let still = |a: f64, b: f64| {
        let f = made("curve-still");
        f.k.ok("grade", json!({"op": "set_curve", "targets": [f.addr()], "curve": "y", "points": line(a, b)}));
        f.picture(1.0)
    };
    set(None, line(0.0, 1.0));
    let before = f.steps();
    k.ok("keyframe", json!({"op": "add", "target": f.addr(), "param": "curve_shape", "at": "0s"}));
    assert_eq!(f.steps(), before + 1);
    let first = f.picture(0.0);
    set(Some("2s"), line(0.2, 0.6));
    assert_eq!(f.keys("curve_shape"), [0.0, 2.0]);
    assert!(far(&f.picture(0.0), &first) < 1e-4, "the first is what it was");
    // half way the curve is half way, and so a quarter of the way
    let (a, b) = (f.picture(0.0), f.picture(2.0));
    assert!(far(&a, &b) > 0.05 && far(&b, &still(0.2, 0.6)) < 2e-3, "{}", far(&b, &still(0.2, 0.6)));
    for (t, k) in [(0.48, 0.24), (1.0, 0.5)] {
        let d = far(&f.picture(t), &still(0.2 * k, 1.0 - 0.4 * k));
        assert!(d < 2e-3 && far(&f.picture(t), &a) > 0.01, "at {t}: {d}");
    }
    // between them a change is a key of its own; without a time all of them have it
    set(Some("1s"), json!([[0, 0.2], [1, 1]]));
    assert_eq!(f.keys("curve_shape"), [0.0, 1.0, 2.0]);
    k.ok("grade", json!({"op": "set_curve", "targets": [f.addr()], "curve": "r", "points": [[0, 0.1], [1, 0.9]]}));
    let n = f.node();
    assert!(n.shapes.len() == 3 && n.shapes.iter().all(|c| c.r == [[0.0, 0.1], [1.0, 0.9]]) && n.shapes[1].y == [[0.0, 0.2], [1.0, 1.0]]);
    // a point is seen between two keys as well: what the window shows and takes as the beginning of a change
    let c = pn_commands::tools::shape_keys::curves_at(&n, Time::SECOND / 2);
    assert!(c.y.iter().all(|p| (p[1] - (pn_color::eval_curve(&n.shapes[0].y, p[0], false, p[0]) + pn_color::eval_curve(&n.shapes[1].y, p[0], false, p[0])) / 2.0).abs() < 1e-5) && c.y.len() >= 2, "{:?}", c.y);
    // moved, eased, removed; what one key had is not passed any more
    k.ok("keyframe", json!({"op": "move", "target": f.addr(), "param": "curve_shape", "at": "1s", "to": "1.4s"}));
    k.ok("keyframe", json!({"op": "ease", "target": f.addr(), "param": "curve_shape", "at": "0s", "interp": "hold"}));
    assert_eq!(f.keys("curve_shape"), [0.0, 1.4, 2.0]);
    assert!(far(&f.picture(1.36), &f.picture(0.04)) < 1e-3, "held until the next key");
    k.ok("keyframe", json!({"op": "remove", "target": f.addr(), "param": "curve_shape", "at": "1.4s"}));
    k.ok("keyframe", json!({"op": "ease", "target": f.addr(), "param": "curve_shape", "at": "0s", "interp": "linear"}));
    assert_eq!(f.keys("curve_shape"), [0.0, 2.0]);
    k.ok("grade", json!({"op": "set_curve", "targets": [f.addr()], "curve": "r", "points": []}));
    assert!(far(&f.picture(1.0), &still(0.1, 0.8)) < 2e-3, "{}", far(&f.picture(1.0), &still(0.1, 0.8)));
    k.ok("grade", json!({"op": "set_curve", "targets": [f.addr()], "curve": "r", "points": [[0, 0.1], [1, 0.9]]}));
    // cut in two: both parts go on with their keys; copied onto another node with them, or as it is at the head
    let was = [f.picture(0.4), f.picture(1.6)];
    k.ok("edit", json!({"op": "split", "clips": [format!("clip:{}", f.c)], "at": "1s"}));
    assert!(far(&f.picture(0.4), &was[0]) < 1e-4 && far(&f.picture(1.6), &was[1]) < 1e-4);
    k.app.engine.doc.undo();
    let other = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{}", f.c)}))["node"].as_u64().unwrap();
    let at = |i: Id| k.p().active().unwrap().clip(f.c).unwrap().grade.as_ref().unwrap().node(i).unwrap().clone();
    k.ok("grade_node", json!({"op": "copy_to", "from": f.addr(), "targets": [format!("node:{}/{other}", f.c)]}));
    assert!(at(other).shapes == f.node().shapes && at(other).params.keys("curve_shape") == f.node().params.keys("curve_shape"));
    k.ok("grade_node", json!({"op": "copy_to", "from": f.addr(), "targets": [format!("node:{}/{other}", f.c)], "keyframes": "without", "params": ["curves"]}));
    assert!(at(other).shapes.is_empty() && !at(other).params.animated("curve_shape") && at(other).curves.r == [[0.0, 0.1], [1.0, 0.9]]);
    // a number is no curve
    let e = k.no("keyframe", json!({"op": "add", "target": f.addr(), "param": "curve_shape", "at": "0.5s", "value": 3}));
    assert!(e.contains("no number"), "{e}");
    // the file has all of it
    let p: Project = serde_json::from_value(serde_json::to_value(&*k.p()).unwrap()).unwrap();
    assert_eq!(p.active().unwrap().clip(f.c).unwrap().grade, k.p().active().unwrap().clip(f.c).unwrap().grade);
}
#[test]
fn one_key_of_a_whole_node() {
    let f = made("node-keys");
    let k = &f.k;
    let e = k.no("keyframe", json!({"op": "add", "target": f.addr(), "at": "1s"}));
    assert!(e.contains("nothing is set"), "{e}");
    k.ok("param_set", json!({"target": f.addr(), "values": {"exposure": 0.5, "gain": [1.1, 1, 0.9, 1], "qual_on": true, "qual_mode": "luma", "curve_mix": [50, 100, 100, 100]}}));
    k.ok("grade", json!({"op": "set_curve", "targets": [f.addr()], "curve": "y", "points": [[0, 0.1], [1, 1]]}));
    let w = k.ok("grade_node", json!({"op": "window_add", "node": f.addr(), "shape": "circle", "values": {"center": [0.4, 0.5], "softness": [0.2, 0.2, 0, 0]}}))["window"].as_str().unwrap().to_string();
    let want = f.picture(1.0);
    let before = f.steps();
    let o = k.ok("keyframe", json!({"op": "add", "target": f.addr(), "at": "1s"}));
    assert_eq!((f.steps(), o["params"].as_u64()), (before + 1, Some(8)), "{o}");
    let n = f.node();
    for id in ["exposure", "gain", "qual_on", "qual_mode", "curve_mix", "curve_shape"] {
        assert_eq!(f.keys(id), [1.0], "{id}");
    }
    assert!(["center", "softness"].iter().all(|i| n.windows[0].params.keys(i).is_some_and(|k| k.len() == 1)));
    // what is a choice is held, what is a number goes
    assert_eq!((n.params.keys("qual_mode").unwrap()[0].interp, n.params.keys("exposure").unwrap()[0].interp), (Interp::Hold, Interp::Linear));
    assert!(far(&f.picture(1.0), &want) < 1e-4, "nothing is seen of it");
    // at another time everything at once: static keys hold until there, dynamic ones go
    k.ok("keyframe", json!({"op": "add", "target": f.addr(), "at": "2s", "interp": "linear"}));
    k.ok("param_set", json!({"target": f.addr(), "values": {"exposure": -1.0}, "at": "2s"}));
    assert_eq!(f.keys("exposure"), [1.0, 2.0]);
    let v = |t: f64| f.node().params.value(schemas::node(), "exposure", Time::from_secs(t))[0];
    assert!((v(1.5) + 0.25).abs() < 1e-3, "{}", v(1.5));
    k.ok("keyframe", json!({"op": "add", "target": f.addr(), "at": "1s", "interp": "hold"}));
    assert!((v(1.9) - 0.5).abs() < 1e-3 && (v(2.0) + 1.0).abs() < 1e-3, "{} {}", v(1.9), v(2.0));
    k.ok("keyframe", json!({"op": "remove", "target": f.addr(), "at": "2s"}));
    assert_eq!(f.keys("gain"), [1.0]);
    k.ok("keyframe", json!({"op": "clear", "target": f.addr()}));
    assert!(!f.node().params.any_animated() && !f.node().windows[0].params.any_animated());
    let _ = w;
    let e = k.no("keyframe", json!({"op": "add", "target": format!("clip:{}", f.c), "at": "1s"}));
    assert!(e.contains("param"), "{e}");
}
#[test]
fn outlines_have_keys() {
    let f = made("shape-keys");
    let k = &f.k;
    k.ok("param_set", json!({"target": f.addr(), "values": {"gain": [0, 0, 0, 1]}}));
    let tri = json!([[0.2, 0.2], [0.5, 0.2], [0.3, 0.7]]);
    let w = k.ok("grade_node", json!({"op": "window_add", "node": f.addr(), "shape": "polygon", "points": tri, "values": {"softness": [0, 0, 0, 0]}}))["window"].as_str().unwrap().to_string();
    k.ok("keyframe", json!({"op": "add", "target": w, "param": "shape", "at": "0s"}));
    k.ok("grade_node", json!({"op": "window_set", "window": w, "points": [[0.5, 0.4], [0.9, 0.4], [0.7, 0.9]], "at": "2s"}));
    let win = || f.node().windows[0].clone();
    assert_eq!(win().shapes.len(), 2);
    let mid = win().points_at(Time::SECOND).into_owned();
    for (p, q) in mid.iter().zip([[0.35f32, 0.3], [0.7, 0.3], [0.5, 0.8]]) {
        assert!((p[0] - q[0]).abs() < 1e-5 && (p[1] - q[1]).abs() < 1e-5, "{mid:?}");
    }
    let dark = |t: f64, x: usize, y: usize| f.picture(t)[y * 64 + x][1] < 0.01;
    assert!(dark(0.0, 20, 12) && !dark(0.0, 46, 20) && dark(2.0, 46, 20) && !dark(2.0, 20, 12));
    // a track moves the outline that is there; its box and its middle are those of the moment
    let region = |t: f64| pn_vision::geom::Tracked::of(&win(), Time::from_secs(t), 16.0 / 9.0).center;
    assert!((region(0.0)[1] - 1.1 / 3.0).abs() < 1e-5 && (region(2.0)[1] - 1.7 / 3.0).abs() < 1e-5, "{:?} {:?}", region(0.0), region(2.0));
    // another number of corners: the nearer one is there; without a time there is one outline again
    k.ok("grade_node", json!({"op": "window_set", "window": w, "points": [[0.1, 0.1], [0.4, 0.1], [0.4, 0.4], [0.1, 0.4]], "at": "3s"}));
    assert_eq!((win().points_at(Time::from_secs(2.4)).len(), win().points_at(Time::from_secs(2.6)).len()), (3, 4));
    k.ok("grade_node", json!({"op": "window_set", "window": w, "points": tri}));
    assert!(win().shapes.is_empty() && !win().params.animated("shape") && win().points.len() == 3);
    // what has no points has none
    let c = k.ok("grade_node", json!({"op": "window_add", "node": f.addr(), "shape": "circle"}))["window"].as_str().unwrap().to_string();
    for (tool, a) in [("keyframe", json!({"op": "add", "target": c, "param": "shape", "at": "1s"})), ("grade_node", json!({"op": "window_set", "window": c, "points": tri, "at": "1s"}))] {
        let e = k.no(tool, a);
        assert!(e.contains("no points"), "{e}");
    }
    let e = k.no("grade_node", json!({"op": "window_set", "window": w, "values": {"opacity": 0.5}, "at": "1s"}));
    assert!(e.contains("at is of points"), "{e}");
}
#[test]
fn warps_are_set_told_and_read_from_the_picture() {
    let f = made("warp");
    let k = &f.k;
    k.ok("param_set", json!({"target": format!("generator:{}", f.c), "values": {"color_a": "#c04020", "color_b": "#c04020"}}));
    let before = f.picture(0.5);
    let o = k.ok("grade", json!({"op": "warp", "node": f.addr(), "xy": [0.5, 0.5], "at": "0.5s"}));
    let h: Vec<f64> = o["hue_sat"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(h[1] > 0.3 && o["chroma_luma"][1].as_f64().unwrap() > 0.3, "{o}");
    let n0 = f.steps();
    k.ok("grade", json!({"op": "warp", "node": f.addr(), "points": [[h[0], h[1], h[0], 0.0], [h[0] + 0.3, 0.5]], "range": 0.4}));
    assert_eq!((f.steps(), f.node().warp.len(), f.node().warp[1].pin), (n0 + 1, 2, true));
    let after = f.picture(0.5);
    let mid = 18 * 64 + 32;
    let spread = |p: &[[f32; 4]]| p[mid][0].max(p[mid][1]).max(p[mid][2]) - p[mid][0].min(p[mid][1]).min(p[mid][2]);
    assert!(spread(&before) > 0.5 && spread(&after) < 0.2, "{:?} {:?}", before[mid], after[mid]);
    // told, with the mesh and how far it goes
    let o = k.ok("grade", json!({"op": "warp", "node": f.addr()}));
    assert_eq!((o["warps"][0]["points"].as_array().unwrap().len(), o["warps"][0]["mesh"].as_array().unwrap().len()), (2, 60));
    assert!(o["warps"][0]["share_of_the_way"].as_f64().unwrap() > 0.5);
    // added, replaced, the other plane beside it; taken away
    k.ok("grade", json!({"op": "warp", "node": f.addr(), "points": [[0.6, 0.4, 0.62, 0.4]], "mode": "add"}));
    k.ok("grade", json!({"op": "warp", "node": f.addr(), "plane": "chroma_luma", "points": [[0.2, 0.5, 0.2, 0.6]]}));
    assert_eq!(f.node().warp.len(), 4);
    k.ok("grade", json!({"op": "warp", "node": f.addr(), "points": [[0.6, 0.4, 0.62, 0.4]]}));
    assert_eq!(f.node().warp.iter().map(|w| w.plane).collect::<Vec<_>>(), [WarpPlane::ChromaLuma, WarpPlane::HueSat]);
    k.ok("grade", json!({"op": "warp", "node": f.addr(), "points": []}));
    k.ok("grade", json!({"op": "warp", "node": f.addr(), "plane": "chroma_luma", "points": []}));
    assert!(f.node().warp.is_empty() && far(&f.picture(0.5), &before) < 1e-4);
    for (a, why) in [
        (json!({"op": "warp", "node": f.addr(), "points": [[0.1, 0.2, 0.3]]}), "from, from, to, to"),
        (json!({"op": "warp", "node": f.addr(), "points": [[0.1, 9.0]]}), "saturation 0 to 1"),
        (json!({"op": "warp", "node": f.addr(), "points": [[0.1, 0.2]], "range": 9}), "range"),
        (json!({"op": "warp", "node": f.addr(), "points": (0..70).map(|i| json!([i as f64 / 100.0, 0.5])).collect::<Vec<_>>()}), "at most 64"),
    ] {
        let e = k.no("grade", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    // it goes with a copied node, and is keyed by its strength
    k.ok("grade", json!({"op": "warp", "node": f.addr(), "points": [[h[0], h[1], h[0], 0.0]]}));
    let other = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{}", f.c)}))["node"].as_u64().unwrap();
    k.ok("grade_node", json!({"op": "copy_to", "from": f.addr(), "targets": [format!("node:{}/{other}", f.c)]}));
    let g = k.p().active().unwrap().clip(f.c).unwrap().grade.clone().unwrap();
    assert_eq!(g.node(other).unwrap().warp, f.node().warp);
    k.ok("grade_node", json!({"op": "remove", "clip": format!("clip:{}", f.c), "node": other}));
    k.ok("keyframe", json!({"op": "add", "target": f.addr(), "param": "warp_mix", "at": "0s", "value": 0}));
    k.ok("keyframe", json!({"op": "add", "target": f.addr(), "param": "warp_mix", "at": "2s", "value": 100}));
    assert!(spread(&f.picture(0.0)) > 0.5 && spread(&f.picture(2.0)) < 0.25 && spread(&f.picture(1.0)) < spread(&f.picture(0.4)));
}
