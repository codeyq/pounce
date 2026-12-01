//! Grades of groups: before and after the clip's own, in the clip's node space, the timeline's grade after everything.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 480;
const H: u32 = 270;

fn grade(first: Id, nodes: &[Value]) -> Grade {
    let mut g = Grade::default();
    for (i, v) in nodes.iter().enumerate() {
        let mut n = Node { id: first + i as Id, inputs: vec![g.output], ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            n.params.set_json(schemas::node(), k, x, None).unwrap()
        }
        g.output = n.id;
        g.nodes.push(n);
    }
    g
}
/// Grades of a group before and after the clip's own.
#[derive(Clone, Default)]
struct Look {
    pre: Option<Grade>,
    own: Option<Grade>,
    post: Option<Grade>,
    timeline: Option<Grade>,
}
fn project(space: &str, pipeline: ColorPipeline, l: &Look) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::space(W, H, space);
    s.p.color.defaults = pipeline;
    s.clip.grade = l.own.clone().map(Arc::new);
    if l.pre.is_some() || l.post.is_some() {
        s.p.groups.push(GradeGroup { id: 7000, name: "g".into(), pre: l.pre.clone().map(Arc::new), post: l.post.clone().map(Arc::new), ..Default::default() });
        s.clip.group = 7000;
    }
    let (p, q) = s.build();
    let mut p = Project::clone(&p);
    p.seq_mut(q.id).unwrap().grade = l.timeline.clone().map(Arc::new);
    let q = p.seq(q.id).unwrap().clone();
    (Arc::new(p), q)
}
fn shot(space: &str, pipeline: &ColorPipeline, l: &Look) -> Pic {
    let (p, q) = project(space, pipeline.clone(), l);
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    render_at(&p, &q, Time::ZERO, &opts(W, H), &move |_: &Need| Some(f.clone()))
}
fn pipelines() -> Vec<(&'static str, ColorPipeline)> {
    let lut = ColorPipeline { mode: PipelineMode::Lut, lut: "builtin:teal_orange".into(), lut_mix: 1.0, ..Default::default() };
    vec![
        ("nlog", ColorPipeline::default()),
        ("rec709", ColorPipeline::default()),
        ("slog3-sgamut3cine", ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() }),
        ("nlog", lut),
    ]
}

