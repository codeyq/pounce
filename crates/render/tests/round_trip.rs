//! cm-engine: "round trip through the working space dE <= 0.1". Colours go from their space into the working space, through nodes that undo each other
//! there, and out into the space they came from; what comes out is compared in L*a*b*, as the display shows it.
mod common;
use common::*;
use pn_base::*;
use pn_color::{Category, Gamut, Transfer, space};
use pn_model::*;
use pn_render::*;
use serde_json::json;
use std::sync::Arc;

const N: usize = 9;
const W: usize = N * N * 2;
const H: usize = N * 4;
/// A cube of colours that the space can show, each 2 x 4 pixels. PQ: up to white (203 nits). Values that a half float has: those of the source are, and what
/// is compared is the way of the colours, not the steps of the source (up there they are 0.2 dE of PQ).
fn cube(id: &str) -> Pic {
    let top = if space(id).tf == Transfer::Pq { 0.58 } else { 0.96 };
    let at = |i: usize| half::f16::from_f32(0.04 + (top - 0.04) * i as f32 / (N - 1) as f32).to_f32();
    Pic::from_fn(W, H, |_, _, x, y| {
        let i = (x as usize / 2, y as usize / 4);
        [at(i.0 % N), at(i.0 / N), at(i.1), 1.0]
    })
}
fn lab(c: [f64; 3], id: &str) -> [f64; 3] {
    let sp = space(id);
    // PQ: white is 203 nits
    let l = if sp.tf == Transfer::Pq { c.map(|v| pn_color::pq_to_nits(v) / 203.0) } else { c.map(|v| sp.tf.decode(v)) };
    let x = sp.gamut.to_xyz().apply(l);
    let w = Gamut::Rec709.to_xyz().apply([1.0; 3]);
    let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 };
    let [a, b, c]: [f64; 3] = std::array::from_fn(|i| f(x[i] / w[i]));
    [116.0 * b - 16.0, 500.0 * (a - b), 200.0 * (b - c)]
}
/// CIE 1976, which for differences this small is the stricter one: CIEDE2000 divides by its weights (1 and more).
fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
fn through(id: &str, working: &str, v: serde_json::Value, back: serde_json::Value, quality: Quality) -> Pic {
    let mut s = Setup::space(W as u32, H as u32, id);
    (s.p.color.working, s.p.color.output, s.p.color.drt) = (working.into(), id.into(), "none".into());
    if space(id).tf == Transfer::Pq {
        s.p.color.peak_nits = 1000.0;
    }
    let ns = schemas::node();
    let mut one = |v: &serde_json::Value, input: Id| {
        let mut n = Node { id: input + 1, inputs: vec![input], ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            n.params.set_json(ns, k, x, None).unwrap();
        }
        n
    };
    let nodes = vec![one(&v, 0), one(&back, 1)];
    s.clip.grade = Some(Arc::new(Grade { output: 2, nodes, ..Default::default() }));
    let (p, q) = s.build();
    let f = frame_rgba(&cube(id));
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality, ..opts(W as u32, H as u32) });
    // read in 32 bits: no step of what it is written into
    let g = &pn_gpu::gpu().main;
    let target = g.texture(W as u32, H as u32, pn_gpu::fmt::RGBA32F);
    let mut cmd = g.cmd("round trip");
    let info = Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &target, g).unwrap();
    cmd.commit().wait().unwrap();
    assert!(info.complete && info.warnings.is_empty(), "{:?}", info.warnings);
    Pic::from_image(&read_image(g, &target, "rec709").unwrap())
}
#[test]
fn colours_come_back_from_the_working_space() {
    let mut worst = (0.0f64, String::new());
    for working in ["davinci-intermediate", "acescct"] {
        for id in ["rec709", "rec709-g24", "srgb", "display-p3", "rec2020", "pq"] {
            let d = pn_color::find_space(id).unwrap_or_else(|| panic!("{id}"));
            assert!(d.cat == Category::Display || d.space.tf == Transfer::Pq || d.space.tf == Transfer::Rec709Oetf, "{id}");
            for (v, back) in [(json!({"offset": [0.0, 0.0, 0.0, 0.0], "gain": [1.0, 1.0, 1.0, 1.0], "saturation": 1.0}), json!({})), (json!({"exposure": 0.75}), json!({"exposure": -0.75}))] {
                // a node with a matrix and its inverse: the picture was in the working space, it was not left where it came from
                let out = through(id, working, v.clone(), back, Quality::High);
                let c = cube(id);
                for (a, b) in c.px.iter().zip(&out.px) {
                    let (a, b) = ([a[0], a[1], a[2]].map(f64::from), [b[0], b[1], b[2]].map(f64::from));
                    let e = apart(lab(a, id), lab(b, id));
                    if e > worst.0 {
                        worst = (e, format!("{id} through {working} {v}: {a:?} became {b:?}"));
                    }
                }
            }
        }
    }
    assert!(worst.0 <= 0.1, "dE {:.3}: {}", worst.0, worst.1);
    // it was there: half of the way is another picture
    let there = through("rec709-g24", "davinci-intermediate", json!({"exposure": 0.75}), json!({}), Quality::High);
    let moved = cube("rec709-g24").px.iter().zip(&there.px).map(|(a, b)| apart(lab([a[0], a[1], a[2]].map(f64::from), "rec709-g24"), lab([b[0], b[1], b[2]].map(f64::from), "rec709-g24"))).fold(0.0, f64::max);
    assert!(moved > 5.0, "{moved}");
}
