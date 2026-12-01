//! Rules of node graphs: what is wired is what is seen.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 64;
const H: u32 = 64;

fn grey(v: f32) -> FrameRef {
    frame(&Pic::from_fn(W as usize, H as usize, |_, _, _, _| [v, v, v, 1.0]))
}
fn node(id: Id, kind: NodeType, inputs: &[Id], v: Value) -> Node {
    let mut n = Node { id, kind, inputs: inputs.to_vec(), ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        n.params.set_json(n.schema(), k, x, None).unwrap()
    }
    n
}
fn project(g: Grade) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::new(W, H);
    s.clip.grade = Some(Arc::new(g));
    s.build()
}
fn shot(g: Grade, v: f32) -> (Pic, RenderInfo) {
    let (p, q) = project(g);
    let f = grey(v);
    render_info(&Plan::build(&p, &q, Time::ZERO, &opts(W, H)), &move |_: &Need| Some(f.clone()))
}
fn centre(g: Grade) -> f32 {
    let (p, info) = shot(g, 0.4);
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    p.at(32, 32)[0]
}
fn one_stop() -> f32 {
    centre(Grade { nodes: vec![node(10, NodeType::Corrector, &[0], json!({"exposure": 1}))], output: 10, ..Default::default() })
}

#[test]
fn mixers_of_any_width() {
    let want = one_stop();
    for kind in [NodeType::Parallel, NodeType::Layer] {
        for n in [1u64, 2, 4, 5, 12, 15, 16, 17, 20, 32] {
            let mut nodes: Vec<Node> = (0..n).map(|i| node(10 + i, NodeType::Corrector, &[0], json!({"exposure": 1}))).collect();
            let ids: Vec<Id> = (0..n).map(|i| 10 + i).collect();
            nodes.push(node(1000, kind, &ids, json!({})));
            let g = Grade { nodes, output: 1000, ..Default::default() };
            let c = grade::compile(&g, Time::ZERO, pn_color::space("davinci-intermediate"), 1.78, luts::LutStore::global());
            assert!(!c.is_identity(), "{kind:?} with {n} branches");
            let got = centre(g);
            assert!((got - want).abs() < 2e-3, "{kind:?} with {n} branches: {got} want {want}");
        }
    }
}
/// Branches of several nodes with windows and a qualifier, all different: the mean is the mean of what each gives alone.
#[test]
fn wide_mixers_mix_the_right_values() {
    let branch = |i: u64| {
        vec![
            node(100 + i, NodeType::Corrector, &[0], json!({"exposure": i as f64 * 0.05})),
            node(200 + i, NodeType::Corrector, &[100 + i], json!({"offset": [0.002 * i as f64, 0, 0, 0]})),
        ]
    };
    let n = 24u64;
    let mut nodes: Vec<Node> = (0..n).flat_map(branch).collect();
    let ids: Vec<Id> = (0..n).map(|i| 200 + i).collect();
    nodes.push(node(1000, NodeType::Parallel, &ids, json!({})));
    let space = |g: Grade| {
        // display-referred clip in a bypassed pipeline: node values are what is seen
        let mut s = Setup::new(W, H);
        s.p.color.defaults.mode = PipelineMode::Bypass;
        s.clip.grade = Some(Arc::new(g));
        let (p, q) = s.build();
        let f = grey(0.4);
        render_at(&p, &q, Time::ZERO, &opts(W, H), &move |_: &Need| Some(f.clone())).at(32, 32)
    };
    let got = space(Grade { nodes, output: 1000, ..Default::default() });
    let mut sum = [0f32; 3];
    for i in 0..n {
        let c = space(Grade { nodes: branch(i), output: 200 + i, ..Default::default() });
        (0..3).for_each(|k| sum[k] += c[k] / n as f32)
    }
    assert!((0..3).all(|k| (got[k] - sum[k]).abs() < 2e-3), "{got:?} want {sum:?}");
}
/// A node without any setting, a disabled one and one mixed out hand on the picture, not the key of the node before them.
#[test]
fn neutral_nodes_have_no_key() {
    let build = |second: Node, by_key: bool| {
        let mut a = node(10, NodeType::Corrector, &[0], json!({"exposure": 1}));
        let mut w = Window { id: 5, kind: WindowType::Circle, ..Default::default() };
        w.params.set(schemas::window(), "center", [0.0, 0.0, 0.0, 0.0], None).unwrap();
        a.windows.push(w);
        let base = node(12, NodeType::Corrector, &[0], json!({"exposure": -2}));
        let last = if by_key {
            Node { key_in: 11, ..node(13, NodeType::Corrector, &[0], json!({"exposure": -2})) }
        } else {
            node(13, NodeType::Layer, &[12, 11], json!({}))
        };
        Grade { nodes: vec![a, second, base, last], output: 13, ..Default::default() }
    };
    for by_key in [false, true] {
        let want = centre(build(node(11, NodeType::Corrector, &[10], json!({"exposure": 1e-4})), by_key));
        let disabled = Node { enabled: false, ..node(11, NodeType::Corrector, &[10], json!({"exposure": 3})) };
        for (what, n) in [
            ("neutral", node(11, NodeType::Corrector, &[10], json!({}))),
            ("disabled", disabled),
            ("mixed out", node(11, NodeType::Corrector, &[10], json!({"exposure": 3, "mix": 0}))),
            ("splitter", node(11, NodeType::Splitter, &[10], json!({}))),
            ("unchosen effect", node(11, NodeType::Fx, &[10], json!({}))),
        ] {
            let got = centre(build(n, by_key));
            assert!((got - want).abs() < 2e-3, "{what}, key input {by_key}: {got} want {want}");
        }
    }
    // a window's own key still counts
    let mut a = node(10, NodeType::Corrector, &[0], json!({"exposure": 1}));
    let mut w = Window { id: 5, kind: WindowType::Circle, ..Default::default() };
    w.params.set(schemas::window(), "center", [0.0, 0.0, 0.0, 0.0], None).unwrap();
    a.windows.push(w);
    let g = Grade {
        nodes: vec![a, node(12, NodeType::Corrector, &[0], json!({"exposure": -2})), node(13, NodeType::Layer, &[12, 10], json!({}))],
        output: 13,
        ..Default::default()
    };
    assert!(centre(g) < 0.3);
}
/// A temporal effect as a node compares its input with its input at neighbouring frames, whatever else the clip has.
#[test]
fn temporal_nodes_see_neighbours() {
    const RATE: FrameRate = FrameRate::new(24, 1);
    let ramp = |seed: u64, amount: f32| {
        Pic::from_fn(96, 96, |u, _, x, y| {
            let mut h = (y as u64 * 96 + x as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ seed.wrapping_mul(0xd1b5_4a32_d192_ed03);
            h = (h ^ (h >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let v = 0.2 + 0.4 * u + (((h >> 40) & 0xffff) as f32 / 65535.0 - 0.5) * amount;
            [v, v, v, 1.0]
        })
    };
    let fx_node = |kind: &str, v: Value| {
        let e = effect(kind, v);
        let n = Node { id: 7, kind: NodeType::Fx, fx: kind.into(), params: e.params, ..Default::default() };
        Some(Arc::new(Grade { output: 7, nodes: vec![n], ..Default::default() }))
    };
    let shot = |grade: Option<Arc<Grade>>, fx: Vec<Effect>, frames: &[FrameRef]| {
        let mut s = Setup::new(96, 96);
        (s.clip.grade, s.clip.fx) = (grade, fx);
        let (p, q) = s.build();
        let pick = |n: &Need| frames.get(RATE.to_frame(n.about()).clamp(0, 8) as usize).cloned();
        render_at(&p, &q, RATE.from_frame(4), &opts(96, 96), &pick)
    };
    let noisy: Vec<FrameRef> = (0..9).map(|i| frame_idx(&ramp(i, 0.08), i as i64)).collect();
    let clean = ramp(0, 0.0);
    let error = |p: Pic| mse(&p, &clean).sqrt() as f32;
    let nr = json!({"frames": 3, "t_luma": 100, "t_chroma": 100, "motion": 0, "luma": 0, "chroma": 0});
    let on_clip = || vec![effect("noise_reduction", json!({"frames": 2, "t_luma": 1, "t_chroma": 1, "luma": 0, "chroma": 0, "mix": 1}))];
    let (raw, node) = (error(shot(None, vec![], &noisy)), error(shot(fx_node("noise_reduction", nr.clone()), vec![], &noisy)));
    assert!(node < raw * 0.6, "node {node}, source {raw}");
    let both = error(shot(fx_node("noise_reduction", nr.clone()), on_clip(), &noisy));
    assert!((both - node).abs() < raw * 0.08, "with an effect on the clip {both}, without {node}");
    // brightness that jumps from frame to frame
    let steps = [0.50f32, 0.46, 0.54, 0.47, 0.56, 0.45, 0.53, 0.47, 0.52];
    let jumps: Vec<FrameRef> = steps.iter().enumerate().map(|(i, v)| frame_idx(&Pic::flat(96, 96, [*v, *v, *v, 1.0]), i as i64)).collect();
    let flicker = fx_node("flicker_removal", json!({"frames": 3, "strength": 100}));
    let got = shot(flicker.clone(), vec![], &jumps).at(48, 48)[0];
    let mean = steps[1..8].iter().sum::<f32>() / 7.0;
    assert!((got - mean).abs() < 0.03, "flicker removal: {got}, frame {} mean {mean}", steps[4]);
    // of a title there are no neighbours to see: that is said
    let mut s = Setup::new(96, 96);
    (s.clip.grade, s.clip.kind) = (flicker, ClipKind::Title);
    let (p, q) = s.build();
    let (_, info) = render_info(&Plan::build(&p, &q, RATE.from_frame(4), &opts(96, 96)), &|_: &Need| None);
    assert!(info.warnings.iter().any(|w| w.contains("media clips only")), "{:?}", info.warnings);
}
