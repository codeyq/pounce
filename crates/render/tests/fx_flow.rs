//! Retiming: frame blending in linear light, optical-flow interpolation against ground truth, temporal noise reduction.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

/// Panning landscape with a textured, rotating disc moving against it and a thin bar; `t` in frames. Lengths in fractions of the height.
fn moving(x: f32, y: f32, t: f32, px: f32) -> V3 {
    let mut c = vista(x * 0.9 + 0.1 + 0.011 * t, y * 0.95 + 0.02 + 0.003 * t, px);
    let (cx, cy) = (0.75 - 0.020 * t, 0.5 + 0.008 * t);
    let (dx, dy) = (x - cx, y - cy);
    let r = dx.hypot(dy);
    let a = 0.03 * t;
    let (u, v) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
    let m = ((0.17 - r) / px + 0.5).clamp(0.0, 1.0);
    let tex = 0.3 + 0.6 * fbm(u * 24.0 + 3.0, v * 24.0, 5, 5);
    c = mix3(c, [tex, tex * 0.6, 0.25 * tex + 0.1], m);
    let bx = 1.3 + 0.014 * t;
    let bar = ((0.012 - (x - bx).abs()) / px + 0.5).clamp(0.0, 1.0) * ((0.3 - (y - 0.5).abs()) / px + 0.5).clamp(0.0, 1.0);
    mix3(c, [0.9, 0.88, 0.2], bar)
}
fn pic(w: usize, h: usize, t: f32) -> Pic {
    let px = 1.0 / h as f32;
    Pic::from_fn(w, h, |x, y, _, _| {
        let c = moving(x, y, t, px);
        [c[0], c[1], c[2], 1.0]
    })
}
/// Clip at `speed` on a timeline of the same rate; frames come from `f(index)`.
fn retimed(w: u32, h: u32, mode: RetimeMode, speed: f64) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::new(w, h);
    s.clip.retime = mode;
    s.clip.speed = speed;
    s.build()
}
fn lookup(frames: Vec<FrameRef>, rate: FrameRate) -> impl Fn(&Need) -> Option<FrameRef> {
    move |n: &Need| frames.get(rate.to_frame(n.about()).max(0) as usize).cloned()
}

#[test]
fn blend_mixes_light() {
    let (w, h) = (64u32, 64u32);
    let solid = |v: f32, i: i64| frame_idx(&Pic::from_fn(64, 64, |_, _, _, _| [v, v, v, 1.0]), i);
    let fs = vec![solid(0.2, 0), solid(0.8, 1), solid(0.8, 2)];
    let (p, s) = retimed(w, h, RetimeMode::Blend, 0.5);
    let img = render_at(&p, &s, s.rate.from_frame(1), &opts(w, h), &lookup(fs, s.rate));
    let want = (0.5 * 0.2f32.powf(2.4) + 0.5 * 0.8f32.powf(2.4)).powf(1.0 / 2.4);
    let got = img.at(32, 32)[0];
    assert!((got - want).abs() < 0.003, "{got} {want}");
}
#[test]
fn optical_flow_interpolation() {
    let (w, h) = (1280usize, 720usize);
    let pics: Vec<Pic> = (0..3).map(|i| pic(w, h, i as f32)).collect();
    let fs: Vec<FrameRef> = pics.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect();
    let mut sheet = Sheet::new(3, 620, 349);
    for (speed, frame, tau) in [(0.5, 1, 0.5f32), (0.25, 1, 0.25), (0.25, 3, 0.75)] {
        let truth = pic(w, h, tau);
        for mode in [RetimeMode::Nearest, RetimeMode::Blend, RetimeMode::OpticalFlow] {
            let (p, s) = retimed(w as u32, h as u32, mode, speed);
            for q in [Quality::Normal, Quality::High] {
                let plan = Plan::build(&p, &s, s.rate.from_frame(frame), &RenderOpts { quality: q, ..RenderOpts::new(w as u32, h as u32) });
                let fr = lookup(fs.clone(), s.rate);
                let img = render_plan(&plan, &fr);
                let d = psnr(&img, &truth);
                println!("{mode:?} {q:?} at {tau}: {d:.2} dB, {:.2} ms", gpu_ms(&plan, &fr, 10));
                if q == Quality::High {
                    sheet.add(format!("{mode:?} t={tau} {d:.1}dB"), &img)
                }
                if mode == RetimeMode::OpticalFlow {
                    assert!(d > 31.0, "{q:?} {tau}: {d}")
                }
            }
        }
    }
    sheet.add("truth 0.75", &pic(w, h, 0.75));
    println!("{}", sheet.save("flow").display());
    // crop around the occlusion
    let (p, s) = retimed(w as u32, h as u32, RetimeMode::OpticalFlow, 0.5);
    let img = render_at(&p, &s, s.rate.from_frame(1), &opts(w as u32, h as u32), &lookup(fs, s.rate));
    let mut sheet = Sheet::new(2, 760, 460);
    for (x, y) in [(320, 200), (520, 170)] {
        sheet.add_raw("flow", &img.crop(x, y, 760, 460));
        sheet.add_raw("truth", &pic(w, h, 0.5).crop(x, y, 760, 460));
    }
    sheet.save("flow_crop");
}

