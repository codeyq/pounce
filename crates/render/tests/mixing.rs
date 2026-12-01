//! What lies over what, against formulas written down here and nowhere else: blend modes in SDR and HDR, opacity on ramps and alpha edges,
//! fades and their curves, crops to the pixel and their soft edges, a crop that stays in the frame.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::schemas::BLEND_MODES;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(24, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn rgba(w: usize, h: usize, px: impl Fn(usize, usize) -> [f32; 4] + Sync) -> FrameRef {
    frame_rgba(&Pic::from_fn(w, h, |_, _, i, j| px(i as usize, j as usize)))
}
struct Stage {
    p: Project,
    w: u32,
    h: u32,
}
impl Stage {
    fn new(w: u32, h: u32, output: &str) -> Stage {
        let mut p = Project::default();
        p.color.output = output.into();
        if output != "rec709" {
            p.color.peak_nits = 1000.0;
        }
        Stage { p, w, h }
    }
    fn media(&mut self, path: &str, w: u32, h: u32, space: &str) -> Id {
        let v = VideoStream { width: w, height: h, coded_w: w, coded_h: h, par: 1.0, rate: R, frames: 2400, duration: f(2400), bit_depth: 10, chroma: 444, ..Default::default() };
        let info = MediaInfo { video: vec![v], duration: f(2400), color_space: space.into(), range_hint: -1, ..Default::default() };
        self.p.add_media(MediaItem { name: path.into(), path: path.into(), info, ..Default::default() })
    }
    fn clip(&mut self, media: Id, n: i64, video: &Value) -> Clip {
        let mut c = Clip { id: self.p.new_id(), media, dur: f(n), src_in: f(100), ..Default::default() };
        for (k, x) in video.as_object().unwrap() {
            c.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        c
    }
    /// A picture of these clips, one per track, at frame n.
    fn shot(&self, clips: &[&Clip], n: i64, o: &RenderOpts, frames: &dyn Frames) -> Pic {
        let mut p = self.p.clone();
        let video = clips.iter().map(|c| Arc::new(Track { id: p.new_id(), clips: vec![Arc::new((*c).clone())], ..Default::default() })).collect();
        let s = p.add_sequence(Sequence { width: self.w, height: self.h, rate: R, video, ..Default::default() });
        let p = Arc::new(p);
        let s = p.seq(s).unwrap().clone();
        render_plan(&Plan::build(&p, &s, f(n), o), frames)
    }
    fn opts(&self) -> RenderOpts {
        opts(self.w, self.h)
    }
}
type C = [f64; 3];
fn each(b: C, s: C, g: impl Fn(f64, f64) -> f64) -> C {
    [g(b[0], s[0]), g(b[1], s[1]), g(b[2], s[2])]
}
fn lum(c: C) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn lo(c: C) -> f64 {
    c[0].min(c[1]).min(c[2])
}
fn hi(c: C) -> f64 {
    c[0].max(c[1]).max(c[2])
}
/// The colour of `c` with this luminosity, brought back into 0..1 towards it (W3C compositing, ClipColor).
fn set_lum(c: C, l: f64) -> C {
    let d = l - lum(c);
    let mut c = c.map(|x| x + d);
    let (y, n, x) = (lum(c), lo(c), hi(c));
    if n < 0.0 {
        c = c.map(|v| y + (v - y) * y / (y - n))
    }
    if x > 1.0 {
        c = c.map(|v| y + (v - y) * (1.0 - y) / (x - y))
    }
    c
}
fn set_sat(c: C, s: f64) -> C {
    let (n, x) = (lo(c), hi(c));
    if x > n { c.map(|v| (v - n) * s / (x - n)) } else { [0.0; 3] }
}
fn sat(c: C) -> f64 {
    hi(c) - lo(c)
}
fn dodge(b: f64, s: f64) -> f64 {
    if b <= 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) }
}
fn burn(b: f64, s: f64) -> f64 {
    if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) }
}
fn hard(b: f64, s: f64) -> f64 {
    if s < 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
}
/// Backdrop and source, straight code values of the output, both opaque.
fn formula(mode: &str, b: C, s: C) -> C {
    match mode {
        "normal" => s,
        "add" => each(b, s, |b, s| b + s),
        "subtract" => each(b, s, |b, s| b - s),
        "multiply" => each(b, s, |b, s| b * s),
        "screen" => each(b, s, |b, s| 1.0 - (1.0 - b) * (1.0 - s)),
        "overlay" => each(b, s, |b, s| hard(s, b)),
        "soft_light" => each(b, s, |b, s| {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else { b + (2.0 * s - 1.0) * (d - b) }
        }),
        "hard_light" => each(b, s, hard),
        "darken" => each(b, s, f64::min),
        "lighten" => each(b, s, f64::max),
        "difference" => each(b, s, |b, s| (b - s).abs()),
        "exclusion" => each(b, s, |b, s| b + s - 2.0 * b * s),
        "color_dodge" => each(b, s, dodge),
        "color_burn" => each(b, s, burn),
        "linear_burn" => each(b, s, |b, s| b + s - 1.0),
        "linear_light" => each(b, s, |b, s| b + 2.0 * s - 1.0),
        "vivid_light" => each(b, s, |b, s| if s < 0.5 { burn(b, 2.0 * s) } else { dodge(b, 2.0 * s - 1.0) }),
        "pin_light" => each(b, s, |b, s| if s < 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
        "hue" => set_lum(set_sat(s, sat(b)), lum(b)),
        "saturation" => set_lum(set_sat(b, sat(s)), lum(b)),
        "color" => set_lum(s, lum(b)),
        "luminosity" => set_lum(b, lum(s)),
        "divide" => each(b, s, |b, s| b / s.max(1e-4)),
        _ => panic!("no formula for {mode}"),
    }
}
/// Where a formula is no continuous function a rounding error of its arguments decides.
fn unsure(mode: &str, b: C, s: C) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() < 2.5e-3;
    let any = |g: &dyn Fn(f64, f64) -> bool| (0..3).any(|k| g(b[k], s[k]));
    match mode {
        "color_dodge" => any(&|b, s| s > 0.94 || b < 6e-3 && s > 0.5),
        "color_burn" => any(&|b, s| s < 0.06 || b > 0.994 && s < 0.5),
        "vivid_light" => any(&|_, s| s > 0.97 || s < 0.03),
        "divide" => any(&|_, s| s < 0.06),
        // no colour at all has no hue
        "hue" => sat(s) < 0.03 || near(sat(s), 0.0),
        "saturation" => sat(b) < 0.03,
        _ => false,
    }
}
/// Ramps of every channel against ramps of every channel.
fn ramps(w: usize, h: usize) -> (FrameRef, FrameRef) {
    let t = |i: usize, n: usize| (i as f32 + 0.5) / n as f32;
    let back = rgba(w, h, move |x, y| [t(x, w), (t(x, w) * 3.0).fract(), 0.15 + 0.7 * t((x * 5 + y * 3) % w, w), 1.0]);
    let over = rgba(w, h, move |x, y| [t(y, h), 1.0 - t(y, h), (t(y, h) * 2.0 + t(x, w)).fract(), 1.0]);
    (back, over)
}
/// Every blend mode equals its formula on ramps, opaque and half transparent, in SDR, PQ and HLG.
#[test]
fn blend_modes_equal_their_formulas() {
    let (w, h) = (192usize, 96usize);
    let (back, over) = ramps(w, h);
    for (output, space) in [("rec709", "rec709"), ("pq", "pq"), ("hlg", "hlg")] {
        let mut st = Stage::new(w as u32, h as u32, pn_color::find_space(output).map_or(output, |s| s.id));
        let id = pn_color::find_space(space).map_or(space, |s| s.id);
        let (mb, ms) = (st.media("/back", w as u32, h as u32, id), st.media("/over", w as u32, h as u32, id));
        let (b2, o2) = (back.clone(), over.clone());
        let frames = move |n: &Need| Some(if n.path == "/back" { b2.clone() } else { o2.clone() });
        let o = st.opts();
        let under = st.clip(mb, 96, &json!({}));
        let plain = st.clip(ms, 96, &json!({}));
        // the two layers by themselves: code values of the output
        let (b, s) = (st.shot(&[&under], 3, &o, &frames), st.shot(&[&plain], 3, &o, &frames));
        let spread = |p: &Pic| p.px.iter().fold((9.0f32, -9.0f32), |x, c| (x.0.min(c[0]), x.1.max(c[0])));
        assert!(spread(&b).0 < 0.02 && spread(&b).1 > 0.9, "{output}: the ramp covers the range: {:?}", spread(&b));
        let mut checked = 0;
        for mode in BLEND_MODES.iter().filter(|m| !m.starts_with("stencil")) {
            for opacity in [100.0, 37.0] {
                let top = st.clip(ms, 96, &json!({"blend": mode, "opacity": opacity}));
                let got = st.shot(&[&under, &top], 3, &o, &frames);
                let (mut worst, mut n) = ((0.0, 0), 0usize);
                for i in 0..w * h {
                    let k = |p: &Pic| [p.px[i][0] as f64, p.px[i][1] as f64, p.px[i][2] as f64];
                    let (b, s, g) = (k(&b), k(&s), k(&got));
                    if unsure(mode, b, s) {
                        continue;
                    }
                    n += 1;
                    let m = formula(mode, b, s);
                    let a = opacity / 100.0;
                    for c in 0..3 {
                        let want = b[c] * (1.0 - a) + m[c] * a;
                        // what is divided by small numbers carries the error of its arguments
                        let slope = match *mode {
                            "divide" => (1.0 + want.abs()) / s[c].max(0.05),
                            "color_dodge" => 1.0 / (1.0 - s[c]).max(0.05),
                            "color_burn" => 1.0 / s[c].max(0.05),
                            "vivid_light" => 2.0 / (if s[c] < 0.5 { 2.0 * s[c] } else { 2.0 - 2.0 * s[c] }).max(0.05),
                            "hue" => 1.0 / sat(s).max(0.05),
                            "saturation" => 1.0 / sat(b).max(0.05),
                            "soft_light" => 2.0,
                            _ => 1.0,
                        };
                        let e = (g[c] - want).abs() / slope;
                        if e > worst.0 {
                            worst = (e, i)
                        }
                    }
                }
                assert!(n * 100 > w * h * 55, "{output} {mode}: only {n} pixels count");
                let p = |p: &Pic| p.px[worst.1];
                assert!(worst.0 < 2.2e-3, "{output} {mode} {opacity} %: off by {:.5} at {},{}: {:?} under {:?} gives {:?}, formula {:?}", worst.0, worst.1 % w, worst.1 / w, p(&b), p(&s), p(&got), formula(mode, [p(&b)[0] as f64, p(&b)[1] as f64, p(&b)[2] as f64], [p(&s)[0] as f64, p(&s)[1] as f64, p(&s)[2] as f64]));
                checked += 1;
            }
        }
        println!("{output}: {checked} comparisons of {} pixels", w * h);
    }
}
/// Stencils keep what is below by the coverage or by the light of what is above, in SDR and HDR.
#[test]
fn stencils_equal_their_formulas() {
    let (w, h) = (96usize, 48usize);
    let (back, over) = ramps(w, h);
    for output in ["rec709", "pq"] {
        let id = pn_color::find_space(output).map_or(output, |s| s.id);
        let mut st = Stage::new(w as u32, h as u32, id);
        let (mb, ms) = (st.media("/back", w as u32, h as u32, id), st.media("/over", w as u32, h as u32, id));
        let (b2, o2) = (back.clone(), over.clone());
        let frames = move |n: &Need| Some(if n.path == "/back" { b2.clone() } else { o2.clone() });
        let o = RenderOpts { transparent: true, ..st.opts() };
        let under = st.clip(mb, 96, &json!({}));
        let plain = st.clip(ms, 96, &json!({}));
        let (b, s) = (st.shot(&[&under], 3, &o, &frames), st.shot(&[&plain], 3, &o, &frames));
        for (mode, opacity) in [("stencil_alpha", 40.0f32), ("stencil_luma", 100.0), ("stencil_luma", 55.0)] {
            let top = st.clip(ms, 96, &json!({"blend": mode, "opacity": opacity}));
            let got = st.shot(&[&under, &top], 3, &o, &frames);
            let mut worst = 0.0f32;
            for i in 0..w * h {
                let y = luma(s.px[i]).clamp(0.0, 1.0);
                let k = opacity / 100.0 * if mode == "stencil_luma" { y } else { 1.0 };
                for c in 0..4 {
                    worst = worst.max((got.px[i][c] - b.px[i][c] * k).abs());
                }
            }
            assert!(worst < 2e-3, "{output} {mode} {opacity}: {worst}");
        }
    }
}
/// A layer over a layer is a straight mix by opacity times coverage: on ramps, at soft alpha edges, over nothing, over a half transparent one.
#[test]
fn opacity_and_alpha_mix_linearly() {
    let (w, h) = (128usize, 64usize);
    let mut st = Stage::new(w as u32, h as u32, "rec709");
    let (mb, ms) = (st.media("/back", w as u32, h as u32, "rec709"), st.media("/over", w as u32, h as u32, "rec709"));
    let t = |i: usize, n: usize| (i as f32 + 0.5) / n as f32;
    let back = rgba(w, h, move |x, _| [t(x, w), 1.0 - t(x, w), 0.4, 1.0]);
    // coverage goes from 0 to 1 over the height, with an edge of one pixel; stored straight
    let cover = move |x: usize, y: usize| if x < w / 2 { t(y, h) } else { (y >= h / 2) as u8 as f32 };
    let over = rgba(w, h, move |x, y| [0.9, t(x, w), 0.1, cover(x, y)]);
    let solid = rgba(w, h, move |x, _| [0.9, t(x, w), 0.1, 1.0]);
    let half = rgba(w, h, move |x, _| [t(x, w), 0.5, 0.2, 0.5]);
    let o = RenderOpts { transparent: true, ..st.opts() };
    let under = st.clip(mb, 96, &json!({}));
    let one = {
        let (b, s) = (back.clone(), solid.clone());
        move |n: &Need| Some(if n.path == "/back" { b.clone() } else { s.clone() })
    };
    let plain = st.clip(ms, 96, &json!({}));
    let (b, s) = (st.shot(&[&under], 3, &o, &one), st.shot(&[&plain], 3, &o, &one));
    for opacity in [100.0f32, 80.0, 50.0, 12.5, 1.0, 0.0] {
        let top = st.clip(ms, 96, &json!({"opacity": opacity}));
        for alpha in [false, true] {
            let fr = {
                let (b, s) = (back.clone(), if alpha { over.clone() } else { solid.clone() });
                move |n: &Need| Some(if n.path == "/back" { b.clone() } else { s.clone() })
            };
            let got = st.shot(&[&under, &top], 3, &o, &fr);
            let alone = st.shot(&[&top], 3, &o, &fr);
            let (mut worst, mut lone) = (0.0f32, 0.0f32);
            for i in 0..w * h {
                let a = opacity / 100.0 * if alpha { cover(i % w, i / w) } else { 1.0 };
                for c in 0..3 {
                    worst = worst.max((got.px[i][c] - (b.px[i][c] * (1.0 - a) + s.px[i][c] * a)).abs());
                    // alone it is premultiplied
                    lone = lone.max((alone.px[i][c] - s.px[i][c] * a).abs());
                }
                worst = worst.max((got.px[i][3] - 1.0).abs());
                lone = lone.max((alone.px[i][3] - a).abs());
            }
            assert!(worst < 1.6e-3 && lone < 1.6e-3, "{opacity} % alpha {alpha}: {worst} {lone}");
        }
        // over something half transparent: Porter-Duff over
        let fr = {
            let (b, s) = (half.clone(), over.clone());
            move |n: &Need| Some(if n.path == "/back" { b.clone() } else { s.clone() })
        };
        let base = st.shot(&[&under], 3, &o, &fr);
        let got = st.shot(&[&under, &top], 3, &o, &fr);
        let mut worst = 0.0f32;
        for i in 0..w * h {
            let a = opacity / 100.0 * cover(i % w, i / w);
            for c in 0..4 {
                let sc = if c == 3 { 1.0 } else { s.px[i][c] };
                worst = worst.max((got.px[i][c] - (base.px[i][c] * (1.0 - a) + sc * a)).abs());
            }
        }
        assert!(worst < 1.6e-3, "{opacity} % over half: {worst}");
    }
}
/// The picture of every frame of a fade is the mix that the curve says in the middle of that frame.
#[test]
fn fades_follow_their_curves() {
    let mut st = Stage::new(32, 32, "rec709");
    let (mb, ms) = (st.media("/back", 32, 32, "rec709"), st.media("/over", 32, 32, "rec709"));
    let (dark, light) = (rgba(32, 32, |_, _| [0.2, 0.3, 0.1, 1.0]), rgba(32, 32, |_, _| [0.9, 0.5, 0.7, 1.0]));
    let frames = move |n: &Need| Some(if n.path == "/back" { dark.clone() } else { light.clone() });
    let o = st.opts();
    let under = st.clip(mb, 96, &json!({}));
    let plain = st.clip(ms, 96, &json!({}));
    let (b, s) = (st.shot(&[&under], 3, &o, &frames).at(16, 16), st.shot(&[&plain], 3, &o, &frames).at(16, 16));
    let curves: [(&str, fn(f64) -> f64); 4] = [("linear", |x| x), ("s_curve", |x| x * x * (3.0 - 2.0 * x)), ("exponential", |x| x * x), ("logarithmic", f64::sqrt)];
    for (name, g) in curves {
        for (fin, fout, opacity) in [(24i64, 12i64, 100.0f64), (1, 0, 100.0), (7, 60, 60.0)] {
            let mut c = st.clip(ms, 96, &json!({"fade_curve": name, "opacity": opacity}));
            (c.fade_in, c.fade_out) = (f(fin), f(fout));
            for n in (0..96).filter(|n| *n < 26 || *n > 30) {
                let x = |d: f64, len: i64| if len > 0 { g((d / len as f64).clamp(0.0, 1.0)) } else { 1.0 };
                let a = opacity / 100.0 * x(n as f64 + 0.5, fin) * x(96.0 - n as f64 - 0.5, fout);
                let got = st.shot(&[&under, &c], n, &o, &frames).at(16, 16);
                for k in 0..3 {
                    let want = b[k] as f64 * (1.0 - a) + s[k] as f64 * a;
                    assert!((got[k] as f64 - want).abs() < 1.5e-3, "{name} {fin}/{fout} frame {n}: {} want {want}", got[k]);
                }
            }
        }
    }
}
/// A picture whose opacity has keyframes: at every frame it is mixed by the value that the keyframes have there (straight, held, eased), alone with
/// its alpha and over another, times a fade that lies over it. The curve is worked out here, not by the renderer.
#[test]
fn opacity_follows_its_keyframes() {
    let mut st = Stage::new(64, 32, "rec709");
    let (mb, ms) = (st.media("/back", 64, 32, "rec709"), st.media("/over", 64, 32, "rec709"));
    let (dark, light) = (rgba(64, 32, |_, _| [0.2, 0.3, 0.1, 1.0]), rgba(64, 32, |x, _| [0.9, (x as f32 + 0.5) / 64.0, 0.7, 1.0]));
    let frames = move |n: &Need| Some(if n.path == "/back" { dark.clone() } else { light.clone() });
    let o = RenderOpts { transparent: true, ..st.opts() };
    let (under, plain) = (st.clip(mb, 96, &json!({})), st.clip(ms, 96, &json!({})));
    let (b, s) = (st.shot(&[&under], 3, &o, &frames), st.shot(&[&plain], 3, &o, &frames));
    // frame, value, how it goes on
    let ease = [0.9f32, 0.1, 0.2, 1.0];
    let keys: [(i64, f64, Interp); 5] = [(8, 0.0, Interp::Linear), (28, 100.0, Interp::Hold), (40, 25.0, Interp::Bezier), (64, 90.0, Interp::Linear), (72, 10.0, Interp::Linear)];
    let value = |n: f64| -> f64 {
        if n <= keys[0].0 as f64 {
            return keys[0].1;
        }
        let Some(i) = keys.windows(2).position(|w| n < w[1].0 as f64) else { return keys[4].1 };
        let (p, q) = (keys[i], keys[i + 1]);
        let x = (n - p.0 as f64) / (q.0 - p.0) as f64;
        let k = match p.2 {
            Interp::Hold => 0.0,
            Interp::Bezier => {
                // the cubic through 0,0 and 1,1 with these handles, by halving
                let (x1, y1, x2, y2) = (ease[0] as f64, ease[1] as f64, ease[2] as f64, ease[3] as f64);
                let at = |a: f64, b: f64, u: f64| 3.0 * a * u * (1.0 - u).powi(2) + 3.0 * b * u * u * (1.0 - u) + u.powi(3);
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..60 {
                    let m = (lo + hi) / 2.0;
                    if at(x1, x2, m) < x { lo = m } else { hi = m }
                }
                at(y1, y2, lo)
            }
            _ => x,
        };
        p.1 + (q.1 - p.1) * k
    };
    let mut c = st.clip(ms, 96, &json!({}));
    let list = keys.iter().map(|(n, v, i)| Keyframe { ease, ..Keyframe::new(c.local_time(c.start + f(*n)), *v as f32).with(*i) }).collect();
    c.video.set_keys(schemas::clip_video(), "opacity", list).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for (fin, fout) in [(0i64, 0i64), (20, 10)] {
        (c.fade_in, c.fade_out) = (f(fin), f(fout));
        for n in 0..96 {
            let x = |d: f64, len: i64| if len > 0 { (d / len as f64).clamp(0.0, 1.0) } else { 1.0 };
            let a = value(n as f64) / 100.0 * x(n as f64 + 0.5, fin) * x(96.0 - n as f64 - 0.5, fout);
            seen.insert((a * 1000.0) as i64);
            let (over, alone) = (st.shot(&[&under, &c], n, &o, &frames), st.shot(&[&c], n, &o, &frames));
            for (x, y) in [(5, 5), (32, 16), (60, 30)] {
                let (got, lone, b, s) = (over.at(x, y), alone.at(x, y), b.at(x, y), s.at(x, y));
                for k in 0..3 {
                    let want = b[k] as f64 * (1.0 - a) + s[k] as f64 * a;
                    assert!((got[k] as f64 - want).abs() < 1.6e-3, "frame {n}, fades {fin}/{fout}: {} want {want} ({a})", got[k]);
                    assert!((lone[k] as f64 - s[k] as f64 * a).abs() < 1.6e-3 && (lone[3] as f64 - a).abs() < 1.6e-3, "alone, frame {n}: {lone:?}, alpha {a}");
                }
            }
        }
    }
    assert!(seen.len() > 60, "{} different values", seen.len());
}
/// Crops are exact to the pixel, whatever lies around; the soft edge is a straight ramp of its width, centred on the edge.
#[test]
fn crops_are_exact_and_soft_edges_are_ramps() {
    let (w, h) = (160usize, 90usize);
    let mut st = Stage::new(w as u32, h as u32, "rec709");
    let m = st.media("/over", w as u32, h as u32, "rec709");
    let white = rgba(w, h, |_, _| [1.0; 4]);
    let frames = move |_: &Need| Some(white.clone());
    let o = RenderOpts { transparent: true, ..st.opts() };
    let ramp = |d: f32, soft: f32| (d / soft.max(1.0) + 0.5).clamp(0.0, 1.0);
    for soft in [0.0f32, 1.0, 8.0, 20.0] {
        for (l, r, t, b) in [(24.0f32, 16.0f32, 10.0f32, 20.0f32), (0.0, 0.0, 12.0, 12.0), (33.0, 0.0, 0.0, 0.0), (40.25, 8.5, 3.75, 11.0)] {
            let c = st.clip(m, 96, &json!({"crop": [l, r, t, b], "crop_soft": soft}));
            let p = st.shot(&[&c], 3, &o, &frames);
            let mut worst = (0.0f32, 0, 0);
            for y in 0..h {
                for x in 0..w {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let want = ramp(px - l, soft) * ramp(w as f32 - r - px, soft) * ramp(py - t, soft) * ramp(h as f32 - b - py, soft);
                    let e = (p.at(x, y)[3] - want).abs();
                    if e > worst.0 {
                        worst = (e, x, y)
                    }
                }
            }
            assert!(worst.0 < 2e-3, "soft {soft} crop {:?}: {worst:?}", (l, r, t, b));
        }
    }
    // the crop goes with the picture: half size, moved
    let c = st.clip(m, 96, &json!({"crop": [40, 40, 0, 0], "zoom": [0.5, 0.5], "position": [10, 5]}));
    let p = st.shot(&[&c], 3, &o, &frames);
    let on: Vec<usize> = (0..w).filter(|x| p.at(*x, h / 2 + 5)[3] > 0.5).collect();
    assert_eq!((on.first(), on.last()), (Some(&(80 + 10 - 20)), Some(&(80 + 10 + 20 - 1))));
}
/// A crop that stays: the same area of the frame whatever the picture does inside of it, with the same soft edge; also at another size, with
/// effects, on an adjustment clip.
#[test]
fn a_crop_can_stay_in_the_frame() {
    let (w, h) = (160usize, 90usize);
    let mut st = Stage::new(w as u32, h as u32, "rec709");
    let m = st.media("/over", w as u32, h as u32, "rec709");
    let mb = st.media("/back", w as u32, h as u32, "rec709");
    let grid = rgba(w, h, |x, y| if (x / 10 + y / 10) % 2 == 0 { [0.9, 0.2, 0.2, 1.0] } else { [0.2, 0.2, 0.9, 1.0] });
    let frames = move |_: &Need| Some(grid.clone());
    let o = RenderOpts { transparent: true, ..st.opts() };
    let ramp = |d: f32, soft: f32| (d / soft.max(1.0) + 0.5).clamp(0.0, 1.0);
    let (l, r, t, b) = (30.0f32, 20.0f32, 12.0f32, 8.0f32);
    for soft in [0.0f32, 9.0] {
        for place in [json!({}), json!({"zoom": [2, 2]}), json!({"zoom": [2, 2], "position": [33, -12], "rotation": 7})] {
            for fx in [false, true] {
                let mut v = place.clone();
                let mut free = st.clip(m, 96, &v);
                v["crop"] = json!([l, r, t, b]);
                v["crop_soft"] = json!(soft);
                v["crop_stays"] = json!(true);
                let mut c = st.clip(m, 96, &v);
                if fx {
                    // effects come after the crop, as they do after one that goes with the picture: one that looks at each pixel alone shows its edge
                    (c.fx, free.fx) = (vec![effect("tint", json!({}))], vec![effect("tint", json!({}))])
                }
                let (got, whole) = (st.shot(&[&c], 3, &o, &frames), st.shot(&[&free], 3, &o, &frames));
                let mut worst = (0.0f32, 0, 0);
                for y in 0..h {
                    for x in 0..w {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let k = ramp(px - l, soft) * ramp(w as f32 - r - px, soft) * ramp(py - t, soft) * ramp(h as f32 - b - py, soft);
                        for q in 0..4 {
                            let e = (got.at(x, y)[q] - whole.at(x, y)[q] * k).abs();
                            if e > worst.0 {
                                worst = (e, x, y)
                            }
                        }
                    }
                }
                assert!(worst.0 < 4e-3, "soft {soft} {place} fx {fx}: {worst:?}");
            }
        }
    }
    // twice the size: the same place
    let c = st.clip(m, 96, &json!({"crop": [l, r, t, b], "crop_stays": true, "zoom": [1.5, 1.5]}));
    let p = st.shot(&[&c], 3, &RenderOpts { transparent: true, ..opts(2 * w as u32, 2 * h as u32) }, &frames);
    let on: Vec<usize> = (0..2 * w).filter(|x| p.at(*x, h)[3] > 0.5).collect();
    assert_eq!((on.first(), on.last()), (Some(&60), Some(&(2 * w - 41))));
    // what an adjustment clip does stays inside of it
    let under = st.clip(mb, 96, &json!({}));
    let mut adj = Clip { kind: ClipKind::Adjustment, media: 0, ..st.clip(0, 96, &json!({"crop": [l, r, t, b], "crop_stays": true, "position": [40, 0]})) };
    let mut n = Node { id: st.p.new_id(), ..Default::default() };
    n.params.set_f(schemas::node(), "exposure", -3.0).unwrap();
    adj.grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
    let (base, got) = (st.shot(&[&under], 3, &o, &frames), st.shot(&[&under, &adj], 3, &o, &frames));
    let changed = |x: usize, y: usize| (0..3).any(|c| (base.at(x, y)[c] - got.at(x, y)[c]).abs() > 0.02);
    assert!(changed(45, 45) && changed(w - 30, 45) && !changed(25, 45) && !changed(w - 15, 45) && !changed(80, 5) && !changed(80, h - 4));
}
/// A picture of every mode, to be looked at: target/scratch/fx/blend_modes_*.png.
#[test]
fn a_sheet_of_every_mode() {
    let (w, h) = (320usize, 180usize);
    for output in ["rec709", "pq"] {
        let id = pn_color::find_space(output).map_or(output, |s| s.id);
        let mut st = Stage::new(w as u32, h as u32, id);
        let (mb, ms) = (st.media("/back", w as u32, h as u32, "rec709"), st.media("/over", w as u32, h as u32, "rec709"));
        let back = frame_rgba(&Pic::from_fn(w, h, |x, y, _, _| { let c = vista(x, y, 1.0 / h as f32); [c[0], c[1], c[2], 1.0] }));
        let over = frame_rgba(&Pic::from_fn(w, h, |x, y, _, _| { let (c, a) = figure(x, y, 1.0 / h as f32); let k = x / 1.78; let g = [k, 1.0 - k, y]; [0, 1, 2, 3].map(|i| if i == 3 { 1.0 } else { c[i] * a + g[i] * (1.0 - a) }) }));
        let frames = move |n: &Need| Some(if n.path == "/back" { back.clone() } else { over.clone() });
        let o = st.opts();
        let under = st.clip(mb, 96, &json!({}));
        let mut sheet = Sheet::new(5, w, h);
        let mut seen: Vec<Pic> = vec![];
        for mode in BLEND_MODES {
            let top = st.clip(ms, 96, &json!({"blend": mode}));
            let p = st.shot(&[&under, &top], 3, &o, &frames);
            assert!(p.finite(), "{output} {mode}");
            // no two modes are the same picture
            assert!(seen.iter().all(|q| max_diff(q, &p) > 0.02), "{output} {mode} looks like another mode");
            sheet.add(format!("{mode} {output}"), &p);
            seen.push(p);
        }
        println!("{}", sheet.save(&format!("blend_modes_{output}")).display());
    }
}
