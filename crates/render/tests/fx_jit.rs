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
