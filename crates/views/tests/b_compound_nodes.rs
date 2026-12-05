//! color-compound-stack by hand: a compound node opens in the node editor one level down (double click), Esc goes up to it; the graphs of a grade with
//! layers stand in a bar over the graph, and one of them is shown when it is clicked.
use pn_base::*;
use pn_commands::App;
use pn_commands::Ctx;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::Headless;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

const CLIP: Id = 51;
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let c = Clip {
            id: CLIP,
            name: "Shot".into(),
            kind: ClipKind::Generator,
            generator: "solid".into(),
            dur: Time::SECOND * 2,
            ..Default::default()
        };
        let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.add_sequence(Sequence {
            name: "EP01".into(),
            width: 1920,
            height: 1080,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(v)],
            ..Default::default()
        });
        p.active_sequence = id;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIP), None);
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
        self.step(3);
        r
    }
    fn node(&mut self, a: Value) -> Id {
        let mut a = a;
        a["clip"] = json!(format!("clip:{CLIP}"));
        self.call("grade_node", a)["node"].as_u64().unwrap()
    }
    /// Labels of the cards of the graph that is shown, in their order.
    fn cards(&self) -> Vec<String> {
        let t = self.h.tree();
        (1..20).map_while(|i| t.find(&format!("nodes/graph/node.{i}")).map(|n| n.label.clone())).collect()
    }
    /// The path of what has this label.
    fn labelled(&self, label: &str) -> String {
        self.h
            .tree()
            .nodes
            .iter()
            .find(|n| n.label == label)
            .map(|n| n.path.clone())
            .unwrap_or_else(|| panic!("no {label}\n{}", self.h.dump()))
    }
}
fn has(v: &[String], s: &str) -> bool {
    v.iter().any(|x| x.contains(s))
}

#[test]
fn a_compound_node_opens_one_level_down_and_esc_goes_up() {
    let mut r = Rig::new();
    let a = r.node(json!({"op": "add", "label": "Base"}));
    let b = r.node(json!({"op": "add", "after": a, "label": "Skin"}));
    let c = r.node(json!({"op": "add", "after": b, "label": "Sky"}));
    let m = r.call("grade_node", json!({"op": "compound", "clip": format!("clip:{CLIP}"), "nodes": [b, c], "label": "Looks"}))["node"]
        .as_u64()
        .unwrap();
    r.sh.s.set_sub(Obj::Node(CLIP, a));
    r.step(4);
    let top = r.cards();
    assert!(has(&top, "Base") && has(&top, "Looks") && !has(&top, "Skin"), "{top:?}");
    // one level down
    let card = top.iter().position(|l| l.contains("Looks")).unwrap() + 1;
    r.run(&format!("dblclick nodes/graph/node.{card}"));
    let inner = r.cards();
    assert!(has(&inner, "Skin") && has(&inner, "Sky") && !has(&inner, "Base"), "{inner:?}");
    // a node added here stands inside it
    r.run("key alt+n");
    let g = r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(CLIP).unwrap().grade.clone().unwrap();
    assert_eq!(g.nodes.iter().filter(|n| n.inside == m).count(), 3, "added inside");
    // Esc lets the node go, then goes up to the compound node
    r.run("key escape");
    r.run("key escape");
    let back = r.cards();
    assert!(has(&back, "Looks") && !has(&back, "Skin"), "{back:?}");
    assert_eq!(r.sh.s.sub.iter().last(), Some(&Obj::Node(CLIP, m)), "the compound node is chosen");
    // Esc again: not inside anything, the graph stays
    r.run("key escape");
    assert!(has(&r.cards(), "Looks"));
}

#[test]
fn the_graphs_of_layers_stand_over_the_graph() {
    let mut r = Rig::new();
    let a = r.node(json!({"op": "add", "label": "Base"}));
    assert!(r.h.tree().nodes.iter().all(|n| n.label != "Graph 2"), "no bar without layers");
    let o = r.call("grade_node", json!({"op": "layer", "clip": format!("clip:{CLIP}")}));
    let (l, x) = (o["node"].as_u64().unwrap(), o["nodes"][0].as_u64().unwrap());
    r.call("grade_node", json!({"op": "set", "clip": format!("clip:{CLIP}"), "node": x, "values": {"label": "Over"}}));
    r.sh.s.set_sub(Obj::Node(CLIP, a));
    r.step(4);
    assert!(has(&r.cards(), "Base") && !has(&r.cards(), "Over"));
    let p = r.labelled("Graph 2");
    r.run(&format!("click {p}"));
    assert!(has(&r.cards(), "Over") && !has(&r.cards(), "Base"), "{:?}", r.cards());
    assert_eq!(r.sh.s.sub.iter().last(), Some(&Obj::Node(CLIP, l)), "the layer is the subject: its blend and opacity are in the inspector");
    // its menu: it takes the source, which its name in the bar says, and goes on from what is below it again
    let takes = |r: &Rig| {
        let g = r.sh.s.seq().unwrap().clip(CLIP).unwrap().grade.clone().unwrap();
        pn_model::edit::compound::takes_source(g.node(l).unwrap())
    };
    for on in [true, false] {
        let menu =
            r.h.tree()
                .nodes
                .iter()
                .find(|n| n.path.ends_with("/layer") && !n.visible.is_empty())
                .map(|n| n.path.clone())
                .expect("the menu of the layer");
        r.run(&format!("click {menu}\nwait 0.2"));
        let p = r.labelled("Layer takes the source");
        r.run(&format!("click {p}\nwait 0.2"));
        assert_eq!(takes(&r), on);
        assert_eq!(r.h.tree().nodes.iter().any(|n| n.label == "Graph 2 (source)"), on, "the bar says so");
    }
    let p = r.labelled("Graph 1");
    r.run(&format!("click {p}"));
    assert!(has(&r.cards(), "Base"));
}
