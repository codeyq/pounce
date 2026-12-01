//! What each effect promises, in numbers.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

/// One clip with one effect. `t` in seconds.
fn run(f: &FrameRef, w: u32, h: u32, id: &str, v: Value, t: f64) -> Pic {
    layer(f, w, h, json!({}), &[(id, v)], t)
}
/// The same on transparent background with clip properties.
fn layer(f: &FrameRef, w: u32, h: u32, place: Value, fx: &[(&str, Value)], t: f64) -> Pic {
    let mut s = Setup::new(w, h);
    s.clip.fx = fx.iter().map(|(id, v)| effect(id, v.clone())).collect();
    for (k, x) in place.as_object().unwrap() {
        s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
    }
    let (p, q) = s.build();
    let o = RenderOpts { transparent: true, ..opts(w, h) };
    let f = f.clone();
    render_at(&p, &q, q.rate.snap_down(Time::from_secs(t)), &o, &move |_: &Need| Some(f.clone()))
}
fn paint(w: u32, h: u32, f: impl Fn(f32, f32) -> f32 + Sync) -> FrameRef {
    frame(&Pic::from_fn(w as usize, h as usize, |_, _, i, j| {
        let v = f(i as f32 + 0.5, j as f32 + 0.5);
        [v, v, v, 1.0]
    }))
}
fn lin(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
fn sum_lin(p: &Pic) -> f64 {
    p.px.iter().map(|c| lin(c[1])).sum()
}
const W: u32 = 640;
const H: u32 = 360;
/// Output px per px@1080.
const K: f32 = H as f32 / 1080.0;

#[test]
fn gaussian_radius_is_two_sigma_and_keeps_the_mean() {
    let f = paint(W, H, |x, _| if x > W as f32 * 0.5 { 0.8 } else { 0.2 });
    let p = run(&f, W, H, "gaussian_blur", json!({"radius": 60}), 0.0);
    let sigma = 60.0 * K * 0.5;
    for d in [-20i32, -10, -3, 0, 4, 12, 25] {
        let x = W as i32 / 2 + d;
        let want = 0.2 + 0.6 * 0.5 * (1.0 + erf((d as f32 + 0.5) / (sigma * 2f32.sqrt())));
        let got = p.at(x as usize, 100)[0];
        assert!((got - want).abs() < 2e-3, "at {d}: {got} want {want}");
    }
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    let (a, b) = (
        run(&f, W, H, "gaussian_blur", json!({"radius": 80, "edge": "mirror"}), 0.0).mean(),
        scene(Scene::Vista, W as usize, H as usize).mean(),
    );
    assert!((0..3).all(|c| (a[c] - b[c]).abs() < 2e-3), "{a:?} {b:?}");
}
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    if x < 0.0 { -y } else { y }
}
#[test]
fn directional_blur_is_a_box_in_linear_light() {
    let f = paint(W, H, |x, _| if x > W as f32 * 0.5 { 1.0 } else { 0.0 });
    let p = run(&f, W, H, "directional_blur", json!({"length": 150, "angle": 0}), 0.0);
    let len = 150.0 * K;
    for d in [-30i32, -24, -12, 0, 9, 22, 30] {
        let want = ((d as f32 + 0.5) / len + 0.5).clamp(0.0, 1.0);
        let got = lin(p.at((W as i32 / 2 + d) as usize, 90)[0]) as f32;
        assert!((got - want).abs() < 0.02, "at {d}: {got} want {want}");
    }
}
#[test]
fn lens_blur_turns_a_point_into_a_disc() {
    // radius, blades: mean square distance from the centre of a uniform disc is r²/2
    for (radius, q) in [(24.0f32, 1.0f32), (60.0, 1.0), (150.0, 1.0)] {
        let f = paint(W, H, |x, y| if (x - 320.0).abs() < 1.0 && (y - 180.0).abs() < 1.0 { 1.0 } else { 0.0 });
        let before = sum_lin(&run(&f, W, H, "gaussian_blur", json!({"radius": 0}), 0.0));
        let p = run(&f, W, H, "lens_blur", json!({"radius": radius, "boost": 0}), 0.0);
        let r = radius * K * q;
        let (mut m0, mut m2, mut outside) = (0.0, 0.0, 0.0);
        for y in 0..H as usize {
            for x in 0..W as usize {
                let (dx, dy) = (x as f32 + 0.5 - 320.0, y as f32 + 0.5 - 180.0);
                let (l, d2) = (lin(p.at(x, y)[1]), (dx * dx + dy * dy) as f64);
                m0 += l;
                m2 += l * d2;
                if d2.sqrt() as f32 > r + 3.0 {
                    outside += l
                }
            }
        }
        assert!((m0 / before - 1.0).abs() < 0.05, "energy {:.3}", m0 / before);
        let want = (r * r) as f64 * 0.5 + 0.4;
        assert!((m2 / m0 / want - 1.0).abs() < 0.12, "radius {radius}: {:.2} want {want:.2}", m2 / m0);
        assert!(outside / m0 < 0.01, "radius {radius}: {:.3} outside", outside / m0);
    }
}
#[test]
fn glow_adds_light_in_proportion() {
    let f = scene_frame(Scene::Night, W as usize, H as usize);
    let glow = |i: f32| sum_lin(&run(&f, W, H, "glow", json!({"intensity": i, "threshold": 0.5}), 0.0));
    let (a, b, c) = (glow(0.0), glow(40.0), glow(80.0));
    assert!(b > a && ((c - a) / (b - a) - 2.0).abs() < 0.05, "{a} {b} {c}");
    // nothing above the threshold, no glow
    let dark = paint(W, H, |x, _| 0.3 + 0.2 * (x / W as f32));
    let d = max_diff(
        &run(&dark, W, H, "glow", json!({"threshold": 0.8, "knee": 0}), 0.0),
        &run(&dark, W, H, "glow", json!({"intensity": 0}), 0.0),
    );
    assert!(d < 1e-3, "{d}");
}
#[test]
fn halation_is_red_and_outside_the_light() {
    let f = paint(W, H, |x, y| if (x - 320.0).hypot(y - 180.0) < 30.0 { 1.0 } else { 0.05 });
    let p = run(&f, W, H, "halation", json!({"intensity": 100, "radius": 60}), 0.0);
    let (rim, inside) = (p.at(320 + 34, 180), p.at(320, 180));
    assert!(rim[0] > rim[1] * 1.3 && rim[1] >= rim[2], "{rim:?}");
    assert!(max_diff(&Pic { w: 1, h: 1, px: vec![inside] }, &Pic { w: 1, h: 1, px: vec![[1.0; 4]] }) < 0.01, "{inside:?}");
}
#[test]
fn grain_keeps_the_mean_and_never_repeats() {
    let f = paint(W, H, |_, _| 0.45);
    let at = |t: f64, amount: f32| run(&f, W, H, "film_grain", json!({"amount": amount, "saturation": 0, "size": 3.0}), t);
    let flat = at(0.0, 0.0);
    let dev = |p: &Pic| p.px.iter().zip(&flat.px).map(|(a, b)| ((a[1] - b[1]) as f64).powi(2)).sum::<f64>() / p.px.len() as f64;
    let (a, b, c) = (at(0.0, 30.0), at(1.0 / 24.0, 30.0), at(0.0, 60.0));
    assert!((a.mean()[1] - flat.mean()[1]).abs() < 2e-3);
    assert!(((dev(&c) / dev(&a)).sqrt() - 2.0).abs() < 0.05, "{} {}", dev(&a), dev(&c));
    let corr = a.px.iter().zip(&b.px).zip(&flat.px).map(|((a, b), f)| ((a[1] - f[1]) * (b[1] - f[1])) as f64).sum::<f64>()
        / a.px.len() as f64
        / dev(&a);
    assert!(corr.abs() < 0.03, "consecutive frames correlate: {corr}");
    // one clip-local frame has one grain, wherever the clip plays
    assert!(at(0.5, 30.0).px == at(0.5, 30.0).px);
}
#[test]
fn vignette_darkens_corners_only() {
    let f = paint(W, H, |_, _| 0.6);
    let p = run(&f, W, H, "vignette", json!({"amount": 100}), 0.0);
    assert!((p.at(320, 180)[0] - 0.6).abs() < 2e-3 && p.at(2, 2)[0] < 0.35);
    assert!((p.at(2, 2)[0] - p.at(W as usize - 3, H as usize - 3)[0]).abs() < 1e-3);
    let bright = run(&f, W, H, "vignette", json!({"amount": -100}), 0.0);
    assert!(bright.at(2, 2)[0] > 0.65);
}
#[test]
fn reflections_and_inversions_come_back() {
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let plain = layer(&f, W, H, json!({}), &[], 0.0);
    let twice = layer(&f, W, H, json!({}), &[("invert", json!({})), ("invert", json!({}))], 0.0);
    assert!(max_diff(&plain, &twice) < 1.5e-3);
    let m = run(&f, W, H, "mirror", json!({"mode": "left_to_right"}), 0.0);
    for y in (0..H as usize).step_by(7) {
        for x in 0..W as usize {
            let (a, b) = (m.at(x, y), m.at(W as usize - 1 - x, y));
            assert!((0..3).all(|c| (a[c] - b[c]).abs() < 2e-3), "{x},{y}");
        }
    }
    let k = run(&f, W, H, "kaleidoscope", json!({"segments": 6}), 0.0);
    let (a, b) = (k.at(320 + 60, 180 + 25), k.at(320 + 60, 179 - 25));
    assert!((0..3).all(|c| (a[c] - b[c]).abs() < 0.02), "{a:?} {b:?}");
}
#[test]
fn tone_effects_hit_their_targets() {
    let f = paint(W, H, |x, _| (x - 0.5) / (W - 1) as f32);
    let t = run(&f, W, H, "tint", json!({"shadows": [0.2, 0.0, 0.4, 1.0], "highlights": [1.0, 0.9, 0.5, 1.0]}), 0.0);
    // swatches are sRGB, the picture gamma 2.4
    let code = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }.powf(1.0 / 2.4) as f32;
    let (lo, hi) = (t.at(0, 50), t.at(W as usize - 1, 50));
    for c in 0..3 {
        assert!((lo[c] - code([0.2, 0.0, 0.4][c])).abs() < 4e-3, "{lo:?}");
        assert!((hi[c] - code([1.0, 0.9, 0.5][c])).abs() < 4e-3, "{hi:?}");
    }
    let p = run(&f, W, H, "posterize", json!({"levels": 5}), 0.0);
    // plateaus, with a pixel or two between them
    let row: Vec<i32> = (0..W as usize).map(|x| (p.at(x, 10)[0] * 1000.0).round() as i32).collect();
    let mut seen: Vec<i32> = row.windows(3).filter(|w| w[0] == w[1] && w[1] == w[2]).map(|w| w[0]).collect();
    seen.dedup();
    assert_eq!(seen, [0, 250, 500, 750, 1000]);
    assert!(row.iter().filter(|v| **v % 250 != 0).count() <= 12);
    let l = run(&paint(W, H, |_, _| 0.8), W, H, "scanlines", json!({"spacing": 12, "thickness": 25, "opacity": 60}), 0.0);
    assert!((l.mean()[0] - 0.8 * (1.0 - 0.25 * 0.6)).abs() < 3e-3, "{:?}", l.mean());
}
#[test]
fn mosaic_cells_are_means() {
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    let plain = layer(&f, W, H, json!({}), &[], 0.0);
    let m = run(&f, W, H, "mosaic", json!({"size": 60}), 0.0);
    let cell = (60.0 * K) as usize;
    for (cx, cy) in [
        (W as usize / 2, H as usize / 2),
        (W as usize / 2 - 5 * cell, H as usize / 2 - 3 * cell),
        (W as usize / 2 + 9 * cell, H as usize / 2 + 2 * cell),
    ] {
        let c = plain.crop(cx, cy, cell, cell).mean();
        for (dx, dy) in [(0, 0), (cell - 1, 0), (cell / 2, cell - 1)] {
            let v = m.at(cx + dx, cy + dy);
            assert!((0..3).all(|k| (v[k] - c[k]).abs() < 1.5e-3), "{v:?} {c:?}");
        }
    }
}
#[test]
fn keys_match_the_truth() {
    let px = 1.0 / H as f32;
    let truth = Pic::from_fn(W as usize, H as usize, |x, y, _, _| [green_truth(x, y, px); 4]);
    let f = scene_frame(Scene::Green, W as usize, H as usize);
    let k = run(&f, W, H, "chroma_key", json!({}), 0.0);
    let n = k.px.len() as f64;
    let rms = (k.px.iter().zip(&truth.px).map(|(a, b)| ((a[3] - b[3]) as f64).powi(2)).sum::<f64>() / n).sqrt();
    assert!(rms < 0.025, "matte error {rms}");
    // clean inside and outside, no green left
    let (mut hole, mut dirt, mut green) = (0f32, 0f32, 0f32);
    for (a, b) in k.px.iter().zip(&truth.px) {
        if b[3] > 0.9999 {
            hole = hole.max(1.0 - a[3])
        }
        if b[3] < 1e-4 {
            dirt = dirt.max(a[3])
        }
        if a[3] > 0.5 {
            green = green.max((a[1] - a[0].max(a[2])) / a[3])
        }
    }
    assert!(hole < 0.02 && dirt < 0.02 && green < 0.06, "hole {hole} dirt {dirt} green {green}");
    let ramp = paint(W, H, |x, _| (x - 0.5) / (W - 1) as f32);
    let l = run(&ramp, W, H, "luma_key", json!({"low": 0.3, "low_soft": 0.1, "high": 0.8, "high_soft": 0.1}), 0.0);
    let at = |v: f32| l.at((v * (W - 1) as f32).round() as usize, 40)[3];
    for (v, want) in [(0.1, 0.0), (0.25, 0.5), (0.35, 1.0), (0.75, 1.0), (0.85, 0.5), (0.95, 0.0)] {
        assert!((at(v) - want).abs() < 0.02, "{v}: {} want {want}", at(v));
    }
}
#[test]
fn masks_have_the_right_area() {
    let f = paint(W, H, |_, _| 0.7);
    let area = |v: Value| run(&f, W, H, "shape_mask", v, 0.0).px.iter().map(|p| p[3] as f64).sum::<f64>();
    let (a, b) = (0.2 * W as f64, 0.3 * H as f64);
    let pi = std::f64::consts::PI;
    for (shape, want) in [("ellipse", pi * a * b), ("rectangle", 4.0 * a * b), ("polygon", 2.5 * (2.0 * pi / 5.0).sin() * a * b)] {
        let got = area(json!({"shape": shape, "size": [0.2, 0.3], "feather": 0}));
        assert!((got / want - 1.0).abs() < 0.01, "{shape}: {got:.0} want {want:.0}");
        // a feather moves nothing but the softness
        let soft = area(json!({"shape": shape, "size": [0.2, 0.3], "feather": 12}));
        assert!((soft / want - 1.0).abs() < 0.03, "{shape} soft: {soft:.0} want {want:.0}");
        let inv = area(json!({"shape": shape, "size": [0.2, 0.3], "feather": 0, "invert": true}));
        assert!((got + inv - (W * H) as f64).abs() < 2.0, "{shape} inverse");
    }
}
#[test]
fn shadow_and_border_measure_up() {
    // a centred picture of half size: 160..480 x 90..270
    let f = paint(W, H, |_, _| 0.8);
    let place = json!({"zoom": [0.5, 0.5]});
    let s = layer(&f, W, H, place.clone(), &[("drop_shadow", json!({"distance": 60, "angle": 135, "blur": 0, "opacity": 50}))], 0.0);
    let d = (60.0 * K * std::f32::consts::FRAC_1_SQRT_2).round() as usize;
    assert!(s.at(480 + d / 2, 270 + d / 2)[3] > 0.45 && s.at(480 + d / 2, 270 + d / 2)[0] < 0.01, "{:?}", s.at(480 + d / 2, 270 + d / 2));
    assert!(s.at(480 + d + 3, 200)[3] < 0.02 && s.at(160 - 4, 200)[3] < 0.02 && s.at(300, 180)[0] > 0.79);
    for (pos, inner, outer) in [("inside", 12.0, 0.0), ("center", 6.0, 6.0), ("outside", 0.0, 12.0)] {
        let b = layer(&f, W, H, place.clone(), &[("border", json!({"width": 36, "position": pos, "color": [1.0, 0.0, 0.0, 1.0]}))], 0.0);
        // coverage of red along a line through the right edge (x = 480)
        let red: f32 = (440..520)
            .map(|x| {
                let p = b.at(x, 180);
                if p[3] > 0.0 { p[3] * (1.0 - (p[1] / p[3] / 0.8).clamp(0.0, 1.0)) } else { 0.0 }
            })
            .sum();
        let want = inner + outer;
        assert!((red - want).abs() < 0.6, "{pos}: width {red} want {want}");
        let edge: f32 = (440..520).map(|x| b.at(x, 180)[3]).sum::<f32>() - 40.0;
        assert!((edge - outer).abs() < 0.6, "{pos}: reaches {edge} want {outer}");
    }
}
#[test]
fn corner_pin_puts_corners_where_asked() {
    let quad = |x: f32, y: f32| {
        [[1.0f32, 0.1, 0.1], [0.1, 1.0, 0.1], [0.1, 0.1, 1.0], [1.0, 1.0, 0.1]][(x > 0.5) as usize + 2 * (y > 0.5) as usize]
    };
    let f = frame(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
        let c = quad((i as f32 + 0.5) / W as f32, (j as f32 + 0.5) / H as f32);
        [c[0], c[1], c[2], 1.0]
    }));
    let c = [[0.2, 0.1], [0.9, 0.25], [0.1, 0.8], [0.7, 0.95]];
    let p = run(&f, W, H, "corner_pin", json!({"top_left": c[0], "top_right": c[1], "bottom_left": c[2], "bottom_right": c[3]}), 0.0);
    let mid = [0.475, 0.525];
    for (i, q) in c.iter().enumerate() {
        // just inside each corner its colour, just outside nothing
        let at = |k: f32| p.at(((q[0] + (mid[0] - q[0]) * k) * W as f32) as usize, ((q[1] + (mid[1] - q[1]) * k) * H as f32) as usize);
        let want = quad((i % 2) as f32, (i / 2) as f32);
        let (a, b) = (at(0.06), at(-0.06));
        assert!(a[3] > 0.99 && (0..3).all(|k| (a[k] - want[k]).abs() < 0.03), "{i}: {a:?} want {want:?}");
        assert!(b[3] < 0.01, "{i}: {b:?}");
    }
}
#[test]
fn restoration_gets_closer_to_the_truth() {
    // haze: light from the scene fades, light from the air is added
    let (w, h) = (W as usize, H as usize);
    let clean = scene(Scene::Vista, w, h);
    let hazy = Pic::from_fn(w, h, |_, _, i, j| {
        let c = clean.at(i as usize, j as usize);
        std::array::from_fn(|k| if k == 3 { 1.0 } else { ((lin(c[k]) as f32) * 0.45 + 0.35).powf(1.0 / 2.4) })
    });
    let d = run(&frame(&hazy), W, H, "dehaze", json!({"amount": 100, "shadows": 0}), 0.0);
    assert!(psnr(&d, &clean) > psnr(&hazy, &clean) + 2.0, "dehaze {:.1} from {:.1}", psnr(&d, &clean), psnr(&hazy, &clean));
    let contrast = |p: &Pic| {
        let m = p.mean()[1] as f64;
        (p.px.iter().map(|c| (c[1] as f64 - m).powi(2)).sum::<f64>() / p.px.len() as f64).sqrt()
    };
    assert!(contrast(&d) > contrast(&hazy) * 1.3, "contrast {} from {}", contrast(&d), contrast(&hazy));
    // banding
    let smooth_ = Pic::from_fn(w, h, |x, y, _, _| {
        let v = 0.3 + 0.25 * x * 0.5 + 0.1 * y;
        [v, v * 0.9, v * 0.8, 1.0]
    });
    let banded = Pic { w, h, px: smooth_.px.iter().map(|p| p.map(|v| (v * 48.0).round() / 48.0)).collect() };
    let b = run(&frame(&banded), W, H, "deband", json!({"strength": 100, "radius": 64, "grain": 0}), 0.0);
    assert!(psnr(&b, &smooth_) > psnr(&banded, &smooth_) + 6.0, "deband {:.1} from {:.1}", psnr(&b, &smooth_), psnr(&banded, &smooth_));
    // noise
    let (noisy, portrait_) = (scene_frame(Scene::Noisy, w, h), scene(Scene::Portrait, w, h));
    let n = run(&noisy, W, H, "noise_reduction", json!({"luma": 60, "chroma": 60, "frames": 0}), 0.0);
    let before = psnr(&scene(Scene::Noisy, w, h), &portrait_);
    assert!(psnr(&n, &portrait_) > before + 5.0, "nr {:.1} from {before:.1}", psnr(&n, &portrait_));
}
#[test]
fn beauty_smooths_skin_not_eyes() {
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let plain = layer(&f, W, H, json!({}), &[], 0.0);
    let b = run(&f, W, H, "beauty", json!({"amount": 100, "detail": 0, "brighten": 0}), 0.0);
    // texture = difference to a local mean
    let rough = |p: &Pic, x: usize, y: usize, n: usize| {
        let c = p.crop(x, y, n, n);
        let s = c.box_down(4).resize(n, n);
        c.px.iter().zip(&s.px).map(|(a, b)| ((a[1] - b[1]) as f64).powi(2)).sum::<f64>()
    };
    let at = |x: f32, y: f32| ((x * H as f32) as usize, (y * H as f32) as usize);
    let (cheek, eye) = (at(0.80, 0.50), at(0.80, 0.39));
    let (s, e) = (
        rough(&b, cheek.0, cheek.1, 24) / rough(&plain, cheek.0, cheek.1, 24),
        rough(&b, eye.0, eye.1, 20) / rough(&plain, eye.0, eye.1, 20),
    );
    assert!(s < 0.6 && e > 0.85, "skin keeps {s:.2}, eyes keep {e:.2}");
}
#[test]
fn colour_effects_match_the_reference() {
    use pn_color::*;
    let (w, h) = (48usize, 27usize);
    let pic = Pic::from_fn(w, h, |_, _, i, j| {
        [(i % 8) as f32 / 8.0 + 0.05, (j % 9) as f32 / 10.0 + 0.04, ((i / 8 + j / 9) % 5) as f32 / 5.0 + 0.1, 1.0]
    });
    let plain = layer(&frame(&pic), w as u32, h as u32, json!({}), &[], 0.0);
    let x = layer(
        &frame(&pic),
        w as u32,
        h as u32,
        json!({}),
        &[("color_space_transform", json!({"in_space": "rec709", "out_space": "slog3-sgamut3cine"}))],
        0.0,
    );
    let (a, b) = (space("rec709"), space("slog3-sgamut3cine"));
    for (p, q) in plain.px.iter().zip(&x.px) {
        let l = a.gamut.to(b.gamut).apply([0, 1, 2].map(|c| a.tf.decode(p[c] as f64)));
        for c in 0..3 {
            let want = b.tf.encode(l[c]) as f32;
            assert!((q[c] - want).abs() < 4e-3, "{q:?} want[{c}] {want}");
        }
    }
    let l = layer(&frame(&pic), w as u32, h as u32, json!({}), &[("lut", json!({"path": "builtin:teal_orange"}))], 0.0);
    let lut = looks::builtin("teal_orange").unwrap();
    for (p, q) in plain.px.iter().zip(&l.px) {
        let want = lut.sample([p[0], p[1], p[2]]);
        assert!((0..3).all(|c| (q[c] - want[c]).abs() < 6e-3), "{q:?} want {want:?}");
    }
}
/// Exposure jumping by ±12 % from frame to frame.
#[test]
fn flicker_is_evened_out() {
    let (w, h) = (W as usize, H as usize);
    let clean = scene(Scene::Vista, w, h);
    let gain = |i: i64| 1.0 + 0.12 * [0.9f32, -0.7, 0.3, -1.0, 0.6, -0.2][i.rem_euclid(6) as usize];
    let frames: Vec<FrameRef> = (0..6)
        .map(|i| {
            let px = clean
                .px
                .iter()
                .map(|p| std::array::from_fn(|c| if c == 3 { 1.0 } else { (lin(p[c]) as f32 * gain(i)).powf(1.0 / 2.4) }))
                .collect();
            frame_idx(&Pic { w, h, px }, i)
        })
        .collect();
    let levels = |v: Value| -> Vec<f64> {
        let mut s = Setup::new(W, H);
        s.clip.fx = vec![effect("flicker_removal", v)];
        let (p, q) = s.build();
        let pick = |n: &Need| Some(frames[((n.about().secs() * q.rate.fps()).round() as usize) % 6].clone());
        (24..36).map(|i| sum_lin(&render_at(&p, &q, q.rate.from_frame(i), &opts(W, H), &pick))).collect()
    };
    let spread = |v: &[f64]| {
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (v.iter().map(|x| (x / m - 1.0).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    };
    let (before, after) = (spread(&levels(json!({"strength": 0}))), spread(&levels(json!({"mode": "time_lapse", "frames": 6}))));
    assert!(before > 0.06 && after < before * 0.3, "{before:.4} -> {after:.4}");
}
