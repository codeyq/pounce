//! clip-retime-process: the picture between two frames, against the truth: nearest is one of the frames, blend their mean in light, optical flow the
//! moment between; how far something may move and how finely motion is estimated are a person's choice.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;

const W: usize = 1280;
const H: usize = 720;

/// The picture halfway between frames 0 and 1.
fn between(frames: &[FrameRef], mode: RetimeMode, flow: Flow) -> Pic {
    let mut s = Setup::new(W as u32, H as u32);
    (s.clip.retime, s.clip.speed, s.clip.flow) = (mode, 0.5, flow);
    let (p, s) = s.build();
    let rate = s.rate;
    let look = |n: &Need| frames.get(rate.to_frame(n.about()).max(0) as usize).cloned();
    render_at(&p, &s, rate.from_frame(1), &opts(W as u32, H as u32), &look)
}
/// A chart that moves by (dx, dy) pixels a frame: texture, discs of many sizes and colours, slanted bars, lines of two pixels. Nothing in it repeats.
fn chart_at(dx: f32, dy: f32, t: f32) -> Pic {
    let px = 1.0 / H as f32;
    Pic::from_fn(W, H, |x, y, _, _| {
        let (x, y) = (x - dx * px * t, y - dy * px * t);
        let g = 0.25 + 0.4 * fbm(x * 14.0 + 40.0, y * 14.0 + 40.0, 5, 9);
        let mut c = [g, g * 0.95, g * 0.9];
        let cover = |d: f32| (d / px + 0.5).clamp(0.0, 1.0);
        for k in 0..40u32 {
            let (cx, cy) = (0.1 + (k % 8) as f32 * 0.22 + 0.03 * ((k * 7) % 5) as f32, 0.1 + (k / 8) as f32 * 0.2 + 0.02 * ((k * 3) % 7) as f32);
            let r = 0.012 + 0.0017 * ((k * 11) % 19) as f32;
            let col = [0.15 + 0.1 * (k % 7) as f32, 0.2 + 0.13 * (k % 5) as f32, 0.9 - 0.08 * (k % 9) as f32];
            c = mix3(c, col, cover(r - (x - cx).hypot(y - cy)));
        }
        for k in 0..5 {
            let a = 0.2 + 0.37 * k as f32;
            let d = ((x - 0.3 - 0.28 * k as f32) * a.cos() + (y - 0.5) * a.sin()).abs();
            c = mix3(c, [0.95 - 0.15 * k as f32; 3], cover(0.0016 * (1 + k) as f32 - d));
        }
        [c[0], c[1], c[2], 1.0]
    })
}
fn frames(f: impl Fn(f32) -> Pic) -> Vec<FrameRef> {
    (0..3).map(|i| frame_idx(&f(i as f32), i as i64)).collect()
}
const RANGES: [FlowRange; 3] = [FlowRange::Small, FlowRange::Medium, FlowRange::Large];
const QUALITIES: [FlowQuality; 3] = [FlowQuality::Faster, FlowQuality::Better, FlowQuality::Best];

