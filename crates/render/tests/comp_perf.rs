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
        if k.out != comp_kinds::PortType::Image || k.ports.is_empty() {
            continue;
        }
        let ms = cost(&|p, g, l| {
            let n = add(p, g, &kind, json!({}));
            let m = add(p, g, "mask.ellipse", json!({"softness": 80}));
            for (i, d) in k.ports.iter().enumerate().filter(|x| x.1.id != "mask") {
                let from = match d.ty {
                    comp_kinds::PortType::Mask => m,
                    comp_kinds::PortType::Shape => add(p, g, "shape.star", json!({})),
                    comp_kinds::PortType::Particles => add(p, g, "particle.emitter", json!({"rate": 200})),
                    comp_kinds::PortType::Scene => add(p, g, "3d.shape", json!({})),
                    comp_kinds::PortType::Material => add(p, g, "mat.pbr", json!({})),
                    _ => l,
                };
                connect_comp_nodes(p, g, from, n, i).unwrap()
            }
            n
        });
        eprintln!("{kind}: + {:.2} ms", ms - base);
    }
}

/// What the newer nodes may cost over a loader at UHD, each as it is used. (`tools/perf/quiet`; the numbers are about twice what was measured on the
/// machine they were set on.)
#[test]
#[ignore]
fn newer_nodes_stay_in_their_budget() {
    let a = scene_frame(Scene::Vista, W as usize, H as usize);
    let frames = move |_: &Need| Some(a.clone());
    let made = |f: &dyn Fn(&mut Project, Id, Id) -> Id| {
        let (p, s) = Setup::space(W, H, "slog3-sgamut3cine").build();
        let mut p = Project::clone(&p);
        let clip = s.video[0].clips[0].id;
        let (_, g) = comp_of_clips(&mut p, s.id, &[clip], "").unwrap();
        let l = p.comp(g).unwrap().nodes[0].id;
        let o = f(&mut p, g, l);
        connect_comp_nodes(&mut p, g, o, 0, 0).unwrap();
        (Arc::new(p), s)
    };
    let ms = |(p, s): &(ProjectRef, SequenceRef), i: i64| {
        let o = RenderOpts { exact: true, ..RenderOpts::new(W, H) };
        gpu_ms(&Plan::build(p, p.seq(s.id).unwrap(), Time::SECOND + s.rate.from_frame(i), &o), &frames, 1)
    };
    let alone_ = made(&|_, _, l| l);
    // interleaved with the loader alone, other moments each time; the least of each: what else the GPU does only adds to it
    let cost = |f: &dyn Fn(&mut Project, Id, Id) -> Id| -> f64 {
        let x = made(f);
        let v: Vec<(f64, f64)> = (0..20).map(|i| (ms(&x, i), ms(&alone_, i))).skip(4).collect();
        let least = |f: fn(&(f64, f64)) -> f64| v.iter().map(f).fold(f64::MAX, f64::min);
        least(|x| x.0) - least(|x| x.1)
    };
    let behind = |kind: &'static str, v: Value| move |p: &mut Project, g: Id, l: Id| {
        let n = add(p, g, kind, v.clone());
        wire(p, g, l, n, comp_kinds::kind(kind).unwrap().ports[0].id);
        n
    };
    let alone = |kind: &'static str, v: Value| move |p: &mut Project, g: Id, _: Id| add(p, g, kind, v.clone());
    let second = |kind: &'static str, port: &'static str, v: Value| move |p: &mut Project, g: Id, l: Id| {
        let n = add(p, g, kind, v.clone());
        wire(p, g, l, n, "image");
        wire(p, g, l, n, port);
        n
    };
    let custom = |code: &'static str| move |p: &mut Project, g: Id, l: Id| {
        let mut params = ParamSet::default();
        params.set_text("code", code);
        let n = add_comp_node(p, g, &NewNode { kind: "custom".into(), params, ..Default::default() }).unwrap();
        wire(p, g, l, n, "a");
        n
    };
    type Make = Box<dyn Fn(&mut Project, Id, Id) -> Id>;
    let list: Vec<(&str, f64, Make)> = vec![
        ("defocus 30", 24.0, Box::new(behind("filter.defocus", json!({"radius": 30})))),
        ("defocus 200", 24.0, Box::new(behind("filter.defocus", json!({"radius": 200})))),
        ("vector blur", 6.0, Box::new(second("filter.vector_blur", "vectors", json!({})))),
        ("convolve 5 x 5", 8.0, Box::new(behind("filter.convolve", json!({"matrix": "1 4 6 4 1; 4 16 24 16 4; 6 24 36 24 6; 4 16 24 16 4; 1 4 6 4 1"})))),
        ("median 1", 20.0, Box::new(behind("filter.rank", json!({"radius": 1})))),
        ("rank 4", 320.0, Box::new(behind("filter.rank", json!({"radius": 4})))),
        ("rank 8", 320.0, Box::new(behind("filter.rank", json!({"radius": 8})))),
        ("grow 10", 16.0, Box::new(behind("filter.grow", json!({"radius": 10})))),
        ("bump", 4.0, Box::new(behind("filter.bump", json!({})))),
        ("grain", 8.0, Box::new(behind("filter.grain", json!({})))),
        ("background", 2.0, Box::new(alone("gen.background", json!({"type": "corners"})))),
        ("plasma", 3.0, Box::new(alone("gen.plasma", json!({})))),
        ("fractal", 8.0, Box::new(alone("gen.fractal", json!({})))),
        ("sky", 4.0, Box::new(alone("gen.sky", json!({})))),
        ("pattern", 3.0, Box::new(alone("shape.pattern", json!({"type": "hexagons"})))),
        ("halftone", 6.0, Box::new(behind("shape.halftone", json!({})))),
        ("replicate 3 x 3", 6.0, Box::new(behind("shape.replicate", json!({})))),
        ("replicate 32 x 32", 90.0, Box::new(behind("shape.replicate", json!({"columns": 32, "rows": 32, "spacing": [60, 34], "scale": 0.03})))),
        ("displace", 4.0, Box::new(second("warp.displace", "map", json!({})))),
        ("lens", 4.0, Box::new(behind("warp.lens", json!({"k1": 0.1})))),
        ("lens back", 8.0, Box::new(behind("warp.lens", json!({"k1": 0.1, "mode": "distort"})))),
        ("polar", 4.0, Box::new(behind("warp.polar", json!({})))),
        ("grid 4 x 4", 16.0, Box::new(|p, g, l| {
            let n = add(p, g, "warp.grid", json!({"columns": 4, "rows": 4}));
            wire(p, g, l, n, "image");
            mutate_comp(p, g, |p, c| {
                let v = (0..25).map(|i| vector::VPoint::corner((i % 5) as f32 / 4.0 + if i % 3 == 0 { 0.02 } else { 0.0 }, (i / 5) as f32 / 4.0)).collect();
                c.find_mut(n).unwrap().shapes = vec![Arc::new(vector::VShape { open: true, ..vector::VShape::new(p.new_id(), v) })];
                Ok(())
            })
            .unwrap();
            n
        })),
        ("expression", 2.0, Box::new(custom("a * 0.5"))),
        ("35 readings", 8.0, Box::new(custom("let s = vec4(0, 0, 0, 0); for i in -3..3 { for j in -2..2 { s += near(a, i, j); } } out = s / 35;"))),
        ("shapes, 200 of them", 8.0, Box::new(|p, g, l| {
            let s = add(p, g, "shape.star", json!({"size": [60, 60]}));
            let d = add(p, g, "shape.grid", json!({"columns": 20, "rows": 10, "spacing": [90, 90]}));
            wire(p, g, s, d, "shape");
            let r = add(p, g, "shape.render", json!({}));
            wire(p, g, d, r, "shape");
            wire(p, g, l, r, "below");
            r
        })),
        ("depth and relight", 3.0, Box::new(second("channel.relight", "normals", json!({})))),
    ];
    let mut over = vec![];
    for (name, budget, f) in &list {
        let ms = cost(&**f);
        eprintln!("{name}: + {ms:.2} ms of {budget}");
        if ms > *budget {
            over.push(format!("{name}: {ms:.2} ms, {budget} are its budget"))
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
