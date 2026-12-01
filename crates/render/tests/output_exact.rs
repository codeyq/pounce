//! cm-output, "reference patches exact": Rec.709 patches shown in every output space, against the formulas of the standards worked out here in double
//! precision (primaries and curves as the standards print them: no code of pn-color). What is exact is the code of the file: 16 bit codes of a picture in
//! 32 bit floats, 10 bit codes of what encoders are given.
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::*;
use pn_render::*;
use std::sync::{Arc, OnceLock};

type V3 = [f64; 3];
type M3 = [[f64; 3]; 3];
fn mul(m: &M3, v: V3) -> V3 {
    std::array::from_fn(|i| (0..3).map(|k| m[i][k] * v[k]).sum())
}
fn inv(m: &M3) -> M3 {
    let c = |i: usize, j: usize| {
        let (a, b, d, e) = ((i + 1) % 3, (i + 2) % 3, (j + 1) % 3, (j + 2) % 3);
        m[a][d] * m[b][e] - m[a][e] * m[b][d]
    };
    let det: f64 = (0..3).map(|j| m[0][j] * c(0, j)).sum();
    std::array::from_fn(|i| std::array::from_fn(|j| c(j, i) / det))
}
/// SMPTE RP 177: linear RGB of these primaries to XYZ, white D65 (x 0.3127, y 0.3290).
fn to_xyz(p: [[f64; 2]; 3]) -> M3 {
    let xyz = |c: [f64; 2]| [c[0] / c[1], 1.0, (1.0 - c[0] - c[1]) / c[1]];
    let c = p.map(xyz);
    let m: M3 = std::array::from_fn(|i| std::array::from_fn(|j| c[j][i]));
    let s = mul(&inv(&m), xyz([0.3127, 0.3290]));
    std::array::from_fn(|i| std::array::from_fn(|j| m[i][j] * s[j]))
}
const BT709: [[f64; 2]; 3] = [[0.640, 0.330], [0.300, 0.600], [0.150, 0.060]];
const BT2020: [[f64; 2]; 3] = [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]];
const P3: [[f64; 2]; 3] = [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]];
const ADOBE: [[f64; 2]; 3] = [[0.640, 0.330], [0.210, 0.710], [0.150, 0.060]];
fn odd(v: f64, f: impl Fn(f64) -> f64) -> f64 {
    v.signum() * f(v.abs())
}
fn power(g: f64) -> impl Fn(f64) -> f64 {
    move |v| odd(v, |v| v.powf(1.0 / g))
}
/// IEC 61966-2-1.
fn srgb(v: f64) -> f64 {
    odd(v, |v| if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
}
/// ITU-R BT.709-6 item 1.2 with the numbers that make the two parts meet (BT.2020-2, 12 bit systems and above).
fn oetf(v: f64) -> f64 {
    const A: f64 = 1.099_296_826_809_44;
    const B: f64 = 0.018_053_968_510_807;
    odd(v, |v| if v < B { 4.5 * v } else { A * v.powf(0.45) - (A - 1.0) })
}
/// SMPTE ST 2084, of cd/m2 (code 1.0 of an SDR picture is 203: ITU-R BT.2408).
fn pq(v: f64) -> f64 {
    let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
    let (c1, c2, c3) = (3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let y = (v.max(0.0) * 203.0 / 10_000.0).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
}
/// Space id, its primaries, its curve.
fn outputs() -> Vec<(&'static str, [[f64; 2]; 3], Box<dyn Fn(f64) -> f64>)> {
    vec![
        ("rec709", BT709, Box::new(power(2.4))),
        ("rec709-g22", BT709, Box::new(power(2.2))),
        ("srgb", BT709, Box::new(srgb)),
        ("rec709-scene", BT709, Box::new(oetf)),
        ("display-p3", P3, Box::new(srgb)),
        ("p3d65-g26", P3, Box::new(power(2.6))),
        ("p3d65-g24", P3, Box::new(power(2.4))),
        ("rec2020", BT2020, Box::new(power(2.4))),
        ("adobe-rgb", ADOBE, Box::new(power(2.2))),
        ("pq", BT2020, Box::new(pq)),
        ("p3d65-pq", P3, Box::new(pq)),
    ]
}
const W: u32 = 256;
const H: u32 = 64;
/// 16×4 patches of 16×16: greys, primaries and their halves, and colours at random.
fn patches() -> &'static Vec<V3> {
    static P: OnceLock<Vec<V3>> = OnceLock::new();
    P.get_or_init(|| {
        let mut v: Vec<V3> = (0..=16).map(|i| [i as f64 / 16.0; 3]).collect();
        for k in 1..7u32 {
            for x in [1.0, 0.5] {
                v.push(std::array::from_fn(|i| if k >> i & 1 == 1 { x } else { 0.0 }));
            }
        }
        v.extend([[0.02; 3], [0.001, 0.002, 0.004], [1.0, 0.98, 0.96]]);
        let mut s = 2463u32;
        let mut r = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 16) as f64 / 65535.0
        };
        while v.len() < 64 {
            v.push([r(), r(), r()]);
        }
        v
    })
}
fn want(prims: [[f64; 2]; 3], curve: &dyn Fn(f64) -> f64, c: V3) -> V3 {
    // the source: Rec.709 with gamma 2.4, in the 32 bit floats that the picture holds
    let l = c.map(|v| ((v as f32) as f64).powf(2.4));
    let xyz = mul(&to_xyz(BT709), l);
    mul(&inv(&to_xyz(prims)), xyz).map(|v| curve(if v.abs() < 1e-12 { 0.0 } else { v }))
}
fn frame() -> FrameRef {
    let px: Vec<u8> = (0..W * H)
        .flat_map(|i| {
            let c = patches()[(i / W / 16 * 16 + i % W / 16) as usize];
            [c[0] as f32, c[1] as f32, c[2] as f32, 1.0].map(|v| v.to_le_bytes()).concat()
        })
        .collect();
    let tex = gpu().main.texture_from(W, H, fmt::RGBA32F, &px);
    let pb = PixelBuffer::new(2, 2, fourcc(b"BGRA")).unwrap().freeze();
    let color = FrameColor { matrix: 0, full_range: true, siting: 1, ..Default::default() };
    Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur: Time::SECOND, crop: [0.0, 0.0, W as f32, H as f32], layout: Layout::Rgba, color, planes: vec![tex], concealed: false })
}
fn shown(output: &str, target: Fmt) -> Tex {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709".into(), output.into(), "none".into());
    p.color.peak_nits = if output.contains("pq") { 1000.0 } else { 100.0 };
    let video = VideoStream { width: W, height: H, coded_w: W, coded_h: H, par: 1.0, rate: FrameRate::new(25, 1), frames: 100, duration: Time::SECOND * 4, bit_depth: 16, chroma: 444, ..Default::default() };
    let info = MediaInfo { video: vec![video], duration: Time::SECOND * 4, color_space: "rec709".into(), range_hint: -1, ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/patches".into(), info, ..Default::default() });
    let c = Clip { id: p.new_id(), media, dur: Time::SECOND, ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let s = p.add_sequence(Sequence { width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
    let p = Arc::new(p);
    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) });
    let (f, q) = (frame(), &gpu().main);
    let t = q.texture(W, H, target);
    let mut cmd = q.cmd("patches");
    let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &t, q).unwrap();
    cmd.commit().wait().unwrap();
    assert!(info.complete && info.warnings.is_empty(), "{:?}", info.warnings);
    t
}
fn read(t: &Tex) -> Vec<V3> {
    let img = read_image(&gpu().main, t, "x").unwrap();
    (0..64).map(|k| img.px[((k / 16 * 16 + 8) * W + k % 16 * 16 + 8) as usize]).map(|p| [0, 1, 2].map(|c| p[c] as f64)).collect()
}
/// What was worked out, in 32 bit floats: the codes of 16 bits of every SDR output are those of the standard (to a twentieth of a code, so the nearest one
/// unless the standard lies in the middle of two), and those of 12 bits of ST 2084 (to a thirtieth).
#[test]
fn every_output_is_the_one_of_its_standard() {
    for (id, prims, curve) in outputs() {
        let (steps, tol) = if id.contains("pq") { (4095.0, 0.033) } else { (65535.0, 0.06) };
        let mut worst = 0.0f64;
        for (g, c) in read(&shown(id, fmt::RGBA32F)).iter().zip(patches()) {
            let w = want(prims, &*curve, *c);
            for i in 0..3 {
                let off = (g[i] - w[i]).abs() * steps;
                worst = worst.max(off);
                assert!(off < tol, "{id}, patch {c:?}: {:.5} instead of {:.5} of {steps}", g[i] * steps, w[i] * steps);
                let (a, b) = ((g[i] * steps).round(), (w[i] * steps).round());
                assert!(a == b || ((w[i] * steps).fract().abs() - 0.5).abs() < tol, "{id}: code {a} instead of {b}");
            }
        }
        println!("{id}: {worst:.4} of {steps}");
    }
}
/// Outputs are told apart: the patches of one are not those of another one.
#[test]
fn no_output_is_another_one() {
    let all: Vec<(&str, Vec<V3>)> = outputs().iter().map(|(id, ..)| (*id, read(&shown(id, fmt::RGBA32F)))).collect();
    for (i, (a, x)) in all.iter().enumerate() {
        for (b, y) in &all[i + 1..] {
            let apart = x.iter().zip(y).flat_map(|(x, y)| (0..3).map(move |k| (x[k] - y[k]).abs())).fold(0.0, f64::max);
            assert!(apart * 1023.0 > 3.0, "{a} and {b} are the same");
        }
    }
}
/// A picture of half floats, which is what a movie is made of, is what was worked out in the nearest half float: no more than a quarter of a step of 10 bits
/// below 1. Where a test of a picture allows more than that, it is not for the picture.
#[test]
fn half_floats_are_the_nearest_ones() {
    for (id, prims, curve) in outputs() {
        for (g, c) in read(&shown(id, fmt::RGBA16F)).iter().zip(patches()) {
            let w = want(prims, &*curve, *c);
            for i in 0..3 {
                let step = 2f64.powf(w[i].abs().max(6.2e-5).log2().floor() - 10.0);
                assert!((g[i] - w[i]).abs() <= step / 2.0 + 6e-6, "{id}, patch {c:?}: {} instead of {}", g[i], w[i]);
                assert!(w[i].abs() > 1.0 || (g[i] - w[i]).abs() * 1023.0 < 0.256, "{id}: a quarter of a step of 10 bits");
            }
        }
    }
}
/// What an encoder is given: 10 bit codes, dithered. Of a patch the codes are the two around that of the standard, and their mean is that of the standard.
#[test]
fn codes_for_encoders_are_those_around_the_standard() {
    for (id, prims, curve) in outputs() {
        let (matrix, kr, kb) = if prims == BT2020 { (9u16, 0.2627, 0.0593) } else { (1, 0.2126, 0.0722) };
        let tex = shown(id, fmt::RGBA16F);
        let pb: NewPixelBuffer = PixelBuffer::new(W, H, fourcc(b"x444")).unwrap();
        let mut cmd = gpu().main.cmd("codes");
        to_pixel_buffer(&mut cmd, &tex, &pb, matrix, Levels::Video, 77).unwrap();
        cmd.commit().wait().unwrap();
        let pb = pb.freeze();
        for (k, c) in patches().iter().enumerate() {
            let w = want(prims, &*curve, *c);
            let y = kr * w[0] + (1.0 - kr - kb) * w[1] + kb * w[2];
            let code = [64.0 + 876.0 * y.clamp(0.0, 1.0), 512.0 + 896.0 * (w[2] - y) / (2.0 * (1.0 - kb)), 512.0 + 896.0 * (w[0] - y) / (2.0 * (1.0 - kr))];
            let mut at: [Vec<f64>; 3] = Default::default();
            for plane in 0..2 {
                pb.map_read(plane, |d, bpr| {
                    for (x, y) in (2..14).flat_map(|y| (2..14).map(move |x| (k % 16 * 16 + x, k / 16 * 16 + y))) {
                        let o = y * bpr + x * if plane == 0 { 2 } else { 4 };
                        let v = |n: usize| (u16::from_le_bytes([d[o + n * 2], d[o + n * 2 + 1]]) >> 6) as f64;
                        if plane == 0 {
                            at[0].push(v(0));
                        } else {
                            at[1].push(v(0));
                            at[2].push(v(1));
                        }
                    }
                })
                .unwrap();
            }
            for i in 0..3 {
                let (lo, hi) = at[i].iter().fold((f64::MAX, 0.0f64), |m, v| (m.0.min(*v), m.1.max(*v)));
                let mean = at[i].iter().sum::<f64>() / at[i].len() as f64;
                assert!(lo >= code[i].floor() - 1.0 && hi <= code[i].ceil() + 1.0 && (mean - code[i]).abs() < 0.5, "{id}, patch {c:?}, {i}: {lo} to {hi}, in the mean {mean:.3}; the standard has {:.3}", code[i]);
            }
        }
    }
}
/// The target of 32 bits is one for everything that is drawn: every effect, blend mode, transition, generator and title, a nested timeline and an adjustment
/// are the same picture as in half floats, whose steps are what is between them.
#[test]
fn pictures_of_both_precisions_are_the_same() {
    const S: (u32, u32) = (192, 108);
    let r = FrameRate::new(25, 1);
    let mut p = Project { next_id: 100, ..Default::default() };
    (p.color.working, p.color.output) = ("davinci-intermediate".into(), "rec709".into());
    let mut at = 0i64;
    let (mut low, mut high, mut names) = (vec![], vec![], vec![]);
    let bars = |p: &mut Project, kind: &str, at: i64, n: i64| {
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: kind.into(), start: r.from_frame(at), dur: r.from_frame(n), ..Default::default() };
        if kind == "solid" {
            c.gen_params.set(schemas::generator("solid").unwrap(), "color", [0.3, 0.55, 0.8, 1.0], None).unwrap();
        }
        c
    };
    for s in schemas::VIDEO_FX {
        let mut c = bars(&mut p, "smpte_bars", at, 10);
        c.fx.push(Effect::new(p.new_id(), s.id));
        low.push(Arc::new(c));
        names.push((at + 4, format!("effect {}", s.id)));
        at += 10;
    }
    for s in schemas::GENERATORS {
        low.push(Arc::new(bars(&mut p, s.id, at, 10)));
        names.push((at + 4, format!("generator {}", s.id)));
        at += 10;
    }
    for (i, b) in schemas::BLEND_MODES.iter().enumerate() {
        low.push(Arc::new(bars(&mut p, "smpte_bars", at, 10)));
        let mut c = bars(&mut p, "solid", at, 10);
        c.video.set_f(schemas::clip_video(), "blend", i as f32).unwrap();
        c.video.set_f(schemas::clip_video(), "opacity", 60.0).unwrap();
        high.push(Arc::new(c));
        names.push((at + 4, format!("blend {b}")));
        at += 10;
    }
    for s in schemas::TRANSITIONS {
        let mut c = bars(&mut p, "smpte_bars", at, 10);
        c.tail = Some(Transition { kind: s.id.into(), dur: r.from_frame(6), ..Default::default() });
        low.push(Arc::new(c));
        low.push(Arc::new(bars(&mut p, "solid", at + 10, 10)));
        names.push((at + 9, format!("transition {}", s.id)));
        at += 20;
    }
    for t in schemas::TITLE_PRESETS {
        low.push(Arc::new(bars(&mut p, "smpte_bars", at, 50)));
        let g = pn_render::titles::preset_for(t.id, S.0, S.1).unwrap();
        high.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Title, gen_params: g, start: r.from_frame(at), dur: r.from_frame(50), ..Default::default() }));
        names.push((at + 25, format!("title {}", t.id)));
        at += 50;
    }
    // an adjustment, and a nested timeline
    low.push(Arc::new(bars(&mut p, "smpte_bars", at, 10)));
    let mut g = pn_model::edit::default_grade(&mut p);
    g.nodes[0].params.set_f(schemas::node(), "exposure", 0.4).unwrap();
    high.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Adjustment, grade: Some(Arc::new(g)), start: r.from_frame(at), dur: r.from_frame(10), ..Default::default() }));
    names.push((at + 4, "adjustment".into()));
    at += 10;
    let inner = bars(&mut p, "smpte_bars", 0, 10);
    let t = Track { id: p.new_id(), clips: vec![Arc::new(inner)], ..Default::default() };
    let nested = p.add_sequence(Sequence { width: S.0, height: S.1, rate: r, video: vec![Arc::new(t)], ..Default::default() });
    low.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Compound, sequence: nested, start: r.from_frame(at), dur: r.from_frame(10), ..Default::default() }));
    names.push((at + 4, "nested".into()));
    let tracks = [low, high].map(|clips| Arc::new(Track { id: p.new_id(), clips, ..Default::default() }));
    let s = p.add_sequence(Sequence { width: S.0, height: S.1, rate: r, video: tracks.to_vec(), ..Default::default() });
    let p = Arc::new(p);
    let mut bad = vec![];
    for (f, name) in &names {
        let plan = Plan::build(&p, p.seq(s).unwrap(), r.from_frame(*f), &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(S.0, S.1) });
        let [a, b] = [fmt::RGBA16F, fmt::RGBA32F].map(|f| render_image_in(&gpu().main, &plan, &|_: &Need| None, f).unwrap().0.px);
        let worst = a.iter().zip(&b).flat_map(|(a, b)| (0..4).map(move |i| (a[i] - b[i]).abs() / (1.0 + a[i].abs()))).fold(0.0f32, f32::max);
        if !(worst < 6e-4) {
            bad.push(format!("{name}: {worst}"));
        }
    }
    assert!(bad.is_empty() && names.len() > 150, "{} of {}:\n{}", bad.len(), names.len(), bad.join("\n"));
}
