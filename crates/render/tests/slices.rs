//! Vector slices (color-slice): patches move as the model says. The model  9.7) is written out here.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

type C = [f64; 3];
const NAMES: [&str; 7] = ["red", "skin", "yellow", "green", "cyan", "blue", "magenta"];
const CENTERS: [f64; 7] = [29.2, 52.0, 109.8, 142.5, 194.8, 264.1, 328.4];
/// Linear light of Rec.709 (the node space) -> what the GPU makes of it.
fn graded(light: &[C], values: &[(String, serde_json::Value)]) -> Vec<C> {
    let (w, h) = (128usize, light.len().div_ceil(16) * 8);
    let mut s = Setup::space(w as u32, h as u32, "linear-rec709");
    (s.p.color.output, s.p.color.working, s.p.color.drt) = ("linear-rec709".into(), "linear-rec709".into(), "none".into());
    let mut n = Node { id: 1, ..Default::default() };
    for (k, v) in values {
        n.params.set_json(schemas::node(), k, v, None).unwrap();
    }
    s.clip.grade = Some(Arc::new(Grade { output: 1, nodes: vec![n], ..Default::default() }));
    let (p, q) = s.build();
    let mut pic = Pic::new(w, h);
    for y in 0..h {
        for x in 0..w {
            if let Some(l) = light.get(y / 8 * 16 + x / 8) {
                let c = l.map(|v| v as f32);
                pic.px[y * w + x] = [c[0], c[1], c[2], 1.0]
            }
        }
    }
    let f = frame_rgba(&pic);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(w as u32, h as u32) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    (0..light.len()).map(|k| i.px[(k / 16 * 8 + 4) * w + k % 16 * 8 + 4]).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect()
}
/// OKLab of Rec.709 light.
fn oklab(v: C) -> C {
    let m = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]];
    let c = m.map(|r| (r[0] * v[0] + r[1] * v[1] + r[2] * v[2]).cbrt());
    [0.2104542553 * c[0] + 0.7936177850 * c[1] - 0.0040720468 * c[2], 1.9779984951 * c[0] - 2.4285922050 * c[1] + 0.4505937099 * c[2], 0.0259040371 * c[0] + 0.7827717662 * c[1] - 0.8086757660 * c[2]]
}
fn light_of([l, a, b]: C) -> C {
    let c = [l + 0.3963377774 * a + 0.2158037573 * b, l - 0.1055613458 * a - 0.0638541728 * b, l - 0.0894841775 * a - 1.2914855480 * b].map(|x: f64| x * x * x);
    [4.0767416621 * c[0] - 3.3077115913 * c[1] + 0.2309699292 * c[2], -1.2684380046 * c[0] + 2.6097574011 * c[1] - 0.3413193965 * c[2], -0.0041960863 * c[0] - 0.7034186147 * c[1] + 1.7076147010 * c[2]]
}
/// Density, saturation, hue, centre (-1 to 1 each) and softness (0 to 1) of seven vectors.
type Set = [([f64; 4], f64); 7];
fn model(v: C, set: &Set) -> C {
    let [l, a, b] = oklab(v);
    let chroma = a.hypot(b) / (0.8 * l);
    let g = { let t = ((chroma - 0.02) / 0.10).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
    let h = b.atan2(a).to_degrees().rem_euclid(360.0);
    let mid: Vec<f64> = (0..7).map(|i| CENTERS[i] + 20.0 * set[i].0[3]).collect();
    let around = |d: f64| (d + 180.0).rem_euclid(360.0) - 180.0;
    let (mut density, mut sat, mut turn) = (0.0, 0.0, 0.0);
    for i in 0..7 {
        let d = around(h - mid[i]);
        // the nearest centre on that side, whichever it is
        let next = (0..7).filter(|j| *j != i).map(|j| (if d >= 0.0 { mid[j] - mid[i] } else { mid[i] - mid[j] }).rem_euclid(360.0)).fold(f64::MAX, f64::min);
        let reach = next * (0.25 + 0.75 * set[i].1);
        let w = if d.abs() < reach { 0.5 + 0.5 * (std::f64::consts::PI * d / reach).cos() } else { 0.0 };
        density += w * set[i].0[0];
        sat += w * set[i].0[1];
        turn += w * set[i].0[2] * 30.0;
    }
    let (density, sat, turn) = (density * g, sat.clamp(-1.0, 1.0) * g, (turn * g).to_radians());
    let l1 = if turn == 0.0 { v } else { light_of([l, a * turn.cos() - b * turn.sin(), a * turn.sin() + b * turn.cos()]) };
    let d = l1.map(|x| -x.max(1e-6).log2());
    let least = d[0].min(d[1]).min(d[2]);
    d.map(|x| (-(least + density + (x - least) * (1.0 + sat))).exp2())
}
fn values(set: &Set) -> Vec<(String, serde_json::Value)> {
    (0..7).flat_map(|i| [(format!("slice_{}", NAMES[i]), json!(set[i].0.map(|v| v * 100.0))), (format!("slice_{}_soft", NAMES[i]), json!(set[i].1 * 100.0))]).collect()
}
/// Colours all round at three saturations and two lights, and greys.
fn patches() -> Vec<C> {
    let mut v: Vec<C> = vec![];
    for l in [0.45, 0.75] {
        for c in [0.04, 0.08, 0.12] {
            v.extend((0..40).map(|i| { let t = (i as f64 * 9.0 + 4.0).to_radians(); light_of([l, c * t.cos(), c * t.sin()]).map(|x| x.max(0.002)) }));
        }
    }
    v.extend([0.02, 0.18, 0.9].map(|x| [x; 3]));
    v
}
const NONE: ([f64; 4], f64) = ([0.0; 4], 1.0);
fn close(what: &str, set: &Set) -> f64 {
    let px: Vec<C> = patches().into_iter().map(|c| c.map(|x| half::f16::from_f64(x).to_f64())).collect();
    let got = graded(&px, &values(set));
    let mut moved = 0.0f64;
    for (p, g) in px.iter().zip(&got) {
        let w = model(*p, set);
        let top = w[0].max(w[1]).max(w[2]).max(0.05);
        assert!((0..3).all(|c| (g[c] - w[c]).abs() < 4e-3 * top), "{what}: {p:?} is {g:?}, not {w:?}");
        moved = moved.max((0..3).map(|c| (w[c] - p[c]).abs()).fold(0.0, f64::max));
        if p[0] == p[1] && p[1] == p[2] {
            assert!((0..3).all(|c| (g[c] - p[c]).abs() < 1e-5 * p[c].max(0.1)), "grey stays: {p:?} {g:?}")
        }
    }
    moved
}
/// The criterion: patches move as the model says, each number of each vector alone, and all of them together.
#[test]
fn patches_move_as_the_model_says() {
    for i in 0..7 {
        for (k, name) in ["density", "saturation", "hue"].iter().enumerate() {
            for v in [0.8, -0.6] {
                let mut s = [NONE; 7];
                s[i].0[k] = v;
                let moved = close(&format!("{} {name} {v}", NAMES[i]), &s);
                assert!(moved > 0.01, "{} {name}: {moved}", NAMES[i]);
                // its centre and its softness
                (s[i].0[3], s[i].1) = (0.7, 0.3);
                close(&format!("{} {name} {v}, moved and hard", NAMES[i]), &s);
            }
        }
    }
    let all: Set = std::array::from_fn(|i| { let x = |k: usize| ((i * 4 + k) as f64 * 2.399).sin() * 0.7; ([x(0), x(1), x(2), x(3) * 0.5], 0.4 + 0.08 * i as f64) });
    close("all", &all);
}
/// Centres that are moved past each other (red and skin, yellow and green can): each vector is of the hues around its own centre, as far as what lies beside it now.
#[test]
fn centres_may_pass_each_other() {
    for (i, k) in [(0, 1), (2, 3)] {
        for (a, b) in [(0.5, -0.5), (0.9, -0.5), (1.0, -1.0)] {
            // (a hard one between centres that are close to each other is finer than the table)
            for soft in if a == 1.0 { [1.0, 0.4] } else { [1.0, 1.0] } {
                let mut s = [NONE; 7];
                (s[i], s[k]) = (([0.9, -0.5, 0.3, a], soft), ([-0.4, 0.6, -0.2, b], soft));
                let moved = close(&format!("{} {a}, {} {b}, softness {soft}", NAMES[i], NAMES[k]), &s);
                assert!(moved > 0.01, "{moved}");
            }
        }
    }
    // red at 49.2 and skin at 32: what is done to red is done there, and nothing to skin's hue
    let pure = |h: f64| light_of([0.6, 0.09 * h.to_radians().cos(), 0.09 * h.to_radians().sin()]).map(|x| half::f16::from_f64(x).to_f64());
    let px = [pure(49.2), pure(32.0), pure(109.8), pure(142.5)];
    let mut s = [NONE; 7];
    (s[0], s[1]) = (([1.0, 0.0, 0.0, 1.0], 1.0), ([0.0, 0.0, 0.0, -1.0], 1.0));
    for ((p, g), want) in px.iter().zip(graded(&px, &values(&s))).zip([0.5, 1.0, 1.0, 1.0]) {
        assert!((0..3).all(|c| (g[c] / p[c] / want - 1.0).abs() < 0.015), "{g:?} of {p:?}, not {want}");
    }
}
/// What a vector does it does to its hue, and nothing to the hue of the next one; softly both meet: with all alike every colour of any hue moves alike.
#[test]
fn a_vector_is_of_its_hue() {
    let pure = |i: usize| { let t = CENTERS[i].to_radians(); light_of([0.6, 0.09 * t.cos(), 0.09 * t.sin()]).map(|x| half::f16::from_f64(x).to_f64()) };
    let px: Vec<C> = (0..7).map(pure).collect();
    for i in 0..7 {
        let mut s = [NONE; 7];
        s[i].0[0] = 1.0;
        for (k, g) in graded(&px, &values(&s)).iter().enumerate() {
            // a stop denser: half the light
            let want = if k == i { 0.5 } else { 1.0 };
            assert!((0..3).all(|c| (g[c] / px[k][c] / want - 1.0).abs() < 0.01), "{} on {}: {g:?} of {:?}", NAMES[i], NAMES[k], px[k]);
        }
    }
    let all: Set = std::array::from_fn(|_| ([0.5, 0.0, 0.0, 0.0], 1.0));
    let px: Vec<C> = (0..48).map(|i| { let t = (i as f64 * 7.5).to_radians(); light_of([0.6, 0.09 * t.cos(), 0.09 * t.sin()]).map(|x| half::f16::from_f64(x).to_f64()) }).collect();
    for (g, p) in graded(&px, &values(&all)).iter().zip(&px) {
        assert!((0..3).all(|c| (g[c] / p[c] / (-0.5f64).exp2() - 1.0).abs() < 0.015), "{p:?} {g:?}");
    }
    // without any number the node is none
    let none = [NONE; 7];
    let was: Vec<C> = patches().into_iter().map(|c| c.map(|x| half::f16::from_f64(x).to_f64())).collect();
    assert!(graded(&was, &values(&none)).iter().zip(&was).all(|(a, b)| (0..3).all(|c| (a[c] - b[c]).abs() < 1e-6)));
}
