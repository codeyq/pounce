//! N8 of round 14 (target/scratch/review14-agent/agent-use-14.md): keys stay where they are when a clip gets a speed ramp, also behind its new end. That is said.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|w| w.contains("stay at their times")).map(String::from).collect()
}
#[test]
fn keys_that_a_ramp_leaves_are_named() {
    let home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-ramp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..125 {
        let px = vec![[i as f32 / 125.0, 0.3, 0.3, 1.0]; 32 * 18];
        pn_media::save_image(&dir.join(format!("s_{i:04}.png")), &pn_media::Image { w: 32, h: 18, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    let app: Arc<App> = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [32, 18]}));
    let m = ok(&app, "media_import", json!({"paths": [dir.join("s_0000.png")], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].clone();
    let c = ok(&app, "place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let ramp = |dry: bool| ok(&app, "speed", json!({"op": "points", "clip": c, "dry_run": dry, "points": [{"t": 0, "src": 0}, {"t": 1, "src": 1}, {"t": 3, "src": 5}]}));
    assert!(said(&ramp(true)).is_empty(), "there are none");
    for (t, v) in [(0.0, 0.0), (1.0, 50.0), (4.4, 100.0)] {
        ok(&app, "keyframe", json!({"op": "add", "target": c, "param": "opacity", "at": t, "value": v}));
    }
    ok(&app, "keyframe", json!({"op": "add", "target": c, "param": "position", "at": 2, "value": [10, 0]}));
    for dry in [true, false] {
        let o = ramp(dry);
        let w = said(&o);
        assert!(w.len() == 1 && w[0].contains(&format!("{c}: its 4 keys (")) && w[0].contains("opacity") && w[0].contains("position") && w[0].contains("1 of them behind its end (3.00 s)"), "{o}");
    }
    ok(&app, "history", json!({"op": "undo"}));
    let o = ok(&app, "speed", json!({"op": "ramp", "clip": c, "preset": "bullet"}));
    assert!(said(&o).len() == 1 && !said(&o)[0].contains("behind"), "a longer clip: {o}");
    ok(&app, "history", json!({"op": "undo"}));
    // a speed takes them along, as before; a person sees them
    let o = ok(&app, "speed", json!({"op": "set", "clip": c, "speed": 2}));
    assert!(said(&o).is_empty(), "{o}");
    ok(&app, "history", json!({"op": "undo"}));
    let o = as_(&app, "person", "speed", json!({"op": "points", "clip": c, "points": [{"t": 0, "src": 0}, {"t": 3, "src": 5}]})).unwrap();
    assert!(said(&o).is_empty(), "{o}");
    std::fs::remove_dir_all(dir).unwrap();
    drop(home);
}
