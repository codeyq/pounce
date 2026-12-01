//! Node graphs: colour space transform nodes against the f64 reference, channel splitter / combiner, keys, long and wide graphs.
mod common;
use common::*;
use pn_base::*;
use pn_color::*;
use pn_media::FrameRef;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const N: usize = 16;
/// 16×16 patches of 8×8 px holding arbitrary code values exactly as half floats.
fn patches(codes: &[[f64; 3]]) -> (FrameRef, Vec<[f64; 3]>) {
    let half = |v: f64| half::f16::from_f64(v).to_f64();
    let codes: Vec<[f64; 3]> = codes.iter().map(|c| c.map(half)).collect();
    let pic = Pic::from_fn(N * 8, N * 8, |_, _, x, y| {
        let c = codes.get(y as usize / 8 * N + x as usize / 8).copied().unwrap_or([0.0; 3]);
        [c[0] as f32, c[1] as f32, c[2] as f32, 1.0]
    });
    (frame_rgba(&pic), codes)
}
fn graded(
    space: &str,
    mode: PipelineMode,
    f: &FrameRef,
    color: impl FnOnce(&mut ColorSettings),
    g: impl FnOnce(&mut Project) -> Grade,
) -> Pic {
    let mut s = Setup::space((N * 8) as u32, (N * 8) as u32, space);
    s.p.color.defaults.mode = mode;
    color(&mut s.p.color);
    let g = g(&mut s.p);
    s.clip.grade = Some(Arc::new(g));
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, Time::ZERO, &opts((N * 8) as u32, (N * 8) as u32), &move |_: &Need| Some(f.clone()))
}
fn patch(i: &Pic, k: usize) -> V4 {
    i.at(k % N * 8 + 4, k / N * 8 + 4)
}
fn transform_grade(p: &mut Project, a: &str, b: &str, tone: &str, gamut: bool) -> Grade {
    let s = schemas::transform_node();
    let mut n = Node { id: p.new_id(), kind: NodeType::Transform, ..Default::default() };
    n.params.set_text("in_space", a);
    n.params.set_text("out_space", b);
    n.params.set_json(s, "tone_map", &serde_json::json!(tone), None).unwrap();
    n.params.set_json(s, "gamut_map", &serde_json::json!(gamut), None).unwrap();
    Grade { output: n.id, nodes: vec![n], ..Default::default() }
}
fn close(got: V4, want: [f64; 3], tol: f64, what: &str) {
    for c in 0..3 {
        assert!((got[c] as f64 - want[c]).abs() <= tol * (1.0 + want[c].abs()), "{what}: channel {c} got {} want {}", got[c], want[c])
    }
}

#[test]
fn transform_node_matches_reference() {
    let mut codes = vec![];
    for i in 0..64 {
        codes.push([0.1 + 0.8 * i as f64 / 63.0; 3])
    }
    for i in 0..128 {
        let r = |k: u32| vnoise(i as f32 * 7.31 + k as f32 * 91.7, 0.5, 5) as f64;
        codes.push([0.15 + 0.6 * r(1), 0.15 + 0.6 * r(2), 0.15 + 0.6 * r(3)])
    }
    let (f, q) = patches(&codes);
    for (a, b) in [("slog3-sgamut3cine", "acescct"), ("nlog", "davinci-intermediate"), ("rec709", "pq"), ("srgb", "display-p3")] {
        let img = graded(a, PipelineMode::Bypass, &f, |_| {}, |p| transform_grade(p, a, b, "none", false));
        for (k, c) in q.iter().enumerate() {
            close(patch(&img, k), space(a).convert(space(b), *c), 3e-3, &format!("{a}->{b} patch {k} {c:?}"))
        }
    }
    for (a, b, peak) in [("slog3-sgamut3cine", "rec709", 100.0), ("applelog", "pq", 1000.0), ("nlog", "hlg", 1000.0)] {
        let img = graded(a, PipelineMode::Bypass, &f, |c| c.peak_nits = peak, |p| transform_grade(p, a, b, "drt", false));
        let d = DrtParams::new(Drt::Pounce, space(a).gamut, space(b), peak as f64);
        for (k, c) in q.iter().enumerate() {
            close(patch(&img, k), d.apply(c.map(|x| space(a).tf.decode(x))), 4e-3, &format!("drt {a}->{b} patch {k} {c:?}"))
        }
    }
}

/// Display light in, scene light out; HLG colours go through the luminance-based OOTF, so saturated patches differ from a per-channel one.
#[test]
fn inverse_rendering_matches_reference() {
    for (id, peak) in [("rec709", 100.0f64), ("pq", 1000.0), ("hlg", 1000.0), ("hlg", 4000.0)] {
        let disp = space(id);
        let d = DrtParams::new(Drt::Pounce, space("linear-rec2020").gamut, disp, peak);
        let mut nits = vec![];
        for i in 0..32 {
            nits.push([d.peak * 0.9 * (i as f64 + 1.0) / 32.0; 3])
        }
        for t in [[0.6, 0.2, 0.1], [0.1, 0.5, 0.2], [0.1, 0.15, 0.7], [0.5, 0.45, 0.1], [0.05, 0.3, 0.35], [0.45, 0.1, 0.4]] {
            for k in [0.1, 0.4, 1.0] {
                nits.push(t.map(|v| v * k * d.peak))
            }
        }
        let code = |n: [f64; 3]| match disp.tf {
            Transfer::Pq => n.map(nits_to_pq),
            Transfer::Hlg => hlg_scene(n, peak, disp.gamut.luma()).map(hlg_oetf),
            t => n.map(|v| t.encode(v / d.scale)),
        };
        let (f, q) = patches(&nits.iter().map(|n| code(*n)).collect::<Vec<_>>());
        let img = graded(
            id,
            PipelineMode::Bypass,
            &f,
            |c| c.peak_nits = peak as f32,
            |p| transform_grade(p, id, "linear-rec2020", "inverse_drt", false),
        );
        let back = d.to_display.inverse();
        for (k, n) in nits.iter().enumerate() {
            // reference: the display light of the code value the shader actually received (half precision)
            let seen = match disp.tf {
                Transfer::Pq => q[k].map(pq_to_nits),
                Transfer::Hlg => {
                    let e = q[k].map(hlg_inv_oetf);
                    let l = disp.gamut.luma();
                    let y: f64 = (0..3).map(|c| e[c] * l[c]).sum();
                    e.map(|v| v * y.powf(hlg_gamma(peak) - 1.0) * peak)
                }
                t => q[k].map(|v| t.decode(v) * d.scale),
            };
            for c in 0..3 {
                assert!((seen[c] - n[c]).abs() <= 0.02 * n[c] + 0.5, "reference OOTF round trip {id} {n:?} -> {seen:?}")
            }
            let want = back.apply(seen.map(|v| d.ts.inv(v.min(d.peak * 0.99999))));
            close(patch(&img, k), want, 0.012, &format!("{id} {peak} nits {n:?}"));
        }
    }
}
