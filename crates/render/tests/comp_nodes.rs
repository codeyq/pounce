//! What nodes of compositions are, one sentence of their definition after the other (comp-graph, comp-clip, comp-merge, comp-transform, comp-masks,
//! comp-color, comp-matte): each against a reference that is computed here.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::vector::{self, ShapeOp, VPoint, VShape};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 180;
fn project(space: &str, w: u32, h: u32, graph: impl FnOnce(&mut Project, Id, Id)) -> (ProjectRef, SequenceRef) {
    let (p, s) = Setup::space(w, h, space).build();
    let mut p = Project::clone(&p);
    let sid = s.id;
    let clip = s.video[0].clips[0].id;
    let (_, comp) = comp_of_clips(&mut p, sid, &[clip], "").unwrap();
    let loader = p.comp(comp).unwrap().nodes[0].id;
    graph(&mut p, comp, loader);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    (p, s)
}
fn add(p: &mut Project, comp: Id, kind: &str, v: Value) -> Id {
    let mut params = ParamSet::default();
    let k = comp_kinds::kind(kind).unwrap_or_else(|| panic!("{kind}"));
    for (id, x) in v.as_object().into_iter().flatten() {
        params.set_json(k.schema, id, x, None).unwrap_or_else(|e| panic!("{kind}.{id}: {e}"))
    }
    add_comp_node(p, comp, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, comp: Id, from: Id, to: Id, port: &str) {
    let i = p.comp(comp).unwrap().find(to).unwrap().info().unwrap().port_named(port).unwrap();
    connect_comp_nodes(p, comp, from, to, i).unwrap()
}
fn out(p: &mut Project, comp: Id, node: Id) {
    connect_comp_nodes(p, comp, node, 0, 0).unwrap()
}
/// A node behind another one.
fn then(p: &mut Project, g: Id, from: Id, kind: &str, v: Value) -> Id {
    let n = add(p, g, kind, v);
    connect_comp_nodes(p, g, from, n, 0).unwrap();
    n
}
fn clear(w: u32, h: u32) -> RenderOpts {
    RenderOpts { transparent: true, ..opts(w, h) }
}
fn source() -> FrameRef {
    frame(&Pic::from_fn(W as usize, H as usize, |x, y, i, j| {
        let c = vista(x, y, 1.0 / H as f32);
        let g = gauss(i, j, 3) * 0.01;
        [c[0] + g, c[1] + g, c[2] + g, 1.0]
    }))
}
fn show(p: &ProjectRef, s: &SequenceRef, o: &RenderOpts) -> Pic {
    let f = source();
    render_at(p, s, Time::SECOND, o, &move |_: &Need| Some(f.clone()))
}
fn drawn(graph: impl FnOnce(&mut Project, Id, Id)) -> Pic {
    let (p, s) = project("rec709", W, H, graph);
    show(&p, &s, &clear(W, H))
}
fn shapes(p: &mut Project, g: Id, n: Id, list: Vec<VShape>) {
    mutate_comp(p, g, |p, c| {
        c.find_mut(n).unwrap().shapes = list.into_iter().map(|s| Arc::new(VShape { id: p.new_id(), ..s })).collect();
        Ok(())
    })
    .unwrap()
}
/// The matte of a mask node.
fn matte(w: u32, h: u32, make: impl FnOnce(&mut Project, Id, Id) -> Id) -> Vec<f32> {
    let (p, s) = project("rec709", w, h, |p, g, l| {
        let white = add(p, g, "color", json!({"color": "#ffffff"}));
        let m = make(p, g, l);
        let a = add(p, g, "alpha.set", json!({}));
        wire(p, g, white, a, "image");
        wire(p, g, m, a, "matte");
        out(p, g, a)
    });
    let f = source();
    let pic = render_at(&p, &s, Time::SECOND, &clear(w, h), &move |_: &Need| Some(f.clone()));
    pic.px.iter().map(|p| p[3]).collect()
}
/// The display's code of linear light, and back.
fn code(l: f32) -> f32 {
    l.signum() * l.abs().powf(1.0 / 2.4)
}
fn light(c: f32) -> f32 {
    c.signum() * c.abs().powf(2.4)
}

// ------------------------------------------------------------------ comp-graph
/// Lazy: what the output does not need is neither asked for nor made, wherever it stands.
#[test]
fn what_the_output_does_not_need_is_not_made() {
    let needs = |make: &dyn Fn(&mut Project, Id, Id, &dyn Fn(&mut Project, f64) -> Id)| -> (Vec<Time>, usize) {
        let (p, s) = project("rec709", W, H, |p, g, l| {
            let m = p.comp(g).unwrap().find(l).unwrap().media;
            // another moment of the same file is another frame that is asked for
            let load = move |p: &mut Project, at: f64| {
                let n = add_comp_node(p, g, &NewNode { kind: "media".into(), media: m, ..Default::default() }).unwrap();
                mutate_comp(p, g, |_, c| {
                    c.find_mut(n).unwrap().src_in = Time::from_secs(at);
                    Ok(())
                })
                .unwrap();
                n
            };
            make(p, g, l, &load)
        });
        let plan = Plan::build(&p, &s, Time::ZERO, &opts(W, H));
        let mut t: Vec<Time> = plan.needs.iter().map(|n| n.t).collect();
        t.sort();
        let mut n = 0;
        plan.visit(&mut |_, l| {
            if let Content::Comp(c) = &l.content {
                n += c.values()
            }
        });
        (t, n)
    };
    let (one, few) = needs(&|_, _, _, _| {});
    assert_eq!(one.len(), 1);
    // connected: it is asked for
    let (two, more) = needs(&|p, g, l, load| {
        let b = load(p, 3.0);
        let m = add(p, g, "merge", json!({"opacity": 50}));
        wire(p, g, l, m, "bg");
        wire(p, g, b, m, "fg");
        out(p, g, m)
    });
    assert_eq!((two.len(), two[1]), (2, Time::SECOND * 3));
    assert!(more > few);
    // beside the output, with a whole tree on it
    type Make = dyn Fn(&mut Project, Id, Id, &dyn Fn(&mut Project, f64) -> Id);
    let beside: &Make = &|p, g, l, load| {
        let b = load(p, 3.0);
        let mut n = then(p, g, b, "fx.gaussian_blur", json!({"radius": 80}));
        for _ in 0..10 {
            n = then(p, g, n, "gain", json!({"exposure": 0.1}))
        }
        // reading what the output reads changes nothing
        let m = add(p, g, "merge", json!({}));
        wire(p, g, l, m, "bg");
        wire(p, g, n, m, "fg")
    };
    assert_eq!(needs(beside), (one.clone(), few), "a tree that nothing reads");
    // behind a node that does nothing
    let off: &Make = &|p, g, l, load| {
        let b = load(p, 3.0);
        let m = add(p, g, "merge", json!({}));
        wire(p, g, l, m, "bg");
        wire(p, g, b, m, "fg");
        out(p, g, m);
        mutate_comp(p, g, |_, c| {
            c.find_mut(m).unwrap().enabled = false;
            Ok(())
        })
        .unwrap()
    };
    assert_eq!(needs(off).0, one, "a node that is switched off asks for what it hands through only");
    // inside of a group that nothing reads
    let grouped: &Make = &|p, g, _, load| {
        let b = load(p, 3.0);
        let x = then(p, g, b, "gain", json!({"exposure": 1}));
        group_comp_nodes(p, g, &[b, x], "unused").unwrap();
    };
    assert_eq!(needs(grouped).0, one, "a group that nothing reads");
    // the same node read twice is made once
    let (_, shared) = needs(&|p, g, l, _| {
        let x = then(p, g, l, "fx.gaussian_blur", json!({"radius": 20}));
        let m = add(p, g, "merge", json!({"opacity": 50}));
        wire(p, g, x, m, "bg");
        wire(p, g, x, m, "fg");
        out(p, g, m)
    });
    let (_, twice) = needs(&|p, g, l, _| {
        let x = then(p, g, l, "fx.gaussian_blur", json!({"radius": 20}));
        let y = then(p, g, l, "fx.gaussian_blur", json!({"radius": 21}));
        let m = add(p, g, "merge", json!({"opacity": 50}));
        wire(p, g, x, m, "bg");
        wire(p, g, y, m, "fg");
        out(p, g, m)
    });
    assert_eq!(shared + 1, twice);
}
/// What is wanted of a picture does not change it: the middle of a blurred, grown, keyed, wrapped picture is the same whether the rest of it is asked
/// for or not.
#[test]
fn a_part_is_a_part_of_the_whole() {
    let nodes: [(&str, Value); 7] = [
        ("matte", json!({"blur": 120})),
        ("matte", json!({"grow": 60})),
        ("matte", json!({"grow": -60, "blur": 30})),
        ("light_wrap", json!({"radius": 120, "blur": 120, "amount": 100})),
        ("edge", json!({"radius": 120})),
        ("key.ultra", json!({"color": "#206040", "choke": 20, "soften": 40, "pre_blur": 40})),
        ("fx.gaussian_blur", json!({"radius": 80})),
    ];
    for (kind, v) in nodes {
        let pic = |cut: Option<[f64; 4]>| {
            drawn(|p, g, l| {
                let s = add(p, g, "shape", json!({"type": "star", "size": [900, 900], "softness": 30, "fill_color": "#c08040"}));
                let c = add(p, g, "merge", json!({"operator": "atop"}));
                wire(p, g, s, c, "bg");
                wire(p, g, l, c, "fg");
                let n = then(p, g, c, kind, v.clone());
                if kind == "light_wrap" {
                    let b = add(p, g, "gradient", json!({"color_a": "#ffffff", "color_b": "#3060ff"}));
                    wire(p, g, b, n, "background")
                }
                let o = match cut {
                    Some(c) => then(p, g, n, "crop", json!({"left": c[0], "top": c[1], "right": c[2], "bottom": c[3]})),
                    None => n,
                };
                out(p, g, o)
            })
        };
        let whole = pic(None);
        for c in [[0.4, 0.35, 0.35, 0.4], [0.0, 0.0, 0.6, 0.5], [0.55, 0.5, 0.0, 0.0]] {
            let part = pic(Some(c));
            let (x0, x1, y0, y1) = (c[0] * W as f64, (1.0 - c[2]) * W as f64, c[1] * H as f64, (1.0 - c[3]) * H as f64);
            for y in y0.ceil() as usize + 1..y1 as usize - 1 {
                for x in x0.ceil() as usize + 1..x1 as usize - 1 {
                    let (a, b) = (whole.at(x, y), part.at(x, y));
                    assert!((0..4).all(|k| (a[k] - b[k]).abs() < 0.004), "{kind} {v} {c:?} at {x},{y}: {a:?} of the whole, {b:?} of the part");
                }
            }
        }
    }
}
/// Float throughout: light far above white and below black comes out of a long graph as it went in; nothing on the way cuts it.
#[test]
fn light_beyond_white_and_below_black_survives_the_graph() {
    for (space, big) in [("rec709", 40.0f32), ("slog3-sgamut3cine", 300.0)] {
        let pic = |through: bool| {
            let (p, s) = project(space, W, H, |p, g, _| {
                let c = add(p, g, "gradient", json!({"color_a": [0.2, 0.1, 0.3, 1.0], "color_b": [0.9, 0.7, 0.5, 1.0], "from": [0, 0.5], "to": [1, 0.5]}));
                let mut n = c;
                if through {
                    let e = big.log2();
                    n = then(p, g, n, "gain", json!({"exposure": e}));
                    n = then(p, g, n, "gain", json!({"offset": [-5.0, -6.0, -7.0, 0.0], "divide": false}));
                    n = then(p, g, n, "transform", json!({"center": [0.6, 0.5]}));
                    n = then(p, g, n, "transform", json!({"center": [0.4, 0.5], "edge": "clamp"}));
                    n = then(p, g, n, "channels", json!({"red": "a_blue", "blue": "a_red"}));
                    n = then(p, g, n, "channels", json!({"red": "a_blue", "blue": "a_red"}));
                    let m = add(p, g, "merge", json!({}));
                    wire(p, g, n, m, "bg");
                    n = then(p, g, m, "gain", json!({"offset": [5.0, 6.0, 7.0, 0.0], "divide": false}));
                    n = then(p, g, n, "log", json!({"to": "to_log"}));
                    n = then(p, g, n, "log", json!({"to": "to_light"}));
                    n = then(p, g, n, "gain", json!({"exposure": -e}))
                }
                out(p, g, n)
            });
            show(&p, &s, &opts(W, H))
        };
        let (a, b) = (pic(false), pic(true));
        let mid = |x: u32| (W / 4..3 * W / 4).contains(&x);
        for i in 0..(W * H) as usize {
            if !mid(i as u32 % W) {
                continue;
            }
            for k in 0..3 {
                assert!((a.px[i][k] - b.px[i][k]).abs() < 0.006, "{space} at {}: {:?} {:?}", i, a.px[i], b.px[i]);
            }
        }
    }
}
/// A control drives what its wires reach: the picture is the one with the values set there.
#[test]
fn data_wires_carry_values_into_pictures() {
    let pic = |wired: bool| {
        drawn(|p, g, l| {
            let k = add(p, g, "control", json!({"value": 25, "a": 40, "b": 1.4, "point": [0.6, 0.4], "color": [0.9, 0.3, 0.2, 1.0], "switch": true}));
            let set = |v: Value| if wired { json!({}) } else { v };
            let t = then(p, g, l, "transform", set(json!({"rotation": 25, "center": [0.6, 0.4], "scale": 1.4, "flip_h": true})));
            let c = add(p, g, "color", set(json!({"color": [0.9, 0.3, 0.2, 1.0]})));
            let m = add(p, g, "merge", set(json!({"opacity": 40})));
            wire(p, g, t, m, "bg");
            wire(p, g, c, m, "fg");
            out(p, g, m);
            if wired {
                for (o, to, param) in [("value", t, "rotation"), ("point", t, "center"), ("b", t, "scale"), ("switch", t, "flip_h"), ("color", c, "color"), ("a", m, "opacity")] {
                    connect_comp_data(p, g, k, o, to, param).unwrap()
                }
            }
        })
    };
    let (a, b) = (pic(false), pic(true));
    assert!(max_diff(&a, &b) < 1e-4, "{}", max_diff(&a, &b));
    assert!(max_diff(&a, &drawn(|_, _, _| {})) > 0.1, "and they do something");
}
/// Numbers of pictures that were looked at once and are to stay: a graph of every family at places of the frame.
#[test]
fn golden_renders() {
    let frame_of = |n: usize| -> Pic {
        drawn(|p, g, l| {
            let back = add(p, g, "gradient", json!({"color_a": "#102040", "color_b": "#e0c090"}));
            match n {
                // merge, shapes, masks
                0 => {
                    let s = add(p, g, "shape", json!({"type": "star", "size": [700, 700], "fill_color": "#ff5020", "center": [0.4, 0.5]}));
                    let m = add(p, g, "merge", json!({"opacity": 70, "blend": "multiply"}));
                    wire(p, g, back, m, "bg");
                    wire(p, g, s, m, "fg");
                    let e = add(p, g, "mask.ellipse", json!({"size": [0.3, 0.4], "softness": 120}));
                    wire(p, g, e, m, "mask");
                    out(p, g, m)
                }
                // transform, corner pin, letterbox
                1 => {
                    let t = then(p, g, back, "transform", json!({"rotation": 20, "scale": 0.6, "edge": "mirror"}));
                    let c = then(p, g, t, "corner_pin", json!({"top_left": [0.1, 0.05], "top_right": [0.8, 0.2], "bottom_left": [0.2, 0.9], "bottom_right": [0.95, 0.8]}));
                    let b = then(p, g, c, "letterbox", json!({"aspect": 2.39, "color": "#203000"}));
                    out(p, g, b)
                }
                // colour
                2 => {
                    let a = then(p, g, back, "gain", json!({"exposure": 0.4, "contrast": 1.2, "saturation": 0.7}));
                    let b = then(p, g, a, "matrix", json!({"red": [0.8, 0.2, 0.0, 0.0], "green": [0.1, 0.8, 0.1, 0.0]}));
                    let c = then(p, g, b, "gamut", json!({"from": "rec709", "to": "p3_d65"}));
                    let d = then(p, g, c, "grade", json!({"temp": 30, "exposure": -0.2}));
                    out(p, g, d)
                }
                // keys and mattes
                3 => {
                    let k = add(p, g, "shape", json!({"type": "ellipse", "size": [500, 500], "fill_color": "#30c050", "softness": 100}));
                    let m = add(p, g, "merge", json!({}));
                    wire(p, g, l, m, "bg");
                    wire(p, g, k, m, "fg");
                    let u = then(p, g, m, "key.ultra", json!({"color": "#30c050"}));
                    let w = add(p, g, "light_wrap", json!({"amount": 80}));
                    wire(p, g, u, w, "image");
                    wire(p, g, back, w, "background");
                    let o = add(p, g, "merge", json!({}));
                    wire(p, g, back, o, "bg");
                    wire(p, g, w, o, "fg");
                    out(p, g, o)
                }
                // painted and picked
                _ => {
                    let b = add(p, g, "mask.paint", json!({"width": 160, "softness": 0.6}));
                    shapes(p, g, b, vec![VShape { open: true, ..VShape::new(0, vec![VPoint::corner(0.2, 0.3), VPoint::corner(0.5, 0.8), VPoint::corner(0.8, 0.2)]) }]);
                    let q = then(p, g, back, "gain", json!({"exposure": 1.5}));
                    wire(p, g, b, q, "mask");
                    out(p, g, q)
                }
            }
        })
    };
    const AT: [(usize, usize); 5] = [(160, 90), (112, 99), (230, 110), (60, 150), (300, 20)];
    let got: Vec<Vec<[f32; 4]>> = (0..5).map(|n| { let p = frame_of(n); AT.iter().map(|(x, y)| p.at(*x, *y)).collect() }).collect();
    if std::env::var_os("POUNCE_GOLDEN").is_some() {
        for g in &got {
            println!("    [{}],", g.iter().map(|p| format!("[{:.4}, {:.4}, {:.4}, {:.4}]", p[0], p[1], p[2], p[3])).collect::<Vec<_>>().join(", "));
        }
    }
    for (n, (g, want)) in got.iter().zip(GOLDEN).enumerate() {
        for (i, (a, b)) in g.iter().zip(want).enumerate() {
            assert!((0..4).all(|k| (a[k] - b[k]).abs() < 0.003), "graph {n} at {:?}: {a:?}, it was {b:?}", AT[i]);
        }
    }
}
const GOLDEN: [[[f32; 4]; 5]; 5] = [
    [[0.4648, 0.2920, 0.2666, 1.0000], [0.5044, 0.3118, 0.2756, 1.0000], [0.5537, 0.5166, 0.4675, 1.0000], [0.7402, 0.6577, 0.5356, 1.0000], [0.1826, 0.2292, 0.3215, 1.0000]],
    [[0.6211, 0.5674, 0.4922, 1.0000], [0.8804, 0.7622, 0.5854, 1.0000], [0.5791, 0.5361, 0.4771, 1.0000], [0.3179, 0.3359, 0.3774, 1.0000], [0.1710, 0.2305, 0.0000, 1.0000]],
    [[0.5044, 0.4775, 0.4380, 1.0000], [0.5508, 0.5166, 0.4631, 1.0000], [0.6099, 0.5659, 0.4954, 1.0000], [0.8413, 0.7593, 0.6211, 1.0000], [0.2029, 0.2192, 0.2712, 1.0000]],
    [[0.4648, 0.4490, 0.4341, 1.0000], [0.2712, 0.2820, 0.3174, 1.0000], [0.5259, 0.3848, 0.2966, 1.0000], [0.1296, 0.1278, 0.0746, 1.0000], [0.2959, 0.3738, 0.5454, 1.0000]],
    [[0.4648, 0.4492, 0.4343, 1.0000], [0.7778, 0.7393, 0.6929, 1.0000], [0.5537, 0.5166, 0.4675, 1.0000], [0.7402, 0.6577, 0.5356, 1.0000], [0.1826, 0.2292, 0.3215, 1.0000]],
];

// ------------------------------------------------------------------ comp-merge
/// Many layers on one merge are one merge after the other, with their modes and opacities; and against the sum written down here.
#[test]
fn many_layers_are_merged_one_after_the_other() {
    let layers: Vec<(Value, f64, &str)> = (0..8)
        .map(|i| {
            let at = [0.2 + 0.08 * i as f64, 0.3 + 0.05 * ((i * 3) % 8) as f64];
            let v = json!({"type": (["ellipse", "rectangle", "star"][i % 3]), "center": at, "size": [300, 260], "softness": 60, "fill_color": (["#e04030", "#30c060", "#4060e0", "#e0c030"][i % 4])});
            (v, [100.0, 70.0, 45.0, 90.0][i % 4], ["normal", "multiply", "screen", "add", "overlay", "difference", "normal", "darken"][i])
        })
        .collect();
    let pic = |one: bool, count: usize| {
        drawn(|p, g, l| {
            let tops: Vec<Id> = layers[..count].iter().map(|x| add(p, g, "shape", x.0.clone())).collect();
            let mut below = l;
            if one {
                let mut v = serde_json::Map::new();
                for (i, x) in layers[..count].iter().enumerate() {
                    v.insert(format!("opacity{}", i + 1), json!(x.1));
                    v.insert(format!("blend{}", i + 1), json!(x.2));
                }
                let m = add(p, g, "multi_merge", Value::Object(v));
                wire(p, g, l, m, "bg");
                for (i, t) in tops.iter().enumerate() {
                    wire(p, g, *t, m, &format!("layer{}", i + 1))
                }
                below = m
            } else {
                for (t, x) in tops.iter().zip(&layers) {
                    let m = add(p, g, "merge", json!({"opacity": x.1, "blend": x.2}));
                    wire(p, g, below, m, "bg");
                    wire(p, g, *t, m, "fg");
                    below = m
                }
            }
            out(p, g, below)
        })
    };
    let mut last = drawn(|_, _, _| {});
    for count in 1..=8 {
        let (a, b) = (pic(true, count), pic(false, count));
        assert!(max_diff(&a, &b) < 2e-3, "{count} layers: {}", max_diff(&a, &b));
        assert!(max_diff(&a, &last) > 0.05, "layer {count} is there");
        last = a
    }
    // plain layers over each other, summed here: out = f + b (1 - alpha), light of the display
    let sq = |x: f64, c: &str| json!({"type": "rectangle", "center": [x, 0.5], "size": [600, 600], "fill_color": c, "opacity": 60});
    let got = drawn(|p, g, _| {
        let m = add(p, g, "multi_merge", json!({}));
        for (i, (x, c)) in [(0.4, "#ff0000"), (0.5, "#00ff00"), (0.6, "#0000ff")].iter().enumerate() {
            let s = add(p, g, "shape", sq(*x, c));
            wire(p, g, s, m, &format!("layer{}", i + 1))
        }
        out(p, g, m)
    });
    let px = got.at(160, 90);
    // red .6, then green .6 over it, then blue
    let a = 0.6f32;
    let want = [a * (1.0 - a) * (1.0 - a), a * (1.0 - a), a];
    let alpha = 1.0 - (1.0 - a).powi(3);
    assert!((px[3] - alpha).abs() < 0.003, "{px:?}");
    for k in 0..3 {
        let l = light(px[k] / px[3].max(1e-6)) * px[3];
        let l2 = light(px[k]);
        assert!((l - want[k]).abs() < 0.01 || (l2 - want[k]).abs() < 0.01, "{k}: {px:?}, want {want:?}");
    }
}
/// The transform of a merge is a transform of its foreground.
#[test]
fn a_merge_places_its_foreground() {
    let pic = |inside: bool| {
        drawn(|p, g, l| {
            let v = json!({"center": [0.6, 0.45], "scale": [0.5, 0.7], "rotation": 20});
            let s = then(p, g, l, "crop", json!({"left": 0.2, "right": 0.1}));
            let f = if inside { s } else { then(p, g, s, "transform", v.clone()) };
            let b = add(p, g, "color", json!({"color": "#406080"}));
            let m = add(p, g, "merge", if inside { v } else { json!({}) });
            wire(p, g, b, m, "bg");
            wire(p, g, f, m, "fg");
            out(p, g, m)
        })
    };
    assert!(max_diff(&pic(true), &pic(false)) < 2e-3, "{}", max_diff(&pic(true), &pic(false)));
}
/// Additive and subtractive foregrounds, Porter-Duff by the alphas of plain squares: each operator at the four places where A, B, both and nothing are.
#[test]
fn operators_are_porter_and_duff() {
    // over, in, out, atop, xor and the others: what is left of A and of B where both are
    let rows: [(&str, fn(f32, f32) -> (f32, f32)); 7] = [
        ("over", |a, _| (1.0, 1.0 - a)),
        ("in", |_, b| (b, 0.0)),
        ("held_out", |_, b| (1.0 - b, 0.0)),
        ("atop", |a, b| (b, 1.0 - a)),
        ("xor", |a, b| (1.0 - b, 1.0 - a)),
        ("under", |_, b| (1.0 - b, 1.0)),
        ("plus", |_, _| (1.0, 1.0)),
    ];
    let (ca, cb) = ([0.7f32, 0.2, 0.1], [0.1f32, 0.3, 0.8]);
    let hex = |c: [f32; 3]| {
        // the swatch that is this light on a display of gamma 2.4
        let s = c.map(|v| if v < 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 });
        json!([s[0], s[1], s[2], 1.0])
    };
    for (op, share) in rows {
        for (oa, ob) in [(1.0f32, 1.0f32), (0.6, 0.8), (0.3, 0.5)] {
            for additive in [1.0f32, 0.0, 0.5] {
                let pic = drawn(|p, g, _| {
                    let b = add(p, g, "shape", json!({"type": "rectangle", "center": [0.4, 0.5], "size": [768, 600], "fill_color": hex(cb), "opacity": ob * 100.0}));
                    let a = add(p, g, "shape", json!({"type": "rectangle", "center": [0.6, 0.5], "size": [768, 600], "fill_color": hex(ca), "opacity": oa * 100.0}));
                    let m = add(p, g, "merge", json!({"operator": op, "additive": additive, "mix_in": "light"}));
                    wire(p, g, b, m, "bg");
                    wire(p, g, a, m, "fg");
                    out(p, g, m)
                });
                for (x, a, b) in [(100usize, 0.0f32, ob), (160, oa, ob), (220, oa, 0.0), (20, 0.0, 0.0)] {
                    let (fa, fb) = share(a, b);
                    // subtractive: the foreground is taken as it is, not yet multiplied; it is multiplied once more
                    let k = a * (1.0 - additive) + additive;
                    let alpha = (a * fa + b * fb).min(1.0);
                    let want: Vec<f32> = (0..3).map(|c| ca[c] * a * k * fa + cb[c] * b * fb).collect();
                    let px = pic.at(x, 90);
                    assert!((px[3] - alpha).abs() < 0.004, "{op} {oa} {ob} {additive} at {x}: alpha {} want {alpha}", px[3]);
                    for c in 0..3 {
                        let seen = if alpha > 1e-3 { light(px[c] / alpha) * alpha } else { light(px[c]) };
                        let seen2 = light(px[c]);
                        assert!((seen - want[c]).abs() < 0.012 || (seen2 - want[c]).abs() < 0.012, "{op} {oa} {ob} {additive} at {x}: {px:?}, light {seen} or {seen2}, want {}", want[c]);
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ comp-transform
/// Where a dot lands.
fn dot(pic: &Pic) -> [f64; 2] {
    let (mut s, mut x, mut y) = (0.0f64, 0.0, 0.0);
    for j in 0..pic.h {
        for i in 0..pic.w {
            let v = pic.at(i, j)[3] as f64;
            s += v;
            x += v * (i as f64 + 0.5);
            y += v * (j as f64 + 0.5)
        }
    }
    assert!(s > 1.0, "no dot");
    [x / s, y / s]
}
/// Corner and perspective position: four corners define a homography, and everything lies where that says.
#[test]
fn corners_place_by_their_homography() {
    let corners = [[0.1, 0.08], [0.85, 0.2], [0.18, 0.95], [0.93, 0.75]];
    // from the unit square to the corners, by the eight equations
    let solve = |c: [[f64; 2]; 4]| -> [f64; 8] {
        let src = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let mut m = [[0.0f64; 9]; 8];
        for (i, (s, d)) in src.iter().zip(c).enumerate() {
            m[2 * i] = [s[0], s[1], 1.0, 0.0, 0.0, 0.0, -s[0] * d[0], -s[1] * d[0], d[0]];
            m[2 * i + 1] = [0.0, 0.0, 0.0, s[0], s[1], 1.0, -s[0] * d[1], -s[1] * d[1], d[1]];
        }
        for i in 0..8 {
            let p = (i..8).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap();
            m.swap(i, p);
            for r in 0..8 {
                if r != i {
                    let k = m[r][i] / m[i][i];
                    for c in 0..9 {
                        m[r][c] -= k * m[i][c]
                    }
                }
            }
        }
        std::array::from_fn(|i| m[i][8] / m[i][i])
    };
    let h = solve(corners);
    let to = |x: f64, y: f64| {
        let w = h[6] * x + h[7] * y + 1.0;
        [(h[0] * x + h[1] * y + h[2]) / w * W as f64, (h[3] * x + h[4] * y + h[5]) / w * H as f64]
    };
    let v = json!({"top_left": corners[0], "top_right": corners[1], "bottom_left": corners[2], "bottom_right": corners[3]});
    for kind in ["corner_pin", "plane"] {
        for at in [[0.5, 0.5], [0.2, 0.3], [0.8, 0.7], [0.35, 0.85]] {
            let pic = drawn(|p, g, _| {
                let s = add(p, g, "shape", json!({"type": "ellipse", "center": at, "size": [36, 36]}));
                let n = then(p, g, s, kind, v.clone());
                out(p, g, n)
            });
            let (got, want) = (dot(&pic), to(at[0], at[1]));
            assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 0.25, "{kind} {at:?}: {got:?} want {want:?}");
            // and back again
            let pic = drawn(|p, g, _| {
                let s = add(p, g, "shape", json!({"type": "ellipse", "center": [want[0] / W as f64, want[1] / H as f64], "size": [24, 24]}));
                let mut w = v.clone();
                w["mode"] = json!(if kind == "plane" { "steady" } else { "unpin" });
                let n = then(p, g, s, kind, w);
                out(p, g, n)
            });
            let got = dot(&pic);
            assert!((got[0] - at[0] * W as f64).hypot(got[1] - at[1] * H as f64) < 0.6, "{kind} back {at:?}: {got:?}");
        }
    }
}
/// Resize brings a picture to a size in pixels of a 1080-line frame: one number keeps its shape, two stretch it or fit it in or over.
#[test]
fn resize_is_its_size() {
    // the edges of a white frame-filling picture
    let size = |v: Value| -> [f64; 2] {
        let pic = drawn(|p, g, _| {
            let c = add(p, g, "color", json!({"color": "#ffffff"}));
            let s = then(p, g, c, "crop", json!({}));
            let s = add_frame(p, g, s);
            let n = then(p, g, s, "resize", v);
            out(p, g, n)
        });
        let row: f64 = (0..W as usize).map(|x| pic.at(x, H as usize / 2)[3] as f64).sum();
        let col: f64 = (0..H as usize).map(|y| pic.at(W as usize / 2, y)[3] as f64).sum();
        [row, col]
    };
    // a frame-sized picture with edges
    fn add_frame(p: &mut Project, g: Id, s: Id) -> Id {
        let m = add(p, g, "mask.rect", json!({"size": [0.5, 0.5]}));
        let a = add(p, g, "alpha.set", json!({}));
        wire(p, g, s, a, "image");
        wire(p, g, m, a, "matte");
        a
    }
    let k = H as f64 / 1080.0;
    for (v, want) in [
        (json!({}), [1920.0, 1080.0]),
        (json!({"size": [960, 0]}), [960.0, 540.0]),
        (json!({"size": [0, 270]}), [480.0, 270.0]),
        (json!({"size": [1200, 300], "how": "stretch"}), [1200.0, 300.0]),
        (json!({"size": [1200, 300], "how": "fit"}), [1600.0 / 3.0, 300.0]),
        (json!({"size": [600, 1080], "how": "fit"}), [600.0, 337.5]),
        (json!({"size": [1200, 300], "how": "fill"}), [1200.0, 675.0]),
        (json!({"size": [480, 480], "how": "fill"}), [2560.0 / 3.0, 480.0]),
    ] {
        let got = size(v.clone());
        assert!((got[0] - want[0] * k).abs() < 0.6 && (got[1] - want[1] * k).abs() < 0.6, "{v}: {got:?} want {:?}", want.map(|x| x * k));
    }
    // a resize and a transform behind it filter once: they are the one transform
    let pic = |one: bool| {
        drawn(|p, g, l| {
            let c = then(p, g, l, "crop", json!({"left": 0.01}));
            let n = if one {
                then(p, g, c, "transform", json!({"scale": 0.75}))
            } else {
                let r = then(p, g, c, "resize", json!({"size": [480, 0]}));
                then(p, g, r, "transform", json!({"scale": 3}))
            };
            out(p, g, n)
        })
    };
    assert!(max_diff(&pic(true), &pic(false)) < 2e-3, "{}", max_diff(&pic(true), &pic(false)));
}
/// Motion blur of a moving edge is the mean over the time the shutter is open: a ramp as long as the way.
#[test]
fn motion_blur_is_the_mean_over_the_shutter() {
    // 96 px of the frame a second to the right, at 25 frames a second; shutter of one whole frame and of half of one
    for (shutter, blur) in [(1.0f64, 1.0f64), (0.5, 0.5)] {
        let (p, s) = project("rec709", W, H, |p, g, _| {
            let r = add(p, g, "shape", json!({"type": "rectangle", "center": [0.5, 0.5], "size": [240, 2400]}));
            let t = then(p, g, r, "transform", json!({"motion_blur": blur}));
            mutate_comp(p, g, |_, c| {
                let n = c.find_mut(t).unwrap();
                let sc = n.schema().unwrap();
                let k = |t: f64, x: f32| Keyframe::vec(Time::from_secs(t), [x, 0.5, 0.0, 0.0]);
                n.params.set_keys(sc, "center", vec![k(0.0, -0.5), k(2.0, 1.5)])
            })
            .unwrap();
            out(p, g, t)
        });
        // at 1 s in the middle, moving a frame width a second
        let pic = show(&p, &s, &clear(W, H));
        let way = W as f64 * s.rate.frame_dur().secs() * shutter;
        let (a, b) = (W as f64 * 0.5 - 20.0, W as f64 * 0.5 + 20.0);
        let cover = |x: f64, t: f64| ((x + 0.5).min(b + t) - (x - 0.5).max(a + t)).clamp(0.0, 1.0);
        for x in 0..W as usize {
            // twelve moments of it
            let want = (0..12).map(|i| cover(x as f64 + 0.5, way * ((i as f64 + 0.5) / 12.0 - 0.5))).sum::<f64>() / 12.0;
            let got = pic.at(x, 90)[3] as f64;
            assert!((got - want).abs() < 0.06, "shutter {shutter} at {x}: {got} want {want} (way {way})");
        }
        let sum: f64 = (0..W as usize).map(|x| pic.at(x, 90)[3] as f64).sum();
        assert!((sum - 40.0).abs() < 0.2, "nothing is lost: {sum}");
    }
}

// ------------------------------------------------------------------ comp-masks
fn inside(poly: &[[f64; 2]], x: f64, y: f64) -> bool {
    let n = poly.len();
    let mut w = 0;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > y) != (b[1] > y) {
            let t = (y - a[1]) / (b[1] - a[1]);
            if a[0] + (b[0] - a[0]) * t < x {
                w += if b[1] > a[1] { 1 } else { -1 }
            }
        }
    }
    w != 0
}
fn covered(polys: &[Vec<[f64; 2]>], w: usize, h: usize) -> Vec<f32> {
    const K: usize = 16;
    let mut v = vec![0.0f32; w * h];
    for j in 0..h {
        for i in 0..w {
            let mut n = 0;
            for k in 0..K * K {
                let (x, y) = (i as f64 + ((k % K) as f64 + 0.5) / K as f64, j as f64 + ((k / K) as f64 + 0.5) / K as f64);
                n += polys.iter().any(|p| inside(p, x, y)) as usize
            }
            v[j * w + i] = n as f32 / (K * K) as f32
        }
    }
    v
}
fn near(got: &[f32], want: &[f32], mean: f32, worst: f32, what: &str) {
    let d: Vec<f32> = got.iter().zip(want).map(|(a, b)| (a - b).abs()).collect();
    let m = d.iter().sum::<f32>() / d.len() as f32;
    let w = d.iter().copied().fold(0.0, f32::max);
    assert!(m <= mean && w <= worst, "{what}: mean {m}, worst {w}");
}
/// Polygons, one or several, and B-splines against their area in every pixel.
#[test]
fn polygons_and_splines_cover_their_area() {
    let (w, h) = (320usize, 180usize);
    let tri: Vec<[f32; 2]> = vec![[0.15, 0.2], [0.45, 0.3], [0.25, 0.85]];
    let bow: Vec<[f32; 2]> = vec![[0.6, 0.15], [0.95, 0.2], [0.7, 0.5], [0.9, 0.9], [0.55, 0.7]];
    let px = |v: &[[f32; 2]]| -> Vec<[f64; 2]> { v.iter().map(|p| [p[0] as f64 * w as f64, p[1] as f64 * h as f64]).collect() };
    let shape = |v: &[[f32; 2]]| VShape::new(0, v.iter().map(|p| VPoint::corner(p[0], p[1])).collect());
    let path = |list: Vec<VShape>, v: Value| {
        matte(W, H, |p, g, _| {
            let m = add(p, g, "mask.path", v);
            shapes(p, g, m, list);
            m
        })
    };
    near(&path(vec![shape(&tri)], json!({})), &covered(&[px(&tri)], w, h), 0.002, 0.14, "a polygon");
    near(&path(vec![shape(&tri), shape(&bow)], json!({})), &covered(&[px(&tri), px(&bow)], w, h), 0.002, 0.14, "two polygons");
    // the spline by its basis functions
    let spline = |v: &[[f32; 2]]| -> Vec<[f64; 2]> {
        let (n, q) = (v.len(), px(v));
        (0..n * 64)
            .map(|i| {
                let (s, u) = (i / 64, (i % 64) as f64 / 64.0);
                let b = [(1.0 - u).powi(3) / 6.0, (3.0 * u.powi(3) - 6.0 * u * u + 4.0) / 6.0, (-3.0 * u.powi(3) + 3.0 * u * u + 3.0 * u + 1.0) / 6.0, u.powi(3) / 6.0];
                [0, 1].map(|c| (0..4).map(|k| b[k] * q[(s + n + k - 1) % n][c]).sum::<f64>())
            })
            .collect()
    };
    for v in [&tri, &bow] {
        let got = path(vec![shape(v)], json!({"curve": "b_spline"}));
        near(&got, &covered(&[spline(v)], w, h), 0.0005, 0.14, "a B-spline");
        let plain = path(vec![shape(v)], json!({}));
        assert!(got.iter().sum::<f32>() < plain.iter().sum::<f32>() * 0.9, "it lies inside of its points");
    }
    // the outline moved out by 60 px@1080, softly over 60 of them
    let sq = vec![[0.3f32, 0.3], [0.7, 0.3], [0.7, 0.7], [0.3, 0.7]];
    let got = path(vec![shape(&sq)], json!({"expand": 60, "softness": 60}));
    let k = h as f64 / 1080.0;
    for x in 0..w {
        let d = ((x as f64 + 0.5 - w as f64 * 0.5).abs() - 0.2 * w as f64) - 60.0 * k;
        let z = (0.5 - d / (60.0 * k)).clamp(0.0, 1.0);
        let want = z * z * (3.0 - 2.0 * z);
        assert!((got[90 * w + x] as f64 - want).abs() < 0.02, "{x}: {} want {want}", got[90 * w + x]);
    }
}
/// What is painted is what the brush went over, what is erased is gone; strokes are outlines like others: keyed, tracked, undone.
#[test]
fn paint_covers_what_the_brush_went_over() {
    let (w, h) = (W as usize, H as usize);
    let line = |v: &[[f32; 2]], op: ShapeOp| VShape { open: true, op, ..VShape::new(0, v.iter().map(|p| VPoint::corner(p[0], p[1])).collect()) };
    let a = [[0.2f32, 0.3], [0.5, 0.75], [0.8, 0.25]];
    let b = [[0.5f32, 0.1], [0.5, 0.95]];
    let paint = |list: Vec<VShape>, v: Value| {
        matte(W, H, |p, g, _| {
            let m = add(p, g, "mask.paint", v);
            shapes(p, g, m, list);
            m
        })
    };
    let dist = |v: &[[f32; 2]], x: f64, y: f64| -> f64 {
        v.windows(2)
            .map(|s| {
                let q = [s[0], s[1]].map(|p| [p[0] as f64 * w as f64, p[1] as f64 * h as f64]);
                let e = [q[1][0] - q[0][0], q[1][1] - q[0][1]];
                let u = (((x - q[0][0]) * e[0] + (y - q[0][1]) * e[1]) / (e[0] * e[0] + e[1] * e[1])).clamp(0.0, 1.0);
                (x - q[0][0] - e[0] * u).hypot(y - q[0][1] - e[1] * u)
            })
            .fold(f64::MAX, f64::min)
    };
    let k = h as f64 / 1080.0;
    for soft in [0.0f64, 0.5, 1.0] {
        let r = 120.0 * k * 0.5;
        let one = |v: &[[f32; 2]], x: f64, y: f64| {
            let d = r - dist(v, x, y);
            if r * soft <= 1.0 {
                (d + 0.5).clamp(0.0, 1.0)
            } else {
                let z = (d / (r * soft)).clamp(0.0, 1.0);
                z * z * (3.0 - 2.0 * z)
            }
        };
        for (list, erased) in [(vec![line(&a, ShapeOp::Add)], false), (vec![line(&a, ShapeOp::Add), line(&b, ShapeOp::Subtract)], true)] {
            let got = paint(list, json!({"width": 120, "softness": soft}));
            let want: Vec<f32> = (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
                    let v = one(&a, x, y);
                    (if erased { v * (1.0 - one(&b, x, y)) } else { v }) as f32
                })
                .collect();
            near(&got, &want, 0.001, 0.02, &format!("softness {soft}, erased {erased}"));
        }
    }
    // an eraser on nothing erases nothing, nothing painted selects nothing
    assert!(paint(vec![line(&b, ShapeOp::Subtract)], json!({})).iter().all(|v| *v == 0.0));
    assert!(paint(vec![], json!({})).iter().all(|v| *v == 0.0));
    // it moves with a track
    let here = paint(vec![line(&b, ShapeOp::Add)], json!({"width": 120}));
    let there = paint(vec![line(&b, ShapeOp::Add)], json!({"width": 120, "track_pos": [0.1, 0.0]}));
    let shifted: Vec<f32> = (0..w * h).map(|i| if i % w >= 32 { here[i - 32] } else { 0.0 }).collect();
    near(&there, &shifted, 1e-4, 0.01, "tracked");
}
/// The wand in a graph, on the picture itself: what hangs together with a place, what is like it anywhere, more or less of it.
#[test]
fn the_wand_picks_what_is_alike() {
    let dots = |p: &mut Project, g: Id| {
        let b = add(p, g, "color", json!({"color": "#204060"}));
        let mut last = b;
        for x in [0.25, 0.75] {
            let s = add(p, g, "shape", json!({"type": "ellipse", "center": [x, 0.5], "size": [400, 400], "fill_color": "#c04020"}));
            wire(p, g, last, s, "below");
            last = s
        }
        last
    };
    let pick = |v: Value| {
        matte(W, H, |p, g, _| {
            let pic = dots(p, g);
            then(p, g, pic, "mask.wand", v)
        })
    };
    let (w, h) = (W as usize, H as usize);
    let disc = |cx: f64| -> Vec<f32> { (0..w * h).map(|i| (((i % w) as f64 + 0.5 - cx * w as f64).hypot((i / w) as f64 + 0.5 - 90.0) < 400.0 * h as f64 / 2160.0) as u8 as f32).collect() };
    let (l, r) = (disc(0.25), disc(0.75));
    let both: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a + b).collect();
    // (edge pixels are mixtures: on either side)
    near(&pick(json!({"point": [0.25, 0.5], "softness": 0})), &l, 0.006, 1.0, "one of them");
    near(&pick(json!({"point": [0.75, 0.5], "softness": 0})), &r, 0.006, 1.0, "the other");
    near(&pick(json!({"point": [0.25, 0.5], "softness": 0, "contiguous": false})), &both, 0.012, 1.0, "both");
    let around: Vec<f32> = both.iter().map(|v| 1.0 - v).collect();
    near(&pick(json!({"point": [0.5, 0.05], "softness": 0})), &around, 0.012, 1.0, "what is around");
    near(&pick(json!({"point": [0.5, 0.05], "softness": 0, "invert": true})), &both, 0.012, 1.0, "inverted");
    assert!(pick(json!({"point": [0.25, 0.5], "tolerance": 1, "contiguous": false})).iter().all(|v| *v > 0.999), "everything is within a tolerance of everything");
    let grown = pick(json!({"point": [0.25, 0.5], "softness": 0, "expand": 60}));
    let want = 10.0f64;
    let edge = |m: &[f32]| (0..w).filter(|x| m[90 * w + x] > 0.5).max().unwrap() as f64;
    assert!((edge(&grown) - edge(&pick(json!({"point": [0.25, 0.5], "softness": 0}))) - want).abs() <= 1.0, "60 px of 1080 lines are 10 here");
}
/// A picture from a file, or any other, is a mask by its alpha, its light or one channel.
#[test]
fn a_bitmap_is_a_mask() {
    let f = source();
    let pic = Pic::from_fn(W as usize, H as usize, |x, y, i, j| {
        let c = vista(x, y, 1.0 / H as f32);
        let g = gauss(i, j, 3) * 0.01;
        [c[0] + g, c[1] + g, c[2] + g, 1.0]
    });
    let _ = f;
    for (channel, of) in [("red", 0usize), ("green", 1), ("blue", 2), ("luma", 3)] {
        for invert in [false, true] {
            let got = matte(W, H, |p, g, l| then(p, g, l, "mask.channel", json!({"channel": channel, "invert": invert})));
            let want: Vec<f32> = pic
                .px
                .iter()
                .map(|c| {
                    let c = [0, 1, 2].map(|k| light(c[k].clamp(0.0, 1.0)));
                    let v = if of < 3 { c[of] } else { 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] };
                    if invert { 1.0 - v } else { v }
                })
                .collect();
            near(&got, &want, 0.006, 0.03, &format!("{channel} {invert}"));
        }
    }
    // its alpha, through a composition that has one
    let got = matte(W, H, |p, g, _| {
        let s = add(p, g, "shape", json!({"type": "ellipse", "size": [600, 600]}));
        then(p, g, s, "mask.channel", json!({"channel": "alpha"}))
    });
    let want: Vec<f32> = (0..(W * H) as usize).map(|i| (((i % 320) as f64 + 0.5 - 160.0).hypot((i / 320) as f64 + 0.5 - 90.0) < 50.0) as u8 as f32).collect();
    near(&got, &want, 0.005, 0.8, "alpha");
}

