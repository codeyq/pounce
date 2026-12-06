//! One value, one number (ui-spec G-52a): contrast and saturation of a node are said as how much more or less of it there is, −100..700 with
//! 0 = as it is, by `photo op=edit`, `param_set`, `param_get`, keyframes, Why, the node of `grade op=get` and expressions alike; the project file
//! keeps the factor about 1 that it kept, and the picture is the same whichever way the number came.
mod cutting;
mod photos;
use photos::*;
use pn_base::Time;
use pn_model::schemas;
use serde_json::{Value, json};

struct One {
    d: Desk,
    clip: String,
    /// The node of the photo that its edits go to.
    node: String,
}
impl One {
    fn new(name: &str) -> One {
        let d = desk(name);
        let clip = d.album(&[USUAL]).remove(0);
        d.f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"exposure": 0.1}}));
        let id = pn_commands::id_of(&json!(clip)).unwrap();
        let p = d.f.app.project();
        let c = p.sequences.values().find_map(|s| s.clip(id)).unwrap().clone();
        let n = c.grade.as_ref().unwrap().nodes.iter().find(|n| n.label.is_empty()).unwrap().id;
        One { node: format!("node:{id}/{n}"), d, clip }
    }
    /// What the node keeps.
    fn kept(&self, k: &str) -> f32 {
        let id = pn_commands::id_of(&json!(self.clip)).unwrap();
        let p = self.d.f.app.project();
        let c = p.sequences.values().find_map(|s| s.clip(id)).unwrap().clone();
        let n = c.grade.as_ref().unwrap().nodes.iter().find(|n| format!("node:{id}/{}", n.id) == self.node).unwrap().clone();
        n.params.f(schemas::node(), schemas::node().find(k).unwrap(), Time::ZERO)
    }
    /// A command on the album's timeline.
    fn call(&self, tool: &str, mut a: Value) -> Value {
        a["timeline"] = json!("A");
        self.d.f.call(tool, a)
    }
    fn get(&self, k: &str) -> Value {
        self.call("param_get", json!({"target": self.node}))["values"][k].clone()
    }
    fn set(&self, values: Value) -> Value {
        self.call("param_set", json!({"target": self.node, "values": values}))
    }
    fn edit(&self, values: Value) -> Value {
        self.d.f.call("photo", json!({"op": "edit", "ids": [self.clip], "values": values}))
    }
}
fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 1e-4, "{what}: {a} instead of {b}");
}
/// The same number by `photo op=edit` and by `param_set` is the same factor in the node and the same picture; `param_get` answers it; the file keeps
/// the factor; a change is one step.
#[test]
fn a_number_is_the_same_by_every_way() {
    let o = One::new("one-number");
    let r = o.edit(json!({"contrast": 20, "saturation": -30}));
    near(o.kept("contrast"), 1.2, "photo op=edit contrast 20");
    near(o.kept("saturation"), 0.7, "photo op=edit saturation -30");
    assert!(r["numbers"]["contrast"].as_str().is_some_and(|t| t.contains("-100..700") && t.contains("0 = as it is")), "{r}");
    assert_eq!((o.get("contrast").as_f64(), o.get("saturation").as_f64()), (Some(20.0), Some(-30.0)), "param_get speaks the number of the page");
    let by_photo = o.d.out("by-photo");
    // the same by param_set, after the node was taken back to what it was
    o.edit(json!({"contrast": 0, "saturation": 0}));
    near(o.kept("contrast"), 1.0, "0 = as it is");
    let n = o.d.f.app.engine.doc.history().len();
    let r = o.set(json!({"contrast": 20, "saturation": -30}));
    assert_eq!(o.d.f.app.engine.doc.history().len(), n + 1, "one step");
    near(o.kept("contrast"), 1.2, "param_set contrast 20");
    near(o.kept("saturation"), 0.7, "param_set saturation -30");
    assert!(r["numbers"]["saturation"].as_str().is_some_and(|t| t.contains("-100..700")), "{r}");
    let by_set = o.d.out("by-set");
    let apart = by_photo[0].0.px.iter().zip(&by_set[0].0.px).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(apart < 1e-6 && (by_photo[0].1 - by_set[0].1).abs() < 1e-6, "the same picture: {apart}");
    // the file keeps the factor
    let file: String = pn_model::serialize::plain_bytes(&o.d.f.app.project(), None).unwrap().chars().filter(|c| !c.is_whitespace()).collect();
    let at = file.find("\"contrast\"").map_or(0, |i| i.saturating_sub(80));
    assert!(file.contains("\"contrast\":1.2") && file.contains("\"saturation\":0.7"), "the file keeps the factor: {}", &file[at..(at + 300).min(file.len())]);
    assert!(!file.contains("\"contrast\":20"), "and not the number that is spoken");
    // undo is one step
    o.d.f.undo();
    near(o.kept("contrast"), 1.0, "undone");
    assert_eq!(o.get("contrast").as_f64().unwrap_or(0.0), 0.0, "as it is");
    // relative, by the number that is spoken
    o.set(json!({"contrast": 10}));
    o.set(json!({"contrast": {"add": 5}}));
    near(o.kept("contrast"), 1.15, "10 and 5 more");
    o.set(json!({"contrast": {"mul": 2}}));
    near(o.kept("contrast"), 1.3, "twice 15");
    // what param_get says of the parameter
    let all = o.call("param_get", json!({"target": o.node, "params": ["contrast"], "all": true}));
    let d = &all["params"][0];
    assert_eq!((d["min"].as_f64(), d["max"].as_f64(), d["default"].as_f64(), d["value"].as_f64()), (Some(-100.0), Some(700.0), Some(0.0), Some(30.0)), "{all}");
    // (the range that it says is the range that min and max say, spoken once)
    assert!(d["note"].as_str().is_some_and(|t| t.starts_with("-100..700, 0 = as it is, -100 = none") && t.contains("the slider goes -100..100")), "{all}");
}
/// What is outside is said in the number that is spoken; a number of earlier versions, which meant a factor, is what it says now and that is told.
#[test]
fn ranges_and_old_factors_are_said() {
    let o = One::new("one-range");
    let r = o.set(json!({"contrast": 900}));
    near(o.kept("contrast"), 8.0, "at its end");
    let c = &r["clamped"][0];
    assert_eq!((c["asked"].as_f64(), c["set"].as_f64(), c["range"][0].as_f64(), c["range"][1].as_f64()), (Some(900.0), Some(700.0), Some(-100.0), Some(700.0)), "{r}");
    let r = o.set(json!({"saturation": 1.2}));
    near(o.kept("saturation"), 1.012, "1.2 more");
    assert!(r.to_string().contains("a factor of 1.2 is 20"), "{r}");
    let r = o.edit(json!({"contrast": 0.8}));
    near(o.kept("contrast"), 1.008, "photo op=edit: one meaning for a number");
    assert!(r.to_string().contains("a factor of 0.8 is -20"), "{r}");
    o.edit(json!({"contrast": 700}));
    near(o.kept("contrast"), 8.0, "photo op=edit takes what the node can have");
    let e = o.d.f.no("photo", json!({"op": "edit", "ids": [o.clip], "values": {"saturation": 701}}));
    assert!(e.contains("-100..700"), "{e}");
}
/// Keyframes, Why, the node of `grade op=get` and an expression speak the same number.
#[test]
fn keys_why_nodes_and_expressions_speak_it() {
    let o = One::new("one-keys");
    let f = &o;
    f.call("keyframe", json!({"op": "add", "target": o.node, "param": "contrast", "at": 0, "value": 10}));
    near(o.kept("contrast"), 1.1, "a key of 10");
    let l = f.call("keyframe", json!({"op": "list", "target": o.node, "param": "contrast"}));
    assert_eq!(l["value"]["keys"][0]["v"].as_f64(), Some(10.0), "{l}");
    f.call("keyframe", json!({"op": "edit", "edits": [{"target": o.node, "param": "contrast", "at": 0, "v": 25}]}));
    near(o.kept("contrast"), 1.25, "edited to 25");
    let w = f.call("param_get", json!({"target": o.node, "params": ["contrast"], "why": true}));
    let chain = w["why"]["contrast"].to_string();
    assert!(chain.contains("25") && !chain.contains("1.25"), "{w}");
    f.call("keyframe", json!({"op": "clear", "target": o.node, "param": "contrast"}));
    o.set(json!({"saturation": -30}));
    let id = pn_commands::id_of(&json!(o.clip)).unwrap();
    let g = f.call("grade", json!({"op": "get", "clip": o.clip}));
    let n: pn_base::Id = o.node.rsplit('/').next().unwrap().parse().unwrap();
    let node = g["grades"].as_array().into_iter().flatten().flat_map(|x| x["nodes"].as_array().unwrap()).find(|x| x["id"] == json!(n)).unwrap_or_else(|| panic!("{g}")).clone();
    assert_eq!(node["values"]["saturation"].as_f64(), Some(-30.0), "{node}");
    // an expression reads and gives the number that is spoken
    f.call("link", json!({"op": "set", "target": format!("{}.contrast", o.node), "expression": format!("@{}.saturation + 10", o.node)}));
    let p = o.d.f.app.project();
    let (s, c) = p.sequences.values().find_map(|s| s.clip(id).map(|c| (s.clone(), c.clone()))).unwrap();
    let v = pn_model::links::Eval::new(&p, &s).value(pn_model::links::Owner::Node(c.id, n), "contrast", c.start);
    match v {
        Ok(pn_model::expr::Val::Num(x, _)) => assert!((x[0] - 0.8).abs() < 1e-6, "-30 + 10 = -20, a factor of 0.8: {}", x[0]),
        x => panic!("{x:?}"),
    }
}
