//! Node graphs with neighbourhood work: wiring, keys, effects and colour spaces inside grades.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 480;
const H: u32 = 270;

/// Builds a grade node by node; inputs are node ids (0 = source).
#[derive(Default)]
struct Build {
    g: Grade,
    next: Id,
}
impl Build {
    fn add(&mut self, kind: NodeType, inputs: &[Id], v: Value) -> Id {
        self.next += 1;
        let id = 100 + self.next;
        let mut n = Node { id, kind, inputs: inputs.to_vec(), ..Default::default() };
        let s = match kind {
            NodeType::Transform => schemas::transform_node(),
            NodeType::Layer => schemas::layer(),
            _ => schemas::node(),
        };
        for (k, x) in v.as_object().unwrap() {
            n.params.set_json(s, k, x, None).unwrap()
        }
        self.g.nodes.push(n);
        self.g.output = id;
        id
    }
    fn node(&mut self, id: Id) -> &mut Node {
        self.g.nodes.iter_mut().find(|n| n.id == id).unwrap()
    }
    fn fx(&mut self, input: Id, kind: &str, v: Value) -> Id {
        let id = self.add(NodeType::Fx, &[input], json!({}));
        let e = effect(kind, v);
        let n = self.node(id);
        n.fx = kind.into();
        n.params = e.params;
        id
    }
    fn window(&mut self, node: Id, kind: WindowType, v: Value) {
        let mut w = Window { id: 500, kind, ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            w.params.set_json(schemas::window(), k, x, None).unwrap()
        }
        self.node(node).windows = vec![w];
    }
}
fn run(sc: Scene, g: Grade) -> Pic {
    let mut s = Setup::new(W, H);
    s.clip.grade = Some(Arc::new(g));
    let (p, q) = s.build();
    let f = scene_frame(sc, W as usize, H as usize);
    render_at(&p, &q, Time::ZERO, &opts(W, H), &move |_: &Need| Some(f.clone()))
}
fn plain(sc: Scene) -> Pic {
    run(sc, Grade::default())
}