// ------------------------------------------------------------------ comp-color
/// A ramp of light over the width, in three colours over the height.
fn ramps() -> (FrameRef, Vec<[f32; 3]>) {
    let mut lights = vec![];
    for j in 0..H as usize {
        for i in 0..W as usize {
            let v = (i as f32 + 0.5) / W as f32;
            let k = [[1.0, 1.0, 1.0], [1.0, 0.3, 0.1], [0.2, 0.9, 0.5]][j * 3 / H as usize];
            lights.push(k.map(|k: f32| light(v) * k))
        }
    }
    let l = lights.clone();
    let f = frame(&Pic::from_fn(W as usize, H as usize, move |_, _, i, j| {
        let c = l[j as usize * W as usize + i as usize].map(code);
        [c[0], c[1], c[2], 1.0]
    }));
    (f, lights)
}
/// Every colour node on ramps against its formula, in light.
#[test]
fn colour_nodes_are_their_formulas_on_ramps() {
    let (f, lights) = ramps();
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let lg = |x: f32| x.signum() * (1.0 + 64.0 * x.abs()).log2() * 0.1;
    let m = pn_color::Gamut::Rec709.to(pn_color::Gamut::P3D65);
    let q = pn_color::Gamut::SGamut3Cine.to(pn_color::Gamut::Rec709);
    type F = Box<dyn Fn([f32; 3]) -> [f32; 3]>;
    let by = move |m: pn_color::Mat3| -> F {
        Box::new(move |c| {
            let v = m.apply(c.map(f64::from));
            v.map(|x| x as f32)
        })
    };
    let rows: Vec<(&str, Value, F)> = vec![
        ("gain", json!({"exposure": 0.5}), Box::new(|c| c.map(|v| v * 0.5f32.exp2()))),
        ("gain", json!({"gain": [1.2, 0.8, 0.5, 1.0]}), Box::new(|c| [c[0] * 1.2, c[1] * 0.8, c[2] * 0.5])),
        ("gain", json!({"lift": [0.1, 0.0, 0.05, 0.0]}), Box::new(|c| [c[0] + 0.1 * (1.0 - c[0]), c[1], c[2] + 0.05 * (1.0 - c[2])])),
        ("gain", json!({"gamma": [1.5, 1.0, 0.7, 1.0]}), Box::new(|c| [c[0].powf(1.0 / 1.5), c[1], c[2].powf(1.0 / 0.7)])),
        ("gain", json!({"offset": [0.05, 0.02, 0.0, 0.0]}), Box::new(|c| [c[0] + 0.05, c[1] + 0.02, c[2]])),
        ("gain", json!({"contrast": 1.4, "pivot": 0.2}), Box::new(|c| c.map(|v| 0.2 * (v / 0.2).powf(1.4)))),
        ("gain", json!({"saturation": 0.4}), Box::new(move |c| { let y = luma(c); c.map(|v| y + (v - y) * 0.4) })),
        ("matrix", json!({"red": [0.6, 0.3, 0.1, 0.0], "green": [0.0, 1.0, 0.0, 0.02], "blue": [0.2, 0.2, 0.6, 0.0]}), Box::new(|c| [0.6 * c[0] + 0.3 * c[1] + 0.1 * c[2], c[1] + 0.02, 0.2 * c[0] + 0.2 * c[1] + 0.6 * c[2]])),
        ("channels", json!({"red": "a_green", "green": "a_luma", "blue": "a_red"}), Box::new(move |c| [c[1], luma(c), c[0]])),
        ("channels", json!({"op": "multiply", "red": "a_red", "green": "a_blue", "blue": "a_blue"}), Box::new(|c| [c[0] * c[0], c[1] * c[2], c[2] * c[2]])),
        ("log", json!({"to": "to_log"}), Box::new(move |c| c.map(lg))),
        ("gamut", json!({"from": "rec709", "to": "p3_d65"}), by(m)),
        ("gamut", json!({"from": "working", "to": "p3_d65"}), by(m)),
        ("gamut", json!({"from": "s_gamut3_cine", "to": "rec709"}), by(q)),
        ("gamut", json!({"from": "rec2020", "to": "rec2020"}), Box::new(|c| c)),
    ];
    for (kind, v, want) in rows {
        let (p, s) = project("rec709", W, H, |p, g, l| {
            let n = then(p, g, l, kind, v.clone());
            out(p, g, n)
        });
        let f = f.clone();
        let pic = render_at(&p, &s, Time::SECOND, &opts(W, H), &move |_: &Need| Some(f.clone()));
        let mut worst = 0.0f32;
        for (i, l) in lights.iter().enumerate() {
            let w = want(*l);
            for k in 0..3 {
                // (next to black a little light is much code)
                if (0.0..=1.0).contains(&w[k]) && (light(pic.px[i][k]) - w[k]).abs() > 1e-4 {
                    worst = worst.max((pic.px[i][k] - code(w[k])).abs())
                }
            }
        }
        assert!(worst < 0.006, "{kind} {v}: off by {worst}");
    }
    // there and back is nothing
    for (a, b) in [("rec709", "aces_ap1"), ("working", "rec2020"), ("p3_d65", "davinci_wide")] {
        let (p, s) = project("rec709", W, H, |p, g, l| {
            let n = then(p, g, l, "gamut", json!({"from": a, "to": b}));
            let n = then(p, g, n, "gamut", json!({"from": b, "to": a}));
            out(p, g, n)
        });
        let (q, r) = project("rec709", W, H, |_, _, _| {});
        assert!(max_diff(&show(&p, &s, &opts(W, H)), &show(&q, &r, &opts(W, H))) < 0.003, "{a} {b}");
    }
}
/// The grade node is the corrector, the curves, the hue curves, the white balance and the LUT of a clip's grade: on ramps of camera light the same
/// picture as the grade of the clip.
#[test]
fn a_grade_node_is_the_grade_of_a_clip() {
    let (f, _) = ramps();
    let cube = {
        let d = std::env::temp_dir().join(format!("pn-comp-lut-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let c = d.join("warm.cube");
        std::fs::write(&c, "LUT_3D_SIZE 2\n0.1 0 0\n1 0.1 0\n0.1 0.9 0\n1 0.9 0\n0 0 0.8\n1 0 0.8\n0 0.9 0.8\n1 1 0.8\n").unwrap();
        c
    };
    type Set = Box<dyn Fn(&mut ParamSet, &mut Curves, &mut String)>;
    let num = |v: Value| -> Set {
        Box::new(move |p, _, _| {
            for (k, x) in v.as_object().unwrap() {
                p.set_json(schemas::node(), k, x, None).unwrap()
            }
        })
    };
    let curve = |k: CurveKind, pts: Vec<[f32; 2]>| -> Set { Box::new(move |_, c, _| *c.get_mut(k) = pts.clone()) };
    let lut = cube.to_string_lossy().to_string();
    let rows: Vec<(&str, Set)> = vec![
        ("corrector", num(json!({"exposure": 0.6, "contrast": 1.2, "saturation": 130}))),
        ("white balance", num(json!({"temp": 60, "tint": -25}))),
        ("curve", curve(CurveKind::Y, vec![[0.0, 0.05], [0.4, 0.55], [1.0, 0.95]])),
        ("red curve", curve(CurveKind::R, vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]])),
        ("hue curve", curve(CurveKind::HueSat, vec![[0.0, 0.2], [0.3, 0.8], [0.7, 0.5]])),
        ("hue by hue", curve(CurveKind::HueHue, vec![[0.0, 0.55], [0.5, 0.45]])),
        ("lut", Box::new(move |_, _, l| *l = lut.clone())),
    ];
    for (what, set) in rows {
        for space in ["slog3-sgamut3cine"] {
            let (p, s) = Setup::space(W, H, space).build();
            let clip = s.video[0].clips[0].id;
            let mut a = Project::clone(&p);
            mutate_grade(&mut a, s.id, clip, |g| {
                let n = &mut g.nodes[0];
                let mut lut = std::mem::take(&mut n.lut);
                set(&mut n.params, &mut n.curves, &mut lut);
                n.lut = lut;
                Ok(())
            })
            .unwrap();
            let (b, t) = project(space, W, H, |p, g, l| {
                let n = then(p, g, l, "grade", json!({}));
                mutate_comp(p, g, |_, c| {
                    let x = c.find_mut(n).unwrap();
                    let (mut params, mut curves, mut lut) = (x.params.clone(), x.curves.clone(), x.lut.clone());
                    set(&mut params, &mut curves, &mut lut);
                    (x.params, x.curves, x.lut) = (params, curves, lut);
                    Ok(())
                })
                .unwrap();
                out(p, g, n)
            });
            let pic = |p: &ProjectRef, s: &SequenceRef| {
                let f = f.clone();
                render_at(p, s, Time::SECOND, &opts(W, H), &move |_: &Need| Some(f.clone()))
            };
            let a = Arc::new(a);
            let (x, y) = (pic(&a, a.seq(s.id).unwrap()), pic(&b, &t));
            let plain = pic(&p, &s);
            assert!(max_diff(&x, &plain) > 0.02, "{what} does something");
            assert!(max_diff(&x, &y) < 0.02, "{what} in {space}: {}", max_diff(&x, &y));
        }
    }
}

