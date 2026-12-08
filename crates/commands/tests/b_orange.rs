//! The rendering that new projects begin with, and recordings whose input is a guess: which spaces are likely, one call that settles it for a recording and for those in
//! the same doubt.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn recording(p: &mut Project, name: &str, camera: [&str; 2], space: &str, sure: f32) -> Id {
    let d = R.from_frame(100);
    let video = VideoStream { codec: "hevc".into(), rate: R, duration: d, width: 64, height: 36, frames: 100, par: 1.0, bit_depth: 10, ..Default::default() };
    let mut info = MediaInfo { duration: d, video: vec![video], color_space: space.into(), color_reason: "DJI dbcm=2 (D-Log)".into(), color_confidence: sure, ..Default::default() };
    info.meta.insert("camera.make".into(), camera[0].into());
    info.meta.insert("camera.model".into(), camera[1].into());
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
struct Kit {
    app: Arc<App>,
    /// By name.
    ids: Vec<(&'static str, Id)>,
}
const POCKET: [&str; 2] = ["DJI", "OsmoPocket4"];
fn kit() -> Kit {
    let mut p = Project::default();
    let ids = vec![
        ("a", recording(&mut p, "a", POCKET, "dlog-dgamut", 0.5)),
        ("b", recording(&mut p, "b", POCKET, "dlog-dgamut", 0.51)),
        ("c", recording(&mut p, "c", ["DJI", "osmopocket4"], "dlog-dgamut", 0.5)),
        // in no doubt: somebody chose, or it was recognised for sure
        ("chosen", recording(&mut p, "chosen", POCKET, "dlog-dgamut", 0.5)),
        ("sure", recording(&mut p, "sure", POCKET, "dlog-dgamut", 0.85)),
        ("edge", recording(&mut p, "edge", POCKET, "dlog-dgamut", 0.75)),
        // in another doubt, of another camera, of none
        ("other", recording(&mut p, "other", POCKET, "rec709", 0.3)),
        ("mini", recording(&mut p, "mini", ["DJI", "Mini 4 Pro"], "dlog-dgamut", 0.5)),
        ("none", recording(&mut p, "none", ["", ""], "rec709", 0.4)),
        ("none2", recording(&mut p, "none2", ["", ""], "rec709", 0.4)),
        // nothing was recognised
        ("blank", recording(&mut p, "blank", POCKET, "", 0.0)),
    ];
    Arc::make_mut(p.media.get_mut(&ids[3].1).unwrap()).color_space_override = "dlogm".into();
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, ids }
}
impl Kit {
    fn id(&self, name: &str) -> String {
        format!("media:{}", self.ids.iter().find(|x| x.0 == name).unwrap().1)
    }
    fn by(&self, actor: &'static str, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, tool, v).map(|o| o.json)
    }
    fn ok(&self, actor: &'static str, tool: &str, v: Value) -> Value {
        self.by(actor, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    /// Who is set by hand, and to what.
    fn set(&self) -> Vec<(&str, String)> {
        let p = self.app.project();
        self.ids.iter().filter_map(|(n, i)| Some((*n, p.media[i].color_space_override.clone())).filter(|x| !x.1.is_empty())).collect()
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.position().0
    }
}
fn texts(v: &Value) -> Vec<String> {
    v.as_array().map(|v| v.iter().map(|x| x.as_str().unwrap_or("?").to_string()).collect()).unwrap_or_default()
}
fn spaces(v: &Value) -> Vec<&str> {
    v.as_array().map(|v| v.iter().map(|x| x["space"].as_str().unwrap()).collect()).unwrap_or_default()
}
/// What a camera may have recorded in is told where what was recognised is uncertain, and nowhere else.
#[test]
fn the_likely_spaces_of_a_doubt() {
    let k = kit();
    let pocket = ["dlog-dgamut", "dlog2", "dlogm", "rec709"];
    for (n, want) in [("a", &pocket[..]), ("other", &["rec709", "dlog-dgamut", "dlog2", "dlogm"]), ("mini", &["dlog-dgamut", "dlogm", "hlg", "rec709"]), ("none", &["rec709", "hlg"]), ("chosen", &[]), ("sure", &[]), ("edge", &[]), ("blank", &[])] {
        let o = k.ok("agent:t", "media_get", json!({"ids": [k.id(n)], "fields": ["color"]}));
        assert_eq!(spaces(&o["items"][0]["color"]["likely"]), want, "{n}: {o}");
    }
    let o = k.ok("agent:t", "color_manage", json!({"op": "cameras"}));
    let of = |space: &str| o["cameras"].as_array().unwrap().iter().find(|c| c["camera"] == "OsmoPocket4" && c["space"] == space).unwrap_or_else(|| panic!("{o}"))["unsure"].clone();
    assert_eq!((texts(&of("dlog-dgamut")["ids"]), spaces(&of("dlog-dgamut")["likely"])), (vec![k.id("a"), k.id("b")], pocket.to_vec()));
    assert_eq!(of("dlogm"), Value::Null, "somebody chose it");
}
/// A choice is one recording's; those of the same camera in the same doubt are named, and the same choice for them right after it is the same step.
#[test]
fn a_doubt_is_settled_for_one_and_for_those_like_it() {
    let k = kit();
    let before = k.steps();
    let o = k.ok("person", "color_manage", json!({"op": "input", "ids": [k.id("a")], "space": "dlog2"}));
    assert_eq!(texts(&o["as_uncertain"]), [k.id("b"), k.id("c")], "{o}");
    assert_eq!(k.set(), [("a", "dlog2".into()), ("chosen", "dlogm".into())]);
    let o = k.ok("person", "color_manage", json!({"op": "input", "ids": [k.id("a")], "space": "dlog2", "alike": true}));
    assert_eq!(texts(&o["alike"]), [k.id("b"), k.id("c")], "{o}");
    assert_eq!(k.set(), [("a", "dlog2".into()), ("b", "dlog2".into()), ("c", "dlog2".into()), ("chosen", "dlogm".into())]);
    assert_eq!(k.steps(), before + 1, "one step");
    k.app.engine.doc.undo();
    assert_eq!(k.set(), [("chosen", "dlogm".into())], "and one undo");
    k.app.engine.doc.redo();
    assert_eq!(k.set().len(), 4);
    k.app.engine.doc.undo();
    // a choice for another recording is a step of its own
    k.ok("person", "color_manage", json!({"op": "input", "ids": [k.id("a")], "space": "dlog2"}));
    k.ok("person", "color_manage", json!({"op": "input", "ids": [k.id("b")], "space": "dlog2"}));
    assert_eq!(k.steps(), before + 2);
    k.app.engine.doc.undo();
    assert_eq!(k.set(), [("a", "dlog2".into()), ("chosen", "dlogm".into())]);
    k.app.engine.doc.undo();
    // what was recognised is confirmed the same way; an agent does all of it in one call
    let o = k.ok("agent:t", "color_manage", json!({"op": "input", "ids": [k.id("b")], "space": "dlog-dgamut", "alike": true}));
    assert_eq!((texts(&o["alike"]), k.steps()), (vec![k.id("a"), k.id("c")], before + 1), "{o}");
    assert_eq!(k.set().len(), 4);
    k.app.engine.doc.undo();
    // nobody is like a recording of a camera that is not known, or one that is in no doubt
    for n in ["none", "sure", "blank", "other"] {
        let o = k.ok("agent:t", "color_manage", json!({"op": "input", "ids": [k.id(n)], "space": "rec709", "alike": true}));
        assert_eq!((texts(&o["alike"]), k.set().len()), (vec![], 2), "{n}: {o}");
        k.app.engine.doc.undo();
    }
}
#[test]
fn alike_is_of_recordings_and_a_space() {
    let k = kit();
    for a in [json!({"op": "input", "ids": [k.id("a")], "exposure": 1.0, "alike": true}), json!({"op": "input", "ids": [k.id("a")], "range": "full", "alike": true})] {
        let e = k.by("agent:t", "color_manage", a.clone()).unwrap_err().to_string();
        assert!(e.contains("alike goes with op=input, ids and space"), "{a}: {e}");
    }
    assert!(k.by("agent:t", "color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "managed", "alike": true})).is_err());
    assert_eq!(k.set().len(), 1);
}
/// New projects render by `pounce2`, however they begin; a file says what it has, and one that does not say it has what every file had.
#[test]
fn new_projects_keep_the_hue_and_old_ones_their_look() {
    let _home = pn_base::Home::new();
    let dir = std::env::temp_dir().join(format!("pn-b-orange-{}-{}", std::process::id(), new_uuid()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = App::new(Engine::new());
    let call = |v: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, "project", v.clone()).unwrap_or_else(|e| panic!("{v}: {e:#}")).json;
    assert_eq!(app.project().color.drt, "pounce2", "what Pounce starts with");
    let file = dir.join("one.pounce");
    let path = file.to_string_lossy().into_owned();
    call(json!({"op": "new", "name": "one", "path": path}));
    assert_eq!(app.project().color, ColorSettings::for_new());
    assert_eq!(app.project().color, ColorSettings { drt: "pounce2".into(), ..ColorSettings::default() });
    call(json!({"op": "close", "discard": true}));
    assert_eq!(app.project().color.drt, "pounce2");
    // a film of before
    let text = std::fs::read_to_string(&file).unwrap();
    for (was, want) in [("\"drt\": \"pounce\"", "pounce"), ("\"contrast\": 1.0", "pounce"), ("\"drt\": \"hue\"", "hue"), ("\"drt\": \"pounce2\"", "pounce2")] {
        assert!(text.contains("\"drt\": \"pounce2\""), "{text}");
        let p = pn_model::serialize::project_from_str(&text.replace("\"drt\": \"pounce2\"", was), None).unwrap();
        assert_eq!((p.color.drt.as_str(), p.foreign.notes.len()), (want, 0), "{was}");
    }
    let mut bare: Value = serde_json::from_str(&text).unwrap();
    bare.as_object_mut().unwrap().remove("color");
    assert_eq!(pn_model::serialize::project_from_str(&bare.to_string(), None).unwrap().color.drt, "pounce");
    // (as 0.6 and those before it read it: a name that is not known renders as Pounce, is said, and stays in the file)
    let p = pn_model::serialize::project_from_str(&text.replace("\"pounce2\"", "\"pounce9\""), None).unwrap();
    assert_eq!(pn_color::Drt::parse(&p.color.drt), pn_color::Drt::Pounce);
    assert!(colour_ids::unknown(&p).iter().any(|u| u.line() == "the project: its display transform 'pounce9' is unknown, Pounce stands in for it"), "{:?}", colour_ids::unknown(&p));
    assert!(pn_model::serialize::project_bytes(&p, None).unwrap().contains("pounce9"));
    // and a target that names one
    let mut q = Project::for_new();
    q.targets.push(trims::Target { name: "HDR".into(), output: "pq".into(), drt: "pounce9".into(), ..Default::default() });
    assert!(colour_ids::unknown(&q).iter().any(|u| u.id == "pounce9"));
    std::fs::remove_dir_all(&dir).unwrap();
}
/// Every display transform that a project can name is one that can be set, in every place, and one that the picture is made by.
#[test]
fn every_rendering_is_known_everywhere() {
    let k = kit();
    for d in colour_ids::DRTS.iter().filter(|d| **d != "ocio") {
        k.ok("agent:t", "color_manage", json!({"op": "set", "values": {"drt": d}}));
        assert_eq!(k.app.project().color.drt, *d);
        k.ok("agent:t", "param_set", json!({"target": "project", "values": {"drt": d}}));
        assert_eq!(k.app.project().color.drt, *d);
        k.ok("agent:t", "color_manage", json!({"op": "trim", "target": "T", "values": {"output": "pq", "drt": d}}));
        // (parse falls back to Pounce)
        assert_eq!(pn_color::Drt::parse(d) == pn_color::Drt::Pounce, *d == "pounce", "{d}");
    }
    // back to Pounce's own: that of new projects
    k.ok("agent:t", "color_manage", json!({"op": "set", "values": {"science": "aces"}}));
    k.ok("agent:t", "color_manage", json!({"op": "set", "values": {"science": "pounce"}}));
    assert_eq!(k.app.project().color.drt, "pounce2");
}
