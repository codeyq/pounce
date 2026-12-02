//! clip-mask: an outline of a clip (the effect `mask`) keeps what is inside of it, of an effect it limits where that works. The edge is a formula: the
//! distance to the outline over its feather; wider, inverted, half as much, keyed and moved it is that formula there.
mod common;
use common::*;
use pn_base::*;
use pn_model::vector::{VPoint, VShape, VState, ellipse, rectangle};
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;
/// Pixels of the render per px@1080.
const K: f64 = H as f64 / 1080.0;

/// What is left of a white picture (its alpha) behind a mask, at `t`.
fn cut(shapes: Vec<VShape>, place: serde_json::Value, mix: f64, t: f64) -> Pic {
    let mut s = Setup::new(W as u32, H as u32);
    let mut e = effect("mask", json!({"mix": mix}));
    e.masks = shapes.into_iter().map(Arc::new).collect();
    for (k, v) in place.as_object().unwrap() {
        e.mask_params.set_json(schemas::window(), k, v, None).unwrap();
    }
    s.clip.fx = vec![e];
    s.clip.dur = s.rate.from_frame(240);
    let (p, q) = s.build();
    let f = frame(&Pic::flat(W, H, [1.0; 4]));
    let o = RenderOpts { transparent: true, ..opts(W as u32, H as u32) };
    render_at(&p, &q, q.rate.from_frame(q.rate.to_frame_round(Time::from_secs(t))), &o, &move |_: &Need| Some(f.clone()))
}
fn feathered(mut v: Vec<VPoint>, f: [f32; 2]) -> Vec<VPoint> {
    v.iter_mut().for_each(|p| p.feather = f);
    v
}
fn shape(points: Vec<VPoint>) -> VShape {
    VShape::new(7, points)
}
/// Alpha along a line through the middle, from the left.
fn row(p: &Pic, y: usize) -> Vec<f64> {
    (0..W).map(|x| p.at(x, y)[3] as f64).collect()
}
/// Where it goes through a half, between the pixels `a` and `b`.
fn crossing(v: &[f64], a: usize, b: usize) -> f64 {
    let i = (a..b).find(|i| (v[*i] - 0.5) * (v[*i + 1] - 0.5) <= 0.0).unwrap_or_else(|| panic!("no edge between {a} and {b}: {:?}", &v[a..b]));
    i as f64 + 0.5 + (0.5 - v[i]) / (v[i + 1] - v[i])
}
#[test]
fn rectangles_and_ellipses_are_their_area() {
    let area = |p: &Pic| p.px.iter().map(|c| c[3] as f64).sum::<f64>();
    let r = cut(vec![shape(rectangle([0.4, 0.5], [0.2, 0.3]))], json!({}), 100.0, 0.0);
    let want = 0.4 * W as f64 * 0.6 * H as f64;
    assert!((area(&r) / want - 1.0).abs() < 1e-3, "{} {want}", area(&r));
    // to the pixel: all of it inside, nothing outside, the share of a pixel on the edge
    for y in 0..H {
        for x in 0..W {
            let over = |c: usize, n: usize, a: f64, b: f64| ((c + 1) as f64).min(b * n as f64) - (c as f64).max(a * n as f64);
            let want = over(x, W, 0.2, 0.6).clamp(0.0, 1.0) * over(y, H, 0.2, 0.8).clamp(0.0, 1.0);
            assert!((r.at(x, y)[3] as f64 - want).abs() < 0.02, "{x},{y}: {} {want}", r.at(x, y)[3]);
        }
    }
    let e = cut(vec![shape(ellipse([0.5, 0.5], [0.25, 0.4]))], json!({}), 100.0, 0.0);
    let want = std::f64::consts::PI * 0.25 * W as f64 * 0.4 * H as f64;
    assert!((area(&e) / want - 1.0).abs() < 2e-3, "{} {want}", area(&e));
    // a pen: a triangle by its three points
    let t = cut(vec![shape([[0.2, 0.2], [0.8, 0.3], [0.4, 0.9]].map(|p: [f32; 2]| VPoint::corner(p[0], p[1])).to_vec())], json!({}), 100.0, 0.0);
    let (a, b, c) = ([0.2, 0.2], [0.8, 0.3], [0.4, 0.9]);
    let want = ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]) as f64).abs() / 2.0 * (W * H) as f64;
    assert!((area(&t) / want - 1.0).abs() < 2e-3, "{} {want}", area(&t));
    // what is kept is the picture itself, what is not is nothing
    assert!(r.at(250, 180)[0] > 0.999 && r.at(20, 20) == [0.0; 4]);
}
/// The edge of a feathered outline: from all to nothing over the band inside and outside of it.
#[test]
fn the_profile_of_an_edge_is_its_formula() {
    for (inside, outside) in [(0.0f32, 90.0f32), (90.0, 0.0), (60.0, 60.0), (30.0, 120.0)] {
        let p = cut(vec![shape(feathered(rectangle([0.5, 0.5], [0.25, 0.4]), [inside, outside]))], json!({}), 100.0, 0.0);
        let v = row(&p, H / 2);
        let (edge, a, b) = (0.25 * W as f64, inside as f64 * K, outside as f64 * K);
        let mut worst = 0f64;
        // (a smooth step from -b to a)
        for (x, v) in v.iter().enumerate().take(W / 2) {
            // how deep inside: from -b (nothing) to a (all)
            let k = ((x as f64 + 0.5 - edge + b) / (a + b)).clamp(0.0, 1.0);
            worst = worst.max((v - k * k * (3.0 - 2.0 * k)).abs());
        }
        println!("{inside} {outside}: {worst}");
        assert!(worst < 0.004, "({inside}, {outside}): off by {worst}");
        // it begins and ends where it says, whatever the curve between
        let at = |x: f64| v[x.floor() as usize];
        assert!(at(edge - b - 2.0) < 0.01 && at(edge + a + 2.0) > 0.99, "({inside}, {outside}): {} {}", at(edge - b - 2.0), at(edge + a + 2.0));
    }
}
#[test]
fn wider_inverted_and_half_as_much() {
    let plain = row(&cut(vec![shape(rectangle([0.5, 0.5], [0.25, 0.4]))], json!({}), 100.0, 0.0), H / 2);
    for by in [60.0f32, -45.0] {
        let mut s = shape(rectangle([0.5, 0.5], [0.25, 0.4]));
        s.set_expand(Time::ZERO, by, false);
        let v = row(&cut(vec![s], json!({}), 100.0, 0.0), H / 2);
        let (a, b) = (crossing(&plain, 60, 300), crossing(&v, 60, 300));
        assert!((a - b - by as f64 * K).abs() < 0.2, "{by}: the edge moved by {}", a - b);
        let (a, b) = (crossing(&plain, 340, 600), crossing(&v, 340, 600));
        assert!((b - a - by as f64 * K).abs() < 0.2, "{by}: the other one by {}", b - a);
    }
    let mut s = shape(ellipse([0.5, 0.5], [0.2, 0.3]));
    let a = cut(vec![s.clone()], json!({}), 100.0, 0.0);
    s.invert = true;
    let b = cut(vec![s], json!({}), 100.0, 0.0);
    assert!((0..W * H).all(|i| (a.px[i][3] + b.px[i][3] - 1.0).abs() < 2e-3), "inverted it is the rest");
    // inverted and half as much: half of what is inside goes, the rest stays
    let mut s = shape(rectangle([0.5, 0.5], [0.25, 0.4]));
    (s.invert, s.opacity) = (true, 0.5);
    let p = cut(vec![s], json!({}), 100.0, 0.0);
    assert!((p.at(W / 2, H / 2)[3] - 0.5).abs() < 2e-3 && (p.at(5, 5)[3] - 1.0).abs() < 2e-3, "{} {}", p.at(W / 2, H / 2)[3], p.at(5, 5)[3]);
    // its opacity, that of all outlines together, and the mix of the effect
    let mut s = shape(rectangle([0.5, 0.5], [0.25, 0.4]));
    s.opacity = 0.4;
    let mid = |p: Pic| p.at(W / 2, H / 2)[3];
    assert!((mid(cut(vec![s], json!({}), 100.0, 0.0)) - 0.4).abs() < 2e-3);
    assert!((mid(cut(vec![shape(rectangle([0.5, 0.5], [0.25, 0.4]))], json!({"opacity": 0.7}), 100.0, 0.0)) - 0.7).abs() < 2e-3);
    let p = cut(vec![shape(rectangle([0.5, 0.5], [0.25, 0.4]))], json!({}), 60.0, 0.0);
    assert!((p.at(5, 5)[3] - 0.4).abs() < 2e-3 && (p.at(W / 2, H / 2)[3] - 1.0).abs() < 2e-3, "mix 60 %: {:?}", p.at(5, 5));
    // two outlines: added, taken away, what both have, what one of them has
    let two = |op| {
        let mut b = shape(rectangle([0.6, 0.5], [0.2, 0.3]));
        (b.id, b.op) = (8, op);
        cut(vec![shape(rectangle([0.4, 0.5], [0.2, 0.3])), b], json!({}), 100.0, 0.0)
    };
    use pn_model::vector::ShapeOp::*;
    for (op, want) in [(Add, [1.0, 1.0, 1.0]), (Subtract, [1.0, 0.0, 0.0]), (Intersect, [0.0, 1.0, 0.0]), (Exclude, [1.0, 0.0, 1.0])] {
        let p = two(op);
        let got = [0.3, 0.5, 0.7].map(|x: f64| p.at((x * W as f64) as usize, H / 2)[3]);
        assert!((0..3).all(|i| (got[i] - want[i] as f32).abs() < 2e-3), "{op:?}: {got:?}");
    }
}
#[test]
fn keyed_and_moved() {
    // keyed points and a keyed width, a straight way between two states
    let mut s = shape(rectangle([0.3, 0.5], [0.15, 0.4]));
    s.states = vec![
        VState { t: Time::ZERO, points: rectangle([0.3, 0.5], [0.15, 0.4]), ..Default::default() },
        VState { t: Time::from_secs(2.0), points: rectangle([0.7, 0.5], [0.15, 0.4]), expand: 60.0, ..Default::default() },
    ];
    for t in [0.0, 0.5, 1.0, 1.5, 2.0] {
        let t = (t * 24.0f64).round() / 24.0;
        let v = row(&cut(vec![s.clone()], json!({}), 100.0, t), H / 2);
        let (k, w) = (t / 2.0, W as f64);
        let (c, by) = (0.3 + 0.4 * k, 60.0 * k * K);
        let mid = (c * w) as usize;
        let (a, b) = (crossing(&v, 1, mid), crossing(&v, mid, W - 2));
        assert!((a - ((c - 0.15) * w - by)).abs() < 0.3 && (b - ((c + 0.15) * w + by)).abs() < 0.3, "at {t}: {a} to {b}");
    }
    // what a tracker writes moves, turns and scales it as a whole
    let s = || shape(rectangle([0.4, 0.5], [0.1, 0.2]));
    let v = row(&cut(vec![s()], json!({"track_pos": [0.2, 0.0], "track_scale": 1.5}), 100.0, 0.0), H / 2);
    let (a, b) = (crossing(&v, 1, (0.6 * W as f64) as usize), crossing(&v, (0.6 * W as f64) as usize, W - 2));
    assert!((a - 0.45 * W as f64).abs() < 0.3 && (b - 0.75 * W as f64).abs() < 0.3, "{a} {b}");
    let turned = cut(vec![s()], json!({"track_rotation": 90}), 100.0, 0.0);
    let v = row(&turned, H / 2);
    // (turned by a quarter its height, 0.4 of the picture's, lies along x)
    let (a, b) = (crossing(&v, 1, (0.4 * W as f64) as usize), crossing(&v, (0.4 * W as f64) as usize, W - 2));
    assert!(((b - a) - 0.4 * H as f64).abs() < 0.4, "{a} {b}");
}
/// Of any effect: outside of the outlines the picture is as it was, inside it is the effect, along the feather between them.
/// The outline lies on the picture: smaller, moved and turned it is where the picture is, its feather as wide as on it.
#[test]
fn an_outline_goes_where_its_picture_goes() {
    for (zoom, position, rotation) in [([0.5f64, 0.5], [80.0f64, -40.0], 0.0f64), ([0.6, 0.6], [-30.0, 20.0], 30.0)] {
        let mut s = Setup::new(W as u32, H as u32);
        let mut e = effect("mask", json!({}));
        e.masks = vec![Arc::new(shape(feathered(rectangle([0.4, 0.5], [0.2, 0.3]), [0.0, 0.0])))];
        s.clip.fx = vec![e];
        for (k, v) in [("zoom", json!(zoom)), ("position", json!(position)), ("rotation", json!(rotation))] {
            s.clip.video.set_json(schemas::clip_video(), k, &v, None).unwrap();
        }
        let (p, q) = s.build();
        let f = frame(&Pic::flat(W, H, [1.0; 4]));
        let o = RenderOpts { transparent: true, ..opts(W as u32, H as u32) };
        let got = render_at(&p, &q, Time::ZERO, &o, &move |_: &Need| Some(f.clone()));
        let (sin, cos) = rotation.to_radians().sin_cos();
        let mut area = 0.0;
        for y in 0..H {
            for x in 0..W {
                // back from the frame to the picture: how far inside of the rectangle (below 0: outside), in pixels of the frame
                let (u, v) = (x as f64 + 0.5 - W as f64 / 2.0 - position[0], y as f64 + 0.5 - H as f64 / 2.0 - position[1]);
                let (u, v) = ((u * cos + v * sin) / zoom[0] + W as f64 / 2.0, (-u * sin + v * cos) / zoom[1] + H as f64 / 2.0);
                let d = [u - 0.2 * W as f64, 0.6 * W as f64 - u, v - 0.2 * H as f64, 0.8 * H as f64 - v].into_iter().fold(f64::MAX, f64::min) * zoom[0];
                let a = got.at(x, y)[3] as f64;
                area += a;
                assert!(d < 1.5 || a > 0.99, "{rotation}: {a} at {x},{y}, {d} inside");
                assert!(d > -1.5 || a < 0.01, "{rotation}: {a} at {x},{y}, {d} outside");
            }
        }
        let want = 0.4 * W as f64 * 0.6 * H as f64 * zoom[0] * zoom[1];
        assert!((area / want - 1.0).abs() < 3e-3, "{area} {want}");
    }
}
#[test]
fn an_effect_works_inside_of_its_outline() {
    for kind in ["invert", "mosaic", "gaussian_blur", "tint", "vignette"] {
        let pic = |masked: Option<VShape>, on: bool| {
            let mut s = Setup::new(W as u32, H as u32);
            let mut e = effect(kind, json!({}));
            e.masks = masked.into_iter().map(Arc::new).collect();
            s.clip.fx = if on { vec![e] } else { vec![effect("gaussian_blur", json!({"radius": 0}))] };
            let (p, q) = s.build();
            let f = scene_frame(Scene::Vista, W, H);
            render_at(&p, &q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
        };
        let (bare, full) = (pic(None, false), pic(None, true));
        let part = pic(Some(shape(feathered(rectangle([0.5, 0.5], [0.25, 0.4]), [0.0, 90.0]))), true);
        let k = |x: usize| ((x as f64 + 0.5 - 0.25 * W as f64 + 90.0 * K) / (90.0 * K)).clamp(0.0, 1.0);
        let mut worst = [0f32; 2];
        for y in (H / 2 - 40)..(H / 2 + 40) {
            for x in 0..W / 2 {
                let d = |q: &Pic| (0..3).map(|c| (part.at(x, y)[c] - q.at(x, y)[c]).abs()).fold(0.0, f32::max);
                if k(x) >= 1.0 && x as f64 > 0.25 * W as f64 + 1.0 {
                    worst[0] = worst[0].max(d(&full))
                } else if k(x) <= 0.0 {
                    worst[1] = worst[1].max(d(&bare))
                }
            }
        }
        assert!(worst[0] < 3e-3 && worst[1] < 3e-3, "{kind}: {worst:?}");
    }
}
/// On a picture of another shape than the frame (an upright one in a wide timeline, a wide one in an upright timeline, cut to fill) the outline lies on the picture, where
/// the handles of the viewer lie (judged on fcab7fa9).
#[test]
fn an_outline_lies_on_a_picture_of_another_shape() {
    for (size, pic, fit, shown) in [((640usize, 360usize), (180usize, 360usize), "fit", (180.0f64, 360.0f64)), ((360, 640), (640, 360), "fit", (360.0, 202.5)), ((640, 360), (360, 360), "fill", (640.0, 640.0))] {
        let mut s = Setup::new(pic.0 as u32, pic.1 as u32);
        (s.w, s.h) = (size.0 as u32, size.1 as u32);
        let mut e = effect("mask", json!({}));
        e.masks = vec![Arc::new(shape(rectangle([0.5, 0.5], [0.25, 0.2])))];
        s.clip.fx = vec![e];
        s.clip.video.set_json(schemas::clip_video(), "fit", &json!(fit), None).unwrap();
        let (p, q) = s.build();
        let f = frame(&Pic::flat(pic.0, pic.1, [1.0; 4]));
        let o = RenderOpts { transparent: true, ..opts(size.0 as u32, size.1 as u32) };
        let got = render_at(&p, &q, Time::ZERO, &o, &move |_: &Need| Some(f.clone()));
        let (w, h) = (size.0 as f64, size.1 as f64);
        // where the picture lies on the frame, and the outline on it
        let x = [w / 2.0 - 0.25 * shown.0, w / 2.0 + 0.25 * shown.0];
        let y = [h / 2.0 - 0.2 * shown.1, h / 2.0 + 0.2 * shown.1];
        let mut bad = vec![];
        for j in (0..size.1).step_by(3) {
            for i in (0..size.0).step_by(3) {
                let (u, v) = (i as f64 + 0.5, j as f64 + 0.5);
                let d = (u - x[0]).min(x[1] - u).min(v - y[0]).min(y[1] - v);
                let a = got.at(i, j)[3] as f64;
                if d > 2.0 && a < 0.99 || d < -2.0 && a > 0.01 {
                    bad.push((i, j, a))
                }
            }
        }
        assert!(bad.is_empty(), "{size:?} {pic:?} {fit}: {} places, {:?}", bad.len(), &bad[..bad.len().min(4)]);
    }
}
