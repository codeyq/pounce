//! Effects of light, tape, repair and movement against formulas and measurements that are written here (fx-clarity, fx-diffusion, fx-lens-flare, fx-analog,
//! fx-glitch, fx-chromatic-ab, fx-deband, fx-deflicker, fx-beauty, fx-camera-shake, fx-film-look).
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

fn run_at(f: &FrameRef, (w, h): (u32, u32), fx: &[(&str, Value)], t: f64) -> Pic {
    let mut s = Setup::new(w, h);
    s.clip.fx = fx.iter().map(|(id, v)| effect(id, v.clone())).collect();
    s.clip.dur = Time::SECOND * 60;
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
fn luma709(c: V4) -> f64 {
    0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64
}
/// Amplitude of a wave across the picture with so many pixels a turn, over whole turns of the middle.
fn wave(p: &Pic, turn: f64) -> f64 {
    let n = ((400.0 / turn).floor() * turn).round() as usize;
    let (x0, y) = ((W as usize - n) / 2, H as usize / 2);
    let (mut a, mut b) = (0.0, 0.0);
    for x in x0..x0 + n {
        let (s, c) = (TAU * (x as f64 + 0.5) / turn).sin_cos();
        let v = p.at(x, y)[1] as f64;
        (a, b) = (a + v * s, b + v * c)
    }
    2.0 * a.hypot(b) / n as f64
}

// ------------------------------------------------------------------ fx-clarity
/// The contrast of a wave in the middle of a band is raised or lowered by what the band is set to, within 5 %; the other bands' waves stay. An edge of
/// full height gets no rims, grey stays grey, the midtones alone when asked for.
#[test]
fn contrast_of_a_band_is_its_setting() {
    // turns in px@1080 in the middle of texture, clarity, structure (bands end at sigma 2.5, 20, 160)
    let turns = [("texture", 5.0f64), ("clarity", 43.3), ("structure", 346.0)];
    for (id, turn) in turns {
        let px = turn * K;
        // (a wave of two pixels cannot be measured at this size: the texture's is measured in a larger picture below)
        if px < 4.0 {
            continue;
        }
        let f = paint(|x, _| grey((0.5 + 0.04 * (TAU * x / px).sin()) as f32));
        let bare = wave(&plain(&f), px);
        for v in [-80.0, -40.0, 30.0, 60.0, 100.0] {
            let mut set = json!({"structure": 0, "clarity": 0, "texture": 0});
            set[id] = json!(v);
            let got = wave(&run(&f, "clarity", set), px) / bare;
            let want = 1.0 + v / 100.0;
            // what is set is what is gained, within 5 %
            assert!((got - want).abs() < 0.05 * (v / 100.0f64).abs() + 0.012, "{id} {v}: the contrast is {got:.3} times, not {want:.2}");
        }
        for (other, _) in turns.iter().filter(|t| t.0 != id) {
            let mut set = json!({"structure": 0, "clarity": 0, "texture": 0});
            set[*other] = json!(60);
            let got = wave(&run(&f, "clarity", set), px) / bare;
            assert!((got - 1.0).abs() < 0.12, "{other} changes the wave of {id}: {got:.3}");
        }
    }
    // texture at 1080 lines
    let (w, h) = (1920u32, 1080u32);
    let f = frame_rgba(&Pic::from_fn(w as usize, h as usize, |_, _, i, _| grey((0.5 + 0.04 * (TAU * (i as f64 + 0.5) / 6.0).sin()) as f32)));
    let amp = |p: &Pic| {
        let (mut a, mut b) = (0.0, 0.0);
        for x in 600..1200 {
            let (s, c) = (TAU * (x as f64 + 0.5) / 6.0).sin_cos();
            let v = p.at(x, 500)[1] as f64;
            (a, b) = (a + v * s, b + v * c)
        }
        a.hypot(b)
    };
    let bare = amp(&run_at(&f, (w, h), &[], 0.0));
    for v in [-60.0, 50.0, 100.0] {
        let got = amp(&run_at(&f, (w, h), &[("clarity", json!({"clarity": 0, "texture": v}))], 0.0)) / bare;
        assert!((got - 1.0 - v / 100.0).abs() < 0.05 * (1.0 + v / 100.0f64).max(1.0), "texture {v}: {got:.3}");
    }
    let edge = paint(|x, _| if x < 320.0 { grey(0.15) } else { grey(0.85) });
    let p = run(&edge, "clarity", json!({"clarity": 60}));
    let (lo, hi) = p.px.iter().fold((1.0f32, 0.0f32), |a, c| (a.0.min(c[1]), a.1.max(c[1])));
    assert!(lo > 0.15 - 0.07 && hi < 0.85 + 0.07, "rims: {lo} {hi}");
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let (a, b) = (plain(&f), run(&f, "clarity", json!({"clarity": 50, "texture": 50})));
    let worst = a.px.iter().zip(&b.px).map(|(x, y)| ((x[0] - x[1]) - (y[0] - y[1])).abs().max(((x[2] - x[1]) - (y[2] - y[1])).abs())).fold(0.0, f32::max);
    assert!(worst < 2e-3, "colour differences stay: {worst}");
    // midtones only: a wave in the shadows is left alone, one in the middle is not
    let at = |mid: f64| {
        let px = 33.0 * K;
        let f = paint(move |x, _| grey((mid + 0.02 * (TAU * x / px).sin()) as f32));
        wave(&run(&f, "clarity", json!({"clarity": 60, "midtones": 100})), px) / wave(&plain(&f), px)
    };
    assert!(at(0.5) > 1.5 && at(0.06) < 1.2, "{} {}", at(0.5), at(0.06));
}
/// Dehaze takes away the veil it was made for: light of the air mixed in by a known share comes back, and the amount is gradual.
#[test]
fn haze_is_taken_off_by_the_amount() {
    let (w, h) = (W as usize, H as usize);
    let clean = scene(Scene::Vista, w, h);
    let hazy = Pic::from_fn(w, h, |_, _, i, j| {
        let c = clean.at(i as usize, j as usize);
        std::array::from_fn(|k| if k == 3 { 1.0 } else { code(lin(c[k]) * 0.5 + 0.3) as f32 })
    });
    let f = frame_rgba(&hazy);
    let off = |v: f64| psnr(&run(&f, "dehaze", json!({"amount": v, "shadows": 0})), &clean);
    let steps: Vec<f64> = [0.0, 25.0, 50.0, 75.0, 100.0].iter().map(|v| off(*v)).collect();
    assert!(steps.windows(2).all(|s| s[1] > s[0] + 0.3) && steps[4] > steps[0] + 3.0, "{steps:?}");
    let dark = |v: f64| {
        let p = run(&f, "dehaze", json!({"amount": v, "shadows": 0}));
        let mut l: Vec<f64> = p.px.iter().map(|c| lin(c[0]).min(lin(c[1])).min(lin(c[2]))).collect();
        l.sort_by(f64::total_cmp);
        l[l.len() / 20]
    };
    assert!(dark(0.0) > 0.28 && dark(100.0) < 0.12, "the darkest parts: {} {}", dark(0.0), dark(100.0));
    assert!(dark(-60.0) > dark(0.0), "a negative amount adds haze");
}

// ------------------------------------------------------------------ fx-diffusion
/// The halo of a point is the kernel: four Gaussians, so much of the light in each, what is left stays. Nothing is lost, zero is nothing.
#[test]
fn diffusion_is_its_kernel() {
    let dot = paint(|x, y| if (x - 320.0).abs() < 2.0 && (y - 180.0).abs() < 2.0 { grey(1.0) } else { [0.0, 0.0, 0.0, 1.0] });
    let bare = plain(&dot);
    let sum = |p: &Pic| p.px.iter().map(|c| lin(c[1])).sum::<f64>();
    for (strength, size) in [(40.0, 120.0), (100.0, 200.0)] {
        let p = run(&dot, "diffusion", json!({"strength": strength, "size": size, "highlights": 0, "black": 0}));
        assert!((sum(&p) / sum(&bare) - 1.0).abs() < 0.03, "light: {:.3}", sum(&p) / sum(&bare));
        let share = strength / 100.0 * 0.8;
        let total = sum(&bare);
        let halo: Vec<(f64, f64)> = [(0.06, 0.28), (0.18, 0.28), (0.5, 0.26), (1.2, 0.18)].iter().map(|(s, w)| (s * size * K * 0.5, *w)).collect();
        // beside the dot: what the Gaussians have there (the dot is 4 pixels wide)
        for d in [8.0, 14.0, 22.0, 34.0, 50.0] {
            let want: f64 = halo
                .iter()
                .map(|(s, w)| {
                    let v = s * s + 16.0 / 12.0;
                    // (the middle of the pixel)
                    share * total * w / (TAU * v) * (-((d + 0.5) * (d + 0.5) + 0.25) / (2.0 * v)).exp()
                })
                .sum();
            let got = lin(p.at((320.0 + d) as usize, 180)[1]);
            assert!((got / want - 1.0).abs() < 0.10 || (got - want).abs() < 2e-5, "{strength} {size} at {d}: {got:.2e}, not {want:.2e}");
        }
        // what stays in its place
        let mid = lin(p.at(320, 180)[1]);
        assert!(mid > 1.0 - share && mid < 1.0 - share + 0.35 * share, "{mid}");
    }
    let f = scene_frame(Scene::Night, W as usize, H as usize);
    let a = plain(&f);
    assert!(run(&f, "diffusion", json!({"strength": 0, "black": 0})).px == a.px, "zero is nothing");
    // highlights: what is dark gives nothing away
    let two = paint(|x, _| if x < 320.0 { grey(0.25) } else { grey(1.0) });
    let p = run(&two, "diffusion", json!({"strength": 60, "size": 60, "highlights": 100}));
    let q = run(&two, "diffusion", json!({"strength": 60, "size": 60, "highlights": 0}));
    let (bright, dark) = ((p.at(321, 90)[1], q.at(321, 90)[1]), (p.at(314, 90)[1], q.at(314, 90)[1]));
    assert!(bright.0 < 0.99 && (bright.0 - bright.1).abs() < 0.02 && dark.0 > 0.27 && dark.1 > 0.27, "{bright:?} {dark:?}");
    // blacks are lifted towards the light of the whole picture, white does not rise
    let p = run(&two, "diffusion", json!({"strength": 0, "black": 100}));
    assert!(p.at(260, 180)[1] > 0.30 && p.at(380, 180)[1] < 1.0, "{} {}", p.at(260, 180)[1], p.at(380, 180)[1]);
    assert!((sum(&p) / sum(&plain(&two)) - 1.0).abs() < 0.02, "it is light that moves");
}

/// fx-diffusion, "black lift": the light of the whole picture, blurred by a Gaussian of 0.35 of its height, lies over it with 0.15 of its light at 100.
#[test]
fn black_is_lifted_by_the_light_of_the_picture() {
    let two = paint(|x, _| if x < 320.0 { [0.0, 0.0, 0.0, 1.0] } else { grey(1.0) });
    let phi = |z: f64| {
        // the normal distribution, summed up
        let n = 4000;
        (0..n).map(|i| -8.0 + (z + 8.0) * (i as f64 + 0.5) / n as f64).map(|t| (-t * t / 2.0).exp()).sum::<f64>() * (z + 8.0) / n as f64 / TAU.sqrt()
    };
    let sigma = 0.35 * H as f64;
    for black in [30.0, 100.0] {
        let p = run(&two, "diffusion", json!({"strength": 0, "black": black}));
        for x in [160.0f64, 220.0, 260.0, 300.0] {
            let want = 0.15 * black / 100.0 * phi((x + 0.5 - 320.0) / sigma);
            let got = lin(p.at(x as usize, 180)[1]);
            assert!((got / want - 1.0).abs() < 0.06, "{black} at {x}: {got:.5} of light, {want:.5} by the veil");
        }
        // and it takes as much from what is white
        let (got, want) = (lin(p.at(400, 180)[1]), 1.0 - 0.15 * black / 100.0 * (1.0 - phi(80.5 / sigma)));
        assert!((got - want).abs() < 0.01, "{black} in white: {got:.4}, {want:.4} by the veil");
    }
}

// ------------------------------------------------------------------ fx-lens-flare
/// Parts where they belong: the glare on the lamp, ghosts on the line through the middle, a streak across; the light added is in proportion to the
/// intensity and to how much of the lamp is seen, and a moved lamp moves all of it.
#[test]
fn flares_are_where_their_lamp_is() {
    let dark = paint(|_, _| grey(0.05));
    let none = plain(&dark);
    let add = |v: Value| -> Vec<f64> {
        let p = run(&dark, "lens_flare", v);
        p.px.iter().zip(&none.px).map(|(a, b)| lin(a[0]) + lin(a[1]) + lin(a[2]) - lin(b[0]) - lin(b[1]) - lin(b[2])).collect()
    };
    for style in ["spherical", "anamorphic", "starburst", "warm"] {
        let base = json!({"style": style, "position": [0.25, 0.3], "intensity": 30});
        let a = add(base.clone());
        let total: f64 = a.iter().sum();
        assert!(total > 1.0, "{style}: {total}");
        let mut b = base.clone();
        b["intensity"] = json!(60);
        let twice = add(b);
        assert!(a.iter().zip(&twice).all(|(x, y)| (y - 2.0 * x).abs() < 0.03 + 0.03 * y.abs()), "{style}: in proportion to the intensity");
        // the brightest place is the lamp
        let i = (0..a.len()).max_by(|x, y| a[*x].total_cmp(&a[*y])).unwrap();
        let (x, y) = (i % W as usize, i / W as usize);
        assert!((x as f64 - 160.0).abs() < 3.0 && (y as f64 - 108.0).abs() < 3.0, "{style}: {x},{y}");
        // moved, everything on the lamp moves with it
        let mut m = base.clone();
        m["position"] = json!([0.35, 0.3]);
        (m["ghosts"], m["streak"]) = (json!(0), json!(0));
        let mut still = base.clone();
        (still["ghosts"], still["streak"]) = (json!(0), json!(0));
        let (p, q) = (add(still), add(m));
        let d = (0.1 * W as f64) as usize;
        for y in (60..160).step_by(7) {
            for x in (100..220).step_by(7) {
                assert!((p[y * W as usize + x] - q[y * W as usize + x + d]).abs() < 0.02, "{style} at {x},{y}");
            }
        }
    }
    // ghosts alone: light lies about the line from the lamp through the middle of the frame, on both sides of it
    let g = add(json!({"style": "spherical", "position": [0.2, 0.2], "intensity": 100, "glare": 0, "streak": 0, "ghosts": 100}));
    let (ax, ay) = ((0.5 - 0.2) * W as f64, (0.5 - 0.2) * H as f64);
    let l = ax.hypot(ay);
    let (mut on, mut past, mut off) = (0.0, 0.0, 0.0);
    for y in 0..H as usize {
        for x in 0..W as usize {
            let (dx, dy) = (x as f64 + 0.5 - 0.2 * W as f64, y as f64 + 0.5 - 0.2 * H as f64);
            let (along, across) = ((dx * ax + dy * ay) / l, (dx * ay - dy * ax).abs() / l);
            let v = g[y * W as usize + x];
            if across > 0.32 * H as f64 * 0.5 + 4.0 {
                off += v
            } else if along > l {
                past += v
            } else {
                on += v
            }
        }
    }
    assert!(on > 1.0 && past > 1.0 && off < 0.02 * (on + past), "{on} {past} {off}");
    // a streak is across and thin
    let s = add(json!({"style": "anamorphic", "position": [0.5, 0.5], "intensity": 100, "glare": 0, "ghosts": 0}));
    let at = |x: usize, y: usize| s[y * W as usize + x];
    assert!(at(420, 180) > 0.1 && at(420, 180) > 20.0 * at(420, 230) && (at(220, 180) / at(419, 180) - 1.0).abs() < 0.05, "{} {}", at(420, 180), at(420, 230));
    // occlusion: the lamp's disc of light is hidden by so much; what is added is that much less
    let half = |share: f64| {
        let r = 0.02 * H as f64;
        // dark covers the disc from the left: a chord that leaves `share` of it
        let mut cut = -r;
        let mut best = f64::MAX;
        for i in 0..2000 {
            let x = -r + 2.0 * r * i as f64 / 2000.0;
            let a = (r * r * (x / r).acos() - x * (r * r - x * x).sqrt()) / (PI * r * r);
            if (a - share).abs() < best {
                (best, cut) = ((a - share).abs(), x)
            }
        }
        let f = paint(move |x, y| if (x - 320.0).hypot(y - 180.0) < 2.0 * r && x - 320.0 > cut { grey(0.9) } else { grey(0.1) });
        let v = json!({"position": [0.5, 0.5], "intensity": 20, "occlusion": true, "threshold": 0.5});
        let (p, q) = (run(&f, "lens_flare", v), plain(&f));
        p.px.iter().zip(&q.px).map(|(a, b)| lin(a[1]) - lin(b[1])).sum::<f64>()
    };
    let whole = half(1.0);
    for share in [0.25, 0.5, 0.75] {
        let got = half(share) / whole;
        assert!((got - share).abs() < 0.04, "{share} of the lamp is seen, {got:.3} of the flare");
    }
    assert!(half(0.0) < 0.02 * whole);
    assert!(run(&dark, "lens_flare", json!({"intensity": 0})).px == none.px);
}

// ------------------------------------------------------------------ fx-analog
/// Blocks of 8 x 8: their frequencies are whole steps of the quality, brightness and colour, and a better quality is nearer to the picture.
#[test]
fn jpeg_blocks_have_whole_steps() {
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let bare = plain(&f);
    // one pixel of the coder is one of the picture
    let block = 8.0 / K;
    let dct = |v: &[f64; 64]| -> [f64; 64] {
        std::array::from_fn(|i| {
            let (u, w) = (i % 8, i / 8);
            let k = |n: usize| if n == 0 { (1.0f64 / 8.0).sqrt() } else { 0.5 };
            let mut s = 0.0;
            for y in 0..8 {
                for x in 0..8 {
                    s += v[y * 8 + x] * ((x as f64 + 0.5) * u as f64 * PI / 8.0).cos() * ((y as f64 + 0.5) * w as f64 * PI / 8.0).cos()
                }
            }
            s * k(u) * k(w)
        })
    };
    let mut last = 0.0;
    for quality in [5.0, 20.0, 50.0, 80.0] {
        let p = run(&f, "jpeg_damage", json!({"quality": quality, "block": block, "chroma": false}));
        let q = quality / 100.0;
        let scale = if q < 0.5 { 0.5 / q } else { 2.0 - 2.0 * q } / 255.0;
        let (mut off, mut n) = (0.0f64, 0);
        for by in (2..40).step_by(5) {
            for bx in (2..75).step_by(7) {
                for c in 0..2 {
                    let v: [f64; 64] = std::array::from_fn(|i| {
                        let x = p.at(bx * 8 + i % 8, by * 8 + i / 8);
                        let y = luma709(x);
                        if c == 0 { y } else { (x[2] as f64 - y) / 1.8556 }
                    });
                    // (a colour below 0 is cut off there: such a block is not a whole one)
                    if (0..64).any(|i| p.at(bx * 8 + i % 8, by * 8 + i / 8)[..3].iter().any(|x| *x < 1e-4)) {
                        continue;
                    }
                    for (i, x) in dct(&v).iter().enumerate() {
                        let s = (i % 8 + i / 8) as f64;
                        let step = if c == 0 { 10.0 + 4.0 * s + 0.6 * s * s } else { 14.0 + 9.0 * s } * scale;
                        off = off.max(((x / step) - (x / step).round()).abs() * step);
                        n += 1
                    }
                }
            }
        }
        assert!(n > 5000 && off < 8e-3, "quality {quality}: {off:.4} off a whole step ({n})");
        let db = psnr(&p, &bare);
        assert!(db > last + 1.0, "quality {quality}: {db:.1} dB");
        last = db
    }
    // colour by itself is coarser than brightness
    let colour = |v: bool| psnr(&run(&f, "jpeg_damage", json!({"quality": 50, "block": block, "chroma": v})), &bare);
    assert!(colour(true) < colour(false) - 0.3, "{} {}", colour(true), colour(false));
}
/// What tape does: noise of so much, colours that run over, lines that move, bands that travel, lines of the tube; each by its setting, the same frame
/// the same again, another seed another.
#[test]
fn tape_does_what_its_settings_say() {
    let off = json!({"noise": 0, "tracking": 0, "bleed": 0, "softness": 0, "lines": 0, "jitter": 0});
    let with = |k: &str, v: f64| {
        let mut x = off.clone();
        x[k] = json!(v);
        x
    };
    let flat = paint(|_, _| grey(0.5));
    let bare = plain(&flat);
    let dev = |p: &Pic| (p.px.iter().map(|c| (c[1] as f64 - 0.5).powi(2)).sum::<f64>() / p.px.len() as f64).sqrt();
    let (a, b) = (dev(&run(&flat, "vhs", with("noise", 30.0))), dev(&run(&flat, "vhs", with("noise", 60.0))));
    assert!(a > 0.01 && (b / a - 2.0).abs() < 0.05, "noise in proportion: {a} {b}");
    assert!((run(&flat, "vhs", with("noise", 60.0)).mean()[1] - 0.5).abs() < 4e-3);
    assert!(max_diff(&run(&flat, "vhs", with("bleed", 100.0)), &bare) < 2e-3, "grey does not bleed");
    // the tube's lines: 240 pairs, so much darker
    let m = run(&flat, "vhs", with("lines", 60.0)).mean()[1];
    assert!((m - 0.5 * (1.0 - 0.5 * 0.6 * 0.55)).abs() < 6e-3, "{m}");
    // a red bar on grey of the same brightness: brightness stays sharp, colour runs over to the right
    let y = 0.4f32;
    let red = [0.9f32, (y - 0.2126 * 0.9 - 0.0722 * 0.2) / 0.7152, 0.2];
    let bar = paint(move |x, _| if (280.0..360.0).contains(&x) { [red[0], red[1], red[2], 1.0] } else { grey(y) });
    let p = run(&bar, "vhs", with("bleed", 100.0));
    let row: Vec<(f64, f64)> = (200..460).map(|x| (luma709(p.at(x, 180)), (p.at(x, 180)[0] - p.at(x, 180)[2]) as f64)).collect();
    assert!(row.iter().all(|v| (v.0 - y as f64).abs() < 8e-3), "brightness is not touched");
    let (left, right) = (row[280 - 200 - 4].1, row[360 - 200 + 4].1);
    assert!(right > 0.25 && right > 3.0 * left.max(0.02), "colour is late: {left:.3} {right:.3}");
    // lines move: an upright edge is ragged, by as much as it says, and a band of the track travels
    let edge = paint(|x, _| if x < 320.0 { grey(0.1) } else { grey(0.9) });
    let at = |p: &Pic, y: usize| (200..440).map(|x| p.at(x, y)[1] as f64).sum::<f64>();
    let rough = |v: Value, t: f64| {
        let p = run_at(&edge, (W, H), &[("vhs", v)], t);
        let e: Vec<f64> = (0..H as usize).map(|y| at(&p, y)).collect();
        let m = e.iter().sum::<f64>() / e.len() as f64;
        (e.iter().map(|x| (x - m).powi(2)).sum::<f64>() / e.len() as f64).sqrt()
    };
    let (j1, j2) = (rough(with("jitter", 40.0), 0.0), rough(with("jitter", 80.0), 0.0));
    assert!(j1 > 0.1 && (j2 / j1 - 2.0).abs() < 0.4, "{j1} {j2}");
    let worst = |t: f64| {
        let p = run_at(&edge, (W, H), &[("vhs", with("tracking", 100.0))], t);
        (0..(H as f64 * 0.95) as usize).max_by(|a, b| (at(&p, *a) - 240.0 * 0.5).abs().total_cmp(&(at(&p, *b) - 240.0 * 0.5).abs())).unwrap()
    };
    let places: Vec<usize> = (0..6).map(|i| worst(i as f64 * 1.7)).collect();
    assert!(places.iter().collect::<std::collections::HashSet<_>>().len() >= 4, "the band travels: {places:?}");
    let v = json!({"noise": 50, "tracking": 60, "bleed": 50, "softness": 50, "lines": 40, "jitter": 50, "seed": 3});
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let shot = |v: &Value, t: f64| run_at(&f, (W, H), &[("vhs", v.clone())], t);
    assert!(shot(&v, 1.0).px == shot(&v, 1.0).px && shot(&v, 1.0).px != shot(&v, 1.0 + 1.0 / 24.0).px);
    let mut w = v.clone();
    w["seed"] = json!(4);
    assert!(shot(&v, 1.0).px != shot(&w, 1.0).px);
    // old film: dirt, scratches, flicker and weave each by themselves, seeded
    let off = json!({"dust": 0, "scratches": 0, "flicker": 0, "jitter": 0, "burns": 0, "sepia": 0, "grain": 0, "vignette": 0});
    let film = |k: &str, seed: f64, t: f64| {
        let mut x = off.clone();
        x[k] = json!(100);
        x["seed"] = json!(seed);
        run_at(&f, (W, H), &[("old_film", x)], t)
    };
    let plain_ = plain(&f);
    for k in ["dust", "scratches", "flicker", "jitter"] {
        let many: Vec<Pic> = (0..8).map(|i| film(k, 1.0, 1.0 + i as f64 / 6.0)).collect();
        assert!(many.iter().filter(|p| max_diff(p, &plain_) > 0.02).count() >= 6, "{k} is seen");
        assert!(many.windows(2).filter(|p| p[0].px != p[1].px).count() >= 5, "{k} changes");
        assert!(film(k, 1.0, 1.0).px == film(k, 1.0, 1.0).px && (0..4).any(|i| film(k, 1.0, 1.0 + i as f64 / 6.0).px != film(k, 2.0, 1.0 + i as f64 / 6.0).px), "{k} is of its seed");
    }
}

// ------------------------------------------------------------------ fx-glitch
/// Over a thousand frames accidents happen as often as they are said to, and change as often as they are said to; the same seed is the same film.
#[test]
fn glitches_keep_their_rate_and_probability() {
    let (w, h) = (64u32, 36u32);
    let f = scene_frame(Scene::Portrait, w as usize, h as usize);
    let film = |v: Value| -> Vec<Pic> { (0..1000).map(|i| run_at(&f, (w, h), &[("glitch", v.clone())], i as f64 / 24.0)).collect() };
    let bare = run_at(&f, (w, h), &[], 0.0);
    for (chance, speed) in [(100.0f64, 8.0f64), (30.0, 24.0), (60.0, 6.0)] {
        let v = json!({"amount": 80, "chance": chance, "speed": speed, "seed": 7});
        let p = film(v.clone());
        let hit = p.iter().filter(|x| max_diff(x, &bare) > 1e-3).count() as f64 / 1000.0;
        // three standard deviations of so many independent moments
        let moments = 1000.0 / 24.0 * speed;
        let c = chance / 100.0;
        let tol = 3.0 * (c * (1.0 - c) / moments).sqrt() + 0.005;
        assert!((hit - c).abs() <= tol, "probability {chance} %: {:.1} % of the frames (± {:.1})", hit * 100.0, tol * 100.0);
        // a frame changes only where a moment ends: never more often than the rate, and that often when every moment has an accident
        let changes = p.windows(2).filter(|x| x[0].px != x[1].px).count() as f64;
        let most = moments.min(999.0);
        assert!(changes <= most + 1.0, "{speed} Hz: {changes} changes, {most} at most");
        if chance == 100.0 {
            assert!(changes >= most * 0.97 - 1.0, "{speed} Hz: {changes} of {most}")
        }
        assert!(film(v)[500..520].iter().zip(&p[500..520]).all(|(a, b)| a.px == b.px));
    }
    // data mosh: blocks are dragged on within a run of twelve moments, further and further, and a whole picture comes back
    let (w, h) = (320u32, 180u32);
    let f = scene_frame(Scene::Portrait, w as usize, h as usize);
    let bare = run_at(&f, (w, h), &[], 0.0);
    let v = json!({"amount": 0, "mosh": 100, "speed": 24, "seed": 2});
    let d: Vec<f64> = (0..48).map(|i| mse(&run_at(&f, (w, h), &[("glitch", v.clone())], i as f64 / 24.0), &bare)).collect();
    for run in d.chunks(12) {
        assert!(run[0] == 0.0 && run[11] > run[3] && run[3] > 0.0, "{run:?}");
    }
    let p = run_at(&f, (w, h), &[("glitch", v.clone())], 11.0 / 24.0);
    // it is the picture that is moved: no colour comes that was not there
    let lum = |p: &Pic| p.px.iter().map(|c| c[1]).fold((1.0f32, 0.0f32), |a, v| (a.0.min(v), a.1.max(v)));
    let ((a0, a1), (b0, b1)) = (lum(&bare), lum(&p));
    assert!(b0 >= a0 - 1e-3 && b1 <= a1 + 1e-3);
}

// ------------------------------------------------------------------ fx-chromatic-ab
/// A lens that shows red and blue larger or smaller is taken back: what is left is below a fifth of a pixel, and a clean chart stays what it is. Purple and
/// green rims of bright edges lose their colour, patches of these colours keep it.
#[test]
fn colour_fringes_are_taken_back() {
    let (w, h) = (1280u32, 720u32);
    let half = (w as f64).hypot(h as f64) * 0.5;
    let k = h as f64 / 1080.0;
    let dots: Vec<[f64; 2]> = (0..6).flat_map(|j| (0..10).map(move |i| [70.0 + 126.0 * i as f64, 60.0 + 120.0 * j as f64])).collect();
    // red and blue are so many px@1080 too large at the corner
    let made = |red: f64, blue: f64| {
        let dots = dots.clone();
        frame_rgba(&Pic::from_fn(w as usize, h as usize, move |_, _, i, j| {
            let (x, y) = (i as f64 + 0.5 - 640.0, j as f64 + 0.5 - 360.0);
            let of = |px: f64| {
                let s = 1.0 + px * k / half;
                let (x, y) = (x / s + 640.0, y / s + 360.0);
                dots.iter().map(|d| (1.0 - ((x - d[0]).hypot(y - d[1]) / 8.0).powi(2)).max(0.0)).fold(0.0, f64::max)
            };
            [(0.1 + 0.8 * of(red)) as f32, (0.1 + 0.8 * of(0.0)) as f32, (0.1 + 0.8 * of(blue)) as f32, 1.0]
        }))
    };
    let middle = |p: &Pic, d: &[f64; 2], c: usize| {
        let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
        for j in (d[1] as usize).saturating_sub(16)..(d[1] as usize + 16).min(h as usize) {
            for i in (d[0] as usize).saturating_sub(16)..(d[0] as usize + 16).min(w as usize) {
                let v = (p.at(i, j)[c] as f64 - 0.1).max(0.0);
                (x, y, n) = (x + v * (i as f64 + 0.5), y + v * (j as f64 + 0.5), n + v)
            }
        }
        [x / n, y / n]
    };
    let apart = |p: &Pic| {
        dots.iter()
            .map(|d| {
                let g = middle(p, d, 1);
                [0, 2].map(|c| (middle(p, d, c)[0] - g[0]).hypot(middle(p, d, c)[1] - g[1])).into_iter().fold(0.0, f64::max)
            })
            .fold(0.0, f64::max)
    };
    for (red, blue) in [(6.0, -5.0), (-3.0, 4.0)] {
        let f = made(red, blue);
        let before = apart(&run_at(&f, (w, h), &[], 0.0));
        let after = apart(&run_at(&f, (w, h), &[("chromatic_correction", json!({"red": red, "blue": blue}))], 0.0));
        println!("{red} {blue}: {before:.2} px apart, {after:.3} left");
        assert!(before > 1.8 && after < 0.2, "{before:.2} -> {after:.3}");
        // the other effect adds what this one takes: red outward is blue inward
    }
    let f = made(0.0, 0.0);
    assert!(run_at(&f, (w, h), &[("chromatic_correction", json!({}))], 0.0).px == run_at(&f, (w, h), &[], 0.0).px);
    // a bright edge with a purple rim of 2 px and a green one, beside a purple and a green patch
    let f = paint(|x, y| {
        if (40.0..140.0).contains(&y) {
            return if x < 200.0 { [0.5, 0.15, 0.6, 1.0] } else if x < 400.0 { [0.2, 0.6, 0.15, 1.0] } else { grey(0.3) };
        }
        let rim = if x < 320.0 { [0.62, 0.25, 0.75, 1.0] } else { [0.25, 0.62, 0.28, 1.0] };
        if (200.0..440.0).contains(&x) {
            grey(0.95)
        } else if (197.0..200.0).contains(&x) || (440.0..443.0).contains(&x) {
            rim
        } else {
            grey(0.1)
        }
    });
    let spread = |c: V4| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
    let (a, p) = (plain(&f), run(&f, "chromatic_correction", json!({"purple": 100, "green": 100})));
    for x in [198usize, 441] {
        assert!(spread(p.at(x, 250)) < 0.3 * spread(a.at(x, 250)), "rim at {x}: {:?} of {:?}", p.at(x, 250), a.at(x, 250));
    }
    for (x, y) in [(100, 90), (300, 90), (320, 250), (60, 250)] {
        assert!((0..3).all(|c| (p.at(x, y)[c] - a.at(x, y)[c]).abs() < 4e-3), "{x},{y}: {:?} {:?}", p.at(x, y), a.at(x, y));
    }
    // each by itself
    let only = run(&f, "chromatic_correction", json!({"purple": 100}));
    assert!(spread(only.at(441, 250)) > 0.9 * spread(a.at(441, 250)) && spread(only.at(198, 250)) < 0.3 * spread(a.at(198, 250)));
}

/// Only fringes lose their colour: a red beam before a blue sky stays red and as bright as it was, its purple rim keeps its light, and nothing is changed further from
/// an edge than a fringe is wide.
#[test]
fn defringing_leaves_a_red_beam() {
    let sky = [0.62, 0.72, 0.85, 1.0];
    let f = paint(move |x, _| match x {
        x if (300.0..312.0).contains(&x) => [0.55, 0.12, 0.10, 1.0],
        x if (312.0..314.0).contains(&x) => [0.60, 0.42, 0.78, 1.0],
        _ => sky,
    });
    let (a, p) = (plain(&f), run(&f, "chromatic_correction", json!({"method": "precise", "purple": 100, "green": 100})));
    let luma = |c: V4| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let apart = |x: usize| (0..3).map(|c| (p.at(x, 100)[c] - a.at(x, 100)[c]).abs()).fold(0f32, f32::max);
    for x in [302usize, 306, 310] {
        assert!(apart(x) < 0.02, "the beam at {x}: {:?} of {:?}", p.at(x, 100), a.at(x, 100));
    }
    for x in (200..292).chain(322..420) {
        assert!(apart(x) < 4e-3, "the sky at {x}: {:?} of {:?}", p.at(x, 100), a.at(x, 100));
    }
    let (was, now) = (a.at(313, 100), p.at(313, 100));
    let purple = |c: V4| c[2].min(c[0] + 0.2) - c[1];
    assert!(purple(now) < 0.6 * purple(was) && (luma(now) - luma(was)).abs() < 0.05, "the rim: {now:?} of {was:?}");
}
/// Violet has little light: without its colour it would be a black line. The rim of a wall before the sky becomes as the wall is, a thin line of it no darker than it was.
#[test]
fn defringing_draws_no_black_lines() {
    let (sky, wall) = ([0.80, 0.88, 0.95, 1.0], [0.42, 0.17, 0.14, 1.0]);
    let f = paint(move |x, _| match x {
        x if x < 300.0 => wall,
        x if x < 302.0 => [0.25, 0.02, 0.48, 1.0],
        x if (400.0..402.0).contains(&x) => [0.36, 0.08, 0.36, 1.0],
        _ => sky,
    });
    let (a, p) = (plain(&f), run(&f, "chromatic_correction", json!({"method": "precise", "purple": 100, "green": 100})));
    let luma = |c: V4| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    for x in [300usize, 301, 400, 401] {
        let (was, now) = (a.at(x, 100), p.at(x, 100));
        let apart = |c: V4| c[2] - c[1];
        println!("{x}: {was:?} {now:?}");
        assert!(luma(now) > if x < 400 { luma(wall) - 0.03 } else { luma(was) + 0.03 }, "{x} is a dark line: {now:?} of {was:?}");
        assert!(apart(now) < 0.6 * apart(was), "{x} is still violet: {now:?} of {was:?}")
    }
}

// ------------------------------------------------------------------ fx-deband
/// Steps of a gradient lose at least 60 % of what makes them visible, edges at most 2 % of their detail, and the grain that is added is what it says.
#[test]
fn bands_go_and_edges_stay() {
    for levels in [32.0, 48.0, 64.0] {
        let f = paint(move |x, y| {
            let v = 0.25 + 0.4 * x / W as f64 + 0.1 * y / H as f64;
            let q = ((v * levels).round() / levels) as f32;
            [q, q * 0.9, q * 0.8, 1.0]
        });
        let (a, p) = (plain(&f), run(&f, "deband", json!({"strength": 100, "radius": 60, "grain": 0})));
        // how much the picture jumps against its own slope over ten pixels
        let jump = |p: &Pic| {
            let mut s = 0.0;
            for y in (20..340).step_by(10) {
                for x in 30..610 {
                    let d = (p.at(x + 1, y)[1] - p.at(x, y)[1]) as f64 - (p.at(x + 11, y)[1] - p.at(x - 10, y)[1]) as f64 / 21.0;
                    s += d * d
                }
            }
            s.sqrt()
        };
        let less = 1.0 - jump(&p) / jump(&a);
        println!("{levels} levels: steps {:.0} % less", less * 100.0);
        assert!(less > 0.6, "{levels}: {less:.2}");
    }
    // edges and detail: a pattern of lines of every width keeps its contrast
    let f = paint(|x, _| {
        let turn = 3.0 + 12.0 * x / W as f64;
        grey((0.5 + 0.25 * (TAU * x / turn).sin().signum()) as f32)
    });
    let (a, p) = (plain(&f), run(&f, "deband", json!({"strength": 100, "radius": 48, "grain": 0})));
    let detail = |p: &Pic| (1..W as usize - 1).map(|x| (p.at(x + 1, 180)[1] - p.at(x - 1, 180)[1]).abs() as f64).sum::<f64>();
    assert!((detail(&p) / detail(&a) - 1.0).abs() < 0.02, "detail {:.3}", detail(&p) / detail(&a));
    let edge = paint(|x, _| if x < 320.0 { grey(0.3) } else { grey(0.6) });
    let p = run(&edge, "deband", json!({"strength": 100, "radius": 48, "grain": 0}));
    let a = plain(&edge);
    let slope = |p: &Pic| (315..325).map(|x| (p.at(x + 1, 90)[1] - p.at(x, 90)[1]).abs() as f64).fold(0.0, f64::max);
    assert!(slope(&p) > 0.98 * slope(&a), "{} of {}", slope(&p), slope(&a));
    let flat = paint(|_, _| grey(0.5));
    let dev = |g: f64| {
        let p = run(&flat, "deband", json!({"strength": 50, "grain": g}));
        (p.px.iter().map(|c| (c[1] as f64 - 0.5).powi(2)).sum::<f64>() / p.px.len() as f64).sqrt()
    };
    assert!(dev(0.0) < 3e-4 && (dev(100.0) / dev(50.0) - 2.0).abs() < 0.05 && dev(100.0) < 5e-3, "{} {} {}", dev(0.0), dev(50.0), dev(100.0));
}

// ------------------------------------------------------------------ fx-deflicker
/// Injected pulsing of brightness, whole or in parts of the picture, and of colour, loses nine tenths; locked to a frame, all frames are as that one.
#[test]
fn flicker_loses_nine_tenths() {
    let (w, h) = (320u32, 180u32);
    let clean = scene(Scene::Vista, w as usize, h as usize);
    // gain of a frame at a place, per channel
    type G = fn(i64, f32) -> [f32; 3];
    let whole: G = |i, _| [1.0 + 0.14 * (TAU as f32 * i as f32 / 5.0).sin(); 3];
    let parts: G = |i, y| [1.0 + 0.12 * (TAU as f32 * (i as f32 / 5.0 + y * 0.5)).sin(); 3];
    let colour: G = |i, _| {
        let s = 0.12 * (TAU as f32 * i as f32 / 4.0).sin();
        [1.0 + s, 1.0, 1.0 - s]
    };
    let jumps: G = |i, _| [1.0 + 0.15 * [0.9f32, -0.7, 0.3, -1.0, 0.6, -0.2, 0.1, 0.8, -0.5, -0.9, 0.4][i.rem_euclid(11) as usize]; 3];
    let film = |g: G, v: Value| -> Vec<Pic> {
        let mut s = Setup::new(w, h);
        s.clip.fx = vec![effect("flicker_removal", v)];
        let (p, q) = s.build();
        let frames: Vec<FrameRef> = (0..60)
            .map(|i| {
                frame_rgba(&Pic::from_fn(w as usize, h as usize, |_, y, x, j| {
                    let c = clean.at(x as usize, j as usize);
                    let k = g(i, y);
                    std::array::from_fn(|n| if n == 3 { 1.0 } else { code(lin(c[n]) * k[n] as f64) as f32 })
                }))
            })
            .collect();
        let rate = q.rate;
        (20..40)
            .map(|i| {
                let fr = frames.clone();
                render_at(&p, &q, rate.from_frame(i), &opts(w, h), &move |n: &Need| Some(fr[(rate.to_frame_round(n.about()).max(0) as usize).min(59)].clone()))
            })
            .collect()
    };
    // how much the channels of parts of the picture pulse
    let pulse = |v: &[Pic]| {
        let mut worst = 0.0f64;
        for part in 0..4 {
            for c in 0..3 {
                let l: Vec<f64> = v
                    .iter()
                    .map(|p| {
                        let (y0, n) = (part * h as usize / 4, h as usize / 4);
                        p.px[y0 * w as usize..(y0 + n) * w as usize].iter().map(|x| lin(x[c])).sum::<f64>().ln()
                    })
                    .collect();
                let m = l.iter().sum::<f64>() / l.len() as f64;
                worst = worst.max((l.iter().map(|x| (x - m).powi(2)).sum::<f64>() / l.len() as f64).sqrt())
            }
        }
        worst
    };
    for (name, g, v) in [
        ("whole", whole, json!({"mode": "time_lapse", "frames": 8})),
        ("parts", parts, json!({"mode": "auto", "frames": 8})),
        ("colour", colour, json!({"mode": "auto", "frames": 8, "color": true})),
        ("jumps, locked", jumps, json!({"mode": "time_lapse", "lock": true, "reference": 22.0 / 24.0})),
        ("colour, locked", colour, json!({"lock": true, "color": true, "reference": 1.0})),
    ] {
        let before = pulse(&film(g, json!({"strength": 0})));
        let out = film(g, v.clone());
        let after = pulse(&out);
        println!("{name}: {before:.4} -> {after:.4} ({:.0} % less)", (1.0 - after / before) * 100.0);
        assert!(before > 0.05 && after < 0.1 * before, "{name}: {before:.4} -> {after:.4}");
        if name == "jumps, locked" {
            // as the reference is, not as their mean
            let k = jumps(22, 0.0)[0] as f64;
            let want = clean.px.iter().map(|c| lin(c[1]) * k).sum::<f64>();
            let got = out[5].px.iter().map(|c| lin(c[1])).sum::<f64>();
            assert!((got / want - 1.0).abs() < 0.02, "{}", got / want);
        }
    }
    // without `color` a pulsing of colour is left alone in its hue
    let half = pulse(&film(colour, json!({"mode": "auto", "frames": 8})));
    assert!(half > 0.04, "{half}");
}

// ------------------------------------------------------------------ fx-beauty
/// Skin loses its fine contrast, edges keep theirs: at least 90 % of the detail of an edge between skin and what is not skin, and within skin. Texture comes
/// back by its setting, spots go, what is not skin is not touched.
#[test]
fn skin_is_smoothed_and_edges_stay() {
    // skin with pores, beside a dark edge of hair; grey with the same texture on the right
    let skin = [0.78f32, 0.60, 0.50];
    let f = paint(|x, y| {
        let n = 0.03 * (vnoise(x as f32 / 2.3, y as f32 / 2.3, 5) - 0.5) + 0.02 * (vnoise(x as f32 / 5.0, y as f32 / 5.0, 9) - 0.5);
        if x < 120.0 {
            return [0.12, 0.10, 0.09, 1.0];
        }
        if x < 400.0 { [skin[0] + n, skin[1] + n, skin[2] + n, 1.0] } else { grey(0.6 + n) }
    });
    let a = plain(&f);
    let rough = |p: &Pic, x0: usize, x1: usize| {
        let mut s = 0.0;
        for y in 60..300 {
            for x in x0..x1 {
                let m = (0..5).flat_map(|j| (0..5).map(move |i| (i, j))).map(|(i, j)| p.at(x + i - 2, y + j - 2)[1] as f64).sum::<f64>() / 25.0;
                s += (p.at(x, y)[1] as f64 - m).powi(2)
            }
        }
        s
    };
    let of = |v: Value| run(&f, "beauty", v);
    let full = of(json!({"amount": 100, "detail": 0, "brighten": 0, "radius": 18}));
    let kept = rough(&full, 180, 360) / rough(&a, 180, 360);
    assert!(kept < 0.25, "{kept:.2} of the skin's texture is left");
    let grain = of(json!({"amount": 100, "detail": 80, "brighten": 0, "radius": 18}));
    assert!(rough(&grain, 180, 360) > 2.0 * rough(&full, 180, 360), "texture comes back");
    assert!((rough(&of(json!({"amount": 50, "detail": 0, "brighten": 0, "radius": 18})), 180, 360) / rough(&a, 180, 360)) > kept + 0.1, "it is gradual");
    // the edge to the hair: its steepness (at all frequencies: the response of a line)
    let edge = |p: &Pic| {
        (80..280)
            .map(|y| (110..130).map(|x| (p.at(x + 1, y)[1] - p.at(x, y)[1]) as f64).fold(0.0, f64::max))
            .sum::<f64>()
            / 200.0
    };
    assert!(edge(&full) > 0.9 * edge(&a), "the edge keeps {:.3}", edge(&full) / edge(&a));
    // not skin
    for y in (40..320).step_by(9) {
        for x in (430..630).step_by(7) {
            assert!((full.at(x, y)[1] - a.at(x, y)[1]).abs() < 4e-3, "{x},{y} is no skin");
        }
    }
    // a spot of 5 px, a little darker and redder than the skin, and an eyebrow that is much darker
    let f = paint(|x, y| {
        let n = 0.02 * (vnoise(x as f32 / 2.3, y as f32 / 2.3, 5) - 0.5);
        if (x - 320.0).hypot(y - 180.0) < 2.5 { [0.74 + n, 0.50 + n, 0.43 + n, 1.0] } else if (y - 100.0).abs() < 4.0 && (x - 320.0).abs() < 40.0 { [0.2, 0.15, 0.12, 1.0] } else { [skin[0] + n, skin[1] + n, skin[2] + n, 1.0] }
    });
    let (a, p) = (plain(&f), run(&f, "beauty", json!({"amount": 0, "brighten": 0, "blemishes": 100, "radius": 30})));
    let around = |p: &Pic| p.crop(290, 160, 20, 40).mean();
    let spot = |p: &Pic| (around(p)[1] - p.crop(319, 179, 2, 2).mean()[1]) as f64;
    assert!(spot(&a) > 0.06 && spot(&p) < 0.45 * spot(&a), "a spot: {:.3} -> {:.3}", spot(&a), spot(&p));
    assert!((p.at(320, 100)[1] - a.at(320, 100)[1]).abs() < 0.02, "a brow stays");
    assert!(rough(&p, 200, 280) > 0.8 * rough(&a, 200, 280), "texture stays without smoothing");
}

// ------------------------------------------------------------------ fx-camera-shake
/// The movement that is seen, measured on a dot: no faster than it says, as large as it says, in both directions by themselves; roughness adds what is faster;
/// turning and zooming by themselves, and the edges as they are asked for.
#[test]
fn shake_has_the_spectrum_of_its_settings() {
    let (w, h) = (320u32, 180u32);
    let dots = [[160.0, 90.0], [250.0, 90.0], [70.0, 90.0]];
    let f = frame_rgba(&Pic::from_fn(w as usize, h as usize, |_, _, i, j| {
        let v = dots.iter().map(|d| (1.0 - ((i as f64 + 0.5 - d[0]).hypot(j as f64 + 0.5 - d[1]) / 5.0).powi(2)).max(0.0)).fold(0.0, f64::max);
        grey(v as f32)
    }));
    // places of the three dots
    let n = 480;
    let film = |v: Value| -> Vec<[[f64; 2]; 3]> {
        (0..n)
            .map(|i| {
                let p = run_at(&f, (w, h), &[("camera_shake", v.clone())], i as f64 / 24.0);
                let mut s = [[0.0f64; 3]; 3];
                for y in 0..h as usize {
                    for x in 0..w as usize {
                        let v = p.at(x, y)[1].max(0.0) as f64;
                        if v > 0.02 {
                            let d = if x < 115 { 2 } else if x < 205 { 0 } else { 1 };
                            s[d][0] += v * (x as f64 + 0.5);
                            s[d][1] += v * (y as f64 + 0.5);
                            s[d][2] += v
                        }
                    }
                }
                s.map(|s| [s[0] / s[2], s[1] / s[2]])
            })
            .collect()
    };
    // share of the power above a frequency, and the standard deviation
    let power = |x: &[f64], above: f64| {
        let m = x.iter().sum::<f64>() / n as f64;
        let (mut hi, mut all) = (0.0, 0.0);
        for k in 1..n / 2 {
            let (mut a, mut b) = (0.0, 0.0);
            for (i, v) in x.iter().enumerate() {
                // a window, so that the ends do not look like high frequencies
                let win = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
                let (s, c) = (TAU * k as f64 * i as f64 / n as f64).sin_cos();
                (a, b) = (a + (v - m) * win * s, b + (v - m) * win * c)
            }
            let p = a * a + b * b;
            all += p;
            if k as f64 * 24.0 / n as f64 > above {
                hi += p
            }
        }
        (hi / all, (x.iter().map(|v| (v - m).powi(2)).sum::<f64>() / n as f64).sqrt())
    };
    let k = h as f64 / 1080.0;
    let still = json!({"amount": 60, "rotation": 0, "zoom": 0, "frequency": 2, "roughness": 0, "seed": 5});
    let with = |a: Value| {
        let mut v = still.clone();
        a.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        v
    };
    let x_of = |v: &[[[f64; 2]; 3]]| v.iter().map(|d| d[0][0]).collect::<Vec<_>>();
    let y_of = |v: &[[[f64; 2]; 3]]| v.iter().map(|d| d[0][1]).collect::<Vec<_>>();
    let slow = film(still.clone());
    let ((fast, sx), (_, sy)) = (power(&x_of(&slow), 2.6), power(&y_of(&slow), 2.6));
    assert!(fast < 0.03, "{fast:.3} of the power is faster than 2 Hz (and what lies between random values)");
    // random values between -1 and 1, smoothly joined: about half of the amplitude
    assert!((0.35..0.65).contains(&(sx / (60.0 * k))) && (0.35..0.65).contains(&(sy / (60.0 * k))), "{} {}", sx / (60.0 * k), sy / (60.0 * k));
    assert!(x_of(&slow).iter().all(|x| (x - 160.0).abs() < 1.25 * 60.0 * k), "never much further than the amplitude");
    // both directions by themselves
    let corr = x_of(&slow).iter().zip(&y_of(&slow)).map(|(x, y)| (x - 160.0) * (y - 90.0)).sum::<f64>() / n as f64 / (sx * sy);
    assert!(corr.abs() < 0.3, "{corr}");
    let twice = film(with(json!({"amount": 120})));
    assert!((power(&x_of(&twice), 2.6).1 / sx - 2.0).abs() < 0.04);
    // twice the frequency is the same movement in half of the time: every line of its spectrum lies twice as high
    let quick = film(with(json!({"frequency": 4})));
    for i in 0..n / 2 {
        let (a, b) = (slow[2 * i][0], quick[i][0]);
        assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 0.15, "frame {i}: {a:?} {b:?}");
    }
    // roughness adds octaves
    let rough = film(with(json!({"roughness": 100})));
    assert!(power(&x_of(&rough), 2.6).0 > 5.0 * fast.max(0.01), "{}", power(&x_of(&rough), 2.6).0);
    // turning: the outer dots go up and down against each other, the middle one stays
    let turn = film(with(json!({"amount": 0, "rotation": 6})));
    let angle: Vec<f64> = turn.iter().map(|d| ((d[1][1] - d[2][1]) / (d[1][0] - d[2][0])).atan().to_degrees()).collect();
    let s = power(&angle, 2.6).1;
    assert!((0.35..0.65).contains(&(s / 6.0)) && turn.iter().all(|d| (d[0][0] - 160.0).hypot(d[0][1] - 90.0) < 0.2), "{s}");
    let zoom = film(with(json!({"amount": 0, "zoom": 10})));
    let size: Vec<f64> = zoom.iter().map(|d| (d[1][0] - d[2][0]) / 180.0 - 1.0).collect();
    let s = power(&size, 2.6).1;
    assert!((0.03..0.07).contains(&s) && zoom.iter().all(|d| (d[0][0] - 160.0).abs() < 0.2), "{s}");
    // every part is as large as its setting says: over several seeds the movement along x and y, the turn and the zoom are the same share of theirs
    let mut sums = [0.0f64; 4];
    for seed in [11, 12, 13, 14] {
        let way = film(with(json!({"seed": seed})));
        let turn = film(with(json!({"amount": 0, "rotation": 6, "seed": seed})));
        let zoom = film(with(json!({"amount": 0, "zoom": 10, "seed": seed})));
        let angle: Vec<f64> = turn.iter().map(|d| ((d[1][1] - d[2][1]) / (d[1][0] - d[2][0])).atan().to_degrees()).collect();
        let size: Vec<f64> = zoom.iter().map(|d| (d[1][0] - d[2][0]) / 180.0 - 1.0).collect();
        for (k, (v, all)) in [(x_of(&way), 60.0 * k), (y_of(&way), 60.0 * k), (angle, 6.0), (size, 0.1)].into_iter().enumerate() {
            sums[k] += (power(&v, 2.6).1 / all).powi(2) / 4.0
        }
    }
    let share = sums.map(f64::sqrt);
    let mean = share.iter().sum::<f64>() / 4.0;
    println!("shares of the settings: {share:?}");
    assert!((0.4..0.6).contains(&mean) && share.iter().all(|s| (s / mean - 1.0).abs() < 0.15), "shares of the settings: {share:?}");
    // the same seed the same film, another one another
    assert!(film(still.clone())[40..60] == slow[40..60] && film(with(json!({"seed": 6})))[40] != slow[40]);
    // edges: transparent, or the picture goes on
    let full = scene_frame(Scene::Portrait, w as usize, h as usize);
    let shot = |e: &str| run_at(&full, (w, h), &[("camera_shake", json!({"amount": 400, "edge": e, "seed": 5}))], 0.5);
    assert!(shot("transparent").px.iter().filter(|c| c[3] < 0.5).count() > 200 && shot("mirror").px.iter().all(|c| c[3] > 0.999) && shot("clamp").px.iter().all(|c| c[3] > 0.999));
}

