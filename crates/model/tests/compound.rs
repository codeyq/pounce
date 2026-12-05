//! color-compound-stack: nodes made one compound node and put back are the same graph to the renderer and the same grade after; edits of wires stay in
//! the graph they are made in; layers lie over the first graph in the order of their list.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::compound::{self as cn, flat};
use pn_model::edit::*;
use pn_model::*;

struct T {
    r: Rig,
    v: Id,
}
impl T {
    fn new() -> T {
        let mut r = Rig::new(R24);
        let (v, _) = r.put(0, 0, 100);
        T { r, v }
    }
    fn g(&self) -> Grade {
        Grade::clone(self.r.c(self.v).grade.as_ref().unwrap())
    }
    fn add(&mut self, after: Id, parallel: bool, layer: bool) -> Id {
        add_node(&mut self.r.p, self.r.s, self.v, NodeType::Corrector, after, parallel, layer).unwrap()
    }
    fn first(&mut self) -> Id {
        mutate_grade(&mut self.r.p, self.r.s, self.v, |g| Ok(g.output)).unwrap()
    }
    fn compound(&mut self, nodes: &[Id]) -> Result<cn::Made> {
        let r = cn::make_compound(&mut self.r.p, self.r.s, self.v, nodes, "");
        self.r.ok();
        r
    }
    fn decompose(&mut self, c: Id) -> Vec<Id> {
        let r = cn::decompose(&mut self.r.p, self.r.s, self.v, c).unwrap();
        self.r.ok();
        r
    }
}
/// A graph of correctors and mixers made by hand, with keys between some of them.
fn random_graph(t: &mut T, seed: u64) {
    let mut s = seed;
    let mut next = |n: u64| {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 33) % n
    };
    let a = t.first();
    let mut ids = vec![a];
    for _ in 0..(4 + next(7)) {
        let after = ids[next(ids.len() as u64) as usize];
        let how = next(5);
        ids.push(t.add(after, how == 3, how == 4));
    }
    for _ in 0..next(3) {
        let (from, to) = (ids[next(ids.len() as u64) as usize], ids[next(ids.len() as u64) as usize]);
        // (what would close a circle is refused, and nothing is changed)
        let _ = connect_node(&mut t.r.p, t.r.s, t.v, from, to, 0, true);
    }
    t.r.ok();
}

#[test]
fn a_compound_node_is_the_same_graph_and_decomposed_the_same_grade() {
    let (mut made, mut refused) = (0, 0);
    for seed in 1..160u64 {
        let mut t = T::new();
        random_graph(&mut t, seed);
        let was = t.g();
        let order = topo_order(&was).unwrap();
        // nodes next to each other in processing order, and some of them
        let mut s = seed * 7919;
        for k in 0..6 {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let a = (s >> 40) as usize % order.len();
            let n = 1 + (s >> 20) as usize % (order.len() - a);
            let pick: Vec<Id> = order[a..a + n].iter().copied().filter(|_| k < 3 || (s >> (k * 3)) & 1 == 1).collect();
            if pick.is_empty() {
                continue;
            }
            let Ok(m) = t.compound(&pick) else {
                refused += 1;
                assert_eq!(t.g(), was, "a refusal changes nothing");
                continue;
            };
            made += 1;
            let g = t.g();
            assert_eq!(g.nodes.iter().filter(|n| n.inside == m.node).count(), pick.len());
            assert_eq!(*flat(&g), was, "seed {seed}: {pick:?} is the same graph to the renderer");
            // a compound node in a compound node
            let outer: Vec<Id> = order.iter().copied().filter(|i| !pick.contains(i)).take(2).chain([m.node]).collect();
            if let Ok(o) = t.compound(&outer) {
                assert_eq!(*flat(&t.g()), was, "seed {seed}: two deep");
                t.decompose(o.node);
            }
            assert_eq!(t.decompose(m.node).len(), pick.len());
            assert_eq!(t.g(), was, "seed {seed}: {pick:?} decomposed is the grade it was");
        }
    }
    println!("{made} made, {refused} refused");
    assert!(made > 150 && refused > 100, "{made} made, {refused} refused");
}

