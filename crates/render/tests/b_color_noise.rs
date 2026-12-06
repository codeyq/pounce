//! Noise reduction of a node against its numbers (tier B of color): gain and sharpness of the spatial one at the same settings, luma and chroma apart, its
//! radius; gain at rest and bars that move of the temporal one.
mod common;
use common::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 640;
const H: usize = 360;
fn reduced(frames: &[FrameRef], v: &Value, at: i64) -> Pic {
    let (w, h) = (W as u32, H as u32);
    let mut s = Setup::new(w, h);
    s.p.color.defaults.mode = PipelineMode::Bypass;
    let mut n = Node { id: 900, ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        n.params.set_json(schemas::node(), k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    s.clip.grade = Some(Arc::new(Grade { output: 900, nodes: vec![n], ..Default::default() }));
    let (p, q) = s.build();
    let (frames, rate) = (frames.to_vec(), q.rate);
    let plan = Plan::build(&p, &q, q.rate.from_frame(at), &RenderOpts { quality: Quality::High, ..RenderOpts::new(w, h) });
    render_plan(&plan, &move |n: &Need| frames.get((rate.to_frame(n.about()).max(0) as usize).min(frames.len() - 1)).cloned())
}
/// White noise of standard deviation `s` in every channel, independent.
fn noisy(p: &Pic, seed: u32, s: f32) -> Pic {
    Pic::from_fn(p.w, p.h, |_, _, i, j| {
        let c = p.at(i as usize, j as usize);
        [0, 1, 2, 3].map(|k| if k == 3 { 1.0 } else { c[k] + gauss(i, j, seed * 7 + k as u32) * s })
    })
}
/// An edge that leans by one in ten, as sharp as pixels are (an area of each pixel).
fn edge() -> Pic {
    Pic::from_fn(W, H, |_, _, i, j| {
        let mut a = 0.0;
        for k in 0..8 {
            for l in 0..8 {
                let (x, y) = (i as f32 + (k as f32 + 0.5) / 8.0, j as f32 + (l as f32 + 0.5) / 8.0);
                a += (x - W as f32 / 2.0 - (y - H as f32 / 2.0) * 0.1 > 0.0) as u32 as f32 / 64.0;
            }
        }
        let v = 0.25 + 0.4 * a;
        [v, v, v, 1.0]
    })
}
/// The frequency (cycles of a pixel) at which the edge has half of its modulation left.
fn mtf50(p: &Pic) -> f64 {
    let (bins, per) = (256usize, 8.0);
    let (mut sum, mut n) = (vec![0f64; bins], vec![0f64; bins]);
    let cos = 1.0 / (1.0f64 + 0.01).sqrt();
    for y in 8..H - 8 {
        for x in 8..W - 8 {
            let d = ((x as f64 + 0.5 - W as f64 / 2.0) - (y as f64 + 0.5 - H as f64 / 2.0) * 0.1) * cos;
            let b = (d * per).floor() as i64 + bins as i64 / 2;
            if (0..bins as i64).contains(&b) {
                sum[b as usize] += p.at(x, y)[1] as f64;
                n[b as usize] += 1.0;
            }
        }
    }
    let esf: Vec<f64> = sum.iter().zip(&n).map(|(s, n)| s / n.max(1.0)).collect();
    // the line, in a window of two pixels' worth around the edge, as a spectrum
    let lsf: Vec<f64> = esf.windows(2).enumerate().map(|(i, w)| (w[1] - w[0]) * (0.5 + 0.5 * (std::f64::consts::PI * (i as f64 - 127.5) / 128.0).cos())).collect();
    let of = |f: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in lsf.iter().enumerate() {
            let a = std::f64::consts::TAU * f * i as f64 / per;
            re += v * a.cos();
            im += v * a.sin();
        }
        re.hypot(im)
    };
    let whole = of(0.0);
    let mut f = 0.0;
    while f < 2.0 && of(f) > 0.5 * whole {
        f += 0.002;
    }
    f
}
/// color-nr-spatial, criterion: at sigma 5 % at least 3 dB more, and at the same settings an edge loses no more than a tenth of its sharpness.
#[test]
fn a_gain_of_three_decibels_keeps_the_edges() {
    let clean = Pic::from_fn(W, H, |u, v, _, _| [0.2 + 0.4 * u, 0.3 + 0.2 * v, 0.5 - 0.2 * u, 1.0]);
    let (field, sharp) = (frame(&noisy(&clean, 3, 0.05)), frame(&noisy(&edge(), 5, 0.05)));
    let sharpest = mtf50(&edge());
    assert!((0.4..0.8).contains(&sharpest), "{sharpest}");
    let (f0, e0) = (reduced(&[field.clone()], &json!({}), 0), reduced(&[sharp.clone()], &json!({}), 0));
    let mut said = vec![];
    let mut held = false;
    for l in [15, 25, 35, 45, 60] {
        let v = json!({"nr_luma": l, "nr_chroma": l, "nr_radius": 1});
        let gain = psnr(&reduced(&[field.clone()], &v, 0), &clean) - psnr(&f0, &clean);
        let loss = 1.0 - mtf50(&reduced(&[sharp.clone()], &v, 0)) / mtf50(&e0);
        println!("{l}: {gain:.2} dB, sharpness {:.1} % less", loss * 100.0);
        held |= gain >= 3.0 && loss <= 0.10;
        said.push((l, gain, loss));
    }
    assert!(held, "{said:?}");
}
/// Luma takes noise of the luminance and leaves that of the colours, chroma the other way round.
#[test]
fn luma_and_chroma_are_apart() {
    let flat = Pic::from_fn(W, H, |_, _, _, _| [0.4, 0.4, 0.4, 1.0]);
    // noise of the luminance alone, and of the colours alone (a sum of 0 by the weights of luma)
    let grey = Pic::from_fn(W, H, |_, _, i, j| {
        let n = 0.4 + gauss(i, j, 9) * 0.03;
        [n, n, n, 1.0]
    });
    let tint = Pic::from_fn(W, H, |_, _, i, j| {
        let (r, b) = (gauss(i, j, 21) * 0.03, gauss(i, j, 22) * 0.03);
        [0.4 + r, 0.4 - (0.2126 * r + 0.0722 * b) / 0.7152, 0.4 + b, 1.0]
    });
    let rms = |p: &Pic| mse(p, &flat).sqrt();
    for (p, what, takes, leaves) in [(&grey, "luminance", "nr_luma", "nr_chroma"), (&tint, "colours", "nr_chroma", "nr_luma")] {
        let f = [frame(p)];
        let was = rms(&reduced(&f, &json!({}), 0));
        let (a, b) = (rms(&reduced(&f, &json!({takes: 60}), 0)), rms(&reduced(&f, &json!({leaves: 60}), 0)));
        println!("noise of the {what}: {was:.4}, {takes} {a:.4}, {leaves} {b:.4}");
        assert!(a < 0.8 * was && b > 0.97 * was, "noise of the {what}: {was}, {takes} {a}, {leaves} {b}");
    }
}
/// The radius is for noise of larger grain: of blotches more of it takes more.
#[test]
fn a_larger_radius_takes_larger_grain() {
    let blotch = |i: i32, j: i32, s: u32| {
        let mut v = 0.0;
        for dy in -2..=2i32 {
            for dx in -2..=2i32 {
                v += gauss(i + dx, j + dy, s) * [1.0, 4.0, 6.0, 4.0, 1.0][(dx + 2) as usize] * [1.0, 4.0, 6.0, 4.0, 1.0][(dy + 2) as usize] / 70.0
            }
        }
        v
    };
    let flat = Pic::from_fn(W, H, |_, _, _, _| [0.4, 0.4, 0.4, 1.0]);
    let p = Pic::from_fn(W, H, |_, _, i, j| [0, 1, 2, 3].map(|k| if k == 3 { 1.0 } else { 0.4 + blotch(i, j, 31 + k as u32) * 0.02 }));
    let f = [frame(&p)];
    let left: Vec<f64> = [0, 1, 2].iter().map(|r| mse(&reduced(&f, &json!({"nr_luma": 70, "nr_chroma": 70, "nr_radius": r}), 0), &flat).sqrt()).collect();
    println!("{left:?}");
    assert!(left[0] > left[1] * 1.03 && left[1] > left[2] * 1.03, "{left:?}");
}
/// color-nr-spatial, mode: what is compared around a pixel is more from one to the next, and takes more of the same noise at the same strength; every one of
/// them has a strength that gains 3 dB and keeps the edges. Blend: a share of the result, the picture as it was for the rest; nothing said is better and all.
#[test]
fn modes_take_more_and_blend_gives_back() {
    let clean = Pic::from_fn(W, H, |u, v, _, _| [0.2 + 0.4 * u, 0.3 + 0.2 * v, 0.5 - 0.2 * u, 1.0]);
    let (field, sharp) = (frame(&noisy(&clean, 3, 0.05)), frame(&noisy(&edge(), 5, 0.05)));
    let (f0, e0) = (reduced(&[field.clone()], &json!({}), 0), reduced(&[sharp.clone()], &json!({}), 0));
    let left: Vec<f64> = [0, 1, 2].iter().map(|m| mse(&reduced(&[field.clone()], &json!({"nr_luma": 60, "nr_chroma": 60, "nr_radius": 0, "nr_mode": m}), 0), &clean).sqrt()).collect();
    println!("left of the noise: {left:?}");
    assert!(left[0] > left[1] * 1.03 && left[1] > left[2] * 1.03, "{left:?}");
    for m in [0, 2] {
        let held = [15, 25, 35, 45, 60].iter().any(|l| {
            let v = json!({"nr_luma": l, "nr_chroma": l, "nr_mode": m});
            let gain = psnr(&reduced(&[field.clone()], &v, 0), &clean) - psnr(&f0, &clean);
            let loss = 1.0 - mtf50(&reduced(&[sharp.clone()], &v, 0)) / mtf50(&e0);
            println!("mode {m}, {l}: {gain:.2} dB, sharpness {:.1} % less", loss * 100.0);
            gain >= 3.0 && loss <= 0.10
        });
        assert!(held, "mode {m}");
    }
    // blend
    let with = |v: serde_json::Value| reduced(&[field.clone()], &v, 0);
    let all = with(json!({"nr_luma": 60, "nr_chroma": 60}));
    let same = |a: &Pic, b: &Pic| a.px.iter().zip(&b.px).all(|(p, q)| (0..3).all(|c| (p[c] - q[c]).abs() < 1e-6));
    assert!(same(&all, &with(json!({"nr_luma": 60, "nr_chroma": 60, "nr_mode": 1, "nr_blend": 100}))), "nothing said");
    assert!(same(&f0, &with(json!({"nr_luma": 60, "nr_chroma": 60, "nr_blend": 0}))), "none of it");
    for b in [20.0f32, 65.0] {
        let some = with(json!({"nr_luma": 60, "nr_chroma": 60, "nr_blend": b}));
        for (k, p) in some.px.iter().enumerate() {
            for c in 0..3 {
                let want = f0.px[k][c] + (all.px[k][c] - f0.px[k][c]) * b / 100.0;
                assert!((p[c] - want).abs() < 1.5e-3, "{b} %: {} for {want}", p[c]);
            }
        }
    }
}
/// color-nr-temporal, criterion: at rest at least 6 dB of three frames on either side; more threshold is more; bars that move leave nothing behind them.
#[test]
fn at_rest_six_decibels_and_no_ghosts_of_bars() {
    let still = Pic::from_fn(W, H, |u, v, _, _| [0.2 + 0.4 * u, 0.3 + 0.3 * v, 0.5 - 0.2 * u, 1.0]);
    let shot: Vec<FrameRef> = (0..7).map(|i| frame_idx(&noisy(&still, 40 + i as u32, 0.03), i)).collect();
    let was = psnr(&reduced(&shot, &json!({}), 3), &still);
    let gain = |t: i64| psnr(&reduced(&shot, &json!({"nr_frames": 3, "nr_t_luma": t, "nr_t_chroma": t}), 3), &still) - was;
    let gains: Vec<f64> = [10, 30, 60, 100].map(gain).to_vec();
    println!("at rest {gains:.2?} dB");
    assert!(gains.windows(2).all(|w| w[1] > w[0] - 0.05) && gains[3] >= 6.0, "{gains:?}");
    // bars of light and dark, 24 wide, that go 9 pixels a frame
    let bars = |i: i64| Pic::from_fn(W, H, |_, _, x, y| {
        let v = if y < 40 || y > 320 { 0.35 } else if (x as i64 - i * 9).rem_euclid(48) < 24 { 0.7 } else { 0.15 };
        [v, v, v, 1.0]
    });
    let run: Vec<FrameRef> = (0..7).map(|i| frame_idx(&noisy(&bars(i), 60 + i as u32, 0.02), i)).collect();
    let truth = bars(3);
    for t in [50, 100] {
        let (plain, got) = (reduced(&run, &json!({}), 3), reduced(&run, &json!({"nr_frames": 3, "nr_t_luma": t, "nr_t_chroma": t}), 3));
        // the mean of every column: what is dragged along is in it, noise is not
        let columns = |p: &Pic| -> Vec<f64> { (0..W).map(|x| (60..300).map(|y| p.at(x, y)[1] as f64).sum::<f64>() / 240.0).collect() };
        let (a, b, w) = (columns(&plain), columns(&got), columns(&truth));
        let worst = (80..W - 80).map(|x| (b[x] - w[x]).abs() - (a[x] - w[x]).abs()).fold(0.0, f64::max);
        println!("{t}: {worst:.4} beside the bars, {:.2} dB", psnr(&got, &truth) - psnr(&plain, &truth));
        assert!(worst < 0.02, "{t}: {worst} is dragged along");
        assert!(psnr(&got, &truth) > psnr(&plain, &truth));
    }
}
/// color-nr-ml, the same bars: the network drags nothing along either, and is nearer to them than both of the others by one strength.
#[test]
fn the_network_leaves_no_ghosts_of_bars() {
    for step in [3i64, 9, 14] {
        let bars = |i: i64| Pic::from_fn(W, H, |_, _, x, y| {
            let v = if y < 40 || y > 320 { 0.35 } else if (x as i64 - i * step).rem_euclid(48) < 24 { 0.7 } else { 0.15 };
            [v, v, v, 1.0]
        });
        let run: Vec<FrameRef> = (0..7).map(|i| frame_idx(&noisy(&bars(i), 60 + i as u32, 0.03), i)).collect();
        let truth = bars(3);
        let columns = |p: &Pic| -> Vec<f64> { (0..W).map(|x| (60..300).map(|y| p.at(x, y)[1] as f64).sum::<f64>() / 240.0).collect() };
        let (plain, both, net) = (reduced(&run, &json!({}), 3), reduced(&run, &json!({"nr_ml": 100}), 3), reduced(&run, &json!({"nr_net": 100}), 3));
        let (a, b, w) = (columns(&plain), columns(&net), columns(&truth));
        let worst = (80..W - 80).map(|x| (b[x] - w[x]).abs() - (a[x] - w[x]).abs()).fold(0.0, f64::max);
        println!("{step} px a frame: {worst:.4} beside the bars; {:.2} dB, both {:.2}, the network {:.2}", psnr(&plain, &truth), psnr(&both, &truth), psnr(&net, &truth));
        assert!(worst < 0.02, "{step}: {worst} is dragged along");
        assert!(psnr(&net, &truth) > psnr(&both, &truth) - 0.3);
    }
}
/// color-nr-temporal, motion range: a thing that goes far from frame to frame is cleaned as far as motion is looked for, and the farther the larger the range; what
/// nobody has set is the middle one, bit for bit.
#[test]
fn a_larger_range_cleans_what_goes_farther() {
    const SIDE: f32 = 36.0;
    let at = |step: f32, i: i64| 250.0 + step * (i as f32 - 3.0);
    let pic = |step: f32, i: i64| {
        Pic::from_fn(W, H, |_, _, x, y| {
            let (u, v) = (x as f32 + 0.5 - at(step, i), y as f32 + 0.5 - 180.0);
            let m = ((SIDE / 2.0 - u.abs()) + 0.5).clamp(0.0, 1.0) * ((SIDE / 2.0 - v.abs()) + 0.5).clamp(0.0, 1.0);
            let t = 0.15 + 0.6 * ((u * 0.5).sin() * (v * 0.37).cos() * 0.5 + 0.5);
            let g = 0.3 + 0.25 * fbm(x as f32 * 0.02, y as f32 * 0.02, 4, 5);
            let c = mix3([g, g * 0.95, g * 0.9], [t, 0.2 + 0.4 * t, 0.1], m);
            [c[0], c[1], c[2], 1.0]
        })
    };
    let part = |p: &Pic, step: f32| p.crop((at(step, 3) - SIDE / 2.0) as usize + 4, 166, SIDE as usize - 8, 28);
    let gain = |step: f32, range: Option<&str>| -> f64 {
        let shot: Vec<FrameRef> = (0..7).map(|i| frame_idx(&noisy(&pic(step, i), 90 + i as u32, 0.03), i)).collect();
        let mut v = json!({"nr_frames": 2, "nr_t_luma": 70, "nr_t_chroma": 70});
        let (was, truth) = (reduced(&shot, &json!({}), 3), pic(step, 3));
        if let Some(r) = range {
            v["nr_range"] = json!(r)
        }
        psnr(&part(&reduced(&shot, &v, 3), step), &part(&truth, step)) - psnr(&part(&was, step), &part(&truth, step))
    };
    // (pixels a frame, of a picture 640 wide)
    let of = |r| { let g = [6.0f32, 36.0, 48.0].map(|s| gain(s, Some(r))); println!("{r}: {g:.1?} dB"); g };
    let (s, m, l) = (of("small"), of("medium"), of("large"));
    assert!(s[0] > 5.0 && m[0] > 5.0 && l[0] > 5.0, "what goes slowly: {s:?} {m:?} {l:?}");
    assert!(s[1] < 1.5 && m[1] > 3.0 && l[1] > 3.0, "small looks near by alone: {s:?} {m:?} {l:?}");
    assert!(m[2] < 2.0 && l[2] > 4.0, "large looks the farthest: {m:?} {l:?}");
    // what projects have: the middle one
    let shot: Vec<FrameRef> = (0..7).map(|i| frame_idx(&noisy(&pic(24.0, i), 90 + i as u32, 0.03), i)).collect();
    let v = json!({"nr_frames": 2, "nr_t_luma": 70, "nr_t_chroma": 70});
    let mut w = v.clone();
    w["nr_range"] = json!("medium");
    assert_eq!(max_diff(&reduced(&shot, &v, 3), &reduced(&shot, &w, 3)), 0.0);
}
