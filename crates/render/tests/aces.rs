//! ACES through the renderer (cm-aces): the output transforms of ACES 2.0 and the gamut compression of 1.3 as the GPU makes them, against what OpenColorIO,
//! run as a black box, makes of the same colours (crates/color/tests/aces2.txt) and formulas written out here.
mod common;
use common::*;
use pn_base::*;
use pn_color::{Drt, DrtParams, Gamut, Transfer, space};
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

type C = [f64; 3];
/// What the GPU shows of linear light in `space`; one colour per patch of 8 x 8.
fn shown(source: &str, light: &[C], set: impl FnOnce(&mut ColorSettings), grade: impl FnOnce(&mut Setup)) -> Vec<C> {
    let (w, h) = (128usize, light.len().div_ceil(16) * 8);
    let mut s = Setup::space(w as u32, h as u32, source);
    s.p.color.working = "acescct".into();
    set(&mut s.p.color);
    grade(&mut s);
    let (p, q) = s.build();
    let mut pic = Pic::new(w, h);
    for y in 0..h {
        for x in 0..w {
            if let Some(l) = light.get(y / 8 * 16 + x / 8) {
                let c = l.map(|v| v as f32);
                pic.px[y * w + x] = [c[0], c[1], c[2], 1.0]
            }
        }
    }
    let f = frame_rgba(&pic);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(w as u32, h as u32) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    (0..light.len()).map(|k| i.px[(k / 16 * 8 + 4) * w + k % 16 * 8 + 4]).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect()
}
struct Out {
    space: String,
    peak: f64,
    limit: String,
    from: Vec<C>,
    to: Vec<C>,
}
/// The reference: outputs, colours in linear AP1 and the codes they become.
fn reference() -> Vec<Out> {
    let mut v: Vec<Out> = vec![];
    for l in include_str!("../../color/tests/aces2.txt").lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[0] {
            "#" => {}
            "out" => v.push(Out { space: w[1].into(), peak: w[2].parse().unwrap(), limit: w[3].into(), from: vec![], to: vec![] }),
            _ => {
                let x: Vec<f64> = w.iter().map(|x| x.parse().unwrap()).collect();
                let o = v.last_mut().unwrap();
                o.from.push([x[0], x[1], x[2]]);
                o.to.push([x[3], x[4], x[5]])
            }
        }
    }
    v
}
fn chosen(c: &mut ColorSettings, o: &Out) {
    (c.drt, c.output, c.peak_nits) = ("aces2".into(), o.space.clone(), o.peak as f32);
    c.gamut_limit = if o.limit == "p3" && ["pq", "hlg"].contains(&o.space.as_str()) { "p3".into() } else { String::new() };
}
fn codes(name: &str, out: &str, got: &[C], want: &[C], tol: f64) {
    let tf = space(out).tf;
    let mut worst = 0f64;
    for (k, (a, b)) in got.iter().zip(want).enumerate() {
        // near black a code of a gamma says little of light: there it is light that counts, against the brightest channel
        let (l, m) = (a.map(|x| tf.decode(x)), b.map(|x| tf.decode(x)));
        let top = m[0].max(m[1]).max(m[2]).max(1e-9);
        let dark = tf == Transfer::Hlg && b.iter().all(|x| *x < 0.04);
        for c in 0..3 {
            let e = (a[c] - b[c]).abs().min((l[c] - m[c]).abs() / top);
            if !dark {
                worst = worst.max(e);
            }
            assert!(e < tol || dark && e < 3e-3, "{name}: colour {k} is {a:?}, not {b:?}");
        }
    }
    println!("{name}: worst {worst:.1e}");
}
/// Scene light -> the codes of every output: within 0.3 of a code of ten bits of the reference.
#[test]
fn outputs_are_those_of_the_reference() {
    let all = reference();
    assert_eq!(all.len(), 10);
    for o in &all {
        let got = shown("acescg", &o.from, |c| chosen(c, o), |_| {});
        codes(&format!("{} {} {}", o.space, o.peak, o.limit), &o.space, &got, &o.to, 3e-4);
    }
}
/// The same as a node of a grade: a transform with tone mapping.
#[test]
fn a_transform_node_renders_as_the_output_does() {
    for o in reference().iter().filter(|o| o.space == "rec709" || (o.space == "pq" && o.peak == 1000.0 && o.limit == "rec2020")) {
        let direct = shown("acescg", &o.from, |c| chosen(c, o), |_| {});
        let by_node = shown("acescg", &o.from, |c| chosen(c, o), |s| {
            let mut n = Node { id: 5, kind: NodeType::Transform, ..Default::default() };
            n.params.set_text("in_space", "acescg");
            n.params.set_text("out_space", &o.space);
            n.params.set_json(schemas::transform_node(), "tone_map", &serde_json::json!("drt"), None).unwrap();
            // the node gives codes of the output, and the picture is shown as it is
            let pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() };
            s.clip.grade = Some(Arc::new(Grade { output: 5, nodes: vec![n], pipeline, ..Default::default() }));
        });
        codes(&format!("node {} {}", o.space, o.peak), &o.space, &by_node, &direct, 3e-4);
    }
}
/// Pictures made for a display come into an output that holds light through the inverse: rendering them shows them again, every colour of them.
#[test]
fn pictures_of_a_display_come_back() {
    let px: Vec<C> = (0..125).map(|i| [i % 5, i / 5 % 5, i / 25].map(|k| 0.04 + 0.9 * k as f64 / 4.0)).collect();
    let light = shown("rec709", &px, |c| (c.drt, c.output) = ("aces2".into(), "acescg".into()), |_| {});
    let p = DrtParams::new(Drt::Aces2, Gamut::Ap1, space("rec709"), 100.0);
    for (l, c) in light.iter().zip(&px) {
        let back = p.apply(*l);
        assert!((0..3).all(|k| (back[k] - c[k]).abs() < 2e-3), "{c:?} comes back as {back:?} from {l:?}");
    }
}
/// The gamut compression of ACES 1.3 (research 7.2) on the light of a camera; what is shown on a display has none.
#[test]
fn the_light_of_cameras_is_compressed_into_ap1() {
    let (lim, thr) = ([1.147, 1.264, 1.312], [0.815, 0.803, 0.880]);
    let want = |v: C| -> C {
        let a = v[0].max(v[1]).max(v[2]);
        std::array::from_fn(|c| {
            let d = (a - v[c]) / a.abs();
            if d < thr[c] {
                return v[c];
            }
            let s = (lim[c] - thr[c]) / (((1.0f64 - thr[c]) / (lim[c] - thr[c])).powf(-1.2) - 1.0).powf(1.0 / 1.2);
            let n = (d - thr[c]) / s;
            a - a.abs() * (thr[c] + s * n / (1.0 + n.powf(1.2)).powf(1.0 / 1.2))
        })
    };
    let px: Vec<C> = vec![[1.3, -0.05, -0.2], [0.1, 0.8, -0.2], [0.02, 0.03, 1.0], [0.4, 0.35, 0.3], [0.5, 0.5, 0.01], [-0.02, 0.2, 0.4]];
    // (the value that the research notes have for the first one)
    assert!((want(px[0])[1] - 0.067853).abs() < 1e-5 && (want(px[0])[2] - 0.017806).abs() < 1e-5);
    let on = shown("acescg", &px, |c| (c.drt, c.output, c.gamut_compress) = ("none".into(), "acescg".into(), true), |_| {});
    let off = shown("acescg", &px, |c| (c.drt, c.output) = ("none".into(), "acescg".into()), |_| {});
    for (k, v) in px.iter().enumerate() {
        let w = want(*v);
        assert!((0..3).all(|c| (on[k][c] - w[c]).abs() < 2e-3), "{v:?}: {:?}, not {w:?}", on[k]);
        assert!((0..3).all(|c| (off[k][c] - v[c]).abs() < 2e-3), "{v:?}: {:?}", off[k]);
    }
    let pic = [[0.9, 0.02, 0.02], [0.1, 0.9, 0.05]];
    let a = shown("rec709", &pic, |c| (c.output, c.gamut_compress) = ("rec709".into(), true), |_| {});
    let b = shown("rec709", &pic, |c| c.output = "rec709".into(), |_| {});
    assert_eq!(a, b);
    // in a space that is not of ACES it is the same light
    let wide = shown("slog3-sgamut3cine", &[[0.6, 0.1, 0.2], [0.3, 0.6, 0.1]], |c| (c.working, c.drt, c.output, c.gamut_compress) = ("davinci-intermediate".into(), "none".into(), "acescg".into(), true), |_| {});
    let ap1 = shown("slog3-sgamut3cine", &[[0.6, 0.1, 0.2], [0.3, 0.6, 0.1]], |c| (c.working, c.drt, c.output, c.gamut_compress) = ("acescct".into(), "none".into(), "acescg".into(), true), |_| {});
    assert!(wide.iter().zip(&ap1).all(|(a, b)| (0..3).all(|c| (a[c] - b[c]).abs() < 2e-3 * (1.0 + b[c].abs()))), "{wide:?} {ap1:?}");
}
