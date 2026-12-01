//! Grade graphs.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

struct G { g: Rig, v: Id, a: Id }
impl G {
    fn new() -> G { let mut g = Rig::new(R24); let (v, a) = g.put(0, 0, 100); G { g, v, a } }
    fn grade(&self) -> Grade { Grade::clone(self.g.c(self.v).grade.as_ref().unwrap()) }
    fn add(&mut self, after: Id, parallel: bool, layer: bool) -> Id { add_node(&mut self.g.p, self.g.s, self.v, NodeType::Corrector, after, parallel, layer).unwrap() }
    fn del(&mut self, n: Id) { remove_node(&mut self.g.p, self.g.s, self.v, n).unwrap(); self.g.ok() }
    fn first(&mut self) -> Id { mutate_grade(&mut self.g.p, self.g.s, self.v, |g| Ok(g.output)).unwrap() }
    /// The graph as an expression, mixers as P(..) / L(..).
    fn show(&self) -> String {
        let g = self.grade();
        assert!(topo_order(&g).is_some());
        fn f(g: &Grade, id: Id, names: &[Id]) -> String {
            let Some(n) = g.node(id) else { return "s".into() };
            let i: Vec<String> = n.inputs.iter().map(|i| f(g, *i, names)).collect();
            match n.kind { NodeType::Parallel => format!("P({})", i.join(",")), NodeType::Layer => format!("L({})", i.join(",")), _ => format!("{}{}", i.join("+"), (b'a' + names.iter().position(|x| *x == id).unwrap() as u8) as char) }
        }
        let mut names: Vec<Id> = g.nodes.iter().filter(|n| !matches!(n.kind, NodeType::Parallel | NodeType::Layer)).map(|n| n.id).collect();
        names.sort();
        f(&g, g.output, &names)
    }
}
#[test]
fn serial_nodes() {
    let mut t = G::new();
    let a = t.first();
    assert_eq!(t.show(), "sa");
    let b = t.add(a, false, false);
    t.add(a, false, false);
    assert_eq!(t.show(), "sacb");
    t.add(0, false, false);
    assert_eq!(t.show(), "sdacb");
    t.del(b);
    assert_eq!(t.show(), "scab");
    let g = t.grade();
    assert_eq!(topo_order(&g).unwrap().len(), 3);
    assert!(g.nodes.iter().all(|n| g.nodes.iter().filter(|m| m.pos == n.pos).count() == 1), "no two nodes on one spot");
    assert!(add_node(&mut t.g.p, t.g.s, t.v, NodeType::Fx, 999_999, false, false).is_err() && add_node(&mut t.g.p, t.g.s, t.v, NodeType::Fx, a, true, true).is_err() && add_node(&mut t.g.p, t.g.s, t.a + 999, NodeType::Fx, 0, false, false).is_err());
}
#[test]
fn parallel_and_layer_nodes() {
    let mut t = G::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, true, false);
    assert_eq!(t.show(), "P(sab,sac)", "the new branch reads what b reads");
    let d = t.add(c, true, false);
    assert_eq!(t.show(), "P(sab,sac,sad)", "extends the mixer");
    let mixer = t.grade().output;
    t.add(mixer, true, false);
    assert_eq!(t.show(), "P(sab,sac,sad,sae)");
    t.add(mixer, false, false);
    assert_eq!(t.show(), "P(sab,sac,sad,sae)f");
    t.add(c, false, false);
    assert_eq!(t.show(), "P(sab,sacg,sad,sae)f", "a node inside a branch");
    let l = t.add(mixer, false, true);
    assert_eq!(t.show(), "L(P(sab,sacg,sad,sae),sah)f");
    t.del(l);
    assert_eq!(t.show(), "P(sab,sacg,sad,sae)f", "a mixer with one input disappears");
    t.del(c);
    assert_eq!(t.show(), "P(sab,saf,sac,sad)e", "removing inside a longer branch reconnects it");
    for n in [b, d] { t.del(n) }
    let ids: Vec<Id> = t.grade().nodes.iter().map(|n| n.id).collect();
    assert_eq!(t.show(), "P(sad,sab)c");
    t.del(ids[ids.len() - 1]);
    assert_eq!(topo_order(&t.grade()).unwrap().len(), t.grade().nodes.len());
    let mut t = G::new();
    t.first();
    t.add(0, true, false);
    assert_eq!(t.show(), "P(s,sb)a", "parallel to the source");
}
#[test]
fn connecting_rejects_cycles() {
    let mut t = G::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, true, false);
    let m = t.grade().output;
    let (s, v) = (t.g.s, t.v);
    let before = t.grade();
    for (from, to, i, key) in [(b, a, 0, false), (m, a, 0, false), (a, a, 0, false), (m, c, 0, true), (a, b, 1, false), (a, m, 9, false), (a, 77, 0, false), (77, a, 0, false), (a, 0, 0, true)] {
        assert!(connect_node(&mut t.g.p, s, v, from, to, i, key).is_err(), "{from}->{to}");
        assert!(before == t.grade());
    }
    connect_node(&mut t.g.p, s, v, a, m, 2, false).unwrap();
    assert_eq!(t.show(), "P(sab,sac,sa)");
    connect_node(&mut t.g.p, s, v, c, b, 0, true).unwrap();
    assert_eq!(t.grade().node(b).unwrap().key_in, c);
    connect_node(&mut t.g.p, s, v, 0, b, 0, true).unwrap();
    connect_node(&mut t.g.p, s, v, b, 0, 0, false).unwrap();
    assert_eq!(t.show(), "sab");
    connect_node(&mut t.g.p, s, v, 0, 0, 0, false).unwrap();
    assert_eq!(t.show(), "s");
    t.g.ok();
}
/// A node that is taken off its wires and put onto the one it was on is where it was, in every graph; off its wires it changes nothing that is seen.
#[test]
fn extract_and_insert_are_the_identity() {
    let mut n = 3u64;
    let mut int = |k: usize| {
        n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (n >> 33) as usize % k
    };
    let (mut single, mut branch) = (0, 0);
    for _ in 0..120 {
        let mut t = G::new();
        t.first();
        for _ in 0..2 + int(6) {
            let g = t.grade();
            let after = [0].into_iter().chain(g.nodes.iter().map(|n| n.id)).nth(int(g.nodes.len() + 1)).unwrap();
            let how = int(4);
            let _ = add_node(&mut t.g.p, t.g.s, t.v, NodeType::Corrector, after, how == 1, how == 2);
        }
        let (s, v) = (t.g.s, t.v);
        let before = t.grade();
        for node in before.nodes.iter().filter(|n| n.kind == NodeType::Corrector) {
            let readers: Vec<(Id, usize)> = before.nodes.iter().flat_map(|x| x.inputs.iter().enumerate().filter(|i| *i.1 == node.id).map(|i| (x.id, i.0))).collect();
            let wires = readers.len() + (before.output == node.id) as usize;
            extract_nodes(&mut t.g.p, s, v, &[node.id]).unwrap();
            let free = t.grade();
            assert!(topo_order(&free).is_some() && free.node(node.id) == Some(node), "it keeps all it has");
            assert!(free.output != node.id && free.nodes.iter().all(|x| !x.inputs.contains(&node.id)), "nothing reads it");
            // what it read goes where it went
            for (r, i) in &readers {
                assert_eq!(free.node(*r).unwrap().inputs[*i], node.inputs[0]);
            }
            if wires == 1 {
                let (to, i) = readers.first().copied().unwrap_or((0, 0));
                insert_node(&mut t.g.p, s, v, node.id, node.inputs[0], to, i).unwrap();
                assert!(t.grade() == before, "back where it was");
                single += 1;
                branch += before.node(to).is_some_and(|x| matches!(x.kind, NodeType::Parallel | NodeType::Layer)) as usize;
            } else {
                for (r, i) in &readers {
                    connect_node(&mut t.g.p, s, v, node.id, *r, *i, false).unwrap();
                }
                if before.output == node.id {
                    connect_node(&mut t.g.p, s, v, node.id, 0, 0, false).unwrap();
                }
                assert!(t.grade() == before);
            }
        }
    }
    assert!(single > 150 && branch > 40, "{single} {branch}");
    // several at once, and back in their order
    let mut t = G::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, false, false);
    let (s, v, before) = (t.g.s, t.v, t.grade());
    extract_nodes(&mut t.g.p, s, v, &[a, b]).unwrap();
    assert_eq!(t.show(), "sc");
    insert_node(&mut t.g.p, s, v, a, 0, c, 0).unwrap();
    insert_node(&mut t.g.p, s, v, b, a, c, 0).unwrap();
    assert!(t.grade() == before);
    // what joins branches stays
    let m = { let x = t.add(b, true, false); t.grade().nodes.iter().find(|n| n.kind == NodeType::Parallel && n.inputs.contains(&x)).unwrap().id };
    let before = t.g.p.clone();
    assert!(extract_nodes(&mut t.g.p, s, v, &[m]).unwrap_err().to_string().contains("remove it") && t.g.p == before);
    assert!(extract_nodes(&mut t.g.p, s, v, &[99_999]).is_err() && extract_nodes(&mut t.g.p, s, v, &[]).is_err() && t.g.p == before);
}
#[test]
fn nodes_change_places() {
    let mut t = G::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, false, false);
    let d = t.add(c, true, false);
    let (s, v) = (t.g.s, t.v);
    assert_eq!(t.show(), "P(sabc,sabd)");
    for (x, y, want) in [(a, b, "P(sbac,sbad)"), (a, c, "P(scba,scbd)"), (a, d, "P(sdbc,sdba)"), (c, d, "P(sabd,sabc)")] {
        let before = t.grade();
        swap_nodes(&mut t.g.p, s, v, x, y).unwrap();
        assert_eq!(t.show(), want);
        let g = t.grade();
        // places in the panel as well; what they are goes with them
        assert_eq!((g.node(x).unwrap().pos, g.node(y).unwrap().pos), (before.node(y).unwrap().pos, before.node(x).unwrap().pos));
        swap_nodes(&mut t.g.p, s, v, y, x).unwrap();
        assert!(t.grade() == before, "twice is nothing");
    }
    // a key from a node that would come behind
    connect_node(&mut t.g.p, s, v, a, b, 0, true).unwrap();
    let before = t.g.p.clone();
    assert!(swap_nodes(&mut t.g.p, s, v, a, b).is_err() || topo_order(&t.grade()).is_some());
    t.g.p = before;
    let mixer = t.grade().nodes.iter().find(|n| n.kind == NodeType::Parallel).unwrap().id;
    let before = t.g.p.clone();
    assert!(swap_nodes(&mut t.g.p, s, v, a, mixer).unwrap_err().to_string().contains("joins branches"));
    assert!(swap_nodes(&mut t.g.p, s, v, a, a).is_err() && swap_nodes(&mut t.g.p, s, v, a, 99_999).is_err() && t.g.p == before);
}
#[test]
fn grades_are_copied_with_new_ids() {
    let mut t = G::new();
    let a = t.first();
    let b = t.add(a, true, false);
    let (s, v) = (t.g.s, t.v);
    mutate_grade(&mut t.g.p, s, v, |g| {
        g.node_mut(b).unwrap().windows.push(Window { id: 4_000_000, ..Default::default() });
        g.node_mut(b).unwrap().key_in = a;
        Ok(())
    }).unwrap();
    t.g.p.next_id = 5_000_000;
    let other = t.g.put_v(200, 0, 50, "V1");
    let g = t.grade();
    set_grade(&mut t.g.p, s, &[other, v, t.a], &g, None).unwrap();
    let (x, y) = (t.g.c(other).grade.clone().unwrap(), t.g.c(v).grade.clone().unwrap());
    let ids = |g: &Grade| g.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    assert!(ids(&x).iter().all(|i| !ids(&y).contains(i) && !ids(&g).contains(i)));
    assert_eq!(x.nodes[1].windows.len() + x.nodes[2].windows.len() + x.nodes[0].windows.len(), 1);
    assert_eq!(x.nodes.iter().filter(|n| n.key_in != 0).count(), 1);
    assert!(set_grade(&mut t.g.p, s, &[t.a], &g, None).is_err());
    let mut bad = Grade::clone(&g);
    bad.nodes[0].inputs = vec![bad.output];
    assert!(set_grade(&mut t.g.p, s, &[v], &bad, None).is_err() && topo_order(&bad).is_none());
    // splitting gives the right part its own node ids but the same picture
    let r = split_clip(&mut t.g.p, s, v, R24.from_frame(50), true).unwrap();
    assert!(ids(t.g.c(r).grade.as_ref().unwrap()).iter().all(|i| !ids(t.g.c(v).grade.as_ref().unwrap()).contains(i)));
    t.g.ok();
}
#[test]
fn locked_tracks_keep_their_grade() {
    let mut t = G::new();
    t.g.tm("V1").locked = true;
    let (s, v) = (t.g.s, t.v);
    assert!(mutate_grade(&mut t.g.p, s, v, |_| Ok(())).is_err() && set_param(&mut t.g.p, s, v, |p| p.set_f(schemas::clip_video(), "opacity", 5.0)).is_err());
    t.g.tm("V1").locked = false;
    set_param(&mut t.g.p, s, v, |p| p.set_f(schemas::clip_video(), "opacity", 5.0)).unwrap();
    assert_eq!(t.g.c(v).video.float(schemas::clip_video(), "opacity", Time::ZERO), 5.0);
    assert!(mutate_grade::<()>(&mut t.g.p, s, v, |g| { g.nodes.clear(); bail!("no") }).is_err());
    assert!(t.g.c(v).grade.is_none(), "a failing closure changes nothing");
}
#[test]
fn very_long_chains_do_not_overflow() {
    let nodes: Vec<Node> = (1..=200_000u64).map(|id| Node { id, inputs: vec![id - 1], ..Default::default() }).rev().collect();
    let g = Grade { output: 200_000, nodes, ..Default::default() };
    let o = topo_order(&g).unwrap();
    assert_eq!((o.len(), o[0], o[199_999]), (200_000, 1, 200_000));
}
#[test]
fn wires_come_off_and_nodes_go_onto_them() {
    let mut t = G::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let c = t.add(b, false, false);
    assert_eq!(t.show(), "sabc");
    let (s, v) = (t.g.s, t.v);
    // onto another wire: its readers are joined, it stands in the new place
    insert_node(&mut t.g.p, s, v, c, 0, a, 0).unwrap();
    assert_eq!(t.show(), "scab");
    // onto the wire it reads already: nothing changes
    insert_node(&mut t.g.p, s, v, b, a, 0, 0).unwrap();
    assert_eq!(t.show(), "scab");
    assert!(insert_node(&mut t.g.p, s, v, c, c, a, 0).is_err() && insert_node(&mut t.g.p, s, v, 0, a, b, 0).is_err());
    let d = t.add(b, true, false);
    let m = t.grade().output;
    assert!(insert_node(&mut t.g.p, s, v, m, 0, c, 0).is_err(), "mixers do not go onto wires");
    disconnect_node(&mut t.g.p, s, v, m, 1, false).unwrap();
    assert_eq!(t.grade().node(m).unwrap().inputs, vec![b]);
    connect_node(&mut t.g.p, s, v, d, b, 0, true).unwrap();
    disconnect_node(&mut t.g.p, s, v, b, 0, true).unwrap();
    assert_eq!(t.grade().node(b).unwrap().key_in, 0);
    disconnect_node(&mut t.g.p, s, v, b, 0, false).unwrap();
    assert_eq!(t.grade().node(b).unwrap().inputs, vec![0], "reads the source again");
    disconnect_node(&mut t.g.p, s, v, 0, 0, false).unwrap();
    assert_eq!(t.grade().output, 0);
    assert!(disconnect_node(&mut t.g.p, s, v, b, 5, false).is_err() && connect_node(&mut t.g.p, s, v, b, m, 0, true).is_err());
    t.g.ok();
}
#[test]
fn copies_of_nodes_keep_their_wiring() {
    let mut t = G::new();
    let a = t.first();
    let b = t.add(a, false, false);
    let (s, v) = (t.g.s, t.v);
    mutate_grade(&mut t.g.p, s, v, |g| {
        g.node_mut(b).unwrap().windows.push(Window { id: 3, ..Default::default() });
        g.node_mut(b).unwrap().key_in = a;
        Ok(())
    })
    .unwrap();
    let nodes = t.grade().nodes.clone();
    // after a node: in line, in order
    let ids = paste_nodes(&mut t.g.p, s, v, &nodes, &[], Some(a)).unwrap();
    let g = t.grade();
    assert_eq!(g.node(ids[0]).unwrap().inputs, vec![a]);
    assert_eq!(g.node(ids[1]).unwrap().inputs, vec![ids[0]]);
    assert_eq!(g.node(ids[1]).unwrap().key_in, ids[0], "references follow the copies");
    assert_eq!(g.node(b).unwrap().inputs, vec![ids[1]], "the reader of a now reads the last copy");
    assert_ne!(g.node(ids[1]).unwrap().windows[0].id, 3);
    // free copies at given places
    let free = paste_nodes(&mut t.g.p, s, v, &nodes[1..], &[[7.0, 9.0]], None).unwrap();
    let g = t.grade();
    assert_eq!((g.node(free[0]).unwrap().pos, g.node(free[0]).unwrap().inputs.clone()), ([7.0, 9.0], vec![a]));
    assert!(paste_nodes(&mut t.g.p, s, v, &[], &[], None).is_err());
    t.g.ok();
}
#[test]
fn timelines_and_groups_have_grades_too() {
    let mut t = G::new();
    let (s, v) = (t.g.s, t.v);
    let first = mutate_grade(&mut t.g.p, s, s, |g| Ok(g.output)).unwrap();
    let second = add_node(&mut t.g.p, s, s, NodeType::Corrector, first, false, false).unwrap();
    assert_eq!(t.g.p.seq(s).unwrap().grade.as_ref().unwrap().output, second);
    assert!(t.g.c(v).grade.is_none());
    let g = group_clips(&mut t.g.p, s, &[v], None, "Beach").unwrap();
    assert_eq!((t.g.c(v).group, t.g.p.groups[0].name.as_str()), (g, "Beach"));
    let before = mutate_grade(&mut t.g.p, s, g, |g| Ok(g.output)).unwrap();
    t.g.p.groups[0].post = t.g.p.groups[0].pre.as_ref().map(|x| {
        let mut y = Grade::clone(x);
        (y.output, y.nodes[0].id) = (900, 900);
        std::sync::Arc::new(y)
    });
    t.g.p.next_id = 1000;
    mutate_graph(&mut t.g.p, s, g, 900, |x| {
        x.node_mut(900).unwrap().label = "after".into();
        Ok(())
    })
    .unwrap();
    assert_eq!((t.g.p.groups[0].pre.as_ref().unwrap().output, t.g.p.groups[0].post.as_ref().unwrap().nodes[0].label.as_str()), (before, "after"));
    assert!(group_clips(&mut t.g.p, s, &[t.a], None, "").is_err(), "sound has no grade");
    assert!(mutate_grade(&mut t.g.p, s, 424_242, |_| Ok(())).is_err());
    ungroup_clips(&mut t.g.p, s, &[v]).unwrap();
    assert!(t.g.c(v).group == 0 && t.g.p.groups.is_empty(), "an empty group disappears");
    t.g.ok();
}
