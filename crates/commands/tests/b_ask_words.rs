//! What the owner met in the preview: a transcript without words says why, words that the recogniser gave as one are parted, a node is named by its place in every command.
//! The recogniser is a stand-in: nothing of this Mac is asked or listened to.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_speech::recognise::Heard;
use pn_speech::script::Script;
use pn_testgen::audio::{ambience, dsp::Buf, voice};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

static ONE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// A file of sound in an application, and the recording.
fn with(name: &str, b: &Buf) -> (Arc<App>, String, PathBuf) {
    let f = std::env::temp_dir().join(format!("pounce-b-ask-{}-{name}.wav", std::process::id()));
    pn_audio::offline::write_wav(&f, 48000, 2, 16, &b.interleaved()).unwrap();
    let app = App::new(Engine::new());
    call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    call(&app, "media_import", json!({"paths": [f]}));
    let id = format!("media:{}", app.project().media.values().next().unwrap().id);
    (app, id, f)
}
#[test]
fn no_words_says_why() {
    let _g = ONE.lock();
    let _home = Home::new();
    // two languages are here, and nothing is understood in the one that was asked for
    let mut r = Script::new("en", vec![]);
    r.add("ja", vec![]);
    pn_speech::use_recogniser(Arc::new(r));
    let (app, id, f) = with("voice", &voice::narration("babble", &voice::EN, 0.25).0);
    let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": "en"}));
    let t = &o["transcripts"][0];
    assert!(t["words"] == 0 && t["reason"] == "not_understood" && t["speech_seconds"].as_f64().unwrap() > 2.0, "{o}");
    assert!(t["installed"] == json!(["ja"]) && t["next"].as_str().unwrap().contains("language=ja") && t["say"].as_str().unwrap().contains("another language"), "{o}");
    std::fs::remove_file(f).unwrap();
    let (app, id, f) = with("sea", &ambience::ambience("ocean", 6.0, 3));
    let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": "en"}));
    let t = &o["transcripts"][0];
    assert!(t["words"] == 0 && t["reason"] == "no_speech" && t["installed"].is_null(), "{o}");
    std::fs::remove_file(f).unwrap();
    // with words there is nothing to explain
    pn_speech::use_recogniser(Arc::new(Script::new("en", vec![Heard { start: 0.5, end: 1.0, text: "sea".into(), confidence: 0.9 }])));
    let (app, id, f) = with("word", &voice::narration("babble", &voice::EN[..1], 0.25).0);
    let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": "en"}));
    assert!(o["transcripts"][0]["words"] == 1 && o["transcripts"][0]["reason"].is_null() && o["transcripts"][0]["estimated_times"].is_null(), "{o}");
    std::fs::remove_file(f).unwrap();
}
#[test]
fn words_that_came_as_one_are_parted() {
    let _g = ONE.lock();
    let _home = Home::new();
    let h = |a: f64, b: f64, t: &str| Heard { start: a, end: b, text: t.into(), confidence: 0.9 };
    pn_speech::use_recogniser(Arc::new(Script::new("en", vec![h(0.5, 0.9, "nothing"), h(1.0, 1.6, "left to"), h(2.0, 4.0, "we had driven all night")])));
    let (app, id, f) = with("parted", &voice::narration("babble", &voice::EN, 0.25).0);
    let o = call(&app, "transcribe", json!({"op": "create", "ids": [id], "language": "en"}));
    assert!(o["transcripts"][0]["words"] == 8 && o["transcripts"][0]["estimated_times"] == 7, "{o}");
    let o = call(&app, "transcript", json!({"op": "get", "ids": [id], "detail": "words"}));
    let w: Vec<Value> = o["transcripts"][0]["words"].as_array().or(o["words"].as_array()).unwrap_or_else(|| panic!("{o}")).clone();
    let texts: Vec<&str> = w.iter().map(|w| w["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["nothing", "left", "to", "we", "had", "driven", "all", "night"]);
    assert!(w[0]["estimated"].is_null() && w[1..].iter().all(|w| w["estimated"] == true), "{o}");
    // it is kept in the project
    let p = serde_json::to_value(&*app.project().media.values().next().unwrap().transcripts[0]).unwrap();
    assert_eq!((p["words"][1][6].clone(), p["words"][0].as_array().unwrap().len()), (json!(true), 4), "{p}");
    std::fs::remove_file(f).unwrap();
}
/// On a clip without a grade `param_set node:<clip>/1` makes the node; `grade` and `grade_node` know it by the same number.
#[test]
fn a_node_is_named_by_its_place_everywhere() {
    let app = App::new(Engine::new());
    call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    call(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
    let clip = app.project().active().unwrap().video[0].clips[0].id;
    let curve = || app.project().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes[0].curves.clone();
    call(&app, "param_set", json!({"target": format!("node:{clip}/1"), "values": {"exposure": 0.5}}));
    let id = app.project().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes[0].id;
    assert_ne!(id, 1);
    let mut seen = vec![format!("{:?}", curve())];
    for (i, node) in [json!(1), json!(id), json!(format!("node:{clip}/1"))].into_iter().enumerate() {
        let y = 0.6 + i as f64 * 0.05;
        call(&app, "grade", json!({"op": "set_curve", "clip": format!("clip:{clip}"), "node": node, "curve": "y", "points": [[0, 0], [0.5, y], [1, 1]]}));
        let now = format!("{:?}", curve());
        assert!(!seen.contains(&now), "{node} changed nothing");
        seen.push(now)
    }
    // a place that there is not is still refused, with what there is
    let e = app.call(&Ctx::none(), "grade", json!({"op": "set_curve", "clip": format!("clip:{clip}"), "node": 2, "curve": "y", "points": [[0, 0], [1, 1]]})).err().unwrap();
    assert!(format!("{e:#}").contains(&format!("nodes: {id}")), "{e:#}");
    call(&app, "grade_node", json!({"op": "set", "clip": format!("clip:{clip}"), "node": 1, "values": {"label": "First"}}));
    assert_eq!(app.project().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes[0].label, "First");
    // removed only by its id
    let e = app.call(&Ctx::none(), "grade_node", json!({"op": "remove", "clip": format!("clip:{clip}"), "node": 1})).err().unwrap();
    assert!(format!("{e:#}").contains("no node 1"), "{e:#}");
    assert_eq!(app.project().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes.len(), 1);
}