#[test]
fn splitter_and_combiner_give_the_picture_back() {
    for blur in [0.0, 6.0] {
        let mut b = Build::default();
        let split = b.add(NodeType::Splitter, &[0], json!({}));
        let ch: Vec<Id> = (0..3).map(|_| b.add(NodeType::Corrector, &[split], json!({"blur": blur}))).collect();
        b.add(NodeType::Combiner, &ch, json!({}));
        let mut w = Build::default();
        w.add(NodeType::Corrector, &[0], json!({"blur": blur}));
        let db = psnr(&run(Scene::Vista, b.g), &run(Scene::Vista, w.g));
        assert!(db > 55.0, "blur {blur}: {db:.1} dB");
    }
}
#[test]
fn long_and_wide_graphs() {
    // forty nodes in a row, every other one with neighbourhood work; the small blurs add up, everything else cancels out
    let mut b = Build::default();
    let mut last = 0;
    for i in 0..40 {
        let v = match i % 4 {
            0 => json!({"offset": [0.01, 0.0, 0.0, 0.0]}),
            1 => json!({"offset": [-0.01, 0.0, 0.0, 0.0]}),
            2 => json!({"blur": 0.2}),
            _ => json!({"exposure": 0.0}),
        };
        last = b.add(NodeType::Corrector, &[last], v)
    }
    let db = psnr(&run(Scene::Vista, b.g), &plain(Scene::Vista));
    assert!(db > 45.0, "{db:.1} dB");
    // twelve branches into one parallel mixer: the mean of identical branches is the branch
    let mix = |n: usize| {
        let mut b = Build::default();
        let ids: Vec<Id> = (0..n).map(|_| b.add(NodeType::Corrector, &[0], json!({"blur": 4, "exposure": 0.2}))).collect();
        b.add(NodeType::Parallel, &ids, json!({}));
        run(Scene::Vista, b.g)
    };
    assert!(psnr(&mix(12), &mix(1)) > 50.0);
}
/// Extreme saturation pushes values far outside the gamut again and again; nothing may turn into NaN.
#[test]
fn chains_of_extreme_nodes_stay_finite() {
    for v in [json!({"saturation": 100}), json!({"contrast": 4.0, "blur": 1}), json!({"exposure": 8}), json!({"exposure": -8, "blur": 1})] {
        let mut b = Build::default();
        let mut last = 0;
        for _ in 0..10 {
            last = b.add(NodeType::Corrector, &[last], v.clone())
        }
        assert!(run(Scene::Vista, b.g).finite(), "{v}");
    }
}
#[test]
fn effects_inside_grades_work_like_outside() {
    // with a bypassed pipeline node space is display space
    for (id, v) in [
        ("invert", json!({})),
        ("mosaic", json!({"size": 40})),
        ("gaussian_blur", json!({"radius": 30})),
        ("vignette", json!({"amount": 80})),
    ] {
        let shot = |inside: bool| {
            let mut s = Setup::new(W, H);
            s.p.color.defaults.mode = PipelineMode::Bypass;
            if inside {
                let mut b = Build::default();
                b.fx(0, id, v.clone());
                s.clip.grade = Some(Arc::new(b.g));
            } else {
                s.clip.fx = vec![effect(id, v.clone())];
            }
            let (p, q) = s.build();
            let f = scene_frame(Scene::Vista, W as usize, H as usize);
            render_at(&p, &q, Time::ZERO, &opts(W, H), &move |_: &Need| Some(f.clone()))
        };
        let db = psnr(&shot(true), &shot(false));
        assert!(db > 45.0, "{id}: {db:.1} dB");
    }
}
#[test]
fn an_effect_node_obeys_its_window() {
    let mut b = Build::default();
    let id = b.fx(0, "invert", json!({}));
    b.window(id, WindowType::Circle, json!({"center": [0.5, 0.5], "size": [0.2, 0.2]}));
    let (out, src) = (run(Scene::Vista, b.g), plain(Scene::Vista));
    let (c, e) = ((W / 2) as usize, 4usize);
    assert!((0..3).any(|k| (out.at(c, 135)[k] - src.at(c, 135)[k]).abs() > 0.1), "nothing changed inside");
    assert!((0..3).all(|k| (out.at(e, e)[k] - src.at(e, e)[k]).abs() < 4e-3), "changed outside {:?} {:?}", out.at(e, e), src.at(e, e));
}
#[test]
fn a_key_of_another_node_limits_this_one() {
    let mut b = Build::default();
    let a = b.add(NodeType::Corrector, &[0], json!({}));
    b.window(a, WindowType::Linear, json!({"center": [0.25, 0.5], "size": [0.2, 0.6]}));
    let c = b.add(NodeType::Corrector, &[a], json!({"exposure": 1.0, "blur": 3}));
    b.node(c).key_in = a;
    let (out, src) = (run(Scene::Portrait, b.g), plain(Scene::Portrait));
    let (l, r) = ((60, 135), (400, 135));
    assert!(luma(out.at(l.0, l.1)) > luma(src.at(l.0, l.1)) + 0.05, "{} {}", luma(out.at(l.0, l.1)), luma(src.at(l.0, l.1)));
    assert!((luma(out.at(r.0, r.1)) - luma(src.at(r.0, r.1))).abs() < 5e-3, "{} {}", luma(out.at(r.0, r.1)), luma(src.at(r.0, r.1)));
}
#[test]
fn transform_nodes_come_back() {
    let mut b = Build::default();
    let t = b.add(NodeType::Transform, &[0], json!({"in_space": "", "out_space": "slog3-sgamut3cine"}));
    let m = b.add(NodeType::Corrector, &[t], json!({"blur": 0}));
    b.add(NodeType::Transform, &[m], json!({"in_space": "slog3-sgamut3cine", "out_space": ""}));
    let db = psnr(&run(Scene::Vista, b.g), &plain(Scene::Vista));
    assert!(db > 55.0, "{db:.1} dB");
}
#[test]
fn unknown_parts_are_reported() {
    let mut b = Build::default();
    let t = b.add(NodeType::Transform, &[0], json!({}));
    b.node(t).params.set_text("in_space", "no-such-space");
    let f = b.add(NodeType::Fx, &[t], json!({}));
    b.node(f).fx = "no_such_effect".into();
    let mut s = Setup::new(W, H);
    s.clip.grade = Some(Arc::new(b.g));
    s.clip.fx = vec![Effect::new(9, "not_an_effect"), effect("lut", json!({"path": "/no/such/file.cube"}))];
    let (p, q) = s.build();
    let fr = scene_frame(Scene::Vista, W as usize, H as usize);
    let (img, info) = render_info(&Plan::build(&p, &q, Time::ZERO, &opts(W, H)), &move |_: &Need| Some(fr.clone()));
    for what in ["no-such-space", "no_such_effect", "not_an_effect", "lut"] {
        assert!(info.warnings.iter().any(|w| w.contains(what)), "{what} not mentioned in {:?}", info.warnings);
    }
    assert!(img.finite());
}