#[test]
fn what_cannot_be_one_node_is_said() {
    let mut t = T::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, true, false);
    let mixer = t.g().output;
    let d = t.add(mixer, false, false);
    let was = t.g();
    let e = |r: Result<cn::Made>| r.unwrap_err().to_string();
    // b and c both read a, and both are read by the mixer: two pictures come out
    assert!(e(t.compound(&[b, c])).contains("gives one picture"), "{}", e(t.compound(&[b, c])));
    // d reads the mixer, the mixer reads b and c, which read a: d and b read two things from outside
    assert!(e(t.compound(&[b, d])).contains("one picture"));
    assert!(t.compound(&[b, c, mixer]).is_ok());
    t.r.p = {
        let mut p = t.r.p.clone();
        let g = Grade::clone(&was);
        p.clip_mut(t.r.s, t.v).unwrap().grade = Some(std::sync::Arc::new(g));
        p
    };
    connect_node(&mut t.r.p, t.r.s, t.v, a, d, 0, true).unwrap();
    assert!(e(t.compound(&[d])).contains("takes its key from node"));
    assert!(e(t.compound(&[a])).contains("takes its key from node"), "a key read outside does not leave");
    assert!(e(t.compound(&[999_999])).contains("no node"));
    assert!(cn::decompose(&mut t.r.p, t.r.s, t.v, a).unwrap_err().to_string().contains("no compound node"));
}

#[test]
fn edits_of_wires_stay_in_their_graph() {
    let mut t = T::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, false, false);
    let m = t.compound(&[b, c]).unwrap();
    // a node after what goes into the compound node: inside it, before b
    let x = add_node_in(&mut t.r.p, t.r.s, t.v, GraphOf::In(m.node), NodeType::Corrector, 0, false, false).unwrap();
    t.r.ok();
    let g = t.g();
    assert_eq!(
        (g.node(x).unwrap().inside, g.node(x).unwrap().inputs.clone(), g.node(b).unwrap().inputs.clone()),
        (m.node, vec![0], vec![x])
    );
    assert_eq!(g.node(m.node).unwrap().inputs, vec![a], "outside nothing changed");
    // the first graph: after its source, before a; what is inside is not touched
    let y = add_node(&mut t.r.p, t.r.s, t.v, NodeType::Corrector, 0, false, false).unwrap();
    let g = t.g();
    assert_eq!((g.node(a).unwrap().inputs.clone(), g.node(x).unwrap().inputs.clone()), (vec![y], vec![0]));
    // no wire across the edge
    let across = connect_node(&mut t.r.p, t.r.s, t.v, a, c, 0, false).unwrap_err().to_string();
    assert!(across.contains("of one graph"), "{across}");
    // in front of the first node inside it, and a copy at a place: inside it too
    let f = add_free_node(&mut t.r.p, t.r.s, t.v, GraphOf::Node(x), NodeType::Corrector, 0, [0.0, 0.0]).unwrap();
    let g = t.g();
    assert_eq!((g.node(f).unwrap().inside, g.node(f).unwrap().inputs.clone()), (m.node, vec![0]));
    let copy = paste_nodes_in(&mut t.r.p, t.r.s, t.v, GraphOf::Node(x), &[g.node(x).unwrap().clone()], &[[500.0, 500.0]], None).unwrap();
    assert_eq!(t.g().node(copy[0]).unwrap().inside, m.node);
    remove_node(&mut t.r.p, t.r.s, t.v, f).unwrap();
    remove_node(&mut t.r.p, t.r.s, t.v, copy[0]).unwrap();
    t.r.ok();
    // the output of the inner graph
    connect_node(&mut t.r.p, t.r.s, t.v, b, 0, 0, false).unwrap();
    assert_eq!(t.g().node(m.node).unwrap().output, b);
    // off, it is what goes into it
    let f = |t: &T| flat(&t.g()).into_owned();
    mutate_grade(&mut t.r.p, t.r.s, t.v, |g| Ok(g.set_enabled(m.node, false))).unwrap();
    assert_eq!(f(&t).output, a);
    mutate_grade(&mut t.r.p, t.r.s, t.v, |g| Ok(g.set_enabled(m.node, true))).unwrap();
    assert_eq!(f(&t).output, b);
    // copied with what is inside it
    let g = t.g();
    let copied: Vec<Node> = cn::with_insides(&g, &[m.node]).unwrap().iter().map(|i| g.node(*i).unwrap().clone()).collect();
    let new = paste_nodes(&mut t.r.p, t.r.s, t.v, &copied, &[], Some(m.node)).unwrap();
    t.r.ok();
    let g = t.g();
    let copy = g.node(new[0]).unwrap();
    assert_eq!(
        (copy.kind, copy.inputs.clone(), g.nodes.iter().filter(|n| n.inside == copy.id).count()),
        (NodeType::Compound, vec![m.node], 3)
    );
    assert_eq!(g.node(copy.output).unwrap().inside, copy.id);
    // removed with what is inside it
    remove_node(&mut t.r.p, t.r.s, t.v, m.node).unwrap();
    t.r.ok();
    assert!(t.g().nodes.iter().all(|n| ![b, c, x, m.node].contains(&n.id)));
}

