//! Node graphs (color-nodes): what they look like, in stored pictures (`stored/nodes-*.png`, 16 bit). Each graph uses something of its own: serial
//! nodes, order, parallel and layer mixers, splitter and combiner, a key from another node, a window, a qualifier, a LUT with a mix, a colour space
//! node, an effect, a node that is off. POUNCE_BLESS=1 makes them again, and then somebody looks at them (POUNCE_SHEETS=<dir> gives one sheet).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
const W: u32 = 192;
const H: u32 = 108;
struct Graph {
    g: Grade,
    next: Id,
}
impl Graph {
    fn new() -> Graph {
        Graph { g: Grade::default(), next: 100 }
    }
    fn add(&mut self, kind: NodeType, inputs: &[Id], v: Value) -> Id {
        self.next += 1;
        let mut n = Node { id: self.next, kind, inputs: inputs.to_vec(), ..Default::default() };
        if let Some(fx) = v["fx"].as_str() {
            n.fx = fx.into();
        }
        let s = n.schema();
        for (k, x) in v.as_object().unwrap().iter().filter(|(k, _)| *k != "fx") {
            match x.as_str() {
                Some(t) if s.def(k).is_some_and(|d| d.ty.comps() == 0) => n.params.set_text(k, t),
                _ => n.params.set_json(s, k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}")),
            }
        }
        self.g.nodes.push(n);
        self.g.output = self.next;
        self.next
    }
    fn node(&mut self, inputs: &[Id], v: Value) -> Id {
        self.add(NodeType::Corrector, inputs, v)
    }
    fn at(&mut self, id: Id) -> &mut Node {
        self.g.nodes.iter_mut().find(|n| n.id == id).unwrap()
    }
    fn window(&mut self, id: Id, size: [f32; 2], center: [f32; 2]) {
        let ws = schemas::window();
        let mut w = Window { id: id + 1000, kind: WindowType::Circle, ..Default::default() };
        w.params.set(ws, "size", [size[0], size[1], 0.0, 0.0], None).unwrap();
        w.params.set(ws, "center", [center[0], center[1], 0.0, 0.0], None).unwrap();
        self.at(id).windows.push(w);
    }
}
fn graphs() -> Vec<(&'static str, Grade)> {
    let warm = json!({"temp": 45, "exposure": 0.25});
    let cool = json!({"temp": -50, "saturation": 0.6});
    let mut out = vec![];
    let mut graph = |name, f: &dyn Fn(&mut Graph)| {
        let mut g = Graph::new();
        f(&mut g);
        assert!(pn_model::edit::topo_order(&g.g).is_some(), "{name}");
        out.push((name, g.g));
    };
    graph("plain", &|_| {});
    graph("serial", &|g| {
        let a = g.node(&[0], json!({"exposure": 0.6, "contrast": 1.3}));
        let b = g.node(&[a], json!({"saturation": 1.6}));
        g.node(&[b], json!({"gamma": [0.9, 1.0, 1.15, 1.0]}));
    });
    // the same nodes in another order are another picture
    graph("reordered", &|g| {
        let a = g.node(&[0], json!({"gamma": [0.9, 1.0, 1.15, 1.0]}));
        let b = g.node(&[a], json!({"saturation": 1.6}));
        g.node(&[b], json!({"exposure": 0.6, "contrast": 1.3}));
    });
    graph("parallel", &|g| {
        let a = g.node(&[0], warm.clone());
        let b = g.node(&[0], cool.clone());
        g.add(NodeType::Parallel, &[a, b], json!({}));
    });
    graph("layer", &|g| {
        let a = g.node(&[0], warm.clone());
        let b = g.node(&[0], cool.clone());
        g.window(b, [0.22, 0.3], [0.35, 0.5]);
        g.add(NodeType::Layer, &[a, b], json!({"opacity": 0.8}));
    });
    graph("channels", &|g| {
        let s = g.add(NodeType::Splitter, &[0], json!({}));
        let r = g.node(&[s], json!({"exposure": 0.5}));
        let gr = g.node(&[s], json!({}));
        let b = g.node(&[s], json!({"exposure": -0.7}));
        g.add(NodeType::Combiner, &[r, gr, b], json!({}));
    });
    graph("key", &|g| {
        let a = g.node(&[0], json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.45, 1.0, 0.1, 0.0]}));
        let b = g.node(&[0], json!({"offset": [0.15, 0.0, -0.1, 0.0]}));
        g.at(b).key_in = a;
        g.g.output = b;
    });
    graph("qualifier", &|g| {
        g.node(&[0], json!({"qual_on": true, "qual_mode": "hsl", "qual_hue": [0.07, 0.15, 0.05], "qual_sat": [0.15, 1.0, 0.1, 0.0], "qual_lum": [0.2, 1.0, 0.1, 0.0], "qual_clean": [20, 0.1, 0.9, 3], "hue": 60}));
    });
    graph("window", &|g| {
        let a = g.node(&[0], json!({"exposure": -1.2}));
        g.window(a, [0.25, 0.35], [0.6, 0.45]);
    });
    graph("lut", &|g| {
        let a = g.node(&[0], json!({"exposure": 0.2}));
        g.at(a).lut = "builtin:slog3-sgamut3cine_to_rec709".into();
        g.at(a).lut_mix = 0.5;
    });
    graph("space", &|g| {
        let a = g.add(NodeType::Transform, &[0], json!({"in_space": "rec709", "out_space": "slog3-sgamut3cine"}));
        let b = g.node(&[a], json!({"exposure": 0.3}));
        g.add(NodeType::Transform, &[b], json!({"in_space": "slog3-sgamut3cine", "out_space": "rec709"}));
    });
    graph("effect", &|g| {
        let a = g.node(&[0], json!({"saturation": 1.2}));
        g.add(NodeType::Fx, &[a], json!({"fx": "gaussian_blur", "radius": 60.0}));
    });
    graph("detail", &|g| {
        let a = g.node(&[0], json!({"sharpen": 80, "mid_detail": 30}));
        g.node(&[a], json!({"nr_luma": 30, "nr_chroma": 30, "mix": 0.7}));
    });
    graph("off", &|g| {
        let a = g.node(&[0], json!({"exposure": 0.6}));
        let b = g.node(&[a], json!({"saturation": 0.0}));
        g.at(b).enabled = false;
        g.node(&[b], json!({"contrast": 1.2}));
    });
    out
}
fn render(g: &Grade) -> Pic {
    let mut s = Setup::space(W, H, "rec709");
    s.clip.grade = Some(Arc::new(g.clone()));
    let (p, q) = s.build();
    let f = scene_frame(Scene::Portrait, W as usize, H as usize);
    render_at(&p, &q, Time::ZERO, &opts(W, H), &move |_: &Need| Some(f.clone()))
}
/// Values as they are go in and come out: `key`: the key of a node instead.
fn raw(g: &Grade, pic: &Pic, key: Option<Id>) -> Pic {
    let mut s = Setup::space(W, H, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    s.clip.grade = Some(Arc::new(g.clone()));
    let clip = s.clip.id;
    let (p, q) = s.build();
    let f = frame_rgba(pic);
    render_at(&p, &q, Time::ZERO, &RenderOpts { key: key.map(|n| (clip, n)), ..opts(W, H) }, &move |_: &Need| Some(f.clone()))
}
/// Colours that stay within the signal, whatever these tests do with them.
fn colours() -> Pic {
    Pic::from_fn(W as usize, H as usize, |_, _, x, y| {
        let (u, v) = (x as f32 / W as f32, y as f32 / H as f32);
        [0.25 + 0.4 * u, 0.3 + 0.3 * v, 0.3 + 0.25 * (1.0 - u) * v, 1.0]
    })
}
fn of(f: impl Fn(&mut Graph)) -> Grade {
    let mut g = Graph::new();
    f(&mut g);
    g.g
}
fn same(a: &Pic, b: &Pic, tol: f32, what: &str) {
    let d = max_diff(a, b) as f32;
    assert!(d <= tol, "{what}: {d} apart");
}
/// What a graph means, without a stored picture: nodes in a row are one after the other, mixers mix, a key is how much of a node there is.
#[test]
fn graphs_mean_what_they_say() {
    let c = colours();
    let (a, b, d) = (json!({"exposure": 0.25, "contrast": 1.15}), json!({"saturation": 1.4}), json!({"gamma": [0.95, 1.0, 1.08, 1.0]}));
    let one = |v: &Value, pic: &Pic| raw(&of(|g| drop(g.node(&[0], v.clone()))), pic, None);
    // in a row
    let row = raw(
        &of(|g| {
            let x = g.node(&[0], a.clone());
            let y = g.node(&[x], b.clone());
            g.node(&[y], d.clone());
        }),
        &c,
        None,
    );
    let after = one(&d, &one(&b, &one(&a, &c)));
    same(&row, &after, 3e-3, "three nodes in a row and one after the other");
    let turned = one(&a, &one(&b, &one(&d, &c)));
    assert!(max_diff(&row, &turned) > 0.02, "the order is seen");
    // a node that is off, or that has a mix of nothing, is as if it was not there
    let without = raw(
        &of(|g| {
            let x = g.node(&[0], a.clone());
            g.node(&[x], d.clone());
        }),
        &c,
        None,
    );
    for off in [true, false] {
        let with = raw(
            &of(|g| {
                let x = g.node(&[0], a.clone());
                let y = g.node(&[x], if off { b.clone() } else { json!({"saturation": 1.4, "mix": 0.0}) });
                g.at(y).enabled = !off;
                g.node(&[y], d.clone());
            }),
            &c,
            None,
        );
        same(&with, &without, 1e-3, "a node without an effect");
    }
    // a part of a node: that far from its input to all of it (color-node-ops, node mix)
    for mix in [0.25f32, 0.5, 0.8] {
        let mut v = json!({"gain": [1.15, 0.9, 1.05, 1.0], "offset": [0.0, 0.0, 0.0, 0.03]});
        let whole = one(&v, &c);
        v["mix"] = json!(mix);
        let want = Pic { px: c.px.iter().zip(&whole.px).map(|(c, w)| std::array::from_fn(|k| c[k] + (w[k] - c[k]) * mix)).collect(), ..c.clone() };
        same(&one(&v, &c), &want, 2e-3, &format!("a mix of {mix}"));
        assert!(max_diff(&one(&v, &c), &whole) > 0.01);
    }
    // mixers: of two alike it is that one; the upper layer covers the lower one, half of it half
    let parallel = |x: &Value, y: &Value| {
        raw(
            &of(|g| {
                let p = g.node(&[0], x.clone());
                let q = g.node(&[0], y.clone());
                g.add(NodeType::Parallel, &[p, q], json!({}));
            }),
            &c,
            None,
        )
    };
    let mean = |x: &Pic, y: &Pic| Pic { px: x.px.iter().zip(&y.px).map(|(x, y)| std::array::from_fn(|k| (x[k] + y[k]) * 0.5)).collect(), ..x.clone() };
    same(&parallel(&a, &a), &one(&a, &c), 2e-3, "parallel, twice the same");
    same(&parallel(&a, &d), &mean(&one(&a, &c), &one(&d, &c)), 3e-3, "parallel is the mean");
    for (opacity, t) in [(1.0f32, 1.0f32), (0.5, 0.5), (0.0, 0.0)] {
        let l = raw(
            &of(|g| {
                let p = g.node(&[0], a.clone());
                let q = g.node(&[0], d.clone());
                g.add(NodeType::Layer, &[p, q], json!({"opacity": opacity}));
            }),
            &c,
            None,
        );
        let (x, y) = (one(&a, &c), one(&d, &c));
        let want = Pic { px: x.px.iter().zip(&y.px).map(|(x, y)| std::array::from_fn(|k| x[k] + (y[k] - x[k]) * t)).collect(), ..x.clone() };
        same(&l, &want, 3e-3, &format!("layer at {opacity}"));
    }
    // channels apart and together again
    let parts = raw(
        &of(|g| {
            let s = g.add(NodeType::Splitter, &[0], json!({}));
            let v: Vec<Id> = (0..3).map(|_| g.node(&[s], json!({}))).collect();
            g.add(NodeType::Combiner, &v, json!({}));
        }),
        &c,
        None,
    );
    same(&parts, &raw(&of(|g| drop(g.node(&[0], json!({})))), &c, None), 2e-3, "split and combined");
    let red = raw(
        &of(|g| {
            let s = g.add(NodeType::Splitter, &[0], json!({}));
            let r = g.node(&[s], json!({"offset": [0.0, 0.0, 0.0, 0.1]}));
            let v = [r, g.node(&[s], json!({})), g.node(&[s], json!({}))];
            g.add(NodeType::Combiner, &v, json!({}));
        }),
        &c,
        None,
    );
    let shifted = Pic { px: parts.px.iter().map(|p| [p[0] + 0.1, p[1], p[2], p[3]]).collect(), ..parts.clone() };
    same(&red, &shifted, 4e-3, "the first one is red");
    // a key, a window: so much of the node as they say
    let keyed = of(|g| {
        let k = g.node(&[0], json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.45, 1.0, 0.1, 0.0]}));
        let n = g.node(&[0], json!({"offset": [0.12, 0.0, -0.1, 0.0]}));
        g.at(n).key_in = k;
        g.g.output = n;
    });
    let k = raw(&keyed, &c, Some(keyed.nodes[0].id));
    let full = one(&json!({"offset": [0.12, 0.0, -0.1, 0.0]}), &c);
    let want = Pic { px: c.px.iter().zip(&full.px).zip(&k.px).map(|((c, f), k)| std::array::from_fn(|i| c[i] + (f[i] - c[i]) * k[0])).collect(), ..c.clone() };
    let share = k.px.iter().map(|p| p[0]).sum::<f32>() / k.px.len() as f32;
    assert!((0.1..0.9).contains(&share), "{share}");
    same(&raw(&keyed, &c, None), &want, 6e-3, "a key from another node");
    let windowed = of(|g| {
        let n = g.node(&[0], json!({"offset": [0.12, 0.0, -0.1, 0.0]}));
        g.window(n, [0.25, 0.35], [0.6, 0.45]);
    });
    let got = raw(&windowed, &c, None);
    let at = |p: &Pic, x: usize, y: usize| p.px[y * W as usize + x];
    let (cx, cy) = ((0.6 * W as f32) as usize, (0.45 * H as f32) as usize);
    for k in 0..3 {
        assert!((at(&got, cx, cy)[k] - at(&full, cx, cy)[k]).abs() < 3e-3, "in the middle of the window it is whole");
        assert!((at(&got, 4, 100)[k] - at(&c, 4, 100)[k]).abs() < 2e-3, "far outside there is nothing of it");
    }
}
#[test]
fn node_graphs_look_as_they_did() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let mut sheet = Sheet::new(4, 384, 216);
    let mut seen: Vec<(&str, Pic)> = vec![];
    for (name, g) in graphs() {
        let pic = render(&g);
        assert!(pic.finite(), "{name}");
        // the same twice: what is stored does not depend on the run
        assert_eq!(max_diff(&pic, &render(&g)), 0.0, "{name}");
        let file = std::path::Path::new(DIR).join(format!("nodes-{name}.png"));
        if bless {
            let i = pn_media::Image { w: W, h: H, px: pic.px.iter().map(|c| [c[0], c[1], c[2], 1.0]).collect(), color_space: "srgb".into() };
            pn_media::save_image(&file, &i, pn_media::ImageFormat::Png16, 1.0).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        let clipped = Pic { px: pic.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..pic.clone() };
        let d = max_diff(&clipped, &want);
        assert!(d <= 1.0 / 1023.0, "{name}: {d} is more than a 10 bit code");
        // every graph is a picture of its own
        for (other, o) in &seen {
            assert!(psnr(&pic, o) < 45.0, "{name} looks like {other}");
        }
        sheet.add(name, &pic);
        seen.push((name, pic));
    }
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("node_graphs").display());
    }
}
