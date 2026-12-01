//! cm-working-space, "grading tools are space-aware": limits of tone are the same light in every log  9.4). The tools that work on
//! a point have their formulas in `grade_reference.rs`; here are those that look around (midtone detail, sharpening), and that tones rise in every log.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const DI: &str = "davinci-intermediate";
fn di(l: f64) -> f64 {
    if l > 0.00262409 { ((l + 0.0075).log2() + 7.0) * 0.07329248 } else { l * 10.44426855 }
}
fn di_light(c: f64) -> f64 {
    if c > 0.02740668 { (c / 0.07329248 - 7.0).exp2() - 0.0075 } else { c / 10.44426855 }
}
/// Code of a light.
fn code(space: &str, l: f64) -> f64 {
    match space {
        DI => di(l),
        "acescct" => if l > 0.0078125 { (l.log2() + 9.72) / 17.52 } else { 10.5402377416545 * l + 0.0729055341958355 },
        "acescc" => ((if l >= (-15f64).exp2() { l } else { (-16f64).exp2() + l.max(0.0) / 2.0 }).log2() + 9.72) / 17.52,
        _ => if l >= 0.01125 { (420.0 + ((l + 0.01) / 0.19).log10() * 261.5) / 1023.0 } else { (l * (171.2102946929 - 95.0) / 0.01125 + 95.0) / 1023.0 },
    }
}
/// What a node makes of codes of the space that it works in, as 32-bit floats.
fn node(space: &str, pic: &Pic, v: &Value) -> Pic {
    let (w, h) = (pic.w as u32, pic.h as u32);
    let mut s = Setup::space(w, h, space);
    (s.p.color.working, s.p.color.output, s.p.color.drt) = (space.into(), space.into(), "none".into());
    let mut n = Node { id: 900, ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        n.params.set_json(schemas::node(), k, x, None).unwrap()
    }
    s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: 900, ..Default::default() }));
    let (p, q) = s.build();
    let f = frame_rgba(pic);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(w, h) });
    Pic::from_image(&render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0)
}
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
const SPACES: [&str; 4] = [DI, "acescct", "acescc", "slog3-sgamut3cine"];
/// How much more a small wave (`high` codes, no whole number of pixels) on a grey of this light has after the node.
fn gain(space: &str, l: f64, high: f64, v: &Value) -> f64 {
    let period = 6.37;
    let base = code(space, l);
    let wave = |x: i32| (x as f64 / period * std::f64::consts::TAU).sin();
    let pic = Pic::from_fn(512, 64, |_, _, x, _| {
        let c = (base + high * wave(x)) as f32;
        [c, c, c, 1.0]
    });
    let mean = |p: &Pic| (64..448).map(|x| p.at(x as usize, 32)[1] as f64 * wave(x)).sum::<f64>() / (64..448).map(|x| wave(x) * wave(x)).sum::<f64>();
    mean(&node(space, &pic, v)) / mean(&pic) - 1.0
}
/// The gain at every light against that at grey: as much in every log as in DaVinci Intermediate (to 0.04), and as the formula has it (to 0.14: pictures of nodes
/// are half floats, whose steps are a tenth of what is added here).
fn weighs(lights: &[f64], v: Value, weight: impl Fn(f64) -> f64) {
    let of = |space: &str| -> Vec<f64> {
        let whole = gain(space, 0.18, 0.015, &v);
        assert!(whole > 0.05, "{space}: {whole}");
        lights.iter().map(|l| gain(space, *l, 0.015, &v) / whole).collect()
    };
    let first = of(DI);
    for space in SPACES {
        for ((l, is), there) in lights.iter().zip(of(space)).zip(&first) {
            let want = weight(*l) / weight(0.18);
            println!("{space:<20} {l:>7}: {is:.3}, {want:.3}");
            assert!((is - there).abs() < 0.04, "{space}: light {l} gains {is:.3} of what grey does, in {DI} {there:.3}");
            assert!((is - want).abs() < 0.14, "{space}: light {l} gains {is:.3} of what grey does, the formula has {want:.3}");
        }
    }
}
/// Midtone detail: deep shadows and lights are left alone by their light: `sm(0, 0.18, d) (1 − sm(0.72, 1, d))` of the code that DaVinci Intermediate has for it, in
/// every log as much.
#[test]
fn midtone_detail_is_of_the_same_tones_in_every_log() {
    weighs(&[0.0015, 0.004, 0.01, 0.02, 0.05, 0.18, 1.0, 4.0, 20.0, 45.0], json!({"mid_detail": 100}), |l| smooth(0.0, 0.18, di(l)) * (1.0 - smooth(0.72, 1.0, di(l))));
}
/// Sharpening is weaker in black: `sm(−0.02, 0.12, d)`.
#[test]
fn sharpening_spares_the_same_blacks_in_every_log() {
    weighs(&[0.001, 0.003, 0.006, 0.01, 0.02, 0.18, 4.0], json!({"sharpen": 20, "sharpen_radius": 2}), |l| smooth(-0.02, 0.12, di(l)));
}
/// Log wheels that take away as much as they can: the tone rises by 0.15 of its input everywhere, in every log; and the soft clip ends at the same light.
#[test]
fn tones_rise_in_every_log() {
    for space in SPACES {
        let ramp = Pic::from_fn(1024, 4, |_, _, x, _| {
            let c = (x as f32 + 0.5) / 1024.0;
            [c, c, c, 1.0]
        });
        for v in [
            json!({"log_shadow": [0, 0, 0, 0.3]}),
            json!({"log_high": [0, 0, 0, -0.35]}),
            json!({"log_shadow": [0, 0, 0, 0.2], "log_mid": [0, 0, 0, -0.1], "log_high": [0, 0, 0, -0.3]}),
            json!({"log_shadow": [0, 0, 0, 0.25], "log_high": [0, 0, 0, -0.25], "log_low_range": 0.5, "log_high_range": 0.5}),
        ] {
            let p = node(space, &ramp, &v);
            let rise = |x: usize| (p.at(x, 2)[0] - p.at(x - 8, 2)[0]) as f64 / (8.0 / 1024.0);
            let (least, x) = (8..1024).step_by(8).map(|x| (rise(x), x)).fold((f64::MAX, 0), |m, x| if x.0 < m.0 { x } else { m });
            assert!(least > 0.14, "{space} {v}: a tone rises by {least:.3} of its input at {:.3}: {} to {}", x as f64 / 1024.0, p.at(x - 8, 2)[0], p.at(x, 2)[0]);
        }
        // what is lighter than any camera ends at the same light
        let (light, top) = (5e4, |d: f64| 0.5 + 0.5 * (1.0 - ((0.5 - d) / 0.5).exp()));
        let c = code(space, light) as f32;
        let p = node(space, &Pic::flat(64, 16, [c, c, c, 1.0]), &json!({"soft_high": 100}));
        let want = code(space, di_light(top(di(light))));
        assert!((p.at(32, 8)[0] as f64 - want).abs() < 1e-3, "{space}: ends at {}, the light it has to end at is {want}", p.at(32, 8)[0]);
    }
}
