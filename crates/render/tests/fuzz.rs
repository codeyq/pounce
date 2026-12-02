//! Every effect and transition on hostile pictures (soft and hard edges of any colour, code beyond black and white, hardly any coverage), in
//! every kind of colour path, at any size and setting: finite, coverage within 0..1, no light that nothing in the picture explains.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::params::{ParamSchema, ParamSet, ParamType};
use pn_model::*;
use pn_render::*;

const PATHS: [(&str, &str); 4] = [("rec709", "rec709"), ("slog3-sgamut3cine", "pq"), ("rec709", "hlg"), ("nlog", "acescg")];
const SIZES: [(usize, usize); 4] = [(16, 16), (1, 1), (3, 40), (64, 36)];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z >> 40) & 0xff_ffff) as f32 / 16_777_215.0
    }
}
/// Settings: 0 as they come, 1 the largest, 2 the smallest, from 3 on anything.
fn settings(s: &'static ParamSchema, set: &mut ParamSet, mode: usize, r: &mut Rng) {
    for d in s.defs.iter().filter(|_| mode > 0) {
        if d.ty == ParamType::Str {
            continue;
        }
        let x = match mode {
            1 => d.max,
            2 => d.min,
            _ if r.next() < 0.2 => d.max,
            _ if r.next() < 0.2 => d.min,
            _ => d.smin + (d.smax - d.smin) * r.next(),
        };
        let _ = set.set_f(s, d.id, if d.ty.discrete() { x.round() } else { x });
    }
}
fn hostile(w: usize, h: usize, seed: i32) -> FrameRef {
    frame_rgba(&Pic::from_fn(w, h, |_, _, i, j| match (i + 2 * j + seed) % 5 {
        0 => [0.0; 4],
        1 => [1.0, 1.0, 1.0, 1.0],
        2 => [0.9, 0.02, 0.4, 0.5],
        3 => [1.09, -0.07, 0.3, 1.0],
        _ => [0.2, 0.5, 0.1, 0.01],
    }))
}
fn check(what: &str, pic: &Pic, bad: &mut Vec<String>) {
    if !pic.finite() {
        bad.push(format!("{what}: not finite"))
    }
    let (lo, hi) = pic.px.iter().fold((f32::MAX, f32::MIN), |m, c| (m.0.min(c[3]), m.1.max(c[3])));
    if lo < -1e-3 || hi > 1.001 {
        bad.push(format!("{what}: coverage {lo}..{hi}"))
    }
}
fn settle(bad: Vec<String>) {
    assert!(bad.is_empty(), "{} findings:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}
fn project(src: &str, out: &str, w: usize, h: usize) -> Setup {
    let mut s = Setup::space(w as u32, h as u32, src);
    s.p.color.output = out.into();
    s.p.color.peak_nits = if matches!(out, "pq" | "hlg") { 1000.0 } else { 100.0 };
    s
}
#[test]
fn effects_stay_sane() {
    deep();
    let (mut bad, mut r) = (vec![], Rng(7));
    for (w, h) in SIZES {
        for (src, out) in PATHS {
            let f = hostile(w, h, 0);
            for e in schemas::VIDEO_FX {
                for mode in 0..5 {
                    let mut s = project(src, out, w, h);
                    let mut fx = Effect::new(77, e.id);
                    settings(e, &mut fx.params, mode, &mut r);
                    s.clip.fx = vec![fx];
                    let (p, q) = s.build();
                    let o = RenderOpts { transparent: mode % 2 == 1, ..opts(w as u32, h as u32) };
                    let f = f.clone();
                    let pic = render_info(&Plan::build(&p, &q, Time::ZERO, &o), &move |_: &Need| Some(f.clone())).0;
                    check(&format!("{} mode {mode} {src}->{out} {w}x{h}", e.id), &pic, &mut bad)
                }
            }
        }
    }
    settle(bad)
}
#[test]
fn transitions_stay_sane() {
    let (mut bad, mut r) = (vec![], Rng(11));
    for (w, h) in SIZES {
        for (src, out) in PATHS {
            let (a, b) = (hostile(w, h, 0), hostile(w, h, 3));
            for t in schemas::TRANSITIONS.iter().filter(|t| t.id != "audio_fade") {
                for mode in 0..5 {
                    let mut tr = Transition { kind: t.id.into(), dur: Time::SECOND, ..Default::default() };
                    settings(t, &mut tr.params, mode, &mut r);
                    for (k, progress) in [0.0, 0.13, 0.5, 0.86, 1.0].into_iter().enumerate() {
                        let (p, q) = project(src, out, w, h).build();
                        let o = RenderOpts { transparent: mode % 2 == 0, ..opts(w as u32, h as u32) };
                        let mut plan = Plan::build(&p, &q, Time::from_secs(1.5), &o);
                        let Some(Item::Layer(la)) = plan.items.pop() else { panic!() };
                        let mut lb = la.clone();
                        let mut need = plan.needs[0].clone();
                        need.media = 4242;
                        plan.needs.push(need);
                        lb.content = Content::Frame { need: 1, blend: None };
                        let seed = la.clip.id;
                        // also with one side missing
                        let sides = match (mode + k) % 4 {
                            1 => (Some(la), None),
                            2 => (None, Some(lb)),
                            _ => (Some(la), Some(lb)),
                        };
                        plan.items.push(Item::Transition { tr: tr.clone(), progress, a: sides.0, b: sides.1, matte: None, seed });
                        let (a, b) = (a.clone(), b.clone());
                        let pic = render_info(&plan, &move |n: &Need| Some(if n.media == 4242 { b.clone() } else { a.clone() })).0;
                        check(&format!("{} mode {mode} at {progress} {src}->{out} {w}x{h}", t.id), &pic, &mut bad)
                    }
                }
            }
        }
    }
    settle(bad)
}
/// A disc with detail up to its one pixel edge, through a log working space into linear light: filters must not make light beside it.
#[test]
fn soft_edges_do_not_sparkle() {
    let (w, h) = (192usize, 108usize);
    for (src, out) in [("slog3-sgamut3cine", "acescg"), ("nlog", "acescg"), ("slog3-sgamut3cine", "pq"), ("rec709", "rec709")] {
        let f = frame_rgba(&Pic::from_fn(w, h, |_, _, i, j| {
            let d = 30.0 - ((i as f32 - 96.0).powi(2) + (j as f32 - 54.0).powi(2)).sqrt();
            let v = if (i / 2 + j) % 2 == 0 { 0.75 } else { 0.12 };
            [v, v * 0.9, v * 0.8, (d + 0.5).clamp(0.0, 1.0)]
        }));
        let shot = |fx: Vec<Effect>, place: serde_json::Value| {
            let mut s = project(src, out, w, h);
            s.clip.fx = fx;
            for (k, x) in place.as_object().unwrap() {
                s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
            }
            let (p, q) = s.build();
            let f = f.clone();
            let t = FrameRate::new(24, 1).from_frame(7);
            render_info(&Plan::build(&p, &q, t, &opts(w as u32, h as u32)), &move |_: &Need| Some(f.clone())).0
        };
        let top = |p: &Pic| p.px.iter().map(|c| c[0].max(c[1]).max(c[2])).fold(0.0, f32::max);
        let plain = top(&shot(vec![], serde_json::json!({})));
        for v in [
            serde_json::json!({"rotation": 10}),
            serde_json::json!({"rotation": 10, "filter": "lanczos"}),
            serde_json::json!({"zoom": [0.8, 0.8]}),
            serde_json::json!({"zoom": [1.3, 1.3]}),
            serde_json::json!({"position": [0.5, 0.3]}),
            serde_json::json!({"pitch": 20}),
        ] {
            let t = top(&shot(vec![], v.clone()));
            assert!(t < plain * 1.45, "{src} in {out}, {v}: {t} from {plain}");
        }
        for e in [
            "warp",
            "camera_shake",
            "kaleidoscope",
            "lens_distortion",
            "mirror",
            "corner_pin",
            "gaussian_blur",
            "lens_blur",
            "directional_blur",
            "box_blur",
        ] {
            let t = top(&shot(vec![effect(e, serde_json::json!({}))], serde_json::json!({})));
            assert!(t < plain * if out == "acescg" { 2.2 } else { 1.2 }, "{src} in {out}, {e}: {t} from {plain}");
        }
    }
}