#[test]
fn layers_go_on_from_what_is_below_them_in_their_order() {
    let mut t = T::new();
    let a = t.first();
    let of = GraphOf::Node(a);
    let (l2, x2) = cn::add_layer(&mut t.r.p, t.r.s, t.v, of, None).unwrap();
    let (l3, x3) = cn::add_layer(&mut t.r.p, t.r.s, t.v, of, None).unwrap();
    t.r.ok();
    // one after the other: the nodes from the source to the output
    let line = |g: &Grade| {
        let f = flat(g);
        let (mut v, mut at) = (vec![], f.output);
        while let Some(n) = f.node(at) {
            v.push(n.id);
            at = n.inputs[0];
        }
        v.reverse();
        v
    };
    assert_eq!(line(&t.g()), [a, x2, x3], "the first graph, then the layers from below");
    cn::move_layer(&mut t.r.p, t.r.s, t.v, l3, 2).unwrap();
    assert_eq!(line(&t.g()), [a, x3, x2]);
    cn::move_layer(&mut t.r.p, t.r.s, t.v, l3, 3).unwrap();
    // with an opacity (a blend, a key of several nodes) it lies over what is below, by a layer mixer of its id
    mutate_grade(&mut t.r.p, t.r.s, t.v, |g| g.node_mut(l3).unwrap().params.set_f(schemas::layer(), "opacity", 0.5)).unwrap();
    let f = flat(&t.g()).into_owned();
    let top = f.node(f.output).unwrap();
    assert_eq!((top.id, top.kind, top.inputs.clone(), f.node(x3).unwrap().inputs.clone()), (l3, NodeType::Layer, vec![x2, x3], vec![x2]));
    mutate_grade(&mut t.r.p, t.r.s, t.v, |g| Ok(g.node_mut(l3).unwrap().params.reset("opacity"))).unwrap();
    // it takes the source instead
    mutate_grade(&mut t.r.p, t.r.s, t.v, |g| cn::set_source(g, l3, true)).unwrap();
    t.r.ok();
    assert_eq!(line(&t.g()), [x3], "a layer of the source covers all of it");
    assert!(mutate_grade(&mut t.r.p, t.r.s, t.v, |g| cn::set_source(g, a, true)).unwrap_err().to_string().contains("is no layer"));
    mutate_grade(&mut t.r.p, t.r.s, t.v, |g| cn::set_source(g, l3, false)).unwrap();
    assert_eq!(line(&t.g()), [a, x2, x3]);
    // a node in a layer, after its source
    let y = add_node_in(&mut t.r.p, t.r.s, t.v, GraphOf::In(l2), NodeType::Corrector, 0, false, false).unwrap();
    assert_eq!(t.g().node(x2).unwrap().inputs, vec![y]);
    assert_eq!(t.g().node(a).unwrap().inputs, vec![0], "the first graph is not touched");
    // off: as if it were not there
    mutate_grade(&mut t.r.p, t.r.s, t.v, |g| Ok(g.set_enabled(l3, false))).unwrap();
    assert_eq!(line(&t.g()), [a, y, x2]);
    let e = |r: Result<()>| r.unwrap_err().to_string();
    assert!(e(cn::move_layer(&mut t.r.p, t.r.s, t.v, l3, 1)).contains("first graph stays below"));
    assert!(e(cn::move_layer(&mut t.r.p, t.r.s, t.v, a, 2)).contains("no layer"));
    assert!(cn::decompose(&mut t.r.p, t.r.s, t.v, l2).unwrap_err().to_string().contains("is a layer"));
    assert!(cn::make_compound(&mut t.r.p, t.r.s, t.v, &[l2], "").unwrap_err().to_string().contains("is a layer"));
    assert!(e(connect_node(&mut t.r.p, t.r.s, t.v, x2, a, 0, false)).contains("of one graph"));
    for _ in 0..5 {
        cn::add_layer(&mut t.r.p, t.r.s, t.v, of, None).unwrap();
    }
    assert_eq!(t.g().layers.len(), 7);
    let more = cn::add_layer(&mut t.r.p, t.r.s, t.v, of, None).unwrap_err().to_string();
    assert!(more.contains("at most 8 graphs"), "{more}");
    // removed with its graph
    remove_node(&mut t.r.p, t.r.s, t.v, l2).unwrap();
    t.r.ok();
    let g = t.g();
    assert!(!g.layers.contains(&l2) && g.node(x2).is_none() && g.node(y).is_none());
    // the picture of a node has nothing over it, and what is below it
    let q = at_node(&t.r.p, t.r.s, t.v, x3).unwrap();
    let g = q.seq(t.r.s).unwrap().clip(t.v).unwrap().grade.clone().unwrap();
    assert!(g.layers.is_empty() && g.output == x3, "{g:?}");
    assert_eq!(line(&g), [a, x3]);
}

