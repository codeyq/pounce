//! Node neighbourhood operations: correctness, resolution independence, graph splitting.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

fn node(p: &mut Project, v: serde_json::Value) -> Node {
    let mut n = Node { id: p.new_id(), ..Default::default() };
    for (k, v) in v.as_object().unwrap() {
        n.params.set_json(schemas::node(), k, v, None).unwrap()
    }
    n
}
/// Serial chain of correctors.
fn chain(p: &mut Project, list: &[serde_json::Value]) -> Grade {
    let mut g = Grade::default();
    for v in list {
        let mut n = node(p, v.clone());
        n.inputs = vec![g.output];
        g.output = n.id;
        g.nodes.push(n)
    }
    g
}
/// "bypass:" keeps node space = display code values, so that kernels can be checked on the picture itself.
fn build(w: u32, h: u32, space: &str, g: impl FnOnce(&mut Project) -> Grade) -> (ProjectRef, SequenceRef) {
    let bypass = space.strip_prefix("bypass:");
    let mut s = Setup::space(w, h, bypass.unwrap_or(space));
    if bypass.is_some() {
        s.p.color.defaults.mode = PipelineMode::Bypass
    }
    let g = g(&mut s.p);
    s.clip.grade = Some(Arc::new(g));
    s.build()
}
fn run(ps: &(ProjectRef, SequenceRef), f: &FrameRef, w: u32, h: u32) -> Pic {
    let f = f.clone();
    render_at(&ps.0, &ps.1, Time::ZERO, &opts(w, h), &move |_: &Need| Some(f.clone()))
}

#[test]
fn sheet_spatial() {
    let mut s = Sheet::new(3, 620, 349);
    let (w, h) = timeline();
    for (sc, v) in [
        (Scene::Portrait, json!({})),
        (Scene::Portrait, json!({"blur": 20})),
        (Scene::Portrait, json!({"sharpen": 150, "sharpen_radius": 1.5})),
        (Scene::Portrait, json!({"mid_detail": 80})),
        (Scene::Portrait, json!({"mid_detail": -80})),
        (Scene::Night, json!({"mist": 100})),
        (Scene::Vista, json!({"mist": 60})),
        (Scene::Vista, json!({"mid_detail": 60})),
        (Scene::Chart, json!({"sharpen": 200, "sharpen_radius": 2})),
    ] {
        let ps = build(w, h, "rec709", |p| chain(p, std::slice::from_ref(&v)));
        s.add(format!("{sc:?} {v}"), &run(&ps, &scene_frame(sc, w as usize, h as usize), w, h));
    }
    println!("{}", s.save("spatial").display());
}

