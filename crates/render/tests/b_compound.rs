//! color-compound-stack (GF): nodes that are made a compound node, and put back, render as they did, bit for bit; layers lie over the first graph in the
//! order of their list, each going on from what is below it where its key is.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::edit::{self as ed, compound as cn};
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const W: usize = 64;
const H: usize = 48;
fn picture() -> Pic {
    let mut p = Pic::new(W, H);
    for y in 0..H {
        for x in 0..W {
            p.px[y * W + x] = [x as f32 / W as f32, y as f32 / H as f32, 0.2 + 0.6 * ((x * 3 + y * 5) % 11) as f32 / 11.0, 1.0];
        }
    }
    p
}
struct Graded {
    p: Project,
    seq: Id,
    clip: Id,
}
impl Graded {
    fn new() -> Graded {
        let (p, q) = Setup::new(W as u32, H as u32).build();
        let clip = q.video[0].clips[0].id;
        Graded { p: Project::clone(&p), seq: q.id, clip }
    }
    fn render(&self) -> Vec<[f32; 4]> {
        let p = Arc::new(self.p.clone());
        let q = p.seq(self.seq).unwrap().clone();
        let f = frame_rgba(&picture());
        let plan = Plan::build(&p, &q, Time::ZERO, &opts(W as u32, H as u32));
        render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0.px
    }
    fn grade(&self) -> Grade {
        Grade::clone(self.p.seq(self.seq).unwrap().clip(self.clip).unwrap().grade.as_ref().unwrap())
    }
    fn node(&mut self, n: Id, f: impl FnOnce(&mut Node)) {
        ed::mutate_grade(&mut self.p, self.seq, self.clip, |g| {
            f(g.node_mut(n).unwrap());
            Ok(())
        })
        .unwrap();
    }
    fn add(&mut self, after: Id, parallel: bool) -> Id {
        ed::add_node(&mut self.p, self.seq, self.clip, NodeType::Corrector, after, parallel, false).unwrap()
    }
    fn first(&mut self) -> Id {
        ed::mutate_grade(&mut self.p, self.seq, self.clip, |g| Ok(g.output)).unwrap()
    }
    fn ok(&self) {
        let e = pn_model::validate::validate(&self.p);
        assert!(e.is_empty(), "{e:?}");
    }
}
fn set(n: &mut Node, id: &str, v: [f32; 4]) {
    let s = n.schema();
    n.params.set(s, id, v, None).unwrap()
}
/// A window of hard edges: a circle round (x, y) of that size.
fn window(n: &mut Node, id: Id, x: f32, y: f32, w: f32, h: f32) {
    let mut win = Window { id, kind: WindowType::Circle, ..Default::default() };
    let s = schemas::window();
    for (k, v) in [("center", [x, y, 0.0, 0.0]), ("size", [w, h, 0.0, 0.0]), ("softness", [0.0; 4])] {
        win.params.set(s, k, v, None).unwrap()
    }
    n.windows.push(win)
}

#[test]
fn a_compound_node_renders_as_its_nodes_did_and_decomposed_too() {
    let mut t = Graded::new();
    // a: exposure; b and c side by side (b in a window and with the key of c as well, c turned), joined; d: contrast
    let a = t.first();
    let b = t.add(a, false);
    let c = t.add(b, true);
    let d = {
        let mixer = t.grade().output;
        t.add(mixer, false)
    };
    let mixer = t.grade().node(d).unwrap().inputs[0];
    let w = t.p.new_id();
    t.p.new_id();
    t.node(a, |n| set(n, "exposure", [0.4, 0.0, 0.0, 0.0]));
    t.node(b, |n| {
        set(n, "saturation", [1.8, 0.0, 0.0, 0.0]);
        set(n, "gain", [1.3, 0.9, 0.8, 1.0]);
        window(n, w, 0.4, 0.5, 0.5, 0.6)
    });
    t.node(c, |n| set(n, "hue", [40.0, 0.0, 0.0, 0.0]));
    t.node(d, |n| set(n, "contrast", [1.4, 0.0, 0.0, 0.0]));
    t.node(c, |n| window(n, w + 1, 0.6, 0.4, 0.5, 0.5));
    ed::connect_node(&mut t.p, t.seq, t.clip, c, b, 0, true).unwrap();
    t.ok();
    let (was, base) = (t.grade(), t.render());
    let changed = |x: &[[f32; 4]]| x.iter().zip(&picture().px).filter(|(a, b)| a != b).count();
    assert!(changed(&base) > W * H / 2, "the grade does something");
    // the branches and their mixer; the last node; all of it; one inside another
    for nodes in [vec![b, c, mixer], vec![d], vec![a, b, c, mixer]] {
        let m = cn::make_compound(&mut t.p, t.seq, t.clip, &nodes, "").unwrap();
        t.ok();
        assert_eq!(t.render(), base, "{nodes:?} as a compound node");
        assert_ne!(t.grade(), was);
        cn::decompose(&mut t.p, t.seq, t.clip, m.node).unwrap();
        assert_eq!((t.grade(), t.render()), (was.clone(), base.clone()), "{nodes:?} put back");
    }
    // the key of b comes from c: a compound node of b alone cannot take it
    assert!(cn::make_compound(&mut t.p, t.seq, t.clip, &[b], "").is_err());
    let inner = cn::make_compound(&mut t.p, t.seq, t.clip, &[b, c, mixer], "").unwrap();
    let outer = cn::make_compound(&mut t.p, t.seq, t.clip, &[inner.node, d], "").unwrap();
    t.ok();
    assert_eq!(t.render(), base, "two deep");
    // off, it is what goes into it: as if it were removed
    t.node(outer.node, |n| n.enabled = false);
    let off = t.render();
    let mut gone = Graded { p: t.p.clone(), ..Graded::new() };
    (gone.seq, gone.clip) = (t.seq, t.clip);
    ed::remove_node(&mut gone.p, gone.seq, gone.clip, outer.node).unwrap();
    assert_eq!(off, gone.render());
    assert_ne!(off, base);
    t.node(outer.node, |n| n.enabled = true);
    cn::decompose(&mut t.p, t.seq, t.clip, outer.node).unwrap();
    cn::decompose(&mut t.p, t.seq, t.clip, inner.node).unwrap();
    assert_eq!((t.grade(), t.render()), (was, base));
}

