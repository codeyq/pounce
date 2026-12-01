//! Finesse of a qualifier's key on synthetic keys (color-matte-finesse): denoise, clean black and white, shrink and grow, blur, in/out ratio, clip;
//! each against arithmetic or geometry on the key that the qualifier gives without it.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 320;
const H: usize = 180;
/// The key of a node that takes luma as it is: what is drawn is what is keyed.
fn key_at(pic: &Pic, v: &Value, w: u32, h: u32) -> Vec<f32> {
    let mut s = Setup::space(pic.w as u32, pic.h as u32, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    let id = s.p.new_id();
    let mut n = Node { id, ..Default::default() };
    let ns = schemas::node();
    let mut all = json!({"offset": [0.0, 0.0, 0.0, 0.2], "qual_on": true, "qual_mode": "luma", "qual_lum": [1.0, 1.0, 1.0, 0.0]});
    all.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
    for (k, x) in all.as_object().unwrap() {
        n.params.set_json(ns, k, x, None).unwrap();
    }
    s.clip.grade = Some(Arc::new(Grade { output: id, nodes: vec![n], ..Default::default() }));
    let clip = s.clip.id;
    let (p, q) = s.build();
    let f = frame_rgba(pic);
    let k = render_at(&p, &q, Time::ZERO, &RenderOpts { key: Some((clip, id)), ..opts(w, h) }, &move |_: &Need| Some(f.clone()));
    (0..h as usize).flat_map(|y| (0..w as usize).map(move |x| (x, y))).map(|(x, y)| k.at(x, y)[0]).collect()
}
fn key(pic: &Pic, v: Value) -> Vec<f32> {
    key_at(pic, &v, W as u32, H as u32)
}
fn grey(f: impl Fn(f32, f32) -> f32 + Sync) -> Pic {
    Pic::from_fn(W, H, |_, _, x, y| {
        let v = f(x as f32 + 0.5, y as f32 + 0.5);
        [v, v, v, 1.0]
    })
}
fn disc(r: f32) -> Pic {
    grey(move |x, y| ((r - (x - 160.0).hypot(y - 90.0)) + 0.5).clamp(0.0, 1.0))
}
/// Area of the key as that of a disc: its radius.
fn radius(k: &[f32], scale: f32) -> f32 {
    (k.iter().sum::<f32>() / std::f32::consts::PI).sqrt() / scale
}
fn close(a: &[f32], b: &[f32], tol: f32, what: &str) {
    let d = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    assert!(d <= tol, "{what}: {d} apart");
}
/// A soft key: everything between out and in, and a disc.
fn ramp() -> Pic {
    grey(|x, y| if (x - 160.0).hypot(y - 90.0) < 30.0 { 1.0 } else { (x / W as f32).powf(1.2) })
}
#[test]
fn clean_black_and_white_are_levels_before_the_rest() {
    let base = key(&ramp(), json!({}));
    assert!(base.iter().any(|v| (0.3..0.7).contains(v)) && base.iter().any(|v| *v > 0.99), "the key is soft");
    for (b, w) in [(0.2f32, 1.0f32), (0.0, 0.7), (0.15, 0.85)] {
        let want: Vec<f32> = base.iter().map(|v| ((v - b) / (w - b)).clamp(0.0, 1.0)).collect();
        close(&key(&ramp(), json!({"qual_clean": [0.0, b, w, 0.0]})), &want, 4e-3, "clean alone");
        // the same beside something that looks around (a ratio of nothing much)
        let want: Vec<f32> = want.iter().map(|v| (v * 1.001).clamp(0.0, 1.0)).collect();
        close(&key(&ramp(), json!({"qual_clean": [0.0, b, w, 0.0], "qual_inout": 0.001})), &want, 4e-3, "clean in stages");
    }
}
#[test]
fn the_in_out_ratio_works_alone() {
    let base = key(&ramp(), json!({}));
    for x in [-0.6f32, -0.2, 0.3, 0.8] {
        let want: Vec<f32> = base.iter().map(|v| (v * (1.0 + x.abs()) - (-x).max(0.0)).clamp(0.0, 1.0)).collect();
        close(&key(&ramp(), json!({"qual_inout": x})), &want, 4e-3, &format!("in/out {x}"));
    }
}
#[test]
fn clip_is_the_levels_of_the_finished_key() {
    let base = key(&ramp(), json!({}));
    for (lo, hi) in [(0.25f32, 1.0f32), (0.0, 0.6), (0.3, 0.7)] {
        let want: Vec<f32> = base.iter().map(|v| ((v - lo) / (hi - lo)).clamp(0.0, 1.0)).collect();
        close(&key(&ramp(), json!({"qual_clip": [lo, hi]})), &want, 4e-3, &format!("clip {lo} {hi}"));
    }
    // after the blur: an edge that was made soft is as steep again as the clip is narrow
    let edge = grey(|x, _| (x > 160.0) as u8 as f32);
    let soft = key(&edge, json!({"qual_clean": [0.0, 0.0, 1.0, 12.0]}));
    let both = key(&edge, json!({"qual_clean": [0.0, 0.0, 1.0, 12.0], "qual_clip": [0.4, 0.6]}));
    let want: Vec<f32> = soft.iter().map(|v| ((v - 0.4) / 0.2).clamp(0.0, 1.0)).collect();
    close(&both, &want, 1.5e-2, "clip after blur");
    // high at low or below it: a step, and nothing that is no number
    let hard = key(&ramp(), json!({"qual_clip": [0.5, 0.5]}));
    assert!(hard.iter().zip(&base).all(|(h, b)| (b - 0.5).abs() < 0.02 || (*h - (*b > 0.5) as u8 as f32).abs() < 1e-3));
}
#[test]
fn blur_is_a_gaussian_of_the_key() {
    let edge = grey(|x, _| (x > 160.0) as u8 as f32);
    for b in [4.0f32, 10.0, 24.0] {
        let k = key(&edge, json!({"qual_clean": [0.0, 0.0, 1.0, b]}));
        let sigma = b * 0.5;
        for x in (100..220).step_by(3) {
            let z = (x as f64 + 0.5 - 160.0) / sigma as f64;
            let want = 0.5 * (1.0 + erf(z / std::f64::consts::SQRT_2));
            let got = k[90 * W + x] as f64;
            assert!((got - want).abs() < 0.02, "blur {b} at {x}: {got} {want}");
        }
    }
}
fn erf(x: f64) -> f64 {
    // Abramowitz and Stegun 7.1.26
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    y * x.signum()
}
#[test]
fn denoise_takes_specks_and_keeps_edges() {
    // a disc, with single pixels that are wrong in and out of it
    let speck = |x: f32, y: f32| ((x as u32).wrapping_mul(7919) ^ (y as u32).wrapping_mul(104729)).wrapping_mul(2654435761) >> 16 & 63 == 0;
    let noisy = grey(|x, y| {
        let v = (x - 160.0).hypot(y - 90.0) < 50.0;
        (v != speck(x, y)) as u8 as f32
    });
    let raw = key(&noisy, json!({}));
    let wrong = |k: &[f32]| {
        (0..W * H)
            .filter(|i| {
                let d = ((i % W) as f32 + 0.5 - 160.0).hypot((i / W) as f32 + 0.5 - 90.0);
                (d - 50.0).abs() > 4.0 && (k[*i] > 0.5) != (d < 50.0)
            })
            .count()
    };
    assert!(wrong(&raw) > 400, "{}", wrong(&raw));
    let k = key(&noisy, json!({"qual_clean": [40.0, 0.0, 1.0, 0.0]}));
    assert!(wrong(&k) * 20 < wrong(&raw), "{} of {}", wrong(&k), wrong(&raw));
    assert!((radius(&k, 1.0) - 50.0).abs() < 1.5, "{}", radius(&k, 1.0));
    // more of it takes more
    let few = key(&noisy, json!({"qual_clean": [2.0, 0.0, 1.0, 0.0]}));
    let rough = |k: &[f32]| k.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>();
    assert!(rough(&k) < rough(&few) && rough(&few) < rough(&raw));
}
#[test]
fn shrink_and_grow_move_the_edge_by_so_many_pixels() {
    for px in [-12.0f32, -4.0, -1.0, 1.0, 4.0, 12.0] {
        let r = radius(&key(&disc(40.0), json!({"qual_grow": px})), 1.0);
        assert!((r - 40.0 - px).abs() < 0.5, "{px}: {r}");
        // the same at half the size: they are pixels of the timeline
        let r = radius(&key_at(&disc(40.0), &json!({"qual_grow": px}), W as u32 / 2, H as u32 / 2), 0.5);
        assert!((r - 40.0 - px).abs() < 1.0, "{px} at half size: {r}");
    }
    // in every direction alike
    for a in [0.0f32, 30.0, 45.0, 90.0] {
        let (c, s) = (a.to_radians().cos(), a.to_radians().sin());
        let edge = grey(move |x, y| (((x - 160.0) * c + (y - 90.0) * s) + 0.5).clamp(0.0, 1.0));
        for px in [-6.0f32, 6.0] {
            let k = key(&edge, json!({"qual_grow": px}));
            // along a line across the edge through the middle
            let at = |d: f32| k[(90.0 + d * s) as usize * W + (160.0 + d * c) as usize];
            let moved = (-40..40).map(|i| 1.0 - at(i as f32 + 0.5)).sum::<f32>() - 40.0;
            assert!((moved + px).abs() < 0.75, "{a} degrees, {px}: {moved}");
        }
    }
}
#[test]
fn shrink_and_grow_are_steady_and_leave_the_rest() {
    let r = |px: f32| radius(&key(&disc(30.0), json!({"qual_grow": px})), 1.0);
    let v: Vec<f32> = (-32..=32).map(|i| r(i as f32 * 0.25)).collect();
    assert!(v.windows(2).all(|w| w[1] >= w[0] - 0.02 && w[1] - w[0] < 0.5), "{v:?}");
    assert!((v[32] - 30.0).abs() < 0.05, "nothing is done at 0");
    // a flat key stays, and the border of the frame neither eats nor feeds it
    for (level, px) in [(0.4f32, 9.0f32), (0.4, -9.0), (1.0, -9.0), (0.0, 9.0)] {
        let k = key(&grey(move |_, _| level), json!({"qual_grow": px}));
        let base = key(&grey(move |_, _| level), json!({}));
        close(&k, &base, 4e-3, &format!("flat {level}, {px}"));
    }
    // a soft edge keeps its width: one of 8 px or more. (One of 4 px changes by up to 12 %, half a pixel of it, and by 20 % beyond 31 px of growth: the
    // key is read between its pixels; 
    for (wide, limit) in [(8.0f32, 0.1f32), (20.0, 0.03)] {
        let soft = grey(move |x, _| ((x - 150.0) / wide).clamp(0.0, 1.0));
        let width = |k: &[f32]| {
            let row = &k[90 * W..91 * W];
            // where it crosses, between the middles of two pixels
            let x = |v: f32| {
                let i = row.iter().position(|k| *k >= v).unwrap();
                i as f32 - (row[i] - v) / (row[i] - row[i - 1]).max(1e-6)
            };
            x(0.9) - x(0.1)
        };
        for px in [-5.0f32, 2.5, 5.0] {
            let (a, b) = (width(&key(&soft, json!({}))), width(&key(&soft, json!({"qual_grow": px}))));
            assert!((b / a - 1.0).abs() <= limit, "an edge of {wide} px, grown by {px}: {a} wide, then {b}");
        }
    }
    // a small hole closes, a speck goes
    let hole = grey(|x, y| (((x - 160.0).hypot(y - 90.0) > 0.8) && (x - 160.0).hypot(y - 90.0) < 40.0) as u8 as f32);
    assert!(key(&hole, json!({"qual_grow": 1.5}))[90 * W + 160] > 0.9 || key(&hole, json!({"qual_grow": 2.0}))[90 * W + 160] > 0.9);
    let dot = grey(|x, y| ((x - 160.0).hypot(y - 90.0) < 0.8) as u8 as f32);
    assert!(key(&dot, json!({"qual_grow": -1.5})).iter().all(|v| *v < 0.1));
}
/// All of it at once is each after the other, in the order of the desk.
#[test]
fn the_order_is_that_of_the_desk() {
    let pic = ramp();
    let cleaned = key(&pic, json!({"qual_clean": [0.0, 0.2, 0.9, 0.0]}));
    let all = key(&pic, json!({"qual_clean": [0.0, 0.2, 0.9, 0.0], "qual_inout": 0.5, "qual_clip": [0.1, 0.8]}));
    let want: Vec<f32> = cleaned.iter().map(|v| (((v * 1.5).clamp(0.0, 1.0) - 0.1) / 0.7).clamp(0.0, 1.0)).collect();
    close(&all, &want, 6e-3, "clean, in/out, clip");
    // growing comes before the blur: a blurred key that is grown would be another one
    let grown_then_soft = key(&disc(30.0), json!({"qual_grow": 8.0, "qual_clean": [0.0, 0.0, 1.0, 10.0]}));
    let wide_soft = key(&disc(38.0), json!({"qual_clean": [0.0, 0.0, 1.0, 10.0]}));
    close(&grown_then_soft, &wide_soft, 0.06, "grow, then blur");
    // (of a large disc the two are nearly alike; a dot that was blurred first is too faint to grow: 1 - exp(-r² / 2σ²) with r = 10 and σ = 5 is left of it)
    let dot = key(&disc(2.0), json!({"qual_grow": 8.0, "qual_clean": [0.0, 0.0, 1.0, 10.0]}));
    assert!((dot[90 * W + 160] - 0.865).abs() < 0.04, "{}", dot[90 * W + 160]);
}
