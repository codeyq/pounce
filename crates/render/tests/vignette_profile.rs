//! The vignette against its formula: how much light is left at every place, by distance, size, feather, roundness and centre; it is a change of
//! exposure, so the same stops are lost whatever the picture is recorded in.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

const W: usize = 320;
const H: usize = 180;
fn run(space: &str, output: &str, f: &FrameRef, v: Option<&Value>) -> Pic {
    let mut s = Setup::space(W as u32, H as u32, space);
    s.p.color.output = output.into();
    s.clip.fx = v.map(|v| effect("vignette", v.clone())).into_iter().collect();
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
}
fn num(v: &Value, k: &str) -> f64 {
    let s = schemas::video_fx("vignette").unwrap();
    v[k].as_f64().unwrap_or_else(|| s.def(k).unwrap().def[0] as f64)
}
/// 0 where nothing happens, 1 where everything does.
fn mask(v: &Value, x: f64, y: f64) -> f64 {
    let (w, h) = (W as f64, H as f64);
    let round = num(v, "roundness") / 100.0;
    let c = v["center"].as_array().map_or([0.5, 0.5], |c| [c[0].as_f64().unwrap(), c[1].as_f64().unwrap()]);
    // half axes: those of the frame; towards a circle through its corners; a rounded rectangle the other way
    let r = w.hypot(h) / 2.0;
    let k = round.max(0.0);
    let (ax, ay) = (w / 2.0 + (r - w / 2.0) * k, h / 2.0 + (r - h / 2.0) * k);
    let n = 2.0 + (-round).max(0.0).powi(2) * 8.0;
    let (dx, dy) = ((x - c[0] * w).abs() / ax, (y - c[1] * h).abs() / ay);
    let d = (dx.powf(n) + dy.powf(n)).powf(1.0 / n);
    let (size, feather) = (0.35 + num(v, "size") / 100.0 * 1.3, num(v, "feather") / 100.0 * 0.75);
    let t = ((d - (size - feather)) / (2.0 * feather + 1e-3)).clamp(0.0, 1.0);
    let m = t * t * (3.0 - 2.0 * t);
    m * m * (2.0 - m)
}
/// Share of the light that is left, per channel.
fn left(v: &Value, m: f64, color: [f64; 3]) -> [f64; 3] {
    let a = num(v, "amount") / 100.0;
    if a >= 0.0 { color.map(|c| 1.0 + (c - 1.0) * m * a) } else { [(-a * m * 1.6).exp2(); 3] }
}
fn settings() -> Vec<Value> {
    vec![
        json!({"amount": 100}),
        json!({"amount": 50, "size": 20, "feather": 100}),
        json!({"amount": 80, "size": 70, "feather": 20}),
        json!({"amount": 100, "size": 40, "feather": 0}),
        json!({"amount": 100, "roundness": 100}),
        json!({"amount": 100, "roundness": 45, "size": 30}),
        json!({"amount": 100, "roundness": -100, "feather": 40}),
        json!({"amount": 70, "roundness": -40, "center": [0.3, 0.65]}),
        json!({"amount": -60}),
        json!({"amount": -100, "size": 30, "roundness": 60}),
        json!({"amount": 100, "color": [0.3, 0.1, 0.5, 1.0]}),
    ]
}
#[test]
fn the_radial_profile_is_the_formula() {
    let grey = [0.45f32, 0.3, 0.2];
    let f = frame_rgba(&Pic::flat(W, H, [grey[0], grey[1], grey[2], 1.0]));
    let decode = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let mut worst = 0.0f64;
    for v in settings() {
        let color = v["color"].as_array().map_or([0.0; 3], |c| [0, 1, 2].map(|k| decode(c[k].as_f64().unwrap())));
        let got = run("rec709", "rec709", &f, Some(&v));
        // along rays in every direction, and the whole frame
        for y in 0..H {
            for x in 0..W {
                let k = left(&v, mask(&v, x as f64 + 0.5, y as f64 + 0.5), color);
                for c in 0..3 {
                    let want = ((grey[c] as f64).powf(2.4) * k[c]).powf(1.0 / 2.4).min(1.0);
                    let d = (got.at(x, y)[c] as f64 - want).abs() * 255.0;
                    worst = worst.max(d);
                    assert!(d < 1.0, "{v} at {x},{y}: {:.2} levels of 255", d);
                }
            }
        }
    }
    println!("vignette: {worst:.2} levels of 255 off at most");
}
/// Stops, not code values: of a picture in any log the same share of light is left; what is bright is kept when that is asked.
#[test]
fn it_is_a_change_of_exposure() {
    let mut worst = 0.0f64;
    for (space, code) in [("slog3-sgamut3cine", 0.41f32), ("slog3-sgamut3cine", 0.62), ("nlog", 0.4), ("applelog", 0.48), ("dlogm", 0.5)] {
        let f = frame_rgba(&Pic::flat(W, H, [code, code, code, 1.0]));
        let plain = run(space, "acescg", &f, None);
        for v in settings().into_iter().filter(|v| v["color"].is_null()) {
            let got = run(space, "acescg", &f, Some(&v));
            for (x, y) in [(4usize, 4usize), (30, 90), (160, 8), (100, 60), (300, 170), (160, 90)] {
                let (a, b) = (plain.at(x, y)[1] as f64, got.at(x, y)[1] as f64);
                let want = left(&v, mask(&v, x as f64 + 0.5, y as f64 + 0.5), [0.0; 3])[1];
                // in stops; a half float of a log code is good to about a hundredth
                let d = if want > 0.02 { (b / a / want).log2().abs() } else { ((b / a - want) * 4.0).abs() };
                worst = worst.max(d);
                assert!(d < 0.02, "{space} {code}, {v} at {x},{y}: {:.4} of the light, not {want:.4}: {d:.3} stops", b / a);
            }
        }
    }
    println!("vignette of log pictures: {worst:.3} stops off at most");
    // highlights are kept: what is above their place is not darkened, what is below is
    let bright = frame_rgba(&Pic::flat(W, H, [0.98, 0.98, 0.98, 1.0]));
    let dark = frame_rgba(&Pic::flat(W, H, [0.4, 0.4, 0.4, 1.0]));
    let v = json!({"amount": 100, "highlights": 100});
    assert!((run("rec709", "rec709", &bright, Some(&v)).at(2, 2)[0] - 0.98).abs() < 2e-3);
    let plain = json!({"amount": 100});
    let (a, b) = (run("rec709", "rec709", &dark, Some(&v)).at(2, 2)[0], run("rec709", "rec709", &dark, Some(&plain)).at(2, 2)[0]);
    assert!((a - b).abs() < 2e-3 && a < 0.3, "{a} {b}");
}
