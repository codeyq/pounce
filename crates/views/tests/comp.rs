//! Compositions by pointer and keys: the graph in the node panel, the Inspector, free curves, links.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::Headless;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    sh: Shell,
    h: Headless,
    comp: Id,
}
impl Rig {
    /// A clip that is a composition: a colour under a title, joined by a merge.
    fn new() -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { next_id: 1000, ..Default::default() };
        let mut c = Clip { id: 51, name: "Card".into(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 2, ..Default::default() };
        let s = schemas::generator("solid").unwrap();
        c.gen_params.set(s, s.defs[0].id, [0.4, 0.4, 0.4, 1.0], None).unwrap();
        let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        p.active_sequence = id;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), comp: 0 };
        r.step(6);
        let o = r.call("comp", json!({"op": "create", "clips": ["clip:51"], "name": "Card"}));
        r.comp = o["comp"].as_str().unwrap()[5..].parse().unwrap();
        r.sh.s.click(Obj::Clip(51), None);
        r.step(4);
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let r = self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        // cards glide to their places
        self.step(40);
        r
    }
    fn g(&self) -> comp::CompRef {
        self.sh.s.app.engine.doc.snapshot().comp(self.comp).unwrap().clone()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
    /// A node by its kind.
    fn id(&self, kind: &str) -> Id {
        self.g().nodes.iter().find(|n| n.kind == kind).unwrap_or_else(|| panic!("no {kind}")).id
    }
}
#[test]
fn the_graph_is_built_by_pointer_and_keys() {
    let mut r = Rig::new();
    r.run("click nodes/tabs/comp");
    let first = r.g().nodes[0].id;
    assert!(r.h.tree().find(&format!("nodes/graph/node.{first}")).is_some(), "{}", r.h.dump());
    // a new node behind the chosen one
    r.run(&format!("click nodes/graph/node.{first}"));
    assert_eq!(r.sh.s.sub.iter().last(), Some(&Obj::CompNode(r.comp, first)));
    let n = r.steps();
    let c = r.comp;
    r.call("comp", json!({"op": "add", "comp": c, "kind": "gain", "after": first, "pos": [200, 0]}));
    let gain = r.id("gain");
    assert_eq!((r.steps(), r.g().output), (n + 1, gain));
    r.run(&format!("click nodes/graph/node.{gain}\nkey d"));
    assert!(!r.g().find(gain).unwrap().enabled);
    r.run("key d");
    assert!(r.g().find(gain).unwrap().enabled);
    // moving is one step and keeps the wires
    let n = r.steps();
    r.run(&format!("drag nodes/graph/node.{gain} 40 60 5"));
    assert_eq!(r.steps(), n + 1);
    assert!(r.g().find(gain).unwrap().inputs == [first]);
    // wires
    r.call("comp", json!({"op": "add", "comp": c, "kind": "merge", "pos": [420, 0]}));
    let merge = r.id("merge");
    r.run(&format!("dragto nodes/graph/node.{gain}.out0 nodes/graph/node.{merge}.in0"));
    assert_eq!(r.g().find(merge).unwrap().inputs, [gain], "{}", r.h.dump());
    r.run(&format!("dragto nodes/graph/node.{merge}.out0 nodes/graph/output.in0"));
    assert_eq!(r.g().output, merge);
    // a circle is refused, and nothing happens
    let n = r.steps();
    r.run(&format!("dragto nodes/graph/node.{merge}.out0 nodes/graph/node.{gain}.in0"));
    assert_eq!((r.steps(), r.g().find(gain).unwrap().inputs.clone()), (n, vec![first]));
    // a mask into a key port
    r.call("comp", json!({"op": "add", "comp": c, "kind": "mask.ellipse", "pos": [0, 220]}));
    let mask = r.id("mask.ellipse");
    r.run(&format!("dragto nodes/graph/node.{mask}.outk nodes/graph/node.{gain}.ink"));
    assert_eq!(r.g().find(gain).unwrap().input_named("mask"), mask);
    // copies and removal
    r.run(&format!("click nodes/graph/node.{gain}\nkey cmd+d"));
    assert_eq!(r.g().nodes.iter().filter(|n| n.kind == "gain").count(), 2);
    r.run("key backspace");
    assert_eq!(r.g().nodes.iter().filter(|n| n.kind == "gain").count(), 1);
    r.run("key cmd+z");
    assert_eq!(r.g().nodes.iter().filter(|n| n.kind == "gain").count(), 2);
}
#[test]
fn the_inspector_shows_the_chosen_node() {
    let mut r = Rig::new();
    let (c, first) = (r.comp, r.g().nodes[0].id);
    r.call("comp", json!({"op": "add", "comp": c, "kind": "gain", "after": first, "pos": [200, 0]}));
    let gain = r.id("gain");
    r.sh.s.set_sub(Obj::CompNode(c, gain));
    r.step(4);
    let addr = format!("comp:{c}/{gain}.exposure");
    assert!(r.h.tree().nodes.iter().any(|n| n.addr == addr), "{}", r.h.dump());
    // a value is a command like every other
    let s = r.g().find(gain).unwrap().schema().unwrap();
    r.call("param_set", json!({"target": format!("comp:{c}/{gain}"), "values": {"exposure": 1.5}}));
    assert_eq!(r.g().find(gain).unwrap().params.float(s, "exposure", Time::ZERO), 1.5);
    // a link: drawn as one, and taken off with the parameter
    r.call("link", json!({"op": "set", "target": addr, "expression": "@clip:51.opacity / 50"}));
    r.sh.s.set_sub(Obj::CompNode(c, gain));
    r.step(4);
    let shown = r.h.tree().nodes.iter().find(|n| n.addr == addr).map(|n| n.value.clone()).unwrap_or_default();
    assert!(shown.contains('2'), "opacity 100 / 50 is shown: '{shown}'");
    let v = r.call("link", json!({"op": "list", "target": format!("comp:{c}/{gain}")}));
    assert!(v.to_string().contains("opacity / 50"));
}
#[test]
fn free_curves_have_handles_in_the_keyframe_panel() {
    let mut r = Rig::new();
    for (t, v) in [("00:00:00:00", 100), ("00:00:01:00", 20), ("00:00:01:20", 80)] {
        r.call("keyframe", json!({"op": "add", "target": "clip:51", "param": "opacity", "at": t, "value": v}));
    }
    r.call("keyframe", json!({"op": "smooth", "target": "clip:51", "param": "opacity"}));
    let keys = |r: &Rig| r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(51).unwrap().video.keys("opacity").unwrap().to_vec();
    assert!(keys(&r)[..2].iter().all(|k| k.interp == Interp::Spline), "{:?}", keys(&r));
    // at an extreme the curve is flat: both handles have the value of the key
    assert!(keys(&r)[0].h[1][0].abs() < 1e-4 && keys(&r)[1].h[0][0].abs() < 1e-4);
    r.sh.s.set_sub(Obj::Key("clip:51.opacity".into(), Time::SECOND));
    r.run("click keyframes/body/keys/rows/graph.clip:51.opacity");
    let handle = r.h.tree().nodes.iter().find(|n| n.path.contains("handle0")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no handle\n{}", r.h.dump()));
    let n = r.steps();
    r.run(&format!("drag {handle} 0 -20 4"));
    assert_eq!(r.steps(), n + 1, "one drag is one step");
    assert!(keys(&r)[1].h[0][0] > 1.0, "{:?}", keys(&r)[1]);
}