/// The multi-pass graph must give what the fused single pass gives. A vanishing blur forces a node through images without changing pixels.
#[test]
fn staged_equals_fused() {
    let (w, h) = (640u32, 360u32);
    let f = scene_frame(Scene::Portrait, 640, 360);
    let ns = schemas::node();
    let make = |p: &mut Project, staged: bool| -> Grade {
        let tiny = if staged { 0.001 } else { 0.0 };
        let mut g = chain(
            p,
            &[json!({"exposure": 0.4, "saturation": 1.2}), json!({"gamma": [1.1, 1.0, 0.95, 1.0], "temp": 20}), json!({"contrast": 1.15})],
        );
        g.nodes[1].params.set_f(ns, "blur", tiny).unwrap();
        // qualifier + window limited node, parallel branch, layer mixer with a keyed branch and an external key
        let (a, b) = (g.nodes[0].id, g.nodes[2].id);
        let mut q = node(
            p,
            json!({"offset": [0.05, 0.0, -0.05, 0.02], "qual_on": true, "qual_mode": "luma", "qual_lum": [0.3, 1.0, 0.1, 0.0], "blur": tiny}),
        );
        q.inputs = vec![b];
        let mut win = Window { id: p.new_id(), kind: WindowType::Circle, ..Default::default() };
        win.params.set(schemas::window(), "size", [0.25, 0.35, 0., 0.], None).unwrap();
        q.windows.push(win);
        let mut k = node(p, json!({"lift": [0.0, 0.03, 0.0, 0.0], "sharpen": if staged { 1e-4 } else { 0.0 }}));
        (k.inputs, k.key_in) = (vec![a], q.id);
        let par = Node { id: p.new_id(), kind: NodeType::Parallel, inputs: vec![q.id, k.id], ..Default::default() };
        let mut lay = Node { id: p.new_id(), kind: NodeType::Layer, inputs: vec![par.id, q.id], ..Default::default() };
        lay.params.set_f(schemas::layer(), "opacity", 0.7).unwrap();
        g.output = lay.id;
        g.nodes.extend([q, k, par, lay]);
        g
    };
    for space in ["rec709", "slog3-sgamut3cine"] {
        let a = run(&build(w, h, space, |p| make(p, false)), &f, w, h);
        let b = run(&build(w, h, space, |p| make(p, true)), &f, w, h);
        // near black the display curve magnifies rounding, so the peak difference is judged in linear light
        let lin =
            a.px.iter()
                .zip(&b.px)
                .map(|(x, y)| (0..3).map(|c| (x[c].max(0.0).powf(2.4) - y[c].max(0.0).powf(2.4)).abs()).fold(0.0, f32::max))
                .fold(0.0, f32::max);
        assert!(psnr(&a, &b) > 58.0 && lin < 0.006, "{space}: {:.1} dB, peak {lin}", psnr(&a, &b));
    }
}
/// Layers with transforms, crop, alpha and opacity keep their coverage through the multi-pass path.
#[test]
fn staged_keeps_geometry_and_alpha() {
    let (w, h) = (640u32, 360u32);
    let cv = schemas::clip_video();
    let alpha = Pic::from_fn(640, 360, |x, y, _, _| {
        let a = smooth(0.30, 0.22, (x - 0.9).hypot(y - 0.5));
        [0.8 * a + 0.1, 0.4, 0.2, a]
    });
    for rgba in [false, true] {
        let f = if rgba { frame_rgba(&alpha) } else { scene_frame(Scene::Vista, 640, 360) };
        let render = |tiny: f32| {
            let mut s = Setup::new(w, h);
            s.clip.video.set(cv, "position", [40.0, -25.0, 0., 0.], None).unwrap();
            s.clip.video.set(cv, "zoom", [0.6, 0.7, 0., 0.], None).unwrap();
            s.clip.video.set_f(cv, "rotation", 12.0).unwrap();
            s.clip.video.set(cv, "crop", [30.0, 10.0, 20.0, 5.0], None).unwrap();
            s.clip.video.set_f(cv, "crop_soft", 12.0).unwrap();
            s.clip.video.set_f(cv, "opacity", 80.0).unwrap();
            let g = chain(&mut s.p, &[json!({"exposure": 0.3, "blur": tiny})]);
            s.clip.grade = Some(Arc::new(g));
            let (p, q) = s.build();
            let f = f.clone();
            render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, ..opts(w, h) }, &move |_: &Need| Some(f.clone()))
        };
        let (a, b) = (render(0.0), render(0.001));
        let d = max_diff(&a, &b);
        assert!(d < 0.02, "rgba {rgba}: {d}"); // straight-alpha sources are filtered premultiplied only in the staged path
        assert!(a.px.iter().any(|p| p[3] == 0.0) && a.px.iter().any(|p| p[3] > 0.7));
    }
}
#[test]
fn blur_preserves_mean_and_matches_gaussian() {
    let (w, h) = (960u32, 540u32);
    // a bright square on dark: the blurred edge must follow the Gaussian integral
    let src = Pic::from_fn(960, 540, |_, _, x, y| {
        if (300..660).contains(&x) && (120..420).contains(&y) { [0.8, 0.5, 0.3, 1.0] } else { [0.2, 0.2, 0.2, 1.0] }
    });
    let f = frame(&src);
    let base = run(&build(w, h, "bypass:rec709", |p| chain(p, &[json!({})])), &f, w, h);
    for radius in [0.8f32, 2.0, 5.0, 9.0, 18.0, 40.0] {
        let out = run(&build(w, h, "bypass:rec709", |p| chain(p, &[json!({"blur": radius})])), &f, w, h);
        let (a, b) = (base.mean(), out.mean());
        for c in 0..3 {
            assert!((a[c] - b[c]).abs() < 0.0015, "radius {radius}: mean {a:?} {b:?}")
        }
        // the derivative of the blurred edge is the kernel: its variance is sigma²
        let sigma = radius * 0.5;
        let (lo, hi) = ((300.0 - 5.0 * sigma - 4.0).max(0.0) as usize, (300.0 + 5.0 * sigma + 4.0).min(470.0) as usize);
        let (mut m0, mut m1, mut m2) = (0.0f64, 0.0f64, 0.0f64);
        for x in lo..hi {
            let d = (out.at(x + 1, 270)[0] - out.at(x, 270)[0]) as f64;
            let p = x as f64 + 1.0 - 300.0;
            m0 += d;
            m1 += d * p;
            m2 += d * p * p
        }
        let var = m2 / m0 - (m1 / m0).powi(2);
        assert!((var.sqrt() - sigma as f64).abs() < 0.03 + 0.02 * sigma as f64, "radius {radius}: sigma {} vs {sigma}", var.sqrt());
        assert!((m1 / m0).abs() < 0.02, "radius {radius}: shifted by {}", m1 / m0);
        if sigma < 2.0 {
            continue;
        } // below that the sampled-signal Gaussian legitimately differs from the continuous integral
        let phi = |x: f32| {
            let t = x / (sigma * std::f32::consts::SQRT_2);
            0.5 * (1.0 + erf(t))
        };
        for x in 250..350 {
            let want = 0.2 + 0.6 * (phi(x as f32 + 0.5 - 300.0) - phi(x as f32 + 0.5 - 660.0));
            let got = out.at(x, 270)[0];
            assert!((got - want).abs() < 0.012, "radius {radius} x {x}: {got} vs {want}");
        }
    }
}
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    if x >= 0.0 { y } else { -y }
}

