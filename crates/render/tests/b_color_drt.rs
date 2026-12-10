//! The rendering that keeps the hue of the light (tier S, cm-drt): the picture of the GPU, measured in OKLab by formulas written out here.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_render::*;

type C = [f64; 3];
type M = [C; 3];
fn mul(m: &M, v: C) -> C {
    std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum())
}
fn mm(a: &M, b: &M) -> M {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
fn inverse(m: &M) -> M {
    let c = |i: usize, j: usize| {
        let (a, b, p, q) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        m[a][p] * m[b][q] - m[a][q] * m[b][p]
    };
    let d: f64 = (0..3).map(|j| m[0][j] * c(0, j)).sum();
    std::array::from_fn(|i| std::array::from_fn(|j| c(j, i) / d))
}
/// Light of three primaries (white D65) -> XYZ.
fn xyz(p: [[f64; 2]; 3]) -> M {
    let of = |q: [f64; 2]| [q[0] / q[1], 1.0, (1.0 - q[0] - q[1]) / q[1]];
    let m: M = std::array::from_fn(|i| std::array::from_fn(|k| of(p[k])[i]));
    let s = mul(&inverse(&m), of([0.3127, 0.3290]));
    std::array::from_fn(|i| std::array::from_fn(|k| m[i][k] * s[k]))
}
const BT709: [[f64; 2]; 3] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]];
const BT2020: [[f64; 2]; 3] = [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]];
const P3: [[f64; 2]; 3] = [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]];
/// DaVinci Wide Gamut.
const WIDE: [[f64; 2]; 3] = [[0.8, 0.313], [0.1682, 0.9877], [0.079, -0.1155]];
/// OKLab (B. Ottosson 2020) of XYZ: lightness, chroma, hue in degrees.
fn oklch(v: C) -> C {
    let cones = [[0.8189330101, 0.3618667424, -0.1288597137], [0.0329845436, 0.9293118715, 0.0361456387], [0.0482003018, 0.2643662691, 0.6338517070]];
    let lab = [[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]];
    let [l, a, b] = mul(&lab, mul(&cones, v).map(f64::cbrt));
    [l, a.hypot(b), b.atan2(a).to_degrees()]
}
/// What the GPU makes of colours in DaVinci Wide Gamut / Intermediate, in codes of the output; one colour per patch of 8 x 8.
fn shown(drt: &str, out: &str, peak: f32, light: &[C]) -> Vec<C> {
    shown_with(drt, 1.0, out, peak, light)
}
fn shown_with(drt: &str, contrast: f32, out: &str, peak: f32, light: &[C]) -> Vec<C> {
    shown_by(drt, contrast, out, peak, light, |_| {})
}
fn shown_by(drt: &str, contrast: f32, out: &str, peak: f32, light: &[C], more: impl FnOnce(&mut Setup)) -> Vec<C> {
    let di = |l: f64| if l > 0.00262409 { ((l + 0.0075).log2() + 7.0) * 0.07329248 } else { l * 10.44426855 };
    let (w, h) = (128usize, light.len().div_ceil(16) * 8);
    let mut s = Setup::space(w as u32, h as u32, "davinci-intermediate");
    (s.p.color.output, s.p.color.peak_nits, s.p.color.drt, s.p.color.contrast) = (out.into(), peak, drt.into(), contrast);
    more(&mut s);
    let (p, q) = s.build();
    let mut pic = Pic::new(w, h);
    for y in 0..h {
        for x in 0..w {
            if let Some(l) = light.get(y / 8 * 16 + x / 8) {
                let c = l.map(|v| di(v) as f32);
                pic.px[y * w + x] = [c[0], c[1], c[2], 1.0]
            }
        }
    }
    let f = frame_rgba(&pic);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(w as u32, h as u32) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    (0..light.len()).map(|k| i.px[(k / 16 * 8 + 4) * w + k % 16 * 8 + 4]).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect()
}
/// Light of the display, 1 = its peak (HLG: the light before its system gamma, which is brightness alone).
fn lit(out: &str, peak: f64, v: f64) -> f64 {
    match out {
        "rec709-g24" => v.max(0.0).powf(2.4),
        "display-p3" => if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) },
        "pq" => {
            let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
            let p = v.max(0.0).powf(1.0 / m2);
            10_000.0 * ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1) / peak
        }
        _ => {
            let (a, b) = (0.178_832_77f64, 1.0 - 4.0 * 0.178_832_77);
            let c = 0.5 - a * (4.0 * a).ln();
            if v <= 0.5 { v * v / 3.0 } else { (((v - c) / a).exp() + b) / 12.0 }
        }
    }
}
const OUTS: [(&str, f64, [[f64; 2]; 3]); 5] = [("rec709-g24", 100.0, BT709), ("display-p3", 100.0, P3), ("pq", 1000.0, BT2020), ("pq", 4000.0, BT2020), ("hlg", 1000.0, BT2020)];
/// Primaries and their mixtures of BT.709 and of BT.2020, and the colours of a ColorChecker (linear BT.709), from three stops under to four over grey.
fn colours() -> Vec<C> {
    let pure = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 0.0]];
    let checker = [
        [0.1727, 0.0844, 0.0578], [0.5459, 0.3009, 0.2203], [0.1111, 0.1946, 0.3403], [0.0998, 0.1501, 0.0526], [0.2281, 0.2176, 0.4384], [0.1303, 0.5117, 0.4051],
        [0.7141, 0.2044, 0.0260], [0.0648, 0.1022, 0.3855], [0.5450, 0.0888, 0.1237], [0.1119, 0.0458, 0.1396], [0.3421, 0.4980, 0.0497], [0.7627, 0.3558, 0.0275],
        [0.0249, 0.0482, 0.2831], [0.0612, 0.3002, 0.0704], [0.4342, 0.0296, 0.0442], [0.8462, 0.5776, 0.0079], [0.5049, 0.0823, 0.2987], [0.0036, 0.2500, 0.3889],
    ];
    let wide = inverse(&xyz(WIDE));
    let (from709, from2020) = (mm(&wide, &xyz(BT709)), mm(&wide, &xyz(BT2020)));
    let mut v = vec![];
    for e in -6..=8 {
        let k = (e as f64 / 2.0).exp2();
        v.extend(pure.iter().flat_map(|c| [mul(&from709, c.map(|x| 0.18 * k * x)), mul(&from2020, c.map(|x| 0.18 * k * x))]));
        v.extend(checker.iter().map(|c| mul(&from709, c.map(|x| 0.18 / 0.5 * k * x))));
    }
    v
}
fn apart(a: f64, b: f64) -> f64 {
    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
}
/// cm-drt, hue-stable: "no hue skew > 2 degrees on primaries". Where the picture has a colour (chroma 0.03 of OKLab), its hue is that of its light to a degree,
/// on displays of SDR and HDR; the default turns it by more than ten.
#[test]
fn a_rendering_keeps_the_hue_of_the_light() {
    let light = colours();
    let wide = xyz(WIDE);
    let mut default = 0.0f64;
    for (out, peak, prim) in OUTS {
        let m = xyz(prim);
        for drt in ["hue", "pounce"] {
            let mut worst = (0.0f64, [0.0; 3], 0.0);
            for (l, c) in light.iter().zip(shown(drt, out, peak as f32, &light)) {
                assert!(c.iter().all(|x| x.is_finite() && *x > -1e-3 && *x < 1.0 + 1e-3), "{drt} {out}: {l:?} is {c:?}");
                let (is, want) = (oklch(mul(&m, c.map(|v| lit(out, peak, v)))), oklch(mul(&wide, *l)));
                let d = apart(is[2], want[2]);
                if is[1] > 0.03 && d > worst.0 {
                    worst = (d, *l, is[1])
                }
            }
            println!("{drt:<8} {out:<12} {peak:>6}: {:.2} degrees at {:.3?}, chroma {:.3}", worst.0, worst.1, worst.2);
            if drt == "hue" {
                assert!(worst.0 <= 1.0, "{out} {peak}: {:.2} degrees at {:?}", worst.0, worst.1);
            } else {
                default = default.max(worst.0)
            }
        }
    }
    assert!(default > 10.0, "the default is another rendering: {default}");
}
/// It is the default but for that: greys are the same, lightness is the same, chroma is what the default has as far as the display can show it.
#[test]
fn lightness_and_greys_are_those_of_the_default() {
    let light = colours();
    for (out, peak, prim) in OUTS.into_iter().filter(|o| o.0 != "hlg") {
        let m = xyz(prim);
        let of = |c: C| oklch(mul(&m, c.map(|v| lit(out, peak, v))));
        let (kept, was) = (shown("hue", out, peak as f32, &light), shown("pounce", out, peak as f32, &light));
        for ((l, a), b) in light.iter().zip(kept).zip(was) {
            let (a, b) = (of(a), of(b));
            assert!((a[0] - b[0]).abs() < 4e-3, "{out}: {l:?} is {a:.4?}, the default {b:.4?}");
            assert!(a[1] < b[1] + 4e-3, "{out}: {l:?} is {a:.4?}, the default {b:.4?}");
        }
        let greys: Vec<C> = (-16..=14).map(|e| [0.18 * (e as f64 / 2.0).exp2(); 3]).collect();
        for ((l, a), b) in greys.iter().zip(shown("hue", out, peak as f32, &greys)).zip(shown("pounce", out, peak as f32, &greys)) {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 4e-4), "{out}: grey {:.4} is {a:?}, the default {b:?}", l[0]);
        }
    }
}
/// "Monotonic ramps": more light is lighter and no channel falls, for greys and for colours that go to white.
#[test]
fn ramps_rise() {
    let from709 = mm(&inverse(&xyz(WIDE)), &xyz(BT709));
    for (out, peak, prim) in OUTS {
        let m = xyz(prim);
        for c in [[1.0, 1.0, 1.0], [1.0, 0.2, 0.1], [0.2, 1.0, 0.3], [0.1, 0.3, 1.0], [1.0, 0.8, 0.1], [0.6, 0.4, 0.3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]] {
            let ramp: Vec<C> = (0..=240).map(|i| mul(&from709, c.map(|x| x * 0.18 * (i as f64 / 12.0 - 10.0).exp2()))).collect();
            for drt in ["hue", "pounce2"] {
                let (mut last, mut at) = ([0.0f64; 3], 0.0f64);
                for (i, v) in shown(drt, out, peak as f32, &ramp).into_iter().enumerate() {
                    let l = oklch(mul(&m, v.map(|x| lit(out, peak, x))))[0];
                    assert!(l >= at - 1e-3, "{drt} {out}: {c:?} at {i}: lightness {l} after {at}");
                    assert!((0..3).all(|k| v[k] >= last[k] - 2e-3), "{drt} {out}: {c:?} at {i}: {v:?} after {last:?}");
                    (last, at) = (v, l);
                }
            }
        }
    }
}
/// The rendering of new projects (tests/vivid.rs of `pn_color` has its formula): as the GPU draws it colourful light has its hue up to white paper, and the shader that does not ask
/// what is hardly coloured leaves no step: colours of every kind beside the formula, also in X'Y'Z', where little colour is far from grey.
#[test]
fn colourful_light_keeps_its_hue() {
    let wide = xyz(WIDE);
    let back = inverse(&wide);
    let mut light: Vec<C> = vec![];
    let from2020 = mm(&back, &xyz(BT2020));
    for h in 0..36 {
        for s in [0.1, 0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.6, 0.75, 0.9, 1.0] {
            let f = |n: f64| {
                let k = (n + h as f64 / 6.0) % 6.0;
                1.0 - s * k.min(4.0 - k).clamp(0.0, 1.0)
            };
            let c = [f(5.0), f(3.0), f(1.0)];
            light.extend([0.05, 0.5, 4.0].map(|k| mul(&from2020, c.map(|x| x * k))));
        }
    }
    for (out, peak) in [("rec709-g24", 100.0), ("display-p3", 100.0), ("pq", 1000.0), ("hlg", 1000.0), ("dcdm", 100.0)] {
        let far = |drt: &str| {
            let p = pn_color::DrtParams::new(pn_color::Drt::parse(drt), pn_color::Gamut::DavinciWide, pn_color::space(out), peak).white(203.0);
            let mut worst = (0.0f64, [0.0; 3], [0.0; 3], [0.0; 3]);
            for (l, c) in light.iter().zip(shown(drt, out, peak as f32, &light)) {
                let want = p.apply(*l);
                let d = (0..3).map(|k| (c[k] - want[k]).abs()).fold(0.0, f64::max);
                if d > worst.0 {
                    worst = (d, *l, c, want)
                }
            }
            worst
        };
        // (what half floats of the source leave of them)
        let (worst, was) = (far("pounce2"), far("pounce").0);
        println!("{out}: {:.5}, pounce {was:.5}", worst.0);
        assert!(worst.0 < 5e-3 && worst.0 < 2.0 * was + 1e-3, "{out}: {:?} is {:?}, the formula has {:?}", worst.1, worst.2, worst.3);
    }
    // (primaries, their mixtures and the chart, up to a stop over grey: 0.36 is below white paper)
    let light: Vec<C> = colours().into_iter().take(9 * 30).collect();
    for (out, peak, prim) in OUTS {
        let m = xyz(prim);
        let far = |drt: &str| {
            let mut worst = 0.0f64;
            for (k, (l, c)) in light.iter().zip(shown(drt, out, peak as f32, &light)).enumerate() {
                let (is, of) = (oklch(mul(&m, c.map(|v| lit(out, peak, v)))), oklch(mul(&wide, *l)));
                // (of BT.709, colourful)
                if is[1] > 0.03 && of[1] > 0.22 * of[0] && (k % 30 >= 12 || k % 30 % 2 == 0) {
                    worst = worst.max(apart(is[2], of[2]))
                }
            }
            worst
        };
        let (new, old) = (far("pounce2"), far("pounce"));
        println!("{out} {peak}: {new:.2} degrees, it was {old:.2}");
        assert!(new < 2.5 && old > 1.5 * new, "{out} {peak}: {new:.2} degrees, it was {old:.2}");
    }
}
/// The same as a node of a grade: a transform with tone mapping renders as the output does.
#[test]
fn a_transform_node_renders_as_the_project_does() {
    use pn_model::*;
    let light = colours();
    for (out, peak) in [("rec709-g24", 100.0f32), ("pq", 1000.0)] {
        for drt in ["pounce2", "pounce"] {
            let direct = shown(drt, out, peak, &light);
            let by_node = shown_by(drt, 1.0, out, peak, &light, |s| {
                let mut n = Node { id: 5, kind: NodeType::Transform, ..Default::default() };
                n.params.set_text("in_space", "davinci-intermediate");
                n.params.set_text("out_space", out);
                n.params.set_json(schemas::transform_node(), "tone_map", &serde_json::json!("drt"), None).unwrap();
                let pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() };
                s.clip.grade = Some(std::sync::Arc::new(Grade { output: 5, nodes: vec![n], pipeline, ..Default::default() }));
            });
            for ((l, a), b) in light.iter().zip(&direct).zip(&by_node) {
                assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-3), "{drt} {out}: {l:?} is {b:?} by the node, {a:?} by the output");
            }
        }
    }
}
/// The shader is the formula of `pn_color` (which the golden chart holds), for every rendering and for other contrasts.
#[test]
fn the_gpu_is_the_formula() {
    let light = colours();
    for (drt, k) in [("pounce2", 1.0), ("pounce2", 1.2), ("hue", 1.0), ("pounce", 1.0), ("filmic", 1.0), ("aces", 1.0), ("pounce", 1.3), ("filmic", 0.75), ("aces", 1.25), ("hue", 0.6)] {
        for (out, peak, _) in OUTS {
            let p = pn_color::DrtParams::new(pn_color::Drt::parse(drt), pn_color::Gamut::DavinciWide, pn_color::space(out), peak).contrast(k as f64).white(203.0);
            let mut worst = (0.0f64, [0.0; 3], [0.0; 3], [0.0; 3]);
            for (l, c) in light.iter().zip(shown_with(drt, k, out, peak as f32, &light)) {
                let want = p.apply(*l);
                // (in light of the display: in black a code is hardly any)
                let d = (0..3).map(|k| (c[k] - want[k]).abs().min(40.0 * (lit(out, peak, c[k]) - lit(out, peak, want[k])).abs())).fold(0.0, f64::max);
                if d > worst.0 {
                    worst = (d, *l, c, want)
                }
            }
            println!("{drt:<8} {k} {out:<12} {peak:>6}: {:.5}", worst.0);
            assert!(worst.0 < 3e-3, "{drt} {out} {peak}: {:?} is {:?}, the formula has {:?}", worst.1, worst.2, worst.3);
        }
    }
}
/// A node of a photograph that was found for it (`Node::late_blue`) has blue go to white later, as the formula says; one that is off, and none, do not.
#[test]
fn blue_goes_to_white_later_where_a_node_says_so() {
    use pn_model::*;
    let (light, di) = (colours(), pn_color::Gamut::DavinciWide);
    let by = |out: &str, peak: f64, late_blue: bool, enabled: bool| {
        shown_by("pounce2", 1.0, out, peak as f32, &light, |s| {
            let n = [(4, true, false), (5, enabled, late_blue)].map(|(id, enabled, late_blue)| Node { id, enabled, late_blue, inputs: vec![if id == 5 { 4 } else { 0 }], ..Default::default() });
            s.clip.grade = Some(std::sync::Arc::new(Grade { output: 5, nodes: n.into(), ..Default::default() }));
        })
    };
    for (out, peak, _) in OUTS {
        let plain = by(out, peak, false, true);
        assert!(by(out, peak, true, false) == by(out, peak, false, false), "{out}: a node that is off");
        let p = pn_color::DrtParams::new(pn_color::Drt::Pounce2, di, pn_color::space(out), peak).white(203.0).late_blue(true);
        let mut moved = 0.0f64;
        for ((l, c), was) in light.iter().zip(by(out, peak, true, true)).zip(plain) {
            let want = p.apply(*l);
            let d = (0..3).map(|k| (c[k] - want[k]).abs().min(40.0 * (lit(out, peak, c[k]) - lit(out, peak, want[k])).abs())).fold(0.0, f64::max);
            assert!(d < 3e-3, "{out} {peak}: {l:?} is {c:?}, the formula has {want:?}");
            moved = moved.max((0..3).map(|k| was[k] - c[k]).fold(0.0, f64::max))
        }
        assert!(moved > if peak == 100.0 { 0.03 } else { 0.0 }, "{out} {peak}: {moved}");
    }
}
