//! Node programs never make a picture wait for a compiler, and the interpreter and the specialised shader draw the same picture.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const W: u32 = 640;
const H: u32 = 360;

fn chain(n: usize, at: impl Fn(usize) -> Value) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::space(W, H, "nlog");
    let mut g = Grade::default();
    for i in 0..n {
        let mut nd = Node { id: 900 + i as Id, inputs: vec![g.output], ..Default::default() };
        for (k, v) in at(i).as_object().unwrap() {
            nd.params.set_json(schemas::node(), k, v, None).unwrap()
        }
        g.output = nd.id;
        g.nodes.push(nd);
    }
    s.clip.grade = Some(Arc::new(g));
    s.build()
}
fn rich(i: usize) -> Value {
    json!({"exposure": 0.05 + 0.001 * i as f64, "contrast": 1.03, "saturation": 1.02, "shadows": 4, "gain": [1.01, 1.0, 0.99, 1.0]})
}
/// One picture by `r`, seconds it took to record.
fn shot(r: &Renderer, (p, q): &(ProjectRef, SequenceRef), o: &RenderOpts) -> (Pic, RenderInfo, f64) {
    let plan = Plan::build(p, q, Time::ZERO, o);
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    let main = &gpu().main;
    let t = main.texture(o.w, o.h, fmt::RGBA16F);
    let t0 = Instant::now();
    let mut cmd = main.cmd("t");
    let info = r.render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &t, main).unwrap();
    let spent = t0.elapsed().as_secs_f64();
    cmd.commit().wait().unwrap();
    (Pic::from_image(&read_image(main, &t, "rec709").unwrap()), info, spent)
}
/// Renders until the specialised shader is in use.
fn settled(r: &Renderer, p: &(ProjectRef, SequenceRef), o: &RenderOpts) -> Pic {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let (pic, info, _) = shot(r, p, o);
        if info.jit {
            return pic;
        }
        assert!(Instant::now() < end, "the specialised shader never came");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn both_ways_draw_the_same_picture() {
    let graphs: Vec<(ProjectRef, SequenceRef)> = vec![
        chain(3, rich),
        chain(12, rich),
        // in several passes
        chain(4, |i| if i == 1 { json!({"blur": 6, "exposure": 0.2}) } else { rich(i) }),
        chain(3, |i| json!({"qual_on": 1, "qual_hue": [0.1, 0.3, 0.1], "qual_clean": [10, 0.1, 0, 2], "exposure": 0.1 * i as f64})),
        // tone zones, recovery and log wheels
        chain(
            2,
            |i| json!({"hdr_high": [0.2, -0.1, -2.0, 1.1], "hdr_dark": [0, 0.1, 1.5, 0.9], "highlights": -60, "log_high": [0.02, 0, 0, -0.2 * i as f64], "log_mid": [0, 0, 0.03, 0]}),
        ),
    ];
    for (i, g) in graphs.iter().enumerate() {
        for q in [Quality::Normal, Quality::High] {
            let r = Renderer::new().unwrap();
            let o = RenderOpts { quality: q, ..RenderOpts::new(W, H) };
            let (interpreted, info, _) = shot(&r, g, &o);
            assert!(!info.jit && info.warnings.is_empty(), "graph {i}: {:?}", info.warnings);
            let fast = settled(&r, g, &o);
            let exact = shot(&Renderer::new().unwrap(), g, &RenderOpts { exact: true, ..o.clone() });
            assert!(exact.1.jit);
            let (a, b) = (max_diff(&interpreted, &fast), max_diff(&fast, &exact.0));
            println!("graph {i} {q:?}: interpreter {a:.5}, exact {b:.5}");
            assert!(a < 2e-3 && b == 0.0, "graph {i} {q:?}: {a} {b}");
        }
    }
}
#[test]
fn nothing_waits_for_the_compiler() {
    let r = Renderer::new().unwrap();
    let o = RenderOpts { quality: Quality::High, ..RenderOpts::new(W, H) };
    // the interpreter's own pipelines exist (they are made at start)
    shot(&r, &chain(1, |_| json!({"exposure": 0.1})), &o);
    shot(&r, &chain(2, |_| json!({"exposure": 0.1, "blur": 2})), &o);
    for n in [1usize, 6, 24] {
        let g = chain(n, |i| if i == 0 { json!({"hue": 3.0, "lum_mix": 50, "contrast": 1.1}) } else { rich(i + n) });
        let (pic, info, s) = shot(&r, &g, &o);
        println!("{n} nodes: first picture after {:.0} ms, interpreted", s * 1e3);
        assert!(!info.jit && pic.finite());
        assert!(s < 0.25, "{n} nodes: {s:.2} s");
        let t = Instant::now();
        settled(&r, &g, &o);
        println!("{n} nodes: specialised after {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
        // with the pipeline ready, pictures are recorded at once
        assert!(shot(&r, &g, &o).2 < 0.1);
    }
}
/// A render that is told of a clip ahead makes nothing at its cut: the program is there, for the way its pictures are drawn, and it is made once.
#[test]
fn what_is_made_ahead_is_there() {
    let r = Renderer::new().unwrap();
    let o = RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) };
    // how pictures of this kind are drawn is known from one of them
    shot(&r, &chain(1, |_| json!({"exposure": 0.31, "hue": 7.0})), &o);
    for n in [2usize, 5] {
        let g = chain(n, |i| json!({"exposure": 0.2, "lum_mix": 40, "hue": 3.0 + i as f64, "contrast": 1.2, "shadows": 11}));
        let plan = Plan::build(&g.0, &g.1, Time::ZERO, &o);
        let made = std::thread::scope(|s| s.spawn(|| r.ahead(&plan)).join().unwrap());
        assert_eq!((made, r.ahead(&plan)), (2, 0), "its library and its pipeline, once");
        let before = pn_gpu::made_here();
        let (_, info, _) = shot(&r, &g, &o);
        assert!(info.jit && info.interpreted == 0);
        assert_eq!(pn_gpu::made_here_since(before), Vec::<String>::new());
    }
    // a grade of nothing, and one that looks around itself, are none of its business
    for g in [chain(0, |_| json!({})), chain(2, |_| json!({"blur": 6}))] {
        assert_eq!(r.ahead(&Plan::build(&g.0, &g.1, Time::ZERO, &o)), 0);
    }
}
#[test]
fn the_newest_program_is_compiled_first_and_old_ones_may_drop_out() {
    let r = Renderer::new().unwrap();
    let o = RenderOpts::new(W, H);
    shot(&r, &chain(1, |_| json!({"exposure": 0.1})), &o);
    // dragging through many different structures
    let all: Vec<_> = (0..40usize)
        .map(|k| {
            chain(1 + k % 7, move |i| {
                if (k >> (i % 4)) & 1 == 1 {
                    json!({"contrast": 1.1, "exposure": 0.1})
                } else {
                    json!({"saturation": 1.1, "lift": [0.01, 0, 0, 0]})
                }
            })
        })
        .collect();
    for g in &all {
        shot(&r, g, &o);
    }
    let t = Instant::now();
    settled(&r, all.last().unwrap(), &o);
    println!("last of 40 after {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    // an earlier one is asked for again when it is shown again
    settled(&r, &all[0], &o);
}
/// What a program leaves out because its nodes have it not: every kind of thing that a node may have, alone, is drawn by the specialised shader as by the
/// interpreter, which asks the node, and it is there to be seen.
#[test]
fn a_program_has_what_its_nodes_have() {
    fn one(build: impl Fn(&mut Node)) -> (ProjectRef, SequenceRef) {
        let mut s = Setup::space(W, H, "nlog");
        let mut n = Node { id: 900, ..Default::default() };
        // (the node does something wherever its key is)
        for (k, v) in [("exposure", json!(0.4)), ("saturation", json!(1.3))] {
            n.params.set_json(schemas::node(), k, &v, None).unwrap()
        }
        build(&mut n);
        s.clip.grade = Some(Arc::new(Grade { output: 900, nodes: vec![n], ..Default::default() }));
        s.build()
    }
    fn set(n: &mut Node, v: Value) {
        for (k, v) in v.as_object().unwrap() {
            n.params.set_json(schemas::node(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"))
        }
    }
    type Build = Box<dyn Fn(&mut Node)>;
    let mut all: Vec<(String, Build)> = vec![];
    let bent = || vec![[0.1, 0.8], [0.35, 0.25], [0.6, 0.75], [0.85, 0.3]];
    let hue: [(&str, fn(&mut Node) -> &mut Curve); 6] = [
        ("hue_hue", |n| &mut n.curves.hue_hue),
        ("hue_sat", |n| &mut n.curves.hue_sat),
        ("hue_lum", |n| &mut n.curves.hue_lum),
        ("lum_sat", |n| &mut n.curves.lum_sat),
        ("sat_sat", |n| &mut n.curves.sat_sat),
        ("sat_lum", |n| &mut n.curves.sat_lum),
    ];
    for (name, of) in hue {
        all.push((name.into(), Box::new(move |n| *of(n) = bent())));
    }
    let rgb: [(&str, fn(&mut Node) -> &mut Curve); 3] = [("r", |n| &mut n.curves.r), ("g", |n| &mut n.curves.g), ("b", |n| &mut n.curves.b)];
    for (name, of) in rgb {
        all.push((name.into(), Box::new(move |n| *of(n) = vec![[0.0, 0.1], [0.5, 0.62], [1.0, 0.9]])));
    }
    all.push(("zones".into(), Box::new(|n| set(n, json!({"hdr_light": [0.3, -0.2, -0.4, 1.2]})))));
    all.push(("perceptual zones".into(), Box::new(|n| set(n, json!({"hdr_light": [0.3, -0.2, -0.4, 1.2], "hdr_space": "perceptual"})))));
    for (mode, v) in [
        ("hsl", json!({"qual_hue": [0.1, 0.3, 0.1]})),
        ("rgb", json!({"qual_r": [0.4, 1.0, 0.1, 0.1]})),
        ("luma", json!({"qual_lum": [0.5, 1.0, 0.1, 0.1]})),
        ("volume", json!({})),
    ] {
        all.push((
            format!("a key by {mode}"),
            Box::new(move |n| {
                set(n, json!({"qual_on": 1, "qual_mode": mode}));
                set(n, v.clone());
                n.strokes = vec![KeyStroke { sub: false, colors: vec![[0.3, 0.45, 0.6], [0.5, 0.6, 0.7]] }];
            }),
        ));
    }
    let window = |kind: WindowType, v: Value| {
        let mut w = Window { id: 950, kind, ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            w.params.set_json(schemas::window(), k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"))
        }
        w.points = match kind {
            WindowType::Polygon => vec![[0.2, 0.2], [0.7, 0.3], [0.8, 0.8], [0.3, 0.7]],
            WindowType::Bezier => (0..24).map(|k| [0.5 + 0.25 * (k as f32 * 0.2618).cos(), 0.5 + 0.3 * (k as f32 * 0.2618).sin()]).collect(),
            _ => vec![],
        };
        w
    };
    let at = json!({"center": [0.45, 0.5], "size": [0.2, 0.3], "rotation": 20, "softness": [0.2, 0.1, 0.1, 0.2]});
    let tilted = json!({"center": [0.45, 0.5], "size": [0.2, 0.3], "track_persp": [0.3, 0.2]});
    let mut windows: Vec<(String, Vec<Window>)> = vec![];
    for (name, kind) in [("circle", WindowType::Circle), ("rectangle", WindowType::Linear), ("gradient", WindowType::Gradient), ("polygon", WindowType::Polygon), ("bezier", WindowType::Bezier)] {
        windows.push((name.into(), vec![window(kind, at.clone())]));
        windows.push((format!("{name}, tilted"), vec![window(kind, tilted.clone())]));
        let mut turned = window(kind, at.clone());
        turned.invert = true;
        windows.push((format!("{name}, turned out"), vec![turned]));
    }
    let hole = |kind| Window { id: 951, op: MaskOp::Subtract, ..window(kind, json!({"center": [0.5, 0.5], "size": [0.1, 0.1]})) };
    windows.push(("a circle in a rectangle".into(), vec![window(WindowType::Linear, at.clone()), hole(WindowType::Circle)]));
    windows.push(("a circle in a polygon".into(), vec![window(WindowType::Polygon, at.clone()), hole(WindowType::Circle)]));
    windows.push(("nothing but a hole".into(), vec![hole(WindowType::Circle)]));
    for (name, w) in windows {
        all.push((name, Box::new(move |n| n.windows = w.clone())));
    }
    let o = RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) };
    let r = Renderer::new().unwrap();
    let without = shot(&r, &one(|_| {}), &o).0;
    for (name, build) in &all {
        let g = one(build);
        let (fast, info, _) = shot(&r, &g, &o);
        assert!(info.jit && info.warnings.is_empty(), "{name}: {:?}", info.warnings);
        let (slow, info, _) = shot(&Renderer::new().unwrap(), &g, &RenderOpts { exact: false, ..o.clone() });
        assert!(!info.jit, "{name}: the interpreter did not draw it");
        let (apart, seen) = (max_diff(&fast, &slow), max_diff(&fast, &without));
        println!("{name}: {apart:.5} between the two, {seen:.3} to a node without it");
        assert!(apart < 2e-3, "{name}: {apart}");
        assert!(seen > 0.02, "{name} is not to be seen: {seen}");
    }
}
/// The same of what nodes have beside each other: every node of several has its own windows, wherever they stand, and the key that it was given.
#[test]
fn every_node_has_its_own_windows_and_key() {
    let window = |id: Id, kind: WindowType, x: f64, y: f64| {
        let mut w = Window { id, kind, ..Default::default() };
        for (k, v) in [("center", json!([x, y])), ("size", json!([0.12, 0.2]))] {
            w.params.set_json(schemas::window(), k, &v, None).unwrap()
        }
        w
    };
    let node = |id: Id, v: Value, windows: Vec<Window>| {
        let mut n = Node { id, inputs: vec![if id == 900 { 0 } else { id - 1 }], windows, ..Default::default() };
        for (k, v) in v.as_object().unwrap() {
            n.params.set_json(schemas::node(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"))
        }
        n
    };
    let graph = |nodes: Vec<Node>| {
        let mut s = Setup::space(W, H, "nlog");
        s.clip.grade = Some(Arc::new(Grade { output: nodes.last().unwrap().id, nodes, ..Default::default() }));
        s.build()
    };
    use WindowType::{Circle, Linear};
    let (up, down) = (json!({"exposure": 0.8}), json!({"exposure": -0.9, "saturation": 1.4}));
    let many: Vec<Window> = (0..33).map(|i| window(1000 + i, Circle, 0.1 + 0.02 * i as f64, 0.15)).collect();
    let mut all = vec![
        ("one after the other", graph(vec![node(900, up.clone(), vec![window(950, Circle, 0.2, 0.5)]), node(901, down.clone(), vec![window(951, Circle, 0.7, 0.5)])])),
        ("behind two", graph(vec![node(900, up.clone(), vec![window(950, Circle, 0.2, 0.5), window(951, Linear, 0.4, 0.3)]), node(901, down.clone(), vec![window(952, Linear, 0.8, 0.6)])])),
        ("behind none", graph(vec![node(900, json!({"contrast": 1.1}), vec![]), node(901, up.clone(), vec![window(950, Linear, 0.3, 0.6)]), node(902, down.clone(), vec![window(951, Circle, 0.7, 0.4)])])),
        ("behind very many", graph(vec![node(900, up.clone(), many), node(901, down.clone(), vec![window(950, Circle, 0.6, 0.7)])])),
    ];
    for (name, v) in [
        ("half a key", json!({"exposure": 0.8, "key_gain": 0.5})),
        ("a key that is lifted", json!({"exposure": 0.8, "key_offset": -0.4})),
        ("half a node", json!({"exposure": 0.8, "mix": 0.5})),
        ("a key turned round", json!({"exposure": 0.8, "key_invert": true, "qual_on": 1, "qual_mode": "luma", "qual_lum": [0.5, 1.0, 0.1, 0.1]})),
        ("a key as it is", json!({"exposure": 0.8, "qual_on": 1, "qual_mode": "luma", "qual_lum": [0.5, 1.0, 0.1, 0.1]})),
    ] {
        all.push((name, graph(vec![node(900, v.clone(), vec![])])));
        all.push((name, graph(vec![node(900, down.clone(), vec![window(950, Circle, 0.2, 0.5)]), node(901, v, vec![window(951, Circle, 0.7, 0.5)])])));
    }
    let o = RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(W, H) };
    let r = Renderer::new().unwrap();
    for (name, g) in &all {
        let (fast, info, _) = shot(&r, g, &o);
        assert!(info.jit && info.warnings.is_empty(), "{name}: {:?}", info.warnings);
        let (slow, info, _) = shot(&Renderer::new().unwrap(), g, &RenderOpts { exact: false, ..o.clone() });
        assert!(!info.jit, "{name}: the interpreter did not draw it");
        let apart = max_diff(&fast, &slow);
        println!("{name}: {apart:.5}");
        assert!(apart < 2e-3, "{name}: {apart}");
    }
}
