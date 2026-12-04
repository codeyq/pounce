//! What the processors of the system made is found by everything that it was made of; frames of a sensor and frames that can be seen through, between two frames and
//! larger; dust at any speed and at the ends of a recording; frames that are repaired there .
mod common;
use common::*;
use pn_base::*;
use pn_color::Gamut;
use pn_gpu::{fmt, fourcc, gpu};
use pn_media::{FrameColor, FrameRef, Layout, PixelBuffer, VideoFrame};
use pn_model::decode::{Deinterlace, Demosaic, Develop, FieldOrder};
use pn_model::*;
use pn_render::*;
use pn_vision::apple::processor::{Processor, why_not};
use serde_json::json;
use std::sync::Arc;

const W: usize = 1280;
const H: usize = 720;
/// The tests of what is kept take turns: each begins with nothing kept.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}
fn here(p: Processor, w: u32, h: u32) -> bool {
    let why = why_not(p, w, h);
    if let Some(w) = &why {
        println!("not run: {w}")
    }
    why.is_none()
}
/// A ground that goes one way and a disc that goes the other.
fn scene(w: usize, h: usize, t: f32) -> Pic {
    Pic::from_fn(w, h, |x, y, _, _| {
        let g = 0.15 + 0.5 * fbm((x - 0.02 * t) * 12.0 + 40.0, y * 12.0 + 40.0, 5, 9);
        let mut c = [g, g * 0.95, g * 0.8];
        let (u, v) = (x - 0.6 - 0.05 * t, y - 0.5);
        let m = 0.3 + 0.6 * fbm(u * 20.0 + 9.0, v * 20.0, 4, 31);
        c = mix3(c, [m, 0.35 * m, 0.2], ((0.18 - u.hypot(v)) * h as f32 + 0.5).clamp(0.0, 1.0));
        [c[0], c[1], c[2], 1.0]
    })
}
/// What a sensor with colours side by side sees of it.
fn sensor(p: &Pic, index: i64) -> FrameRef {
    let px: Vec<u16> = (0..p.w * p.h)
        .map(|i| {
            let (x, y) = (i % p.w, i / p.w);
            let c = [0usize, 1, 1, 2][(y & 1) * 2 + (x & 1)];
            (256.0 + p.px[i][c] as f64 * 0.12 * [0.5, 1.0, 0.6][c] * 65279.0).round().clamp(0.0, 65535.0) as u16
        })
        .collect();
    let tex = gpu().background.texture_from(p.w as u32, p.h as u32, fmt::R16, bytemuck::cast_slice(&px));
    let color = FrameColor { matrix: 0, full_range: true, raw_gain: [2.0, 1.0, 1.7, 8.0], raw_matrix: Gamut::Rec709.to(Gamut::Rec2020).0.map(|v| v as f32), raw_levels: [256.0 / 65535.0, 1.0], raw_kelvin: 5400.0, ..Default::default() };
    Arc::new(VideoFrame {
        pb: PixelBuffer::new(2, 2, fourcc(b"BGRA")).unwrap().freeze(),
        index,
        pts: Time::ZERO,
        dur: FrameRate::new(24, 1).frame_dur(),
        crop: [0.0, 0.0, p.w as f32, p.h as f32],
        layout: Layout::Bayer { pattern: 0 },
        color,
        planes: vec![tex],
        concealed: false,
    })
}
/// Two fields of moments that follow each other, in each frame; the left half stands still and has lines.
fn fields(w: usize, h: usize) -> Vec<FrameRef> {
    let m: Vec<Pic> = (0..8).map(|i| scene(w, h, i as f32)).collect();
    // (lines that differ, which only a weave of both keeps)
    let lines = |k: usize| { let v = if (k / w) % 2 == 0 { 0.25 } else { 0.7 }; [v, v * 0.9, v * 0.8, 1.0] };
    (0..4).map(|i| frame_idx(&Pic { w, h, px: (0..w * h).map(|k| if k % w < w / 2 { lines(k) } else { m[2 * i + (k / w) % 2].px[k] }).collect() }, i as i64)).collect()
}
fn medium(s: &mut Setup) -> &mut MediaItem {
    let m = s.clip.media;
    Arc::make_mut(s.p.media.get_mut(&m).unwrap())
}
fn raw(s: &mut Setup) {
    let m = medium(s);
    (m.info.video[0].codec, m.info.video[0].raw, m.info.video[0].chroma) = ("prores_raw".into(), true, 0);
    m.info.meta.insert("iso".into(), "400".into());
}
fn of_fields(s: &mut Setup) {
    let v = &mut medium(s).info.video[0];
    (v.interlaced, v.top_field_first, v.rate) = (true, true, FrameRate::new(24, 1));
    // (between the moments of two fields, nearer to the first)
    s.clip.speed = 0.2
}
fn develop(s: &mut Setup, f: impl FnOnce(&mut Develop)) {
    f(&mut medium(s).decode.raw)
}
/// `first`: what is shown of the clip at this frame of the timeline, half as fast and (or) twice as large.
fn drawn(fs: &[FrameRef], what: &str, at: i64, set: &dyn Fn(&mut Setup)) -> (Pic, RenderInfo) {
    let (w, h) = (fs[0].crop[2] as u32, fs[0].crop[3] as u32);
    let mut s = Setup::new(w, h);
    s.p.color.defaults.mode = PipelineMode::Bypass;
    match what {
        "between" => (s.clip.retime, s.clip.speed) = (RetimeMode::Ml, 0.5),
        _ => s.clip.video.set_json(schemas::clip_video(), "upscale", &json!("2x"), None).unwrap(),
    }
    set(&mut s);
    let o = match what {
        "between" => opts(w, h),
        _ => {
            (s.w, s.h) = (2 * w, 2 * h);
            opts(2 * w, 2 * h)
        }
    };
    let (p, q) = s.build();
    let (rate, fs) = (q.rate, fs.to_vec());
    render_info(&Plan::build(&p, &q, rate.from_frame(at), &o), &move |n: &Need| fs.get(rate.to_frame(n.about()).clamp(0, fs.len() as i64 - 1) as usize).cloned())
}
type Set = Box<dyn Fn(&mut Setup)>;
/// Whatever is set of a recording or of how motion in it is found, the picture that is shown is made of it, also where one of the same frames was kept.
#[test]
fn what_is_kept_is_found_by_what_it_is_made_of() {
    let _t = turn();
    let plain: Vec<(&str, Set)> = vec![
        ("the motion of it: large, best", Box::new(|s| s.clip.flow = Flow { range: FlowRange::Large, quality: FlowQuality::Best })),
        ("the motion of it: small, faster", Box::new(|s| s.clip.flow = Flow { range: FlowRange::Small, quality: FlowQuality::Faster })),
        ("its range", Box::new(|s| medium(s).range_override = Some(true))),
        ("turned", Box::new(|s| medium(s).info.video[0].rotation = 180)),
    ];
    let two: Vec<(&str, Set)> = vec![
        ("how fields become whole: one of them", Box::new(|s| medium(s).decode.deinterlace = Deinterlace::Linear)),
        ("how fields become whole: both", Box::new(|s| medium(s).decode.deinterlace = Deinterlace::Blend)),
        ("not at all", Box::new(|s| medium(s).decode.deinterlace = Deinterlace::Off)),
        ("the other one first", Box::new(|s| medium(s).decode.field_order = FieldOrder::Bottom)),
    ];
    let seen: Vec<(&str, Set)> = vec![
        ("exposure", Box::new(|s| develop(s, |d| d.exposure = 100))),
        ("its light", Box::new(|s| develop(s, |d| d.kelvin = 3200))),
        ("sensitivity", Box::new(|s| develop(s, |d| d.iso = 1600))),
        ("how it is read out", Box::new(|s| develop(s, |d| d.demosaic = Demosaic::Fast))),
        ("its space", Box::new(|s| medium(s).info.color_space = "slog3-sgamut3cine".into())),
        ("light as it is", Box::new(|s| medium(s).info.color_space = "linear-rec2020".into())),
    ];
    let still: Set = Box::new(|_| {});
    let of: Vec<(&str, Set, Vec<FrameRef>, Vec<FrameRef>, &Vec<(&str, Set)>)> = vec![
        ("whole frames", still, (0..4).map(|i| frame_idx(&scene(W, H, i as f32), i)).collect(), (0..4).map(|i| frame_idx(&scene(640, 360, i as f32), i)).collect(), &plain),
        ("fields", Box::new(of_fields), fields(W, H), fields(640, 360), &two),
        ("of a sensor", Box::new(raw), (0..4).map(|i| sensor(&scene(W, H, i as f32), i)).collect(), (0..4).map(|i| sensor(&scene(640, 360, i as f32), i)).collect(), &seen),
    ];
    let (mut bad, mut same) = (vec![], vec![]);
    for (kind, base, large, small, sets) in &of {
        for (what, fs, p) in [("between", large, Processor::Between), ("larger", small, Processor::Enlarge)] {
            if !here(p, if what == "between" { W as u32 } else { 640 }, if what == "between" { H as u32 } else { 360 }) {
                continue;
            }
            // (of fields one with frames on both sides: at the beginning of a recording both ways of making them whole are one)
            let at = if *kind == "fields" { 6 } else { 1 };
            pn_render::fx::ml::forget();
            let first = drawn(fs, what, at, &**base);
            assert!(first.1.warnings.is_empty(), "{kind}, {what}: {:?}", first.1.warnings);
            for (name, set) in sets.iter() {
                let with = |s: &mut Setup| {
                    base(s);
                    set(s)
                };
                pn_render::fx::ml::forget();
                let want = drawn(fs, what, at, &with).0;
                pn_render::fx::ml::forget();
                drawn(fs, what, at, &**base);
                let got = drawn(fs, what, at, &with).0;
                let (change, e) = (max_diff(&first.0, &want), max_diff(&want, &got));
                println!("{kind}, {what}, {name}: changes {change:.4}, off {e:.5}");
                // (how motion is found does not change a picture that is only enlarged)
                if change < 0.005 && !(what == "larger" && name.starts_with("the motion")) {
                    same.push(format!("{kind}, {what}, {name}"))
                }
                if e > 2e-3 {
                    bad.push(format!("{kind}, {what}, {name}: {e} off"))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(same.is_empty(), "not seen: {same:#?}");
}
/// What is kept is used: grading the clip, moving it, its opacity, what lies beside it make it once.
#[test]
fn what_is_kept_is_used_while_the_rest_changes() {
    let _t = turn();
    let fs: Vec<FrameRef> = (0..4).map(|i| frame_idx(&scene(W, H, i as f32), i)).collect();
    if !here(Processor::Between, W as u32, H as u32) {
        return;
    }
    pn_render::fx::ml::forget();
    drawn(&fs, "between", 1, &|_| {});
    let n = pn_render::fx::ml::made();
    let v = schemas::clip_video();
    let sets: Vec<(&str, Set)> = vec![
        ("as it is", Box::new(|_| {})),
        ("opacity", Box::new(move |s| s.clip.video.set_f(v, "opacity", 50.0).unwrap())),
        ("larger", Box::new(move |s| s.clip.video.set_json(v, "zoom", &json!([1.5, 1.5]), None).unwrap())),
        ("graded", Box::new(|s| { let mut n = Node { id: 900, ..Default::default() }; n.params.set_f(schemas::node(), "saturation", 20.0).unwrap(); s.clip.grade = Some(Arc::new(Grade { output: 900, nodes: vec![n], ..Default::default() })) })),
        ("an effect", Box::new(|s| s.clip.fx = vec![effect("gaussian_blur", json!({}))])),
        ("named", Box::new(|s| { s.clip.name = "x".into(); medium(s).name = "y".into() })),
    ];
    for (name, set) in &sets {
        drawn(&fs, "between", 1, &**set);
        assert_eq!(pn_render::fx::ml::made(), n, "{name}: made again");
    }
    drawn(&fs, "between", 3, &|_| {});
    assert_eq!(pn_render::fx::ml::made(), n + 1, "another moment is another picture");
}
/// Frames that can be seen through have no processor: what stands there is the fallback with its transparency, and that is said. Those of a sensor have one.
#[test]
fn frames_that_can_be_seen_through_and_of_a_sensor() {
    let _t = turn();
    let hole = |p: Pic| Pic::from_fn(p.w, p.h, |x, _, i, j| { let c = p.at(i as usize, j as usize); let a = ((x - 0.4) * 4.0).clamp(0.0, 1.0); [c[0], c[1], c[2], a] });
    let fs: Vec<FrameRef> = (0..4).map(|i| frame_rgba_at(&hole(scene(W, H, i as f32)), i, FrameRate::new(24, 1).from_frame(i))).collect();
    let shown = |mode: RetimeMode, larger: Option<&str>| {
        let (p, i) = drawn(&fs, "between", 1, &|s| {
            s.clip.retime = mode;
            if let Some(by) = larger {
                s.clip.video.set_json(schemas::clip_video(), "upscale", &json!("2x"), None).unwrap();
                s.clip.video.set_json(schemas::clip_video(), "upscale_by", &json!(by), None).unwrap();
            }
        });
        (p, i.warnings)
    };
    let (flow, ml) = (shown(RetimeMode::OpticalFlow, None), shown(RetimeMode::Ml, None));
    assert!(flow.1.is_empty() && ml.1.iter().any(|w| w.contains("has no transparency; optical flow instead")), "{:?}", ml.1);
    assert_eq!(max_diff(&flow.0, &ml.0), 0.0);
    // (over black: what can be seen through is darker; a picture that forgot it would not be)
    let half = |p: &Pic| (0..H).step_by(16).map(|y| luma(p.at((0.5 * H as f32) as usize, y)) as f64).sum::<f64>();
    let solid: Vec<FrameRef> = (0..4).map(|i| frame_idx(&scene(W, H, i as f32), i)).collect();
    let (seen, whole) = (half(&ml.0), half(&drawn(&solid, "between", 1, &|s| s.clip.retime = RetimeMode::OpticalFlow).0));
    println!("{seen:.2} of {whole:.2}");
    assert!((seen / whole - 0.4).abs() < 0.06, "{seen} {whole}");
    // larger: the same
    let (own, sys) = (shown(RetimeMode::OpticalFlow, Some("own")), shown(RetimeMode::OpticalFlow, Some("system")));
    assert!(own.1.is_empty() && sys.1.iter().any(|w| w.contains("has no transparency")), "{:?}", sys.1);
    assert_eq!(max_diff(&own.0, &sys.0), 0.0);
    // of a sensor
    let fs: Vec<FrameRef> = (0..4).map(|i| sensor(&scene(W, H, i as f32), i)).collect();
    if here(Processor::Between, W as u32, H as u32) {
        let (p, i) = drawn(&fs, "between", 1, &|s| raw(s));
        assert!(i.warnings.is_empty(), "{:?}", i.warnings);
        let (f, _) = drawn(&fs, "between", 1, &|s| { raw(s); s.clip.retime = RetimeMode::OpticalFlow });
        assert!(max_diff(&p, &f) > 0.01, "it is the processor's");
    }
}
/// Two frames that are mixed are enlarged alike, and the picture is their mean.
#[test]
fn two_enlarged_frames_are_mixed() {
    let _t = turn();
    let fs: Vec<FrameRef> = (0..4).map(|i| frame_idx(&scene(640, 360, i as f32 * 3.0), i)).collect();
    let of = |speed: f64, at: i64, by: &str| drawn(&fs, "larger", at, &|s| {
        (s.clip.speed, s.clip.retime) = (speed, RetimeMode::Blend);
        s.clip.video.set_json(schemas::clip_video(), "upscale_by", &json!(by), None).unwrap();
    });
    let (a, b, (m, i)) = (of(1.0, 0, "own").0, of(1.0, 1, "own").0, of(0.5, 1, "own"));
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    // (in light: the mean of two codes lies between them and at least at their mean)
    let mut off = 0.0f32;
    for k in 0..m.px.len() {
        for c in 0..3 {
            let l = |p: &Pic| p.px[k][c].max(0.0).powf(2.4);
            let want = (0.5 * (l(&a) + l(&b))).powf(1.0 / 2.4);
            off = off.max((m.px[k][c] - want).abs())
        }
    }
    println!("{off} off the mean of both");
    assert!(off < 0.03, "{off}");
    assert!(max_diff(&m, &a) > 0.1 && max_diff(&m, &b) > 0.1);
    let (s, i) = of(0.5, 1, "system");
    assert!(i.warnings.iter().any(|w| w.contains("not on those between them")), "{:?}", i.warnings);
    assert_eq!(max_diff(&s, &m), 0.0, "neither of them is another's");
}
// ------------------------------------------------------------------ fx-restore-dust
const R: FrameRate = FrameRate { num: 24, den: 1 };
/// Marks of one frame: where, how large, how light.
fn specks(w: usize, h: usize, seed: u32, n: usize) -> Vec<(f32, f32, f32, f32)> {
    let r = |k: u32| (gauss(k as i32, seed as i32 + 5, 177).abs() * 1.91).fract();
    (0..n as u32).map(|k| (20.0 + r(k * 5 + 1) * (w as f32 - 40.0), 20.0 + r(k * 5 + 2) * (h as f32 - 40.0), 1.5 + 3.0 * r(k * 5 + 3), if r(k * 5 + 4) > 0.5 { 0.02 } else { 0.97 })).collect()
}
fn dirt(p: &Pic, s: &[(f32, f32, f32, f32)]) -> Pic {
    Pic::from_fn(p.w, p.h, |_, _, i, j| {
        let mut c = p.at(i as usize, j as usize);
        for (x, y, r, v) in s {
            let k = (r - (i as f32 + 0.5 - x).hypot(j as f32 + 0.5 - y) + 0.5).clamp(0.0, 1.0);
            (0..3).for_each(|q| c[q] += (v - c[q]) * k)
        }
        c
    })
}
fn far(a: V4, b: V4) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}
/// A clip of frames (pts as a recording has them), at a frame of the timeline. The recording ends with its last frame.
fn shot(frames: &[FrameRef], fx: Vec<Effect>, at: i64, set: &dyn Fn(&mut Clip)) -> (Pic, RenderInfo) {
    let (w, h) = (frames[0].crop[2] as u32, frames[0].crop[3] as u32);
    let mut s = Setup::new(w, h);
    s.p.color.defaults.mode = PipelineMode::Bypass;
    let n = frames.len() as i64;
    let v = &mut medium(&mut s).info;
    (v.video[0].frames, v.video[0].duration, v.duration) = (n, R.from_frame(n), R.from_frame(n));
    s.clip.fx = fx;
    set(&mut s.clip);
    let (p, q) = s.build();
    let frames = frames.to_vec();
    let plan = Plan::build(&p, &q, R.from_frame(at), &RenderOpts { quality: Quality::High, ..opts(w, h) });
    render_info(&plan, &move |n: &Need| frames.get(R.to_frame(n.about()).clamp(0, frames.len() as i64 - 1) as usize).cloned())
}
/// How much of the dust of a picture is taken out, and how much of the rest is changed.
fn cleaned(dirty: &[FrameRef], clean: &[FrameRef], at: i64, set: &dyn Fn(&mut Clip)) -> (f64, f64, usize) {
    let dust = || vec![effect("dust", json!({}))];
    let (got, was, want) = (shot(dirty, dust(), at, set).0, shot(dirty, vec![], at, set).0, shot(clean, vec![], at, set).0);
    let (mut n, mut good, mut rest, mut spoiled) = (0.0, 0.0, 0.0, 0.0);
    for k in 0..got.px.len() {
        let d = far(was.px[k], want.px[k]);
        if d > 0.1 {
            n += 1.0;
            good += (far(got.px[k], want.px[k]) < (0.5 * d).min(0.1)) as u8 as f64
        } else {
            rest += 1.0;
            spoiled += (far(got.px[k], was.px[k]) > 0.03) as u8 as f64
        }
    }
    (good / f64::max(n, 1.0), spoiled / rest, n as usize)
}
/// Frames are compared with those beside them in the recording: however fast it is played, which way, held, between two of them, at its first and its last frame; what
/// is not dust stays.
#[test]
fn dust_at_any_speed_and_at_the_ends() {
    let (w, h, n) = (960usize, 540usize, 9i64);
    // (with a thing that covers and uncovers the ground, which is where frames of one side alone could be wrong)
    let clean: Vec<Pic> = (0..n).map(|i| scene(w, h, i as f32 * 0.8)).collect();
    let noise = |p: &Pic, s: u32| Pic::from_fn(w, h, |_, _, i, j| { let c = p.at(i as usize, j as usize); let g = 0.004 * gauss(i, j, s); [c[0] + g, c[1] + g, c[2] + g, 1.0] });
    let clean: Vec<Pic> = clean.iter().enumerate().map(|(i, p)| noise(p, i as u32)).collect();
    let dirty: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(&dirt(p, &specks(w, h, i as u32 * 3 + 1, 60)), i as i64)).collect();
    let clean: Vec<FrameRef> = clean.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect();
    let whole = move |c: &mut Clip| c.dur = R.from_frame(n);
    let slow = |k: f64, mode: RetimeMode| move |c: &mut Clip| (c.speed, c.retime, c.dur) = (k, mode, R.from_frame(200));
    type Way = Box<dyn Fn(&mut Clip)>;
    let ways: Vec<(&str, Vec<i64>, Way)> = vec![
        ("as it is", vec![0, 1, 4, 7, 8], Box::new(whole)),
        ("backwards", vec![0, 4, 8], Box::new(move |c| { whole(c); c.reverse = true })),
        ("twice as fast", vec![0, 2, 4], Box::new(slow(2.0, RetimeMode::Nearest))),
        ("half as fast", vec![0, 8, 9, 17], Box::new(slow(0.5, RetimeMode::Nearest))),
        ("a tenth as fast", vec![0, 40, 45, 49, 89], Box::new(slow(0.1, RetimeMode::Nearest))),
        ("held", vec![0, 5, 100], Box::new(move |c| { c.dur = R.from_frame(200); c.src_in = R.from_frame(4); c.freeze = true })),
        ("half as fast, mixed", vec![8, 9], Box::new(slow(0.5, RetimeMode::Blend))),
        ("half as fast, by optical flow", vec![8, 9], Box::new(slow(0.5, RetimeMode::OpticalFlow))),
        ("a quarter as fast, by optical flow", vec![16, 17, 18, 19], Box::new(slow(0.25, RetimeMode::OpticalFlow))),
        ("half as fast, by optical flow, backwards", vec![8, 9], Box::new(move |c| { slow(0.5, RetimeMode::OpticalFlow)(c); c.reverse = true; c.dur = R.from_frame(18) })),
    ];
    let mut bad = vec![];
    for (name, at, set) in &ways {
        for f in at {
            let (good, spoiled, marks) = cleaned(&dirty, &clean, *f, &**set);
            let (_, taken, _) = cleaned(&clean, &clean, *f, &**set);
            println!("{name}, frame {f}: {:.1} % of {marks} px of dust taken out, {:.2} % of the rest changed; without any {:.3} %", 100.0 * good, 100.0 * spoiled, 100.0 * taken);
            if good < 0.9 || spoiled > 0.02 || taken > 0.02 || marks < 400 {
                bad.push((*name, *f, good, spoiled, taken, marks))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The same at the first and the last frame of takes of the kit, which are compared with two of one side: what is found there, and what is taken for dust.
#[test]
fn dust_at_the_ends_of_takes() {
    let d = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/judge15");
    let mut bad = vec![];
    for (name, file, at) in [("sea 120", "NIKON Z f/DSC_2102.MOV", "1.0"), ("dunes 60", "NIKON Z f/DSC_2101.MOV", "1.5"), ("lake 60", "SONY ILCE-7RM5/C0011.MP4", "1.5"), ("road 60", "DJI Osmo Pocket 4/DJI_20260903064512_0001_D.MP4", "1.5"), ("road 60 p", "iPhone 17 Pro/IMG_4102.MOV", "1.0"), ("city 25", "HD/CLIP0001.MP4", "1.0")] {
        let dir = d.join(name.replace(' ', "-"));
        let of = |i: usize| dir.join(format!("{i}.png"));
        if !of(8).exists() {
            std::fs::create_dir_all(&dir).unwrap();
            let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media/kit").join(file);
            let ok = std::process::Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-threads", "4", "-ss", at, "-i"]).arg(&src).args(["-frames:v", "9", "-vf", "scale=1280:720:flags=area,format=rgb24", "-start_number", "0"]).arg(dir.join("%d.png")).status();
            if !ok.is_ok_and(|s| s.success()) || !of(8).exists() {
                println!("not run: {name}");
                continue;
            }
        }
        let t: Vec<Pic> = (0..5).map(|i| Pic::from_image(&pn_media::load_image(&of(i)).unwrap())).collect();
        let dirty: Vec<FrameRef> = t.iter().enumerate().map(|(i, p)| frame_idx(&dirt(p, &specks(W, H, i as u32 * 3 + 1, 70)), i as i64)).collect();
        let clean: Vec<FrameRef> = t.iter().enumerate().map(|(i, p)| frame_idx(p, i as i64)).collect();
        for f in [0, 4] {
            let set = |c: &mut Clip| c.dur = R.from_frame(5);
            let ((good, spoiled, _), (_, taken, _)) = (cleaned(&dirty, &clean, f, &set), cleaned(&clean, &clean, f, &set));
            println!("{name}, frame {f}: {:.1} % of the dust taken out, {:.2} % of the rest changed; without any {:.3} %", 100.0 * good, 100.0 * spoiled, 100.0 * taken);
            if good < 0.9 || spoiled > 0.02 || taken > 0.02 {
                bad.push((name, f, good, spoiled, taken))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// The frames that stand for the one before and the one behind.
#[test]
fn nothing_is_looked_at_that_is_not_asked_for() {
    let n = |fx: Vec<Effect>, set: &dyn Fn(&mut Clip)| {
        let mut s = Setup::new(320, 180);
        let v = &mut medium(&mut s).info;
        (v.video[0].frames, v.video[0].duration, v.duration) = (9, R.from_frame(9), R.from_frame(9));
        s.clip.fx = fx;
        set(&mut s.clip);
        let (p, q) = s.build();
        move |at: i64| {
            let mut v: Vec<i64> = Plan::build(&p, &q, R.from_frame(at), &opts(320, 180)).needs.iter().map(|n| R.to_frame(n.about())).collect();
            v.sort();
            v
        }
    };
    let dust = || vec![effect("dust", json!({}))];
    assert_eq!(n(vec![], &|_| {})(4), [4]);
    assert_eq!(n(dust(), &|_| {})(4), [3, 4, 5]);
    assert_eq!(n(dust(), &|_| {})(0), [0, 1, 2]);
    assert_eq!(n(dust(), &|c| c.dur = R.from_frame(9))(8), [6, 7, 8]);
    assert_eq!(n(dust(), &|c| c.speed = 0.1)(45), [3, 4, 5]);
    assert_eq!(n(dust(), &|c| (c.speed, c.retime) = (0.5, RetimeMode::OpticalFlow))(9), [3, 4, 5, 6]);
    assert_eq!(n(vec![effect("dust", json!({"mix": 0}))], &|_| {})(4), [4]);
    let mut off = effect("dust", json!({}));
    off.enabled = false;
    assert_eq!(n(vec![off], &|_| {})(4), [4]);
}
/// Frames that are replaced are made from good ones alone: at the beginning and the end of a recording from the side that has some, of a slowed clip not from the rest
/// of the same frame; where there is none that is said and nothing is made up.
#[test]
fn replaced_frames_are_made_from_good_ones() {
    let (w, h, n) = (640usize, 360usize, 12i64);
    let film = |bad: &dyn Fn(i64) -> bool| -> Vec<FrameRef> { (0..n).map(|i| frame_idx(&if bad(i) { Pic::flat(w, h, [0.9, 0.1, 0.9, 1.0]) } else { scene(w, h, i as f32 * 0.4) }, i)).collect() };
    let over = |spans: &[(i64, i64)]| {
        let mut f = effect("repair_frame", json!({}));
        let d = schemas::video_fx("repair_frame").unwrap();
        for (a, b) in spans {
            for (t, v) in [(*a, 1.0), (*b, 0.0)] {
                f.params.add_key(d, "active", Keyframe { interp: Interp::Hold, ..Keyframe::new(R.from_frame(t), v) }).unwrap()
            }
        }
        // (off before the first)
        f.params.add_key(d, "active", Keyframe { interp: Interp::Hold, ..Keyframe::new(Time(-1), 0.0) }).unwrap();
        f
    };
    let pink = |p: &Pic| p.px.iter().filter(|c| c[0] > 0.6 && c[1] < 0.3 && c[2] > 0.6).count() as f64 / p.px.len() as f64;
    let plain = |c: &mut Clip| c.dur = R.from_frame(n);
    let half = |c: &mut Clip| (c.speed, c.dur) = (0.5, R.from_frame(2 * n));
    type Bad = fn(i64) -> bool;
    let cases: Vec<(&str, Bad, Vec<(i64, i64)>, Vec<i64>, &dyn Fn(&mut Clip))> = vec![
        ("the first three", |i| i < 3, vec![(0, 3)], vec![0, 1, 2], &plain),
        ("the last three", |i| i > 8, vec![(9, 12)], vec![9, 10, 11], &plain),
        ("both", |i| !(3..=8).contains(&i), vec![(0, 3), (9, 12)], vec![1, 10], &plain),
        ("in the middle", |i| i == 5 || i == 6, vec![(5, 7)], vec![5, 6], &plain),
        ("half as fast, one picture of a frame", |i| i == 5, vec![(10, 11)], vec![10], &half),
        ("half as fast, all of it", |i| i == 5, vec![(10, 12)], vec![10, 11], &half),
        ("half as fast, at the beginning", |i| i < 2, vec![(0, 4)], vec![0, 1, 2, 3], &half),
    ];
    for (name, bad, spans, at, set) in &cases {
        let (fs, good) = (film(bad), film(&|_| false));
        for f in at {
            let (p, i) = shot(&fs, vec![over(spans)], *f, set);
            let q = psnr(&p, &shot(&good, vec![], *f, set).0);
            println!("{name}, frame {f}: {:.1} % is bad, {q:.1} dB", 100.0 * pink(&p));
            assert!(pink(&p) < 1e-4 && q > 14.0 && i.warnings.is_empty(), "{name}, {f}: {} {q} {:?}", pink(&p), i.warnings);
        }
    }
    let all = film(&|_| true);
    let (p, i) = shot(&all, vec![over(&[(0, 12)])], 5, &plain);
    assert!(pink(&p) > 0.99 && i.warnings.iter().any(|w| w.contains("no good frame is near")), "{:?}", i.warnings);
}