fn off_by(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |c| (a[c] - b[c]).abs())).fold(0.0, f32::max)
}

#[test]
fn layers_work_one_after_the_other_in_their_order() {
    let mut t = Graded::new();
    let a = t.first();
    t.node(a, |n| set(n, "exposure", [0.3, 0.0, 0.0, 0.0]));
    let first = t.render();
    let of = ed::GraphOf::Node(a);
    // two layers that do nothing yet: the picture stays, bit for bit
    let (l2, x2) = cn::add_layer(&mut t.p, t.seq, t.clip, of, None).unwrap();
    let (l3, x3) = cn::add_layer(&mut t.p, t.seq, t.clip, of, None).unwrap();
    assert_eq!(t.render(), first, "layers that do nothing");
    // each a corrector in a window: twice as much red on the left, a turn of the hue on the right, over each other in the middle
    let (w2, w3) = (t.p.new_id(), t.p.new_id());
    t.node(x2, |n| {
        set(n, "gain", [2.0, 0.5, 0.5, 1.0]);
        window(n, w2, 0.35, 0.5, 0.4, 0.7)
    });
    t.node(x3, |n| {
        set(n, "hue", [90.0, 0.0, 0.0, 0.0]);
        window(n, w3, 0.65, 0.5, 0.4, 0.7)
    });
    t.ok();
    let both = t.render();
    // by hand: the same nodes one behind the other, in this order or the other one
    let hand = |t: &Graded, order: [Id; 2]| {
        let g = t.grade();
        let one = |id: Id, from: Id| Node { inside: 0, inputs: vec![from], ..g.node(id).unwrap().clone() };
        let by = Grade { nodes: vec![one(a, 0), one(order[0], a), one(order[1], order[0])], output: order[1], ..Default::default() };
        let mut h = Graded { p: t.p.clone(), seq: t.seq, clip: t.clip };
        h.p.clip_mut(t.seq, t.clip).unwrap().grade = Some(Arc::new(by));
        h.render()
    };
    assert_eq!(both, hand(&t, [x2, x3]), "one after the other");
    cn::move_layer(&mut t.p, t.seq, t.clip, l3, 2).unwrap();
    t.ok();
    let swapped = t.render();
    assert_eq!(swapped, hand(&t, [x3, x2]), "the other order");
    assert!(off_by(&swapped, &both) > 0.05, "the order is seen where they are over each other");
    cn::move_layer(&mut t.p, t.seq, t.clip, l3, 3).unwrap();
    // a soft edge counts once, also where a layer has more nodes than the one with the key and lies over what is below by its mixer
    t.node(x2, |n| {
        let s = schemas::window();
        n.windows[0].params.set(s, "softness", [0.4, 0.0, 0.0, 0.0], None).unwrap()
    });
    let soft = t.render();
    let y = ed::add_node_in(&mut t.p, t.seq, t.clip, ed::GraphOf::In(l2), NodeType::Corrector, 0, false, false).unwrap();
    assert_eq!(t.grade().node(x2).unwrap().inputs, [y], "in front of it");
    assert!(cn::flat(&t.grade()).node(l2).is_some(), "by its mixer");
    let d = off_by(&t.render(), &soft);
    assert!(d < 2e-3, "a soft edge counts twice: {d}");
    // half of it
    t.node(l2, |n| set(n, "opacity", [0.0; 4]));
    let none = t.render();
    t.node(l2, |n| set(n, "opacity", [0.5, 0.0, 0.0, 0.0]));
    let half = t.render();
    t.node(l2, |n| n.enabled = false);
    assert_eq!(none, t.render(), "at no opacity, what is below");
    assert!(off_by(&half, &none) > 0.02 && off_by(&half, &soft) > 0.02);
    // the source instead: what is below is seen where the key is not
    t.node(l2, |n| {
        n.enabled = true;
        n.params.reset("opacity")
    });
    ed::mutate_grade(&mut t.p, t.seq, t.clip, |g| cn::set_source(g, l2, true)).unwrap();
    t.node(l3, |n| n.enabled = false);
    t.ok();
    let over = t.render();
    t.node(a, |n| n.enabled = false);
    let bare = t.render();
    let at = |x: usize, y: usize| y * W + x;
    let (inside, corner) = (at(22, 24), at(1, 1));
    assert_eq!(over[corner], first[corner], "where no key is, the first graph");
    assert!(
        (0..3).all(|c| (over[inside][c] - bare[inside][c]).abs() < 1e-4),
        "the first graph is not in it: {:?} {:?}",
        over[inside],
        bare[inside]
    );
    assert_ne!(over[corner], bare[corner]);
}
