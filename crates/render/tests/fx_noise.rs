//! Spatial noise reduction takes out the noise there is and leaves the texture: its strength is relative to what it measures.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;

/// A night scene: dark plain areas and stones (texture of standard deviation about 0.008), some of it bright.
fn scene(x: f32, y: f32) -> f32 {
    let base = 0.12 + 0.25 * (x / W as f32);
    let stones = if y > H as f32 * 0.5 { (fbm(x * 0.21, y * 0.21, 4, 11) - 0.5) * 0.045 } else { 0.0 };
    base + stones
}
/// Noise of standard deviation `s`; `smooth`: as cameras deliver it, not white.
fn noise(i: i32, j: i32, seed: u32, s: f32, smooth: bool) -> f32 {
    if !smooth {
        return gauss(i, j, seed) * s;
    }
    let mut v = 0.0;
    for dy in -1..=1 {
        for dx in -1..=1 {
            v += gauss(i + dx, j + dy, seed) * [0.25, 0.5, 0.25][(dx + 1) as usize] * [0.25, 0.5, 0.25][(dy + 1) as usize]
        }
    }
    v * s / 0.375
}
fn picture(s: f32, smooth: bool) -> Pic {
    Pic::from_fn(W, H, |_, _, i, j| {
        let v = scene(i as f32, j as f32);
        [v + noise(i, j, 1, s, smooth), v + noise(i, j, 2, s, smooth), v + noise(i, j, 3, s, smooth), 1.0]
    })
}
fn reduced(f: &FrameRef, v: Value, node: bool) -> Pic {
    let mut s = Setup::new(W as u32, H as u32);
    if node {
        let mut n = Node { id: 5, ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            n.params.set_json(n.schema(), &format!("nr_{k}"), x, None).unwrap()
        }
        s.clip.grade = Some(Arc::new(Grade { output: 5, nodes: vec![n], ..Default::default() }));
    } else {
        let mut v = v;
        v["frames"] = json!(0);
        s.clip.fx = vec![effect("noise_reduction", v)]
    }
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
}
/// Standard deviation of luma minus `of` over rows y0..y1.
fn deviation(p: &Pic, of: impl Fn(usize, usize) -> f32, y0: usize, y1: usize) -> f32 {
    let mut v = vec![];
    for y in y0..y1 {
        for x in 8..W - 8 {
            let c = p.at(x, y);
            v.push((c[0] + c[1] + c[2]) / 3.0 - of(x, y))
        }
    }
    let m = v.iter().sum::<f32>() / v.len() as f32;
    (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
}
/// How much of the stones is left: regression of the picture on the truth, after both lose their slow part.
fn texture(p: &Pic) -> f32 {
    let t = Pic::from_fn(W, H, |_, _, i, j| [scene(i as f32, j as f32); 4]);
    let (lp, lt) = (p.box_down(8).resize(W, H), t.box_down(8).resize(W, H));
    let (mut a, mut b) = (0f64, 0f64);
    for y in H / 2 + 12..H - 12 {
        for x in 12..W - 12 {
            let want = (t.at(x, y)[1] - lt.at(x, y)[1]) as f64;
            a += want * (p.at(x, y)[1] - lp.at(x, y)[1]) as f64;
            b += want * want
        }
    }
    (a / b) as f32
}
#[test]
fn texture_survives_noise_does_not() {
    for (s, smooth, least_gain, least_texture) in
        [(0.0025, false, 4.0, 0.7), (0.0025, true, 1.5, 0.7), (0.008, false, 4.0, 0.2), (0.02, false, 4.0, 0.0)]
    {
        let f = frame(&picture(s, smooth));
        for node in [true, false] {
            let n = reduced(&f, json!({"luma": 60, "chroma": 60}), node);
            let plain = reduced(&f, json!({"luma": 0, "chroma": 0}), node);
            let flat = |p: &Pic| deviation(p, |x, y| scene(x as f32, y as f32), 12, H / 2 - 12);
            let (gain, kept) = (flat(&plain) / flat(&n), texture(&n));
            eprintln!(
                "noise {s} smooth {smooth} node {node}: {:.4} -> {:.4} ({gain:.1} times), texture {kept:.2} (before {:.2})",
                flat(&plain),
                flat(&n),
                texture(&plain)
            );
            assert!(
                gain > least_gain && kept > least_texture,
                "noise {s} smooth {smooth} node {node}: {gain:.2} times less noise, {kept:.2} of the texture"
            );
        }
    }
    // a clean picture stays as it is
    let f = frame(&picture(0.0, false));
    let n = reduced(&f, json!({"luma": 60, "chroma": 60}), true);
    assert!(texture(&n) > 0.75, "{}", texture(&n));
}
/// More strength is less noise; half of the scale takes out most of it.
#[test]
fn strength_is_gradual() {
    let f = frame(&picture(0.006, false));
    let mut last = f32::MAX;
    for l in [0, 20, 40, 60, 80, 100] {
        let n = reduced(&f, json!({"luma": l, "chroma": l}), true);
        let d = deviation(&n, |x, y| scene(x as f32, y as f32), 12, H / 2 - 12);
        eprintln!("strength {l}: {d:.5}");
        assert!(d < last + 5e-5, "strength {l}: {d}, before {last}");
        last = d
    }
    assert!(last < 0.0025, "{last}");
}
/// A temporal effect at the head of the stack sees its neighbours in the same light as the picture, in log footage too.
#[test]
fn temporal_effects_first_in_the_stack() {
    const RATE: FrameRate = FrameRate::new(24, 1);
    let mean_and_noise = |p: &Pic| {
        let v: Vec<f64> = p.crop(16, 16, 96, 64).px.iter().map(|c| c[1] as f64).collect();
        let m = v.iter().sum::<f64>() / v.len() as f64;
        (m, (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt())
    };
    for (src, out, code) in
        [("nlog", "rec709", 0.36f32), ("slog3-sgamut3cine", "rec709", 0.41), ("slog3-sgamut3cine", "pq", 0.41), ("rec709", "rec709", 0.4)]
    {
        let shot = |fx: Vec<Effect>, level: &(dyn Fn(i64) -> f32 + Sync)| {
            let frames: Vec<FrameRef> = (0..9)
                .map(|k| {
                    frame_idx(
                        &Pic::from_fn(128, 96, |_, _, i, j| {
                            let v = level(k) + gauss(i, j, 5 + k as u32) * 0.01;
                            [v, v, v, 1.0]
                        }),
                        k,
                    )
                })
                .collect();
            let mut s = Setup::space(128, 96, src);
            s.p.color.output = out.into();
            s.p.color.peak_nits = if out == "pq" { 1000.0 } else { 100.0 };
            s.clip.fx = fx;
            let (p, q) = s.build();
            let pick = |n: &Need| frames.get(RATE.to_frame(n.about()).clamp(0, 8) as usize).cloned();
            render_at(&p, &q, RATE.from_frame(4), &opts(128, 96), &pick)
        };
        let nr = || effect("noise_reduction", json!({"frames": 3, "t_luma": 100, "t_chroma": 100, "luma": 0, "chroma": 0}));
        let still = |_: i64| code;
        let (m0, n0) = mean_and_noise(&shot(vec![], &still));
        let (m1, n1) = mean_and_noise(&shot(vec![nr()], &still));
        let (m2, n2) = mean_and_noise(&shot(vec![effect("gaussian_blur", json!({"radius": 0})), nr()], &still));
        assert!((m1 - m0).abs() < 2e-3 && n1 < n0 * 0.6, "{src} in {out}: mean {m0} -> {m1}, noise {n0} -> {n1}");
        assert!((m1 - m2).abs() < 1e-3 && (n1 - n2).abs() < n0 * 0.05, "{src} in {out}: first {m1} {n1}, second {m2} {n2}");
        // brightness that jumps
        let jump = |k: i64| code + [0.03, -0.02, 0.01, -0.03, 0.025, -0.01, 0.02, -0.03, 0.0][k as usize];
        let off = |fx: Vec<Effect>| (mean_and_noise(&shot(fx, &jump)).0 - m0).abs();
        let flicker = || effect("flicker_removal", json!({"frames": 4, "strength": 100}));
        let (before, after) = (off(vec![]), off(vec![flicker()]));
        assert!(after < before * 0.35, "{src} in {out}: flicker {before} -> {after}");
        // after an effect that paints on the finished picture the neighbours are finished too
        let (m3, n3) = mean_and_noise(&shot(vec![effect("tint", json!({"amount": 1})), nr()], &still));
        assert!((m3 - m0).abs() < 0.01 && n3 < n0 * 0.7, "{src} in {out}: after tint {m3} {n3}");
    }
}
