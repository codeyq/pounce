//! color-compound-stack through the commands that the window and agents call: a compound node is made and decomposed in one step each, and the
//! picture stays what it was; its graph is edited with graph; layers are added, moved and taken away in one step each; what cannot be done says why.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    c: String,
    _home: Home,
}
impl Rig {
    fn new() -> Rig {
        let _home = Home::new();
        let app = App::new(Engine::new());
        let mut r = Rig { app, c: String::new(), _home };
        r.ok("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
        r.c = r.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": "2s"}, "mode": "append"}))["video"][0]
            .as_str()
            .unwrap()
            .into();
        r
    }
    fn call(&self, tool: &str, a: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    fn node(&self, a: Value) -> Id {
        let mut a = a;
        a["clip"] = json!(self.c);
        self.ok("grade_node", a)["node"].as_u64().unwrap()
    }
    fn grade(&self) -> Arc<Grade> {
        let p = self.app.project();
        let id: Id = self.c[5..].parse().unwrap();
        p.sequences.values().find_map(|s| s.clip(id)).unwrap().grade.clone().unwrap()
    }
    /// Pixels of the frame, as they are said (rgb, codes, hsl, ycbcr).
    fn pixels(&self) -> Vec<Value> {
        [[2, 2], [20, 10], [40, 20], [60, 30], [32, 18]]
            .iter()
            .map(|xy| self.ok("frame_get", json!({"op": "pixel", "at": "0.5s", "xy": xy})))
            .collect()
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.history().len()
    }
}

#[test]
fn a_compound_node_is_one_step_and_the_picture_stays() {
    let r = Rig::new();
    let a = r.node(json!({"op": "add", "kind": "corrector"}));
    let b = r.node(json!({"op": "add", "after": a}));
    let c = r.node(json!({"op": "add", "after": b, "connect": "parallel"}));
    let d = r.node(json!({"op": "add", "after": r.grade().output}));
    for (n, v) in [
        (a, json!({"exposure": 0.5})),
        (b, json!({"saturation": 1.7, "hue": 30})),
        (c, json!({"gain": [1.2, 1.0, 0.8, 1.0]})),
        (d, json!({"contrast": 1.3})),
    ] {
        r.ok("param_set", json!({"target": format!("node:{}/{n}", &r.c[5..]), "values": v}));
    }
    let (was, seen, steps) = (r.grade(), r.pixels(), r.steps());
    // (the pixels see the grade: without the exposure of a they are others)
    r.ok("grade_node", json!({"op": "set", "clip": r.c, "node": a, "values": {"enabled": false}}));
    assert_ne!(r.pixels(), seen, "the pixels see the grade");
    assert!(r.app.engine.doc.undo() && r.pixels() == seen);
    let mixer = r.grade().node(d).unwrap().inputs[0];
    let o = r.ok("grade_node", json!({"op": "compound", "clip": r.c, "nodes": [b, c, mixer], "label": "Skin"}));
    let m = o["node"].as_u64().unwrap();
    assert_eq!((o["input"].as_u64(), o["output"].as_u64(), r.steps()), (Some(a), Some(mixer), steps + 1), "{o}");
    let g = r.grade();
    assert_eq!(
        (g.node(m).unwrap().kind, g.node(m).unwrap().label.as_str(), g.node(d).unwrap().inputs.clone()),
        (NodeType::Compound, "Skin", vec![m])
    );
    assert_eq!(r.pixels(), seen, "the picture stays");
    assert_eq!(*pn_model::edit::compound::flat(&g), *was);
    // a compound node that is no layer has no blend and no opacity
    let e = r.call("param_set", json!({"target": format!("node:{}/{m}", &r.c[5..]), "values": {"opacity": 0.5}})).unwrap_err();
    assert!(e.contains("those are of layers"), "{e}");
    // its graph: a node after what goes into it, then the wires of it
    let x = r.node(json!({"op": "add", "graph": m, "after": 0}));
    assert_eq!((r.grade().node(x).unwrap().inside, r.grade().node(b).unwrap().inputs.clone()), (m, vec![x]));
    let e = r.call("grade_node", json!({"op": "connect", "clip": r.c, "from": a, "to": x})).unwrap_err();
    assert!(e.contains("of one graph"), "{e}");
    let e = r.call("grade_node", json!({"op": "add", "clip": r.c, "graph": a})).unwrap_err();
    assert!(e.contains("no compound node or layer"), "{e}");
    assert!(r.app.engine.doc.undo());
    // one step back, to what it was
    let o = r.ok("grade_node", json!({"op": "decompose", "clip": r.c, "node": m}));
    assert_eq!(o["nodes"].as_array().unwrap().len(), 3);
    assert_eq!((r.grade(), r.pixels()), (was.clone(), seen.clone()));
    assert!(r.app.engine.doc.undo() && r.grade().node(m).is_some());
    assert!(r.app.engine.doc.undo() && r.grade() == was, "making it is one step");
    let steps = r.steps();
    // what cannot be one node, and what is no compound node
    let e = r.call("grade_node", json!({"op": "compound", "clip": r.c, "nodes": [b, c]})).unwrap_err();
    assert!(e.contains("one picture"), "{e}");
    let e = r.call("grade_node", json!({"op": "decompose", "clip": r.c, "node": a})).unwrap_err();
    assert!(e.contains("no compound node"), "{e}");
    let e = r.call("grade_node", json!({"op": "add", "clip": r.c, "kind": "compound"})).unwrap_err();
    assert!(e.contains("not valid"), "{e}");
    assert_eq!((r.grade(), r.steps()), (was, steps), "refusals change nothing");
}

#[test]
fn layers_are_added_moved_and_removed_in_one_step() {
    let r = Rig::new();
    let a = r.node(json!({"op": "add"}));
    r.ok("param_set", json!({"target": format!("node:{}/{a}", &r.c[5..]), "values": {"exposure": 0.4}}));
    let (first, steps) = (r.pixels(), r.steps());
    let o = r.ok("grade_node", json!({"op": "layer", "clip": r.c}));
    let (l2, x2) = (o["node"].as_u64().unwrap(), o["nodes"][0].as_u64().unwrap());
    assert_eq!((o["layers"].clone(), r.steps()), (json!([l2]), steps + 1), "{o}");
    // a new one goes on from what is below it: the picture stays
    assert_eq!(r.pixels(), first, "a layer with a corrector that does nothing");
    // it takes the source instead: all of it is covered
    let source = {
        r.ok("grade_node", json!({"op": "set", "clip": r.c, "node": a, "values": {"enabled": false}}));
        let v = r.pixels();
        r.app.engine.doc.undo();
        v
    };
    let set = |v: Value| r.call("grade_node", json!({"op": "set", "clip": r.c, "node": l2, "values": v}));
    set(json!({"source": true})).unwrap();
    assert_eq!(r.pixels(), source);
    r.app.engine.doc.undo();
    assert_eq!(r.pixels(), first, "one step");
    set(json!({"source": true})).unwrap();
    let g = &r.ok("grade", json!({"op": "get", "clip": r.c}))["grades"][0];
    let of = |id: u64| g["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap();
    assert_eq!(
        (&g["layers"], &of(l2)["inputs"], &of(l2)["output"], &of(x2)["inside"]),
        (&json!([l2]), &json!([0]), &json!(x2), &json!(l2)),
        "{g}"
    );
    assert!(set(json!({"source": 1})).unwrap_err().contains("true or false"));
    let e = r.call("grade_node", json!({"op": "set", "clip": r.c, "node": a, "values": {"source": true}})).unwrap_err();
    assert!(e.contains("is no layer"), "{e}");
    r.ok("param_set", json!({"target": format!("node:{}/{l2}", &r.c[5..]), "values": {"opacity": 0}}));
    assert_eq!(r.pixels(), first, "at no opacity, what is below");
    let l3 = r.ok("grade_node", json!({"op": "layer", "clip": r.c, "index": 2}))["node"].as_u64().unwrap();
    assert_eq!(r.grade().layers, vec![l3, l2], "index 2: right over the first graph");
    let o = r.ok("grade_node", json!({"op": "layer", "clip": r.c, "node": l3, "index": 3}));
    assert_eq!(o["layers"], json!([l2, l3]));
    let e = r.call("grade_node", json!({"op": "layer", "clip": r.c, "node": l3})).unwrap_err();
    assert!(e.contains("index"), "{e}");
    let e = r.call("grade_node", json!({"op": "layer", "clip": r.c, "node": l3, "index": 1})).unwrap_err();
    assert!(e.contains("first graph stays below"), "{e}");
    // a node in a layer
    let y = r.node(json!({"op": "add", "graph": l2, "after": x2}));
    assert_eq!(r.grade().node(y).unwrap().inside, l2);
    let before = r.steps();
    r.ok("grade_node", json!({"op": "remove", "clip": r.c, "node": l2}));
    let g = r.grade();
    assert!(g.layers == vec![l3] && g.node(x2).is_none() && g.node(y).is_none() && r.steps() == before + 1);
    for _ in 0..6 {
        r.ok("grade_node", json!({"op": "layer", "clip": r.c}));
    }
    let e = r.call("grade_node", json!({"op": "layer", "clip": r.c})).unwrap_err();
    assert!(e.contains("at most 8 graphs"), "{e}");
}
