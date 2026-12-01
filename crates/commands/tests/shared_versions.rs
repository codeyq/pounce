//! color-versions: versions that belong to the source, beside those of a clip: every clip of the source that uses one has the same grade, wherever it is; they are
//! put in use, left, called otherwise, taken away and made the default exactly, each in one step.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    app: Arc<App>,
}
impl Rig {
    /// Two recordings of a minute; on T clips 51 and 52 of the first (from 10 s and from 30 s of it) and 53 of the second, on U clip 61 of the first (from 20 s).
    fn new() -> Rig {
        let mut p = Project { next_id: 1000, ..Default::default() };
        let mut media = |name: &str| {
            let d = Time::SECOND * 60;
            let info = MediaInfo { duration: d, video: vec![VideoStream { codec: "hevc".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 1500, par: 1.0, ..Default::default() }], color_space: "rec709".into(), ..Default::default() };
            p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
        };
        let (a, b) = (media("A.mov"), media("B.mov"));
        let clip = |id: Id, media: Id, at: i64, src: i64| Arc::new(Clip { id, media, name: format!("c{id}"), start: Time::SECOND * at, dur: Time::SECOND * 4, src_in: Time::SECOND * src, key_origin: Time::SECOND * (id as i64 - 50), ..Default::default() });
        let seq = |clips: Vec<ClipRef>, track: Id, name: &str| Sequence { name: name.into(), width: 320, height: 180, rate: R, video: vec![Arc::new(Track { id: track, clips, ..Default::default() })], ..Default::default() };
        let t = p.add_sequence(seq(vec![clip(51, a, 0, 10), clip(52, a, 4, 30), clip(53, b, 8, 10)], 5, "T"));
        p.add_sequence(seq(vec![clip(61, a, 0, 20)], 6, "U"));
        p.active_sequence = t;
        Rig { app: App::new(Engine::with(Document::new(p))) }
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn v(&self, a: Value) -> Value {
        self.ok("grade_version", a)
    }
    fn no(&self, a: Value) -> String {
        let before = self.app.engine.doc.position();
        match self.app.call(&Ctx::none(), "grade_version", a.clone()) {
            Ok(o) => panic!("{a}: {}", o.json),
            Err(e) => {
                assert_eq!(self.app.engine.doc.position(), before, "{a}");
                format!("{e:#}")
            }
        }
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap()
    }
    fn set(&self, clip: Id, values: Value) {
        self.ok("param_set", json!({"target": format!("node:{clip}/1"), "values": values, "timeline": if clip == 61 { "U" } else { "T" }}));
    }
    fn f(&self, clip: Id, param: &str) -> f32 {
        self.clip(clip).grade.as_ref().map_or(f32::NAN, |g| g.nodes[0].params.value(schemas::node(), param, Time::ZERO)[0])
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.position().0
    }
    fn media(&self, name: &str) -> Arc<MediaItem> {
        self.app.project().media.values().find(|m| m.name == name).unwrap().clone()
    }
    fn valid(&self) {
        let p = self.app.project();
        let e = pn_model::validate::validate(&p);
        assert!(e.is_empty(), "{e:?}");
        // no two clips have a node or a window in common
        let mut seen = std::collections::BTreeSet::new();
        for c in p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips) {
            for n in c.grade.iter().flat_map(|g| &g.nodes) {
                assert!(seen.insert(n.id), "node {} is in two clips", n.id);
                n.windows.iter().for_each(|w| assert!(seen.insert(w.id), "window {} is in two clips", w.id));
            }
        }
    }
}
#[test]
fn a_change_in_one_is_a_change_in_all() {
    let r = Rig::new();
    r.set(51, json!({"exposure": 0.5}));
    r.set(52, json!({"exposure": 2.0}));
    r.set(61, json!({"exposure": 3.0}));
    let n = r.steps();
    let o = r.v(json!({"op": "share", "clips": ["clip:51"], "name": "Day"}));
    assert!(r.steps() == n + 1 && o["shared"][0]["shared"] == "Day" && r.f(51, "exposure") == 0.5 && r.f(52, "exposure") == 2.0, "{o}");
    // others use it
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    r.v(json!({"op": "select", "clips": ["clip:61"], "timeline": "U", "shared": "day".to_string().replace('d', "D")}));
    assert!(r.f(52, "exposure") == 0.5 && r.f(61, "exposure") == 0.5);
    r.valid();
    // a value, nodes, a window, a curve, a switch, a LUT: in all of them, one step each, in every timeline
    let n = r.steps();
    r.set(52, json!({"contrast": 1.3}));
    assert!(r.steps() == n + 1 && [51, 52, 61].iter().all(|c| r.f(*c, "contrast") == 1.3 && r.f(*c, "exposure") == 0.5));
    let m = r.ok("grade_node", json!({"op": "add", "clip": "clip:51"}))["node"].as_u64().unwrap();
    r.ok("param_set", json!({"target": format!("node:51/{m}"), "values": {"tint": 7.0}}));
    r.ok("grade_node", json!({"op": "window_add", "node": format!("node:51/{m}"), "shape": "circle"}));
    r.ok("grade", json!({"op": "set_curve", "node": format!("node:51/{m}"), "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}));
    r.ok("grade", json!({"op": "look", "clips": ["clip:51"], "lut": "builtin:teal_orange"}));
    for c in [51, 52, 61] {
        let g = r.clip(c).grade.clone().unwrap();
        assert!(g.nodes.len() == 2 && g.nodes[1].windows.len() == 1 && g.nodes[1].curves.y.len() == 3 && g.pipeline.look == "builtin:teal_orange" && g.output == g.nodes[1].id && g.name == "Day", "{c}: {g:?}");
    }
    r.valid();
    // the other recording is not touched, nor the nodes of the clip that was changed
    assert!(r.clip(53).grade.is_none() && r.clip(51).grade.as_ref().unwrap().nodes[1].id == m);
    // a whole grade, a reset, off and on
    r.set(53, json!({"saturation": 0.2}));
    r.ok("grade", json!({"op": "apply", "from": "clip:53", "clips": ["clip:52"]}));
    assert!([51, 52, 61].iter().all(|c| r.f(*c, "saturation") == 0.2 && r.clip(*c).shared == "Day"));
    r.ok("grade", json!({"op": "reset", "clips": ["clip:51"]}));
    assert!([51, 52, 61].iter().all(|c| r.f(*c, "saturation") == 1.0 && r.clip(*c).grade.as_ref().unwrap().nodes.len() == 1));
    assert!(r.app.engine.doc.undo() && [51, 52, 61].iter().all(|c| r.f(*c, "saturation") == 0.2));
    r.ok("grade", json!({"op": "disable", "clips": ["clip:51"]}));
    assert!([51, 52, 61].iter().all(|c| !r.clip(*c).grade.as_ref().unwrap().nodes[0].enabled));
    r.ok("grade", json!({"op": "enable", "clips": ["clip:52"]}));
    assert!([51, 52, 61].iter().all(|c| r.clip(*c).grade.as_ref().unwrap().nodes[0].enabled));
    // in a gesture of the hand as well, and nothing of it stays that is let go
    let doc = &r.app.engine.doc;
    doc.gesture_begin("g");
    doc.gesture(|p| { let s = p.active_sequence; edit::mutate_grade(p, s, 51, |g| g.nodes[0].params.set_f(schemas::node(), "hue", 20.0)) }).unwrap();
    assert!([51, 52, 61].iter().all(|c| r.f(*c, "hue") == 20.0));
    doc.gesture_cancel();
    assert!([51, 52, 61].iter().all(|c| r.f(*c, "hue") == 0.0));
    // all of it undone step by step is what it was
    while doc.undo() {}
    assert!(r.clip(51).grade.is_none() && r.clip(52).shared.is_empty() && r.media("A.mov").grades.is_empty());
    while doc.redo() {}
    assert!([51, 52, 61].iter().all(|c| r.f(*c, "saturation") == 0.2 && r.clip(*c).shared == "Day"));
}
/// Keyframes stand at the same frames of the recording, whichever part of it a clip shows; a clip that is slipped keeps them there.
#[test]
fn keyframes_are_at_the_frames_of_the_source() {
    let r = Rig::new();
    r.set(51, json!({"exposure": 0.0}));
    r.v(json!({"op": "share", "clips": ["clip:51"], "name": "Day"}));
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    // at 12 s and 33 s of the source
    for (clip, at, v) in [(51, 2.0, 1.0), (52, 7.0, 4.0)] {
        r.ok("keyframe", json!({"op": "add", "target": format!("node:{clip}/1"), "param": "exposure", "at": at, "value": v}));
    }
    let of_source = |c: Id| -> Vec<(i64, f32)> {
        let c = r.clip(c);
        c.grade.as_ref().unwrap().nodes[0].params.keys("exposure").unwrap().iter().map(|k| (R.to_frame_round(k.t - c.key_origin + c.src_in), k.v[0])).collect()
    };
    assert_eq!(of_source(51), [(300, 1.0), (825, 4.0)]);
    assert_eq!(of_source(52), of_source(51));
    r.ok("trim", json!({"op": "slip", "clip": "clip:52", "delta": 1.0}));
    assert_eq!(of_source(52), of_source(51));
    r.ok("trim", json!({"op": "resize", "clip": "clip:51", "edge": "head", "delta": 1.0}));
    assert_eq!((of_source(51), of_source(52)), (vec![(300, 1.0), (825, 4.0)], vec![(300, 1.0), (825, 4.0)]));
    r.valid();
}
#[test]
fn a_clip_has_versions_of_its_own_beside_them() {
    let r = Rig::new();
    r.set(51, json!({"exposure": 0.5}));
    r.set(52, json!({"exposure": 2.0}));
    r.v(json!({"op": "add", "clips": ["clip:52"], "name": "mine"}));
    r.set(52, json!({"exposure": 3.0}));
    r.v(json!({"op": "share", "clips": ["clip:51"], "name": "Day"}));
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    let l = r.v(json!({"op": "list", "clip": "clip:52"}));
    assert!(l["current"].is_null() && l["versions"].as_array().unwrap().iter().all(|v| v["current"] == false) && l["versions"].as_array().unwrap().len() == 2, "{l}");
    assert!(l["shared"][0]["name"] == "Day" && l["shared"][0]["current"] == true && l["shared"][0]["clips"] == json!(["clip:51", "clip:52"]), "{l}");
    // back to its own: exactly as they were
    r.v(json!({"op": "select", "clips": ["clip:52"], "index": 1}));
    assert!(r.f(52, "exposure") == 3.0 && r.clip(52).shared.is_empty());
    r.v(json!({"op": "select", "clips": ["clip:52"], "index": 0}));
    assert_eq!(r.f(52, "exposure"), 2.0);
    r.set(52, json!({"exposure": 2.5}));
    assert_eq!(r.f(51, "exposure"), 0.5, "what is its own is nobody else's");
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    r.v(json!({"op": "select", "clips": ["clip:52"], "step": 1}));
    assert_eq!(r.f(52, "exposure"), 2.5);
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    r.v(json!({"op": "select", "clips": ["clip:52"], "step": -1}));
    assert_eq!(r.f(52, "exposure"), 3.0);
    // a new one of its own begins as what is in use
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    r.v(json!({"op": "add", "clips": ["clip:52"], "name": "new"}));
    r.set(52, json!({"exposure": 9.0}));
    assert!(r.f(51, "exposure") == 0.5 && r.clip(52).shared.is_empty() && r.clip(52).versions.len() == 3);
    // kept as it is, as one of its own
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    r.v(json!({"op": "unshare", "clips": ["clip:52"]}));
    let l = r.v(json!({"op": "list", "clip": "clip:52"}));
    assert!(r.f(52, "exposure") == 0.5 && r.clip(52).shared.is_empty() && l["versions"][3]["name"] == "Day" && l["versions"][3]["current"] == true, "{l}");
    r.set(52, json!({"exposure": 0.7}));
    assert_eq!(r.f(51, "exposure"), 0.5);
    let e = r.no(json!({"op": "unshare", "clips": ["clip:52"]}));
    assert!(e.contains("none of these"), "{e}");
    // a clip that never had one of its own
    r.v(json!({"op": "select", "clips": ["clip:61"], "timeline": "U", "shared": "Day"}));
    let e = r.no(json!({"op": "select", "clips": ["clip:61"], "timeline": "U", "index": 0}));
    assert!(e.contains("no version of its own"), "{e}");
    r.valid();
}
#[test]
fn called_otherwise_taken_away_and_made_the_default() {
    let r = Rig::new();
    r.set(51, json!({"exposure": 0.5}));
    r.v(json!({"op": "share", "clips": ["clip:51"], "name": "Day"}));
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    r.v(json!({"op": "default", "clip": "clip:51", "shared": "Day"}));
    assert_eq!(r.media("A.mov").default_grade, "Day");
    r.v(json!({"op": "rename", "clip": "clip:52", "shared": "Day", "name": "Noon"}));
    assert!(r.clip(51).shared == "Noon" && r.clip(52).shared == "Noon" && r.clip(52).grade.as_ref().unwrap().name == "Noon" && r.media("A.mov").default_grade == "Noon");
    r.set(52, json!({"exposure": 0.8}));
    assert_eq!(r.f(51, "exposure"), 0.8, "and it is still shared");
    // what is made of the source from now on begins with it; what is there already stays
    let a = r.media("A.mov").id;
    let o = r.ok("place", json!({"source": {"media": format!("media:{a}"), "in": "5", "out": "7"}, "mode": "append"}));
    let new: Id = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
    assert!(r.clip(new).shared == "Noon" && r.f(new, "exposure") == 0.8 && r.clip(61).grade.is_none());
    let b = r.media("B.mov").id;
    let o = r.ok("place", json!({"source": {"media": format!("media:{b}"), "in": "5", "out": "7"}, "mode": "append"}));
    let other: Id = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
    assert!(r.clip(other).shared.is_empty() && r.clip(other).grade.is_none());
    // copies go on sharing; a clip whose source is another one now keeps its look
    r.ok("edit", json!({"op": "copy", "clips": [format!("clip:{new}")]}));
    r.ok("edit", json!({"op": "paste", "at": 40}));
    let copy = r.app.project().active().unwrap().video.iter().flat_map(|t| &t.clips).max_by_key(|c| c.id).unwrap().id;
    r.set(copy, json!({"exposure": 1.1}));
    assert!(r.f(51, "exposure") == 1.1 && r.f(new, "exposure") == 1.1);
    r.valid();
}
#[test]
fn a_version_is_taken_away() {
    let r = Rig::new();
    r.set(51, json!({"exposure": 0.5}));
    let e = r.no(json!({"op": "remove", "clip": "clip:51", "index": 0}));
    assert!(e.contains("the last version stays") && r.f(51, "exposure") == 0.5, "{e}");
    // of two the one that is in use: the other one takes its place
    r.v(json!({"op": "add", "clips": ["clip:51"], "name": "two"}));
    r.set(51, json!({"exposure": 2.0}));
    r.v(json!({"op": "remove", "clip": "clip:51", "index": 1}));
    assert!(r.f(51, "exposure") == 0.5 && r.clip(51).versions.len() == 1);
    r.v(json!({"op": "share", "clips": ["clip:51"], "name": "Day"}));
    r.v(json!({"op": "select", "clips": ["clip:52"], "shared": "Day"}));
    r.v(json!({"op": "default", "clip": "clip:51", "shared": "Day"}));
    let before = r.app.project();
    let o = r.v(json!({"op": "remove", "clip": "clip:51", "shared": "Day"}));
    assert_eq!(o["kept_by"], 2, "{o}");
    assert!([51, 52].iter().all(|c| r.clip(*c).shared.is_empty() && r.f(*c, "exposure") == 0.5) && r.media("A.mov").grades.is_empty() && r.media("A.mov").default_grade.is_empty());
    r.set(51, json!({"exposure": 0.9}));
    assert_eq!(r.f(52, "exposure"), 0.5);
    r.app.engine.doc.undo();
    r.app.engine.doc.undo();
    assert!(*r.app.project() == *before, "undone, it is what it was");
    // no default any more
    r.v(json!({"op": "default", "clip": "clip:51"}));
    let a = r.media("A.mov").id;
    let o = r.ok("place", json!({"source": {"media": format!("media:{a}"), "in": "5", "out": "7"}, "mode": "append"}));
    let new: Id = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
    assert!(r.clip(new).shared.is_empty() && r.clip(new).grade.is_none());
    for (a, why) in [
        (json!({"op": "share", "clips": ["clip:51"], "name": "Two"}), "uses a shared version already"),
        (json!({"op": "share", "clips": [format!("clip:{new}")], "name": "Day"}), "has a shared version 'Day' already"),
        (json!({"op": "share", "clips": ["clip:53", format!("clip:{new}")], "name": "x"}), "one name is for one clip"),
        (json!({"op": "select", "clips": ["clip:53"], "shared": "Day"}), "It has: none"),
        (json!({"op": "select", "clips": ["clip:52"], "shared": "Night"}), "It has: 'Day'"),
        (json!({"op": "rename", "clip": "clip:52", "shared": "Day", "name": ""}), "a name of its own"),
        (json!({"op": "remove", "clips": ["clip:51", "clip:53"], "shared": "Day"}), "of 2 sources"),
        (json!({"op": "default", "clip": "clip:53", "shared": "Day"}), "no shared version"),
        (json!({"op": "move", "clip": "clip:51", "index": 0, "to": 1, "shared": "Day"}), "shared"),
    ] {
        let e = r.no(a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    // two clips of one source are not made two versions by one word
    let more = r.ok("place", json!({"source": {"media": format!("media:{a}"), "in": "8", "out": "9"}, "mode": "append"}))["video"][0].clone();
    let e = r.no(json!({"op": "share", "clips": [format!("clip:{new}"), more]}));
    assert!(e.contains("of one source"), "{e}");
    // a project that is written and read again is the same
    let p = r.app.project();
    let again: Project = serde_json::from_value(serde_json::to_value(&*p).unwrap()).unwrap();
    assert!(again.media.values().zip(p.media.values()).all(|(a, b)| a.grades == b.grades && a.default_grade == b.default_grade) && again.sequences == p.sequences);
}
