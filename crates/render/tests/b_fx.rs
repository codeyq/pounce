//! Effects against formulas and references that are written here (fx-glow, fx-film-grain, fx-halation, fx-tint, fx-luma-matte, fx-drop-shadow, fx-corner-pin,
//! fx-lens-blur, fx-mosaic, fx-clarity, fx-diffusion, fx-lens-flare, fx-analog, fx-glitch, fx-chromatic-ab, fx-deband, fx-deflicker, fx-beauty,
//! fx-camera-shake, fx-film-look, fx-masking).
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};

const W: u32 = 640;
const H: u32 = 360;
/// Output px per px@1080.
const K: f64 = H as f64 / 1080.0;

/// One clip with effects, shown alone.
fn run_at(f: &FrameRef, (w, h): (u32, u32), fx: &[(&str, Value)], t: f64) -> Pic {
    let mut s = Setup::new(w, h);
    s.clip.fx = fx.iter().map(|(id, v)| effect(id, v.clone())).collect();
    let (p, q) = s.build();
    let o = RenderOpts { transparent: true, ..opts(w, h) };
    let f = f.clone();
    render_at(&p, &q, q.rate.snap_down(Time::from_secs(t)), &o, &move |_: &Need| Some(f.clone()))
}
fn run(f: &FrameRef, id: &str, v: Value) -> Pic {
    run_at(f, (W, H), &[(id, v)], 0.0)
}
fn plain(f: &FrameRef) -> Pic {
    run_at(f, (W, H), &[], 0.0)
}
fn paint(f: impl Fn(f64, f64) -> [f32; 4] + Sync) -> FrameRef {
    frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| f(i as f64 + 0.5, j as f64 + 0.5)))
}
fn grey(v: f32) -> [f32; 4] {
    [v, v, v, 1.0]
}
fn lin(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
fn code(l: f64) -> f64 {
    l.max(0.0).powf(1.0 / 2.4)
}
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Normal distribution.
fn phi(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.2316419 * x.abs());
    let d = 0.3989422804014327 * (-x * x / 2.0).exp();
    let p = d * t * (0.319381530 + t * (-0.356563782 + t * (1.781477937 + t * (-1.821255978 + t * 1.330274429))));
    if x > 0.0 { 1.0 - p } else { p }
}
fn luma709(c: V4) -> f64 {
    0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64
}
/// Swatches are sRGB: their code in a Rec.709 picture.
fn swatch(v: f64) -> f64 {
    code(if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
}
fn swatch_light(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

// ------------------------------------------------------------------ fx-glow
/// What glows is added once and nothing is lost: the light around a point is the light of the point. Its spread is that of four Gaussians, the tint
/// and the saturation are those of the light, and every way to mix is its formula.
#[test]
fn glow_keeps_the_light_of_a_point() {
    // above 1 nothing counts more, so a dot of white
    let dot = paint(|x, y| if (x - 320.0).abs() < 2.0 && (y - 180.0).abs() < 2.0 { [1.0, 0.8, 0.6, 1.0] } else { [0.0, 0.0, 0.0, 1.0] });
    let base = json!({"threshold": 0, "knee": 0, "radius": 60, "intensity": 100});
    let with = |v: Value| {
        let mut b = base.clone();
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        run(&dot, "glow", b)
    };
    let src = plain(&dot);
    let sum = |p: &Pic, c: usize| p.px.iter().map(|x| lin(x[c])).sum::<f64>();
    let p = with(json!({}));
    for c in 0..3 {
        let added = sum(&p, c) - sum(&src, c);
        assert!((added / sum(&src, c) - 1.0).abs() < 0.04, "channel {c}: {:.3} of the light is added", added / sum(&src, c));
    }
    let half = with(json!({"intensity": 50}));
    assert!(((sum(&half, 1) - sum(&src, 1)) / sum(&src, 1) - 0.5).abs() < 0.02);
    // the spread: the mean square distance of a sum of Gaussians is twice their mean variance
    let (mut m, mut n) = (0.0, 0.0);
    for y in 0..H as usize {
        for x in 0..W as usize {
            let d = lin(p.at(x, y)[1]) - lin(src.at(x, y)[1]);
            let r2 = (x as f64 + 0.5 - 320.0).powi(2) + (y as f64 + 0.5 - 180.0).powi(2);
            (m, n) = (m + d * r2, n + d)
        }
    }
    let s = 60.0 * K * 0.5;
    let want: f64 = 2.0 * [(0.12, 0.24), (0.28, 0.28), (0.58, 0.28), (1.1, 0.20)].iter().map(|(k, w): &(f64, f64)| w * (k * s).powi(2)).sum::<f64>();
    // the dot itself is 4 pixels wide
    let want = want + 2.0 * 16.0 / 12.0;
    assert!((m / n / want - 1.0).abs() < 0.12, "spread {:.1} px², not {want:.1}", m / n);
    // tint and saturation, in light
    let red = with(json!({"color": [1.0, 0.0, 0.0, 1.0]}));
    assert!((sum(&red, 0) / sum(&p, 0) - 1.0).abs() < 0.01 && (sum(&red, 1) / sum(&src, 1) - 1.0).abs() < 1e-3);
    let none = with(json!({"saturation": -100}));
    let added: Vec<f64> = (0..3).map(|c| sum(&none, c) - sum(&src, c)).collect();
    let y = 0.2126 * sum(&src, 0) + 0.7152 * sum(&src, 1) + 0.0722 * sum(&src, 2);
    assert!(added.iter().all(|a| (a / y - 1.0).abs() < 0.05), "{added:?} of {y}");
    // the ways to mix, on an even ground. What glows is found by adding it
    let ground = paint(|x, y| if (x - 320.0).hypot(y - 180.0) < 30.0 { grey(1.0) } else { grey(0.5) });
    let of = |blend: &str| run(&ground, "glow", json!({"threshold": 0.5, "knee": 10, "radius": 120, "intensity": 90, "blend": blend}));
    let (bare, add, screen, soft) = (plain(&ground), of("add"), of("screen"), of("soft_light"));
    let mut seen = 0;
    for y in (100..260).step_by(3) {
        for x in (200..440).step_by(3) {
            let b = lin(bare.at(x, y)[1]);
            let h = lin(add.at(x, y)[1]) - b;
            if h < 0.01 || b > 0.9 {
                continue;
            }
            seen += 1;
            let want = [b + h * (1.0 - b), b + h / (1.0 + h) * (2.0 * (b.sqrt() - b) + (1.0 - b.sqrt()) * h / (1.0 + h))];
            for (p, w) in [(&screen, want[0]), (&soft, want[1])] {
                assert!((p.at(x, y)[1] as f64 - code(w)).abs() < 5e-3, "{x},{y}: {} not {}", p.at(x, y)[1], code(w));
            }
        }
    }
    assert!(seen > 300);
}

// ------------------------------------------------------------------ fx-film-grain
fn sigma(a: &Pic, b: &Pic, c: usize) -> f64 {
    let n = a.px.len() as f64;
    let m = a.px.iter().zip(&b.px).map(|(x, y)| (x[c] - y[c]) as f64).sum::<f64>() / n;
    (a.px.iter().zip(&b.px).map(|(x, y)| ((x[c] - y[c]) as f64 - m).powi(2)).sum::<f64>() / n).sqrt()
}
/// The noise of each tone is the one its response says, in proportion to the strength; size, softness, colour and the seed do what they say.
#[test]
fn grain_has_the_response_it_is_given() {
    let at = |y: f32, v: Value| {
        let f = paint(move |_, _| grey(y));
        sigma(&run(&f, "film_grain", v), &plain(&f), 1)
    };
    let response = |y: f64, r: [f64; 3]| {
        let (s, h) = (1.0 - ss(0.0, 0.45, y), ss(0.45, 1.0, y));
        (s * r[0] + (1.0 - s - h) * r[1] + h * r[2]) * ss(-0.02, 0.06, y) * (1.0 - 0.7 * ss(0.9, 1.08, y))
    };
    for (shadows, mid, high) in [(80.0, 100.0, 40.0), (100.0, 30.0, 70.0), (0.0, 50.0, 100.0)] {
        let v = json!({"amount": 60, "shadows": shadows, "midtones": mid, "highlights": high, "saturation": 0});
        let r = [shadows / 100.0, mid / 100.0, high / 100.0];
        // one factor for all of them
        let k = at(0.45, v.clone()) / response(0.45, r);
        for y in [0.05f32, 0.12, 0.2, 0.3, 0.6, 0.75, 0.9, 1.0] {
            let (got, want) = (at(y, v.clone()), k * response(y as f64, r));
            assert!((got - want).abs() < 0.03 * k.max(want), "{r:?} at {y}: sigma {got:.5}, not {want:.5}");
        }
    }
    let base = json!({"amount": 50, "saturation": 0, "size": 3.0});
    let of = |k: &str, x: f64| {
        let mut v = base.clone();
        v[k] = json!(x);
        v
    };
    let s = at(0.45, base.clone());
    assert!((at(0.45, of("amount", 100.0)) / s - 2.0).abs() < 0.04, "in proportion to the strength");
    // full strength in the midtones: between 6 and 9 % of the range
    assert!((0.06..0.09).contains(&(2.0 * s)), "{}", 2.0 * s);
    for x in [0.0, 60.0, 100.0] {
        assert!((at(0.45, of("softness", x)) / s - 1.0).abs() < 0.15, "softness {x} changes the strength: {}", at(0.45, of("softness", x)) / s);
    }
    let f = paint(|_, _| grey(0.45));
    let p = |v: Value| run(&f, "film_grain", v);
    let bare = plain(&f);
    // how far grains reach: where neighbours stop to be alike
    let like = |p: &Pic, d: usize| {
        let (mut s, mut n) = (0.0, 0.0);
        for y in 0..H as usize {
            for x in 0..W as usize - d {
                let (a, b) = (p.at(x, y)[1] as f64 - 0.45, p.at(x + d, y)[1] as f64 - 0.45);
                (s, n) = (s + a * b, n + a * a)
            }
        }
        s / n
    };
    let (small, large) = (p(of("size", 3.0)), p(of("size", 12.0)));
    assert!(like(&small, 3) < 0.15 && like(&large, 3) > 0.4, "{} {}", like(&small, 3), like(&large, 3));
    assert!(like(&p(json!({"amount": 50, "size": 6.0, "softness": 100, "saturation": 0})), 2) > like(&p(json!({"amount": 50, "size": 6.0, "softness": 0, "saturation": 0})), 2) + 0.05, "soft grains run together");
    // without colour the channels are one, with it they are not
    assert!(small.px.iter().all(|c| (c[0] - c[1]).abs() < 1e-3 && (c[1] - c[2]).abs() < 1e-3));
    let spread = |v: f64| sigma(&p(of("saturation", v)), &Pic { px: p(of("saturation", v)).px.iter().map(|c| [c[2], c[0], c[1], 1.0]).collect(), ..bare.clone() }, 0);
    assert!(spread(100.0) > spread(40.0) * 1.8 && spread(40.0) > 0.005, "{} {}", spread(40.0), spread(100.0));
    // the same seed the same grain, another one another; every frame its own, and the same frame again the same
    assert!(p(of("seed", 4.0)).px == p(of("seed", 4.0)).px && p(of("seed", 4.0)).px != p(of("seed", 5.0)).px);
    let t = |t: f64| run_at(&f, (W, H), &[("film_grain", base.clone())], t);
    assert!(t(1.0).px != t(1.0 + 1.0 / 24.0).px && t(1.0).px == t(1.0).px);
}

/// fx-film-grain, "saturation": the grain of the channels is one at 0 and nearly three of their own at 100; in between it is mixed by the number: what they have in
/// common goes down as the share of their own (0.8 of the setting) goes up.
#[test]
fn colour_of_grain_is_its_saturation() {
    let f = paint(|_, _| grey(0.45));
    let bare = plain(&f);
    for x in [0.0, 25.0, 40.0, 70.0, 100.0] {
        let p = run(&f, "film_grain", json!({"amount": 50, "size": 2.0, "saturation": x, "shadows": 100, "midtones": 100, "highlights": 100}));
        let noise = |c: usize| -> Vec<f64> { p.px.iter().zip(&bare.px).map(|(a, b)| (a[c] - b[c]) as f64).collect() };
        let n = [noise(0), noise(1), noise(2)];
        let alike = |a: &[f64], b: &[f64]| {
            let (aa, bb, ab) = a.iter().zip(b).fold((0.0, 0.0, 0.0), |s, (x, y)| (s.0 + x * x, s.1 + y * y, s.2 + x * y));
            ab / (aa * bb).sqrt()
        };
        let got = (alike(&n[0], &n[1]) + alike(&n[1], &n[2]) + alike(&n[0], &n[2])) / 3.0;
        let q: f64 = 0.8 * x / 100.0;
        let want = (1.0 - q).powi(2) / ((1.0 - q).powi(2) + q * q);
        println!("saturation {x}: the channels are {got:.3} alike, {want:.3} by the mixture");
        assert!((got - want).abs() < 0.05, "saturation {x}: the channels are {got:.3} alike, {want:.3} by the mixture");
    }
}

/// fx-film-grain, "softness": how alike the grain is two pixels away, for grains of two pixels: hard, half soft, soft (the numbers of 2026-11-30, as a golden).
#[test]
fn softness_of_grain_is_what_it_was() {
    let f = paint(|_, _| grey(0.45));
    let bare = plain(&f);
    let of = |softness: f64| {
        let p = run(&f, "film_grain", json!({"amount": 50, "size": 6.0, "softness": softness, "saturation": 0}));
        let noise: Vec<f64> = p.px.iter().zip(&bare.px).map(|(a, b)| (a[1] - b[1]) as f64).collect();
        let (w, h) = (W as usize, H as usize);
        let (mut ab, mut aa) = (0.0, 0.0);
        for y in 0..h {
            for x in 0..w - 2 {
                (ab, aa) = (ab + noise[y * w + x] * noise[y * w + x + 2], aa + noise[y * w + x].powi(2))
            }
        }
        ab / aa
    };
    let got = [0.0, 50.0, 100.0].map(of);
    println!("softness: {got:?}");
    for (g, w) in got.iter().zip([0.1993, 0.4166, 0.5784]) {
        assert!((g - w).abs() < 0.015, "softness: {got:?}");
    }
}

// ------------------------------------------------------------------ fx-halation
/// Bars of a chart against the integrals of Gaussians: red around the light, nothing where the light is itself, more with more of it, and a gain for
/// the picture underneath, all in light.
#[test]
fn halation_is_its_formula_on_bars() {
    let (a, b) = (300.0, 340.0);
    let f = paint(|x, _| if x > a && x < b { grey(1.0) } else { grey(0.2) });
    let (radius, spread) = (40.0, 0.5);
    for (threshold, intensity, background) in [(0.65, 50.0, 100.0), (0.5, 100.0, 60.0), (0.65, 0.0, 150.0)] {
        let p = run(&f, "halation", json!({"threshold": threshold, "radius": radius, "intensity": intensity, "spread": spread * 100.0, "color": [1.0, 0.32, 0.12, 1.0], "background": background}));
        // what is above the threshold, with a soft knee
        let own = |l: f64| {
            let k = threshold * 0.35;
            let s = (l - threshold + k).clamp(0.0, 2.0 * k);
            (s * s / (4.0 * k)).max(l - threshold).max(0.0)
        };
        let (bar, dark) = (own(1.0), own(lin(0.2)));
        let s = radius * K * 0.5;
        // the bar blurred by a Gaussian
        let soft = |x: f64, sigma: f64| dark + (bar - dark) * (phi((b - x) / sigma) - phi((a - x) / sigma));
        let color = [1.0, 0.32, 0.12].map(swatch_light);
        for x in [240, 270, 285, 292, 297, 303, 310, 320, 338, 344, 352, 365, 400] {
            let q = x as f64 + 0.5;
            let light = if q > a && q < b { 1.0 } else { lin(0.2) };
            let near = 0.6 * soft(q, s * 0.35) + 0.4 * soft(q, s * 0.8);
            let wide = 0.65 * soft(q, s * (1.0 + spread)) + 0.35 * soft(q, s * (2.2 + 1.5 * spread));
            let (n, w) = ((near - own(light)).max(0.0), (wide - own(light)).max(0.0));
            let got = p.at(x, 180);
            for c in 0..3 {
                let far = color[c] * [1.0, 1.0 + (0.45 - 1.0) * spread, 1.0 + (0.2 - 1.0) * spread][c];
                let h = (color[c] * n * (1.0 - 0.5 * spread) + far * w * (0.5 + 0.5 * spread)) * intensity / 100.0 * 2.2;
                let want = code(light * background / 100.0 + h);
                // beside the edge the halo of half the size is interpolated
                let tol = if (q - a).abs() < 5.0 || (q - b).abs() < 5.0 { 0.03 } else { 0.008 };
                assert!((got[c] as f64 - want).abs() < tol, "{threshold} {intensity} {background} at {x}, channel {c}: {} not {want:.4}", got[c]);
            }
        }
    }
    let p = run(&f, "halation", json!({"threshold": 0.65, "intensity": 80, "radius": radius}));
    let rim = p.at(296, 180);
    assert!(rim[0] > rim[1] + 0.02 && rim[1] >= rim[2], "red and then orange: {rim:?}");
}

// ------------------------------------------------------------------ fx-tint
/// Ramps of grey (left) and of colours (right): every row another one.
fn chart() -> FrameRef {
    paint(|x, y| {
        let v = (x / W as f64) as f32;
        match (y as usize * 6) / H as usize {
            0 | 1 => grey(v),
            2 => [v, v * 0.3, 0.2, 1.0],
            3 => [0.1, v, v * v, 1.0],
            4 => [v * 0.8, 0.5 - v * 0.4, v, 1.0],
            _ => [0.9, 0.2 + 0.7 * v, 0.1 + 0.2 * v, 1.0],
        }
    })
}
fn each(p: &Pic, q: &Pic, what: &str, tol: f64, want: impl Fn([f64; 3]) -> [f64; 3]) {
    for y in (4..H as usize - 4).step_by(11) {
        for x in (3..W as usize - 3).step_by(5) {
            // not at the border of two rows
            if (y * 6 / H as usize) != ((y + 4) * 6 / H as usize) || (y * 6 / H as usize) != ((y - 4) * 6 / H as usize) {
                continue;
            }
            let (c, g) = (p.at(x, y), q.at(x, y));
            let w = want([c[0] as f64, c[1] as f64, c[2] as f64]);
            for k in 0..3 {
                assert!((g[k] as f64 - w[k]).abs() < tol, "{what} at {x},{y}: {:?} of {:?}, not {w:?}", g, c);
            }
        }
    }
}
/// Gradient map, split tone, monochrome, compression, invert, threshold and posterise are their formulas, grey stays grey where it should.
#[test]
fn new_tones_are_their_formulas() {
    let f = chart();
    let p = plain(&f);
    let y = |c: [f64; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (lo, hi) = ([0.1, 0.0, 0.3], [1.0, 0.8, 0.4]);
    let map = |t: f64| -> [f64; 3] { std::array::from_fn(|k| swatch(lo[k]) + (swatch(hi[k]) - swatch(lo[k])) * t) };
    let col = |v: [f64; 3]| json!([v[0], v[1], v[2], 1.0]);
    // gradient map (duotone), in part, and as a colour only
    let v = json!({"shadows": col(lo), "highlights": col(hi)});
    each(&p, &run(&f, "tint", v.clone()), "tint", 3e-3, |c| map(y(c)));
    let with = |k: &str, x: Value| {
        let mut v = v.clone();
        v[k] = x;
        v
    };
    each(&p, &run(&f, "tint", with("amount", json!(40))), "tint 40 %", 3e-3, |c| std::array::from_fn(|k| c[k] + 0.4 * (map(y(c))[k] - c[k])));
    each(&p, &run(&f, "tint", with("preserve", json!(true))), "tint of one brightness", 3e-3, |c| map(y(c)).map(|m| m + y(c) - y(map(y(c)))));
    // monochrome: the mixture of the channels' light
    for (w, keep) in [([21.26, 71.52, 7.22], true), ([60.0, 30.0, 30.0], true), ([100.0, -20.0, 10.0], false)] {
        let v = json!({"red": w[0], "green": w[1], "blue": w[2], "normalize": keep});
        let s = if keep { 100.0 / (w[0] + w[1] + w[2]) } else { 1.0 };
        each(&p, &run(&f, "monochrome", v), "monochrome", 4e-3, |c| {
            [code((0..3).map(|k| w[k] / 100.0 * s * c[k].powf(2.4)).sum::<f64>()); 3]
        });
    }
    let q = run(&f, "monochrome", json!({}));
    assert!((0..W as usize).all(|x| (q.at(x, 30)[0] - p.at(x, 30)[0]).abs() < 2e-3), "grey stays what it is");
    // split tone
    for (balance, preserve) in [(0.0, true), (60.0, false), (-100.0, true)] {
        let (sh, hl) = ([0.1, 0.4, 0.6], [1.0, 0.7, 0.3]);
        let v = json!({"shadows": col(sh), "highlights": col(hl), "strength": 70, "balance": balance, "preserve": preserve});
        each(&p, &run(&f, "split_tone", v), "split tone", 4e-3, |c| {
            let l = y(c).clamp(0.0, 1.0);
            let at = 0.5 - 0.35 * balance / 100.0;
            let k = ss(at - 0.35, at + 0.35, l);
            let tone = |s: [f64; 3]| {
                let s = s.map(swatch);
                s.map(|v| v - if preserve { y(s) } else { 0.5 })
            };
            std::array::from_fn(|i| c[i] + 0.7 * 4.0 * l * (1.0 - l) * (tone(sh)[i] * (1.0 - k) + tone(hl)[i] * k))
        });
    }
    let q = run(&f, "split_tone", json!({"strength": 100}));
    assert!((2..W as usize - 2).all(|x| (luma709(q.at(x, 30)) - luma709(p.at(x, 30))).abs() < 3e-3), "the brightness stays");
    assert!(q.at(1, 30)[2] < 0.03 && q.at(W as usize - 2, 30).iter().all(|v| *v > 0.97), "black and white stay");
    // compression: the hue of what is near comes nearer, what is far and grey stays
    let target = [0.8, 0.5, 0.3];
    let hue = |l: [f64; 3]| {
        let s = y(l).max(1e-6);
        let q = [(2.0 * l[0] - l[1] - l[2]) / 6f64.sqrt() / s, (l[1] - l[2]) / 2f64.sqrt() / s];
        (q[1].atan2(q[0]), q[0].hypot(q[1]))
    };
    let (ht, rt) = hue(target.map(swatch_light));
    let q = run(&f, "color_compress", json!({"target": col(target), "range": 50, "softness": 40, "hue": 75, "saturation": 60}));
    let (mut near, mut far) = (0, 0);
    for yy in (10..H as usize).step_by(17) {
        for x in (5..W as usize).step_by(13) {
            let l = |p: &Pic| [0, 1, 2].map(|k| lin(p.at(x, yy)[k]));
            let (a, b) = (l(&p), l(&q));
            if y(a) < 0.01 {
                continue;
            }
            let ((h0, r0), (h1, r1)) = (hue(a), hue(b));
            if r0 < 0.02 {
                assert!((0..3).all(|k| (a[k] - b[k]).abs() < 3e-3), "grey stays: {a:?} {b:?}");
                continue;
            }
            let mut d = h0 - ht;
            d -= TAU * (d / TAU).round();
            let (range, soft) = (50f64.to_radians(), 20f64.to_radians());
            let k = 1.0 - ss(range, range + soft, d.abs());
            let mut e = h1 - ht;
            e -= TAU * (e / TAU).round();
            if k == 0.0 {
                far += 1;
                assert!((0..3).all(|i| (code(a[i]) - code(b[i])).abs() < 3e-3), "far from it: {a:?} {b:?}")
            } else {
                near += 1;
                let want = r0 * (rt / r0).powf(0.6 * k);
                assert!((e - d * (1.0 - 0.75 * k)).abs() < 0.03 && (r1 / want - 1.0).abs() < 0.03, "{x},{yy}: hue {d:.3} -> {e:.3}, saturation {r0:.3} -> {r1:.3} of {want:.3}");
                assert!((y(b) / y(a) - 1.0).abs() < 0.02, "the brightness stays: {} {}", y(a), y(b));
            }
        }
    }
    assert!(near > 100 && far > 100, "{near} {far}");
    // invert, each channel and the brightness
    for (ch, n) in [("rgb", 7), ("red", 1), ("green", 2), ("blue", 4)] {
        each(&p, &run(&f, "invert", json!({"channel": ch})), ch, 2e-3, |c| std::array::from_fn(|k| if n >> k & 1 == 1 { 1.0 - c[k] } else { c[k] }));
    }
    each(&p, &run(&f, "invert", json!({"channel": "luma"})), "luma", 2e-3, |c| c.map(|v| v + 1.0 - 2.0 * y(c)));
    // threshold: two colours, the step where it is asked for
    let q = run(&f, "threshold", json!({"level": 0.4, "dark": col([0.0, 0.0, 0.5]), "light": col([1.0, 0.9, 0.0])}));
    let soft = run(&f, "threshold", json!({"level": 0.4, "softness": 40}));
    for x in 4..W as usize - 4 {
        let v = p.at(x, 30)[0] as f64;
        let want = if v < 0.4 { [0.0, 0.0, swatch(0.5)] } else { [1.0, swatch(0.9), 0.0] };
        assert!((v - 0.4).abs() < 0.004 || (0..3).all(|k| (q.at(x, 30)[k] as f64 - want[k]).abs() < 3e-3), "{v}: {:?}", q.at(x, 30));
        let want = ((v - 0.4) / 0.4 + 0.5).clamp(0.0, 1.0);
        assert!((soft.at(x, 30)[0] as f64 - want).abs() < 4e-3, "{v}: {} not {want}", soft.at(x, 30)[0]);
    }
    // posterise: so many tones, evenly spaced, each the nearest
    for n in [2usize, 4, 7] {
        let q = run(&f, "posterize", json!({"levels": n}));
        for x in (6..W as usize - 6).step_by(3) {
            let v = p.at(x, 30)[0] as f64;
            let step = v * n as f64;
            if (step - step.round()).abs() < 0.03 * n as f64 {
                continue;
            }
            let want = step.floor() / (n - 1) as f64;
            assert!((q.at(x, 30)[0] as f64 - want).abs() < 3e-3, "{n} levels, {v}: {} not {want}", q.at(x, 30)[0]);
        }
    }
}

// ------------------------------------------------------------------ fx-luma-matte
/// A luma key is its ramps; the tools of a matte are exact on it: levels, gamma, inversion, edges that move by what they say, blur, despill.
#[test]
fn luma_keys_and_mattes_are_their_formulas() {
    let f = paint(|x, _| grey((x / W as f64) as f32));
    let p = plain(&f);
    for (low, ls, high, hs, inv) in [(0.3, 0.1, 0.8, 0.1, false), (0.2, 0.2, 0.6, 0.3, true), (0.0, 0.0, 0.5, 0.2, false)] {
        let q = run(&f, "luma_key", json!({"low": low, "low_soft": ls, "high": high, "high_soft": hs, "invert": inv}));
        for x in 0..W as usize {
            let v = p.at(x, 50)[0] as f64;
            let lo = if low == 0.0 && ls == 0.0 { 1.0 } else { ss(low - ls - 1e-4, low + 1e-4, v) };
            let m = lo * (1.0 - ss(high - 1e-4, high + hs + 1e-4, v));
            let want = if inv { 1.0 - m } else { m };
            let g = q.at(x, 50);
            assert!((g[3] as f64 - want).abs() < 4e-3 && (g[0] as f64 - v * want).abs() < 4e-3, "{v:.3}: {g:?} not {want:.3}");
        }
    }
    // a ramp of coverage, of one colour
    let f = paint(|x, _| [0.8, 0.4, 0.2, (x / W as f64) as f32]);
    let a = plain(&f);
    let tool = |v: Value| run(&f, "matte_tools", v);
    for (low, high, gamma, inv) in [(0.0, 1.0, 1.0, true), (0.2, 0.7, 1.0, false), (0.1, 0.9, 2.2, true), (0.0, 1.0, 0.5, false)] {
        let q = tool(json!({"low": low, "high": high, "gamma": gamma, "invert": inv}));
        for x in 2..W as usize - 2 {
            let m = ((a.at(x, 50)[3] as f64 - low) / (high - low)).clamp(0.0, 1.0).powf(1.0 / gamma);
            let m = if inv { 1.0 - m } else { m };
            let g = q.at(x, 50);
            assert!((g[3] as f64 - m).abs() < 4e-3 && (g[0] as f64 - 0.8 * m).abs() < 5e-3, "{low} {high} {gamma} {inv} at {x}: {g:?} not {m}");
        }
    }
    // a disc: its edge moves by the pixels that were asked for, inward and outward, and a blur has its sigma
    let disc = paint(|x, y| {
        let d = 80.0 - (x - 320.0).hypot(y - 180.0) + 0.5;
        [0.7, 0.7, 0.7, d.clamp(0.0, 1.0) as f32]
    });
    let radius = |p: &Pic| (p.px.iter().map(|c| c[3] as f64).sum::<f64>() / PI).sqrt();
    for g in [-30.0, -9.0, 6.0, 45.0] {
        let q = run(&disc, "matte_tools", json!({"grow": g}));
        assert!((radius(&q) - (80.0 + g * K)).abs() < 0.25, "grow {g}: radius {:.2}, not {:.2}", radius(&q), 80.0 + g * K);
        // what is added has the colour of what is there
        assert!(q.px.iter().filter(|c| c[3] > 0.05).all(|c| (c[0] / c[3] - 0.7).abs() < 0.02), "grow {g}");
    }
    let edge = paint(|x, _| [1.0, 1.0, 1.0, if x < 320.0 { 1.0 } else { 0.0 }]);
    let q = run(&edge, "matte_tools", json!({"blur": 48}));
    for d in [-14i32, -6, -1, 0, 5, 12] {
        let want = 1.0 - phi((d as f64 + 0.5) / (48.0 * K * 0.5));
        assert!((q.at((320 + d) as usize, 90)[3] as f64 - want).abs() < 4e-3, "blur at {d}");
    }
    // choke: a soft edge becomes hard where it is told to
    let q = run_at(&edge, (W, H), &[("matte_tools", json!({"blur": 48})), ("matte_tools", json!({"low": 0.5, "high": 0.6}))], 0.0);
    let sigma = 48.0 * K * 0.5;
    let row: f64 = (200..440).map(|x| q.at(x, 90)[3] as f64).sum::<f64>() + 200.0;
    // where the blurred edge is 0.55
    assert!((row - (320.0 - sigma * 0.12566)).abs() < 0.6, "{row}");
    // despill: light of the screen beyond the others is taken off, patches without it stay
    let patches = [[0.5f32, 0.5, 0.5], [0.8, 0.6, 0.45], [0.2, 0.9, 0.3], [0.3, 0.5, 0.45], [0.1, 0.1, 0.9], [0.9, 0.9, 0.2]];
    let f = paint(|x, _| {
        let c = patches[(x as usize * 6 / W as usize).min(5)];
        [c[0], c[1], c[2], 1.0]
    });
    for (by, amount) in [("max", 100.0), ("average", 100.0), ("max", 50.0)] {
        let q = run(&f, "matte_tools", json!({"screen": [0.1, 0.8, 0.2, 1.0], "despill": amount, "despill_by": by}));
        for (i, c) in patches.iter().enumerate() {
            let l = c.map(lin);
            let most = if by == "max" { l[0].max(l[2]) } else { 0.5 * (l[0] + l[2]) };
            let g = l[1] - (l[1] - most).max(0.0) * amount / 100.0;
            let got = q.at(i * W as usize / 6 + 50, 100);
            let want = [c[0] as f64, code(g), c[2] as f64];
            assert!((0..3).all(|k| (got[k] as f64 - want[k]).abs() < 3e-3), "{by} {amount}, patch {i}: {got:?} not {want:?}");
        }
    }
}
/// What an outline holds out of a key stays as it is (a hold-out mask), and what a shape cuts off is gone (a garbage mask).
#[test]
fn hold_out_and_garbage() {
    use pn_model::vector::{VShape, ellipse};
    let f = paint(|x, _| grey((x / W as f64) as f32));
    let mut s = Setup::new(W, H);
    let mut e = effect("luma_key", json!({"low": 0.5, "low_soft": 0.02}));
    // inside of the outline the key does not work
    let m = VShape { invert: true, ..VShape::new(1, ellipse([0.2, 0.5], [0.1, 0.2])) };
    e.masks = vec![std::sync::Arc::new(m)];
    s.clip.fx = vec![e, effect("shape_mask", json!({"shape": "rectangle", "center": [0.5, 0.5], "size": [0.45, 0.4], "feather": 0}))];
    let (p, q) = s.build();
    let o = RenderOpts { transparent: true, ..opts(W, H) };
    let g = f.clone();
    let img = render_at(&p, &q, Time::ZERO, &o, &move |_: &Need| Some(g.clone()));
    let a = |x: f64, y: f64| img.at((x * W as f64) as usize, (y * H as f64) as usize)[3];
    assert!(a(0.2, 0.5) > 0.999 && a(0.2, 0.25) < 1e-3 && a(0.35, 0.5) < 1e-3, "held out: {} {}", a(0.2, 0.5), a(0.2, 0.25));
    assert!(a(0.8, 0.5) > 0.999 && a(0.8, 0.95) < 1e-3 && a(0.98, 0.5) < 1e-3, "cut off");
}

// ------------------------------------------------------------------ fx-drop-shadow
/// Coverage of a rounded rectangle, 160 x 90 px about the middle, corners of 24 px.
fn card(x: f64, y: f64) -> f64 {
    let q = [(x - 320.0).abs() - 80.0 + 24.0, (y - 180.0).abs() - 45.0 + 24.0];
    let d = q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - 24.0;
    (0.5 - d).clamp(0.0, 1.0)
}
/// The same blurred by a Gaussian: summed up place by place.
fn soft_card(x: f64, y: f64, sigma: f64) -> f64 {
    let r = (sigma * 3.6).ceil() as i32;
    let (mut s, mut n) = (0.0, 0.0);
    for j in -r..=r {
        for i in -r..=r {
            let w = (-((i * i + j * j) as f64) / (2.0 * sigma * sigma)).exp();
            s += w * card(x + i as f64, y + j as f64);
            n += w
        }
    }
    s / n
}
/// How it rises there.
fn slope_card(x: f64, y: f64, sigma: f64) -> (f64, f64) {
    let r = (sigma * 3.8).ceil() as i32;
    let (mut gx, mut gy, mut n) = (0.0, 0.0, 0.0);
    for j in -r..=r {
        for i in -r..=r {
            let w = (-((i * i + j * j) as f64) / (2.0 * sigma * sigma)).exp();
            let c = w * card(x + i as f64, y + j as f64) / (sigma * sigma);
            (gx, gy, n) = (gx + c * i as f64, gy + c * j as f64, n + w)
        }
    }
    (gx / n, gy / n)
}
#[test]
fn shadows_of_a_rounded_card_are_its_coverage() {
    let f = paint(|x, y| [0.9, 0.9, 0.9, card(x, y) as f32]);
    let places: Vec<(usize, usize)> = (0..60).map(|i| (215 + (i * 37) % 215, 110 + (i * 23) % 145)).collect();
    for (angle, distance, blur, spread) in [(135.0f64, 30.0, 36.0, 0.0), (0.0, 60.0, 60.0, 0.0), (250.0, 24.0, 24.0, 40.0)] {
        let v = json!({"angle": angle, "distance": distance, "blur": blur, "spread": spread, "opacity": 80, "only": true});
        let p = run(&f, "drop_shadow", v);
        let (dx, dy) = (angle.to_radians().sin() * distance * K, -angle.to_radians().cos() * distance * K);
        for (x, y) in &places {
            let a = soft_card(*x as f64 + 0.5 - dx, *y as f64 + 0.5 - dy, blur * K * 0.5);
            let want = (a / (1.0 - spread / 100.0)).min(1.0) * 0.8;
            assert!((p.at(*x, *y)[3] as f64 - want).abs() < 0.008, "shadow {angle} at {x},{y}: {} not {want:.4}", p.at(*x, *y)[3]);
        }
    }
    // inside: what the card lets through of its surroundings, moved and softened
    let inside = |v: Value| run(&f, "inner_shadow", v);
    for (angle, distance, blur) in [(135.0f64, 24.0, 30.0), (315.0, 12.0, 18.0)] {
        let p = inside(json!({"angle": angle, "distance": distance, "blur": blur, "opacity": 70, "color": [0.0, 0.0, 0.0, 1.0]}));
        let (dx, dy) = (angle.to_radians().sin() * distance * K, -angle.to_radians().cos() * distance * K);
        for (x, y) in &places {
            let a = card(*x as f64 + 0.5, *y as f64 + 0.5);
            let k = 0.7 * (1.0 - soft_card(*x as f64 + 0.5 - dx, *y as f64 + 0.5 - dy, blur * K * 0.5));
            let c = p.at(*x, *y);
            assert!((c[3] as f64 - a).abs() < 4e-3 && (c[0] as f64 - 0.9 * a * (1.0 - k)).abs() < 0.008, "inner {angle} at {x},{y}: {c:?}, share {k:.3}");
        }
    }
    // a border (outline): as wide as it says around the card, its corners included
    for (position, inner, outer) in [("outside", 0.0, 12.0), ("inside", 12.0, 0.0), ("center", 6.0, 6.0)] {
        let p = run(&f, "border", json!({"width": 36, "position": position, "color": [1.0, 0.0, 0.0, 1.0]}));
        let area = |g: f64| {
            // a rounded rectangle grown by g
            let (w, h, r) = (160.0 + 2.0 * g, 90.0 + 2.0 * g, 24.0 + g);
            w * h - (4.0 - PI) * r * r
        };
        let red: f64 = p.px.iter().map(|c| if c[3] > 1e-3 { c[3] as f64 * (1.0 - (c[1] / c[3] / 0.9) as f64).clamp(0.0, 1.0) } else { 0.0 }).sum();
        let want = area(outer) - area(-inner);
        assert!((red / want - 1.0).abs() < 0.03, "{position}: {red:.0} of {want:.0}");
    }
    // bevel: the slope of the softened edge against the light, light and dark sides, and nothing in the middle
    let (size, strength) = (30.0, 0.7);
    for (mode, angle) in [("bevel", -45.0f64), ("bevel", 90.0), ("emboss", -45.0)] {
        let v = json!({"mode": mode, "size": size, "softness": 0, "angle": angle, "strength": strength * 100.0, "light": [1.0, 1.0, 1.0, 1.0], "dark": [0.0, 0.0, 0.0, 1.0]});
        let p = run(&f, "bevel", v);
        let sigma = size * K * 0.5;
        // where the light comes from
        let from = [angle.to_radians().sin(), -angle.to_radians().cos()];
        let (mut lit, mut dark) = (0, 0);
        for (x, y) in &places {
            let (x0, y0) = (*x as f64 + 0.5, *y as f64 + 0.5);
            let (gx, gy) = slope_card(x0, y0, sigma);
            // what falls off towards the light faces it
            let k = (-(gx * from[0] + gy * from[1]) * sigma * TAU.sqrt()).clamp(-1.0, 1.0) * strength;
            let (a, m) = (card(x0, y0), k.abs());
            let to = if k > 0.0 { 1.0 } else { 0.0 };
            let want = match mode {
                "bevel" => [0.9 * a * (1.0 - m) + to * a * m, a],
                _ => [0.9 * a * (1.0 - m) + to * a.max(m) * m, a + m * (1.0 - a)],
            };
            let c = p.at(*x, *y);
            assert!((c[0] as f64 - want[0]).abs() < 0.012 && (c[3] as f64 - want[1]).abs() < 0.012, "{mode} {angle} at {x},{y}: {c:?} not {want:?}");
            lit += (k > 0.1) as u32;
            dark += (k < -0.1) as u32
        }
        assert!(lit > 2 && dark > 2, "{mode} {angle}: {lit} {dark}");
    }
    // the same as a preview of half the size
    let v = json!({"mode": "bevel", "size": 60, "softness": 0, "angle": -45, "strength": 70});
    let mut s = Setup::new(W, H);
    s.clip.fx = vec![effect("bevel", v)];
    let (p, q) = s.build();
    let g = f.clone();
    let img = render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, ..opts(W / 2, H / 2) }, &move |_: &Need| Some(g.clone()));
    let sigma = 60.0 * K * 0.5;
    for (x, y) in &places {
        let (x, y) = (x / 2, y / 2);
        let (x0, y0) = (2.0 * x as f64 + 1.0, 2.0 * y as f64 + 1.0);
        let (gx, gy) = slope_card(x0, y0, sigma);
        let k = (-(gx * -0.70710678 + gy * -0.70710678) * sigma * TAU.sqrt()).clamp(-1.0, 1.0) * 0.7;
        let a = card(x0, y0);
        // not at the edge itself, where a pixel is covered in part
        if a < 1.0 || [(-3.0, 0.0), (3.0, 0.0), (0.0, -3.0), (0.0, 3.0)].iter().any(|d| card(x0 + d.0, y0 + d.1) < 1.0) {
            continue;
        }
        let want = 0.9 * (1.0 - k.abs()) + if k > 0.0 { k } else { 0.0 };
        assert!((img.at(x, y)[0] as f64 - want).abs() < 0.015, "preview at {x},{y}: {} not {want}", img.at(x, y)[0]);
    }
}

// ------------------------------------------------------------------ fx-corner-pin
type P2 = [f64; 2];
/// The homography that takes the unit square to four corners (top left, top right, bottom left, bottom right), solved as equations.
fn homography(q: [P2; 4]) -> [f64; 9] {
    let from = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
    let mut m = vec![vec![0.0f64; 9]; 8];
    for i in 0..4 {
        let ([x, y], [u, v]) = (from[i], q[i]);
        m[2 * i] = vec![x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        m[2 * i + 1] = vec![0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for c in 0..8 {
        let p = (c..8).max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs())).unwrap();
        m.swap(c, p);
        for r in 0..8 {
            if r != c {
                let k = m[r][c] / m[c][c];
                for j in c..9 {
                    m[r][j] -= k * m[c][j]
                }
            }
        }
    }
    let mut h = [1.0; 9];
    (0..8).for_each(|i| h[i] = m[i][8] / m[i][i]);
    h
}
fn through(h: &[f64; 9], p: P2) -> P2 {
    let w = h[6] * p[0] + h[7] * p[1] + h[8];
    [(h[0] * p[0] + h[1] * p[1] + h[2]) / w, (h[3] * p[0] + h[4] * p[1] + h[5]) / w]
}
/// Dots of a chart come out where the homography has them, within a tenth of a pixel; their middles are measured.
#[test]
fn a_pinned_chart_is_its_homography() {
    let (w, h) = (1280u32, 720u32);
    let dots: Vec<P2> = (0..8).flat_map(|j| (0..12).map(move |i| [(i as f64 + 0.8) / 12.6, (j as f64 + 0.8) / 8.6])).collect();
    let d2 = dots.clone();
    let f = frame_rgba(&Pic::from_fn(w as usize, h as usize, move |_, _, i, j| {
        let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
        let v = d2.iter().map(|d| (1.0 - ((x - d[0] * w as f64).hypot(y - d[1] * h as f64) / 9.0).powi(2)).max(0.0)).fold(0.0, f64::max);
        grey(v as f32)
    }));
    for q in [
        [[0.2, 0.1], [0.9, 0.25], [0.1, 0.8], [0.7, 0.95]],
        [[0.05, 0.0], [0.8, 0.1], [0.0, 1.0], [1.0, 0.85]],
        [[-0.2, -0.1], [1.1, 0.1], [0.1, 1.2], [0.95, 0.9]],
    ] {
        let p = run_at(&f, (w, h), &[("corner_pin", json!({"top_left": q[0], "top_right": q[1], "bottom_left": q[2], "bottom_right": q[3]}))], 0.0);
        let m = homography(q.map(|c| [c[0] * w as f64, c[1] * h as f64]));
        let (mut worst, mut n) = (0.0f64, 0);
        for d in &dots {
            // the middle of mass of a disc is that of its picture: the disc is projected too, by its own points
            let (mut sx, mut sy, mut sn) = (0.0, 0.0, 0.0);
            for k in 0..900 {
                let (r, a) = (9.0 * ((k as f64 + 0.5) / 900.0).sqrt(), k as f64 * 2.39996323);
                let (px, py) = (d[0] + r * a.cos() / w as f64, d[1] + r * a.sin() / h as f64);
                let o = through(&m, [px, py]);
                // light per area there, by how much the area changes
                let e = 1e-4;
                let (ox, oy) = (through(&m, [px + e, py]), through(&m, [px, py + e]));
                let area = ((ox[0] - o[0]) * (oy[1] - o[1]) - (ox[1] - o[1]) * (oy[0] - o[0])).abs() / (e * e);
                let v = (1.0 - (r / 9.0).powi(2)) * area;
                (sx, sy, sn) = (sx + o[0] * v, sy + o[1] * v, sn + v)
            }
            let want = [sx / sn, sy / sn];
            if want[0] < 24.0 || want[1] < 24.0 || want[0] > w as f64 - 24.0 || want[1] > h as f64 - 24.0 {
                continue;
            }
            let (mut gx, mut gy, mut g) = (0.0, 0.0, 0.0);
            for y in (want[1] as usize - 20)..(want[1] as usize + 20) {
                for x in (want[0] as usize - 20)..(want[0] as usize + 20) {
                    let mid = through(&m, *d);
                    if (x as f64 + 0.5 - mid[0]).hypot(y as f64 + 0.5 - mid[1]) < 17.0 {
                        let v = p.at(x, y)[1].max(0.0) as f64;
                        (gx, gy, g) = (gx + v * (x as f64 + 0.5), gy + v * (y as f64 + 0.5), g + v)
                    }
                }
            }
            worst = worst.max((gx / g - want[0]).hypot(gy / g - want[1]));
            n += 1
        }
        println!("{q:?}: {n} dots, at most {worst:.3} px off");
        assert!(n > 40 && worst < 0.1, "{worst}");
    }
}
/// The edge of a pinned picture is as soft as it says, on the screen; and a picture whose corners move is blurred by its movement: the mean of light.
#[test]
fn pinned_edges_and_movement() {
    let f = paint(|_, _| grey(1.0));
    let pin = json!({"top_left": [0.25, 0.1], "top_right": [0.75, 0.2], "bottom_left": [0.25, 0.9], "bottom_right": [0.75, 0.8]});
    let with = |k: &str, v: f64| {
        let mut p = pin.clone();
        p[k] = json!(v);
        p
    };
    // across the left edge, which is upright
    let p = run(&f, "corner_pin", with("softness", 60.0));
    let x0 = 0.25 * W as f64;
    for d in [0.0, 3.0, 6.0, 10.0, 14.0, 19.0] {
        let want = ss(0.0, 60.0 * K, d + 0.5);
        let got = p.at((x0 + d) as usize, 180)[3] as f64;
        assert!((got - want).abs() < 0.02, "{d} px inside: {got} not {want}");
    }
    assert!(p.at(x0 as usize - 2, 180)[3] < 1e-3 && p.at(320, 180)[3] > 0.999);
    // a picture that slides: corners with keyframes
    let moving = |blur: f64, t: f64| {
        let mut s = Setup::new(W, H);
        let mut e = effect("corner_pin", json!({"motion_blur": blur}));
        let sc = schemas::video_fx("corner_pin").unwrap();
        for (id, c) in [("top_left", [0.2, 0.2]), ("top_right", [0.6, 0.2]), ("bottom_left", [0.2, 0.8]), ("bottom_right", [0.6, 0.8])] {
            let k = |t: f64, x: f64| Keyframe::vec(Time::from_secs(t), [x as f32, c[1] as f32, 0.0, 0.0]);
            e.params.set_keys(sc, id, vec![k(0.0, c[0]), k(1.0, c[0] + 1.2)]).unwrap()
        }
        s.clip.fx = vec![e];
        let (p, q) = s.build();
        let o = RenderOpts { transparent: true, ..opts(W, H) };
        let g = scene_frame(Scene::Vista, W as usize, H as usize);
        render_at(&p, &q, Time::from_secs(t), &o, &move |_: &Need| Some(g.clone()))
    };
    let t = 6.0 / 24.0;
    let got = moving(100.0, t);
    let n = 48;
    let mut sum = vec![[0f64; 4]; got.px.len()];
    for i in 0..n {
        let p = moving(0.0, t + ((i as f64 + 0.5) / n as f64 - 0.5) / 24.0);
        for (s, c) in sum.iter_mut().zip(&p.px) {
            if c[3] > 1e-4 {
                (0..3).for_each(|k| s[k] += lin(c[k] / c[3]) * c[3] as f64 / n as f64)
            }
            s[3] += c[3] as f64 / n as f64
        }
    }
    let want = Pic { px: sum.iter().map(|c| if c[3] > 1e-5 { [(code(c[0] / c[3]) * c[3]) as f32, (code(c[1] / c[3]) * c[3]) as f32, (code(c[2] / c[3]) * c[3]) as f32, c[3] as f32] } else { [0.0; 4] }).collect(), ..got.clone() };
    let db = psnr(&got, &want);
    assert!(db > 36.0, "{db:.1} dB of the mean of what passes");
    assert!(psnr(&moving(0.0, t), &want) < db - 4.0);
}

// ------------------------------------------------------------------ fx-lens-blur
/// A point becomes the aperture: a polygon of so many blades, turned and rounded as it says, evenly lit; at the corners the barrel cuts it.
#[test]
fn bokeh_is_the_aperture() {
    let (w, h) = (640.0, 360.0);
    let dot = |cx: f64, cy: f64| paint(move |x, y| if (x - cx).abs() < 1.0 && (y - cy).abs() < 1.0 { grey(1.0) } else { [0.0, 0.0, 0.0, 1.0] });
    let radius = 108.0;
    let r = radius * K;
    // the outline of the aperture in the direction th, radius 1
    let outline = |th: f64, blades: usize, turn: f64, curve: f64| {
        if blades < 3 {
            return 1.0;
        }
        let seg = TAU / blades as f64;
        let x = (th - turn).rem_euclid(seg) - 0.5 * seg;
        let side = (0.5 * seg).cos() / x.cos();
        side + (1.0 - side) * curve
    };
    for (blades, turn, curve, squeeze, cat, at) in [
        (6usize, 0.0f64, 0.0f64, 1.0f64, 0.0f64, [0.5f64, 0.5]),
        (5, 20.0, 0.3, 1.0, 0.0, [0.5, 0.5]),
        (8, 0.0, 1.0, 1.0, 0.0, [0.5, 0.5]),
        (0, 0.0, 0.0, 1.8, 0.0, [0.5, 0.5]),
        (0, 0.0, 0.0, 1.0, 70.0, [0.2, 0.25]),
        (0, 0.0, 0.0, 1.0, 70.0, [0.5, 0.5]),
        (6, 0.0, 0.0, 1.0, 100.0, [0.8, 0.5]),
    ] {
        let c = [at[0] * w, at[1] * h];
        let f = dot(c[0], c[1]);
        let v = json!({"radius": radius, "blades": blades, "rotation": turn, "curvature": curve * 100.0, "anamorphic": squeeze, "cat_eye": cat, "boost": 0});
        let p = run(&f, "lens_blur", v);
        let total: f64 = plain(&f).px.iter().map(|c| lin(c[1])).sum();
        let (sx, sy) = (r / squeeze.sqrt(), r * squeeze.sqrt());
        // what of the aperture the light of this place comes through: the bokeh is the aperture seen from the sensor, turned round
        let inside = |x: f64, y: f64| {
            let (ax, ay) = (-x / sx, -y / sy);
            if ax.hypot(ay) > outline(ay.atan2(ax), blades, turn.to_radians(), curve) {
                return false;
            }
            if cat == 0.0 {
                return true;
            }
            // the second disc lies outwards by 1.1 of its radius at the corner, for all of it
            let half = 0.5 * w.hypot(h);
            let d = [(c[0] + x - 0.5 * w) / half * cat / 100.0 * 1.1, (c[1] + y - 0.5 * h) / half * cat / 100.0 * 1.1];
            (-x / r - d[0]).hypot(-y / r - d[1]) <= 1.0
        };
        let n = r as i32 + 12;
        let share = |x: i32, y: i32| (0..25).filter(|k| inside(x as f64 + ((k % 5) as f64 - 2.0) / 5.0, y as f64 + ((k / 5) as f64 - 2.0) / 5.0)).count() as f64 / 25.0;
        let mut area = 0.0;
        for y in -n..=n {
            for x in -n..=n {
                area += share(x, y)
            }
        }
        let (mut off, mut light, mut wrong) = (0.0, 0.0, 0);
        for y in -n..=n {
            for x in -n..=n {
                let l = lin(p.at((c[0] as i32 + x) as usize, (c[1] as i32 + y) as usize)[1]);
                // (a dot of four pixels: its middle is where four meet)
                let want = share(x, y);
                off += (l / total * area - want).abs();
                light += l;
                wrong += ((l / total * area > 0.5) != (want > 0.5)) as u32
            }
        }
        let rim = TAU * r;
        println!("{blades} blades, {turn}°, {curve}, {squeeze}, cat's eye {cat} at {at:?}: light {:.3}, off {:.2} of the rim, {wrong} pixels", light / total, off / rim);
        // (each pixel of a field is darkened or brightened by its own aperture: a point's light is not kept where that changes)
        if cat == 0.0 {
            assert!((light / total - 1.0).abs() < 0.04, "{}", light / total);
            assert!(off < 0.8 * rim && (wrong as f64) < 0.55 * rim, "{blades} {turn} {curve} {squeeze}: {off:.0} {wrong} of a rim of {rim:.0}");
        } else {
            assert!((wrong as f64) < 0.6 * rim, "{blades} cat's eye {cat} at {at:?}: {wrong} of a rim of {rim:.0}");
        }
    }
    // highlights open up: brighter than the rest of the bokeh by the boost
    let f = paint(|x, y| if (x - 320.0).hypot(y - 180.0) < 4.0 { grey(1.0) } else { grey(0.1) });
    let sum = |v: f64| run(&f, "lens_blur", json!({"radius": 60, "boost": v, "threshold": 0.8, "scene_light": true})).px.iter().map(|c| lin(c[1]) - lin(0.1)).sum::<f64>();
    let (a, b) = (sum(0.0), sum(50.0));
    assert!((b / a - 4.0).abs() < 0.3, "a lamp is {:.2} times as bright with half of the boost (1 + 6 x 0.5)", b / a);
    assert!((run(&f, "lens_blur", json!({"radius": 60, "boost": 50, "threshold": 0.8})).at(60, 60)[1] - 0.1).abs() < 2e-3, "what is dark stays");
}
/// Tilt-shift: sharp within its width, blurred fully beyond the feather, more and more between.
#[test]
fn tilt_shift_has_its_zones() {
    let f = paint(|x, _| if (x as i32 / 8) % 2 == 0 { grey(0.8) } else { grey(0.2) });
    let v = json!({"center": [0.5, 0.5], "angle": 0, "width": 0.2, "feather": 0.3, "radius": 60});
    let p = run(&f, "tilt_shift", v);
    let contrast = |y: usize| {
        let row: Vec<f64> = (200..440).map(|x| p.at(x, y)[1] as f64).collect();
        row.iter().cloned().fold(0.0, f64::max) - row.iter().cloned().fold(1.0, f64::min)
    };
    let bare = 0.6;
    assert!(contrast(180) > bare * 0.98 && contrast(180 + 34) > bare * 0.97, "sharp in the middle: {} {}", contrast(180), contrast(214));
    let far = contrast(180 + 36 + 108 + 12);
    assert!(far < bare * 0.05, "blurred beyond: {far}");
    let steps: Vec<f64> = (0..6).map(|i| contrast(180 + 36 + i * 18)).collect();
    assert!(steps.windows(2).all(|s| s[1] <= s[0] + 0.01), "{steps:?}");
    // an edge is spread by the radius there: its light rises like a Gaussian of half of it
    let edge = paint(|x, _| if x < 320.0 { grey(0.2) } else { grey(0.8) });
    for radius in [30.0, 60.0] {
        let p = run(&edge, "tilt_shift", json!({"center": [0.5, 0.5], "angle": 0, "width": 0.2, "feather": 0.3, "radius": radius}));
        let l: Vec<f64> = (200..440).map(|x| lin(p.at(x, 345)[1])).collect();
        let (mut m, mut s, mut n) = (0.0, 0.0, 0.0);
        for (i, w) in l.windows(2).enumerate() {
            let d = w[1] - w[0];
            (m, n) = (m + d * (200 + i) as f64, n + d)
        }
        l.windows(2).enumerate().for_each(|(i, w)| s += (w[1] - w[0]) * ((200 + i) as f64 - m / n).powi(2));
        let (got, want) = ((s / n).sqrt(), radius * K * 0.5);
        println!("tilt shift {radius}: an edge of {got:.2}, {want:.2}");
        assert!((got / want - 1.0).abs() < 0.12, "{radius}: {got} not {want}");
    }
}

// ------------------------------------------------------------------ fx-mosaic
/// Every cell is the mean of the picture in it, for every shape and size; blocks and blur of a region stay in it.
#[test]
fn every_mosaic_cell_is_its_mean() {
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    let p = plain(&f);
    let (ox, oy) = (W as f64 / 2.0, H as f64 / 2.0);
    for shape in ["square", "hexagon", "triangle", "dot"] {
        for size in [30.0, 75.0, 180.0] {
            let s = size * K;
            let q = run(&f, "mosaic", json!({"size": size, "shape": shape}));
            // the cell of a place, as a number, and its middle
            let cell = |x: f64, y: f64| -> ((i64, i64, i64), P2) {
                let (x, y) = (x - ox, y - oy);
                match shape {
                    "hexagon" => {
                        // pointed at the top, s from side to side: the nearest of the middles
                        let dy = s * 3f64.sqrt() / 2.0;
                        let r0 = (y / dy).round() as i64;
                        let mut best = (f64::MAX, (0, 0, 0), [0.0; 2]);
                        for r in r0 - 1..=r0 + 1 {
                            let shift = r as f64 * 0.5 * s;
                            let i0 = ((x - shift) / s).round() as i64;
                            for i in i0 - 1..=i0 + 1 {
                                let m = [i as f64 * s + shift, r as f64 * dy];
                                let d = (x - m[0]).hypot(y - m[1]);
                                if d < best.0 {
                                    best = (d, (i, r, 0), m)
                                }
                            }
                        }
                        (best.1, best.2)
                    }
                    "triangle" => {
                        let h = s * 3f64.sqrt() / 2.0;
                        let v = y / h;
                        let u = x / s - 0.5 * v;
                        let (iu, iv) = (u.floor(), v.floor());
                        let up = (u - iu) + (v - iv) < 1.0;
                        let k = if up { 1.0 / 3.0 } else { 2.0 / 3.0 };
                        let (mu, mv) = (iu + k, iv + k);
                        ((iu as i64, iv as i64, up as i64), [(mu + 0.5 * mv) * s, mv * h])
                    }
                    _ => {
                        let c = [(x / s).floor(), (y / s).floor()];
                        ((c[0] as i64, c[1] as i64, 0), [(c[0] + 0.5) * s, (c[1] + 0.5) * s])
                    }
                }
            };
            let mut sums: std::collections::HashMap<(i64, i64, i64), ([f64; 3], f64)> = Default::default();
            for y in 0..H as usize {
                for x in 0..W as usize {
                    for k in 0..16 {
                        let c = cell(x as f64 + ((k % 4) as f64 + 0.5) / 4.0, y as f64 + ((k / 4) as f64 + 0.5) / 4.0).0;
                        let e = sums.entry(c).or_default();
                        (0..3).for_each(|i| e.0[i] += p.at(x, y)[i] as f64);
                        e.1 += 1.0
                    }
                }
            }
            let (mut worst, mut n) = (0.0f64, 0);
            for y in (2..H as usize - 2).step_by(3) {
                for x in (2..W as usize - 2).step_by(3) {
                    // whole pixels of one cell, and the middle of a dot
                    let (c, m) = cell(x as f64 + 0.5, y as f64 + 0.5);
                    let inner = [(-1.6, 0.0), (1.6, 0.0), (0.0, -1.6), (0.0, 1.6), (1.2, 1.2), (-1.2, -1.2), (1.2, -1.2), (-1.2, 1.2)]
                        .iter()
                        .all(|(i, j)| cell(x as f64 + 0.5 + i, y as f64 + 0.5 + j).0 == c);
                    let far = (x as f64 + 0.5 - ox - m[0]).hypot(y as f64 + 0.5 - oy - m[1]);
                    if !inner || shape == "dot" && far > 0.4 * s {
                        continue;
                    }
                    let (sum, k) = sums[&c];
                    let g = q.at(x, y);
                    (0..3).for_each(|i| worst = worst.max((g[i] as f64 - sum[i] / k).abs()));
                    n += 1
                }
            }
            println!("{shape} {size}: {worst:.4} at most ({n})");
            assert!(n > 100 && worst < if shape == "square" { 2e-3 } else { 8e-3 }, "{shape} {size}: a cell is {worst:.4} off its mean ({n})");
        }
    }
    // a region: outside of it nothing changes, inside of it all does
    let q = run(&f, "mosaic", json!({"size": 60, "region": "ellipse", "center": [0.4, 0.5], "region_size": [0.1, 0.2], "feather": 0}));
    for y in (0..H as usize).step_by(3) {
        for x in (0..W as usize).step_by(3) {
            let d = (((x as f64 + 0.5) / W as f64 - 0.4) / 0.1).powi(2) + (((y as f64 + 0.5) / H as f64 - 0.5) / 0.2).powi(2);
            assert!(d < 1.1 || q.at(x, y) == p.at(x, y), "{x},{y} is outside");
        }
    }
}

// ------------------------------------------------------------------ fx-masking
/// Whatever the effect: outside of its outline the bytes are those of the picture without it, inside they are those of the effect.
#[test]
fn every_effect_stays_in_its_outline() {
    use pn_model::vector::{VShape, ellipse};
    let (w, h) = (320u32, 180u32);
    let f = scene_frame(Scene::Portrait, w as usize, h as usize);
    let shot = |e: Vec<Effect>| {
        let mut s = Setup::new(w, h);
        s.clip.fx = e;
        let (p, q) = s.build();
        let o = RenderOpts { transparent: true, ..opts(w, h) };
        let f = f.clone();
        let (pic, info) = render_info(&Plan::build(&p, &q, Time::from_secs(1.0), &o), &move |_: &Need| Some(f.clone()));
        assert!(info.complete, "{:?}", info.warnings);
        pic
    };
    let bare = shot(vec![]);
    let mut seen = 0;
    for s in schemas::VIDEO_FX {
        let v = match s.id {
            "lens_distortion" => json!({"amount": 30}),
            "corner_pin" => json!({"top_left": [0.1, 0.12], "top_right": [0.85, 0.02], "bottom_left": [0.04, 0.9], "bottom_right": [0.95, 0.8]}),
            "color_space_transform" => json!({"in_space": "rec709", "out_space": "slog3-sgamut3cine"}),
            "lut" => json!({"path": "builtin:teal_orange"}),
            "ocio" => json!({"mode": "cdl", "slope": [1.2, 1.0, 0.8], "saturation": 0.7}),
            "matte_tools" => json!({"low": 0.1, "high": 0.4, "gamma": 2.0, "invert": true}),
            "chromatic_correction" => json!({"red": 12, "blue": -12}),
            "pin_warp" => json!({"to1": [0.3, 0.22], "to4": [0.7, 0.8]}),
            "curve_warp" => json!({"top_a": [0.33, 0.1], "top_b": [0.66, 0.1]}),
            "flicker_removal" | "gamut_compress" | "background_fill" => continue,
            // what lies outside of its outlines is what it takes away (b_clip_masks.rs)
            "mask" => continue,
            // these lie in their outlines by themselves, look at other moments, or have nothing to do here (b_repair.rs, b_found.rs)
            "patch" | "remove" | "dust" | "repair_frame" | "sky" => continue,
            _ => found_active(s.id).unwrap_or(json!({})),
        };
        let e = effect(s.id, v);
        let full = shot(vec![e.clone()]);
        let mut m = e;
        m.masks = vec![std::sync::Arc::new(VShape::new(1, ellipse([0.5, 0.5], [0.25, 0.35])))];
        let part = shot(vec![m]);
        let (mut outside, mut inside) = (0f32, 0f32);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let d = (((x as f32 + 0.5) / w as f32 - 0.5) / 0.25).powi(2) + (((y as f32 + 0.5) / h as f32 - 0.5) / 0.35).powi(2);
                let far = |a: V4, b: V4| (0..4).map(|k| (a[k] - b[k]).abs()).fold(0f32, f32::max);
                if d > 1.06 {
                    outside = outside.max(far(part.at(x, y), bare.at(x, y)))
                } else if d < 0.94 {
                    inside = inside.max(far(part.at(x, y), full.at(x, y)))
                }
            }
        }
        assert!(outside < 1e-3 && inside < 2e-3, "{}: {outside} outside, {inside} inside", s.id);
        seen += (max_diff(&part, &bare) > 0.01) as u32;
    }
    assert!(seen > 45, "{seen} effects did something");
}
/// The three that the sweep above leaves out, because they want a picture of their own: flicker, colours beyond the gamut, a picture that leaves room.
#[test]
fn the_last_effects_stay_in_their_outline() {
    use pn_model::vector::{VShape, ellipse};
    let (w, h) = (320u32, 180u32);
    let clean = scene(Scene::Portrait, w as usize, h as usize);
    for (id, v) in [("flicker_removal", json!({"mode": "time_lapse", "frames": 4})), ("gamut_compress", json!({})), ("background_fill", json!({}))] {
        let shot = |e: Vec<Effect>| {
            let mut s = if id == "gamut_compress" { Setup::space(w, h, "slog3-sgamut3cine") } else { Setup::new(w, h) };
            if id == "background_fill" {
                s.clip.video.set_json(schemas::clip_video(), "zoom", &json!([0.5, 0.5]), None).unwrap()
            }
            s.clip.fx = e;
            let (p, q) = s.build();
            let rate = q.rate;
            let frames: Vec<FrameRef> = (0..40)
                .map(|i| {
                    let k = if id == "flicker_removal" { 1.0 + 0.10 * (i as f32 * 2.1).sin() } else { 1.0 };
                    frame_rgba(&Pic { px: clean.px.iter().map(|c| [c[0] * k, if id == "gamut_compress" { 0.2 } else { c[1] * k }, c[2] * k, 1.0]).collect(), ..(*clean).clone() })
                })
                .collect();
            let o = RenderOpts { transparent: true, ..opts(w, h) };
            render_at(&p, &q, rate.from_frame(24), &o, &move |n: &Need| Some(frames[(rate.to_frame_round(n.about()).max(0) as usize).min(39)].clone()))
        };
        let e = effect(id, v);
        let (bare, full) = (shot(vec![]), shot(vec![e.clone()]));
        assert!(max_diff(&bare, &full) > 0.01, "{id} does something");
        let mut m = e;
        // (outlines lie on the picture: of the one that is half as large they are twice as large for the same place in the frame)
        let k = if id == "background_fill" { 2.0 } else { 1.0 };
        m.masks = vec![std::sync::Arc::new(VShape::new(1, ellipse([0.5, 0.5], [0.25 * k, 0.35 * k])))];
        let part = shot(vec![m]);
        let far = |a: V4, b: V4| (0..4).map(|k| (a[k] - b[k]).abs()).fold(0f32, f32::max);
        let (mut outside, mut inside) = (0f32, 0f32);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let d = (((x as f32 + 0.5) / w as f32 - 0.5) / 0.25).powi(2) + (((y as f32 + 0.5) / h as f32 - 0.5) / 0.35).powi(2);
                if d > 1.06 {
                    outside = outside.max(far(part.at(x, y), bare.at(x, y)))
                } else if d < 0.94 {
                    inside = inside.max(far(part.at(x, y), full.at(x, y)))
                }
            }
        }
        assert!(outside < 1e-3 && inside < 2e-3 && max_diff(&part, &bare) > 5e-3, "{id}: {outside} outside, {inside} inside");
    }
}
/// A mosaic in an outline that moves: at every moment the cells inside of it are the means of the picture, the pixels outside are the picture.
#[test]
fn a_mosaic_stays_exact_in_an_outline_that_moves() {
    use pn_model::vector::{VShape, ellipse};
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let shot = |id: &str, v: Value, t: f64, masked: bool| {
        let mut s = Setup::new(W, H);
        let mut e = effect(id, v);
        if masked {
            e.masks = vec![std::sync::Arc::new(VShape::new(1, ellipse([0.3, 0.5], [0.15, 0.25])))];
            let k = |t: f64, x: f32, y: f32| Keyframe::vec(Time::from_secs(t), [x, y, 0.0, 0.0]);
            e.mask_params.set_keys(schemas::window(), "track_pos", vec![k(0.0, 0.0, 0.0), k(2.0, 0.4, 0.1)]).unwrap()
        }
        s.clip.fx = vec![e];
        let (p, q) = s.build();
        let g = f.clone();
        render_at(&p, &q, Time::from_secs(t), &opts(W, H), &move |_: &Need| Some(g.clone()))
    };
    let bare = run_at(&f, (W, H), &[], 0.0);
    for (id, v) in [("mosaic", json!({"size": 60})), ("gaussian_blur", json!({"radius": 60}))] {
        for t in [0.0, 1.0, 1.75] {
            let (full, part) = (shot(id, v.clone(), t, false), shot(id, v.clone(), t, true));
            let c = [0.3 + 0.2 * t, 0.5 + 0.05 * t];
            let (mut outside, mut inside, mut n) = (0f32, 0f32, 0);
            for y in 0..H as usize {
                for x in 0..W as usize {
                    let d = (((x as f64 + 0.5) / W as f64 - c[0]) / 0.15).powi(2) + (((y as f64 + 0.5) / H as f64 - c[1]) / 0.25).powi(2);
                    let far = |a: V4, b: V4| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0f32, f32::max);
                    if d > 1.05 {
                        outside = outside.max(far(part.at(x, y), bare.at(x, y)))
                    } else if d < 0.95 {
                        inside = inside.max(far(part.at(x, y), full.at(x, y)));
                        n += 1
                    }
                }
            }
            assert!(outside < 1e-3 && inside < 2e-3 && n > 15_000, "{id} at {t}: {outside} outside, {inside} inside, {n}");
            if id == "mosaic" {
                // cells of 20 px, whole ones within the outline
                let mut whole = 0;
                for j in 0..H as usize / 20 {
                    for i in 0..W as usize / 20 {
                        let inner = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().all(|(a, b)| (((i + a) as f64 * 20.0 / W as f64 - c[0]) / 0.15).powi(2) + (((j + b) as f64 * 20.0 / H as f64 - c[1]) / 0.25).powi(2) < 0.9);
                        if inner {
                            whole += 1;
                            let m = bare.crop(i * 20, j * 20, 20, 20).mean();
                            let g = part.at(i * 20 + 9, j * 20 + 9);
                            assert!((0..3).all(|k| (m[k] - g[k]).abs() < 2e-3), "cell {i},{j} at {t}: {g:?} of {m:?}");
                        }
                    }
                }
                assert!(whole > 15, "{whole}");
            }
        }
    }
}
