//! What an export leaves out is in its answer, by name and count (E-3): a CDL and a LUT of a grade, captions, one track of several. What is written
//! whole says nothing.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    clip: String,
    other: String,
    dir: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn kit(name: &str) -> Kit {
    let dir = std::env::temp_dir().join(format!("pn-leaves-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let (r, dur) = (FrameRate::new(25, 1), Time::SECOND * 60);
    let mut p = Project::default();
    let video = VideoStream { codec: "h264".into(), width: 64, height: 36, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let info = MediaInfo { duration: dur, video: vec![video], ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info, ..Default::default() });
    let s = edit::new_sequence(&mut p, "one", r, 64, 36, 1, 0).unwrap();
    p.active_sequence = s;
    let src = edit::SourceSpec { media, src_in: Some(Time::SECOND), src_out: Some(Time::SECOND * 5), ..Default::default() };
    let mut at = || format!("clip:{}", edit::place(&mut p, s, &src, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0]);
    let (clip, other) = (at(), at());
    // (a file holds each name once, which is said)
    p.clip_mut(s, other[5..].parse().unwrap()).unwrap().name = "n".into();
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, clip, other, dir }
}
impl Kit {
    fn ok(&self, tool: &str, a: Value) -> Value {
        let r = pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()));
        r.unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    /// The warnings of an export; a file of that name.
    fn says(&self, tool: &str, a: Value, file: &str) -> Vec<String> {
        let mut a = a;
        (a["path"], a["overwrite"]) = (json!(self.dir.join(file)), json!(true));
        let o = self.ok(tool, a);
        assert!(self.dir.join(file).is_file());
        o["warnings"].as_array().into_iter().flatten().map(|w| w.as_str().unwrap().to_string()).collect()
    }
    fn node(&self, clip: &str) -> String {
        let o = self.ok("grade", json!({"op": "get", "clips": [clip]}));
        format!("node:{}/{}", &clip[5..], o["grades"][0]["nodes"][0]["id"])
    }
}
/// What a LUT leaves out, without what it says of its own accuracy ("approximated: a LUT of 9 points is up to … ΔE2000 from the grade"; grade_out.rs `left`): that
/// is said of every coarse table, and is nothing of the grade that was left out.
fn left(v: Vec<String>) -> Vec<String> {
    v.into_iter().filter(|w| !w.starts_with("approximated: a LUT of ")).collect()
}
#[track_caller]
fn has(v: &[String], want: &[&str]) {
    for w in want {
        assert!(v.iter().any(|x| x.contains(w)), "no '{w}' in {v:#?}");
    }
    assert_eq!(v.len(), want.len(), "{v:#?}");
}
#[test]
fn what_a_cdl_cannot_say() {
    let k = kit("cdl");
    let both = json!({"op": "cdl_export", "clips": [k.clip, k.other]});
    assert!(k.says("grade", both.clone(), "none.cdl").is_empty(), "a grade that is none is written whole");
    for c in [&k.clip, &k.other] {
        k.ok("grade", json!({"op": "cdl_set", "clips": [c], "slope": [1.1, 1.0, 0.9], "offset": [0.01, 0.0, 0.0], "power": [1.0, 1.1, 1.0], "sat": 0.9}));
    }
    assert!(k.says("grade", both.clone(), "whole.cdl").is_empty(), "what a CDL says is written whole");
    for c in [&k.clip, &k.other] {
        k.ok("param_set", json!({"target": k.node(c), "values": {"exposure": 0.5}}));
    }
    k.ok("param_set", json!({"target": k.node(&k.clip), "values": {"contrast": 20}}));
    k.ok("grade", json!({"op": "set_curve", "clips": [k.clip], "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}));
    k.ok("grade_node", json!({"op": "window_add", "clip": k.clip, "node": k.node(&k.clip), "shape": "circle"}));
    k.ok("grade_node", json!({"op": "add", "clip": k.clip, "fx": "gaussian_blur", "kind": "fx"}));
    let v = k.says("grade", both, "some.cdl");
    has(&v, &["not carried over: grading control 'Exposure' (2×, first: ", "not carried over: grading control 'Contrast'", "not carried over: curves of a grade", "not carried over: windows of a grade", "not carried over: other nodes of a grade"]);
    // keys: one value is written
    k.ok("keyframe", json!({"op": "add", "target": k.node(&k.other), "param": "gain", "at": format!("{}.start", k.other), "value": [1.2, 1.2, 1.2, 1.0]}));
    k.ok("keyframe", json!({"op": "add", "target": k.node(&k.other), "param": "gain", "at": format!("{}.end", k.other), "value": [1.0, 1.0, 1.0, 1.0]}));
    let v = k.says("grade", json!({"op": "cdl_export", "clips": [k.other]}), "keys.cdl");
    has(&v, &["grading control 'Exposure'", "approximated: keyframes of a grade: the values at the start of the clip are written"]);
}
/// A LUT is of colours alone: what depends on the place or the time is left out, said, and not mixed into the table.
#[test]
fn what_a_lut_cannot_hold() {
    let k = kit("lut");
    k.ok("grade", json!({"op": "cdl_set", "clips": [k.clip], "slope": [1.2, 1.0, 0.9], "offset": [0.02, 0.0, 0.0], "power": [1.0, 1.1, 1.0], "sat": 0.8}));
    let ask = json!({"op": "export", "clip": k.clip, "size": 9});
    let v = k.says("lut", ask.clone(), "plain.cube");
    assert!(left(v.clone()).is_empty(), "colours alone are written whole: {v:#?}");
    let plain = std::fs::read_to_string(k.dir.join("plain.cube")).unwrap();
    let n = k.node(&k.clip);
    k.ok("param_set", json!({"target": n, "values": {"blur": 20, "sharpen": 100, "mid_detail": 40}}));
    k.ok("grade_node", json!({"op": "window_add", "clip": k.clip, "node": n, "shape": "circle"}));
    k.ok("grade_node", json!({"op": "add", "clip": k.clip, "after": n, "kind": "fx", "fx": "gaussian_blur"}));
    k.ok("fx", json!({"op": "add", "clips": [k.clip], "type": "vignette"}));
    let v = left(k.says("lut", ask.clone(), "some.cube"));
    has(
        &v,
        &[
            "not carried over: grading control 'Blur'",
            "not carried over: grading control 'Sharpen'",
            "not carried over: grading control 'Midtone detail'",
            "not carried over: windows of a grade: the node counts for the whole picture",
            "not carried over: effects inside grades",
            "not carried over: video effects",
        ],
    );
    let read = |s: &str| s.lines().filter_map(|l| l.split(' ').map(|x| x.parse::<f32>().ok()).collect::<Option<Vec<_>>>()).filter(|v| v.len() == 3).flatten().collect::<Vec<_>>();
    let (a, b) = (read(&plain), read(&std::fs::read_to_string(k.dir.join("some.cube")).unwrap()));
    let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    assert!(a.len() == 9 * 9 * 9 * 3 && a.len() == b.len() && worst < 2e-3, "what is left out is in the table: {worst}");
    // a timeline's own grade is not the clip's
    k.ok("grade", json!({"op": "cdl_set", "clips": [k.other], "slope": [1.0, 1.0, 1.0], "offset": [0.0, 0.0, 0.0], "power": [1.0, 1.0, 1.0], "sat": 1.0}));
    k.ok("keyframe", json!({"op": "add", "target": n, "param": "gain", "at": format!("{}.start", k.clip), "value": [1.2, 1.2, 1.2, 1.0]}));
    k.ok("keyframe", json!({"op": "add", "target": n, "param": "gain", "at": format!("{}.end", k.clip), "value": [1.0, 1.0, 1.0, 1.0]}));
    let v = k.says("lut", ask, "keys.cube");
    assert!(v.iter().any(|x| x.contains("approximated: keyframes of a grade: the values at the start of the clip are written")), "{v:#?}");
}
#[test]
fn captions_of_other_tracks_and_their_looks() {
    let k = kit("subs");
    k.ok("subtitle", json!({"op": "add_many", "items": [{"text": "one", "start": 0.5, "end": 1.5}, {"text": "two", "start": 2, "end": 3}]}));
    let ask = json!({"op": "export"});
    let v = k.says("interchange", ask.clone(), "whole.srt");
    assert!(v.is_empty(), "{v:#?}");
    // a second language
    k.ok("track", json!({"op": "add", "kind": "subtitle", "name": "English"}));
    k.ok("subtitle", json!({"op": "add_many", "track": "S2", "items": [{"text": "eins", "start": 0.5, "end": 1.5}]}));
    // an agent says which (`taken_along` has the whole of it), a person's dialog writes the first and is told
    let mut a = ask.clone();
    (a["path"], a["overwrite"]) = (json!(k.dir.join("one.srt")), json!(true));
    let by = |actor| pn_gpu::autorelease(|| k.app.call(&Ctx { actor, ..Ctx::none() }, "interchange", a.clone())).map(|o| o.json["warnings"].to_string());
    assert!(by("agent:t").is_err_and(|e| format!("{e:#}").contains("several subtitle tracks")));
    assert!(by("person").unwrap().contains("not carried over: captions of other tracks (S2)"));
    let one = json!({"op": "export", "track": "S1"});
    assert!(k.says("interchange", one, "asked.srt").is_empty(), "a track that was asked for is all that was asked for");
    k.ok("subtitle", json!({"op": "style", "track": "S1", "values": {"italic": true}}));
    let v = k.says("subtitle", json!({"op": "export_srt", "track": "S1"}), "style.srt");
    assert!(!v.is_empty() && v.iter().all(|x| x.contains("caption style")), "{v:#?}");
}
