//! play-transport: what was played is played again, and stopped with its return the playhead is where the playing began.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

#[test]
fn again_and_back() {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 60, ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let call = |a: Value| app.call(&Ctx::none(), "playback", a.clone()).map(|o| o.json).map_err(|e| format!("{e:#}"));
    let ok = |a: Value| call(a.clone()).unwrap_or_else(|e| panic!("{a}: {e}"));
    let at = |v: &Value| v["f"].as_i64().unwrap_or_else(|| panic!("{v}"));
    for a in [json!({"op": "again"}), json!({"op": "stop", "back": true})] {
        assert!(call(a.clone()).unwrap_err().contains("nothing was played yet"), "{a}");
    }
    let o = ok(json!({"op": "state"}));
    assert!(o["playing"] == false && o["began"].is_null(), "{o}");
    let o = ok(json!({"op": "range", "from": "4s", "to": "50s", "speed": 0.25}));
    assert!(o["playing"] == true && at(&o["began"]) == 100, "{o}");
    let t0 = std::time::Instant::now();
    while at(&ok(json!({"op": "state"}))["at"]) < 103 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(t0.elapsed().as_secs() < 60);
    }
    let o = ok(json!({"op": "stop", "back": true}));
    assert!(o["playing"] == false && at(&o["at"]) == 100, "{o}");
    let o = ok(json!({"op": "again"}));
    assert!(o["playing"] == true && o["speed"] == 0.25 && at(&o["range"][0]) == 100 && at(&o["range"][1]) == 1250, "{o}");
    // a plain stop stays where it is
    let t0 = std::time::Instant::now();
    while at(&ok(json!({"op": "state"}))["at"]) < 103 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(t0.elapsed().as_secs() < 60);
    }
    let o = ok(json!({"op": "stop"}));
    assert!(o["playing"] == false && at(&o["at"]) >= 102 && at(&o["began"]) == 100, "{o}");
    let rev = app.engine.doc.revision();
    ok(json!({"op": "again"}));
    ok(json!({"op": "stop", "back": true}));
    assert_eq!(app.engine.doc.revision(), rev, "nothing of the project changes");
    for (a, says) in [(json!({"op": "range", "back": true}), "back"), (json!({"op": "again", "speed": 2}), "speed")] {
        assert!(call(a.clone()).unwrap_err().contains(says), "{a}");
    }
}