// ------------------------------------------------------------------ fx-film-look
/// With everything at zero it is the picture; every part of it does its own and nothing else.
#[test]
fn a_film_look_is_its_parts() {
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    let a = plain(&f);
    let zero = json!({"strength": 0, "halation": 0, "grain": 0});
    let of = |k: &str, v: f64, t: f64| {
        let mut x = zero.clone();
        x[k] = json!(v);
        run_at(&f, (W, H), &[("film_look", x)], t)
    };
    assert!(run(&f, "film_look", zero.clone()).px == a.px, "all zero is the picture");
    for k in ["strength", "halation", "grain", "density", "split", "bloom", "flicker", "weave", "vignette"] {
        let p = of(k, 100.0, 1.0);
        assert!(max_diff(&p, &a) > 0.01, "{k} does something: {}", max_diff(&p, &a));
        let moves = (0..6).any(|i| of(k, 100.0, 1.0 + i as f64 / 24.0).px != p.px);
        assert_eq!(moves, matches!(k, "grain" | "flicker" | "weave"), "{k} moves");
    }
    // density: grey stays, colours get denser by 2^-(colour)
    let chart = paint(|x, _| if x < 320.0 { grey((x / 320.0) as f32) } else { [0.8, 0.2, 0.2, 1.0] });
    let b = plain(&chart);
    let mut v = zero.clone();
    v["density"] = json!(60);
    let p = run(&chart, "film_look", v);
    assert!((0..320).all(|x| (p.at(x, 90)[1] - b.at(x, 90)[1]).abs() < 2e-3));
    let k = 1.0 - lin(0.2) / lin(0.8);
    let want = code(lin(0.8) * (-0.6 * k * k).exp2());
    assert!((p.at(500, 90)[0] as f64 - want).abs() < 4e-3, "{} not {want}", p.at(500, 90)[0]);
    // the lamp: flicker is one gain for the whole frame, its mean over time is none
    let flat = paint(|_, _| grey(0.5));
    let gains: Vec<f64> = (0..480)
        .map(|i| {
            let mut x = zero.clone();
            x["flicker"] = json!(100);
            let p = run_at(&flat, (W, H), &[("film_look", x)], i as f64 / 24.0);
            assert!((p.at(5, 5)[1] - p.at(400, 300)[1]).abs() < 1e-3);
            (lin(p.at(9, 9)[1]) / lin(0.5)).log2()
        })
        .collect();
    let m = gains.iter().sum::<f64>() / 480.0;
    // half a stop of 0.7 of a number that is new in every frame and 0.5 of one that stays for six, both even between -0.5 and 0.5
    let (got, want) = ((gains.iter().map(|g| (g - m).powi(2)).sum::<f64>() / 480.0).sqrt(), 0.5 * ((0.7f64.powi(2) + 0.5f64.powi(2)) / 12.0).sqrt());
    println!("flicker: {got:.4} stops, {want:.4} by its numbers");
    assert!((got / want - 1.0).abs() < 0.1, "flicker: {got:.4} stops, {want:.4} by its numbers");
    assert!(m.abs() < 0.06 && gains.iter().any(|g| *g > 0.15) && gains.iter().any(|g| *g < -0.15) && gains.iter().all(|g| g.abs() < 0.4), "{m} {gains:?}");
    let mut x = zero.clone();
    x["vignette"] = json!(100);
    let p = run(&flat, "film_look", x);
    assert!((p.at(320, 180)[1] - 0.5).abs() < 2e-3);
    let want = code(lin(0.5) / (1.0 + 1.2f64).powi(2));
    assert!((p.at(0, 0)[1] as f64 - want).abs() < 0.01, "{} not {want}", p.at(0, 0)[1]);
}