// ------------------------------------------------------------------ comp-matte
/// Light wrap and edge colour in a graph: light from behind comes as far as its radius and no further; the edge takes the colour of what is solid beside
/// it. A clean plate is the screen without the subject.
#[test]
fn edges_take_light_and_colour() {
    let back = "#ffffff";
    let pic = |amount: f64, plus: bool| {
        drawn(|p, g, _| {
            let s = add(p, g, "shape", json!({"type": "rectangle", "size": [960, 2000], "fill_color": "#000000"}));
            let b = add(p, g, "color", json!({"color": back}));
            let w = add(p, g, "light_wrap", json!({"radius": 48, "amount": amount, "plus": plus}));
            wire(p, g, s, w, "image");
            wire(p, g, b, w, "background");
            out(p, g, w)
        })
    };
    let k = H as f64 / 1080.0;
    let sigma = 24.0 * k;
    let edge = W as f64 * 0.75;
    for plus in [false, true] {
        let got = pic(60.0, plus);
        for x in (W as usize / 2)..W as usize {
            let px = got.at(x, 90);
            if px[3] < 0.5 {
                continue;
            }
            // the matte blurred by its standard deviation: the rest of it is what light comes through
            let d = (edge - (x as f64 + 0.5)) / sigma;
            let phi = 0.5 * (1.0 + erf(d / std::f64::consts::SQRT_2));
            let want = (0.6 * (1.0 - phi)) as f32;
            assert!((light(px[1]) - want).abs() < 0.02, "plus {plus} at {x}: {} want {want}", light(px[1]));
        }
        assert!(light(got.at(W as usize / 2, 90)[1]) < 0.002, "deep inside there is none");
    }
    assert!(pic(0.0, false).px.iter().all(|p| p[1] < 1e-3), "none of it");
    // edge colour: green fringes around a red subject become red where the matte is soft
    let fringe = |on: bool| {
        drawn(|p, g, _| {
            let green = add(p, g, "shape", json!({"type": "ellipse", "size": [640, 640], "fill_color": "#00ff00", "softness": 120}));
            let red = add(p, g, "shape", json!({"type": "ellipse", "size": [420, 420], "fill_color": "#ff0000"}));
            let m = add(p, g, "merge", json!({"operator": "atop"}));
            wire(p, g, green, m, "bg");
            wire(p, g, red, m, "fg");
            let n = if on { then(p, g, m, "edge", json!({"radius": 60, "amount": 100, "solid": 0.99})) } else { m };
            out(p, g, n)
        })
    };
    let (a, b) = (fringe(false), fringe(true));
    let green = |p: &Pic| p.px.iter().filter(|c| (0.05..0.8).contains(&c[3])).map(|c| c[1] / c[3].max(1e-3)).sum::<f32>();
    assert!(green(&b) < green(&a) && (0..a.px.len()).all(|i| (a.px[i][3] - b.px[i][3]).abs() < 2e-3), "{} {}: the matte stays", green(&a), green(&b));
    // the plate of a screen with a subject on it is the screen
    let plate = drawn(|p, g, _| {
        let c = add(p, g, "gradient", json!({"color_a": "#20a040", "color_b": "#30c050", "from": [0, 0.5], "to": [1, 0.5]}));
        let s = add(p, g, "shape", json!({"type": "ellipse", "size": [500, 500], "fill_color": "#c08060"}));
        wire(p, g, c, s, "below");
        let n = then(p, g, s, "plate", json!({"screen": "#28b048"}));
        out(p, g, n)
    });
    let clean = drawn(|p, g, _| {
        let c = add(p, g, "gradient", json!({"color_a": "#20a040", "color_b": "#30c050", "from": [0, 0.5], "to": [1, 0.5]}));
        out(p, g, c)
    });
    let off = plate.px.iter().zip(&clean.px).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(off < 0.05, "{off}");
}
fn erf(x: f64) -> f64 {
    // Abramowitz and Stegun 7.1.26
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    y * x.signum()
}
/// Erode and dilate by the matte node, in a graph: a disc grows and shrinks by exactly so many pixels.
#[test]
fn mattes_grow_and_shrink_by_their_radius() {
    let area = |grow: f64| -> f64 {
        matte(W, H, |p, g, _| {
            let d = add(p, g, "mask.ellipse", json!({"size": [60.0 / W as f64, 60.0 / H as f64]}));
            let c = add(p, g, "color", json!({"color": "#ffffff"}));
            let m = add(p, g, "matte", json!({"grow": grow}));
            wire(p, g, c, m, "image");
            wire(p, g, d, m, "matte");
            then(p, g, m, "mask.channel", json!({"channel": "alpha"}))
        })
        .iter()
        .map(|v| *v as f64)
        .sum()
    };
    let k = H as f64 / 1080.0;
    for grow in [-120.0, -60.0, -6.0, 6.0, 48.0, 120.0] {
        let r = (area(grow) / std::f64::consts::PI).sqrt();
        let want = 60.0 + grow * k;
        assert!((r - want).abs() < 0.35, "{grow}: {r} want {want}");
    }
}
/// Combining: every operation of two mattes by its formula, soft edges too.
#[test]
fn mattes_combine_by_their_formula() {
    let one = |left: bool| {
        matte(W, H, move |p, g, _| add(p, g, "mask.ellipse", json!({"center": [if left { 0.42 } else { 0.58 }, 0.5], "size": [0.15, 0.3], "softness": 160})))
    };
    let (a, b) = (one(true), one(false));
    for (op, f) in [("add", (|x: f32, y: f32| x + y - x * y) as fn(f32, f32) -> f32), ("subtract", |x, y| x * (1.0 - y)), ("intersect", |x, y| x * y), ("exclude", |x, y| x + y - 2.0 * x * y), ("replace", |_, y| y)] {
        let got = matte(W, H, |p, g, _| {
            let x = add(p, g, "mask.ellipse", json!({"center": [0.42, 0.5], "size": [0.15, 0.3], "softness": 160}));
            let y = add(p, g, "mask.ellipse", json!({"center": [0.58, 0.5], "size": [0.15, 0.3], "softness": 160, "combine": op}));
            connect_comp_nodes(p, g, x, y, 0).unwrap();
            y
        });
        let want: Vec<f32> = a.iter().zip(&b).map(|(x, y)| f(*x, *y)).collect();
        near(&got, &want, 1e-3, 5e-3, op);
        // by the matte node the same
        let got = matte(W, H, |p, g, _| {
            let x = add(p, g, "mask.ellipse", json!({"center": [0.42, 0.5], "size": [0.15, 0.3], "softness": 160}));
            let y = add(p, g, "mask.ellipse", json!({"center": [0.58, 0.5], "size": [0.15, 0.3], "softness": 160}));
            let c = add(p, g, "color", json!({"color": "#ffffff"}));
            let s = add(p, g, "alpha.set", json!({}));
            wire(p, g, c, s, "image");
            wire(p, g, x, s, "matte");
            let m = add(p, g, "matte", json!({"combine": op}));
            wire(p, g, s, m, "image");
            wire(p, g, y, m, "matte");
            then(p, g, m, "mask.channel", json!({"channel": "alpha"}))
        });
        near(&got, &want, 1e-3, 5e-3, &format!("matte {op}"));
    }
    // gamma and levels of a matte
    let got = matte(W, H, |p, g, _| {
        let x = add(p, g, "mask.ellipse", json!({"center": [0.42, 0.5], "size": [0.15, 0.3], "softness": 160}));
        let c = add(p, g, "color", json!({"color": "#ffffff"}));
        let m = add(p, g, "matte", json!({"gamma": 2.0, "low": 0.1, "high": 0.8, "invert": true}));
        wire(p, g, c, m, "image");
        wire(p, g, x, m, "matte");
        then(p, g, m, "mask.channel", json!({"channel": "alpha"}))
    });
    let want: Vec<f32> = a.iter().map(|x| 1.0 - ((x - 0.1) / 0.7).clamp(0.0, 1.0).powf(0.5)).collect();
    near(&got, &want, 1e-3, 8e-3, "gamma");
}