#[test]
fn the_middle_of_a_translating_chart() {
    for (dx, dy) in [(7.4, 2.2), (-18.6, 5.0), (3.0, -11.5)] {
        let fs = frames(|t| chart_at(dx, dy, t));
        let truth = chart_at(dx, dy, 0.5);
        let inside = |p: &Pic| p.crop(60, 60, W - 120, H - 120);
        let of = |p: &Pic| psnr(&inside(p), &inside(&truth));
        let nearest = between(&fs, RetimeMode::Nearest, Flow::default());
        let blend = between(&fs, RetimeMode::Blend, Flow::default());
        for range in RANGES {
            for quality in QUALITIES {
                let d = of(&between(&fs, RetimeMode::OpticalFlow, Flow { range, quality }));
                println!("({dx}, {dy}) {range:?} {quality:?}: {d:.2} dB (nearest {:.2}, blend {:.2})", of(&nearest), of(&blend));
                assert!(d >= 32.0, "({dx}, {dy}) {range:?} {quality:?}: {d}");
                assert!(d > of(&blend) + 4.0 && d > of(&nearest) + 4.0, "better than both");
            }
        }
        // nearest shows a frame as it is
        let first = between(&fs, RetimeMode::Nearest, Flow::default());
        assert!(psnr(&first, &chart_at(dx, dy, 0.0)) > 45.0, "nearest is frame 0: {}", psnr(&first, &chart_at(dx, dy, 0.0)));
        // blend shows both in equal parts of light
        let (a, b) = (chart_at(dx, dy, 0.0), chart_at(dx, dy, 1.0));
        let mean = Pic::from_fn(W, H, |_, _, i, j| {
            let (p, q) = (a.at(i as usize, j as usize), b.at(i as usize, j as usize));
            std::array::from_fn(|c| if c == 3 { 1.0 } else { ((p[c].max(0.0).powf(2.4) + q[c].max(0.0).powf(2.4)) / 2.0).powf(1.0 / 2.4) })
        });
        assert!(psnr(&blend, &mean) > 45.0, "{}", psnr(&blend, &mean));
    }
}
/// A thing smaller than the way it goes: how far it may go and still be found is what the range says.
#[test]
fn a_larger_range_finds_what_moves_further() {
    let side = 34.0f32;
    let pic = |step: f32, t: f32| {
        let px = 1.0 / H as f32;
        Pic::from_fn(W, H, |x, y, i, j| {
            let c = vista(x * 0.9 + 0.1, y * 0.95, px);
            let (u, v) = (i as f32 + 0.5 - 420.0 - step * t, j as f32 + 0.5 - 360.0);
            let m = ((side / 2.0 - u.abs()) + 0.5).clamp(0.0, 1.0) * ((side / 2.0 - v.abs()) + 0.5).clamp(0.0, 1.0);
            let tex = 0.15 + 0.8 * ((u * 0.5).sin() * (v * 0.37).cos() * 0.5 + 0.5);
            let c = mix3(c, [tex, 0.2 + 0.4 * tex, 0.1], m);
            [c[0], c[1], c[2], 1.0]
        })
    };
    // where it should be in the middle, and how like it that place is
    let of = |p: &Pic, truth: &Pic, step: f32| {
        let x = (420.0 + step / 2.0 - 24.0) as usize;
        psnr(&p.crop(x, 336, 48, 48), &truth.crop(x, 336, 48, 48))
    };
    let found = |range: FlowRange| -> f32 {
        let mut far = 0.0;
        for step in [8.0f32, 24.0, 48.0, 72.0, 96.0, 128.0, 160.0] {
            let fs = frames(|t| pic(step, t));
            let d = of(&between(&fs, RetimeMode::OpticalFlow, Flow { range, quality: FlowQuality::Better }), &pic(step, 0.5), step);
            println!("{range:?} {step} px: {d:.1} dB");
            if d < 20.0 {
                break;
            }
            far = step;
        }
        far
    };
    let far = RANGES.map(found);
    println!("{far:?}");
    assert!(far[0] >= 24.0 && far[1] >= 48.0 && far[2] >= 96.0 && far[0] < far[1] && far[1] < far[2], "{far:?}");
    // a small range looks near by alone, also where all of the picture moves
    let pan = |t: f32| {
        Pic::from_fn(W, H, |x, y, _, _| {
            let c = vista(x * 0.9 + 0.05 + 0.21 * t, y * 0.95, 1.0 / H as f32);
            let g = 0.2 * fbm((x + 0.21 * t / 0.9) * 9.0, y * 9.0, 4, 3);
            [c[0] * 0.8 + g, c[1] * 0.8 + g, c[2] * 0.8 + g, 1.0]
        })
    };
    let (fs, truth) = (frames(pan), pan(0.5));
    let of = |range| psnr(&between(&fs, RetimeMode::OpticalFlow, Flow { range, quality: FlowQuality::Better }).crop(400, 100, 400, 500), &truth.crop(400, 100, 400, 500));
    let d = [of(FlowRange::Small), of(FlowRange::Medium)];
    println!("a pan of {:.0} px: {d:?}", 0.21 / 0.9 * H as f32);
    assert!(d[1] > 30.0 && d[0] < d[1] - 8.0, "{d:?}");
}
/// Finer pictures of motion see smaller things, and what is called better is no worse.
#[test]
fn a_better_quality_is_no_worse() {
    const K: usize = 3;
    let (w, h) = (640 * K, 360 * K);
    let pic = |t: f32| {
        let px = 1.0 / h as f32;
        Pic::from_fn(w, h, |x, y, i, j| {
            let c = vista(x * 0.9 + 0.1, y * 0.95, px);
            // small discs over a still picture, each with a way of its own
            let c = (0..60u32).fold(c, |c, k| {
                let a = k as f32 * 2.4;
                let (cx, cy) = (170.0 + (k % 10) as f32 * 170.0 + 9.0 * a.cos() * t, 130.0 + (k / 10) as f32 * 150.0 + 9.0 * a.sin() * t);
                let m = (5.0 - (i as f32 + 0.5 - cx).hypot(j as f32 + 0.5 - cy) + 0.5).clamp(0.0, 1.0);
                mix3(c, [0.95, 0.85 - 0.1 * (k % 5) as f32, 0.2], m)
            });
            [c[0], c[1], c[2], 1.0]
        })
    };
    let fs = frames(pic);
    let truth = pic(0.5);
    let of = |q: FlowQuality| {
        let mut s = Setup::new(w as u32, h as u32);
        (s.clip.retime, s.clip.speed, s.clip.flow) = (RetimeMode::OpticalFlow, 0.5, Flow { quality: q, ..Default::default() });
        let (p, s) = s.build();
        let rate = s.rate;
        let look = |n: &Need| fs.get(rate.to_frame(n.about()).max(0) as usize).cloned();
        let img = render_at(&p, &s, rate.from_frame(1), &opts(w as u32, h as u32), &look);
        psnr(&img.crop(60, 60, w - 120, h - 120), &truth.crop(60, 60, w - 120, h - 120))
    };
    let d = QUALITIES.map(of);
    println!("{d:?}");
    assert!(d[0] + 0.5 < d[1] && d[1] + 0.5 < d[2], "{d:?}");
}
