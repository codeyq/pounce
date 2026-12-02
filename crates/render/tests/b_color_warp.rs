//! color-mesh-warp: colours are taken to others. A chart whose patches are points of the warp has the colours that they were taken to (to ΔE 1), pins and greys
//! stay, what lies between goes smoothly and nothing folds over, what is out of range is not touched.
mod common;
use common::*;
use pn_base::*;
use pn_color::{Gamut, space};
use pn_model::*;
use pn_render::warp::{Field, N, REACH, color_at, chroma_luma, hue_sat, oklab, polar};
use pn_render::*;
use std::sync::Arc;

const W: usize = 240;
const H: usize = 160;
type C = [f64; 3];
/// Colours of a chart, light of Rec.709.
const CHART: [C; 20] = [
    [0.17, 0.08, 0.06], [0.54, 0.30, 0.22], [0.11, 0.19, 0.33], [0.10, 0.15, 0.05], [0.23, 0.21, 0.43], [0.13, 0.50, 0.40], [0.68, 0.20, 0.03], [0.07, 0.11, 0.38], [0.53, 0.09, 0.12], [0.11, 0.04, 0.14],
    [0.34, 0.49, 0.05], [0.75, 0.36, 0.03], [0.03, 0.05, 0.29], [0.06, 0.29, 0.06], [0.43, 0.03, 0.04], [0.82, 0.57, 0.01], [0.49, 0.09, 0.30], [0.05, 0.24, 0.35], [0.18, 0.18, 0.18], [0.6, 0.6, 0.6],
];
/// CIEDE2000 of two colours of Rec.709 light (D65).
fn de(a: C, b: C) -> f64 {
    let lab = |c: C| {
        let x = [0.4124 * c[0] + 0.3576 * c[1] + 0.1805 * c[2], 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2], 0.0193 * c[0] + 0.1192 * c[1] + 0.9505 * c[2]];
        let f = |v: f64| if v > 0.008856 { v.cbrt() } else { 7.787 * v + 16.0 / 116.0 };
        let (x, y, z) = (f(x[0] / 0.95047), f(x[1]), f(x[2] / 1.08883));
        [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
    };
    let ([l1, a1, b1], [l2, a2, b2]) = (lab(a), lab(b));
    let cm = (a1.hypot(b1) + a2.hypot(b2)) / 2.0;
    let g = 0.5 * (1.0 - (cm.powi(7) / (cm.powi(7) + 25f64.powi(7))).sqrt());
    let (a1, a2) = (a1 * (1.0 + g), a2 * (1.0 + g));
    let (c1, c2) = (a1.hypot(b1), a2.hypot(b2));
    let h = |a: f64, b: f64| if a == 0.0 && b == 0.0 { 0.0 } else { b.atan2(a).to_degrees().rem_euclid(360.0) };
    let (h1, h2) = (h(a1, b1), h(a2, b2));
    let (dl, dc) = (l2 - l1, c2 - c1);
    let mut dh = h2 - h1;
    if c1 * c2 != 0.0 && dh.abs() > 180.0 { dh -= 360.0 * dh.signum() }
    if c1 * c2 == 0.0 { dh = 0.0 }
    let dh2 = 2.0 * (c1 * c2).sqrt() * (dh.to_radians() / 2.0).sin();
    let (lm, cm) = ((l1 + l2) / 2.0, (c1 + c2) / 2.0);
    let hm = if c1 * c2 == 0.0 { h1 + h2 } else if (h1 - h2).abs() <= 180.0 { (h1 + h2) / 2.0 } else if h1 + h2 < 360.0 { (h1 + h2 + 360.0) / 2.0 } else { (h1 + h2 - 360.0) / 2.0 };
    let cos = |d: f64| d.to_radians().cos();
    let t = 1.0 - 0.17 * cos(hm - 30.0) + 0.24 * cos(2.0 * hm) + 0.32 * cos(3.0 * hm + 6.0) - 0.2 * cos(4.0 * hm - 63.0);
    let (sl, sc, sh) = (1.0 + 0.015 * (lm - 50.0).powi(2) / (20.0 + (lm - 50.0).powi(2)).sqrt(), 1.0 + 0.045 * cm, 1.0 + 0.015 * cm * t);
    let rt = -2.0 * (cm.powi(7) / (cm.powi(7) + 25f64.powi(7))).sqrt() * (60.0 * (-(((hm - 275.0) / 25.0).powi(2))).exp()).to_radians().sin();
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dh2 / sh).powi(2) + rt * dc / sc * dh2 / sh).sqrt()
}
fn patches() -> Pic {
    Pic::from_fn(W, H, |_, _, x, y| {
        let c = CHART[(y as usize / 40) * 5 + x as usize / 48];
        [0, 1, 2, 3].map(|i| if i == 3 { 1.0 } else { c[i].powf(1.0 / 2.4) as f32 })
    })
}
/// The light of every patch after a node; `working`: where nodes work.
fn graded(points: Vec<WarpPoint>, values: &[(&str, f32)], working: &str) -> Vec<C> {
    let mut s = Setup::space(W as u32, H as u32, "rec709-g24");
    (s.p.color.working, s.p.color.output, s.p.color.drt) = (working.into(), "rec709-g24".into(), "none".into());
    let mut n = Node { id: 1, warp: points, ..Default::default() };
    for (k, v) in values {
        n.params.set_f(schemas::node(), k, *v).unwrap()
    }
    s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() }));
    let (p, q) = s.build();
    let f = frame_rgba(&patches());
    let got = render_at(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone()));
    (0..CHART.len())
        .map(|i| {
            let c = got.at((i % 5) * 48 + 24, (i / 5) * 40 + 20);
            [0, 1, 2].map(|k| (c[k].max(0.0) as f64).powf(2.4))
        })
        .collect()
}
fn point(from: [f32; 2], to: [f32; 2], range: f32) -> WarpPoint {
    WarpPoint { from, to, range, ..Default::default() }
}
fn pin(at: [f32; 2]) -> WarpPoint {
    WarpPoint { from: at, to: at, pin: true, ..Default::default() }
}
/// The colour that a patch becomes: another hue and saturation, the same lightness.
fn wanted(c: C, to: [f32; 2]) -> C {
    color_at(polar(to), oklab(c)[0])
}
#[test]
fn a_warped_chart_has_the_colours_it_was_taken_to() {
    // six patches go, six stay, the others may do what they like
    let moved = [(1usize, 0.03f32, 0.85f32), (2, -0.04, 1.2), (5, 0.05, 0.8), (6, -0.03, 0.9), (13, 0.06, 0.9), (16, -0.04, 0.85)];
    let pinned = [3usize, 8, 10, 11, 14, 17];
    for working in ["davinci-intermediate", "rec709-g24", "acescct"] {
        if pn_color::find_space(working).is_none() {
            continue;
        }
        let mut pts: Vec<WarpPoint> = moved
            .iter()
            .map(|(i, dh, k)| {
                let h = hue_sat(CHART[*i]);
                point(h, [h[0] + dh, h[1] * k], 0.2)
            })
            .collect();
        pts.extend(pinned.iter().map(|i| pin(hue_sat(CHART[*i]))));
        let got = graded(pts.clone(), &[], working);
        let was = graded(vec![], &[], working);
        for (i, dh, k) in moved {
            let h = hue_sat(CHART[i]);
            let (to, from) = (wanted(CHART[i], [h[0] + dh, h[1] * k]), was[i]);
            assert!(de(got[i], to) < 1.0, "{working}: patch {i} is {:?}, not {to:?}: {}", got[i], de(got[i], to));
            assert!(de(from, to) > 3.0, "{working}: patch {i} has far to go: {}", de(from, to));
        }
        for i in pinned {
            assert!(de(got[i], was[i]) < 1.0, "{working}: pin {i}: {}", de(got[i], was[i]));
        }
        for i in [18, 19] {
            assert!(de(got[i], was[i]) < 0.3, "{working}: grey {i}: {}", de(got[i], was[i]));
        }
    }
    // half of it is half of the way
    let h = hue_sat(CHART[2]);
    let pts = vec![point(h, [h[0], h[1] * 0.4], 0.3)];
    let half = graded(pts, &[("warp_mix", 50.0)], "rec709-g24");
    assert!(de(half[2], wanted(CHART[2], [h[0], h[1] * 0.7])) < 1.0, "{}", de(half[2], wanted(CHART[2], [h[0], h[1] * 0.7])));
}
#[test]
fn chroma_and_lightness_along_an_axis() {
    // the sky gets darker and less blue: the axis goes through it
    let axis = {
        let [_, a, b] = oklab(CHART[2]);
        b.atan2(a).to_degrees()
    };
    let cl = chroma_luma(CHART[2], axis);
    let to = [cl[0] * 0.7, cl[1] - 0.08];
    let p = WarpPoint { plane: WarpPlane::ChromaLuma, from: cl, to, range: 0.3, pin: false };
    let got = graded(vec![p], &[("warp_axis", axis as f32)], "rec709-g24");
    let k = axis.to_radians();
    let want = color_at([to[0] as f64 * k.cos(), to[0] as f64 * k.sin()], to[1] as f64);
    assert!(de(got[2], want) < 1.0, "{:?} not {want:?}: {}", got[2], de(got[2], want));
    // what lies across the axis and far from it in lightness is not touched
    let was = graded(vec![], &[], "rec709-g24");
    for i in [15usize, 19] {
        assert!(de(got[i], was[i]) < 0.2, "patch {i}: {}", de(got[i], was[i]));
    }
}
/// Points of both planes in one node: the colour goes along in the first, then in the second.
#[test]
fn both_planes_of_a_node() {
    let axis = {
        let [_, a, b] = oklab(CHART[2]);
        b.atan2(a).to_degrees()
    };
    let h = hue_sat(CHART[2]);
    let first = wanted(CHART[2], [h[0], h[1] * 0.8]);
    let cl = chroma_luma(first, axis);
    let second = WarpPoint { plane: WarpPlane::ChromaLuma, from: cl, to: [cl[0], cl[1] + 0.06], range: 0.4, pin: false };
    let got = graded(vec![point(h, [h[0], h[1] * 0.8], 0.4), second], &[("warp_axis", axis as f32)], "rec709-g24");
    let l = oklab(first);
    // the chroma goes with the lightness: the same point of the second plane
    let k = (cl[1] as f64 + 0.06) / l[0];
    let want = color_at([l[1] / l[0] / 0.8, l[2] / l[0] / 0.8], l[0] * k);
    assert!(de(got[2], want) < 1.0, "{:?} not {want:?}: {}", got[2], de(got[2], want));
    assert!(de(got[2], first) > 3.0);
}
/// Points of small ranges in the plane of chroma and lightness, beside points that reach far, in both planes of a node at once, and at half of their strength.
#[test]
fn small_ranges_in_both_planes() {
    let axis = {
        let [_, a, b] = oklab(CHART[2]);
        b.atan2(a).to_degrees()
    };
    let k = axis.to_radians();
    let cl = chroma_luma(CHART[2], axis);
    let h = hue_sat(CHART[5]);
    let mut worst = (0f64, String::new());
    for range in [0.02f32, 0.04, 0.08, 0.15, 0.3] {
        for step in [0.006f32, 0.012] {
            // (the sky is in both planes; the other patch only in the first)
            let small = WarpPoint { plane: WarpPlane::ChromaLuma, from: cl, to: [cl[0] - step, cl[1] + step], range, pin: false };
            let other = point(h, [h[0], h[1] - step], range);
            let wide = WarpPoint { plane: WarpPlane::ChromaLuma, from: [cl[0] + 0.5, cl[1]], to: [cl[0] + 0.52, cl[1]], range: 0.35, pin: false };
            for mix in [100.0f32, 50.0] {
                let got = graded(vec![small.clone(), other.clone(), wide.clone()], &[("warp_axis", axis as f32), ("warp_mix", mix)], "rec709-g24");
                let m = mix as f64 / 100.0;
                let to = [cl[0] as f64 - step as f64 * m, cl[1] as f64 + step as f64 * m];
                let want = [(2, color_at([to[0] * k.cos(), to[0] * k.sin()], to[1])), (5, wanted(CHART[5], [h[0], (h[1] as f64 - step as f64 * m) as f32]))];
                for (i, w) in want {
                    let d = de(got[i], w);
                    if d > worst.0 {
                        worst = (d, format!("patch {i}, range {range}, step {step}, mix {mix}"))
                    }
                }
            }
        }
    }
    println!("{worst:?}");
    assert!(worst.0 < 0.5, "{worst:?}");
}
/// The same where points are finer than the places at which the whole plane is looked at: neighbours that go against each other, and a pin beside one.
#[test]
fn small_points_fold_nothing_over() {
    let hs = |x: f64, y: f64| [(y.atan2(x) / std::f64::consts::TAU).rem_euclid(1.0) as f32, x.hypot(y) as f32];
    let to = |a: [f64; 2], b: [f64; 2], range: f32| point(hs(a[0], a[1]), hs(b[0], b[1]), range);
    for (name, mid, pts) in [
        ("against each other", [0.305, 0.0], vec![to([0.30, 0.0], [0.306, 0.0], 0.02), to([0.311, 0.0], [0.305, 0.0], 0.02)]),
        ("past a pin", [0.31, 0.2], vec![to([0.30, 0.2], [0.307, 0.2], 0.02), pin(hs(0.309, 0.2))]),
        ("three", [-0.2, 0.33], vec![to([-0.2, 0.32], [-0.2, 0.325], 0.03), to([-0.2, 0.332], [-0.206, 0.332], 0.03), to([-0.21, 0.34], [-0.204, 0.335], 0.03)]),
    ] {
        let f = Field::new(WarpPlane::HueSat, &pts, 0.0).unwrap();
        let (mut least, mut most) = (f64::MAX, 0f64);
        const E: f64 = 1e-6;
        for i in 0..200 * 200 {
            let p = [mid[0] + ((i % 200) as f64 / 99.5 - 1.0) * 0.05, mid[1] + ((i / 200) as f64 / 99.5 - 1.0) * 0.05];
            let (px, py, o) = (f.at([p[0] + E, p[1]]), f.at([p[0], p[1] + E]), f.at(p));
            let j = [(px[0] - o[0]) / E, (py[0] - o[0]) / E, (px[1] - o[1]) / E, (py[1] - o[1]) / E];
            least = least.min((1.0 + j[0]) * (1.0 + j[3]) - j[1] * j[2]);
            most = j.iter().fold(most, |m, v| m.max(v.abs()));
        }
        println!("{name}: {:.2} of the way, determinant at least {least:.3}, slope at most {most:.3}", f.share);
        assert!(least > 0.03 && most < 1.7, "{name}: {least} {most}");
    }
}
/// Neighbours stay neighbours: nowhere does the field fold over or change faster than it may, whatever is asked; out of range nothing moves.
#[test]
fn the_field_is_smooth_and_ends() {
    let cases: Vec<(&str, Vec<WarpPoint>, f64)> = vec![
        ("one far", vec![point([0.1, 0.5], [0.35, 0.6], 0.05)], 0.0),
        ("a small range", vec![point([0.6, 0.4], [0.62, 0.45], 0.02)], 0.0),
        ("two against each other", vec![point([0.1, 0.4], [0.12, 0.4], 0.2), point([0.2, 0.4], [0.18, 0.4], 0.2)], 0.0),
        ("smoothed", vec![point([0.1, 0.4], [0.14, 0.5], 0.2), pin([0.2, 0.4])], 1.0),
        ("a ring", (0..12).map(|i| point([i as f32 / 12.0, 0.5], [i as f32 / 12.0 + 0.04, 0.55], 0.25)).collect(), 0.0),
    ];
    for (name, pts, smooth) in cases {
        let f = Field::new(WarpPlane::HueSat, &pts, smooth).unwrap();
        let (mut least, mut most) = (f64::MAX, 0f64);
        const E: f64 = 1e-4;
        for y in 0..120 {
            for x in 0..120 {
                let p = [x as f64 / 59.5 - 1.0, y as f64 / 59.5 - 1.0];
                let d = |q: [f64; 2]| f.at(q);
                let (px, py, o) = (d([p[0] + E, p[1]]), d([p[0], p[1] + E]), d(p));
                let j = [1.0 + (px[0] - o[0]) / E, (py[0] - o[0]) / E, (px[1] - o[1]) / E, 1.0 + (py[1] - o[1]) / E];
                least = least.min(j[0] * j[3] - j[1] * j[2]);
                most = most.max((j[0] - 1.0).abs()).max(j[1].abs()).max(j[2].abs()).max((j[3] - 1.0).abs());
            }
        }
        println!("{name}: {:.2} of the way, determinant at least {least:.3}, slope at most {most:.3}", f.share);
        assert!(least > 0.045, "{name}: it folds over: {least}");
        assert!(most < 1.6, "{name}: too steep: {most}");
        // what can go all of the way goes
        assert!(f.share == 1.0 || name == "one far", "{name}: {}", f.share);
    }
    // exact at its points, whatever the others are; a later one at the same place is meant instead
    let pts = vec![point([0.1, 0.4], [0.11, 0.44], 0.3), point([0.16, 0.45], [0.157, 0.43], 0.3), pin([0.3, 0.3]), point([0.3, 0.3], [0.31, 0.3], 0.1)];
    let f = Field::new(WarpPlane::HueSat, &pts, 0.0).unwrap();
    for p in [&pts[0], &pts[1], &pts[3]] {
        let (a, b, d) = (polar(p.from), polar(p.to), f.at(polar(p.from)));
        assert!((a[0] + d[0] - b[0]).hypot(a[1] + d[1] - b[1]) < 1e-9, "{p:?}");
    }
    let f = Field::new(WarpPlane::HueSat, &[point([0.0, 0.6], [0.0, 0.65], 0.2)], 0.0).unwrap();
    assert!(f.at([0.6 + 0.21, 0.0]) == [0.0; 2] && f.at([-0.5, 0.2]) == [0.0; 2] && f.at([0.6 + 0.1, 0.0])[0] > 0.0);
    let g = Field::new(WarpPlane::HueSat, &[point([0.0, 0.6], [0.0, 0.65], 0.2)], 1.0).unwrap();
    assert!(g.at([0.6 + 0.3, 0.0])[0] > 0.0, "smoothing reaches further");
    assert!(Field::new(WarpPlane::HueSat, &[pin([0.2, 0.2])], 0.0).is_none() && Field::new(WarpPlane::ChromaLuma, &pts, 0.0).is_none());
    // a picture along a hue: no step between neighbours
    let pts = vec![point([0.08, 0.12], [0.13, 0.15], 0.1)];
    let mut s = Setup::space(W as u32, H as u32, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    let mut n = Node { id: 1, warp: pts, ..Default::default() };
    n.params.reset("warp_mix");
    s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() }));
    let (p, q) = s.build();
    let lit = |x: usize, y: usize| color_at(polar([x as f32 / W as f32, 0.04 + 0.12 * y as f32 / H as f32]), 0.6);
    let pic = Pic::from_fn(W, H, |_, _, x, y| {
        let c = lit(x as usize, y as usize);
        [0, 1, 2, 3].map(|i| if i == 3 { 1.0 } else { c[i].max(0.0).powf(1.0 / 2.4) as f32 })
    });
    let f = frame_rgba(&pic);
    let got = render_at(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone()));
    let mut worst = 0f32;
    for y in 1..H {
        for x in 1..W {
            for k in 0..3 {
                // how much faster the colours change than before
                let (a, b) = ((got.at(x, y)[k] - got.at(x - 1, y)[k]).abs(), (pic.at(x, y)[k] - pic.at(x - 1, y)[k]).abs());
                worst = worst.max(a - 2.5 * b - 0.012);
            }
        }
    }
    assert!(worst <= 0.0, "a step of {worst} more than there was");
    let _ = (N, REACH, Gamut::Rec709, space("rec709"));
}
/// A node without a warp is the program that it was.
#[test]
fn for_nothing() {
    let compiled = |warp: Vec<WarpPoint>| compiled_at(warp, 100.0);
    fn compiled_at(warp: Vec<WarpPoint>, mix: f32) -> (u64, usize, u32) {
        let mut n = Node { id: 1, warp, ..Default::default() };
        n.params.set_f(schemas::node(), "warp_mix", mix).unwrap();
        n.params.set_f(schemas::node(), "saturation", 1.2).unwrap();
        let c = grade::compile(&Grade { nodes: vec![n], output: 1, ..Default::default() }, Time::ZERO, space("rec709-g24"), 16.0 / 9.0, luts::LutStore::global());
        (c.sig, c.curves.len(), c.nodes[0].win[3])
    }
    let (a, b) = (compiled(vec![]), compiled(vec![point([0.1, 0.4], [0.2, 0.4], 0.2)]));
    assert_eq!((a.1, a.2), (0, grade::fl::SAT));
    assert!(b.1 == 18 + 2 * N * N && b.2 == grade::fl::SAT | grade::fl::WARP && a.0 != b.0);
    // what does nothing is nothing
    assert_eq!(compiled(vec![pin([0.1, 0.4])]), a);
    assert_eq!(compiled_at(vec![point([0.1, 0.4], [0.2, 0.4], 0.2)], 0.0), a, "at no strength");
}
