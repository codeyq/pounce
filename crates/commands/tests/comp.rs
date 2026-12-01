//! Compositions, links, outlines, free curves through commands: what they make, what is refused, what one undo takes back.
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
        let solid = |id: Id, i: i64| Arc::new(Clip { id, name: format!("Shot {id}"), kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * i, dur: Time::SECOND, ..Default::default() });
        let top = Clip { id: 61, name: "Title".into(), kind: ClipKind::Title, start: Time::ZERO, dur: Time::SECOND * 3, ..Default::default() };
        let id = p.add_sequence(Sequence {
            name: "T".into(),
            width: 640,
            height: 360,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(Track { id: 5, clips: (0..3).map(|i| solid(51 + i as Id, i)).collect(), ..Default::default() }), Arc::new(Track { id: 6, clips: vec![Arc::new(top)], ..Default::default() })],
            ..Default::default()
        });
        p.active_sequence = id;
        Rig(App::new(Engine::with(Document::new(p))))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.0.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// One step that one undo takes back, to the byte.
    fn step(&self, tool: &str, a: Value) -> Value {
        let before = self.bytes();
        let out = self.ok(tool, a.clone());
        let after = self.bytes();
        assert!(before != after, "{tool} {a} changed nothing");
        self.ok("history", json!({"op": "undo"}));
        assert!(self.bytes() == before, "{tool} {a}: undo is not exact");
        self.ok("history", json!({"op": "redo"}));
        assert!(self.bytes() == after, "{tool} {a}: redo is not exact");
        out
    }
    fn err(&self, tool: &str, a: Value) -> String {
        match self.0.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn p(&self) -> ProjectRef {
        self.0.engine.doc.snapshot()
    }
    fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&*self.p()).unwrap()
    }
    fn node(&self, a: &str) -> comp::CompNode {
        let (c, n) = a.strip_prefix("comp:").unwrap().split_once('/').unwrap();
        self.p().comp(c.parse().unwrap()).unwrap().find(n.parse().unwrap()).unwrap().clone()
    }
    /// The clip that a composition is on.
    fn card(&self, comp: &str) -> Id {
        self.p().comp_users(comp[5..].parse().unwrap())[0].1
    }
    fn video(&self, id: Id) -> ClipRef {
        self.p().active().unwrap().clip(id).unwrap().clone()
    }
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_else(|| panic!("{v}")).to_string()
}
/// A composition of the title, with a merge over a colour.
fn made(r: &Rig) -> (String, String, String) {
    let o = r.step("comp", json!({"op": "create", "clips": ["clip:61"], "name": "Card"}));
    let c = text(&o["comp"]);
    let color = text(&r.step("comp", json!({"op": "add", "comp": c, "kind": "color", "values": {"color": "#204080"}}))["node"]);
    let out = r.p().comp(c[5..].parse().unwrap()).unwrap().output;
    let merge = text(&r.step("comp", json!({"op": "add", "comp": c, "kind": "merge", "to": 0}))["node"]);
    r.step("comp", json!({"op": "connect", "comp": c, "from": color, "to": merge, "port": "bg"}));
    r.step("comp", json!({"op": "connect", "comp": c, "from": out, "to": merge, "port": "fg"}));
    (c, color, merge)
}
#[test]
fn compositions_are_made_wired_and_taken_back() {
    let r = Rig::new();
    let (c, color, merge) = made(&r);
    let id: Id = c[5..].parse().unwrap();
    let g = r.p().comp(id).unwrap().clone();
    assert_eq!((g.name.as_str(), format!("comp:{id}/{}", g.output)), ("Card", merge.clone()));
    // the graph reads back as it was built, with ports by name
    let got = r.ok("comp", json!({"op": "get", "comp": c}));
    let m = got["nodes"].as_array().unwrap().iter().find(|n| n["node"] == merge.as_str()).unwrap_or_else(|| panic!("{got}")).clone();
    assert_eq!(m["kind"], "merge");
    assert_eq!(format!("{c}/{}", m["inputs"]["bg"]), color, "{m}");
    // parameters like those of everything else
    r.step("param_set", json!({"target": merge, "values": {"opacity": 40, "blend": "screen", "enabled": false, "label": "Top"}}));
    let n = r.node(&merge);
    assert_eq!((n.params.float(n.schema().unwrap(), "opacity", Time::ZERO), n.enabled, n.label.as_str()), (40.0, false, "Top"));
    r.step("keyframe", json!({"op": "add", "target": merge, "param": "opacity", "at": "00:00:01:00", "value": 90}));
    assert_eq!(r.node(&merge).params.keys("opacity").unwrap().len(), 1);
    // what cannot be says why, and changes nothing
    let before = r.bytes();
    assert!(r.err("comp", json!({"op": "connect", "comp": c, "from": merge, "to": merge, "port": "bg"})).contains("circle"));
    assert!(r.err("comp", json!({"op": "connect", "comp": c, "from": color, "to": merge, "port": "nope"})).contains("bg"));
    let mask = text(&r.ok("comp", json!({"op": "add", "comp": c, "kind": "mask.ellipse"}))["node"]);
    assert!(r.err("comp", json!({"op": "connect", "comp": c, "from": mask, "to": merge, "port": "bg"})).contains("Set Alpha"));
    r.ok("history", json!({"op": "undo"}));
    assert!(r.bytes() == before);
    assert!(r.err("comp", json!({"op": "add", "comp": c, "kind": "mergge"})).contains("merge"));
    assert!(r.err("comp", json!({"op": "delete", "comp": c})).contains("clip"));
    // groups, a published parameter, and a clip that sets it
    let blur = text(&r.step("comp", json!({"op": "add", "comp": c, "kind": "fx.gaussian_blur", "after": color}))["node"]);
    assert_eq!(r.node(&merge).inputs[0], r.node(&blur).id);
    let group = text(&r.step("comp", json!({"op": "group", "comp": c, "nodes": [color, blur], "name": "Back"}))["node"]);
    assert!(r.node(&group).inner.is_some());
    r.step("comp", json!({"op": "publish", "comp": c, "node": merge, "param": "opacity", "name": "Strength"}));
    let p = r.ok("param_get", json!({"target": format!("generator:{}", r.card(&c)), "all": true}));
    assert!(p.to_string().contains("Strength"), "{p}");
    r.step("comp", json!({"op": "ungroup", "comp": c, "node": group}));
    // copies
    let n = r.step("comp", json!({"op": "duplicate", "comp": c, "nodes": [merge]}));
    assert_eq!(n["nodes"].as_array().unwrap().len(), 1);
    r.ok("comp", json!({"op": "copy", "comp": c, "nodes": [color, merge]}));
    assert_eq!(r.step("comp", json!({"op": "paste", "comp": c}))["nodes"].as_array().unwrap().len(), 2);
    r.step("comp", json!({"op": "remove", "comp": c, "nodes": [merge]}));
    // saved and read again it is the same project
    let p = r.p();
    let s = serde_json::to_string(&*p).unwrap();
    let back: Project = serde_json::from_str(&s).unwrap();
    assert!(serde_json::to_string(&back).unwrap() == s);
}
#[test]
fn a_composition_shared_by_two_clips_becomes_one_of_its_own() {
    let r = Rig::new();
    let c = text(&r.step("comp", json!({"op": "effect", "clip": "clip:51", "name": "Look"}))["comp"]);
    r.step("comp", json!({"op": "effect", "clip": "clip:52", "comp": c}));
    let id: Id = c[5..].parse().unwrap();
    assert_eq!(r.p().comp_users(id).len(), 2);
    let fx = r.video(52).fx[0].id;
    r.step("comp", json!({"op": "unique", "clip": "clip:52", "fx": format!("fx:{fx}")}));
    assert_eq!(r.p().comp_users(id).len(), 1);
    assert_ne!(r.video(52).fx[0].comp, id);
    // copies of a clip share, and what is pasted into another project brings its composition
    r.ok("edit", json!({"op": "copy", "clips": ["clip:51"]}));
    r.ok("edit", json!({"op": "paste", "at": "00:00:05:00"}));
    assert_eq!(r.p().comp_users(id).len(), 2);
}
#[test]
fn links_follow_and_say_what_is_wrong() {
    let r = Rig::new();
    let (_, color, merge) = made(&r);
    assert!(r.ok("link", json!({"op": "help"}))["functions"].to_string().contains("sin"));
    r.step("param_set", json!({"target": "clip:51", "values": {"opacity": 30}}));
    r.step("link", json!({"op": "set", "target": format!("{merge}.opacity"), "expression": "@clip:51.opacity * 2"}));
    let l = r.ok("link", json!({"op": "list", "target": merge}));
    assert!(l.to_string().contains("60"), "{l}");
    // the link follows what it reads
    r.step("param_set", json!({"target": "clip:51", "values": {"opacity": 10}}));
    let l = r.ok("link", json!({"op": "list", "target": merge}));
    assert!(l.to_string().contains("20"), "{l}");
    assert!(r.ok("link", json!({"op": "list", "target": "clip:51.opacity"})).to_string().contains(&merge), "who depends on it");
    // as a value, too
    r.step("param_set", json!({"target": "clip:52", "values": {"rotation": {"link": "time * 90"}}}));
    let got = r.ok("param_get", json!({"target": "clip:52", "params": ["rotation"]}));
    assert!(got.to_string().contains("time * 90"), "{got}");
    // refused: circles, things that are not there, what has no number
    let e = r.err("link", json!({"op": "set", "target": "clip:51.opacity", "expression": format!("@{merge}.opacity")}));
    assert!(e.contains("circle"), "{e}");
    for (x, why) in [("@clip:9999.opacity", "9999"), ("sin(", ""), ("@clip:51.nothing", "nothing"), ("1 +* 2", "")] {
        let e = r.err("link", json!({"op": "set", "target": format!("{color}.color"), "expression": x}));
        assert!(e.contains(why), "{x}: {e}");
    }
    assert!(r.err("link", json!({"op": "set", "target": "track:V1.volume", "expression": "1"})).len() > 5);
    // a check changes nothing
    let before = r.bytes();
    let v = r.ok("link", json!({"op": "check", "target": format!("{merge}.opacity"), "expression": "@clip:51.opacity + 5"}));
    assert!(v.to_string().contains("15"), "{v}");
    assert!(r.bytes() == before);
    // what is read goes away: the own value is used and the list says so
    r.step("link", json!({"op": "set", "target": "clip:52.zoom", "expression": "vec(@clip:53.opacity, 1)"}));
    r.ok("edit", json!({"op": "delete", "clips": ["clip:53"]}));
    let l = r.ok("link", json!({"op": "list", "target": "clip:52"}));
    assert!(l.to_string().contains("53"), "{l}");
}
#[test]
fn a_link_that_is_removed_leaves_a_value() {
    let r = Rig::new();
    let (_, _, merge) = made(&r);
    let at = |v: f64| (r.node(&merge).params.float(r.node(&merge).schema().unwrap(), "opacity", Time::ZERO) as f64 - v).abs() < 1e-4;
    r.step("param_set", json!({"target": merge, "values": {"opacity": 70}}));
    r.step("link", json!({"op": "set", "target": format!("{merge}.opacity"), "expression": "20 + 5"}));
    r.step("link", json!({"op": "remove", "target": format!("{merge}.opacity")}));
    assert!(at(70.0));
    r.step("link", json!({"op": "set", "target": format!("{merge}.opacity"), "expression": "20 + 5"}));
    r.step("link", json!({"op": "remove", "target": format!("{merge}.opacity"), "bake": true}));
    assert!(at(25.0));
    assert!(!r.node(&merge).params.has_links());
}
#[test]
fn outlines_have_points_handles_and_keyed_states() {
    let r = Rig::new();
    let (c, _, merge) = made(&r);
    let m = text(&r.step("comp", json!({"op": "add", "comp": c, "kind": "mask.path"}))["node"]);
    r.step("comp", json!({"op": "connect", "comp": c, "from": m, "to": merge, "port": "mask"}));
    let s = r.step("comp", json!({"op": "shape_add", "comp": c, "node": m, "shape": "path", "points": [[0.2, 0.2], [0.8, 0.2], [0.5, 0.8]]}))["shape"].to_string();
    r.step("comp", json!({"op": "shape_set", "comp": c, "node": m, "shape": s, "points": [[0.2, 0.2], [0.8, 0.2], [0.5, 0.8]], "smooth": true}));
    r.step("comp", json!({"op": "shape_set", "comp": c, "node": m, "shape": s, "points": [[0.1, 0.2], [0.8, 0.2], [0.5, 0.8]], "key": true, "at": "00:00:00:00"}));
    r.step("comp", json!({"op": "shape_set", "comp": c, "node": m, "shape": s, "points": [[0.4, 0.2], [0.8, 0.2], [0.5, 0.8]], "key": true, "at": "00:00:01:00"}));
    let sh = r.node(&m).shapes[0].clone();
    assert!(sh.animated());
    assert!((sh.at(Time::SECOND / 2)[0].p[0] - 0.25).abs() < 1e-4, "halfway: {:?}", sh.at(Time::SECOND / 2)[0]);
    r.step("comp", json!({"op": "shape_set", "comp": c, "node": m, "shape": s, "feather": [4, 12], "opacity": 0.5, "invert": true}));
    r.step("comp", json!({"op": "shape_add", "comp": c, "node": m, "shape": "ellipse", "op_with": "subtract"}));
    assert_eq!(r.node(&m).shapes.len(), 2);
    r.step("comp", json!({"op": "shape_remove", "comp": c, "node": m, "shape": s}));
    assert_eq!(r.node(&m).shapes.len(), 1);
    assert!(r.err("comp", json!({"op": "shape_add", "comp": c, "node": merge, "shape": "ellipse"})).len() > 5);
    assert!(r.err("comp", json!({"op": "shape_add", "comp": c, "node": m, "shape": "path", "points": [[0.2, 0.2]]})).contains("point"));
}
#[test]
fn curves_are_free_smooth_and_keep_their_shape() {
    let r = Rig::new();
    let set = |t: &str, v: Value| r.step("keyframe", json!({"op": "add", "target": "clip:61", "param": "position", "at": t, "value": v}));
    set("00:00:00:00", json!([0, 0]));
    set("00:00:01:00", json!([200, 100]));
    set("00:00:02:00", json!([0, 200]));
    let pos = |t: f64| r.video(61).video.value(schemas::clip_video(), "position", Time::from_secs(t));
    let line = pos(0.4);
    // a free curve that starts as the line it was
    r.step("keyframe", json!({"op": "ease", "target": "clip:61", "param": "position", "at": "00:00:00:00", "interp": "spline"}));
    assert!((pos(0.4)[0] - line[0]).abs() < 1e-3, "{:?} {line:?}", pos(0.4));
    r.step("keyframe", json!({"op": "ease", "target": "clip:61", "param": "position", "at": "00:00:00:00", "handles": {"out": [0, 80], "in": [null, 0]}}));
    assert!(pos(0.4)[1] > line[1] + 5.0);
    // a key put into it changes nothing
    let curve: Vec<[f32; 4]> = (0..=50).map(|i| pos(i as f64 * 0.04)).collect();
    r.step("keyframe", json!({"op": "edit", "edits": [{"target": "clip:61", "param": "position", "at": "00:00:00:10", "add": true}]}));
    for (i, v) in curve.iter().enumerate() {
        let now = pos(i as f64 * 0.04);
        assert!((0..2).all(|c| (now[c] - v[c]).abs() < 0.02), "{i}: {now:?} {v:?}");
    }
    // smooth: the tangent at the middle key is the same from both sides
    r.step("keyframe", json!({"op": "smooth", "target": "clip:61", "param": "position", "path": true}));
    let v = |t: f64| {
        let (a, b) = (pos(t - 0.002), pos(t + 0.002));
        ((b[0] - a[0]), (b[1] - a[1]))
    };
    let (l, q) = (v(0.99), v(1.01));
    let dot = (l.0 * q.0 + l.1 * q.1) / (l.0.hypot(l.1) * q.0.hypot(q.1));
    assert!(dot > 0.97, "the path has no corner at its key: {dot}");
    let ease = r.err("keyframe", json!({"op": "ease", "target": "clip:61", "param": "position", "at": "00:00:00:00", "interp": "wavy"}));
    assert!(ease.contains("spline"), "{ease}");
    assert!(r.err("keyframe", json!({"op": "smooth", "target": "clip:61", "param": "opacity"})).contains("two keyframes"));
}
#[test]
fn macros_are_files_and_come_back_as_groups() {
    let r = Rig::new();
    let (c, color, merge) = made(&r);
    let group = text(&r.ok("comp", json!({"op": "group", "comp": c, "nodes": [color, merge], "name": "Card back"}))["node"]);
    r.ok("comp", json!({"op": "publish", "comp": c, "node": merge, "param": "opacity", "name": "Amount"}));
    let name = format!("test {}", std::process::id());
    let saved = r.ok("comp", json!({"op": "macro_save", "comp": c, "node": group, "name": name}));
    let path = text(&saved["path"]);
    assert!(r.ok("comp", json!({"op": "macro_list"})).to_string().contains(&name));
    let other = Rig::new();
    let (c2, ..) = made(&other);
    let n = text(&other.step("comp", json!({"op": "macro_add", "comp": c2, "path": path}))["node"]);
    let g = other.node(&n);
    assert_eq!((g.kind.as_str(), g.inner.as_ref().unwrap().nodes.len()), ("group", r.node(&group).inner.as_ref().unwrap().nodes.len()));
    assert!(std::fs::metadata(&path).is_ok());
    std::fs::remove_file(path).unwrap();
}
#[test]
fn graphics_are_compositions_with_settings() {
    let r = Rig::new();
    let l = r.ok("generator", json!({"op": "list"}));
    assert_eq!(l["types"].as_array().unwrap().len(), 7, "{l}");
    for (i, t) in ["shape", "callout.arrow", "callout.circle", "callout.box", "callout.counter", "callout.progress"].iter().enumerate() {
        let o = r.step("generator", json!({"op": "add", "type": t, "at": "00:00:00:00", "dur": "00:00:04:00"}));
        let id: Id = text(&o["clip"])[5..].parse().unwrap();
        let c = r.video(id);
        assert_eq!((c.kind, c.dur), (ClipKind::Comp, Time::SECOND * 4), "{i} {t}");
        assert!(validate::validate(&r.p()).is_empty(), "{t}: {:?}", validate::validate(&r.p()));
        // every setting can be read and set like any parameter
        let p = r.ok("param_get", json!({"target": o["params"], "all": true}));
        assert!(!p.to_string().is_empty(), "{t}");
    }
    let o = r.step("generator", json!({"op": "add", "type": "shape", "at": "00:00:05:00", "values": {"type": "star", "sides": 7, "fill_color": "#ff0000"}}));
    let id: Id = text(&o["clip"])[5..].parse().unwrap();
    let c = r.video(id);
    let p = r.p();
    let s = links::own_schema(&p, &c).unwrap();
    assert_eq!(c.gen_params.value(s, "sides", Time::ZERO)[0], 7.0);
    assert!(r.err("generator", json!({"op": "add", "type": "shape", "values": {"points": 7}})).contains("sides"));
    assert!(r.err("generator", json!({"op": "add", "type": "callout.magnifier"})).len() > 5);
    let m = r.step("generator", json!({"op": "add", "type": "callout.magnifier", "clip": "clip:51", "values": {"looks_at": [0.3, 0.4]}}));
    assert_eq!(r.video(51).fx.len(), 1, "{m}");
    r.step("param_set", json!({"target": m["fx"], "values": {"enlargement": [3, 3]}}));
}
#[test]
fn counters_count_exactly() {
    let r = Rig::new();
    let o = r.ok("generator", json!({"op": "add", "type": "callout.counter", "at": "00:00:00:00", "dur": "00:00:05:00", "values": {"from": 1000, "to": 25000, "after": " km"}}));
    let comp = text(&o["comp"]);
    let p = r.p();
    let g = p.comp(comp[5..].parse().unwrap()).unwrap().clone();
    let number = g.nodes.iter().find(|n| n.kind == "text").unwrap().id;
    let shown = |at: &str| -> String {
        let v = r.ok("link", json!({"op": "list", "target": format!("{comp}/{number}"), "at": at}));
        v.to_string()
    };
    assert!(shown("00:00:00:00").contains("1,000 km"), "{}", shown("00:00:00:00"));
    assert!(shown("00:00:02:00").contains("25,000 km"), "{}", shown("00:00:02:00"));
    // shorter or longer, the end value stands before the end, and the beginning takes its time
    r.ok("param_set", json!({"target": o["params"], "values": {"to": 50}}));
    assert!(shown("00:00:03:00").contains("50 km"));
}
#[test]
fn a_template_is_its_source() {
    let r = Rig::new();
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/templates");
    std::fs::create_dir_all(&dir).unwrap();
    let path = |n: &str| dir.join(format!("{n}-{}.pouncetemplate", std::process::id())).to_string_lossy().to_string();
    // a title with runs
    r.ok("title", json!({"op": "set", "clips": ["clip:61"], "text": "Hello world", "values": {"size": 90}, "runs": [{"from": 0, "to": 5, "weight": 800, "color": [1, 0, 0, 1]}]}));
    let t = path("title");
    r.ok("title", json!({"op": "template_save", "clip": "clip:61", "path": t}));
    let n = text(&r.step("title", json!({"op": "template_apply", "path": t, "at": "00:00:06:00"}))["clip"]);
    let (a, b) = (r.video(61), r.video(n[5..].parse().unwrap()));
    assert!(a.gen_params == b.gen_params && a.runs == b.runs && a.video == b.video && b.dur == a.dur);
    assert_eq!(b.name, "Hello world");
    // a composition with a published parameter, set on its clip
    let (c, _, merge) = made(&r);
    r.ok("comp", json!({"op": "publish", "comp": c, "node": merge, "param": "opacity", "name": "Strength"}));
    let card = r.card(&c);
    r.ok("param_set", json!({"target": format!("generator:{card}"), "values": {"strength": 35}}));
    let f = path("comp");
    r.ok("title", json!({"op": "template_save", "clip": format!("clip:{card}"), "path": f, "intro": "00:00:00:10", "outro": "00:00:00:05"}));
    let other = Rig::new();
    let o = other.step("title", json!({"op": "template_apply", "path": f, "at": "00:00:04:00", "dur": "00:00:08:00", "values": {"strength": 60}}));
    let x = other.video(text(&o["clip"])[5..].parse().unwrap());
    let p = other.p();
    let g = p.comp(x.comp).unwrap();
    assert_eq!(g.nodes.len(), r.p().comp(c[5..].parse().unwrap()).unwrap().nodes.len());
    let m = g.nodes.iter().find(|n| n.kind == "merge").unwrap();
    assert_eq!(m.params.float(m.schema().unwrap(), "opacity", Time::ZERO), 35.0, "what was set on the clip is what the template starts with");
    assert_eq!(x.gen_params.value(g.published_schema(), "strength", Time::ZERO)[0], 60.0);
    // beginning and end keep their time, the middle is stretched
    let t = |s: f64| links::comp_time(&p, &x, x.start + Time::from_secs(s)).secs();
    assert!((t(0.3) - 0.3).abs() < 1e-6 && (t(8.0 - 0.1) - (3.0 - 0.1)).abs() < 1e-6, "{} {}", t(0.3), t(7.9));
    let (mid, k) = links::comp_clock(&p, &x, x.start + Time::from_secs(4.0));
    assert!(mid.secs() > 0.4 && mid.secs() < 2.8 && k < 0.5, "{mid:?} {k}");
    assert!(validate::validate(&p).is_empty());
    // what is no template, or from later, is refused
    std::fs::write(path("bad"), b"{\"pounce\":\"template\",\"version\":9}").unwrap();
    assert!(other.err("title", json!({"op": "template_apply", "path": path("bad")})).contains("later"));
    assert!(other.err("title", json!({"op": "template_save", "clip": "clip:51", "path": path("no")})).contains("composition"));
    for n in ["title", "comp", "bad"] {
        std::fs::remove_file(path(n)).unwrap();
    }
}
#[test]
fn effects_have_outlines() {
    let r = Rig::new();
    r.ok("fx", json!({"op": "add", "target": "clip:51", "type": "gaussian_blur"}));
    let fx = format!("fx:{}", r.video(51).fx[0].id);
    let s = r.step("mask", json!({"op": "add", "target": fx, "shape": "ellipse", "feather": [0, 20]}))["shape"].as_u64().unwrap().to_string();
    r.step("mask", json!({"op": "set", "target": fx, "shape": s, "invert": true, "opacity": 0.5}));
    r.step("mask", json!({"op": "add", "target": fx, "shape": "path", "points": [[0.1, 0.1], [0.5, 0.1], [0.3, 0.6]], "smooth": true, "op_with": "subtract"}));
    r.step("mask", json!({"op": "place", "target": fx, "values": {"track_pos": [0.1, 0]}, "key": true, "at": "00:00:00:05"}));
    assert_eq!(r.video(51).fx[0].masks.len(), 2);
    assert!(r.video(51).fx[0].mask_params.animated("track_pos"));
    r.step("mask", json!({"op": "delete", "target": fx, "shape": s}));
    assert_eq!(r.video(51).fx[0].masks.len(), 1);
    assert!(r.err("mask", json!({"op": "add", "target": "fx:9999", "shape": "ellipse"})).contains("9999"));
    assert!(r.err("mask", json!({"op": "place", "target": fx, "values": {"center": [0, 0]}})).contains("track_pos"));
    // copies bring them along
    r.ok("edit", json!({"op": "copy", "clips": ["clip:51"]}));
    r.ok("edit", json!({"op": "paste_attributes", "clips": ["clip:52"], "what": ["fx"]}));
    assert_eq!(r.video(52).fx[0].masks.len(), 1);
}
#[test]
fn callouts_are_drawn_on_stand_and_leave() {
    for t in ["callout.arrow", "callout.circle", "callout.box", "callout.counter", "callout.progress"] {
        let r = Rig::new();
        for c in [51, 52, 53, 61] {
            r.ok("edit", json!({"op": "delete", "clips": [format!("clip:{c}")]}));
        }
        r.ok("generator", json!({"op": "add", "type": t, "at": "00:00:00:00", "dur": "00:00:06:00"}));
        let ink = |s: f64| -> f64 {
            let p = r.p();
            let q = p.active().unwrap().clone();
            let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(640, 360) };
            let img = r.0.engine.render_frame(&q, Time::from_secs(s), &o).unwrap();
            img.px.iter().filter(|c| c[0] > 0.1).count() as f64 / img.px.len() as f64
        };
        let (start, soon, mid, late, end) = (ink(0.0), ink(0.16), ink(3.0), ink(4.9), ink(5.96));
        eprintln!("{t}: start {start:.4}, 0.16 s {soon:.4}, middle {mid:.4}, 4.9 s {late:.4}, end {end:.4}");
        assert!(mid > 0.002, "{t}: it is there");
        assert!((mid - late).abs() < 0.002, "{t}: it stands until it leaves");
        if !t.contains("counter") && !t.contains("progress") {
            assert!(start < mid * 0.2 && soon > start && soon < mid * 0.98, "{t}: drawn on")
        }
        assert!(end < mid * 0.3, "{t}: gone")
    }
}
/// Values over wires, by command: what a control gives, what parameters take, what does not fit, and that a wire is cut like any other.
#[test]
fn data_wires_are_drawn_and_cut() {
    let r = Rig::new();
    let c = r.ok("comp", json!({"op": "create", "clips": ["clip:61"]}))["comp"].as_str().unwrap().to_string();
    let n = |kind: &str| r.ok("comp", json!({"op": "add", "comp": c, "kind": kind}))["node"].as_str().unwrap().to_string();
    let (k, t) = (n("control"), n("transform"));
    let id = |s: &str| s.rsplit('/').next().unwrap().parse::<u64>().unwrap();
    // what there is to connect
    let kinds = r.ok("comp", json!({"op": "kinds", "kind": "control"}));
    assert_eq!(kinds["gives"].as_array().unwrap().iter().map(|x| (x["out"].as_str().unwrap(), x["type"].as_str().unwrap())).collect::<Vec<_>>()[..5], [("value", "number"), ("a", "number"), ("b", "number"), ("c", "number"), ("point", "point")]);
    let kinds = r.ok("comp", json!({"op": "kinds", "kind": "transform"}));
    assert!(kinds["data_ports"].as_array().unwrap().iter().any(|x| x["port"] == "rotation" && x["takes"] == "data" && x["type"] == "number"), "{kinds}");
    assert!(kinds.get("gives").is_none());
    let o = r.step("comp", json!({"op": "connect", "comp": c, "from": k, "to": t, "port": "rotation"}));
    assert_eq!(o["link"], format!("@comp/{}.value", id(&k)));
    r.step("comp", json!({"op": "connect", "comp": c, "from": k, "to": t, "port": "center", "out": "point"}));
    let g = r.ok("comp", json!({"op": "get", "comp": c}));
    let row = g["nodes"].as_array().unwrap().iter().find(|x| x["node"] == json!(t)).unwrap().clone();
    assert_eq!(row["data"], json!({"rotation": {"from": id(&k), "out": "value"}, "center": {"from": id(&k), "out": "point"}}));
    // a picture port is a picture port, whatever else is asked for
    assert!(r.err("comp", json!({"op": "connect", "comp": c, "from": k, "to": t, "port": "mask", "out": "value"})).contains("data wires"));
    for (from, out, port, why) in [(&k, "color", "rotation", "takes a number"), (&k, "value", "flip_h", "takes a switch"), (&k, "value", "edge", "choice or a text"), (&t, "value", "rotation", "begins at a Control")] {
        assert!(r.err("comp", json!({"op": "connect", "comp": c, "from": from, "to": t, "port": port, "out": out})).contains(why), "{out} {port}");
    }
    assert!(r.err("comp", json!({"op": "connect", "comp": c, "from": k, "to": t, "port": "nothing"})).contains("no port"));
    // the value is the control's now
    r.ok("param_set", json!({"target": k, "values": {"value": 33}}));
    let v = r.ok("link", json!({"op": "list", "target": t}));
    assert!(v.to_string().contains("33"), "{v}");
    // cut
    r.step("comp", json!({"op": "disconnect", "comp": c, "to": t, "port": "rotation"}));
    assert!(r.node(&t).params.link("rotation").is_none() && r.node(&t).params.link("center").is_some());
    assert!(r.err("comp", json!({"op": "disconnect", "comp": c, "to": t, "port": "rotation"})).contains("no wire ends"));
}
/// A composition of its own: kept in a bin, put on a timeline as a generator as often as one likes, shared until a user wants a copy, reset to what it
/// was made as.
#[test]
fn compositions_are_kept_placed_shared_and_reset() {
    let r = Rig::new();
    let b = r.ok("media_set", json!({"op": "bin_create", "name": "Comps"}));
    let bin: Id = b["bin"].as_u64().unwrap_or_else(|| panic!("{b}"));
    let b = format!("bin:{bin}");
    let c = r.step("comp", json!({"op": "create", "name": "Lower third", "bin": b}))["comp"].as_str().unwrap().to_string();
    let cid: Id = c[5..].parse().unwrap();
    assert_eq!(r.p().comp(cid).unwrap().bin, bin);
    let l = r.ok("comp", json!({"op": "list"}));
    assert!(l["compositions"].as_array().unwrap().iter().any(|x| x["comp"] == json!(c) && x["bin"] == json!(b)), "{l}");
    assert!(r.err("comp", json!({"op": "create", "bin": "bin:999"})).contains("bin"));
    let n = r.ok("comp", json!({"op": "add", "comp": c, "kind": "color", "to": 0, "values": {"color": "#ff0000"}}))["node"].as_str().unwrap().to_string();
    // a generator: it has no media, any length, and plays where it lies
    let placed = |at: &str, dur: &str| -> Id {
        let o = r.step("place", json!({"source": {"kind": "comp", "comp": c, "duration": dur}, "mode": "on_top", "at": at}));
        o["video"][0].as_str().unwrap_or_else(|| panic!("{o}"))[5..].parse().unwrap()
    };
    let (x, y) = (placed("0f", "20f"), placed("30f", "100f"));
    let clip = |i: Id| r.p().active().unwrap().clip(i).unwrap().clone();
    assert_eq!((clip(x).kind, clip(x).comp, clip(x).media, clip(x).dur, clip(y).dur), (ClipKind::Comp, cid, 0, FrameRate::new(25, 1).from_frame(20), FrameRate::new(25, 1).from_frame(100)));
    let red = |t: i64| {
        let p = r.p();
        let s = p.active().unwrap().clone();
        pn_gpu::autorelease(|| r.0.engine.render_frame(&s, s.rate.from_frame(t), &pn_render::RenderOpts::new(64, 36)).unwrap().px[64 * 18 + 32])
    };
    for t in [0, 19, 30, 129] {
        let v = red(t);
        assert!(v[0] > 0.9 && v[1] < 0.05, "frame {t}: {v:?}");
    }
    // shared: an edit is seen on both; a copy of its own is not
    assert_eq!(r.p().comp_users(cid).len(), 2);
    r.ok("param_set", json!({"target": n, "values": {"color": "#0000ff"}}));
    assert!(red(5)[2] > 0.9 && red(40)[2] > 0.9, "both show what was changed");
    let own = r.step("comp", json!({"op": "unique", "clip": format!("clip:{y}")}))["comp"].as_str().unwrap().to_string();
    let m = r.p().comp(own[5..].parse().unwrap()).unwrap().nodes[0].id;
    r.ok("param_set", json!({"target": format!("{own}/{m}"), "values": {"color": "#00ff00"}}));
    assert!(red(5)[2] > 0.9 && red(40)[1] > 0.9, "now each its own");
    // reset: empty again, on its user too; the other keeps its work
    r.step("comp", json!({"op": "reset", "comp": c}));
    assert!(r.p().comp(cid).unwrap().nodes.is_empty() && r.p().comp(own[5..].parse().unwrap()).unwrap().nodes.len() == 1);
    assert!(red(40)[1] > 0.9);
    // one that was made of clips is those clips again
    let pic = || {
        let p = r.p();
        let s = p.active().unwrap().clone();
        pn_gpu::autorelease(|| r.0.engine.render_frame(&s, Time::SECOND * 5 / 2, &pn_render::RenderOpts::new(160, 90)).unwrap().px.clone())
    };
    r.ok("edit", json!({"op": "delete", "clips": [format!("clip:{x}"), format!("clip:{y}")]}));
    let before = pic();
    let o = r.ok("comp", json!({"op": "create", "clips": ["clip:53", "clip:61"]}));
    let c = o["comp"].as_str().unwrap().to_string();
    let nodes = r.p().comp(c[5..].parse().unwrap()).unwrap().nodes.clone();
    let k = r.ok("comp", json!({"op": "add", "comp": c, "kind": "gain", "values": {"exposure": -8}}))["node"].as_str().unwrap().to_string();
    let last = format!("{c}/{}", r.p().comp(c[5..].parse().unwrap()).unwrap().output);
    r.ok("comp", json!({"op": "connect", "comp": c, "from": last, "to": k, "port": "image"}));
    r.ok("comp", json!({"op": "connect", "comp": c, "from": k, "to": 0}));
    r.ok("comp", json!({"op": "remove", "comp": c, "nodes": [format!("{c}/{}", nodes[0].id)]}));
    assert!(pic() != before);
    let o = r.step("comp", json!({"op": "reset", "comp": c}));
    assert_eq!(o["nodes"], nodes.len());
    assert_eq!(r.p().comp(c[5..].parse().unwrap()).unwrap().nodes, nodes);
    let after = pic();
    let d = before.iter().zip(&after).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)).fold(0.0f32, f32::max);
    assert!(d < 0.008, "the stack of clips again: off by {d}");
}
/// What cannot be the same picture as a composition is refused with the reason, and nothing has changed; wanted all the same, it says what differs.
#[test]
fn a_composition_that_would_look_different_is_refused() {
    let r = Rig::new();
    // the title is screened, and what lies below it stays outside
    r.ok("param_set", json!({"target": "clip:61", "values": {"blend": "screen"}}));
    r.ok("track", json!({"op": "add", "kind": "video"}));
    r.ok("title", json!({"op": "add", "text": "Over", "at": "0", "dur": "1s", "track": "V3"}));
    let over = format!("clip:{}", r.p().seq(r.p().active_sequence).unwrap().video[2].clips[0].id);
    let before = r.bytes();
    let e = r.err("comp", json!({"op": "create", "clips": ["clip:61", over]}));
    assert!(e.contains("as a composition this would look different: clip:61 on V2 (screen) works on clip:51 on V1, which stays outside") && e.contains("force=true"), "{e}");
    assert!(r.bytes() == before);
    let o = r.step("comp", json!({"op": "create", "clips": ["clip:61", over], "force": true}));
    assert_eq!(o["differs"], json!(["clip:61 on V2 (screen) works on clip:51 on V1, which stays outside"]));
    r.ok("history", json!({"op": "undo"}));
    // with what it works on it is the same, and nothing is said
    let o = r.step("comp", json!({"op": "create", "clips": ["clip:51", "clip:52", "clip:53", "clip:61", over]}));
    assert!(o.get("differs").is_none() && o["warnings"].is_null(), "{o}");
    let g = r.p().comp(o["comp"].as_str().unwrap()[5..].parse().unwrap()).unwrap().clone();
    let merges: Vec<_> = g.nodes.iter().filter(|n| n.kind == "merge").collect();
    let k = comp_kinds::kind("merge").unwrap().schema;
    assert_eq!(merges.iter().map(|m| (m.params.float(k, "mix_in", Time::ZERO) as i32, m.params.float(k, "blend", Time::ZERO) != 0.0)).collect::<Vec<_>>(), [(3, true), (3, false)]);
    // what is of the frame alone says so
    let of = |k: &str| r.ok("comp", json!({"op": "kinds", "kind": k}))["frame_only"].is_string();
    assert!(of("fx.vignette") && of("plate") && !of("fx.gaussian_blur") && !of("grade") && !of("merge"));
}
