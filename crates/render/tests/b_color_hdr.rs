//! HDR against the standards (tier B of cm): nits of ST 2084 from patch to patch, the OETF and the OOTF of BT.2100 for displays of several peaks, the light of a
//! neutral grade in both working spaces. The formulas are written out here.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

type C = [f64; 3];
fn pq(nits: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let y = (nits / 10_000.0f64).max(0.0).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
}
fn pq_nits(code: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let p = code.max(0.0).powf(1.0 / m2);
    10_000.0 * ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1)
}
/// BT.2100: scene light of an HLG signal, and what a display of `peak` makes of it.
fn hlg_scene(v: f64) -> f64 {
    let (a, b) = (0.178_832_77, 1.0 - 4.0 * 0.178_832_77);
    let c = 0.5 - a * (4.0 * a as f64).ln();
    if v <= 0.5 { v * v / 3.0 } else { (((v - c) / a).exp() + b) / 12.0 }
}
fn hlg_code(e: f64) -> f64 {
    let (a, b) = (0.178_832_77, 1.0 - 4.0 * 0.178_832_77);
    let c = 0.5 - a * (4.0 * a as f64).ln();
    if e <= 1.0 / 12.0 { (3.0 * e).sqrt() } else { a * (12.0 * e - b).ln() + c }
}
fn gamma(peak: f64) -> f64 {
    1.2 + 0.42 * (peak / 1000.0).log10()
}
const BT2020: C = [0.2627, 0.6780, 0.0593];
fn ootf(code: C, peak: f64) -> C {
    let e = code.map(hlg_scene);
    let y: f64 = (0..3).map(|k| BT2020[k] * e[k]).sum();
    e.map(|x| peak * y.max(1e-12).powf(gamma(peak) - 1.0) * x)
}
/// The middle of a flat picture of this code in `src`, in codes of `out` (32 bits), with and without a neutral node.
fn through(src: &str, out: &str, peak: f32, working: &str, node: bool, v: C) -> C {
    let mut s = Setup::space(16, 16, src);
    (s.p.color.output, s.p.color.peak_nits, s.p.color.working) = (out.into(), peak, working.into());
    if node {
        s.clip.grade = Some(Arc::new(Grade { nodes: vec![Node { id: 900, ..Default::default() }], output: 900, ..Default::default() }));
    }
    let (p, q) = s.build();
    let f = frame_rgba(&Pic::flat(16, 16, [v[0] as f32, v[1] as f32, v[2] as f32, 1.0]));
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(16, 16) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    let c = i.px[8 * 16 + 8];
    [c[0] as f64, c[1] as f64, c[2] as f64]
}
/// What a picture of half floats has for a code.
fn half(v: f64) -> f64 {
    half::f16::from_f64(v).to_f64()
}
/// cm-hdr-pq, criterion: patches of 1 to 10,000 nits come out with their light within half a percent, plain and through a neutral node, in both working spaces.
#[test]
fn nit_patches_keep_their_light() {
    let mut worst = (0.0, String::new());
    for (working, node) in [("davinci-intermediate", false), ("davinci-intermediate", true), ("acescct", true)] {
        for nits in [1.0, 5.0, 10.0, 48.0, 100.0, 203.0, 400.0, 1000.0, 2000.0, 4000.0, 10_000.0] {
            let code = half(pq(nits));
            let got = through("pq", "pq", 10_000.0, working, node, [code; 3]).map(pq_nits);
            for g in got {
                let d = (g / pq_nits(code) - 1.0).abs();
                if d > worst.0 {
                    worst = (d, format!("{nits} nits in {working}, node {node}: {got:?}"));
                }
            }
        }
    }
    assert!(worst.0 < 0.005, "{:.4}: {}", worst.0, worst.1);
}
/// cm-hdr-hlg: what is written for a display of 400 to 2000 nits has on that display, by the OOTF of BT.2100 with the system gamma of its peak, the light that the
/// picture has in nits; greys and colours.
#[test]
fn hlg_is_for_the_peak_of_its_display() {
    for peak in [400.0f32, 600.0, 1000.0, 2000.0] {
        for c in [[1.0, 1.0, 1.0], [10.0, 10.0, 10.0], [100.0, 100.0, 100.0], [80.0, 20.0, 5.0], [5.0, 60.0, 10.0], [10.0, 15.0, 70.0]] {
            let code = c.map(|n| half(pq(n)));
            let got = ootf(through("pq", "hlg", peak, "davinci-intermediate", false, code), peak as f64);
            for k in 0..3 {
                let want = pq_nits(code[k]);
                assert!((got[k] - want).abs() < 0.01 * want + 0.02, "{peak}: {c:?} is {got:?}");
            }
        }
    }
    // the same signal is other light on another display: the gamma is in it
    assert!((gamma(400.0) - 1.0329).abs() < 1e-3 && (gamma(2000.0) - 1.3264).abs() < 1e-3);
}
/// cm-hdr-hlg, criterion: points of the OETF and of the OOTF to 1e-4, as they are worked out for every code.
#[test]
fn points_of_bt_2100_are_exact() {
    for i in 0..=4096 {
        let v = i as f64 / 4096.0;
        assert!((pn_color::hlg_inv_oetf(v) - hlg_scene(v)).abs() < 1e-6, "{v}");
        assert!((pn_color::hlg_oetf(hlg_scene(v)) - v).abs() < 1e-6 && (hlg_code(hlg_scene(v)) - v).abs() < 1e-6, "{v}");
    }
    for peak in [400.0, 500.0, 1000.0, 1500.0, 2000.0] {
        assert!((pn_color::hlg_gamma(peak) - gamma(peak)).abs() < 1e-9);
        for code in [[0.1, 0.1, 0.1], [0.5, 0.5, 0.5], [0.75, 0.75, 0.75], [1.0, 1.0, 1.0], [0.75, 0.2, 0.1], [0.1, 0.6, 0.3], [0.2, 0.1, 0.9]] {
            let light = ootf(code, peak);
            // and back: scene light of these nits
            let back = pn_color::hlg_scene(light, peak, BT2020);
            for k in 0..3 {
                assert!((back[k] - hlg_scene(code[k])).abs() < 1e-4, "{peak} {code:?}: {back:?}");
            }
        }
    }
}
/// cm-working-space, criterion: camera pictures through a neutral grade are the same picture whichever space the grade works in, SDR and PQ.
#[test]
fn a_neutral_grade_is_the_same_in_every_working_space() {
    for src in ["slog3-sgamut3cine", "nlog", "dlog-dgamut", "applelog", "hlg"] {
        for (out, peak) in [("rec709", 100.0f32), ("pq", 1000.0)] {
            for c in [[0.1, 0.1, 0.1], [0.41, 0.41, 0.41], [0.6, 0.6, 0.6], [0.85, 0.85, 0.85], [0.7, 0.3, 0.2], [0.25, 0.65, 0.3], [0.2, 0.3, 0.8], [0.9, 0.85, 0.2]] {
                let v = c.map(half);
                let plain = through(src, out, peak, "davinci-intermediate", false, v);
                for working in ["davinci-intermediate", "acescct"] {
                    let got = through(src, out, peak, working, true, v);
                    for k in 0..3 {
                        assert!((got[k] - plain[k]).abs() < 1.5e-3, "{src} in {out}: {c:?} is {got:?} through {working}, {plain:?} without");
                    }
                }
            }
        }
    }
}
