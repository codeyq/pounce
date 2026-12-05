//! A group has two graphs, one before its clips and one after. Every operation of `grade_node` that takes a node of a group works on the graph that the
//! node is of, however it is named, and leaves the other one as it is; what could be meant of both is refused, and so is what mixes them.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    g: String,
    id: Id,
    _home: Home,
}
/// Nodes of a side, two, one behind the other, each with a window.
struct Side {
    nodes: [Id; 2],
    windows: [String; 2],
}
impl Rig {
    fn new() -> Rig {
        let _home = Home::new();
        let app = App::new(Engine::new());
        let mut r = Rig { app, g: String::new(), id: 0, _home };
        r.ok("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
        let c = r.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}))["video"][0].clone();
        r.g = r.ok("grade_group", json!({"op": "add", "clips": [c], "name": "Day"}))["group"].as_str().unwrap().into();
        r.id = r.g[6..].parse().unwrap();
        r
    }
    fn call(&self, tool: &str, a: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    fn graphs(&self) -> [Option<Arc<Grade>>; 2] {
        let p = self.app.project();
        let g = p.groups.iter().find(|g| g.id == self.id).unwrap();
        [g.pre.clone(), g.post.clone()]
    }
    fn addr(&self, n: Id) -> String {
        format!("node:{}/{n}", self.id)
    }
    fn side(&self, k: usize) -> Side {
        let side = ["before", "after"][k];
        let o = self.ok("grade_group", json!({"op": "grade", "group": self.g, "side": side}));
        let a: Id = o["nodes"][0].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap();
        let b = self.ok("grade_node", json!({"op": "add", "clip": self.g, "after": a}))["node"].as_u64().unwrap();
        let w = |n: Id| self.ok("grade_node", json!({"op": "window_add", "clip": self.g, "node": n, "shape": "circle"}))["window"].as_str().unwrap().to_string();
        Side { nodes: [a, b], windows: [w(a), w(b)] }
    }
}
/// Every way to say it.
fn calls(r: &Rig, op: &str, s: &Side) -> Vec<Value> {
    let ([a, b], g, w) = (s.nodes, &r.g, &s.windows[0]);
    let at = |n: Id| r.addr(n);
    let v = match op {
        "add" => vec![
            json!({"clip": g, "after": a}), json!({"clip": g, "after": at(b)}), json!({"clip": g, "node": a}), json!({"node": at(a)}), json!({"node": at(b), "after": a}),
            json!({"clip": g, "after": b, "connect": "parallel"}), json!({"clip": g, "node": b, "connect": "layer"}), json!({"node": at(b), "kind": "fx", "fx": "gaussian_blur", "label": "x"}),
            json!({"clip": g, "after": b, "connect": "outside"}), json!({"clip": g, "node": a, "after": 0, "connect": "free", "pos": [9, 9]}), json!({"clip": g, "after": a, "connect": "free"}),
        ],
        "remove" => vec![json!({"clip": g, "node": b}), json!({"clip": g, "nodes": [a]}), json!({"node": at(a)}), json!({"clip": g, "nodes": [at(a), at(b)]})],
        "connect" => vec![json!({"clip": g, "from": a, "to": 0}), json!({"clip": g, "from": 0, "to": b}), json!({"clip": g, "node": a, "from": 0, "to": 0}), json!({"node": at(b), "from": 0, "to": 0}), json!({"clip": g, "from": at(a), "to": at(b), "key": true})],
        "disconnect" => vec![json!({"clip": g, "to": b}), json!({"clip": g, "node": a, "to": 0}), json!({"node": at(b), "to": 0})],
        "insert" => vec![json!({"clip": g, "node": b, "from": 0, "to": a}), json!({"node": at(b), "to": at(a)})],
        "extract" => vec![json!({"clip": g, "nodes": [b]}), json!({"clip": g, "node": a}), json!({"node": at(b)})],
        "swap" => vec![json!({"clip": g, "nodes": [a, b]}), json!({"clip": g, "nodes": [at(b), at(a)]})],
        "set" => vec![json!({"clip": g, "node": a, "values": {"label": "x"}}), json!({"node": at(b), "values": {"enabled": false}})],
        "move" => vec![json!({"clip": g, "positions": {(b.to_string()): [900, 7]}})],
        "copy" => vec![json!({"clip": g, "nodes": [a]}), json!({"node": at(b)}), json!({"windows": [w]})],
        "paste" => vec![json!({"clip": g, "after": b}), json!({"clip": g, "node": a}), json!({"node": at(b)})],
        "duplicate" => vec![json!({"clip": g, "nodes": [a]}), json!({"node": at(b)}), json!({"clip": g, "nodes": [a], "positions": {(a.to_string()): [500, 50]}}), json!({"clip": g, "nodes": [a, b], "positions": {}})],
        "copy_to" => vec![json!({"from": at(a), "targets": [at(b)]})],
        "swap_channels" => vec![json!({"clip": g, "node": a, "channels": "rg"}), json!({"targets": [at(a), at(b)], "channels": "gb"})],
        "window_add" => vec![json!({"clip": g, "node": a, "shape": "circle"}), json!({"node": at(b), "shape": "linear"})],
        "window_set" => vec![json!({"window": w, "values": {"opacity": 0.4}}), json!({"clip": g, "window": w, "invert": true})],
        "window_remove" => vec![json!({"window": w}), json!({"clip": g, "window": w})],
        "window_convert" => vec![json!({"window": w}), json!({"clip": g, "window": w, "at": "0s"})],
        "window_duplicate" => vec![json!({"window": w}), json!({"clip": g, "window": w, "node": b})],
        // shared nodes are those of clips, and so is the picture of a matte: a node of a group is named, and told why not
        "share" | "rename" => vec![json!({"node": at(a), "name": "x"}), json!({"clip": g, "node": b, "name": "x"})],
        // (so is the transparency that a key gives)
        "unlink" | "lock" | "uses" | "matte" | "alpha_out" => vec![json!({"node": at(a)}), json!({"clip": g, "node": b})],
        "preset_save" => vec![json!({"node": at(a), "name": "own", "overwrite": true}), json!({"clip": g, "node": b, "name": "own", "overwrite": true})],
        "preset_apply" => vec![json!({"clip": g, "node": a, "name": "Vignette"}), json!({"node": at(b), "name": "Left half"}), json!({"targets": [at(a), at(b)], "name": "Zones for HDR"})],
        // of the library
        "presets" | "preset_remove" => vec![],
        "compound" => vec![json!({"clip": g, "nodes": [b]}), json!({"node": at(b)}), json!({"clip": g, "nodes": [at(a), at(b)], "label": "x"})],
        // (one is made first of a node of its own behind b, which stays)
        "decompose" => {
            let x = r.ok("grade_node", json!({"op": "add", "clip": g, "after": b}))["node"].as_u64().unwrap();
            let c = r.ok("grade_node", json!({"op": "compound", "clip": g, "nodes": [x]}))["node"].as_u64().unwrap();
            vec![json!({"clip": g, "node": c}), json!({"node": at(c)})]
        }
        // (graph names a node of the graph that gets the layer)
        "layer" => vec![json!({"clip": g, "graph": a}), json!({"clip": g, "graph": at(a), "index": 2})],
        x => panic!("{x} is new: how does it name a node of a group?"),
    };
    v.into_iter().map(|mut v| { v["op"] = json!(op); v }).collect()
}
#[test]
fn every_operation_is_of_the_graph_of_its_node() {
    let r = Rig::new();
    let sides = [r.side(0), r.side(1)];
    // parameters that copy_to has something of
    for s in &sides {
        r.ok("param_set", json!({"target": r.addr(s.nodes[0]), "values": {"exposure": 1.0}}));
    }
    let tool = pn_commands::tools::all().iter().find(|t| t.name == "grade_node").unwrap();
    let mut n = 0;
    for op in tool.ops {
        for k in [0, 1] {
            for a in calls(&r, op, &sides[k]) {
                // what is pasted comes from the other side
                if *op == "paste" {
                    r.ok("grade_node", json!({"op": "copy", "clip": r.g, "nodes": [sides[1 - k].nodes[0]]}));
                }
                let was = r.graphs();
                if matches!(*op, "share" | "unlink" | "rename" | "lock" | "uses" | "matte" | "alpha_out") {
                    let e = r.call("grade_node", a.clone()).expect_err("a node of a group is none of a clip");
                    let why = match *op {
                        "matte" => "matte",
                        "alpha_out" => "the transparency is that of a clip",
                        _ => "nodes of clips are shared",
                    };
                    assert!(e.contains(why), "{a}: {e}");
                    assert!(r.graphs() == was, "{a}: nothing is done");
                    n += 1;
                    continue;
                }
                let o = r.ok("grade_node", a.clone());
                let now = r.graphs();
                assert!(was[1 - k] == now[1 - k], "{a}: the other graph is as it was");
                assert_eq!(was[k] != now[k], !matches!(*op, "copy" | "preset_save"), "{a}: {o}");
                // what is new is in this graph, and is addressed as its
                let new = o["nodes"].as_array().cloned().unwrap_or_default().into_iter().chain([o["node"].clone()]).filter_map(|v| v.as_u64());
                for id in new {
                    assert!(now[k].as_ref().unwrap().node(id).is_some(), "{a}: {o}");
                }
                if *op == "copy" {
                    let c = r.app.clipboard();
                    let of = if a.get("windows").is_some() { was[k].as_ref().unwrap().node(sides[k].nodes[0]).unwrap().windows.len() } else { c["nodes"].as_array().unwrap().iter().filter(|x| was[k].as_ref().unwrap().node(x["id"].as_u64().unwrap()).is_some()).count() };
                    assert_eq!(of, 1, "{a}: {c}");
                } else if *op == "preset_save" {
                    let l = r.ok("grade_node", json!({"op": "presets"}));
                    assert_eq!(l["presets"].as_array().unwrap().iter().filter(|p| p["name"] == "own" && p["windows"] == 1).count(), 1, "{a}: {l}");
                } else {
                    assert!(r.app.engine.doc.undo() && r.graphs() == was, "{a}: one step");
                }
                n += 1;
            }
        }
    }
    assert!(n > 80, "{n}");
    // windows from one graph into a node of the other
    for k in [0, 1] {
        r.ok("grade_node", json!({"op": "copy", "windows": [sides[1 - k].windows[0]]}));
        let was = r.graphs();
        r.ok("grade_node", json!({"op": "paste", "clip": r.g, "node": sides[k].nodes[1]}));
        let now = r.graphs();
        assert!(was[1 - k] == now[1 - k] && now[k].as_ref().unwrap().node(sides[k].nodes[1]).unwrap().windows.len() == 2);
        r.app.engine.doc.undo();
    }
    // behind the source of a graph whose output shows the source: there is nothing but the node that says which it is
    for k in [0, 1] {
        let [a, b] = sides[k].nodes;
        r.ok("grade_node", json!({"op": "disconnect", "clip": r.g, "node": a, "to": 0}));
        let was = r.graphs();
        let o = r.ok("grade_node", json!({"op": "add", "clip": r.g, "node": b}));
        let now = r.graphs();
        assert!(was[1 - k] == now[1 - k] && now[k].as_ref().unwrap().output == o["node"].as_u64().unwrap(), "{o}");
        assert!(r.app.engine.doc.undo() && r.app.engine.doc.undo());
    }
}
/// A node of a group is that of all its clips already: it is not shared, and nothing of a shared node is done to it, however it is named.
#[test]
fn what_only_nodes_of_clips_have_is_refused() {
    let r = Rig::new();
    let sides = [r.side(0), r.side(1)];
    let was = r.graphs();
    let steps = r.app.engine.doc.history().len();
    for s in &sides {
        let n = s.nodes[0];
        for who in [json!({"clip": r.g, "node": n}), json!({"node": r.addr(n)}), json!({"clip": r.g, "nodes": [n]}), json!({"clip": r.g, "nodes": [r.addr(n)]})] {
            for (op, more) in [("share", json!({"name": "Look"})), ("unlink", json!({})), ("lock", json!({"on": true})), ("rename", json!({"name": "Look"})), ("uses", json!({}))] {
                let mut a = who.clone();
                a["op"] = json!(op);
                a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                // (these take one node)
                if matches!(op, "uses" | "rename") && a.get("node").is_none() {
                    continue;
                }
                let e = r.call("grade_node", a.clone()).err().unwrap_or_else(|| panic!("{a} was taken"));
                assert!(!e.contains("internal") && e.contains("group"), "{a}: {e}");
                assert!(r.graphs() == was && r.app.engine.doc.history().len() == steps, "{a}: nothing is done");
            }
        }
    }
}
#[test]
fn what_could_be_meant_of_both_is_refused() {
    let r = Rig::new();
    let (s, t) = (r.side(0), r.side(1));
    let ([a, b], [c, d]) = (s.nodes, t.nodes);
    r.ok("grade_node", json!({"op": "copy", "clip": r.g, "nodes": [a]}));
    let was = r.graphs();
    let steps = r.app.engine.doc.history().len();
    let no = |v: Value, why: &str| {
        let e = r.call("grade_node", v.clone()).err().unwrap_or_else(|| panic!("{v} was taken"));
        assert!(e.contains(why), "{v}: {e}");
        assert!(r.graphs() == was && r.app.engine.doc.history().len() == steps, "{v}: nothing is done");
    };
    // nothing says which
    for v in [
        json!({"op": "add", "clip": r.g}), json!({"op": "add", "clip": r.g, "after": 0}), json!({"op": "add", "clip": r.g, "kind": "fx", "fx": "gaussian_blur"}), json!({"op": "paste", "clip": r.g}),
        json!({"op": "window_add", "clip": r.g, "shape": "circle"}), json!({"op": "disconnect", "clip": r.g, "to": 0}), json!({"op": "connect", "clip": r.g, "from": 0, "to": 0}),
    ] {
        let e = r.call("grade_node", v.clone()).err().unwrap_or_else(|| panic!("{v} was taken"));
        assert!(e.contains(&r.addr(a)) && e.contains(&r.addr(c)), "the nodes that would say it are named: {e}");
        no(v, "name a node of the one that is meant");
    }
    // both
    for v in [
        json!({"op": "add", "clip": r.g, "after": a, "node": c}), json!({"op": "connect", "clip": r.g, "from": a, "to": c}), json!({"op": "insert", "clip": r.g, "node": b, "from": 0, "to": d}),
        json!({"op": "extract", "clip": r.g, "nodes": [a, c]}), json!({"op": "swap", "clip": r.g, "nodes": [a, c]}), json!({"op": "remove", "clip": r.g, "nodes": [b, d]}),
        json!({"op": "copy", "clip": r.g, "nodes": [a, c]}), json!({"op": "duplicate", "clip": r.g, "nodes": [a, c]}), json!({"op": "move", "clip": r.g, "positions": {(a.to_string()): [1, 1], (c.to_string()): [1, 1]}}),
        json!({"op": "paste", "clip": r.g, "after": c, "node": a}), json!({"op": "disconnect", "clip": r.g, "to": b, "node": d}),
    ] {
        no(v, "one at a time");
    }
    // none
    for v in [json!({"op": "add", "clip": r.g, "after": 9999}), json!({"op": "remove", "clip": r.g, "node": 9999}), json!({"op": "window_add", "clip": r.g, "node": 9999, "shape": "circle"}), json!({"op": "duplicate", "clip": r.g, "nodes": [9999]})] {
        no(v, "no node 9999");
    }
}
/// A group that has one graph: it is meant, whichever it is; without one the graph before the clips is made, as ever.
#[test]
fn the_only_graph_is_meant() {
    for k in [0, 1] {
        let r = Rig::new();
        let s = r.side(k);
        r.ok("grade_node", json!({"op": "copy", "clip": r.g, "nodes": [s.nodes[0]]}));
        for v in [
            json!({"op": "add", "clip": r.g}), json!({"op": "add", "clip": r.g, "after": 0, "connect": "free"}), json!({"op": "paste", "clip": r.g}), json!({"op": "window_add", "clip": r.g, "shape": "circle"}),
            json!({"op": "disconnect", "clip": r.g, "to": 0}), json!({"op": "connect", "clip": r.g, "from": 0, "to": 0}),
        ] {
            let was = r.graphs();
            r.ok("grade_node", v.clone());
            let now = r.graphs();
            assert!(now[1 - k].is_none() && now[k] != was[k], "{v}");
            r.app.engine.doc.undo();
        }
    }
    let r = Rig::new();
    r.ok("grade_node", json!({"op": "add", "clip": r.g}));
    assert!(matches!(r.graphs(), [Some(_), None]));
}
