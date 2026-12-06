//! clip-ai-interpolation, clip-upscale, color-nr-ml: the frame processors of the system, against the truth and against what Pounce does itself; what stands there
//! where they are not.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::json;

const W: usize = 1280;
const H: usize = 720;

fn retimed(frames: &[FrameRef], mode: RetimeMode, o: &RenderOpts) -> (Pic, RenderInfo) {
    let (w, h) = (o.w, o.h);
    let mut s = Setup::new(w, h);
    (s.clip.retime, s.clip.speed) = (mode, 0.5);
    let (p, s) = s.build();
    let rate = s.rate;
    let look = |n: &Need| frames.get(rate.to_frame(n.about()).max(0) as usize).cloned();
    render_info(&Plan::build(&p, &s, rate.from_frame(1), o), &look)
}
fn ground(x: f32, y: f32) -> V3 {
    let g = 0.15 + 0.6 * fbm(x * 12.0 + 40.0, y * 12.0 + 40.0, 5, 9);
    [g, g * 0.95, g * 0.85]
}
fn over(px: f32, c: V3, d: f32, o: V3) -> V3 {
    mix3(c, o, (d / px + 0.5).clamp(0.0, 1.0))
}
/// What may stand between two frames: a pan, a thing that crosses a ground that moves the other way, a turn, things that come near, a hand with fingers, a whip pan.
fn fixtures() -> Vec<(&'static str, fn(f32) -> Pic)> {
    fn pan(t: f32) -> Pic {
        Pic::from_fn(W, H, |x, y, _, _| {
            let c = ground(x - 0.012 * t, y - 0.004 * t);
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn crossing(t: f32) -> Pic {
        let px = 1.0 / H as f32;
        Pic::from_fn(W, H, |x, y, _, _| {
            let mut c = ground(x + 0.01 * t, y);
            for (k, (cx, cy, r, vx, vy)) in [(0.55, 0.4, 0.17, 0.05, -0.012), (1.2, 0.62, 0.1, -0.035, 0.02), (0.25, 0.8, 0.06, 0.045, 0.0)].into_iter().enumerate() {
                let (u, v) = (x - cx - vx * t, y - cy - vy * t);
                let m = 0.2 + 0.7 * fbm(u * 20.0 + 9.0 * k as f32, v * 20.0, 4, 31);
                c = over(px, c, r - u.hypot(v), [m, 0.35 * m + 0.1 * k as f32, 0.9 - 0.8 * m]);
            }
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn turn(t: f32) -> Pic {
        let a = 0.1 * t;
        Pic::from_fn(W, H, |x, y, _, _| {
            let (u, v) = (x - 0.9, y - 0.5);
            let c = ground(u * a.cos() + v * a.sin() + 2.0, v * a.cos() - u * a.sin() + 2.0);
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn near(t: f32) -> Pic {
        let k = 1.0 - 0.05 * t;
        Pic::from_fn(W, H, |x, y, _, _| {
            let c = ground((x - 0.9) * k + 5.0, (y - 0.5) * k + 5.0);
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn hand(t: f32) -> Pic {
        let px = 1.0 / H as f32;
        Pic::from_fn(W, H, |x, y, _, _| {
            let mut c = vista(x * 0.9 + 0.1, y * 0.95, px);
            let (u, v) = (x - 0.75 - 0.05 * t, y - 0.75 + 0.03 * t);
            for k in 0..5 {
                let a = -1.57 + (k as f32 - 2.0) * 0.28 + 0.03 * t;
                let (dx, dy) = (a.cos(), a.sin());
                let s = (u * dx + v * dy).clamp(0.0, 0.34);
                let d = (u - dx * s).hypot(v - dy * s);
                let skin = 0.75 + 0.1 * fbm(u * 60.0, v * 60.0, 3, 5);
                c = over(px, c, 0.026 - d, [skin, skin * 0.72, skin * 0.58]);
            }
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn whip(t: f32) -> Pic {
        Pic::from_fn(W, H, |x, y, _, _| {
            let c = ground(x - 0.09 * t, y);
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn walker(t: f32) -> Pic {
        let px = 1.0 / H as f32;
        Pic::from_fn(W, H, |x, y, _, _| {
            let c = ground(x - 0.015 * t, y);
            let (f, a) = figure(x - 0.5 - 0.06 * t, y - 0.02, px);
            let c = mix3(c, f, a);
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn fence(t: f32) -> Pic {
        let px = 1.0 / H as f32;
        Pic::from_fn(W, H, |x, y, _, _| {
            let c = ground(x - 0.045 * t, y);
            let d = ((x * 11.0).fract() - 0.5).abs() / 11.0;
            let c = over(px, c, 0.006 - d, [0.08, 0.1, 0.12]);
            [c[0], c[1], c[2], 1.0]
        })
    }
    fn wheel(t: f32) -> Pic {
        let px = 1.0 / H as f32;
        Pic::from_fn(W, H, |x, y, _, _| {
            let c = ground(x, y);
            let (u, v) = (x - 0.9, y - 0.5);
            let (r, a) = (u.hypot(v), v.atan2(u) - 0.22 * t);
            let mut c = over(px, c, 0.36 - r, [0.25, 0.3, 0.4]);
            let spoke = ((a * 7.0 / std::f32::consts::TAU).rem_euclid(1.0) - 0.5).abs() / 7.0 * std::f32::consts::TAU * r;
            c = if r < 0.33 { over(px, c, 0.018 - spoke, [0.9, 0.85, 0.7]) } else { c };
            let k = 0.85 + 0.3 * fbm((u * a.cos() - v * a.sin()) * 8.0, r * 30.0, 3, 4);
            [c[0] * k, c[1] * k, c[2] * k, 1.0]
        })
    }
    fn leaves(t: f32) -> Pic {
        let px = 1.0 / H as f32;
        Pic::from_fn(W, H, |x, y, _, _| {
            let mut c = vista(x * 0.9 + 0.1, y * 0.95, px);
            for k in 0..70u32 {
                let (kx, ky) = ((k % 10) as f32, (k / 10) as f32);
                let sw = (k as f32 * 1.7).sin();
                let (cx, cy) = (0.08 + kx * 0.18 + 0.03 * sw + 0.03 * sw * t, 0.06 + ky * 0.14 + 0.02 * (k as f32 * 2.3).cos() * (1.0 + t));
                let a = k as f32 + 0.25 * sw * t;
                let (u, v) = ((x - cx) * a.cos() + (y - cy) * a.sin(), (y - cy) * a.cos() - (x - cx) * a.sin());
                let d = 0.03 - (u * u + (v * 2.6) * (v * 2.6)).sqrt();
                let g = 0.3 + 0.5 * vnoise(u * 90.0 + k as f32, v * 90.0, k);
                c = over(px, c, d * 0.5, [g * 0.5, g, g * 0.25]);
            }
            [c[0], c[1], c[2], 1.0]
        })
    }
    vec![("walker", walker), ("fence", fence), ("wheel", wheel), ("leaves", leaves), ("pan", pan), ("crossing", crossing), ("turn", turn), ("near", near), ("hand", hand), ("whip", whip)]
}
/// The same picture in S-Log3: its light at an exposure of 18 % in the middle.
fn slog(p: &Pic) -> Pic {
    Pic { px: p.px.iter().map(|c| std::array::from_fn(|k| if k < 3 { pn_color::Transfer::SLog3.encode((c[k] as f64).max(0.0).powf(2.4)) as f32 } else { 1.0 })).collect(), ..p.clone() }
}
/// clip-ai-interpolation: PSNR against the truth, over our optical flow; what stands there without the system is optical flow, bit for bit, and says so.
#[test]
fn between_frames_it_is_nearer_to_the_truth_than_optical_flow() {
    use pn_vision::apple::processor::Processor;
    let o = opts(W as u32, H as u32);
    let inside = |p: &Pic| p.crop(60, 60, W - 120, H - 120);
    let mut rows = vec![];
    for log in [false, true] {
        for (name, f) in fixtures() {
            let g = |t: f32| if log { slog(&f(t)) } else { f(t) };
            let fs: Vec<FrameRef> = (0..3).map(|i| frame_idx(&g(i as f32), i as i64)).collect();
            let truth = g(0.5);
            let (flow, _) = retimed(&fs, RetimeMode::OpticalFlow, &o);
            let ml = {
                let _g = there();
                if !here(Processor::Between) {
                    return;
                }
                let (ml, info) = retimed(&fs, RetimeMode::Ml, &o);
                assert!(info.warnings.is_empty(), "{:?}", info.warnings);
                // the same again, made anew
                let again: Vec<FrameRef> = (0..3).map(|i| frame_idx(&g(i as f32), i as i64)).collect();
                let twice = retimed(&again, RetimeMode::Ml, &o).0;
                let other: Vec<usize> = (0..ml.px.len()).filter(|i| ml.px[*i] != twice.px[*i]).collect();
                // (the processor itself: one pixel of 921600 by the last bit of a half, once)
                assert!(other.len() < 10 && max_diff(&ml, &twice) < 1e-3, "{name}: the same twice: {} others, the first at {:?}: {:?} {:?}", other.len(), other.first().map(|i| (i % ml.w, i / ml.w)), other.first().map(|i| ml.px[*i]), other.first().map(|i| twice.px[*i]));
                ml
            };
            let (a, b) = (psnr(&inside(&flow), &inside(&truth)), psnr(&inside(&ml), &inside(&truth)));
            println!("{name}{}: flow {a:.2} dB, machine learning {b:.2}", if log { " (S-Log3)" } else { "" });
            rows.push((name, a, b));
            if name == "leaves" && !log {
                save_png("ml-flow", &flow);
                save_png("ml-ml", &ml);
                let _r = Refused::new();
                let (fallback, info) = retimed(&fs, RetimeMode::Ml, &o);
                assert!(info.warnings.iter().any(|w| w.contains("optical flow instead")), "{:?}", info.warnings);
                assert_eq!(max_diff(&fallback, &flow), 0.0);
            }
        }
    }
    let gain = |f: &dyn Fn(&(&str, f64, f64)) -> bool| { let v: Vec<f64> = rows.iter().filter(|r| f(r)).map(|r| r.2 - r.1).collect(); v.iter().sum::<f64>() / v.len() as f64 };
    println!("mean {:+.2} dB, of those where something is hidden {:+.2}", gain(&|_| true), gain(&|r| r.1 < 50.0));
    assert!(gain(&|_| true) > 0.3 && gain(&|r| r.1 < 50.0) > 0.4 && rows.iter().all(|r| r.2 > r.1 - 0.3), "{rows:?}");
}
/// The player does not wait for it: it shows optical flow, and says nothing.
#[test]
fn the_player_does_not_wait() {
    let _g = there();
    let fs: Vec<FrameRef> = (0..3).map(|i| frame_idx(&fixtures()[0].1(i as f32), i as i64)).collect();
    let o = RenderOpts { live: true, quality: Quality::Draft, ..opts(W as u32, H as u32) };
    let flow = retimed(&fs, RetimeMode::OpticalFlow, &o).0;
    let (a, i) = retimed(&fs, RetimeMode::Ml, &o);
    assert!(i.warnings.is_empty() && max_diff(&a, &flow) == 0.0, "{:?}", i.warnings);
    if !here(pn_vision::apple::processor::Processor::Between) {
        return;
    }
    // the viewer at rest has it when it is ready, and says until then that its picture is not the last one
    let rest = RenderOpts { live: true, quality: Quality::Normal, ..opts(W as u32, H as u32) };
    let t = std::time::Instant::now();
    let (first, i) = retimed(&fs, RetimeMode::Ml, &rest);
    assert!(!i.complete && max_diff(&first, &retimed(&fs, RetimeMode::OpticalFlow, &rest).0) == 0.0);
    let (mut at_rest, mut i) = (first, i);
    while !i.complete && t.elapsed() < std::time::Duration::from_secs(40) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        (at_rest, i) = retimed(&fs, RetimeMode::Ml, &rest);
    }
    assert!(i.complete && max_diff(&at_rest, &flow) > 0.02);
    // and the player still does not ask
    let (a, _) = retimed(&fs, RetimeMode::Ml, &o);
    assert_eq!(max_diff(&a, &flow), 0.0);
}

// ------------------------------------------------------------------ clip-upscale
/// Mean structural similarity of brightness: Wang, Bovik, Sheikh, Simoncelli, "Image quality assessment: from error visibility to structural similarity", IEEE
/// Transactions on Image Processing 13 (2004), equation 13 with K1 = 0.01, K2 = 0.03, over a Gaussian window of 11 with a deviation of 1.5.
fn ssim(a: &Pic, b: &Pic) -> f64 {
    let (w, h) = (a.w, a.h);
    let g: Vec<f64> = (-5i32..=5).map(|i| (-(i * i) as f64 / 4.5).exp()).collect();
    let sum: f64 = g.iter().sum();
    let blur = |v: &[f64]| -> Vec<f64> {
        let mut t = vec![0.0; w * h];
        for y in 0..h {
            for x in 0..w {
                t[y * w + x] = (0..11).map(|i| g[i] * v[y * w + (x + i).saturating_sub(5).min(w - 1)]).sum::<f64>() / sum
            }
        }
        let mut o = vec![0.0; w * h];
        for y in 0..h {
            for x in 0..w {
                o[y * w + x] = (0..11).map(|i| g[i] * t[(y + i).saturating_sub(5).min(h - 1) * w + x]).sum::<f64>() / sum
            }
        }
        o
    };
    let y = |p: &Pic| p.px.iter().map(|c| luma(*c) as f64).collect::<Vec<f64>>();
    let (x, z) = (y(a), y(b));
    let mul = |p: &[f64], q: &[f64]| p.iter().zip(q).map(|(a, b)| a * b).collect::<Vec<f64>>();
    let (mx, mz, xx, zz, xz) = (blur(&x), blur(&z), blur(&mul(&x, &x)), blur(&mul(&z, &z)), blur(&mul(&x, &z)));
    let (c1, c2) = (0.0001, 0.0009);
    (0..w * h)
        .map(|i| {
            let (sx, sz, s) = (xx[i] - mx[i] * mx[i], zz[i] - mz[i] * mz[i], xz[i] - mx[i] * mz[i]);
            (2.0 * mx[i] * mz[i] + c1) * (2.0 * s + c2) / ((mx[i] * mx[i] + mz[i] * mz[i] + c1) * (sx + sz + c2))
        })
        .sum::<f64>()
        / (w * h) as f64
}
/// A small recording on a timeline `k` times as large.
fn shown(small: &Pic, k: usize, set: impl FnOnce(&mut Clip), o: &RenderOpts) -> (Pic, RenderInfo) {
    let f = frame(small);
    let mut s = Setup::new(small.w as u32, small.h as u32);
    set(&mut s.clip);
    (s.w, s.h) = ((small.w * k) as u32, (small.h * k) as u32);
    let (p, s) = s.build();
    render_info(&Plan::build(&p, &s, Time::ZERO, o), &move |_: &Need| Some(f.clone()))
}
fn upscale(c: &mut Clip, k: usize, by: &str, sharp: f32, noise: f32) {
    let d = schemas::clip_video();
    c.video.set_json(d, "upscale", &serde_json::json!(format!("{k}x")), None).unwrap();
    c.video.set_json(d, "upscale_by", &serde_json::json!(by), None).unwrap();
    c.video.set_f(d, "upscale_sharp", sharp).unwrap();
    c.video.set_f(d, "upscale_noise", noise).unwrap();
}
fn lanczos(c: &mut Clip) {
    c.video.set_json(schemas::clip_video(), "filter", &serde_json::json!("lanczos"), None).unwrap()
}
/// Originals: a landscape, a face, a chart of lines and letters, leaves.
fn originals() -> Vec<(&'static str, Pic)> {
    let (w, h) = (1920usize, 1080usize);
    let px = 1.0 / h as f32;
    let leaves = Pic::from_fn(w, h, |x, y, _, _| {
        let mut c = [0.05, 0.09, 0.04];
        for k in 0..260u32 {
            let (a, r) = (k as f32 * 2.399, (k as f32 + 0.5).sqrt() * 0.062);
            let (cx, cy) = (0.89 + r * a.cos(), 0.5 + r * a.sin());
            if (x - cx).abs() > 0.06 || (y - cy).abs() > 0.06 {
                continue;
            }
            let t = k as f32 * 1.3;
            let (u, v) = ((x - cx) * t.cos() + (y - cy) * t.sin(), (y - cy) * t.cos() - (x - cx) * t.sin());
            let vein = 1.0 - 0.35 * smooth(0.0015, 0.0004, (v - 0.2 * (u * 60.0).fract() * 0.01).abs());
            let g = (0.25 + 0.4 * vnoise(u * 160.0, v * 160.0, k) + 0.1 * (k % 4) as f32) * vein;
            c = over(px, c, (0.05 - (u * u + (v * 2.2) * (v * 2.2)).sqrt()) * 0.6, [g * 0.6, g, g * 0.28]);
        }
        [c[0], c[1], c[2], 1.0]
    });
    vec![("vista", (*scene(Scene::Vista, w, h)).clone()), ("portrait", (*scene(Scene::Portrait, w, h)).clone()), ("chart", (*scene(Scene::Chart, w, h)).clone()), ("leaves", leaves)]
}
fn smaller(p: &Pic, k: usize, noise: f32) -> Pic {
    let mut s = p.crop(0, 0, p.w / k * k, p.h / k * k).box_down(k);
    let w = s.w;
    s.px.iter_mut().enumerate().for_each(|(i, c)| (0..3).for_each(|n| c[n] += noise * gauss((i % w) as i32, (i / w) as i32, 40 + n as u32)));
    s
}
/// clip-upscale: SSIM against the original, over Lanczos; by the model of the system more than without it, and what stands there without it is ours.
#[test]
fn enlarged_pictures_are_nearer_to_the_original_than_lanczos() {
    use pn_vision::apple::processor::{Processor, why_not};
    for k in [2usize, 3, 4] {
        let mut gains = vec![];
        for (name, p) in originals() {
            let small = smaller(&p, k, 0.004);
            let truth = p.crop(0, 0, small.w * k, small.h * k);
            let o = opts(truth.w as u32, truth.h as u32);
            let (l, _) = shown(&small, k, lanczos, &o);
            let (own, info) = shown(&small, k, |c| upscale(c, k, "own", 50.0, 0.0), &o);
            assert!(info.warnings.is_empty(), "{:?}", info.warnings);
            let sys = {
                let _g = there();
                if why_not(Processor::Enlarge, small.w as u32, small.h as u32).is_some() {
                    println!("not run: no model of the system");
                    None
                } else {
                    let (u, info) = shown(&small, k, |c| upscale(c, k, "system", 50.0, 0.0), &o);
                    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
                    assert_eq!(max_diff(&u, &shown(&small, k, |c| upscale(c, k, "system", 50.0, 0.0), &o).0), 0.0);
                    Some(u)
                }
            };
            let (a, b, c) = (ssim(&l, &truth), ssim(&own, &truth), sys.as_ref().map(|u| ssim(u, &truth)));
            println!("{k}x {name}: Lanczos {a:.4}, own {b:.4}, system {:.4} (PSNR {:.2} {:.2} {:.2})", c.unwrap_or(0.0), psnr(&l, &truth), psnr(&own, &truth), sys.as_ref().map_or(0.0, |u| psnr(u, &truth)));
            gains.push((b - a, c.map(|c| c - a), c.map(|c| c - b)));
            if k == 2 && name == "leaves" {
                let _r = Refused::new();
                let (f, i) = shown(&small, k, |c| upscale(c, k, "system", 50.0, 0.0), &o);
                assert!(i.warnings.iter().any(|w| w.contains("enlarged without it")), "{:?}", i.warnings);
                assert_eq!(max_diff(&f, &own), 0.0);
            }
        }
        let mean = |v: Vec<f64>| v.iter().sum::<f64>() / v.len().max(1) as f64;
        assert!(gains.iter().all(|g| g.0 > 0.0004) && mean(gains.iter().map(|g| g.0).collect()) > 0.004, "{k}: {gains:?}");
        let s: Vec<f64> = gains.iter().filter_map(|g| g.1).collect();
        assert!(s.is_empty() || s.iter().all(|g| *g > 0.0008) && mean(s) > 0.007 && mean(gains.iter().filter_map(|g| g.2).collect()) > 0.001, "{k}: {gains:?}");
    }
}
/// Off is the picture as it ever was; sharpness and noise move what they say; what is too large is said.
#[test]
fn upscaling_does_what_it_says() {
    let (_, p) = originals().swap_remove(3);
    let small = smaller(&p, 4, 0.02);
    let k = 2;
    let o = opts((small.w * k) as u32, (small.h * k) as u32);
    let plain = shown(&small, k, |_| {}, &o).0;
    let off = shown(&small, k, |c| { upscale(c, 2, "own", 90.0, 90.0); c.video.set_json(schemas::clip_video(), "upscale", &serde_json::json!("off"), None).unwrap(); }, &o).0;
    assert_eq!(max_diff(&plain, &off), 0.0);
    let of = |sharp: f32, noise: f32| shown(&small, k, |c| upscale(c, k, "own", sharp, noise), &o).0;
    // how steep it is, how much there is in what is even
    let steep = |p: &Pic| (0..p.h - 1).flat_map(|y| (0..p.w - 1).map(move |x| (x, y))).map(|(x, y)| { let a = luma(p.at(x, y)); ((luma(p.at(x + 1, y)) - a).powi(2) + (luma(p.at(x, y + 1)) - a).powi(2)) as f64 }).sum::<f64>();
    let s: Vec<f64> = [0.0, 25.0, 50.0, 75.0, 100.0].map(|v| steep(&of(v, 0.0))).to_vec();
    println!("sharpness {s:.1?}");
    assert!(s.windows(2).all(|w| w[1] > w[0] * 1.02), "{s:?}");
    let flat = smaller(&Pic::flat(960, 540, [0.4, 0.4, 0.4, 1.0]), 2, 0.02);
    let of = |noise: f32| { let p = shown(&flat, k, |c| upscale(c, k, "own", 50.0, noise), &o2(&flat, k)).0; let m = p.mean(); (p.px.iter().map(|c| (c[1] - m[1]).powi(2)).sum::<f32>() / p.px.len() as f32).sqrt() };
    let n: Vec<f32> = [0.0, 20.0, 40.0, 60.0].map(of).to_vec();
    println!("noise {n:.4?}");
    assert!(n.windows(2).all(|w| w[1] < w[0] * 0.9), "{n:?}");
    let wide = Pic::flat(4400, 64, [0.4, 0.4, 0.4, 1.0]);
    let (a, i) = shown(&wide, 1, |c| upscale(c, 2, "own", 50.0, 0.0), &opts(1100, 16));
    assert!(i.warnings.iter().any(|w| w.contains("8192")) && a.finite(), "{:?}", i.warnings);
}
fn o2(p: &Pic, k: usize) -> RenderOpts {
    opts((p.w * k) as u32, (p.h * k) as u32)
}
/// Tiles of the model of the system are not seen: what changes over their borders is what changes beside them.
#[test]
fn tiles_have_no_seams() {
    use pn_vision::apple::processor::{Processor, why_not};
    let _g = there();
    if why_not(Processor::Enlarge, 1920, 1080).is_some() {
        println!("not run: no model of the system");
        return;
    }
    let (w, h) = (2400usize, 1300usize);
    let px = 1.0 / h as f32;
    let p = Pic::from_fn(w, h, |x, y, i, j| { let c = vista(x * 0.9 + 0.1, y * 0.95, px); let n = 0.004 * gauss(i, j, 3) + 0.02 * fbm(x * 60.0, y * 60.0, 4, 7); [c[0] + n, c[1] + n, c[2] + n, 1.0] });
    let (u, info) = shown(&p, 2, |c| upscale(c, 2, "system", 50.0, 0.0), &o2(&p, 2));
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    // (two tiles along each side: 1920 x 1080 from 0 and from the end, the half of their overlap each one's)
    let steps = |x: usize| (0..u.h).map(|y| { let (a, b) = (u.at(x - 1, y), u.at(x, y)); (0..3).map(|k| (b[k] - a[k]) as f64).sum::<f64>() / 3.0 }).sum::<f64>() / u.h as f64;
    let rough = |x: usize| (0..u.h).map(|y| (luma(u.at(x, y)) - luma(u.at(x - 1, y))).abs() as f64).sum::<f64>() / u.h as f64;
    let mut seen = vec![];
    // every border that the tiles could have: where one ends, where the next begins
    for x in [2 * (1920 - 32), 2 * (2400 - 1920 + 32)] {
        let around: Vec<usize> = (3..14).flat_map(|d| [x - d, x + d]).collect();
        let (s, r) = (around.iter().map(|x| steps(*x)).sum::<f64>() / 22.0, around.iter().map(|x| rough(*x)).sum::<f64>() / 22.0);
        println!("column {x}: a step of {:.5} (beside it {s:.5}), unevenness {:.5} (beside it {r:.5})", steps(x), rough(x));
        seen.push(((steps(x) - s).abs(), rough(x) - r))
    }
    assert!(seen.iter().all(|s| s.0 < 1.0 / 1023.0 && s.1 < 1.0 / 1023.0), "{seen:?}");
    // against the same part in one piece: no column is another one than in the rest of it
    let (x0, y0) = (200usize, 100usize);
    let (one, _) = shown(&p.crop(x0, y0, 1200, 900), 2, |c| upscale(c, 2, "system", 50.0, 0.0), &o2(&p.crop(x0, y0, 1200, 900), 2));
    let off: Vec<f64> = (2 * 400..2 * 640).map(|x| (200..1600).map(|y| (luma(u.at(x, y)) - luma(one.at(x - 2 * x0, y - 2 * y0))).abs() as f64).sum::<f64>() / 1400.0).collect();
    let mut sorted = off.clone();
    sorted.sort_by(f64::total_cmp);
    let (mid, most) = (sorted[sorted.len() / 2], sorted[sorted.len() - 1]);
    println!("against one piece: {mid:.6} in the middle, {most:.6} at most (column {})", 2 * 400 + off.iter().position(|v| *v == most).unwrap());
    assert!(most < 3.0 * mid + 2e-5, "{mid} {most}");
}

// ------------------------------------------------------------------ color-nr-ml
/// The middle frame of a sequence through a node.
fn graded(frames: &[FrameRef], v: serde_json::Value, at: i64) -> (Pic, RenderInfo) {
    let mut s = Setup::new(W as u32, H as u32);
    s.p.color.defaults.mode = PipelineMode::Bypass;
    let mut n = Node { id: 900, ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        n.params.set_json(schemas::node(), k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    s.clip.grade = Some(std::sync::Arc::new(Grade { output: 900, nodes: vec![n], ..Default::default() }));
    if let Some(n) = tried() {
        s.p.networks.insert("film_noise".into(), n);
    }
    let (p, q) = s.build();
    let (frames, rate) = (frames.to_vec(), q.rate);
    let plan = Plan::build(&p, &q, rate.from_frame(at), &RenderOpts { quality: Quality::High, ..opts(W as u32, H as u32) });
    render_info(&plan, &move |n: &Need| frames.get(rate.to_frame(n.about()).clamp(0, frames.len() as i64 - 1) as usize).cloned())
}
fn noisy(p: &Pic, seed: u32, s: f32) -> Pic {
    Pic::from_fn(p.w, p.h, |_, _, i, j| {
        let c = p.at(i as usize, j as usize);
        [0, 1, 2, 3].map(|k| if k == 3 { 1.0 } else { c[k] + gauss(i, j, seed * 7 + k as u32) * s })
    })
}
/// The processors are there for all of a test, or not at all.
static REFUSED: std::sync::RwLock<()> = std::sync::RwLock::new(());
struct Refused(#[expect(dead_code, reason = "held for its lock")] std::sync::RwLockWriteGuard<'static, ()>);
impl Refused {
    fn new() -> Refused {
        let g = REFUSED.write().unwrap_or_else(|e| e.into_inner());
        pn_vision::apple::processor::refuse(true);
        Refused(g)
    }
}
impl Drop for Refused {
    fn drop(&mut self) {
        pn_vision::apple::processor::refuse(false)
    }
}
fn there() -> std::sync::RwLockReadGuard<'static, ()> {
    REFUSED.read().unwrap_or_else(|e| e.into_inner())
}
fn here(p: pn_vision::apple::processor::Processor) -> bool {
    let why = pn_vision::apple::processor::why_not(p, W as u32, H as u32);
    if let Some(w) = &why {
        println!("not run: {w}")
    }
    why.is_none()
}
/// color-nr-ml, as it is: one strength of Pounce's own two, over time and in the frame. It gains what both gain together, at least what each gains alone, and more the
/// more of it there is; what the node sets itself of either stands in its place.
#[test]
fn one_strength_of_both_gains_what_both_gain() {
    let mut rows = vec![];
    let (time, frame, both) = (json!({"nr_frames": 2, "nr_t_luma": 65, "nr_t_chroma": 65}), json!({"nr_luma": 45, "nr_chroma": 45}), json!({"nr_frames": 2, "nr_t_luma": 65, "nr_t_chroma": 65, "nr_luma": 45, "nr_chroma": 45}));
    for (name, f) in fixtures().into_iter().filter(|f| ["pan", "crossing", "walker", "hand", "near"].contains(&f.0)) {
        for s in [0.015, 0.03, 0.05] {
            let clean: Vec<Pic> = (0..7).map(|t| f(t as f32 * 0.5)).collect();
            let fs: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(&noisy(p, i as u32 + 1, s), i as i64)).collect();
            let of = |v: &serde_json::Value| {
                let (p, info) = graded(&fs, v.clone(), 3);
                assert!(info.warnings.is_empty() && info.complete, "{:?}", info.warnings);
                (psnr(&p, &clean[3]), p)
            };
            let (all, pic) = of(&json!({"nr_ml": 100}));
            let (was, half) = (of(&json!({})).0, of(&json!({"nr_ml": 40})).0);
            let (t, i) = (of(&time), of(&frame));
            assert_eq!(max_diff(&pic, &of(&both).1), 0.0, "{name} {s}: it is both of them");
            // (what a node sets itself of one of them is its own; the other one is of the strength)
            let mixed = |v: serde_json::Value, w: serde_json::Value| assert_eq!(max_diff(&of(&v).1, &of(&w).1), 0.0, "{v} {w}");
            if name == "hand" && s == 0.03 {
                mixed(json!({"nr_ml": 100, "nr_luma": 20, "nr_chroma": 10}), json!({"nr_frames": 2, "nr_t_luma": 65, "nr_t_chroma": 65, "nr_luma": 20, "nr_chroma": 10}));
                mixed(json!({"nr_ml": 100, "nr_frames": 1, "nr_t_luma": 30, "nr_t_chroma": 80}), json!({"nr_frames": 1, "nr_t_luma": 30, "nr_t_chroma": 80, "nr_luma": 45, "nr_chroma": 45}));
                mixed(json!({"nr_ml": 0}), json!({}));
            }
            println!("{name} {s}: {was:.2}; over time {:.2}, in the frame {:.2}; 40 % {half:.2}; all {all:.2}", t.0, i.0);
            assert!(half > was && all > half + 1.0, "{name} {s}: the strength is none: {was} {half} {all}");
            rows.push((s, all - t.0.max(i.0), all - was, t.0 - was))
        }
    }
    let mean = |f: &dyn Fn(&(f32, f64, f64, f64)) -> bool| { let v: Vec<f64> = rows.iter().filter(|r| f(r)).map(|r| r.1).collect(); v.iter().sum::<f64>() / v.len() as f64 };
    println!("over the better one of them: a little noise {:+.2} dB, some {:+.2}, much {:+.2}", mean(&|r| r.0 < 0.02), mean(&|r| r.0 > 0.02 && r.0 < 0.04), mean(&|r| r.0 > 0.04));
    assert!(rows.iter().all(|r| r.1 >= 0.0 && r.2 > 8.0), "{rows:?}");
    // (each of the two does its part: over time alone gains, and both together more than the better one of them)
    assert!(rows.iter().all(|r| r.3 > 3.0) && mean(&|_| true) > 1.0, "{rows:?}");
    // what is there for one frame and is larger than noise stays: glitter
    let dots: Vec<(f32, f32)> = (0..120).map(|i| (40.0 + (i * 97 % 1200) as f32, 40.0 + (i * 53 % 640) as f32)).collect();
    let glitter = |t: usize| {
        let p = fixtures()[0].1(0.0);
        Pic::from_fn(p.w, p.h, |_, _, i, j| {
            let c = p.at(i as usize, j as usize);
            let k = if t == 3 { dots.iter().map(|d| (2.2 - (i as f32 + 0.5 - d.0).hypot(j as f32 + 0.5 - d.1) + 0.5).clamp(0.0, 1.0)).fold(0.0, f32::max) } else { 0.0 };
            [c[0] + 0.2 * k, c[1] + 0.2 * k, c[2] + 0.2 * k, 1.0]
        })
    };
    let clean: Vec<Pic> = (0..7).map(glitter).collect();
    let fs: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(&noisy(p, i as u32 + 1, 0.05), i as i64)).collect();
    let (got, _) = graded(&fs, serde_json::json!({"nr_ml": 100}), 3);
    let of = |p: &Pic| dots.iter().map(|d| luma(p.at(d.0 as usize, d.1 as usize)) as f64).sum::<f64>() / dots.len() as f64;
    let (was, now, ground) = (of(&clean[3]), of(&got), of(&clean[2]));
    // beside a cut, and where something flashes: no worse than without it
    let other = |t: usize, k: f32| { let p = fixtures()[if t > 3 { 4 } else { 0 }].1(t as f32 * 0.5); Pic::from_fn(p.w, p.h, |_, _, i, j| { let c = p.at(i as usize, j as usize); [c[0] * k, c[1] * k, c[2] * k, 1.0] }) };
    for (name, f) in [("cut", Box::new(|t: usize| other(t, 1.0)) as Box<dyn Fn(usize) -> Pic>), ("flash", Box::new(|t: usize| { let p = fixtures()[0].1(t as f32 * 0.5); if t == 3 { Pic::from_fn(p.w, p.h, |_, _, i, j| { let c = p.at(i as usize, j as usize); [c[0] * 1.35, c[1] * 1.35, c[2] * 1.35, 1.0] }) } else { p } }))] {
        let clean: Vec<Pic> = (0..7).map(|t| f(t)).collect();
        let fs: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(&noisy(p, i as u32 + 1, 0.05), i as i64)).collect();
        let d = |v| psnr(&graded(&fs, v, 3).0, &clean[3]);
        let (a, b) = (d(serde_json::json!({"nr_ml": 100})), d(serde_json::json!({})));
        println!("{name}: {a:.2} dB, as it was {b:.2}");
        assert!(a > b + 8.0, "{name}: {a} {b}");
    }
    println!("glitter: {:.1} % of it is left", 100.0 * (now - ground) / (was - ground));
    assert!(now - ground > 0.6 * (was - ground), "{was} {now} {ground}");
}
/// A network that is being taught (`POUNCE_TRY_NET`: its numbers as floats), in place of Pounce's own.
fn tried() -> Option<Network> {
    static T: std::sync::OnceLock<Option<Network>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        use pn_vision::nets::{self, For, Package};
        let f = std::fs::read(std::env::var_os("POUNCE_TRY_NET")?).ok()?;
        let numbers: Vec<u8> = f.as_chunks::<4>().0.iter().flat_map(|b| half::f16::from_f32(f32::from_le_bytes(*b)).to_le_bytes()).collect();
        let mut p = Package { numbers, ..nets::own(For::FilmNoise) };
        (p.manifest.id, p.manifest.sha256) = ("tried.film".into(), nets::sha256(&p.numbers));
        let file = std::env::temp_dir().join(format!("tried-{}.{}", std::process::id(), nets::ENDING));
        std::fs::write(&file, p.write().unwrap()).unwrap();
        nets::install(&file, false).unwrap();
        std::fs::remove_file(&file).unwrap();
        Some(Network { id: p.manifest.id, name: "tried".into(), sha256: p.manifest.sha256 })
    })
    .clone()
}
/// color-nr-ml: the network gains at least what Pounce's own two gain together, whatever moves, however much noise there is, in a log curve too; more the stronger it is.
#[test]
fn the_network_gains_more_than_both() {
    let mut rows = vec![];
    for log in [false, true] {
        for (name, f) in fixtures().into_iter().filter(|f| ["pan", "crossing", "walker", "hand", "near"].contains(&f.0)) {
            for s in [0.015, 0.03, 0.05] {
                let s = if log { s * 0.5 } else { s };
                let clean: Vec<Pic> = (0..7).map(|t| { let p = f(t as f32 * 0.5); if log { slog(&p) } else { p } }).collect();
                let fs: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(&noisy(p, i as u32 + 1, s), i as i64)).collect();
                let of = |v: serde_json::Value| {
                    let (p, info) = graded(&fs, v, 3);
                    assert!(info.warnings.is_empty() && info.complete, "{:?}", info.warnings);
                    psnr(&p, &clean[3])
                };
                let (was, both, net, half) = (of(json!({})), of(json!({"nr_ml": 100})).max(of(json!({"nr_ml": 60}))), of(json!({"nr_net": 100})), of(json!({"nr_net": 50})));
                println!("{name}{} {s}: {was:.2}; both {both:.2}, the network {net:.2} ({:+.2}), half of it {half:.2}", if log { " (S-Log3)" } else { "" }, net - both);
                assert!(half > was && net > half, "{name} {s}: {was} {half} {net}");
                rows.push((name, s, net - both))
            }
        }
    }
    let mean = rows.iter().map(|r| r.2).sum::<f64>() / rows.len() as f64;
    println!("{mean:+.2} dB over both, {:+.2} at the least", rows.iter().map(|r| r.2).fold(f64::MAX, f64::min));
    assert!(mean > 0.0 && rows.iter().all(|r| r.2 > -0.3), "{rows:?}");
}
/// The player does not wait for the network: while it plays both of the others stand there by its strength, bit for bit; at rest, and in a render, it is the network.
#[test]
fn the_player_shows_both_while_it_plays() {
    let fs: Vec<FrameRef> = (0..7).map(|i| frame_idx(&noisy(&fixtures()[0].1(i as f32 * 0.5), i as u32 + 1, 0.03), i as i64)).collect();
    let of = |v: serde_json::Value, o: RenderOpts| {
        let mut s = Setup::new(W as u32, H as u32);
        s.p.color.defaults.mode = PipelineMode::Bypass;
        let mut n = Node { id: 900, ..Default::default() };
        v.as_object().unwrap().iter().for_each(|(k, x)| n.params.set_json(schemas::node(), k, x, None).unwrap());
        s.clip.grade = Some(std::sync::Arc::new(Grade { output: 900, nodes: vec![n], ..Default::default() }));
        let (p, q) = s.build();
        let (frames, rate) = (fs.clone(), q.rate);
        render_plan(&Plan::build(&p, &q, rate.from_frame(3), &o), &move |n: &Need| frames.get(rate.to_frame(n.about()).clamp(0, 6) as usize).cloned())
    };
    let playing = RenderOpts { live: true, quality: Quality::Draft, ..opts(W as u32, H as u32) };
    for k in [40, 100] {
        assert_eq!(max_diff(&of(json!({"nr_net": k}), playing.clone()), &of(json!({"nr_ml": k}), playing.clone())), 0.0, "{k}");
    }
    let rest = RenderOpts { live: true, quality: Quality::Normal, ..opts(W as u32, H as u32) };
    let net = of(json!({"nr_net": 100}), rest.clone());
    assert!(max_diff(&net, &of(json!({"nr_ml": 100}), rest)) > 0.001);
    assert!(max_diff(&net, &of(json!({"nr_net": 100}), RenderOpts { quality: Quality::Normal, ..opts(W as u32, H as u32) })) < 0.004, "as a render has it");
}
/// What a frame costs on the GPU: of a node without noise reduction, with both, with the network.
#[test]
#[ignore = "a measurement: tools/perf/quiet"]
fn what_the_network_costs() {
    for (w, h) in [(1920usize, 1080usize), (3840, 2160)] {
        let px = 1.0 / h as f32;
        let fs: Vec<FrameRef> = (0..5).map(|i| frame_idx(&Pic::from_fn(w, h, |x, y, a, b| { let c = vista(x * 0.9 + 0.1 - 0.002 * i as f32, y * 0.95, px); [0, 1, 2, 3].map(|k| if k < 3 { c[k] + gauss(a, b, i as u32 * 7 + k as u32) * 0.02 } else { 1.0 }) }), i as i64)).collect();
        for v in [json!({"exposure": 0.1}), json!({"exposure": 0.1, "nr_ml": 100}), json!({"exposure": 0.1, "nr_net": 100})] {
            let mut s = Setup::new(w as u32, h as u32);
            s.p.color.defaults.mode = PipelineMode::Bypass;
            let mut n = Node { id: 900, ..Default::default() };
            v.as_object().unwrap().iter().for_each(|(k, x)| n.params.set_json(schemas::node(), k, x, None).unwrap());
            s.clip.grade = Some(std::sync::Arc::new(Grade { output: 900, nodes: vec![n], ..Default::default() }));
            let (p, q) = s.build();
            let (frames, rate) = (fs.clone(), q.rate);
            let plan = Plan::build(&p, &q, rate.from_frame(2), &opts(w as u32, h as u32));
            let look = move |n: &Need| frames.get(rate.to_frame(n.about()).clamp(0, 4) as usize).cloned();
            let (_, info) = render_info(&plan, &look);
            println!("{w} x {h} {v}: {:.1} ms, {} passes", gpu_ms(&plan, &look, 6), info.passes);
        }
    }
}
/// Footage of cameras (media/kit, made here) as a sensor would have seen it at three sensitivities, through H.265 of a software encoder at the rate of a camera: what both and
/// what the network gain, and how calm what is even is over 50 frames. Printed for 
#[test]
#[ignore = "a measurement: reads media/kit, runs software encoders for a minute"]
fn what_it_gains_on_footage() {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let run = |args: &[&str], input: Vec<u8>| -> Vec<u8> {
        let mut c = Command::new("ffmpeg").args(["-v", "error", "-timelimit", "300"]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut i = c.stdin.take().unwrap();
        let t = std::thread::spawn(move || i.write_all(&input));
        let mut o = vec![];
        c.stdout.take().unwrap().read_to_end(&mut o).unwrap();
        let _ = t.join();
        assert!(c.wait().unwrap().success(), "{args:?}");
        o
    };
    let kit = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit");
    let takes = ["NIKON Z f/DSC_2101.MOV", "SONY ILCE-7RM5/C0011.MP4", "DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4", "HD/CLIP0001.MP4"];
    let size = format!("{W}x{H}");
    for take in takes {
        let file = kit.join(take);
        const N: usize = 56;
        let raw = run(&["-i", file.to_str().unwrap(), "-frames:v", &N.to_string(), "-vf", &format!("scale={W}:{H}:flags=area"), "-f", "rawvideo", "-pix_fmt", "rgb48le", "-"], vec![]);
        let pic = |b: &[u8], i: usize| {
            let b = &b[i * W * H * 6..(i + 1) * W * H * 6];
            Pic { w: W, h: H, px: b.as_chunks::<6>().0.iter().map(|p| [0, 1, 2].map(|k| u16::from_le_bytes([p[2 * k], p[2 * k + 1]]) as f32 / 65535.0)).map(|c| [c[0], c[1], c[2], 1.0]).collect() }
        };
        let clean: Vec<Pic> = (0..N).map(|i| pic(&raw, i)).collect();
        for (name, s) in [("ISO 800", 0.006f32), ("ISO 6400", 0.018), ("ISO 51200", 0.045)] {
            // (more in the shadows; every pixel's is smeared a little by how colour is made of the sensor's)
            let bytes: Vec<u8> = clean
                .iter()
                .enumerate()
                .flat_map(|(t, p)| {
                    let n = |x: i32, y: i32, k: u32| gauss(x, y, t as u32 * 7 + k);
                    let q = Pic::from_fn(W, H, |_, _, i, j| {
                        let c = p.at(i as usize, j as usize);
                        let k = s * (1.4 - 0.8 * luma(c)).max(0.5);
                        let one = |m: u32| 0.6 * n(i, j, m) + 0.2 * (n(i + 1, j, m) + n(i - 1, j, m) + n(i, j + 1, m) + n(i, j - 1, m));
                        [c[0] + k * 1.4 * one(0), c[1] + k * one(1), c[2] + k * 1.5 * one(2), 1.0]
                    });
                    q.px.into_iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16)).flat_map(u16::to_le_bytes).collect::<Vec<u8>>()
                })
                .collect();
            let coded = run(&["-f", "rawvideo", "-pix_fmt", "rgb48le", "-s", &size, "-r", "25", "-i", "-", "-c:v", "libx265", "-preset", "fast", "-x265-params", "log-level=error:pools=4:keyint=25", "-threads", "4", "-pix_fmt", "yuv420p10le", "-b:v", "14M", "-maxrate", "14M", "-bufsize", "14M", "-f", "hevc", "-"], bytes);
            let back = run(&["-f", "hevc", "-i", "-", "-f", "rawvideo", "-pix_fmt", "rgb48le", "-"], coded);
            let fs: Vec<FrameRef> = (0..N).map(|i| frame_idx(&pic(&back, i), i as i64)).collect();
            let of = |v: &serde_json::Value, at: usize| graded(&fs, v.clone(), at as i64).0;
            let d = |v: serde_json::Value| [10usize, 23, 37].map(|t| psnr(&of(&v, t), &clean[t])).iter().sum::<f64>() / 3.0;
            let was = d(json!({}));
            let both = [30, 60, 100].map(|k| d(json!({"nr_ml": k}))).into_iter().fold(0.0, f64::max);
            // the evenest of 12 x 12 places, and how much its mean goes up and down over 50 frames
            let spot = (0..(W / 48 - 2) * (H / 48 - 2)).map(|i| ((i % (W / 48 - 2) + 1) * 48, (i / (W / 48 - 2) + 1) * 48)).min_by(|a, b| { let v = |p: &(usize, usize)| { let c = clean[0].crop(p.0, p.1, 12, 12); let m = c.mean(); c.px.iter().map(|x| (x[1] - m[1]).powi(2)).sum::<f32>() }; v(a).total_cmp(&v(b)) }).unwrap();
            let calm = |v: serde_json::Value| { let l: Vec<f64> = (3..53).map(|t| of(&v, t).crop(spot.0, spot.1, 12, 12).mean()[1] as f64 - clean[t].crop(spot.0, spot.1, 12, 12).mean()[1] as f64).collect(); let m = l.iter().sum::<f64>() / 50.0; (l.iter().map(|x| (x - m).powi(2)).sum::<f64>() / 50.0).sqrt() * 1023.0 };
            println!("{take} {name}: {was:.2} dB; both {both:.2} ({:+.2}), the network {:.2} ({:+.2}); an even place goes up and down by {:.2} codes of 10 bits, with both {:.2}, with the network {:.2}", both - was, d(json!({"nr_net": 100})), d(json!({"nr_net": 100})) - was, calm(json!({})), calm(json!({"nr_ml": 100})), calm(json!({"nr_net": 100})));
        }
    }
}
/// What the processors take, with the drawing around them: the best of five, the load beside it.
#[test]
#[ignore = "a measurement: tools/perf/quiet"]
fn what_it_costs() {
    let load = || std::process::Command::new("sysctl").args(["-n", "vm.loadavg"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    println!("load {}", load());
    for (w, h) in [(1920usize, 1080usize), (3840, 2160)] {
        let px = 1.0 / h as f32;
        let pic = |t: f32| Pic::from_fn(w, h, |x, y, _, _| { let c = vista(x * 0.9 + 0.1 - 0.01 * t, y * 0.95, px); [c[0], c[1], c[2], 1.0] });
        let ps: Vec<Pic> = (0..3).map(|i| pic(i as f32)).collect();
        let time = |mode: RetimeMode| {
            (0..6)
                .map(|_| {
                    let fs: Vec<FrameRef> = ps.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect();
                    let t = std::time::Instant::now();
                    retimed(&fs, mode, &opts(w as u32, h as u32));
                    t.elapsed().as_secs_f64() * 1e3
                })
                .skip(1)
                .fold(f64::MAX, f64::min)
        };
        let (n, f, m) = (time(RetimeMode::Nearest), time(RetimeMode::OpticalFlow), time(RetimeMode::Ml));
        println!("{w} x {h}: nearest {n:.0} ms, optical flow {f:.0}, machine learning {m:.0}");
    }
    let small = smaller(&scene(Scene::Vista, 1920, 1080), 1, 0.0);
    for by in ["own", "system"] {
        for k in [2usize, 4] {
            let t = (0..6)
                .map(|_| {
                    let t = std::time::Instant::now();
                    shown(&small, k, |c| upscale(c, k, by, 50.0, 0.0), &o2(&small, k));
                    t.elapsed().as_secs_f64() * 1e3
                })
                .skip(1)
                .fold(f64::MAX, f64::min);
            let plain = { let t = std::time::Instant::now(); shown(&small, k, |_| {}, &o2(&small, k)); t.elapsed().as_secs_f64() * 1e3 };
            println!("1920 x 1080 times {k}, {by}: {t:.0} ms (as it is {plain:.0})")
        }
    }
    let fs: Vec<FrameRef> = (0..7).map(|i| frame_idx(&noisy(&fixtures()[0].1(i as f32), i as u32, 0.03), i as i64)).collect();
    for v in [serde_json::json!({}), serde_json::json!({"nr_ml": 100}), serde_json::json!({"nr_frames": 2, "nr_t_luma": 65, "nr_t_chroma": 65, "nr_luma": 45, "nr_chroma": 45})] {
        let t = (0..6).map(|_| { let t = std::time::Instant::now(); graded(&fs, v.clone(), 3); t.elapsed().as_secs_f64() * 1e3 }).skip(1).fold(f64::MAX, f64::min);
        println!("noise {v}, 1280 x 720: {t:.0} ms")
    }
    println!("load {}", load());
}
