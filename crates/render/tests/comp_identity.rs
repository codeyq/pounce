//! What a composition says of itself to whoever keeps pictures (`CompPlan::write`): a picture that is another one has other words, and the cache of
//! values never hands out a picture of something else.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::vector::{self, VShape};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 160;
const H: u32 = 90;
fn project(graph: impl FnOnce(&mut Project, Id, Id)) -> (Project, Id, Id) {
    let (p, s) = Setup::space(W, H, "slog3-sgamut3cine").build();
    let mut p = Project::clone(&p);
    let clip = s.video[0].clips[0].id;
    let (_, comp) = comp_of_clips(&mut p, s.id, &[clip], "").unwrap();
    let loader = p.comp(comp).unwrap().nodes[0].id;
    graph(&mut p, comp, loader);
    (p, s.id, comp)
}
fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap()
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
/// Words of a plan: of its compositions, and of the layers these show as far as the parameters go.
fn words(plan: &Plan, moment: bool) -> Vec<u8> {
    let mut out = vec![];
    plan.visit(&mut |_, l| {
        if let Content::Comp(c) = &l.content {
            c.write(moment, &mut out)
        }
        l.comps.iter().for_each(|c| c.1.write(moment, &mut out));
        let c = &l.clip;
        out.extend(serde_json::to_vec(&(&c.kind, &c.media, &c.video, &c.gen_params, &c.generator, &c.runs, &c.fx, l.local_t, l.seq_t)).unwrap());
    });
    out.extend(plan.needs.iter().flat_map(|n| n.t.0.to_le_bytes()));
    out
}
fn source() -> FrameRef {
    frame(&Pic::from_fn(W as usize, H as usize, |x, y, i, j| {
        let c = vista(x, y, 1.0 / H as f32);
        let g = gauss(i, j, 3) * 0.01;
        [c[0] + g, c[1] + g, c[2] + g, 1.0]
    }))
}
fn plan(p: &Project, s: Id, t: f64) -> Plan {
    let p = Arc::new(p.clone());
    let q = p.seq(s).unwrap().clone();
    Plan::build(&p, &q, Time::from_secs(t), &RenderOpts { exact: true, transparent: true, ..RenderOpts::new(W, H) })
}
fn draw(p: &Plan, f: &FrameRef) -> Pic {
    let f = f.clone();
    // some settings warn (light wrap with nothing below): the picture counts
    render_info(p, &move |_: &Need| Some(f.clone())).0
}
/// Another value of a parameter.
fn other(d: &ParamDef, v: [f32; 4]) -> Option<Value> {
    let step = |x: f32| {
        let w = (d.smax - d.smin).abs().max(1e-3);
        let y = x + w * 0.31;
        if y <= d.smax { y } else { x - w * 0.31 }
    };
    Some(match d.ty {
        ParamType::Str => return None,
        ParamType::Bool => json!(v[0] < 0.5),
        ParamType::Choice => json!(d.choices[(v[0] as usize + 1) % d.choices.len().max(1)]),
        ParamType::Int => json!(if v[0] + 1.0 <= d.max { v[0] + 1.0 } else { v[0] - 1.0 }),
        ParamType::Color => json!([1.0 - v[0] * 0.5, v[1] * 0.4 + 0.1, 0.3, 1.0]),
        t if t.comps() > 1 => json!((0..t.comps()).map(|c| step(v[c])).collect::<Vec<_>>()),
        _ => json!(step(v[0])),
    })
}
/// Every parameter of every kind: when its picture is another one, so are the words.
#[test]
fn another_picture_has_other_words() {
    let f = source();
    let (mut same, mut differs) = (0, 0);
    let mut silent = vec![];
    for kind in comp_kinds::all() {
        let k = comp_kinds::kind(&kind).unwrap();
        if matches!(k.id, "group" | "input" | "timeline") {
            continue;
        }
        let mut id = 0;
        let (p, s, comp) = project(|p, g, l| {
            let v = match kind.as_str() {
                "shape" => json!({"stroke": true, "dash": 30, "repeat": 2, "fill_type": "linear"}),
                "key.screen" | "plate" => json!({"screen": "#3a5a78"}),
                "text" => json!({"text": "Ab", "size": 400}),
                _ => json!({}),
            };
            id = add(p, g, &kind, v);
            if k.id == "media" {
                let m = p.comp(g).unwrap().find(l).unwrap().media;
                mutate_comp(p, g, |_, c| {
                    c.find_mut(id).unwrap().media = m;
                    Ok(())
                })
                .unwrap()
            }
            let shape = add(p, g, "shape", json!({"type": "ellipse", "size": [900, 700], "softness": 60, "fill_color": "#c08040"}));
            let mask = add(p, g, "mask.ellipse", json!({"softness": 80}));
            for (i, d) in k.ports.iter().enumerate().filter(|x| x.1.id != "mask" || k.ports.len() == 1) {
                let from = match d.ty {
                    comp_kinds::PortType::Mask => mask,
                    comp_kinds::PortType::Shape => add(p, g, "shape.star", json!({"rotation": 10})),
                    comp_kinds::PortType::Particles => add(p, g, "particle.emitter", json!({"rate": 200})),
                    comp_kinds::PortType::Scene => add(p, g, "3d.shape", json!({})),
                    comp_kinds::PortType::Material => add(p, g, "mat.pbr", json!({})),
                    comp_kinds::PortType::Deep => add(p, g, "deep.read", json!({"path": deep_file()})),
                    _ if i == 0 => l,
                    _ => shape,
                };
                connect_comp_nodes(p, g, from, id, i).unwrap()
            }
            // strokes, points, outlines
            let pts: Option<Vec<vector::VPoint>> = match kind.as_str() {
                "paint" | "mask.paint" => Some([[0.2, 0.3], [0.5, 0.7], [0.8, 0.4]].map(|q| vector::VPoint { feather: [q[1], 0.0], ..vector::VPoint::corner(q[0], q[1]) }).to_vec()),
                "shape.path" => Some(vector::ellipse([0.5, 0.5], [0.3, 0.3])),
                "warp.grid" => {
                    let of = |x: &str| p.comp(g).unwrap().find(id).unwrap().params.float(k.schema, x, Time::ZERO) as usize;
                    let (c, r) = (of("columns"), of("rows"));
                    Some((0..(c + 1) * (r + 1)).map(|i| vector::VPoint::corner((i % (c + 1)) as f32 / c as f32 + if i == c + 2 { 0.1 } else { 0.0 }, (i / (c + 1)) as f32 / r as f32)).collect())
                }
                _ => None,
            };
            if let Some(v) = pts {
                mutate_comp(p, g, |p, c| {
                    let s = p.new_id();
                    c.find_mut(id).unwrap().shapes = vec![Arc::new(VShape { open: kind != "shape.path", ..VShape::new(s, v) })];
                    Ok(())
                })
                .unwrap()
            }
            if kind == "mask.path" {
                mutate_comp(p, g, |p, c| {
                    let s = p.new_id();
                    c.find_mut(id).unwrap().shapes = vec![Arc::new(VShape::new(s, vector::ellipse([0.5, 0.5], [0.3, 0.3])))];
                    Ok(())
                })
                .unwrap()
            }
            let mut last = id;
            if k.out == comp_kinds::PortType::Mask {
                last = add(p, g, "alpha.set", json!({}));
                connect_comp_nodes(p, g, l, last, 0).unwrap();
                connect_comp_nodes(p, g, id, last, 1).unwrap()
            }
            if k.out == comp_kinds::PortType::Shape {
                last = add(p, g, "shape.render", json!({}));
                connect_comp_nodes(p, g, id, last, 0).unwrap()
            }
            if k.out == comp_kinds::PortType::Particles {
                last = add(p, g, "particle.render", json!({}));
                connect_comp_nodes(p, g, id, last, 0).unwrap()
            }
            if k.out == comp_kinds::PortType::Deep {
                last = add(p, g, "deep.to_image", json!({}));
                connect_comp_nodes(p, g, id, last, 0).unwrap()
            }
            if k.out == comp_kinds::PortType::Material {
                let o = add(p, g, "3d.shape", json!({"shape": "sphere", "size": [700, 700, 700]}));
                connect_comp_nodes(p, g, id, o, 0).unwrap();
                last = o
            }
            if matches!(k.out, comp_kinds::PortType::Material | comp_kinds::PortType::Scene) {
                // (with something to be seen beside lights and cameras)
                let m = add(p, g, "3d.merge", json!({}));
                let o = add(p, g, "3d.shape", json!({"shape": "sphere", "position": [300, 100, 200]}));
                let k = add(p, g, "3d.light", json!({"position": [300, -700, -600]}));
                connect_comp_nodes(p, g, last, m, 0).unwrap();
                connect_comp_nodes(p, g, o, m, 1).unwrap();
                connect_comp_nodes(p, g, k, m, 2).unwrap();
                last = add(p, g, "3d.render", json!({"samples": 16}));
                connect_comp_nodes(p, g, m, last, 0).unwrap()
            }
            connect_comp_nodes(p, g, last, 0, 0).unwrap()
        });
        let base = plan(&p, s, 1.0);
        let (a, w) = (draw(&base, &f), words(&base, true));
        assert!(words(&plan(&p, s, 1.0), true) == w, "{kind}: the same plan says the same");
        for d in k.schema.defs {
            let old = p.comp(comp).unwrap().find(id).unwrap().params.value(k.schema, d.id, Time::SECOND);
            let Some(v) = other(d, old) else { continue };
            let mut q = p.clone();
            mutate_comp(&mut q, comp, |_, c| c.find_mut(id).unwrap().params.set_json(k.schema, d.id, &v, None)).unwrap();
            let n = plan(&q, s, 1.0);
            let (b, x) = (draw(&n, &f), words(&n, true));
            let moved = a.px != b.px;
            if moved && x == w {
                silent.push(format!("{kind}.{}", d.id))
            }
            (same, differs) = (same + (x == w) as usize, differs + moved as usize)
        }
    }
    eprintln!("{differs} parameters change the picture, {same} change nothing at all in the plan");
    assert!(silent.is_empty(), "{silent:?}");
    assert!(differs > 250, "{differs}");
}
/// An edit of the composition alone (its clip is the same object) is another plan, by the words of whoever keeps pictures; undo is the old one.
#[test]
fn an_edited_composition_is_another_plan() {
    let mut n = 0;
    let (p, s, comp) = project(|p, g, l| {
        n = add(p, g, "gain", json!({"exposure": 0.2}));
        connect_comp_nodes(p, g, l, n, 0).unwrap();
        connect_comp_nodes(p, g, n, 0, 0).unwrap()
    });
    let clip = p.seq(s).unwrap().video[0].clips[0].clone();
    let w = words(&plan(&p, s, 1.0), true);
    let edits: Vec<Box<dyn Fn(&mut Comp) -> Result<()>>> = vec![
        Box::new(move |c| c.find_mut(n).unwrap().params.set_f(comp_kinds::kind("gain").unwrap().schema, "exposure", 0.3)),
        Box::new(move |c| {
            c.find_mut(n).unwrap().enabled = false;
            Ok(())
        }),
        Box::new(move |c| {
            c.output = c.nodes[0].id;
            Ok(())
        }),
        Box::new(|c| {
            c.light = CompLight::Display;
            Ok(())
        }),
    ];
    for (i, e) in edits.iter().enumerate() {
        let mut q = p.clone();
        mutate_comp(&mut q, comp, |_, c| e(c)).unwrap();
        assert!(Arc::ptr_eq(&clip, &q.seq(s).unwrap().video[0].clips[0]), "the clip is the same object");
        assert!(words(&plan(&q, s, 1.0), true) != w, "edit {i}");
        assert_eq!(q.timeline_changes(&p, s).shown, vec![clip.id], "edit {i}");
    }
    // what cannot be seen is no other picture
    let mut q = p.clone();
    mutate_comp(&mut q, comp, |_, c| {
        c.name = "other".into();
        c.find_mut(n).unwrap().pos = [500.0, 3.0];
        c.find_mut(n).unwrap().label = "x".into();
        Ok(())
    })
    .unwrap();
    assert!(words(&plan(&q, s, 1.0), true) == w && words(&plan(&p, s, 1.0), true) == w);
    // as an effect, and through a nested timeline
    let mut p2 = p.clone();
    let b = new_comp(&mut p2, "fx");
    let input = p2.comp(b).unwrap().nodes.first().map(|n| n.id);
    let fx = p2.new_id();
    p2.clip_mut(s, clip.id).unwrap().fx.push(Effect { comp: b, ..Effect::new(fx, "comp") });
    let g = add(&mut p2, b, "gain", json!({"exposure": 0.5}));
    let i = input.unwrap_or_else(|| add(&mut p2, b, "input", json!({})));
    connect_comp_nodes(&mut p2, b, i, g, 0).unwrap();
    connect_comp_nodes(&mut p2, b, g, 0, 0).unwrap();
    let w = words(&plan(&p2, s, 1.0), true);
    let mut q = p2.clone();
    mutate_comp(&mut q, b, |_, c| c.find_mut(g).unwrap().params.set_f(comp_kinds::kind("gain").unwrap().schema, "exposure", 0.6)).unwrap();
    assert!(words(&plan(&q, s, 1.0), true) != w, "of an effect");
    // an animated number is the number of its moment; what stands still says the same at every time, but for its frames
    let mut m = p.clone();
    mutate_comp(&mut m, comp, |_, c| {
        let k = comp_kinds::kind("gain").unwrap().schema;
        c.find_mut(n).unwrap().params.set_keys(k, "exposure", vec![Keyframe::new(Time::ZERO, 0.0), Keyframe::new(Time::SECOND * 2, 2.0)])
    })
    .unwrap();
    let only = |p: &Project, t: f64, moment: bool| {
        let mut out = vec![];
        for i in &plan(p, s, t).items {
            if let Item::Layer(l) = i
                && let Content::Comp(c) = &l.content
            {
                c.write(moment, &mut out)
            }
        }
        out
    };
    assert!(only(&m, 0.5, true) != only(&m, 1.5, true) && only(&p, 0.5, true) == only(&p, 1.5, true));
    assert!(only(&m, 0.5, false) == only(&m, 1.5, false), "the same work");
    assert!(only(&m, 0.5, false) == only(&p, 0.5, false) && !only(&m, 0.5, false).is_empty());
}
/// The cache of values with edits, undo, other frames and files that change under their name, in any order.
#[test]
fn kept_values_are_never_those_of_something_else() {
    let (mut blur, mut grade) = (0, 0);
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/comp_identity");
    std::fs::create_dir_all(&dir).unwrap();
    let lut = dir.join(format!("{}.cube", std::process::id()));
    let write = |k: f32| {
        let mut t = "LUT_1D_SIZE 2\n".to_string();
        t += &format!("0 0 0\n{k} {k} {k}\n");
        std::fs::write(&lut, t).unwrap()
    };
    write(1.0);
    let (p, s, comp) = project(|p, g, l| {
        grade = add(p, g, "grade", json!({"exposure": 0.2}));
        connect_comp_nodes(p, g, l, grade, 0).unwrap();
        blur = add(p, g, "fx.gaussian_blur", json!({"radius": 20}));
        connect_comp_nodes(p, g, grade, blur, 0).unwrap();
        connect_comp_nodes(p, g, blur, 0, 0).unwrap()
    });
    let (f1, f2) = (source(), frame(&Pic::from_fn(W as usize, H as usize, |x, _, _, _| [x * 0.5, 0.2, 0.3, 1.0])));
    let variant = |v: usize| {
        let mut q = p.clone();
        mutate_comp(&mut q, comp, |_, c| {
            let k = comp_kinds::kind("fx.gaussian_blur").unwrap().schema;
            c.find_mut(blur).unwrap().params.set_f(k, "radius", [20.0, 8.0][v & 1])?;
            c.find_mut(grade).unwrap().params.set_f(schemas::node(), "exposure", [0.2, -0.6][v >> 1 & 1])
        })
        .unwrap();
        q
    };
    // what each is, made with nothing kept
    let fresh: Vec<Pic> = (0..8)
        .map(|v| {
            pn_render::comp::purge();
            draw(&plan(&variant(v & 3), s, 1.0), if v & 4 == 0 { &f1 } else { &f2 })
        })
        .collect();
    let mut seed = 99u64;
    for i in 0..160 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let v = (seed >> 40) as usize % 8;
        let a = draw(&plan(&variant(v & 3), s, 1.0), if v & 4 == 0 { &f1 } else { &f2 });
        assert!(a.px == fresh[v].px, "step {i}, variant {v}: off by {}", max_diff(&a, &fresh[v]));
    }
    assert!(pn_render::comp::kept().0 > 0, "something was kept");
    // a LUT file that becomes another one under the same name
    let mut q = p.clone();
    let name = lut.to_string_lossy().to_string();
    mutate_comp(&mut q, comp, |_, c| {
        c.find_mut(grade).unwrap().lut = name.clone();
        Ok(())
    })
    .unwrap();
    let one: Vec<Pic> = (0..4).map(|_| draw(&plan(&q, s, 1.0), &f1)).collect();
    assert!(one.iter().all(|x| x.px == one[0].px));
    write(0.4);
    std::thread::sleep(std::time::Duration::from_millis(1300));
    let t = std::time::Instant::now();
    loop {
        let two = draw(&plan(&q, s, 1.0), &f1);
        if max_diff(&two, &one[0]) > 0.05 {
            break;
        }
        assert!(t.elapsed().as_secs() < 8, "the LUT was written anew, the picture stays");
        std::thread::sleep(std::time::Duration::from_millis(300))
    }
    let _ = std::fs::remove_file(lut);
    let c = plan(&q, s, 1.0);
    let files: Vec<String> = c.items.iter().flat_map(|i| if let Item::Layer(l) = i && let Content::Comp(c) = &l.content { c.files() } else { vec![] }).collect();
    assert_eq!(files, vec![name]);
}
