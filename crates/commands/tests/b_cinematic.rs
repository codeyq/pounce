//! fmt-cinematic-depth: footage that was recorded with depth: where it is sharp and how wide the lens is open are edited afterwards.
mod cutting;
mod recorded;
use cutting::*;
use recorded::{Depth, Movie};
use serde_json::json;
use std::path::Path;

const W: usize = 640;
const H: usize = 384;
const DW: usize = 160;
const DH: usize = 96;
/// Fine stripes, upright and lying, brighter to the right: whatever is spread shows it.
fn stands(x: usize, y: usize) -> f32 {
    0.3 + 0.2 * (x as f32 / W as f32) + if (x / 3 + y / 4) % 2 == 0 { 0.2 } else { 0.0 }
}
/// Where what is near ends, of 160 columns.
fn edge(n: usize) -> usize {
    64 + 2 * n
}
fn movie(p: &Path, turned: u16, entry: [u8; 4]) {
    let far = entry == *b"deph";
    let frames: Vec<Vec<u8>> = (0..24).map(|_| recorded::grey((W, H), stands)).collect();
    let level = |v: f32| (16.0 + 219.0 * if far { 1.0 - v } else { v }).round() as u8;
    let depth = (0..24).map(|n| (0..DW * DH).map(|i| level(if i % DW < edge(n) { 0.9 } else { 0.3 })).collect()).collect();
    Movie { size: (W, H), rate: (24, 1), turned, depth: Some(Depth { entry, size: (DW, DH), frames: depth }), ..Default::default() }.write(p, &frames);
}
fn film(name: &str, turned: u16, entry: [u8; 4]) -> Film {
    let mut f = picture_film(name, 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    let size = if turned % 180 == 0 { [W, H] } else { [H, W] };
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "24", "size": size}));
    let p = f.dir.join("take.mov");
    movie(&p, turned, entry);
    f.media = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    f
}
type Px = Vec<[f32; 4]>;
fn apart(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}
/// The largest difference among the pixels that are asked for.
fn most(a: &Px, b: &Px, w: usize, of: impl Fn(usize, usize) -> bool) -> f32 {
    a.iter().zip(b).enumerate().filter(|(i, _)| of(i % w, i / w)).map(|(_, (x, y))| apart(x, y)).fold(0.0, f32::max)
}
/// The smallest share of the stripes that is left in a column of cells.
fn sharp(p: &Px, w: usize, x0: usize, x1: usize) -> f32 {
    let h = p.len() / w;
    let mut s = (f32::MAX, f32::MIN);
    for y in h / 2 - 12..h / 2 + 12 {
        for x in x0..x1 {
            let v = p[y * w + x][0];
            s = (s.0.min(v), s.1.max(v))
        }
    }
    s.1 - s.0
}
/// "aperture change alters blur only outside the focus mask".
#[test]
fn the_aperture_changes_only_what_is_out_of_focus() {
    for entry in [*b"dish", *b"deph"] {
        let f = film(&format!("cine-{}", entry[0]), 0, entry);
        let plain = f.picture(0);
        let e = edge(0) * 4;
        // in focus: what is near
        let o = f.call("param_set", json!({"target": f.clip, "values": {"aperture": 16, "point": [0.2, 0.5]}}));
        assert!(o["values"].is_object() || o["diff"].is_object(), "{o}");
        let (a, b) = {
            let a = f.picture(0);
            f.call("param_set", json!({"target": f.clip, "values": {"aperture": 4}}));
            (a, f.picture(0))
        };
        // what is in focus, away from where the edges of the map can lie: not a step of 16 bits
        let inside = most(&a, &b, W, |x, _| x + 40 < e);
        let kept = most(&plain, &b, W, |x, _| x + 40 < e);
        let outside = most(&a, &b, W, |x, _| x > e + 40);
        println!("{}: inside {inside:.6} {kept:.6}, outside {outside:.4}", String::from_utf8_lossy(&entry));
        assert!(inside < 1e-4 && kept < 1e-4 && outside > 0.02, "{inside} {kept} {outside}");
        // everywhere out of focus, more with a lens that is open wider
        let (none, some, wide) = (sharp(&plain, W, 500, 600), sharp(&a, W, 500, 600), sharp(&b, W, 500, 600));
        println!("stripes {none:.3} {some:.3} {wide:.3}");
        assert!(some < none * 0.7 && wide < some * 0.7, "{none} {some} {wide}");
        // in focus: what is far, the other way round
        f.call("param_set", json!({"target": f.clip, "values": {"point": [0.85, 0.5]}}));
        let c = f.picture(0);
        let kept = most(&plain, &c, W, |x, _| x > e + 150);
        assert!(kept < 1e-4 && sharp(&c, W, 40, 140) < none * 0.5, "far: {kept} {}", sharp(&c, W, 40, 140));
        // closed: the picture as it was recorded
        f.call("param_set", json!({"target": f.clip, "values": {"aperture": 0}}));
        assert_eq!(most(&plain, &f.picture(0), W, |_, _| true), 0.0);
        // what is near is near in both ways of saying it
        f.call("fx", json!({"op": "add", "clip": f.clip, "type": "depth", "values": {"edges": 0}}));
        let p = f.picture(0);
        let (near, far) = (p[H / 2 * W + 60][1], p[H / 2 * W + 580][1]);
        println!("map: {near:.3} {far:.3}");
        assert!((near - 0.9).abs() < 0.01 && (far - 0.3).abs() < 0.01, "{near} {far}");
    }
}
/// Every picture has the depth of its own moment, however the clip is cut, retimed and turned; the point moves by keys from thing to thing.
#[test]
fn depth_is_of_its_moment() {
    let f = film("cine-time", 0, *b"dish");
    f.call("param_set", json!({"target": f.clip, "values": {"aperture": 1.4, "point": [0.1, 0.5]}}));
    // where the stripes end, in columns of 160
    let ends = |p: &Px| (0..DW - 3).find(|c| sharp(p, W, c * 4, c * 4 + 12) < 0.1).unwrap() as i64;
    for n in [0usize, 7, 15, 23] {
        let (got, want) = (ends(&f.picture(n as i64)), edge(n) as i64);
        println!("frame {n}: {got} for {want}");
        assert!((got - want).abs() <= 4, "frame {n}: {got} for {want}");
    }
    // trimmed, slower, backwards
    f.call("trim", json!({"op": "ripple", "clip": f.clip, "edge": "head", "delta": "6f"}));
    assert!((ends(&f.picture(0)) - edge(6) as i64).abs() <= 4);
    f.call("speed", json!({"op": "set", "clips": [f.clip], "speed": 0.5}));
    assert!((ends(&f.picture(12)) - edge(12) as i64).abs() <= 4);
    // keys: between two of them both things are out of focus
    let f = film("cine-keys", 0, *b"dish");
    let n = f.app.engine.doc.position().0;
    f.call("param_set", json!({"target": f.clip, "values": {"aperture": 1.4}}));
    f.call("keyframe", json!({"op": "add", "target": f.clip, "param": "point", "at": "0f", "value": [0.1, 0.5]}));
    f.call("keyframe", json!({"op": "add", "target": f.clip, "param": "point", "at": "12f", "value": [0.9, 0.5]}));
    let (near, far) = ((20, 120), (520, 620));
    let all = |k: i64| { let p = f.picture(k); (sharp(&p, W, near.0, near.1), sharp(&p, W, far.0, far.1)) };
    let (a, m, b) = (all(0), all(6), all(12));
    println!("{a:?} {m:?} {b:?}");
    assert!(a.0 > 0.18 && a.1 < 0.08 && b.0 < 0.08 && b.1 > 0.18 && m.0 < 0.15 && m.1 < 0.15, "{a:?} {m:?} {b:?}");
    for _ in 0..3 {
        f.undo()
    }
    assert_eq!(f.app.engine.doc.position().0, n);
}
/// Upright takes: the depth is turned as the picture is.
#[test]
fn depth_is_turned_with_its_picture() {
    for turned in [90u16, 180, 270] {
        let f = film(&format!("cine-{turned}"), turned, *b"dish");
        let (w, h) = if turned == 180 { (W, H) } else { (H, W) };
        let plain = f.picture(0);
        // a point of the near side, as the picture is seen
        let at = match turned {
            90 => [0.5, 0.2],
            180 => [0.8, 0.5],
            _ => [0.5, 0.8],
        };
        f.call("param_set", json!({"target": f.clip, "values": {"aperture": 1.4, "point": at}}));
        let p = f.picture(0);
        // the same distance from the near end, whichever way the picture is turned
        let along = |x: usize, y: usize| match turned {
            90 => y,
            180 => w - 1 - x,
            _ => h - 1 - y,
        };
        let e = edge(0) * 4;
        let kept = most(&plain, &p, w, |x, y| along(x, y) + 40 < e);
        let changed = most(&plain, &p, w, |x, y| along(x, y) > e + 40);
        println!("{turned}: {kept:.6} {changed:.4}");
        assert!(kept < 1e-4 && changed > 0.05, "{turned}: {kept} {changed}");
    }
}
/// What cannot be is said; effects that go by depth take the recorded one, without a guess.
#[test]
fn what_has_no_depth_is_said() {
    let f = film("cine-fx", 0, *b"dish");
    let m: u64 = f.media.as_str().unwrap().strip_prefix("media:").unwrap().parse().unwrap();
    assert!(f.app.project().media[&m].depth_track().is_some());
    // the effect focus, of the same depth
    let plain = f.picture(0);
    f.call("fx", json!({"op": "add", "clip": f.clip, "type": "focus", "values": {"aperture": 1.4, "point": [0.2, 0.5], "edges": 0}}));
    let p = f.picture(0);
    let e = edge(0) * 4;
    assert!(most(&plain, &p, W, |x, _| x + 40 < e) < 1e-4 && most(&plain, &p, W, |x, _| x > e + 40) > 0.05);
    let bare = f.dir.join("bare.mov");
    let frames: Vec<Vec<u8>> = (0..4).map(|_| recorded::grey((W, H), stands)).collect();
    Movie { size: (W, H), rate: (24, 1), ..Default::default() }.write(&bare, &frames);
    let m = f.call("media_import", json!({"paths": [bare]}))["imported"][0]["id"].clone();
    let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let e = f.no("param_set", json!({"target": c, "values": {"aperture": 2}}));
    assert!(e.contains("recorded with depth"), "{e}");
}
/// The depth that was recorded is depth and nothing else: what else an effect goes by has to be found, and depth has not.
#[test]
fn recorded_depth_is_depth_alone() {
    use pn_model::OutlineOf;
    let f = film("cine-found", 0, *b"dish");
    f.call("fx", json!({"op": "add", "clip": f.clip, "type": "focus", "values": {"aperture": 1.4, "point": [0.2, 0.5]}}));
    let p = f.picture(0);
    for kind in ["sky", "face", "relight"] {
        f.call("fx", json!({"op": "add", "clip": f.clip, "type": kind}));
    }
    // nothing of it was found yet: the picture stays as it is
    assert_eq!(most(&p, &f.picture(0), W, |_, _| true), 0.0);
    let all = f.app.project();
    let k = all.active().unwrap().clip(pn_commands::id_of(&json!(f.clip)).unwrap()).unwrap();
    let of: Vec<_> = pn_render::mattes::wanted(&all, k).iter().map(|o| o.of).collect();
    assert_eq!(of, [OutlineOf::Sky, OutlineOf::Faces, OutlineOf::Objects]);
    assert!(!pn_render::mattes::by_depth(&all, k));
}