/// Played backwards at half speed the pictures between the frames are those of the moments between them.
#[test]
fn reversed_slow_motion_moves_backwards() {
    let (w, h) = (640usize, 360usize);
    let fs: Vec<FrameRef> = (0..8).map(|i| frame_idx(&pic(w, h, i as f32), i as i64)).collect();
    let mut s = Setup::new(w as u32, h as u32);
    (s.clip.retime, s.clip.speed, s.clip.reverse, s.clip.dur) = (RetimeMode::OpticalFlow, 0.5, true, s.rate.from_frame(16));
    let (p, sq) = s.build();
    for k in [2i64, 3, 6, 7] {
        let img = render_at(&p, &sq, sq.rate.from_frame(k), &opts(w as u32, h as u32), &lookup(fs.clone(), sq.rate));
        // frame 7 at the first moment, then half a frame back for every frame
        let at = 7.0 - k as f32 * 0.5;
        let (d, wrong) = (psnr(&img, &pic(w, h, at)), psnr(&img, &pic(w, h, at + 1.0)).max(psnr(&img, &pic(w, h, at - 1.0))));
        println!("reversed frame {k}: {d:.1} dB at {at}, neighbours {wrong:.1}");
        assert!(d > 31.0 && d > wrong + 4.0, "frame {k}: {d:.1} dB, {wrong:.1} a frame away");
    }
}
/// A lamp post three pixels wide crosses 40 pixels per frame in front of a slow pan: nothing of it may be torn to pieces.
#[test]
fn thin_fast_objects_do_not_tear() {
    let (w, h) = (1280usize, 720usize);
    let at = |t: f32| {
        Pic::from_fn(w, h, |x, y, i, _| {
            let c = vista(x * 0.9 + 0.1 + 0.004 * t, y * 0.95, 1.0 / h as f32);
            let m = (1.5 - (i as f32 + 0.5 - 600.0 - 40.0 * t).abs() + 0.5).clamp(0.0, 1.0);
            let c = mix3(c, [0.05, 0.05, 0.06], m);
            [c[0], c[1], c[2], 1.0]
        })
    };
    let fs: Vec<FrameRef> = (0..3).map(|i| frame_idx(&at(i as f32), i as i64)).collect();
    let truth = at(0.5);
    let shot = |mode| {
        let (p, s) = retimed(w as u32, h as u32, mode, 0.5);
        render_at(&p, &s, s.rate.from_frame(1), &opts(w as u32, h as u32), &lookup(fs.clone(), s.rate))
    };
    let (blend, flow) = (shot(RetimeMode::Blend), shot(RetimeMode::OpticalFlow));
    let of = |p: &Pic| psnr(&p.crop(560, 60, 130, 600), &truth.crop(560, 60, 130, 600));
    // pieces: what changes from row to row where the truth does not
    let torn = |p: &Pic| {
        let mut n = 0;
        for y in 100..600 {
            for x in 570..680 {
                let jump = |q: &Pic| (q.at(x, y)[1] - q.at(x, y + 1)[1]).abs();
                n += (jump(p) > 0.06 + jump(&truth)) as i32
            }
        }
        n
    };
    println!("post: blend {:.1} dB, flow {:.1} dB, torn {} and {}", of(&blend), of(&flow), torn(&blend), torn(&flow));
    let mut sheet = Sheet::new(3, 260, 600);
    for (n, p) in [("truth", &truth), ("blend", &blend), ("flow", &flow)] {
        sheet.add(n, &p.crop(560, 100, 130, 300))
    }
    sheet.save("flow_post");
    assert!(of(&flow) > of(&blend) + 4.0 && torn(&flow) < 400, "{} {} {}", of(&flow), of(&blend), torn(&flow));
}
fn noisy(p: &Pic, seed: u32, s: f32) -> Pic {
    Pic::from_fn(p.w, p.h, |_, _, i, j| {
        let c = p.at(i as usize, j as usize);
        let n = gauss(i, j, seed) * s * 0.7;
        [0, 1, 2, 3].map(|k| if k == 3 { 1.0 } else { c[k] + n + gauss(i, j, seed * 7 + 100 + k as u32) * s * 0.75 })
    })
}
fn nr_grade(p: &mut Project, v: serde_json::Value) -> Grade {
    let mut n = Node { id: p.new_id(), ..Default::default() };
    for (k, v) in v.as_object().unwrap() {
        n.params.set_json(schemas::node(), k, v, None).unwrap()
    }
    Grade { output: n.id, nodes: vec![n], ..Default::default() }
}
#[test]
fn temporal_nr_reduces_noise_without_ghosts() {
    let (w, h) = (1280usize, 720usize);
    let clean: Vec<Pic> = (0..7).map(|i| pic(w, h, i as f32)).collect();
    let fs: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(&noisy(p, 11 + i as u32, 0.022), i as i64)).collect();
    let mut sheet = Sheet::new(3, 620, 400);
    let crop = |p: &Pic| p.crop(400, 240, 620, 400);
    let run = |v: serde_json::Value, q: Quality| {
        let mut s = Setup::new(w as u32, h as u32);
        s.p.color.defaults.mode = PipelineMode::Bypass;
        let g = nr_grade(&mut s.p, v);
        s.clip.grade = Some(Arc::new(g));
        let (p, s) = s.build();
        let plan = Plan::build(&p, &s, s.rate.from_frame(3), &RenderOpts { quality: q, ..RenderOpts::new(w as u32, h as u32) });
        let fr = lookup(fs.clone(), s.rate);
        (render_plan(&plan, &fr), gpu_ms(&plan, &fr, 8), plan.needs.len())
    };
    let (base, _, n) = run(json!({}), Quality::High);
    assert_eq!(n, 1);
    let d0 = psnr(&base, &clean[3]);
    sheet.add_raw(format!("noisy {d0:.1}"), &crop(&base));
    sheet.add_raw("clean", &crop(&clean[3]));
    for (v, want, needs) in [
        (json!({"nr_frames": 1, "nr_t_luma": 50, "nr_t_chroma": 50}), 2.8, 3),
        (json!({"nr_frames": 2, "nr_t_luma": 50, "nr_t_chroma": 50}), 4.0, 5),
        (json!({"nr_frames": 3, "nr_t_luma": 50, "nr_t_chroma": 50}), 4.6, 7),
        (json!({"nr_frames": 2, "nr_t_luma": 50, "nr_t_chroma": 50, "nr_motion": 0}), 1.5, 5),
        (json!({"nr_frames": 2, "nr_t_luma": 50, "nr_t_chroma": 50, "nr_motion": 100}), 4.0, 5),
        (json!({"nr_frames": 2, "nr_t_luma": 50, "nr_t_chroma": 50, "nr_luma": 25, "nr_chroma": 30, "nr_radius": 1}), 6.0, 5),
    ] {
        let (img, ms, n) = run(v.clone(), Quality::High);
        let d = psnr(&img, &clean[3]);
        println!("{v}: {d0:.2} -> {d:.2} dB, {ms:.2} ms, {n} frames");
        assert_eq!(n, needs);
        assert!(d - d0 > want, "{v}: gain {}", d - d0);
        // nothing may be dragged along: the worst 16x16 block error stays bounded
        let mut worst = 0.0f64;
        for by in 0..h / 16 {
            for bx in 0..w / 16 {
                worst = worst.max(mse(&img.crop(bx * 16, by * 16, 16, 16), &clean[3].crop(bx * 16, by * 16, 16, 16)))
            }
        }
        assert!(worst.sqrt() < 0.06, "{v}: ghost {}", worst.sqrt());
        sheet.add_raw(format!("{v} {d:.1}").replace("nr_", ""), &crop(&img));
    }
    println!("{}", sheet.save("nr_temporal").display());
}
