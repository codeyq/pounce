//! clip-mask by command: an outline of a clip is made, changed, keyed, moved and taken away as one of an effect is, it is seen in the picture, one step
//! takes it back, and what is refused says why.
mod cutting;
use cutting::*;
use pn_base::*;
use serde_json::json;

const W: usize = 320;
const H: usize = 180;
/// Share of the picture that is seen: it is white, what lies behind is black.
fn seen(f: &Film, at: i64) -> f64 {
    f.picture(at).iter().map(|c| c[1] as f64).sum::<f64>() / (W * H) as f64
}
#[test]
fn outlines_of_a_clip() {
    let f = picture_film("mask", 25, (W, H), (W as u32, H as u32), |_, _, _| [1.0; 3]);
    let state = || serde_json::to_string(&f.clip()).unwrap();
    let plain = state();
    assert_eq!(f.call("mask", json!({"op": "get", "target": f.clip}))["shapes"], json!([]));
    assert!(f.no("mask", json!({"op": "set", "target": f.clip, "shape": "1", "invert": true})).contains("has no outline"));
    let o = f.call("mask", json!({"op": "add", "target": f.clip, "shape": "rectangle"}));
    let (id, fx) = (o["shape"].to_string(), o["fx"].as_str().unwrap().to_string());
    assert_eq!(f.clip().fx.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["mask"]);
    assert!((seen(&f, 3) - 0.16).abs() < 1e-3, "{}", seen(&f, 3));
    // a second one lies in the same effect, and one step takes it away
    let b = f.call("mask", json!({"op": "add", "target": f.clip, "shape": "path", "points": [[0.8, 0.1], [0.95, 0.1], [0.95, 0.9], [0.8, 0.9]], "op_with": "add"}));
    assert_eq!((b["fx"].as_str(), f.clip().fx.len(), f.clip().fx[0].masks.len()), (Some(fx.as_str()), 1, 2));
    assert!((seen(&f, 3) - 0.28).abs() < 1e-3, "{}", seen(&f, 3));
    f.undo();
    assert_eq!(f.clip().fx[0].masks.len(), 1);
    // every property
    f.call("mask", json!({"op": "set", "target": f.clip, "shape": id, "expand": 54}));
    // (54 of 1080 lines are 9 of 180: 128 x 72 becomes 146 x 90, its corners round)
    let want = (146.0 * 90.0 - (4.0 - std::f64::consts::PI) * 81.0) / (W * H) as f64;
    assert!((seen(&f, 3) - want).abs() < 2e-3, "{} {want}", seen(&f, 3));
    f.call("mask", json!({"op": "set", "target": f.clip, "shape": id, "expand": 0, "invert": true, "opacity": 0.5}));
    // (half of what is inside of it goes: 0.16 of the picture)
    assert!((seen(&f, 3) - 0.92).abs() < 2e-3, "{}", seen(&f, 3));
    f.undo();
    f.undo();
    f.call("mask", json!({"op": "set", "target": f.clip, "shape": id, "feather": [0, 108]}));
    // a band of 18 pixels around it that falls evenly: the mean of it is half (corners a little less)
    assert!(seen(&f, 3) > 0.16 + 0.5 * 2.0 * 18.0 * (128.0 + 72.0) / (W * H) as f64 * 0.9, "{}", seen(&f, 3));
    f.undo();
    // keyed: at the first frame wide, at the last one narrow
    f.call("mask", json!({"op": "set", "target": f.clip, "shape": id, "points": [[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]], "key": true, "at": "0f"}));
    f.call("mask", json!({"op": "set", "target": f.clip, "shape": id, "points": [[0.4, 0.4], [0.6, 0.4], [0.6, 0.6], [0.4, 0.6]], "key": true, "at": "20f"}));
    for (at, want) in [(0, 0.64), (10, 0.25), (20, 0.04)] {
        assert!((seen(&f, at) - want).abs() < 4e-3, "{at}: {} {want}", seen(&f, at));
    }
    // moved and faded as a whole, with keyframes
    f.call("mask", json!({"op": "place", "target": f.clip, "values": {"opacity": 1.0}, "key": true, "at": "0f"}));
    f.call("mask", json!({"op": "place", "target": f.clip, "values": {"opacity": 0.5}, "key": true, "at": "20f"}));
    assert!((seen(&f, 20) - 0.02).abs() < 2e-3 && (seen(&f, 10) - 0.25 * 0.75).abs() < 6e-3, "{} {}", seen(&f, 20), seen(&f, 10));
    for (a, why) in [
        (json!({"op": "place", "target": f.clip, "values": {"size": [1, 1]}}), "moved as a whole"),
        (json!({"op": "set", "target": f.clip, "shape": id, "expand": 90000}), "expand"),
        (json!({"op": "set", "target": f.clip, "shape": "99999", "invert": true}), "has no outline"),
        (json!({"op": "add", "target": f.clip, "shape": "path"}), "points"),
    ] {
        let e = f.no("mask", a);
        assert!(e.contains(why), "{e}");
    }
    // the last outline takes the effect along
    f.call("mask", json!({"op": "delete", "target": f.clip, "shape": id}));
    assert!(f.clip().fx.is_empty());
    while state() != plain {
        f.undo();
    }
    assert!((seen(&f, 3) - 1.0).abs() < 1e-3);
}
/// An outline of any effect of the clip limits that effect.
#[test]
fn outlines_of_an_effect() {
    let f = picture_film("maskfx", 2, (W, H), (W as u32, H as u32), |_, _, _| [1.0; 3]);
    f.call("fx", json!({"op": "add", "target": f.clip, "type": "invert"}));
    let fx = format!("fx:{}", f.clip().fx[0].id);
    assert!(seen(&f, 0) < 1e-3);
    f.call("mask", json!({"op": "add", "target": fx, "shape": "ellipse", "points": null}));
    let want = 1.0 - std::f64::consts::PI * 0.2 * 0.2;
    assert!((seen(&f, 0) - want).abs() < 2e-3, "{} {want}", seen(&f, 0));
}
#[test]
fn sound_has_no_outline() {
    let k = kit();
    let e = k.no("mask", json!({"op": "add", "target": c(k.a[0]), "shape": "ellipse"}));
    assert!(e.contains("is sound"), "{e}");
    k.once("mask", json!({"op": "add", "target": c(k.v[0]), "shape": "ellipse"}));
    assert_eq!(k.clip(k.v[0]).fx.len(), 1);
    let _ = Time::ZERO;
}
/// How much wider than its points an outline is goes over time by itself, as the row of the Inspector keys it.
#[test]
fn expand_is_keyed_by_itself() {
    let f = picture_film("mask-expand", 25, (W, H), (W as u32, H as u32), |_, _, _| [1.0; 3]);
    let id = f.call("mask", json!({"op": "add", "target": f.clip, "shape": "rectangle"}))["shape"].to_string();
    f.call("mask", json!({"op": "set", "target": f.clip, "shape": id, "expand": 0, "key": true, "at": "0f"}));
    f.call("mask", json!({"op": "set", "target": f.clip, "shape": id, "expand": 54, "key": true, "at": "20f"}));
    let m = f.clip().fx[0].masks[0].clone();
    assert_eq!((m.states.len(), m.states.iter().map(|s| s.expand).collect::<Vec<_>>()), (2, vec![0.0, 54.0]));
    let of = |px: f64| ((128.0 + 2.0 * px) * (72.0 + 2.0 * px) - (4.0 - std::f64::consts::PI) * px * px) / (W * H) as f64;
    for (at, px) in [(0, 0.0), (10, 4.5), (20, 9.0)] {
        assert!((seen(&f, at) - of(px)).abs() < 3e-3, "{at}: {} {}", seen(&f, at), of(px));
    }
    let e = f.no("mask", json!({"op": "set", "target": f.clip, "shape": id, "invert": true, "key": true, "at": "3f"}));
    assert!(e.contains("points or expand"), "{e}");
}