#[test]
fn groups_are_the_same_nodes_in_one_graph() {
    let (a, b, c) = (
        vec![json!({"exposure": 0.4, "contrast": 1.15})],
        vec![json!({"lift": [0.03, 0.0, -0.02, 0.0]}), json!({"saturation": 1.3})],
        vec![json!({"offset": [0.0, 0.02, 0.0, 0.0], "contrast": 0.9})],
    );
    let all: Vec<Value> = [a.clone(), b.clone(), c.clone()].concat();
    for (space, pipe) in pipelines() {
        let one = shot(space, &pipe, &Look { own: Some(grade(100, &all)), ..Default::default() });
        let split = Look { pre: Some(grade(200, &a)), own: Some(grade(300, &b)), post: Some(grade(400, &c)), timeline: None };
        assert_eq!(max_diff(&one, &shot(space, &pipe, &split)), 0.0, "{space}");
        // without one of its parts
        let no_own = Look { pre: Some(grade(200, &[a.clone(), b.clone()].concat())), own: None, post: split.post.clone(), timeline: None };
        assert_eq!(max_diff(&one, &shot(space, &pipe, &no_own)), 0.0, "{space}");
        let only_after = Look { own: Some(grade(300, &all[..3])), post: split.post.clone(), ..Default::default() };
        assert_eq!(max_diff(&one, &shot(space, &pipe, &only_after)), 0.0, "{space}");
        // the order is before, own, after
        let swapped = Look { pre: split.post.clone(), post: split.pre.clone(), ..split.clone() };
        assert!(max_diff(&one, &shot(space, &pipe, &swapped)) > 0.01, "{space}");
    }
}
#[test]
fn neighbourhood_work_keys_and_branches_across_parts() {
    let pipe = ColorPipeline::default();
    let mut parallel = grade(300, &[json!({"exposure": 0.3}), json!({"saturation": 0.4})]);
    parallel.nodes[1].inputs = vec![0];
    parallel.nodes.push(Node { id: 302, kind: NodeType::Parallel, inputs: vec![300, 301], ..Default::default() });
    parallel.output = 302;
    let nodes = vec![
        Node { id: 500, kind: NodeType::Splitter, inputs: vec![], ..Default::default() },
        Node { id: 501, inputs: vec![500], ..Default::default() },
        Node { id: 502, kind: NodeType::Combiner, inputs: vec![501, 500, 500], ..Default::default() },
    ];
    let split = Grade { nodes, output: 502, ..Default::default() };
    let look = Look {
        pre: Some(grade(200, &[json!({"blur": 5, "exposure": 0.2})])),
        own: Some(parallel.clone()),
        post: Some(grade(400, &[json!({"nr_luma": 30, "contrast": 1.1}), json!({"sharpen": 60})])),
        timeline: None,
    };
    let mut all = look.pre.clone().unwrap();
    for n in &mut parallel.nodes {
        n.inputs.iter_mut().filter(|i| **i == 0).for_each(|i| *i = 200)
    }
    all.nodes.extend(parallel.nodes.clone());
    let mut after = look.post.clone().unwrap();
    after.nodes[0].inputs = vec![302];
    all.output = after.output;
    all.nodes.extend(after.nodes);
    assert_eq!(max_diff(&shot("nlog", &pipe, &look), &shot("nlog", &pipe, &Look { own: Some(all), ..Default::default() })), 0.0);
    // nodes without a connection read what comes before them, not the bare clip
    let before = grade(200, &[json!({"exposure": 1.0})]);
    let a = shot("nlog", &pipe, &Look { pre: Some(before.clone()), own: Some(split), ..Default::default() });
    let b = shot("nlog", &pipe, &Look { pre: Some(before), ..Default::default() });
    assert!(psnr(&a, &b) > 55.0, "{:.1}", psnr(&a, &b));
    // the key of a group's node can be looked at on a clip
    let mut w = grade(200, &[json!({"exposure": 0.5})]);
    let mut win = Window { id: 9000, kind: WindowType::Circle, ..Default::default() };
    win.params.set_json(schemas::window(), "size", &json!([0.2, 0.2]), None).unwrap();
    w.nodes[0].windows = vec![win];
    let (p, q) = project("nlog", pipe, &Look { pre: Some(w), own: Some(grade(300, &[json!({"contrast": 1.2})])), ..Default::default() });
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    let clip = q.video[0].clips[0].id;
    let k = render_at(&p, &q, Time::ZERO, &RenderOpts { key: Some((clip, 200)), ..opts(W, H) }, &move |_: &Need| Some(f.clone()));
    assert!(k.at(240, 135)[0] > 0.99 && k.at(4, 4)[0] < 0.01, "{:?} {:?}", k.at(240, 135), k.at(4, 4));
}
#[test]
fn the_timeline_comes_after_the_group() {
    for (space, pipe) in pipelines() {
        let look = Look {
            pre: Some(grade(200, &[json!({"exposure": 0.3})])),
            post: Some(grade(400, &[json!({"saturation": 3.0})])),
            ..Default::default()
        };
        let timeline = Some(grade(600, &[json!({"saturation": 0.0})]));
        let p = shot(space, &pipe, &Look { timeline: timeline.clone(), ..look.clone() });
        let spread = p.px.iter().map(|c| (c[0] - c[1]).abs().max((c[1] - c[2]).abs())).fold(0.0, f32::max);
        assert!(spread < 2e-3, "{space}: colour {spread} after a timeline without any");
        // the other way round the group has nothing left to saturate
        let q = shot(
            space,
            &pipe,
            &Look {
                post: Some(grade(400, &[json!({"saturation": 0.0})])),
                timeline: Some(grade(600, &[json!({"saturation": 3.0})])),
                ..Default::default()
            },
        );
        assert!(max_diff(&p, &shot(space, &pipe, &look)) > 0.05 && q.finite(), "{space}");
    }
}
#[test]
fn both_shaders_agree_on_groups() {
    let look = Look {
        pre: Some(grade(200, &[json!({"exposure": 0.4, "temp": 10})])),
        own: Some(grade(300, &[json!({"lift": [0.02, 0, 0, 0], "gamma": [1.1, 1, 1, 1]}), json!({"blur": 3})])),
        post: Some(grade(400, &[json!({"contrast": 1.2, "saturation": 0.8})])),
        timeline: Some(grade(600, &[json!({"offset": [0.01, 0.0, 0.0, 0.0]})])),
    };
    let (p, q) = project("nlog", ColorPipeline::default(), &look);
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    let shot = |exact: bool| {
        let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact, ..RenderOpts::new(W, H) });
        let main = &pn_gpu::gpu().main;
        let t = main.texture(W, H, pn_gpu::fmt::RGBA16F);
        let mut cmd = main.cmd("t");
        let f = f.clone();
        let info = Renderer::new().unwrap().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &t, main).unwrap();
        cmd.commit().wait().unwrap();
        (Pic::from_image(&read_image(main, &t, "rec709").unwrap()), info.jit)
    };
    let (a, b) = (shot(false), shot(true));
    assert!(!a.1 && b.1 && max_diff(&a.0, &b.0) < 2e-3, "{}", max_diff(&a.0, &b.0));
}
/// Every plan of an unchanged project shows a clip with the very same graph; editing and undoing go through distinct ones.
#[test]
fn combined_graphs_are_shared_and_follow_edits() {
    let look = |e: f64| Look {
        pre: Some(grade(200, &[json!({"exposure": e})])),
        own: Some(grade(300, &[json!({"contrast": 1.1})])),
        ..Default::default()
    };
    let (p, q) = project("nlog", ColorPipeline::default(), &look(0.2));
    let of = |p: &ProjectRef, q: &SequenceRef, f: i64| {
        let plan = Plan::build(p, q, q.rate.from_frame(f), &RenderOpts::new(W, H));
        let Item::Layer(l) = &plan.items[0] else { panic!() };
        l.grade.clone().unwrap()
    };
    let first = of(&p, &q, 0);
    assert!(Arc::ptr_eq(&first, &of(&p, &q, 5)), "the same graph for every frame");
    // an edit of the group
    let mut e = Project::clone(&p);
    e.groups[0].pre = Some(Arc::new(grade(200, &[json!({"exposure": 0.9})])));
    let e = Arc::new(e);
    let edited = of(&e, e.seq(q.id).unwrap(), 0);
    assert!(!Arc::ptr_eq(&first, &edited) && edited.nodes[0].params != first.nodes[0].params);
    // undo brings the old project back: its graph, not the edited one
    assert!(Arc::ptr_eq(&first, &of(&p, &q, 3)));
    // many projects later it is still right
    for i in 0..300 {
        let (p, q) = project("nlog", ColorPipeline::default(), &look(i as f64 * 0.01));
        let g = of(&p, &q, 0);
        let v = g.nodes[0].params.value(schemas::node(), "exposure", Time::ZERO)[0];
        assert!((v - i as f32 * 0.01).abs() < 1e-6, "{i}: {v}");
    }
    assert_eq!(of(&p, &q, 0).nodes[0].params, first.nodes[0].params);
    // temporal noise reduction of a group asks for its neighbours
    let (p, q) = project(
        "nlog",
        ColorPipeline::default(),
        &Look { post: Some(grade(400, &[json!({"nr_frames": 2, "nr_t_luma": 40})])), ..Default::default() },
    );
    assert_eq!(Plan::build(&p, &q, Time::SECOND, &RenderOpts::new(W, H)).needs.len(), 5);
}