#[test]
fn unsharp_on_a_step_edge() {
    let (w, h) = (640u32, 360u32);
    let src = Pic::from_fn(640, 360, |_, _, x, _| {
        let v = if x < 320 { 0.35 } else { 0.65 };
        [v, v, v, 1.0]
    });
    let f = frame(&src);
    let out = run(&build(w, h, "bypass:rec709", |p| chain(p, &[json!({"sharpen": 100, "sharpen_radius": 2})])), &f, w, h);
    let row: Vec<f32> = (0..640).map(|x| out.at(x, 180)[0]).collect();
    assert!(row[319] < 0.34 && row[320] > 0.66, "edge contrast must rise: {} {}", row[319], row[320]);
    // overshoot is bounded (halo limit) and the flat parts are untouched
    let (lo, hi) = row.iter().fold((1.0f32, 0.0f32), |a, v| (a.0.min(*v), a.1.max(*v)));
    assert!(lo > 0.35 - 0.12 && hi < 0.65 + 0.12, "halo {lo} {hi}");
    assert!((row[100] - 0.35).abs() < 0.002 && (row[540] - 0.65).abs() < 0.002);
    // luma-weighted: neutral stays neutral
    for x in 300..340 {
        let p = out.at(x, 180);
        assert!((p[0] - p[1]).abs() < 2e-3 && (p[1] - p[2]).abs() < 2e-3)
    }
}
/// Midtone detail is what a guided filter leaves over, scaled  9.4): the amplitude of a fine grating at four tones, up
/// and down, as the formula of the filter gives it; what is flat stays, and colour differences stay.
#[test]
fn midtone_detail_acts_on_middle_tones() {
    let (w, h) = (960u32, 540u32);
    const A: f32 = 0.01;
    const TONES: [f32; 4] = [0.06, 0.25, 0.5, 0.9];
    // four bands; in each the left half is flat
    let src = Pic::from_fn(960, 540, |_, _, x, y| {
        let t = TONES[(y / 135).min(3) as usize];
        let d = if x < 480 { 0.0 } else { A * (std::f32::consts::TAU * x as f32 / 6.0).sin() };
        [t + d + 0.02, t + d, t + d - 0.02, 1.0]
    });
    let f = frame(&src);
    let grating = |i: &Pic, band: usize, c: usize| {
        let (mut s, mut k, n) = (0.0f64, 0.0f64, 240);
        for x in 600..600 + n {
            let p = std::f64::consts::TAU * x as f64 / 6.0;
            let v = i.at(x, band * 135 + 67)[c] as f64;
            s += v * p.sin();
            k += v * p.cos()
        }
        2.0 / n as f64 * s.hypot(k)
    };
    let base = run(&build(w, h, "bypass:rec709", |p| chain(p, &[json!({})])), &f, w, h);
    for amount in [100.0f64, 50.0, -50.0, -100.0] {
        let out = run(&build(w, h, "bypass:rec709", |p| chain(p, &[json!({"mid_detail": amount})])), &f, w, h);
        for (band, tone) in TONES.iter().enumerate() {
            let was = grating(&base, band, 1);
            let step = |a: f64, b: f64| {
                let t = ((*tone as f64 - a) / (b - a)).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let weight = step(0.0, 0.18) * (1.0 - step(0.72, 1.0));
            // what the base layers (edges from 0.035 and from 0.06) keep of a grating of this size
            let kept = |eps: f64| (was * was / 2.0) / (was * was / 2.0 + eps * eps);
            let d = was * (1.0 - 0.5 * (kept(0.035) + kept(0.06)));
            let k = if amount > 0.0 {
                // strong detail gains less: 1.6 sin² / (1 + 6 d |sin|), averaged over a period
                let n = 1000;
                (0..n)
                    .map(|i| (std::f64::consts::PI * (i as f64 + 0.5) / n as f64).sin())
                    .map(|s| 2.0 * s * s * 1.6 / (1.0 + 6.0 * d * s))
                    .sum::<f64>()
                    / n as f64
            } else {
                0.85
            };
            let want = was + d * k * amount / 100.0 * weight;
            let got = grating(&out, band, 1);
            assert!((got - want).abs() < 0.08 * was, "{amount} at {tone}: {was:.5} becomes {got:.5}, the formula gives {want:.5}");
            let flat = (out.at(100, band * 135 + 67), base.at(100, band * 135 + 67));
            assert!((0..3).all(|c| (flat.0[c] - flat.1[c]).abs() < 1e-3), "{amount} at {tone}: flat {flat:?}");
            let (p, q) = (out.at(700, band * 135 + 67), base.at(700, band * 135 + 67));
            assert!((0..2).all(|c| (p[c] - p[c + 1] - (q[c] - q[c + 1])).abs() < 1e-3), "{amount} at {tone}: colour {p:?} {q:?}");
        }
    }
}
/// Each channel of a blur, a sharpening and a mist has its own share; 0 leaves the channel as it is, 1 for all is what there was before.
#[test]
fn detail_per_channel() {
    let (w, h) = (960u32, 540u32);
    let src = Pic::from_fn(960, 540, |_, _, x, y| {
        if (300..660).contains(&x) && (120..420).contains(&y) { [0.8, 0.7, 0.6, 1.0] } else { [0.2, 0.3, 0.2, 1.0] }
    });
    let f = frame(&src);
    let of = |v: serde_json::Value| run(&build(w, h, "bypass:rec709", |p| chain(p, &[v])), &f, w, h);
    let base = of(json!({}));
    // what one channel's edge is blurred by: the spread of its derivative
    let sigma = |i: &Pic, c: usize| {
        let (mut m0, mut m1, mut m2) = (0.0f64, 0.0f64, 0.0f64);
        for x in 250..350 {
            let d = (i.at(x + 1, 270)[c] - i.at(x, 270)[c]) as f64;
            let p = x as f64 + 1.0 - 300.0;
            (m0, m1, m2) = (m0 + d, m1 + d * p, m2 + d * p * p)
        }
        (m2 / m0 - (m1 / m0).powi(2)).max(0.0).sqrt()
    };
    let own = sigma(&base, 1);
    let b = of(json!({"blur": 16, "blur_rgb": [0.25, 1.0, 0.0]}));
    for (c, share) in [(0, 0.25), (1, 1.0), (2, 0.0)] {
        let want = (own * own + (16.0 * 0.5 * share) * (16.0 * 0.5 * share)).sqrt();
        assert!((sigma(&b, c) - want).abs() < 0.06 + 0.02 * want, "blur of channel {c}: {} instead of {want}", sigma(&b, c));
    }
    let whole = of(json!({"blur": 16}));
    for x in 200..400 {
        assert!((b.at(x, 270)[1] - whole.at(x, 270)[1]).abs() < 2e-3 && (b.at(x, 270)[2] - base.at(x, 270)[2]).abs() < 2e-3, "{x}");
    }
    // sharpening: the detail of the luma, by shares; mist: the light that is scattered, by shares
    for (id, v, rgb) in
        [("sharpen", json!({"sharpen": 120, "sharpen_radius": 3}), "sharpen_rgb"), ("mist", json!({"mist": 80}), "mist_rgb")]
    {
        let one = of(v.clone());
        let mut parted = v.clone();
        parted[rgb] = json!([0.0, 1.0, 0.5]);
        let p = of(parted);
        let light = |v: f32| if id == "mist" { (v.max(0.0) as f64).powf(2.4) } else { v as f64 };
        let (mut most, mut n) = ([0.0f64; 3], 0);
        for y in (60..480).step_by(7) {
            for x in (200..760).step_by(3) {
                let [a, o, q] = [&base, &one, &p].map(|i| i.at(x, y));
                for (c, share) in [0.0, 1.0, 0.5].into_iter().enumerate() {
                    let (d1, d) = (light(o[c]) - light(a[c]), light(q[c]) - light(a[c]));
                    most[c] = most[c].max(d1.abs());
                    assert!((d - d1 * share).abs() < 2.5e-3, "{id} at {x} {y} channel {c}: {d:.5} of {d1:.5}");
                }
                n += 1
            }
        }
        assert!(n > 1000 && most.iter().all(|m| *m > 0.02), "{id} does something in every channel: {most:?}");
    }
    // the values that a node has without being asked are those before there were shares and a threshold
    for (a, b) in [
        (json!({"blur": 9}), json!({"blur": 9, "blur_rgb": [1, 1, 1]})),
        (json!({"sharpen": 80}), json!({"sharpen": 80, "sharpen_rgb": [1, 1, 1], "sharpen_coring": 0.35})),
        (json!({"mist": 50}), json!({"mist": 50, "mist_rgb": [1, 1, 1]})),
        (json!({}), json!({"blur": 9, "blur_rgb": [0, 0, 0], "sharpen": 90, "sharpen_rgb": [0, 0, 0], "mist": 90, "mist_rgb": [0, 0, 0]})),
    ] {
        let d = max_diff(&of(a.clone()), &of(b.clone()));
        assert!(d < 1e-4, "{a} and {b}: {d}");
    }
}
/// Coring: detail below the threshold stays as it is, detail well above it is sharpened as without. Three gratings of one size, one after the other.
#[test]
fn coring_leaves_small_detail_alone() {
    let (w, h) = (960u32, 540u32);
    const AMPLITUDE: [f32; 3] = [0.002, 0.008, 0.06];
    let src = Pic::from_fn(960, 540, |_, _, x, y| {
        let v = 0.45 + AMPLITUDE[(y / 180).min(2) as usize] * (std::f32::consts::TAU * x as f32 / 8.0).sin();
        [v, v, v, 1.0]
    });
    let f = frame(&src);
    let of = |v: serde_json::Value| run(&build(w, h, "bypass:rec709", |p| chain(p, &[v])), &f, w, h);
    let grating = |i: &Pic, band: usize| {
        let (mut s, mut k) = (0.0f64, 0.0f64);
        for x in 200..600 {
            let p = std::f64::consts::TAU * x as f64 / 8.0;
            let v = i.at(x, band * 180 + 90)[1] as f64;
            (s, k) = (s + v * p.sin(), k + v * p.cos())
        }
        s.hypot(k) / 200.0
    };
    let base = of(json!({}));
    // unsharp mask of sigma 2 px on a grating of 8 px: 1 + amount (1 - e^(-2 pi² 2²/8²))
    let gain = 1.0 + 0.1 * (1.0 - (-2.0 * std::f64::consts::PI.powi(2) * 4.0 / 64.0).exp());
    for (coring, sharpened) in [(0.0, [true, true, true]), (2.0, [false, false, true]), (15.0, [false, false, false])] {
        let i = of(json!({"sharpen": 10, "sharpen_radius": 2, "sharpen_coring": coring}));
        for (band, want) in sharpened.into_iter().enumerate() {
            let g = grating(&i, band) / grating(&base, band);
            let k = (g - 1.0) / (gain - 1.0);
            assert!(
                if want { (0.8..1.2).contains(&k) } else { k < 0.35 },
                "coring {coring}, amplitude {}: {g:.4}, without coring {gain:.4}",
                AMPLITUDE[band]
            );
        }
    }
}
/// A node's window limits its blur; outside the window the picture is untouched.
#[test]
fn key_limits_blur_and_key_blur_softens_it() {
    let (w, h) = (640u32, 360u32);
    let f = scene_frame(Scene::Chart, 640, 360);
    let base = run(&build(w, h, "rec709", |p| chain(p, &[json!({})])), &f, w, h);
    let win = |p: &mut Project, v: serde_json::Value| {
        let mut g = chain(p, &[v]);
        let mut x = Window { id: p.new_id(), kind: WindowType::Linear, ..Default::default() };
        x.params.set(schemas::window(), "size", [0.2, 0.3, 0., 0.], None).unwrap();
        x.params.set(schemas::window(), "softness", [0.0; 4], None).unwrap();
        g.nodes[0].windows.push(x);
        g
    };
    let hard = run(&build(w, h, "rec709", |p| win(p, json!({"blur": 12}))), &f, w, h);
    assert!((hard.at(40, 300)[0] - base.at(40, 300)[0]).abs() < 1e-3, "outside the window");
    assert!(
        (hard.at(320, 180)[0] - base.at(320, 180)[0]).abs() > 0.0
            || psnr(&hard.crop(220, 100, 200, 160), &base.crop(220, 100, 200, 160)) < 40.0
    );
    // exposure through a hard window: key blur turns the step into a ramp
    let edge = |kb: f32| {
        let i = run(
            &build(w, h, "rec709", |p| win(p, json!({"offset": [0.0, 0.0, 0.0, 0.2], "key_blur": kb}))),
            &scene_frame(Scene::Flat, 640, 360),
            w,
            h,
        );
        (0..640).map(|x| i.at(x, 180)[0]).collect::<Vec<_>>()
    };
    let (a, b) = (edge(0.0), edge(40.0));
    let steep = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(steep(&a) > 0.1 && steep(&b) < 0.02, "{} {}", steep(&a), steep(&b));
}
/// Qualifier clean-up runs on the matte: blur softens it, clean black removes faint selections.
#[test]
fn qualifier_matte_tools() {
    let (w, h) = (640u32, 360u32);
    let f = scene_frame(Scene::Noisy, 640, 360);
    let q = |x: serde_json::Value| {
        let mut v = json!({"offset": [0.0, 0.0, 0.0, 0.3], "qual_on": true, "qual_mode": "hsl", "qual_hue": [0.05, 0.12, 0.05], "qual_sat": [0.2, 1.0, 0.1, 0.0], "qual_lum": [0.3, 1.0, 0.1, 0.0]});
        for (k, x) in x.as_object().unwrap() {
            v[k] = x.clone()
        }
        run(&build(w, h, "rec709", |p| chain(p, &[v])), &f, w, h)
    };
    let base = run(&build(w, h, "rec709", |p| chain(p, &[json!({})])), &f, w, h);
    let rough = |i: &Pic| {
        let mut s = 0.0;
        for y in 100..250 {
            for x in 250..390 {
                let d = |x: usize| i.at(x, y)[1] - base.at(x, y)[1];
                s += (d(x + 1) - d(x)).abs() as f64
            }
        }
        s
    };
    let (raw, den, blr) = (q(json!({})), q(json!({"qual_clean": [60, 0, 1, 0]})), q(json!({"qual_clean": [0, 0, 1, 20]})));
    assert!(rough(&den) < rough(&raw) * 0.6, "{} {}", rough(&den), rough(&raw));
    assert!(rough(&blr) < rough(&raw) * 0.6);
}
/// A half-size preview against the full picture reduced to half size (1080p against 4K with POUNCE_FULL).
#[test]
fn resolution_independence() {
    let (w, h) = timeline();
    for (sc, v) in [
        (Scene::Portrait, json!({"blur": 20})),
        (Scene::Portrait, json!({"blur": 3})),
        (Scene::Vista, json!({"sharpen": 100, "sharpen_radius": 3})),
        (Scene::Portrait, json!({"mid_detail": 60})),
        (Scene::Vista, json!({"mid_detail": -60})),
        (Scene::Night, json!({"mist": 80})),
        (
            Scene::Portrait,
            json!({"key_blur": 60, "qual_on": true, "qual_mode": "luma", "qual_lum": [0.4, 1.0, 0.1, 0.0], "offset": [0.1, 0.0, 0.0, 0.0]}),
        ),
    ] {
        let ps = build(w, h, "rec709", |p| chain(p, std::slice::from_ref(&v)));
        let f = scene_frame(sc, w as usize, h as usize);
        let (a, b) = (run(&ps, &f, w, h), run(&ps, &f, w / 2, h / 2));
        let want = a.resampled(w as usize / 2, h as usize / 2);
        let (d, moved) = (psnr(&want, &b), displacement(&want, &b));
        println!("{v}: {d:.1} dB, moved {moved:.3?}");
        assert!(moved.0.hypot(moved.1) < 0.1, "{v}: {moved:?}");
        assert!(d > 38.0, "{v}: {d:.1} dB");
        assert!(a.finite() && b.finite());
    }
}
/// Contact sheet: mist at three sizes, full size reduced by the independent reference against half size, and the same without mist as a control.
#[test]
#[ignore]
fn sheet_mist() {
    let mut s = Sheet::new(4, 620, 349);
    for (w, h) in [(1280u32, 720u32), (1920, 1080), (3840, 2160)] {
        for v in [json!({}), json!({"mist": 80})] {
            let ps = build(w, h, "rec709", |p| chain(p, std::slice::from_ref(&v)));
            let f = scene_frame(Scene::Night, w as usize, h as usize);
            let (pw, ph) = (w as usize / 2, h as usize / 2);
            let (a, b) = (run(&ps, &f, w, h).resampled(pw, ph), run(&ps, &f, w / 2, h / 2));
            let diff = Pic::from_fn(pw, ph, |_, _, i, j| {
                let (p, q) = (a.at(i as usize, j as usize), b.at(i as usize, j as usize));
                [0, 1, 2, 3].map(|k| if k == 3 { 1.0 } else { 0.5 + 8.0 * (q[k].clamp(0.0, 1.0) - p[k].clamp(0.0, 1.0)) })
            });
            let name = format!("{w}x{h} {v} {:.1} dB", psnr(&a, &b));
            println!("SHEET {name}");
            s.add(format!("{name}: full, reduced"), &a);
            s.add("half size", &b);
            s.add("half - full, x8", &diff);
            // pixels of the busiest corner, not reduced
            s.add("crop of half", &b.crop(pw / 5, ph * 3 / 10, 620.min(pw), 349.min(ph)));
        }
    }
    println!("{}", s.save("mist").display());
}
/// Extreme values and tiny sizes never produce NaN or panic.
#[test]
fn extremes() {
    for (w, h) in [(16u32, 16u32), (33, 17), (255, 143)] {
        let f = frame(&Pic::from_fn(w as usize, h as usize, |x, y, i, j| {
            let v = if (i + j) % 7 == 0 { 1.05 } else { (x * 3.0).sin() * y };
            [v, v * 0.5, -0.05, 1.0]
        }));
        for v in [
            json!({"blur": 200}),
            json!({"sharpen": 400, "sharpen_radius": 20}),
            json!({"mist": 100}),
            json!({"mid_detail": 100}),
            json!({"mid_detail": -100}),
            json!({"blur": 200, "sharpen": 400, "mist": 100, "mid_detail": 100, "key_blur": 200, "qual_on": true, "qual_clean": [100, 0.9, 1.0, 100], "qual_inout": -1.0}),
        ] {
            for space in ["rec709", "slog3-sgamut3cine", "pq"] {
                assert!(run(&build(w, h, space, |p| chain(p, std::slice::from_ref(&v))), &f, w, h).finite(), "{w}x{h} {v} {space}")
            }
        }
    }
}
/// Mist against its kernel (color-detail): a share of the light of a pixel, half of the amount, is scattered by four Gaussians of 0.25, 0.7, 2 and 5.5 % of
/// the height that weigh 30, 30, 24 and 16 %; what is left of it stays. Of an edge that is the edge and four error integrals, in light.
#[test]
fn mist_is_its_kernel() {
    // normal distribution, by its series
    fn phi(x: f64) -> f64 {
        if x.abs() > 7.0 {
            return (x > 0.0) as u8 as f64;
        }
        let (mut t, mut s, mut k) = (x, x, 0.0);
        while t.abs() > 1e-12 {
            k += 1.0;
            t *= x * x / (2.0 * k + 1.0);
            s += t
        }
        0.5 + s * (-x * x / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
    }
    let (w, h) = (960u32, 540u32);
    let (lo, hi) = ([0.25f32, 0.3, 0.2], [0.85f32, 0.75, 0.6]);
    for across in [true, false] {
        let src = Pic::from_fn(w as usize, h as usize, |_, _, x, y| {
            let c = if (if across { x >= 480 } else { y >= 270 }) { hi } else { lo };
            [c[0], c[1], c[2], 1.0]
        });
        let f = frame(&src);
        for amount in [30.0, 100.0] {
            let got = run(&build(w, h, "bypass:rec709", |p| chain(p, &[json!({"mist": amount})])), &f, w, h);
            let light = |v: f32| (v as f64).powf(2.4);
            let (mut worst, mut seen) = (0.0f64, 0.0f64);
            for i in -150i32..150 {
                let d = i as f64 + 0.5;
                for c in 0..3 {
                    let (x, y) = if across { ((480 + i) as usize, 270) } else { (480, (270 + i) as usize) };
                    let a = amount / 100.0 * 0.5;
                    let halo: f64 = [(0.0025, 0.30), (0.007, 0.30), (0.02, 0.24), (0.055, 0.16)].iter().map(|(k, share)| share * phi(d / (k * h as f64))).sum();
                    let edge = (d > 0.0) as u8 as f64;
                    let share = (1.0 - a) * edge + a * halo;
                    let want = (light(lo[c]) + (light(hi[c]) - light(lo[c])) * share).powf(1.0 / 2.4);
                    let bare = if d > 0.0 { hi[c] } else { lo[c] } as f64;
                    seen = seen.max((want - bare).abs());
                    // beside the edge the halo of half the size is interpolated
                    let tol = if d.abs() < 6.0 { 0.012 } else { 0.004 };
                    let e = (got.at(x, y)[c] as f64 - want).abs();
                    assert!(e < tol, "mist {amount}, channel {c}, {d} px from the edge: {} instead of {want}", got.at(x, y)[c]);
                    worst = worst.max(e)
                }
            }
            println!("mist {amount}: {:.2} levels off at most, of {:.1}", worst * 255.0, seen * 255.0);
            assert!(seen > 0.03);
        }
    }
}
