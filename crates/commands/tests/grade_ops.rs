//! Nodes, windows, versions, groups and curves through commands: what is refused, what is one step, what stays.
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
        let clips = (0..3).map(|i| Arc::new(Clip { id: 51 + i, kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })).collect();
        let id = p.add_sequence(Sequence { name: "T".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, clips, ..Default::default() })], ..Default::default() });
        p.active_sequence = id;
        Rig(App::new(Engine::with(Document::new(p))))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.0.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn err(&self, tool: &str, a: Value) -> String {
        match self.0.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.0.engine.doc.snapshot().active().unwrap().clip(id).unwrap().clone()
    }
    fn grade(&self, id: Id) -> Arc<Grade> {
        self.clip(id).grade.clone().unwrap()
    }
}
#[test]
fn wires_come_off_and_nodes_go_onto_wires() {
    let r = Rig::new();
    let a = r.ok("grade_node", json!({"op": "add", "clip": "clip:51"}))["node"].as_u64().unwrap();
    let first = r.grade(51).nodes[0].id;
    let free = r.ok("grade_node", json!({"op": "add", "clip": "clip:51", "connect": "free", "after": 0, "pos": [0, 200]}))["node"].as_u64().unwrap();
    assert_eq!(r.grade(51).output, a, "a free node changes nothing");
    r.ok("grade_node", json!({"op": "insert", "clip": "clip:51", "node": free, "from": first, "to": a}));
    let g = r.grade(51);
    assert_eq!((g.node(a).unwrap().inputs.clone(), g.node(free).unwrap().inputs.clone()), (vec![free], vec![first]));
    r.ok("grade_node", json!({"op": "disconnect", "clip": "clip:51", "to": a}));
    assert_eq!(r.grade(51).node(a).unwrap().inputs, [0]);
    assert!(r.err("grade_node", json!({"op": "connect", "clip": "clip:51", "from": a, "to": a})).contains("cycle"));
    assert!(r.err("grade_node", json!({"op": "move", "clip": "clip:51", "positions": {}})).contains("empty"));
}
#[test]
fn copies_of_nodes_and_windows() {
    let r = Rig::new();
    r.ok("param_set", json!({"target": "node:51/1", "values": {"exposure": 0.5}}));
    let n = r.grade(51).nodes[0].id;
    r.ok("grade_node", json!({"op": "window_add", "node": format!("node:51/{n}"), "shape": "circle"}));
    r.ok("grade_node", json!({"op": "copy", "clip": "clip:51", "nodes": [n]}));
    r.ok("grade_node", json!({"op": "paste", "clip": "clip:52"}));
    let g = r.grade(52);
    assert_eq!((g.nodes.len(), g.nodes[0].windows.len()), (1, 1), "an ungraded clip gets the node and no empty one before it");
    assert_eq!((g.output, g.nodes[0].inputs.clone()), (g.nodes[0].id, vec![0]));
    assert_ne!(g.nodes[0].windows[0].id, r.grade(51).nodes[0].windows[0].id, "windows have ids of their own");
    // what a node does, onto the same node of another clip
    r.ok("param_set", json!({"target": "node:53/1", "values": {"exposure": -1}}));
    r.ok("grade_node", json!({"op": "copy_to", "targets": ["node:53/1"]}));
    let v = r.grade(53).nodes[0].params.value(schemas::node(), "exposure", Time::ZERO)[0];
    assert_eq!((v, r.grade(53).nodes.len()), (0.5, 1));
    let w = r.grade(51).nodes[0].windows[0].id;
    r.ok("grade_node", json!({"op": "copy", "windows": [format!("window:{w}")]}));
    r.ok("grade_node", json!({"op": "paste", "node": format!("node:51/{n}")}));
    assert_eq!(r.grade(51).nodes[0].windows.len(), 2);
    assert!(r.err("grade_node", json!({"op": "copy", "windows": ["window:9999"]})).contains("window"));
}
/// Chosen settings of a node, with their keyframes at the same distance from the head; the rest of the other node stays.
#[test]
fn chosen_settings_are_copied_with_their_keyframes() {
    let r = Rig::new();
    let s = Time::SECOND;
    // the source is the right half of a clip: its keyframes count from where the clip began
    r.ok("param_set", json!({"target": "node:51/1", "values": {"exposure": 0.5, "saturation": 1.5, "contrast": 1.2}}));
    r.ok("keyframe", json!({"op": "add", "target": "node:51/1", "param": "exposure", "at": "0.6", "value": 0.25}));
    r.ok("keyframe", json!({"op": "add", "target": "node:51/1", "param": "exposure", "at": "0.8", "value": 0.75}));
    let right = r.ok("edit", json!({"op": "split", "clips": ["clip:51"], "at": "0.4"}))["clips"][0].as_str().unwrap().to_string();
    let rid: Id = right[5..].parse().unwrap();
    assert_eq!(r.clip(rid).key_origin, Time(s.0 * 2 / 5));
    let from = format!("node:{rid}/{}", r.grade(rid).nodes[0].id);
    let n = |id: Id| r.grade(id).nodes[0].clone();
    let keys = |id: Id, p: &str| n(id).params.keys(p).map(|k| k.iter().map(|k| ((k.t.secs() * 100.0).round() as i64, k.v[0])).collect::<Vec<_>>());
    let value = |id: Id, p: &str| n(id).params.value(schemas::node(), p, Time::ZERO)[0];
    let reset = |v: Value| {
        r.ok("grade", json!({"op": "reset", "clips": ["clip:52"]}));
        r.ok("param_set", json!({"target": "node:52/1", "values": v}));
    };
    // one parameter: 0.2 and 0.4 s behind the head of this clip
    reset(json!({"saturation": 0.7}));
    r.ok("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"], "params": ["exposure"]}));
    assert_eq!((keys(52, "exposure"), value(52, "saturation"), value(52, "contrast")), (Some(vec![(20, 0.25), (40, 0.75)]), 0.7, 1.0), "that one alone");
    // the copied node, and a group of parameters
    reset(json!({"exposure": -1, "offset": [0.1, 0, 0, 0]}));
    r.ok("grade_node", json!({"op": "copy", "node": from}));
    r.ok("grade_node", json!({"op": "copy_to", "targets": ["node:52/1"], "params": ["primary"]}));
    assert_eq!((keys(52, "exposure"), value(52, "saturation"), value(52, "contrast")), (Some(vec![(20, 0.25), (40, 0.75)]), 1.5, 1.2));
    // without keyframes: what it is at the head; keyframes alone: the rest stays
    reset(json!({"saturation": 0.7}));
    r.ok("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"], "params": ["exposure", "saturation"], "keyframes": "without"}));
    assert_eq!((keys(52, "exposure"), value(52, "exposure"), value(52, "saturation")), (None, 0.25, 1.5));
    reset(json!({"saturation": 0.7, "exposure": -1}));
    r.ok("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"], "keyframes": "only"}));
    assert_eq!((keys(52, "exposure"), value(52, "saturation"), value(52, "contrast")), (Some(vec![(20, 0.25), (40, 0.75)]), 0.7, 1.0));
    // curves, LUT and windows are parts that can be named; all of it without a name
    r.ok("grade", json!({"op": "set_curve", "targets": [from], "curve": "y", "points": [[0, 0.1], [1, 0.9]]}));
    r.ok("grade_node", json!({"op": "window_add", "node": from, "shape": "circle"}));
    reset(json!({"saturation": 0.7}));
    r.ok("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"], "params": ["curves"]}));
    assert_eq!((n(52).curves == n(rid).curves, n(52).windows.len(), value(52, "saturation")), (true, 0, 0.7));
    r.ok("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"], "params": ["windows"]}));
    assert!(n(52).windows.len() == 1 && n(52).windows[0].id != n(rid).windows[0].id);
    r.ok("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"]}));
    assert_eq!((keys(52, "exposure"), value(52, "saturation"), n(52).windows.len()), (Some(vec![(20, 0.25), (40, 0.75)]), 1.5, 1));
    // pasted as a node of its own, and the grade as a whole
    r.ok("grade_node", json!({"op": "copy", "node": from}));
    r.ok("grade", json!({"op": "reset", "clips": ["clip:53"]}));
    r.ok("grade_node", json!({"op": "paste", "clip": "clip:53"}));
    assert_eq!(keys(53, "exposure"), Some(vec![(20, 0.25), (40, 0.75)]));
    r.ok("grade", json!({"op": "apply", "clips": ["clip:53"], "from": right}));
    assert_eq!(keys(53, "exposure"), Some(vec![(20, 0.25), (40, 0.75)]));
    r.ok("grade", json!({"op": "copy", "clip": right}));
    r.ok("grade", json!({"op": "reset", "clips": ["clip:53"]}));
    r.ok("grade", json!({"op": "apply", "clips": ["clip:53"]}));
    assert_eq!(keys(53, "exposure"), Some(vec![(20, 0.25), (40, 0.75)]));
    let e = r.err("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"], "params": ["exposre"]}));
    assert!(e.contains("no 'exposre'") && e.contains("exposure"), "{e}");
    assert!(r.err("grade_node", json!({"op": "copy_to", "from": from, "targets": ["node:52/1"], "params": []})).contains("empty"));
}
/// Taken off its wires a node is not seen, as if it were off; put back it is there; two change places; the picture without a node beside that with it.
#[test]
fn nodes_are_taken_out_put_back_and_compared() {
    let r = Rig::new();
    r.ok("param_set", json!({"target": "generator:51", "values": {"color": [0.3, 0.2, 0.45, 1.0]}}));
    let (a, b) = {
        r.ok("param_set", json!({"target": "node:51/1", "values": {"exposure": 1.0}}));
        let a = r.grade(51).nodes[0].id;
        (a, r.ok("grade_node", json!({"op": "add", "clip": "clip:51"}))["node"].as_u64().unwrap())
    };
    r.ok("param_set", json!({"target": format!("node:51/{b}"), "values": {"contrast": 1.4, "saturation": 0.4}}));
    let shot = || {
        let o = r.0.call(&Ctx::none(), "frame_get", json!({"op": "frame", "at": ["0.4"], "width": 160, "format": "png"})).unwrap();
        o.images[0].bytes.clone()
    };
    let (both, before) = (shot(), r.grade(51));
    r.ok("grade_node", json!({"op": "set", "node": format!("node:51/{a}"), "values": {"enabled": false}}));
    let off = shot();
    r.ok("grade_node", json!({"op": "set", "node": format!("node:51/{a}"), "values": {"enabled": true}}));
    assert!(off != both);
    let o = r.ok("grade_node", json!({"op": "extract", "clip": "clip:51", "nodes": [a]}));
    assert!(o["free"] == json!([a]) && shot() == off && r.grade(51).nodes.len() == 2, "{o}");
    r.ok("grade_node", json!({"op": "insert", "clip": "clip:51", "node": a, "from": 0, "to": b}));
    assert!(shot() == both && r.grade(51) == before);
    r.ok("grade_node", json!({"op": "swap", "clip": "clip:51", "nodes": [a, b]}));
    assert!(shot() != both && r.grade(51).output == a);
    r.ok("grade_node", json!({"op": "swap", "clip": "clip:51", "nodes": [a, b]}));
    assert!(shot() == both && r.grade(51) == before);
    for (v, why) in [(json!({"op": "swap", "clip": "clip:51", "nodes": [a]}), "two nodes"), (json!({"op": "extract", "clip": "clip:51", "nodes": [9999]}), "9999"), (json!({"op": "swap", "clip": "clip:51", "nodes": [a, 9999]}), "9999")] {
        let e = r.err("grade_node", v.clone());
        assert!(e.contains(why) && r.grade(51) == before, "{v}: {e}");
    }
    // left without the node, right with it
    let pair = |node: Option<Id>| {
        let mut v = json!({"op": "before_after", "at": ["0.4"], "width": 320, "format": "png"});
        if let Some(n) = node {
            v["node"] = json!(format!("node:51/{n}"));
        }
        let o = r.0.call(&Ctx::none(), "frame_get", v).unwrap();
        let f = std::env::temp_dir().join(format!("pn-pair-{}.png", std::process::id()));
        std::fs::write(&f, &o.images[0].bytes).unwrap();
        let i = pn_media::load_image(&f).unwrap();
        let _ = std::fs::remove_file(f);
        let at = |x: u32| i.px[(i.h * 2 / 3 * i.w + x) as usize];
        (at(i.w / 4), at(i.w * 3 / 4))
    };
    let (whole, with) = pair(None);
    let (without_a, with_a) = pair(Some(a));
    let (without_b, with_b) = pair(Some(b));
    assert!(with == with_a && with == with_b, "the right side is the picture");
    assert!(whole != with && without_a != with && without_b != with && without_a != whole && without_b != whole && without_a != without_b);
    assert!(r.grade(51) == before, "nothing is changed to look");
    let e = r.err("frame_get", json!({"op": "before_after", "at": ["0.4"], "node": "node:51/9999"}));
    assert!(e.contains("9999"), "{e}");
}
/// Outlines are where their points are: what would not be drawn is refused, by whichever command.
#[test]
fn outline_windows_have_no_place_of_their_own() {
    let r = Rig::new();
    r.ok("param_set", json!({"target": "node:51/1", "values": {"exposure": 1}}));
    let n = r.grade(51).nodes[0].id;
    for (shape, n_) in [("polygon", 3), ("bezier", 9)] {
        // three corners, for the curve each with its handles
        let points: Vec<Value> = (0..n_).map(|i| [[0.2, 0.2], [0.8, 0.3], [0.5, 0.9]][i * 3 / n_]).map(|p| json!(p)).collect();
        let node = format!("node:51/{n}");
        let e = r.err("grade_node", json!({"op": "window_add", "node": node, "shape": shape, "points": points, "values": {"rotation": 20}}));
        assert!(e.contains("moved by its points"), "{shape}: {e}");
        r.ok("grade_node", json!({"op": "window_add", "node": node, "shape": shape, "points": points}));
        let w = r.grade(51).nodes[0].windows.last().unwrap().id;
        for (k, v) in [("center", json!([0.4, 0.4])), ("size", json!([0.2, 0.2])), ("rotation", json!(15))] {
            let e = r.err("param_set", json!({"target": format!("window:{w}"), "values": {k: v}}));
            assert!(e.contains("moved by its points"), "{shape} {k}: {e}");
        }
        r.ok("param_set", json!({"target": format!("window:{w}"), "values": {"softness": [0.1, 0.1, 0.1, 0.1]}}));
    }
}
#[test]
fn versions_keep_their_order_and_names() {
    let r = Rig::new();
    r.ok("param_set", json!({"target": "node:51/1", "values": {"exposure": 1}}));
    r.ok("grade_version", json!({"op": "add", "clips": ["clip:51"], "name": "Warm"}));
    r.ok("param_set", json!({"target": "node:51/1", "values": {"exposure": 2}}));
    r.ok("grade_version", json!({"op": "select", "clips": ["clip:51"], "index": 0}));
    let exposure = || r.grade(51).nodes[0].params.value(schemas::node(), "exposure", Time::ZERO)[0];
    assert_eq!(exposure(), 1.0);
    r.ok("grade_version", json!({"op": "select", "clips": ["clip:51"], "step": 1}));
    assert_eq!(exposure(), 2.0, "what was changed in a version is kept");
    r.ok("grade_version", json!({"op": "move", "clip": "clip:51", "index": 1, "to": 0}));
    let l = r.ok("grade_version", json!({"op": "list", "clip": "clip:51"}));
    assert_eq!((l["current"].as_u64(), l["versions"][0]["name"].as_str()), (Some(0), Some("Warm")));
    assert!(r.err("grade_version", json!({"op": "rename", "clip": "clip:51", "index": 1, "name": "Warm"})).contains("own"));
    r.ok("grade_version", json!({"op": "remove", "clip": "clip:51", "index": 1}));
    assert!(r.err("grade_version", json!({"op": "remove", "clip": "clip:51", "index": 0})).contains("stays"));
}
#[test]
fn groups_share_grades_and_leave_clips_alone() {
    let r = Rig::new();
    let g = r.ok("grade_group", json!({"op": "add", "clips": ["clip:51", "clip:52"], "name": "Beach"}))["group"].as_str().unwrap().to_string();
    let n = r.ok("grade_group", json!({"op": "grade", "group": g, "side": "before"}))["nodes"][0].as_str().unwrap().to_string();
    r.ok("param_set", json!({"target": n, "values": {"exposure": 1}}));
    let p = r.0.engine.doc.snapshot();
    let e = pn_model::edit::effective_grade(&p, &r.clip(51)).unwrap();
    assert_eq!(e.nodes.len(), 1, "a clip without a grade of its own is shown with that of its group");
    assert!(r.clip(51).grade.is_none() && pn_model::edit::effective_grade(&p, &r.clip(53)).is_none());
    r.ok("param_set", json!({"target": "node:51/1", "values": {"exposure": -1}}));
    let p = r.0.engine.doc.snapshot();
    let e = pn_model::edit::effective_grade(&p, &r.clip(51)).unwrap();
    let own = r.grade(51).nodes[0].id;
    assert_eq!((e.output, e.nodes.len()), (own, 2));
    assert_eq!(e.node(own).unwrap().inputs, [e.nodes[0].id], "the clip's nodes read the group's");
    r.ok("grade_group", json!({"op": "remove", "clips": ["clip:51"]}));
    assert_eq!(r.clip(51).group, 0);
}
#[test]
fn curves_of_several_nodes_at_once() {
    let r = Rig::new();
    r.ok("grade", json!({"op": "set_curve", "targets": ["node:51/1", "node:52/1"], "curve": "rgb", "points": [[0, 0.1], [1, 0.9]]}));
    for id in [51, 52] {
        let c = &r.grade(id).nodes[0].curves;
        assert!(c.r.len() == 2 && c.r == c.g && c.g == c.b && c.y.is_empty());
    }
    assert!(r.err("grade", json!({"op": "set_curve", "targets": ["node:51/1"], "curve": "nope", "points": []})).contains("curve"));
    r.ok("param_set", json!({"target": format!("node:{}/1", r.0.engine.doc.snapshot().active_sequence), "values": {"exposure": 0.2}}));
    assert!(r.0.engine.doc.snapshot().active().unwrap().grade.is_some(), "the first change makes the timeline's grade");
}
/// Nodes of a clip that are on, by their labels.
fn on(r: &Rig, clip: Id) -> Vec<String> {
    r.grade(clip).nodes.iter().filter(|n| n.enabled).map(|n| n.label.clone()).collect()
}
/// Nodes a, b and c on a clip; their ids.
fn abc(r: &Rig, clip: Id) -> Vec<Id> {
    r.ok("param_set", json!({"target": format!("node:{clip}/1"), "values": {"exposure": 0.5}}));
    (0..2).for_each(|_| drop(r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{clip}")}))));
    let ids: Vec<Id> = r.grade(clip).nodes.iter().map(|n| n.id).collect();
    for (id, l) in ids.iter().zip(["a", "b", "c"]) {
        r.ok("grade_node", json!({"op": "set", "node": format!("node:{clip}/{id}"), "values": {"label": l}}));
    }
    ids
}
/// What `disable` took comes back with `enable`, and nothing else: a node that a person switched off stays off.
#[test]
fn a_grade_comes_back_as_it_was() {
    let r = Rig::new();
    let ids = abc(&r, 51);
    let node = |k: usize| format!("node:51/{}", ids[k]);
    let set = |k: usize, on: bool| r.ok("grade_node", json!({"op": "set", "node": node(k), "values": {"enabled": on}}));
    let all = |op: &str| r.ok("grade", json!({"op": op, "clips": ["clip:51"]}));
    set(1, false);
    all("disable");
    assert!(on(&r, 51).is_empty());
    let said = all("enable");
    assert_eq!(on(&r, 51), ["a", "c"], "b was off before");
    assert!(said.get("warnings").is_none(), "{said}");
    // twice is once
    all("disable");
    all("disable");
    all("enable");
    assert_eq!(on(&r, 51), ["a", "c"]);
    // the step back brings the memory back, too
    all("disable");
    all("enable");
    r.ok("history", json!({"op": "undo"}));
    assert!(on(&r, 51).is_empty());
    all("enable");
    assert_eq!(on(&r, 51), ["a", "c"]);
    // what somebody did to a node in between counts
    all("disable");
    set(1, true);
    assert_eq!(on(&r, 51), ["b"]);
    all("enable");
    assert_eq!(on(&r, 51), ["a", "b", "c"]);
    all("disable");
    r.ok("param_set", json!({"target": node(2), "values": {"enabled": true}}));
    r.ok("param_set", json!({"target": node(2), "values": {"enabled": false}}));
    all("enable");
    assert_eq!(on(&r, 51), ["a", "b"], "c was switched off by itself after the whole");
    // a grade that went off with nothing on comes back with nothing on
    set(0, false);
    set(1, false);
    all("disable");
    let said = all("enable");
    assert!(on(&r, 51).is_empty(), "{said}");
    // a copy remembers as well, a file too
    set(0, true);
    all("disable");
    r.ok("grade", json!({"op": "apply", "from": "clip:51", "clips": ["clip:52"]}));
    r.ok("grade", json!({"op": "enable", "clips": ["clip:52"]}));
    assert_eq!(on(&r, 52), ["a"]);
    let text = serde_json::to_string(&*r.grade(51)).unwrap();
    let mut back: Grade = serde_json::from_str(&text).unwrap();
    assert_eq!(back, *r.grade(51));
    assert!(back.switch_on().is_empty() && back.nodes.iter().map(|n| n.enabled).eq([true, false, false]));
    // nothing of it stays in a grade that is on
    all("enable");
    let text = serde_json::to_string(&*r.grade(51)).unwrap();
    assert!(!text.contains("held") && !text.contains("\"off\""), "{text}");
}
/// Projects of older versions have no memory: what is all off goes on and is said; what is on stays as it is and is said.
#[test]
fn a_grade_without_memory_says_what_it_does() {
    let r = Rig::new();
    let ids = abc(&r, 51);
    abc(&r, 52);
    for id in &ids {
        r.ok("grade_node", json!({"op": "set", "node": format!("node:51/{id}"), "values": {"enabled": false}}));
    }
    let b = r.grade(52).nodes[1].id;
    r.ok("grade_node", json!({"op": "set", "node": format!("node:52/{b}"), "values": {"enabled": false}}));
    let said = r.ok("grade", json!({"op": "enable", "clips": ["clip:51", "clip:52", "clip:53"]}))["warnings"].to_string();
    assert_eq!((on(&r, 51), on(&r, 52)), (vec!["a".to_string(), "b".into(), "c".into()], vec!["a".to_string(), "c".into()]));
    assert!(ids.iter().all(|i| said.contains(&format!("node:51/{i}"))), "{said}");
    assert!(said.contains(&format!("node:52/{b}")) && !said.contains(&format!("node:52/{}", r.grade(52).nodes[0].id)), "{said}");
    assert!(r.clip(53).grade.is_none(), "a clip without a grade gets none");
}
/// A node may be said by its address wherever a node is said.
#[test]
fn nodes_have_addresses_in_every_operation() {
    let r = Rig::new();
    let ids = abc(&r, 51);
    let other = abc(&r, 52);
    let at = format!("node:51/{}", ids[1]);
    let pts = json!([[0.0, 0.1], [1.0, 0.9]]);
    let curve = |r: &Rig, k: usize| r.grade(51).nodes[k].curves.g.clone();
    for (how, args) in [
        ("with its clip", json!({"op": "set_curve", "clip": "clip:51", "node": at, "curve": "g", "points": pts})),
        ("with its clips", json!({"op": "set_curve", "clips": ["clip:51"], "node": at, "curve": "g", "points": pts})),
        ("alone", json!({"op": "set_curve", "node": at, "curve": "g", "points": pts})),
        ("as a number", json!({"op": "set_curve", "clip": "clip:51", "node": ids[1], "curve": "g", "points": pts})),
    ] {
        r.ok("grade", args);
        assert_eq!((curve(&r, 0).len(), curve(&r, 1).len(), curve(&r, 2).len()), (0, 2, 0), "{how}");
        r.ok("grade", json!({"op": "reset", "node": at}));
        assert_eq!(curve(&r, 1).len(), 0, "{how}: reset");
    }
    for args in [json!({"op": "apply", "node": at, "lut": "builtin:noir"}), json!({"op": "apply", "clips": ["clip:51"], "node": at, "lut": "builtin:noir"})] {
        r.ok("lut", args);
        let l: Vec<bool> = r.grade(51).nodes.iter().map(|n| !n.lut.is_empty()).collect();
        assert_eq!(l, [false, true, false]);
        r.ok("grade", json!({"op": "reset", "node": at}));
    }
    r.ok("grade", json!({"op": "look", "node": at, "lut": "builtin:noir"}));
    assert_eq!((r.grade(51).pipeline.look.as_str(), r.grade(52).pipeline.look.as_str()), ("builtin:noir", ""));
    // two clips that contradict each other, and what is not there
    let e = r.err("grade", json!({"op": "set_curve", "clip": "clip:52", "node": at, "curve": "g", "points": pts}));
    assert!(e.contains(&at) && e.contains("clip:52"), "{e}");
    assert!(r.err("grade", json!({"op": "set_curve", "node": "node:51/9999", "curve": "g", "points": pts})).contains("node"));
    let before = r.grade(52);
    assert!(r.err("lut", json!({"op": "apply", "clips": ["clip:51", "clip:52"], "node": format!("node:52/{}", other[0]), "lut": "builtin:noir"})).contains("clip:51"));
    assert_eq!(before, r.grade(52));
}
