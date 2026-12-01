//! The node graph as commands (color-nodes): before and after a node, onto a wire, label, colour, removal; and random edits, after which the graph
//! has no cycle, every node reads what exists, and undo takes back exactly what was done.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig(Arc<App>);
impl Rig {
    fn new() -> Rig {
        let mut p = Project { next_id: 1000, ..Default::default() };
        let c = Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND, ..Default::default() };
        let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        Rig(App::new(Engine::with(Document::new(p))))
    }
    fn try_(&self, mut a: Value) -> Result<Value> {
        a["clip"] = json!("clip:51");
        self.0.call(&Ctx::none(), "grade_node", a).map(|o| o.json)
    }
    fn ok(&self, a: Value) -> Value {
        self.try_(a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn add(&self, a: Value) -> Id {
        self.ok(a)["node"].as_u64().unwrap()
    }
    fn g(&self) -> Arc<Grade> {
        self.0.engine.active().unwrap().clip(51).unwrap().grade.clone().unwrap_or_default()
    }
    /// The nodes from the source to the output, as long as there is one way.
    fn chain(&self) -> Vec<Id> {
        let g = self.g();
        let (mut v, mut at) = (vec![], g.output);
        while let Some(n) = g.node(at) {
            v.insert(0, at);
            at = n.inputs[0];
        }
        v
    }
}
#[test]
fn nodes_go_before_and_after_and_change_places() {
    let r = Rig::new();
    let a = r.add(json!({"op": "add"}));
    let first = r.chain()[0];
    let b = r.add(json!({"op": "add", "after": a}));
    assert_eq!(r.chain(), [first, a, b]);
    // in front of one in the middle, of the first, of the last
    let x = r.add(json!({"op": "add", "before": a}));
    assert_eq!(r.chain(), [first, x, a, b]);
    let y = r.add(json!({"op": "add", "before": first, "label": "first"}));
    assert_eq!(r.chain(), [y, first, x, a, b]);
    let z = r.add(json!({"op": "add", "before": b}));
    assert_eq!(r.chain(), [y, first, x, a, z, b]);
    // what is drawn goes from left to right
    let g = r.g();
    let xs: Vec<f32> = r.chain().iter().map(|i| g.node(*i).unwrap().pos[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
    // reorder: the last one onto the wire between the first two
    r.ok(json!({"op": "insert", "node": b, "from": y, "to": first}));
    assert_eq!(r.chain(), [y, b, first, x, a, z]);
    // in front of a mixer there are several places
    let m = r.add(json!({"op": "add", "after": z, "connect": "parallel"}));
    let mixer = r.g().output;
    assert_ne!(mixer, m);
    for (v, says) in [
        (json!({"op": "add", "before": mixer}), "several inputs"),
        (json!({"op": "add", "before": 424242}), "424242"),
        (json!({"op": "add", "before": a, "after": b}), "before"),
        (json!({"op": "add", "before": a, "connect": "layer"}), "before"),
    ] {
        let before = r.g();
        let e = format!("{:#}", r.try_(v.clone()).unwrap_err());
        assert!(e.contains(says) && Arc::ptr_eq(&before, &r.g()), "{v}: {e}");
    }
    r.ok(json!({"op": "remove", "node": m}));
    assert_eq!(r.chain(), [y, b, first, x, a, z]);
    r.ok(json!({"op": "remove", "node": x}));
    assert_eq!(r.chain(), [y, b, first, a, z]);
}
#[test]
fn a_node_has_a_label_and_a_colour() {
    let r = Rig::new();
    let a = r.add(json!({"op": "add"}));
    let call = |tool: &str, v: Value| r.0.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json;
    r.ok(json!({"op": "set", "node": a, "values": {"label": "Sky", "label_color": "teal"}}));
    let n = r.g().node(a).unwrap().clone();
    assert_eq!((n.label.as_str(), n.color), ("Sky", LabelColor::Teal));
    // as a parameter of the node, and as agents read it
    call("param_set", json!({"target": format!("node:51/{a}"), "values": {"label_color": "pink"}}));
    assert_eq!(r.g().node(a).unwrap().color, LabelColor::Pink);
    let o = call("grade", json!({"op": "get", "clips": ["clip:51"]}));
    assert!(o["grades"][0]["nodes"].as_array().unwrap().iter().any(|n| n["label_color"] == "pink" && n["label"] == "Sky"), "{o}");
    // it is kept in the project and changes no picture
    let text = serde_json::to_string(&*r.g()).unwrap();
    assert_eq!(serde_json::from_str::<Grade>(&text).unwrap(), *r.g());
    assert!(r.try_(json!({"op": "set", "node": a, "values": {"label_color": "ultraviolet"}})).is_err());
    call("param_set", json!({"target": format!("node:51/{a}"), "values": {"label_color": "none"}}));
    assert_eq!(r.g().node(a).unwrap().color, LabelColor::None);
    let diff = call("param_set", json!({"target": format!("node:51/{a}"), "values": {"label_color": "green"}}));
    assert!(diff["diff"].to_string().contains("green"), "the change is told: {diff}");
}
#[test]
fn random_edits_leave_a_graph_that_can_be_drawn() {
    let (mut done, mut refused, mut round) = (0, 0, 0);
    for seed in 0..60u64 {
        let r = Rig::new();
        let mut s = seed * 7919 + 13;
        let mut rnd = |n: usize| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) % n.max(1) as u64) as usize
        };
        for _ in 0..40 {
            let g = r.g();
            let ids: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
            let mut one = |zero: bool| if ids.is_empty() || zero && rnd(6) == 0 { 0 } else { ids[rnd(ids.len())] };
            let (a, b) = (one(true), one(false));
            let kinds = ["corrector", "corrector", "splitter", "combiner", "transform"];
            let hows = ["parallel", "layer", "free"];
            let v = match rnd(8) {
                0 => json!({"op": "add", "kind": kinds[rnd(5)]}),
                1 => json!({"op": "add", "after": a}),
                2 => json!({"op": "add", "before": b}),
                3 => json!({"op": "add", "after": b, "connect": hows[rnd(3)]}),
                4 => json!({"op": "connect", "from": a, "to": b, "input": rnd(3), "key": rnd(4) == 0}),
                5 => json!({"op": "insert", "node": b, "from": a, "to": ids.get(rnd(ids.len().max(1))).copied().unwrap_or(0)}),
                6 => json!({"op": "remove", "node": b}),
                _ => json!({"op": "disconnect", "to": b, "input": rnd(2), "key": rnd(3) == 0}),
            };
            let (before, pos) = (r.0.engine.doc.snapshot(), r.0.engine.doc.position().0);
            match r.try_(v.clone()) {
                Err(e) => {
                    refused += 1;
                    round += format!("{e:#}").contains("cycle") as usize;
                    assert!(Arc::ptr_eq(&before, &r.0.engine.doc.snapshot()), "seed {seed} {v}: refused ({e:#}), and something changed");
                }
                Ok(_) => {
                    done += 1;
                    let g = r.g();
                    assert!(!goes_round(&g), "seed {seed} {v}: a cycle");
                    let known = |i: Id| i == 0 || g.node(i).is_some();
                    assert!(known(g.output) && g.nodes.iter().all(|n| known(n.key_in) && n.inputs.iter().all(|i| known(*i))), "seed {seed} {v}: a wire to nothing");
                    let mut all: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
                    all.sort();
                    all.dedup();
                    assert_eq!(all.len(), g.nodes.len(), "seed {seed} {v}: an id twice");
                    // undo and redo are exact
                    if r.0.engine.doc.position().0 > pos {
                        let after = r.g();
                        assert!(r.0.engine.doc.undo());
                        assert_eq!(*r.0.engine.doc.snapshot(), *before, "seed {seed} {v}: undo");
                        assert!(r.0.engine.doc.redo());
                        assert_eq!(*r.g(), *after, "seed {seed} {v}: redo");
                    }
                }
            }
        }
    }
    assert!(done > 800 && refused > 50 && round > 30, "{done} {refused} {round}");
}
/// A node reads itself through others, also as a key (worked out here: each is gone into once, with who is on the way).
fn goes_round(g: &Grade) -> bool {
    fn into(g: &Grade, id: Id, way: &mut Vec<Id>, done: &mut Vec<Id>) -> bool {
        if way.contains(&id) {
            return true;
        }
        if id == 0 || done.contains(&id) {
            return false;
        }
        way.push(id);
        let round = g.node(id).is_some_and(|n| n.inputs.iter().chain([&n.key_in]).any(|i| into(g, *i, way, done)));
        way.pop();
        done.push(id);
        round
    }
    let mut done = vec![];
    g.nodes.iter().any(|n| into(g, n.id, &mut vec![], &mut done))
}
// -------------------------------------------------------------------- onto a wire (color-node-ops, insert)
type Wires = std::collections::BTreeSet<(Id, Id, usize, bool)>;
impl Rig {
    /// Everything that is connected: what is read, by whom, at which input, as a key.
    fn wires(&self) -> Wires {
        let g = self.g();
        let v = g.nodes.iter().flat_map(|n| n.inputs.iter().enumerate().map(|(i, f)| (*f, n.id, i, false)).chain((n.key_in != 0).then_some((n.key_in, n.id, 0, true))));
        v.chain([(g.output, 0, 0, false)]).collect()
    }
    fn picture(&self) -> Vec<[u32; 4]> {
        let q = self.0.engine.active().unwrap();
        let o = pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(96, 54) };
        self.0.engine.render_frame(&q, Time::SECOND / 2, &o).unwrap().px.iter().map(|p| p.map(f32::to_bits)).collect()
    }
    fn bars(&self) {
        self.0.engine.doc.edit("bars", "", |p: &mut Project| -> Result<()> { let s = p.active_sequence; p.seq_mut(s).unwrap().clip_mut(51).unwrap().generator = "smpte_bars".into(); Ok(()) }).unwrap();
    }
    fn exposure(&self, n: Id, v: f64) {
        self.0.call(&Ctx::none(), "param_set", json!({"target": format!("node:51/{n}"), "values": {"exposure": v, "tint": 10.0 * v}})).unwrap();
    }
}
/// A connection as an answer says it.
fn told(v: &Value) -> (Id, Id, usize, bool) {
    (v["from"].as_u64().unwrap(), v["to"].as_u64().unwrap(), v["input"].as_u64().unwrap_or(0) as usize, v["key"] == true)
}
fn gone(o: &Value) -> Wires {
    o["disconnected"].as_array().into_iter().flatten().map(told).collect()
}
/// A mixer that reads two branches, and a node that goes onto one of its wires: the one that is named, by what is read or by the input; not named, the one of the
/// node's own chain; where that says nothing, none, with the choice. The answer names the wire, and the other branch stays in the picture.
#[test]
fn a_node_goes_into_the_wire_that_is_meant() {
    let r = Rig::new();
    r.bars();
    let a = r.add(json!({"op": "add"}));
    let first = r.chain()[0];
    let b = r.add(json!({"op": "add", "after": a, "connect": "parallel"}));
    let mixer = r.g().output;
    for (n, v) in [(a, 0.4), (b, -0.7)] {
        r.exposure(n, v)
    }
    assert_eq!(r.g().node(mixer).unwrap().inputs, [a, b]);
    let (graph, picture) = (r.g(), r.picture());
    let mut doc = r.0.engine.doc.position().0;
    let mut again = |r: &Rig| {
        while r.0.engine.doc.position().0 > doc {
            assert!(r.0.engine.doc.undo());
        }
        assert_eq!(*r.g(), *graph);
        doc = r.0.engine.doc.position().0;
    };
    // a free node, which reads the source, node b, node a
    for (reads, call, wire) in [
        // said altogether
        (0, json!({"from": b, "to": mixer, "input": 1}), Some((b, mixer, 1))),
        (0, json!({"from": a, "to": mixer, "input": 0}), Some((a, mixer, 0))),
        // without the input: what is read says it, on either side
        (0, json!({"from": b, "to": mixer}), Some((b, mixer, 1))),
        (0, json!({"from": a, "to": mixer}), Some((a, mixer, 0))),
        // the input alone, who reads alone where it reads one, what is read alone where one reads it
        (0, json!({"to": mixer, "input": 1}), Some((b, mixer, 1))),
        (0, json!({"to": a}), Some((first, a, 0))),
        (0, json!({"from": b}), Some((b, mixer, 1))),
        (0, json!({"to": 0}), Some((mixer, 0, 0))),
        // nothing: the last one
        (0, json!({}), Some((mixer, 0, 0))),
        // the chain that it reads already
        (b, json!({"to": mixer}), Some((b, mixer, 1))),
        (a, json!({"to": mixer}), Some((a, mixer, 0))),
        // not clear: none
        (0, json!({"to": mixer}), None),
        (first, json!({"to": mixer}), None),
        (0, json!({"from": first}), None),
    ] {
        let x = r.add(json!({"op": "add", "connect": "free", "after": reads}));
        let (before, with_it) = (r.wires(), r.g());
        let mut v = call.clone();
        (v["op"], v["node"]) = (json!("insert"), json!(x));
        match (wire, r.try_(v.clone())) {
            (Some((f, t, i)), Ok(o)) => {
                assert_eq!(told(&o["wire"]), (f, t, i, false), "{call} of one that reads {reads}: {o}");
                let now = r.wires();
                assert!(now.contains(&(f, x, 0, false)) && now.contains(&(x, t, i, false)), "{call}: {now:?}");
                // everything else is there or said
                let lost: Wires = before.difference(&now).copied().filter(|w| *w != (f, t, i, false)).collect();
                assert_eq!(gone(&o), lost, "{call}: {o}");
                assert!(r.picture() == picture, "{call} of one that reads {reads}: another picture");
            }
            (None, Err(e)) => {
                let e = format!("{e:#}");
                assert!(e.contains("say which wire") && e.contains(&format!("node {b}")) && Arc::ptr_eq(&with_it, &r.g()), "{call}: {e}");
            }
            (w, o) => panic!("{call} of one that reads {reads}: {w:?}, {o:?}"),
        }
        again(&r);
    }
    // in the chain already: the branch that it stands in
    let x = r.add(json!({"op": "add", "before": b}));
    r.exposure(x, 0.2);
    let o = r.ok(json!({"op": "insert", "node": x, "to": mixer}));
    assert_eq!((told(&o["wire"]), gone(&o)), ((b, mixer, 1, false), [(first, x, 0, false), (x, b, 0, false)].into()), "{o}");
    assert_eq!((r.g().node(mixer).unwrap().inputs.clone(), r.g().node(b).unwrap().inputs.clone()), (vec![a, x], vec![first]));
    again(&r);
    // what is no wire
    let x = r.add(json!({"op": "add", "connect": "free", "after": 0}));
    let before = r.g();
    for (v, says) in [
        (json!({"from": first, "to": mixer}), "there is no such wire: node"),
        (json!({"from": a, "to": mixer, "input": 1}), "there is no such wire"),
        (json!({"to": mixer, "input": 2}), "(input 1)"),
        (json!({"from": a, "to": 0}), "the output reads node"),
        (json!({"input": 1}), "say which one with to"),
        (json!({"from": x}), "itself"),
        (json!({"from": 0, "to": x}), "itself"),
        (json!({"to": "west"}), "must be a node id"),
    ] {
        let mut v = v.clone();
        (v["op"], v["node"]) = (json!("insert"), json!(x));
        let e = format!("{:#}", r.try_(v.clone()).unwrap_err());
        assert!(e.contains(says) && Arc::ptr_eq(&before, &r.g()), "{v}: {e}");
    }
    let y = r.add(json!({"op": "add", "connect": "free", "after": 0}));
    let e = format!("{:#}", r.try_(json!({"op": "insert", "node": x, "from": y})).unwrap_err());
    assert!(e.contains("nothing reads node"), "{e}");
}
/// What another connection takes the place of is named, whatever it was: an input, a key, the output; and what goes with a mixer that is left with one input.
#[test]
fn what_is_replaced_is_named() {
    let r = Rig::new();
    let a = r.add(json!({"op": "add"}));
    let first = r.chain()[0];
    let b = r.add(json!({"op": "add", "after": a}));
    let x = r.add(json!({"op": "add", "connect": "free", "after": 0}));
    r.ok(json!({"op": "connect", "from": a, "to": b, "key": true}));
    let o = r.ok(json!({"op": "connect", "from": first, "to": b, "key": true}));
    assert_eq!(gone(&o), [(a, b, 0, true)].into(), "a key: {o}");
    let o = r.ok(json!({"op": "connect", "from": x, "to": b}));
    assert_eq!(gone(&o), [(a, b, 0, false)].into(), "an input: {o}");
    let o = r.ok(json!({"op": "connect", "from": a, "to": 0}));
    assert_eq!(gone(&o), [(b, 0, 0, false)].into(), "the output: {o}");
    let o = r.ok(json!({"op": "disconnect", "to": b, "key": true}));
    assert_eq!(gone(&o), [(first, b, 0, true)].into(), "{o}");
    // a mixer of two, one of which is taken out
    let y = r.add(json!({"op": "add", "after": a, "connect": "layer"}));
    let m = r.g().output;
    assert_eq!(r.g().node(m).unwrap().inputs, [a, y]);
    let o = r.ok(json!({"op": "remove", "node": y}));
    assert!(r.g().node(m).is_none() && r.g().output == a && gone(&o).is_superset(&[(a, m, 0, false), (m, 0, 0, false)].into()), "{o}");
    // nothing is connected otherwise: nothing is said
    let o = r.ok(json!({"op": "set", "node": a, "values": {"label": "x"}}));
    assert!(o["disconnected"].is_null(), "{o}");
    let o = r.ok(json!({"op": "add", "after": a}));
    assert!(o["disconnected"].is_null(), "what goes through a new node is connected: {o}");
}
/// Whatever is said of the wire, in graphs of every shape: every earlier connection is there, or the answer names it; and a node that does nothing changes no
/// bit of the picture. The other operations of a graph name what they disconnect as well.
#[test]
fn nothing_is_disconnected_without_a_word() {
    let (mut put, mut moved, mut refused, mut others, mut mixers) = (0, 0, 0, 0, 0);
    for seed in 0..40u64 {
        let r = Rig::new();
        r.bars();
        let mut s = seed * 104_729 + 7;
        let mut rnd = |n: usize| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) % n.max(1) as u64) as usize
        };
        // a graph
        r.add(json!({"op": "add"}));
        for _ in 0..3 + rnd(6) {
            let ids: Vec<Id> = r.g().nodes.iter().map(|n| n.id).collect();
            let at = if ids.is_empty() { 0 } else { ids[rnd(ids.len())] };
            let how = ["parallel", "layer"][rnd(2)];
            let v = match rnd(8) {
                0..=2 => json!({"op": "add", "after": at}),
                3..=5 => json!({"op": "add", "after": at, "connect": how}),
                6 => json!({"op": "add", "after": at, "connect": "free"}),
                _ => json!({"op": "connect", "from": at, "to": ids.get(rnd(ids.len())).copied().unwrap_or(0), "key": true}),
            };
            let before = r.wires();
            let old = r.g();
            if let Ok(o) = r.try_(v.clone()) {
                if let Some(n) = o["node"].as_u64().filter(|_| v["op"] == "add") {
                    r.exposure(n, rnd(100) as f64 / 50.0 - 1.0)
                }
                same(&old, &r, &before, &o, &v);
                others += 1;
            }
        }
        for _ in 0..8 {
            let g = r.g();
            let ids: Vec<Id> = g.nodes.iter().map(|n| n.id).collect();
            if ids.is_empty() {
                break;
            }
            // one that does nothing, or one that is there
            let new = rnd(3) > 0;
            let reads = ids[rnd(ids.len())];
            let x = if new { r.add(json!({"op": "add", "connect": "free", "after": if rnd(2) == 0 { 0 } else { reads }})) } else { ids[rnd(ids.len())] };
            let all: Vec<(Id, Id, usize, bool)> = r.wires().into_iter().filter(|w| !w.3).collect();
            let w = all[rnd(all.len())];
            let mut v = json!({"op": "insert", "node": x});
            let mut named = false;
            for (k, n) in [("from", w.0), ("to", w.1), ("input", w.2 as u64)] {
                if rnd(3) > 0 {
                    v[k] = json!(n);
                    named = true;
                }
            }
            let (before, old, picture, pos) = (r.wires(), r.g(), r.picture(), r.0.engine.doc.position().0);
            match r.try_(v.clone()) {
                Err(e) => {
                    refused += 1;
                    // (one that is there may be a mixer, or the key of what it would stand behind)
                    assert!((named || !new) && Arc::ptr_eq(&old, &r.g()), "seed {seed} {v}: {e:#}");
                }
                Ok(o) => {
                    let (on, now) = (told(&o["wire"]), r.wires());
                    assert!(now.contains(&(on.0, x, 0, false)) && now.contains(&(x, on.1, on.2, false)), "seed {seed} {v}: {o}");
                    // the wire that was meant: what was said of it is true of it
                    assert!(["from", "to", "input"].iter().zip([on.0, on.1, on.2 as u64]).all(|(k, n)| v[*k].is_null() || v[*k] == n), "seed {seed} {v}: {o}");
                    let lost: Wires = before.difference(&now).copied().collect();
                    let named: Wires = gone(&o).into_iter().chain([on]).collect();
                    assert!(lost.is_subset(&named), "seed {seed} {v}: {lost:?} are gone, {o} names {named:?}");
                    if new {
                        put += 1;
                        mixers += g.node(on.1).is_some_and(|n| n.inputs.len() > 1) as usize;
                        assert!(gone(&o).iter().all(|w| w.0 == x || w.1 == x), "seed {seed} {v}: a free node cuts nothing: {o}");
                        // (where the output reads the source there is no grade at all, and its picture does not go through the working space: half a step of 8 bits)
                        let shown = r.picture();
                        let apart = shown.iter().zip(&picture).flat_map(|(a, b)| (0..4).map(move |k| (f32::from_bits(a[k]) - f32::from_bits(b[k])).abs())).fold(0.0, f32::max);
                        assert!(if old.output == 0 { apart < 2e-3 } else { shown == picture }, "seed {seed} {v}: {o}: a node that does nothing changes the picture by {apart}");
                    } else {
                        moved += 1;
                    }
                    // (onto the wire that it stood on nothing is changed, and nothing to take back)
                    assert!(r.0.engine.doc.position().0 == pos || r.0.engine.doc.undo());
                    assert!(*r.g() == *old, "seed {seed} {v}: undo");
                }
            }
            // the rest of what changes connections
            let (a, b) = (ids[rnd(ids.len())], ids[rnd(ids.len())]);
            let v = match rnd(6) {
                0 => json!({"op": "connect", "from": a, "to": b, "input": rnd(2)}),
                1 => json!({"op": "remove", "node": a}),
                2 => json!({"op": "extract", "nodes": [a]}),
                3 => json!({"op": "swap", "nodes": [a, b]}),
                4 => json!({"op": "disconnect", "to": b, "input": rnd(2)}),
                _ => json!({"op": "duplicate", "nodes": [a]}),
            };
            let (before, old) = (r.wires(), r.g());
            if let Ok(o) = r.try_(v.clone()) {
                same(&old, &r, &before, &o, &v);
                others += 1;
            }
        }
    }
    assert!(put > 100 && moved > 25 && refused > 25 && others > 150 && mixers > 20, "{put} {moved} {refused} {others} {mixers}");
}
/// Of an operation that is no `insert`: an earlier connection is there (a mixer may have moved its inputs up), leads through what is new, is one of a node that
/// was removed by its name, or is named.
fn same(old: &Grade, r: &Rig, before: &Wires, o: &Value, v: &Value) {
    let (g, now, named) = (r.g(), r.wires(), gone(o));
    let removed: Vec<Id> = if v["op"] == "remove" { vec![v["node"].as_u64().unwrap()] } else { vec![] };
    for w in before {
        let like = |v: &Wires| v.iter().filter(|x| (x.0, x.1, x.3) == (w.0, w.1, w.3)).count();
        let shorter = old.node(w.1).zip(g.node(w.1)).is_some_and(|(b, a)| a.inputs.len() < b.inputs.len());
        let there = now.contains(w) || shorter && like(&now) >= like(before);
        let reads = if w.1 == 0 { Some(g.output) } else { g.node(w.1).and_then(|n| n.inputs.get(w.2).copied()) };
        let mut todo: Vec<Id> = reads.into_iter().collect();
        let (mut through, mut seen) = (false, vec![]);
        while let Some(i) = todo.pop() {
            through |= i == w.0 && !w.3;
            if i != 0 && (old.node(i).is_none() || v["node"] == i) && !seen.contains(&i) {
                seen.push(i);
                todo.extend(g.node(i).into_iter().flat_map(|n| n.inputs.clone()));
            }
        }
        assert!(there || through || removed.contains(&w.0) || removed.contains(&w.1) || named.contains(w), "{v}: {w:?} is gone without a word: {o}");
    }
}