/// What stands inside a compound node or a layer that is off is off.
#[test]
fn what_stands_in_something_that_is_off_is_off() {
    let mut t = T::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, false, false);
    let inner = t.compound(&[b]).unwrap().node;
    let outer = t.compound(&[inner, c]).unwrap().node;
    let (l, x) = cn::add_layer(&mut t.r.p, t.r.s, t.v, GraphOf::Node(a), None).unwrap();
    let on = |t: &T| {
        let g = t.g();
        let mut v: Vec<Id> = cn::on(&g).filter(|n| n.kind == NodeType::Corrector).map(|n| n.id).collect();
        v.sort();
        v
    };
    assert_eq!(on(&t), [a, b, c, x]);
    for (off, want) in [(inner, vec![a, c, x]), (outer, vec![a, x]), (l, vec![a, b, c]), (b, vec![a, c, x])] {
        mutate_grade(&mut t.r.p, t.r.s, t.v, |g| Ok(g.node_mut(off).unwrap().enabled = false)).unwrap();
        assert_eq!(on(&t), want, "{off} is off");
        mutate_grade(&mut t.r.p, t.r.s, t.v, |g| Ok(g.node_mut(off).unwrap().enabled = true)).unwrap();
    }
}
/// What every frame pays for a grade without compound nodes and layers: the renderer asks `is_flat` of the grade of each clip it draws
/// (`pn_render::groups::grade_of`) and of the timeline, and takes the grade as it is.
#[test]
#[ignore]
fn a_flat_grade_costs_a_look_at_its_kinds() {
    let mut t = T::new();
    let a = t.first();
    let mut at = a;
    for _ in 0..7 {
        at = t.add(at, false, false);
    }
    let g = std::sync::Arc::new(t.g());
    let n = 10_000_000;
    let s = std::time::Instant::now();
    let mut yes = 0;
    for _ in 0..n {
        yes += std::hint::black_box(&g).is_flat() as usize;
    }
    let each = s.elapsed().as_nanos() as f64 / n as f64;
    assert!(matches!(flat(&g), std::borrow::Cow::Borrowed(_)));
    println!("is_flat of {} nodes: {each:.2} ns ({yes})", g.nodes.len());
}
