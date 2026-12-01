//! Unsharp mask in numbers: the overshoot at edges of any slant, its limit, what the threshold and the colour protection keep, and sharpening of
//! edges only, which leaves texture and grain alone.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

const W: usize = 384;
const H: usize = 216;
/// Output px per px@1080.
const K: f64 = H as f64 / 1080.0;
fn run(f: &FrameRef, v: Option<Value>) -> Pic {
    let mut s = Setup::new(W as u32, H as u32);
    s.clip.fx = v.map(|v| effect("unsharp_mask", v)).into_iter().collect();
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
}
/// Distance to an edge through the middle, slanted by this many degrees, pixels.
fn far(deg: f64, x: f64, y: f64) -> f64 {
    let (s, c) = deg.to_radians().sin_cos();
    (x - W as f64 / 2.0) * c + (y - H as f64 / 2.0) * s
}
fn phi(x: f64) -> f64 {
    // normal distribution (Abramowitz and Stegun 26.2.17 is not enough: a series)
    let (mut t, mut s, mut k) = (x, x, 0.0);
    if x.abs() > 7.0 {
        return (x > 0.0) as u8 as f64;
    }
    while t.abs() > 1e-12 {
        k += 1.0;
        t *= x * x / (2.0 * k + 1.0);
        s += t;
    }
    0.5 + s * (-x * x / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
}
/// An edge between two greys as a camera has it: a Gaussian of this many pixels.
fn edge(deg: f64, lo: f64, hi: f64, soft: f64) -> Pic {
    Pic::from_fn(W, H, |_, _, x, y| {
        let v = (lo + (hi - lo) * phi(far(deg, x as f64 + 0.5, y as f64 + 0.5) / soft)) as f32;
        [v, v, v, 1.0]
    })
}
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// What the unsharp mask makes of such an edge, by its formula. `edges`: the contrast that counts as an edge, 0 = everywhere.
fn formula(d: f64, lo: f64, hi: f64, soft: f64, amount: f64, sigma: f64, threshold: f64, edges: f64, slope: [f64; 2]) -> f64 {
    let at = |d: f64| lo + (hi - lo) * phi(d / soft);
    let (x, wide) = (at(d), (soft * soft + sigma * sigma).sqrt());
    let y = lo + (hi - lo) * phi(d / wide);
    let mut k = x - y;
    let core = 1e-4 + 0.12 * threshold;
    k *= smoothstep(0.0, core, k.abs());
    if edges > 0.0 {
        // how steep the softened picture is from pixel to pixel, as the contrast of an edge of a camera that is as steep there
        let soft = |d: f64| lo + (hi - lo) * phi(d / wide);
        let steep = slope.map(|s| (soft(d + s) - soft(d - s)) / 2.0);
        let contrast = steep[0].hypot(steep[1]) * (2.0 * std::f64::consts::PI * (sigma * sigma + 0.5)).sqrt();
        k *= smoothstep(edges * 0.5, edges, contrast);
    }
    k *= amount * smoothstep(-0.02, 0.12, x);
    // beyond the neighbours it is compressed
    let near = [at(d), at(d + slope[0]), at(d - slope[0]), at(d + slope[1]), at(d - slope[1])];
    let (a, b) = (near.iter().copied().fold(f64::MAX, f64::min), near.iter().copied().fold(f64::MIN, f64::max));
    let (n, r) = (x + k, (b - a) * 0.35 + 0.004);
    if n > b {
        b + r * (1.0 - (-(n - b) / r).exp())
    } else if n < a {
        a - r * (1.0 - (-(a - n) / r).exp())
    } else {
        n
    }
}
#[test]
fn overshoot_at_slanted_edges_is_the_formula() {
    let mut worst = 0.0f64;
    for deg in [0.0, 7.0, 30.0, 45.0, 85.0] {
        for (lo, hi, soft) in [(0.35, 0.65, 1.2), (0.2, 0.8, 0.9), (0.45, 0.52, 1.5)] {
            let f = frame_rgba(&edge(deg, lo, hi, soft));
            for (amount, radius, threshold, edges) in [
                (100.0, 10.0, 0.0, 0.0),
                (250.0, 10.0, 0.0, 0.0),
                (100.0, 30.0, 0.0, 0.0),
                (150.0, 15.0, 40.0, 0.0),
                (150.0, 15.0, 0.0, 12.0),
                (150.0, 15.0, 0.0, 60.0),
            ] {
                let mut v = json!({"amount": amount, "radius": radius, "threshold": threshold, "luma": true});
                if edges > 0.0 {
                    v["edges"] = json!(edges);
                }
                let got = run(&f, Some(v.clone()));
                let sigma = radius * K * 0.5;
                let (s, c) = f64::to_radians(deg).sin_cos();
                for y in (20..H - 20).step_by(3) {
                    for x in 20..W - 20 {
                        let d = far(deg, x as f64 + 0.5, y as f64 + 0.5);
                        if d.abs() > 14.0 {
                            continue;
                        }
                        let want = formula(d, lo, hi, soft, amount / 100.0, sigma, threshold / 100.0, edges / 100.0, [c, s]);
                        let e = (got.at(x, y)[1] as f64 - want).abs() * 255.0;
                        worst = worst.max(e);
                        assert!(e < 1.0, "{deg}°, {lo} to {hi}, {v}: {d:.2} px from the edge {:.4}, not {want:.4}", got.at(x, y)[1]);
                    }
                }
            }
        }
    }
    println!("unsharp mask at slanted edges: {worst:.2} levels of 255 off at most");
}
/// Texture and grain beside an edge: with edges only they stay to the bit as good as, and the edge is as sharp as without.
#[test]
fn edges_only_leaves_texture_and_grain() {
    let base = edge(20.0, 0.3, 0.7, 1.0);
    let pic = Pic::from_fn(W, H, |_, _, x, y| {
        let t = 0.015 * ((x as f32 * 1.9).sin() * (y as f32 * 1.3).cos()) + 0.006 * gauss(x, y, 7);
        base.at(x as usize, y as usize).map(|v| v + t).map(|v| v.min(1.0))
    });
    let pic = Pic { px: pic.px.iter().map(|c| [c[0], c[1], c[2], 1.0]).collect(), ..pic };
    let f = frame_rgba(&pic);
    let plain = run(&f, None);
    let all = run(&f, Some(json!({"amount": 200, "radius": 10})));
    let only = run(&f, Some(json!({"amount": 200, "radius": 10, "edges": 20})));
    let rms = |p: &Pic, inside: bool| {
        let mut n = 0.0f64;
        let mut s = 0.0f64;
        for y in 8..H - 8 {
            for x in 8..W - 8 {
                let d = far(20.0, x as f64 + 0.5, y as f64 + 0.5).abs();
                if if inside { d < 1.5 } else { d > 14.0 } {
                    s += ((p.at(x, y)[1] - plain.at(x, y)[1]) as f64 * 255.0).powi(2);
                    n += 1.0
                }
            }
        }
        (s / n).sqrt()
    };
    let (texture, kept) = (rms(&all, false), rms(&only, false));
    let (sharp, still) = (rms(&all, true), rms(&only, true));
    println!("texture: {texture:.2} levels changed, {kept:.3} with edges only; at the edge {sharp:.2} and {still:.2}");
    assert!(texture > 2.0 && kept < 0.05, "{texture} {kept}");
    assert!(still > 0.9 * sharp, "{still} of {sharp}");
    // 0 is what it was
    assert!(run(&f, Some(json!({"amount": 200, "radius": 10, "edges": 0}))).px == all.px);
}
/// Brightness only: a colour edge keeps its colours.
#[test]
fn colour_is_protected() {
    let pic = Pic::from_fn(W, H, |_, _, x, _| if x < W as i32 / 2 { [0.6, 0.3, 0.3, 1.0] } else { [0.35, 0.6, 0.5, 1.0] });
    let f = frame_rgba(&pic);
    let hue = |luma: bool| {
        let p = run(&f, Some(json!({"amount": 250, "radius": 15, "luma": luma})));
        let mut worst = 0.0f32;
        for x in W / 2 - 12..W / 2 + 12 {
            let (c, o) = (p.at(x, 100), pic.at(x, 100));
            // what is added is grey
            let d = [c[0] - o[0], c[1] - o[1], c[2] - o[2]];
            worst = worst.max((d[0] - d[1]).abs()).max((d[1] - d[2]).abs());
        }
        worst
    };
    assert!(hue(true) < 2e-3 && hue(false) > 0.02, "{} {}", hue(true), hue(false));
}
