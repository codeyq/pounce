//! Gate V-6, run 16 (target/scratch/review16-agent/agent-use-16.md), G5: a clip above 16 times its speed, or nearly standing, is silent. Said where it is set, with the part
//! and with what is heard when the pitch is not kept, and by validate, add and check. crates/audio/tests/heard.rs holds the words against the sound.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// The sentences about sound that is not heard by its speed.
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|w| w.contains("the sound of")).map(String::from).collect()
}
#[track_caller]
fn says(o: &Value, words: &[&str]) {
    let s = said(o);
    assert!(s.len() == 1 && words.iter().all(|x| s[0].contains(x)), "{words:?} in {s:?}");
}
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    clip: String,
    media: String,
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn kit(n: &str) -> Kit {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-speed-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wave: Vec<f32> = (0..48_000 * 120).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
    pn_media::write_wav(&dir.join("tone.wav"), 48_000, 1, 16, &wave).unwrap();
    let app = App::new(Engine::new());
    app.engine.exporter.close();
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
    let media = ok(&app, "media_import", json!({"paths": [dir.join("tone.wav")]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let clip = ok(&app, "place", json!({"source": {"media": media}, "mode": "append"}))["audio"][0].as_str().unwrap().to_string();
    Kit { app, dir, clip, media, _home }
}
fn delivered(k: &Kit, n: &str) -> Vec<(&'static str, String)> {
    let p = |x: &str| k.dir.join(format!("{n}-{x}.wav"));
    let set = json!({"kind": "audio_only", "audio": "pcm24"});
    let words = |o: Value| {
        // the check has findings, the others warnings
        let f: Vec<String> = o["findings"].as_array().into_iter().flatten().map(|f| f["message"].as_str().unwrap_or("").to_string()).collect();
        format!("{}{}", o["warnings"], f.join("; "))
    };
    vec![
        ("validate", words(ok(&k.app, "render", json!({"op": "validate", "path": p("v"), "settings": set})))),
        ("add", words(ok(&k.app, "render", json!({"op": "add", "path": p("a"), "settings": set, "start": false})))),
        ("check", words(ok(&k.app, "render", json!({"op": "check"})))),
        ("project", words(ok(&k.app, "project", json!({"op": "validate"})))),
    ]
}
#[test]
fn speeds_at_which_nothing_is_heard_are_said_where_they_are_set() {
    let k = kit("set");
    let (app, c) = (&k.app, &k.clip);
    let set = |v: f64, more: Value| {
        let mut a = json!({"op": "set", "clip": c, "speed": v});
        more.as_object().unwrap().iter().for_each(|(k, x)| a[k] = x.clone());
        ok(app, "speed", a)
    };
    for v in [0.5, 2.0, 8.0, 16.0] {
        assert!(said(&set(v, json!({}))).is_empty(), "{v}");
    }
    says(&set(40.0, json!({"dry_run": true})), &[c, "'tone.wav' is silent at 40 times its speed, all of it", "followed up to 16 times", "preserve_pitch=false keeps it, 5.3 octaves higher"]);
    says(&set(40.0, json!({})), &["silent at 40 times"]);
    // it is said once: cut, moved, trimmed, copied it is what it was
    for (tool, a) in [
        ("edit", json!({"op": "split", "at": 1})),
        ("edit", json!({"op": "nudge", "clips": [c], "dt": "5f"})),
        ("edit", json!({"op": "rename", "clips": [c], "name": "x"})),
        ("timeline", json!({"op": "duplicate", "name": "copy"})),
        ("marker", json!({"op": "add", "at": 0})),
    ] {
        let o = ok(app, tool, a.clone());
        assert!(said(&o).is_empty(), "{tool} {a}: {o}");
    }
    for (what, w) in delivered(&k, "fast") {
        assert!(w.contains("silent by their speed") && w.contains(c.as_str()) && w.contains("at 40 times") && w.contains("preserve_pitch=false"), "{what}: {w}");
    }
    // not kept, its pitch is heard
    let o = set(40.0, json!({"preserve_pitch": false}));
    assert!(said(&o).is_empty(), "{o}");
    says(&set(40.0, json!({"preserve_pitch": true, "reverse": true})), &["silent at 40 times", "all of it"]);
    says(&ok(app, "param_set", json!({"target": c, "values": {"speed": 50}})), &["silent at 50 times"]);
    says(&ok(app, "param_set", json!({"targets": [c], "values": {"speed": 16.5}})), &["quieter at 16 times"]);
    // a higher pitch is less to do, a lower one more
    assert!(said(&ok(app, "param_set", json!({"target": c, "values": {"speed": 20, "pitch": 12}}))).is_empty());
    says(&ok(app, "param_set", json!({"target": c, "values": {"pitch": -12}})), &["silent at 20 times"]);
    says(&ok(app, "param_set", json!({"target": c, "values": {"speed": 10}})), &["silent at 10 times", "octaves higher"]);
    ok(app, "param_set", json!({"target": c, "values": {"pitch": 0, "speed": 1}}));
    // nearly standing
    says(&set(0.015, json!({"keep_duration": true})), &["silent at 0.015 times its speed", "below 0.02 it stands", "octaves lower"]);
    says(&set(0.04, json!({"keep_duration": true})), &["quieter at 0.04 times"]);
    says(&set(0.01, json!({"keep_duration": true})), &["silent at 0.01 times", "not heard either"]);
    ok(app, "speed", json!({"op": "set", "clip": c, "speed": 1, "keep_duration": true}));
    // placed at a speed
    says(&ok(app, "place", json!({"source": {"media": k.media, "speed": 30}, "mode": "append"})), &["silent at 30 times"]);
    // in a batch, and to a person
    let b = ok(app, "batch", json!({"ops": [{"tool": "speed", "args": {"op": "set", "clip": c, "speed": 25}}]}));
    assert!(said(&b).len() == 1, "{b}");
    let o = as_(app, "person", "speed", json!({"op": "set", "clip": c, "speed": 33})).unwrap();
    assert!(said(&o).is_empty(), "{o}");
}
#[test]
fn the_part_of_a_ramp_and_the_outside_of_a_compound() {
    let k = kit("ramp");
    let (app, c) = (&k.app, &k.clip);
    let points = json!([{"t": 0, "src": 0}, {"t": 2, "src": 2}, {"t": 3, "src": 82}, {"t": 4, "src": 83}, {"t": 5, "src": 83}, {"t": 6, "src": 84}]);
    let o = ok(app, "speed", json!({"op": "points", "clip": c, "points": points, "dur": 6}));
    says(&o, &[c, "silent at up to 80 times its speed, 00:00:02:00 to 00:00:03:00", "preserve_pitch=false keeps it"]);
    assert!(!said(&o)[0].contains("more part"), "what stands has no sound to be missed: {o}");
    for (what, w) in delivered(&k, "ramp") {
        assert!(w.contains("silent by their speed") && w.contains("00:00:02:00 to 00:00:03:00"), "{what}: {w}");
    }
    // a range without it
    let set = json!({"kind": "audio_only", "audio": "pcm24"});
    let o = ok(app, "render", json!({"op": "validate", "path": k.dir.join("r.wav"), "settings": set, "from": "4s", "to": "6s"}));
    assert!(!o["warnings"].to_string().contains("by their speed"), "{o}");
    // two parts
    let o = ok(app, "speed", json!({"op": "points", "clip": c, "dur": 5, "points": [{"t": 0, "src": 0}, {"t": 1, "src": 40}, {"t": 2, "src": 41}, {"t": 3, "src": 81}, {"t": 5, "src": 83}]}));
    says(&o, &["and 1 more part"]);
    // a compound that is fast: what is inside is not, what is outside is
    ok(app, "speed", json!({"op": "reset", "clip": c}));
    let o = ok(app, "compound", json!({"op": "create", "clips": [c], "name": "in"}));
    let outer = o["clip"].as_str().unwrap().to_string();
    says(&ok(app, "speed", json!({"op": "set", "clip": outer, "speed": 20})), &[&outer, "silent at 20 times"]);
    ok(app, "speed", json!({"op": "set", "clip": outer, "speed": 1}));
    // and one that is fast inside is found from outside
    let inner = o["timeline"].as_str().unwrap().to_string();
    ok(app, "speed", json!({"op": "set", "clip": c, "speed": 20, "timeline": inner}));
    for (what, w) in delivered(&k, "in") {
        assert!(w.contains("silent by their speed") && w.contains(c.as_str()), "{what}: {w}");
    }
    // a muted track, a clip that is off, a frozen one
    let silent = |k: &Kit| delivered(k, "q").iter().any(|x| x.0 == "check" && x.1.contains("by their speed"));
    ok(app, "batch", json!({"force": true, "ops": [{"tool": "track", "args": {"op": "set", "track": "A1", "values": {"muted": true}, "timeline": inner}}]}));
    assert!(!silent(&k));
    ok(app, "track", json!({"op": "set", "track": "A1", "values": {"muted": false}, "timeline": inner}));
    assert!(silent(&k));
    ok(app, "batch", json!({"force": true, "ops": [{"tool": "edit", "args": {"op": "disable", "clips": [c], "timeline": inner}}]}));
    assert!(!silent(&k));
}
