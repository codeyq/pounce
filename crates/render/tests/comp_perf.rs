//! Cost of compositions, on a quiet GPU: `tools/perf/quiet cargo test --release -p pn-render --test comp_perf -- --ignored --nocapture`.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 3840;
const H: u32 = 2160;

fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap();
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap()
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, comp: Id, from: Id, to: Id, port: &str) {
    let i = p.comp(comp).unwrap().find(to).unwrap().info().unwrap().port_named(port).unwrap();
    connect_comp_nodes(p, comp, from, to, i).unwrap()
}
/// Two 4K loaders, a screen key, colour, transforms, a blurred and masked background, graphics, three merges.
fn twelve(space: &str) -> (ProjectRef, SequenceRef, usize) {
    let (p, s) = Setup::space(W, H, space).build();
    let mut p = Project::clone(&p);
    let clip = s.video[0].clips[0].id;
    let (_, g) = comp_of_clips(&mut p, s.id, &[clip], "").unwrap();
    let back = p.comp(g).unwrap().nodes[0].id;
    let m = p.comp(g).unwrap().nodes[0].media;
    let front = add_comp_node(&mut p, g, &NewNode { kind: "media".into(), media: m, ..Default::default() }).unwrap();
    // another moment: another frame to decode
    mutate_comp(&mut p, g, |_, c| {
        c.find_mut(front).unwrap().src_in = Time::SECOND * 3;
        Ok(())
    })
    .unwrap();
    let p_ = &mut p;
    let key = add(p_, g, "key.screen", json!({"screen": [0.13, 0.62, 0.23, 1.0]}));
    wire(p_, g, front, key, "image");
    let grade = add(p_, g, "gain", json!({"gain": [1.05, 1.0, 0.95, 1.0], "saturation": 1.1}));
    wire(p_, g, key, grade, "image");
    let place = add(p_, g, "transform", json!({"scale": 0.8, "rotation": 4, "center": [0.55, 0.52]}));
    wire(p_, g, grade, place, "image");
    let cool = add(p_, g, "gain", json!({"exposure": -0.5, "contrast": 1.1}));
    wire(p_, g, back, cool, "image");
    let blur = add(p_, g, "fx.gaussian_blur", json!({"radius": 20}));
    wire(p_, g, cool, blur, "image");
    let mask = add(p_, g, "mask.ellipse", json!({"size": [0.3, 0.4], "softness": 200, "invert": true}));
    wire(p_, g, mask, blur, "mask");
    let one = add(p_, g, "merge", json!({}));
    wire(p_, g, blur, one, "bg");
    wire(p_, g, place, one, "fg");
    let shape = add(p_, g, "shape", json!({"type": "star", "stroke": true, "center": [0.8, 0.2], "fill_color": "#ffcc00"}));
    let two = add(p_, g, "merge", json!({"opacity": 80}));
    wire(p_, g, one, two, "bg");
    wire(p_, g, shape, two, "fg");
    let ramp = add(p_, g, "gradient", json!({"color_a": "#00000000", "color_b": "#000000cc"}));
    let three = add(p_, g, "merge", json!({}));
    wire(p_, g, two, three, "bg");
    wire(p_, g, ramp, three, "fg");
    connect_comp_nodes(p_, g, three, 0, 0).unwrap();
    let n = p.comp(g).unwrap().nodes.len();
    let p = Arc::new(p);
    let s = p.seq(s.id).unwrap().clone();
    (p, s, n)
}
#[test]
#[ignore]
fn twelve_nodes_at_uhd() {
    let a = scene_frame(Scene::Green, W as usize, H as usize);
    let frames = move |_: &Need| Some(a.clone());
    for space in ["rec709", "slog3-sgamut3cine"] {
        let (p, s, n) = twelve(space);
        let o = RenderOpts { exact: true, quality: Quality::Normal, ..RenderOpts::new(W, H) };
        // other frames, so that nothing but what stands still comes from the cache
        let t = std::time::Instant::now();
        let plans: Vec<Plan> = (0..24).map(|i| Plan::build(&p, &s, Time::SECOND + s.rate.from_frame(i), &o)).collect();
        let cpu = t.elapsed().as_secs_f64() * 1e3 / plans.len() as f64;
        let _ = gpu_ms(&plans[0], &frames, 3);
        let mut ms: Vec<f64> = plans.iter().map(|p| gpu_ms(p, &frames, 1)).collect();
        ms.sort_by(f64::total_cmp);
        eprintln!(
            "{space}: {n} nodes at {W}x{H}: GPU median {:.2} ms, what stands still {:.2} ms; plan {cpu:.3} ms",
            ms[ms.len() / 2],
            ms[0]
        );
        assert!(ms[ms.len() / 2] < 16.6 && cpu < 0.5, "{space}: {:.2} ms GPU, {cpu:.3} ms plan", ms[ms.len() / 2]);
    }
}
#[test]
#[ignore]
fn single_nodes_at_uhd() {
    let a = scene_frame(Scene::Green, W as usize, H as usize);
    let frames = move |_: &Need| Some(a.clone());
    let cost = |f: &dyn Fn(&mut Project, Id, Id) -> Id| -> f64 {
        let (p, s) = Setup::space(W, H, "slog3-sgamut3cine").build();
        let mut p = Project::clone(&p);
        let clip = s.video[0].clips[0].id;
        let (_, g) = comp_of_clips(&mut p, s.id, &[clip], "").unwrap();
        let l = p.comp(g).unwrap().nodes[0].id;
        let o = f(&mut p, g, l);
        connect_comp_nodes(&mut p, g, o, 0, 0).unwrap();
        let p = Arc::new(p);
        // other moments each time: nothing of it is there already
        let mut ms: Vec<f64> = (0..9)
            .map(|i| {
                gpu_ms(
                    &Plan::build(
                        &p,
                        p.seq(s.id).unwrap(),
                        Time::SECOND + s.rate.from_frame(i),
                        &RenderOpts { exact: true, ..RenderOpts::new(W, H) },
                    ),
                    &frames,
                    1,
                )
            })
            .skip(3)
            .collect();
        ms.sort_by(f64::total_cmp);
        ms[ms.len() / 2]
    };
    let base = cost(&|_, _, l| l);
    eprintln!("loader alone: {base:.2} ms");
    for kind in comp_kinds::all() {
        let k = comp_kinds::kind(&kind).unwrap();
        if k.out == comp_kinds::PortType::Mask || k.ports.is_empty() {
            continue;
        }
        let ms = cost(&|p, g, l| {
            let n = add(p, g, &kind, json!({}));
            let m = add(p, g, "mask.ellipse", json!({"softness": 80}));
            for (i, d) in k.ports.iter().enumerate().filter(|x| x.1.id != "mask") {
                connect_comp_nodes(p, g, if d.ty == comp_kinds::PortType::Mask { m } else { l }, n, i).unwrap()
            }
            n
        });
        eprintln!("{kind}: + {:.2} ms", ms - base);
    }
}
