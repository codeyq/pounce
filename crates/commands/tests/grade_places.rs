//! Grades in their other places: the timeline's, a still's, a camera rule's. What the commands do is what the picture shows (formulas of
//!  9.4; the clips hold codes of the working space).
mod patches;
use patches::*;
use pn_model::Grade;
use serde_json::{Value, json};

fn rig(name: &str, files: usize) -> (Rig, Vec<V3>) {
    let r = Rig::new(name, files);
    r.ok("color_manage", json!({"op": "input", "ids": (0..files).map(|k| r.addr(k)).collect::<Vec<_>>(), "space": "davinci-intermediate"}));
    let codes: Vec<V3> = rows(&reference()["codes"]).iter().map(|c| c.map(|v| v / 65535.0)).collect();
    (r, codes)
}
fn map(c: &[V3], f: impl Fn(V3) -> V3) -> Vec<V3> {
    c.iter().map(|c| f(*c)).collect()
}
const GAIN: fn(V3) -> V3 = |c| [c[0] * 1.4, c[1] * 0.7, c[2]];
const OFFSET: fn(V3) -> V3 = |c| [c[0] + 0.08, c[1] + 0.1, c[2] - 0.07];
/// lift 0.1: not the same before and after a gain or an offset
const LIFT: fn(V3) -> V3 = |c| c.map(|v| v + 0.1 * (1.0 - v));
impl Rig {
    fn set(&self, node: &str, values: Value) {
        self.ok("param_set", json!({"target": node, "values": values}));
    }
    fn seq(&self) -> u64 {
        self.app.engine.doc.snapshot().active_sequence
    }
    fn grade(&self, k: usize) -> Grade {
        self.clips()[k].grade.as_deref().cloned().unwrap_or_default()
    }
}
/// The graph of the timeline is the last thing done to the composite: after the grades of clips, after layers upon layers, after an adjustment clip,
/// and it is the same graph as on a clip.
#[test]
fn the_timelines_grade_is_the_graph_on_the_composite() {
    let (r, codes) = rig("timeline", 2);
    // clip 0 with a lift, an adjustment clip above it with an offset
    r.set(&format!("node:{}/1", r.clips()[0].id), json!({"lift": [0.0, 0.0, 0.0, 0.1]}));
    let p = r.ok("place", json!({"source": {"kind": "adjustment", "duration": "2"}, "mode": "on_top", "at": "0"}));
    let top = r
        .app
        .engine
        .doc
        .snapshot()
        .active()
        .unwrap()
        .video
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.kind == pn_model::ClipKind::Adjustment)
        .unwrap_or_else(|| panic!("{p}"))
        .id;
    r.set(&format!("node:{top}/1"), json!({"offset": [0.0, 0.02, -0.15, 0.08]}));
    let composite = map(&codes, |c| OFFSET(LIFT(c)));
    r.is(0, &composite, "the composite");
    r.is(1, &codes, "the other clip");
    let timeline = format!("node:{}/1", r.seq());
    r.set(&timeline, json!({"gain": [1.4, 0.7, 1.0, 1.0]}));
    let want = map(&composite, GAIN);
    for (other, what) in [
        (map(&codes, |c| OFFSET(GAIN(LIFT(c)))), "before the adjustment clip"),
        (map(&codes, |c| OFFSET(LIFT(GAIN(c)))), "before the clip's grade"),
        (composite.clone(), "nothing"),
    ] {
        assert!(apart(&want, &other) > 0.02, "{what} looks alike")
    }
    r.is(0, &want, "the composite through the timeline's grade");
    r.is(1, &map(&codes, GAIN), "every clip of the timeline");
    // the same graph on the clip itself is the same picture
    r.ok("grade", json!({"op": "reset", "clips": [format!("clip:{top}"), r.clip(0)]}));
    r.is(0, &map(&codes, GAIN), "on an ungraded clip");
    r.set(&format!("node:{}/1", r.clips()[0].id), json!({"gain": [1.4, 0.7, 1.0, 1.0]}));
    r.is(0, &map(&codes, |c| GAIN(GAIN(c))), "and upon the clip's own");
    // two layers: half of one over the other, then the timeline
    r.ok("grade", json!({"op": "reset", "clips": [r.clip(0)]}));
    r.ok("place", json!({"source": {"media": r.addr(1), "in": "0", "out": "2"}, "mode": "on_top", "at": "0"}));
    let q = r.app.engine.doc.snapshot().active().unwrap().clone();
    let over = q.video.iter().flat_map(|t| t.clips.iter()).find(|c| c.media == r.media[1] && c.start == pn_base::Time::ZERO).unwrap().id;
    r.set(&format!("node:{over}/1"), json!({"offset": [0.0, 0.0, 0.0, 0.1]}));
    r.set(&format!("clip:{over}"), json!({"opacity": 50}));
    r.is(0, &map(&codes, |c| GAIN(c.map(|v| v + 0.05))), "two layers");
    r.ok(
        "grade_node",
        json!({"op": "set", "node": format!("node:{}/{}", r.seq(), q.grade.as_ref().unwrap().nodes[0].id), "values": {"enabled": false}}),
    );
    r.is(0, &map(&codes, |c| c.map(|v| v + 0.05)), "switched off");
}
/// A still keeps the grade of the moment it was grabbed, and gives it to other clips whole.
#[test]
fn a_still_gives_the_grade_it_was_grabbed_with() {
    let (r, codes) = rig("stills", 3);
    r.set(&format!("node:{}/1", r.clips()[0].id), json!({"gain": [1.4, 0.7, 1.0, 1.0]}));
    r.ok("grade_node", json!({"op": "add", "clip": r.clip(0)}));
    let second = r.grade(0).nodes[1].id;
    r.set(&format!("node:{}/{second}", r.clips()[0].id), json!({"offset": [0.0, 0.02, -0.15, 0.08]}));
    r.ok("grade", json!({"op": "set_curve", "clip": r.clip(0), "curve": "g", "points": [[0.0, 0.1], [1.0, 0.8]]}));
    r.ok("lut", json!({"op": "look", "clips": [r.clip(0)], "lut": ""}));
    let source = r.shown(0);
    assert!(apart(&source, &codes) > 0.05);
    let was = r.grade(0);
    let s = r.ok("still", json!({"op": "grab", "clip": r.clip(0), "name": "Day", "album": "Exteriors"}));
    let id = s["id"].as_u64().unwrap();
    // the picture of it is the frame
    let img = pn_media::load_image(std::path::Path::new(s["image"].as_str().unwrap())).unwrap();
    let list = r.ok("still", json!({"op": "list"}))["stills"].clone();
    assert_eq!((list[0]["name"].as_str(), list[0]["album"].as_str(), list.as_array().unwrap().len()), (Some("Day"), Some("Exteriors"), 1));
    assert!(img.w >= SIZE.0 && img.h >= SIZE.1);
    let (kx, ky) = (img.w as f64 / SIZE.0 as f64, img.h as f64 / SIZE.1 as f64);
    for (k, want) in source.iter().enumerate() {
        let (x, y) = at(k);
        let p = img.px[((y as f64 * ky) as u32 * img.w + (x as f64 * kx) as u32) as usize];
        assert!((0..3).all(|c| (p[c] as f64 - want[c].clamp(0.0, 1.0)).abs() < 3e-3), "patch {k}: {p:?}, the frame has {want:?}");
    }
    // what happens to the clip afterwards is not the still's
    r.ok("grade", json!({"op": "reset", "clips": [r.clip(0)]}));
    r.set(&format!("node:{}/1", r.clips()[1].id), json!({"lift": [0.2, 0.0, 0.0, 0.0]}));
    r.ok("still", json!({"op": "apply", "id": id, "clips": [r.clip(1), r.clip(2)]}));
    for k in [1, 2] {
        r.is(k, &source, "the still's grade");
        let g = r.grade(k);
        assert_eq!((g.nodes.len(), g.output), (was.nodes.len(), g.nodes[1].id));
        for (a, b) in was.nodes.iter().zip(&g.nodes) {
            assert_eq!((&a.params, &a.curves, &a.lut), (&b.params, &b.curves, &b.lut));
            assert_ne!(a.id, b.id, "nodes of its own");
        }
    }
    r.is(0, &codes, "the source");
    r.set(&format!("node:{}/{}", r.clips()[1].id, r.grade(1).nodes[0].id), json!({"gain": [2.0, 2.0, 2.0, 1.0]}));
    r.is(2, &source, "the other clip with it");
    r.ok("still", json!({"op": "apply", "id": id, "clips": [r.clip(0)]}));
    r.is(0, &source, "and again: the still did not change");
    r.ok("still", json!({"op": "set", "id": id, "name": "Night", "album": ""}));
    assert_eq!(r.ok("still", json!({"op": "list"}))["stills"][0]["name"], "Night");
    r.ok("still", json!({"op": "remove", "id": id}));
    assert!(r.err("still", json!({"op": "apply", "id": id, "clips": [r.clip(0)]})).contains("still"));
}
/// A rule for a camera model or a space is the pipeline of every file that matches, also of files that come later; the first rule that matches wins,
/// and what a clip says itself wins over both.
#[test]
fn rules_are_the_pipeline_of_the_files_they_match() {
    let r = Rig::new("rules", 3);
    let reference = reference();
    let codes: Vec<V3> = rows(&reference["codes"]).iter().map(|c| c.map(|v| v / 65535.0)).collect();
    let nlog = rows(&reference["spaces"]["nlog"]);
    let slog = rows(&reference["spaces"]["slog3-sgamut3cine"]);
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(0), r.addr(1)], "space": "nlog"}));
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(2)], "space": "slog3-sgamut3cine"}));
    // two cameras
    let ids = r.media.clone();
    r.app
        .engine
        .doc
        .edit("models", "", |p| {
            for (id, model) in [(ids[0], "NIKON Z f"), (ids[1], "NIKON Z 8"), (ids[2], "ILCE-7RM5")] {
                p.media_mut(id)?.info.meta.insert("camera.model".into(), model.into());
            }
            Ok(())
        })
        .unwrap();
    let all = |want: [&[V3]; 3], what: &str| (0..3).for_each(|k| r.is(k, want[k], what));
    all([&nlog, &nlog, &slog], "no rule");
    // by model
    r.ok("color_manage", json!({"op": "rule_set", "match": "model:z f", "mode": "bypass"}));
    all([&codes, &nlog, &slog], "the rule of one camera");
    // by space, for the files that the first rule does not match
    r.ok("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "lut", "lut": "builtin:noir", "lut_input": "native"}));
    let noir = r.shown(1);
    assert!(noir.iter().all(|c| (c[0] - c[1]).abs() < 2e-3 && (c[1] - c[2]).abs() < 2e-3), "{noir:?}");
    assert!(apart(&noir, &nlog) > 0.05);
    r.is(0, &codes, "the first rule that matches");
    r.is(2, &slog, "another space");
    // a clip that says otherwise
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(1)], "mode": "managed"}));
    all([&codes, &nlog, &slog], "a clip over the rule");
    r.ok("grade", json!({"op": "pipeline", "clips": [r.clip(1)], "mode": "inherit"}));
    r.is(1, &noir, "as before");
    // a look comes with the rule
    r.ok("color_manage", json!({"op": "rule_set", "match": "model:ILCE", "look": "builtin:noir"}));
    let p = r.app.engine.doc.snapshot();
    assert_eq!(p.resolve_pipeline(None, p.media.get(&r.media[2]).map(|m| &**m)).look, "builtin:noir");
    r.ok("color_manage", json!({"op": "rule_remove", "match": "nlog"}));
    r.ok("color_manage", json!({"op": "rule_remove", "match": "model:z f"}));
    r.is(0, &nlog, "the rule is gone");
    r.is(1, &nlog, "the rule is gone");
    assert!(r.err("color_manage", json!({"op": "rule_remove", "match": "nlog"})).contains("nlog"));
    // a file that comes after the rule
    r.ok("color_manage", json!({"op": "rule_set", "match": "srgb", "mode": "bypass"}));
    let own = Rig::new("rules-later", 1);
    let space = own.app.engine.doc.snapshot().media.values().next().unwrap().color_space().to_string();
    own.ok("color_manage", json!({"op": "rule_set", "match": space, "mode": "bypass"}));
    own.is(0, &codes, "a rule for what is there");
    own.ok(
        "media_import",
        json!({"paths": [std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input/rules-1.png")]}),
    );
    let p = own.app.engine.doc.snapshot();
    let late = *p.media.keys().find(|k| **k != own.media[0]).unwrap();
    own.ok("place", json!({"source": {"media": format!("media:{late}"), "in": "0", "out": "2"}, "mode": "append"}));
    own.is(1, &codes, "a file that came after the rule");
}
