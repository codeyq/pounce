//! N4 of round 14 (target/scratch/review14-agent/agent-use-14.md), F4 of round 15: jobs that wait in the queue without a size, a rate or a colour of their own follow
//! their timeline and the project. An edit that changes one names it, with what it was, and how that is kept.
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
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|w| w.contains("waits in the queue and follows") || w.contains("more waiting jobs")).map(String::from).collect()
}
struct Film {
    app: Arc<App>,
    tl: String,
    dir: std::path::PathBuf,
    _home: Home,
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Film {
    fn new() -> Film {
        let _home = Home::new();
        let app = App::new(Engine::new());
        app.engine.exporter.close();
        let tl = ok(&app, "timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [1920, 1080]}))["timeline"].as_str().unwrap().to_string();
        ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}));
        let dir = std::env::temp_dir().join(format!("pn-follows-{}-{tl}", std::process::id()).replace(':', "-"));
        let dir = dir.join(format!("{:?}", std::thread::current().id()).replace(['(', ')'], ""));
        std::fs::create_dir_all(&dir).unwrap();
        Film { app, tl, dir, _home }
    }
    fn add(&self, n: &str, more: Value) -> String {
        let mut a = json!({"op": "add", "start": false, "path": self.dir.join(n)});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        ok(&self.app, "render", a)["job"].as_str().unwrap().to_string()
    }
}
#[test]
fn a_waiting_job_that_follows_is_named() {
    let f = Film::new();
    let app = &f.app;
    let own = f.add("own.mov", json!({}));
    let fixed = f.add("fixed.mov", json!({"settings": {"width": 1280, "height": 720, "rate": "24", "color_space": "rec709"}}));
    let sound = f.add("sound.wav", json!({"settings": {"kind": "audio_only", "audio": "pcm24"}}));
    // the size and the rate of its timeline
    for dry in [true, false] {
        let o = ok(app, "project_settings", json!({"op": "set", "values": {"timeline_size": [1080, 1920]}, "dry_run": dry}));
        let s = said(&o);
        assert!(s.len() == 1 && s[0].contains(&own) && s[0].contains("1080x1920 instead of 1920x1080") && s[0].contains("values={size: [1920, 1080]}"), "{o}");
        assert!(!s[0].contains(&fixed) && !s[0].contains(&sound), "{s:?}");
    }
    let o = ok(app, "project_settings", json!({"op": "set", "values": {"timeline_rate": "50"}}));
    assert!(said(&o).len() == 1 && said(&o)[0].contains("50 fps instead of 25") && said(&o)[0].contains("rate: 25"), "{o}");
    // the colour of the project
    let o = ok(app, "color_manage", json!({"op": "set", "values": {"output": "hlg"}}));
    let s = said(&o);
    assert!(s.len() == 1 && s[0].contains(&own) && s[0].contains("written in ") && s[0].contains("hlg") && s[0].contains("color_space: rec709"), "{o}");
    // what is said keeps it, word by word
    let before = ok(app, "job", json!({"op": "get", "job": own}))["delivery"].clone();
    ok(app, "render", json!({"op": "set", "job": own, "values": {"size": [1080, 1920], "rate": "50", "color_space": "rec709"}}));
    let o = ok(app, "color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    assert!(said(&o).is_empty(), "it has its own now: {o}");
    let o = ok(app, "project_settings", json!({"op": "set", "values": {"timeline_size": [1920, 1080], "timeline_rate": "25"}}));
    assert!(said(&o).is_empty(), "{o} {before}");
    assert_eq!(ok(app, "job", json!({"op": "get", "job": own}))["delivery"]["size"], json!([1080, 1920]));
}
#[test]
fn what_does_not_follow_is_not_named() {
    let f = Film::new();
    let app = &f.app;
    let own = f.add("own.mov", json!({}));
    for (tool, a) in [
        ("marker", json!({"op": "add", "at": 0})),
        ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s"}, "mode": "append"})),
        ("render", json!({"op": "set", "job": own, "values": {"size": [640, 360]}})),
        ("render", json!({"op": "set", "job": own, "values": {"size": null}})),
        ("timeline", json!({"op": "create", "name": "Other", "rate": "30", "size": [640, 360]})),
        ("project_settings", json!({"op": "set", "values": {"size": [640, 360]}})),
        ("render", json!({"op": "remove", "job": own})),
    ] {
        let o = ok(app, tool, a.clone());
        assert!(said(&o).is_empty(), "{tool} {a}: {o}");
    }
    ok(app, "timeline", json!({"op": "activate", "timeline": f.tl}));
    // what was asked of the job itself is not news
    let own = f.add("asked.mov", json!({}));
    let o = ok(app, "render", json!({"op": "set", "job": own, "values": {"size": [640, 360]}}));
    assert!(!said(&o).iter().any(|w| w.contains("follows")), "{o}");
    let o = ok(app, "batch", json!({"ops": [
        {"tool": "render", "args": {"op": "set", "job": own, "values": {"size": [1280, 720]}}},
        {"tool": "project_settings", "args": {"op": "set", "timeline": f.tl, "values": {"timeline_size": [640, 360]}}}]}));
    assert!(!said(&o).iter().any(|w| w.contains(&format!("{own} "))), "{o}");
    ok(app, "project_settings", json!({"op": "set", "timeline": f.tl, "values": {"timeline_size": [1920, 1080]}}));
    ok(app, "render", json!({"op": "remove", "job": own}));
    // in a batch once, at its end; to a person never; many are counted
    (0..9).for_each(|i| _ = f.add(&format!("j{i}.mov"), json!({})));
    let o = ok(app, "batch", json!({"ops": [
        {"tool": "project_settings", "args": {"op": "set", "timeline": f.tl, "values": {"timeline_size": [640, 360]}}},
        {"tool": "project_settings", "args": {"op": "set", "timeline": f.tl, "values": {"timeline_size": [320, 180]}}}]}));
    let s = said(&o);
    assert!(s.len() == 7 && s[0].contains("320x180 instead of 1920x1080") && s[6].contains("3 more waiting jobs"), "{s:?}");
    let o = as_(app, "person", "project_settings", json!({"op": "set", "timeline": f.tl, "values": {"timeline_size": [1920, 1080]}})).unwrap();
    assert!(said(&o).is_empty(), "{o}");
    // a job that was begun has the project as it was (its state is Queued: nothing is rendered here)
    let j = f.add("begun.mov", json!({}));
    ok(app, "render", json!({"op": "start", "job": j}));
    let o = ok(app, "project_settings", json!({"op": "set", "timeline": f.tl, "values": {"timeline_size": [640, 360]}}));
    assert!(!said(&o).iter().any(|w| w.contains(&format!("{j} "))), "{o}");
}
/// What follows into HDR with 8 bit is found by the check.
#[test]
fn hdr_in_8_bit_is_found() {
    let f = Film::new();
    let app = &f.app;
    let check = |j: &str| ok(app, "render", json!({"op": "check", "job": j}))["findings"].to_string();
    let a = f.add("a.mp4", json!({"preset": "h264_1080"}));
    let b = f.add("b.mov", json!({"preset": "master_prores"}));
    let p = f.add("p.png", json!({"settings": {"kind": "image_sequence", "image_format": "png8"}}));
    for j in [&a, &b, &p] {
        assert!(!check(j).contains("has 8 bit"), "{}", check(j));
    }
    let o = ok(app, "color_manage", json!({"op": "set", "values": {"output": "hlg"}}));
    assert_eq!(said(&o).len(), 3, "{o}");
    for j in [&a, &p] {
        assert!(check(j).contains("has 8 bit") && check(j).contains("color_space: rec709"), "{}", check(j));
    }
    assert!(!check(&b).contains("has 8 bit"), "{}", check(&b));
    ok(app, "render", json!({"op": "set", "job": a, "values": {"color_space": "rec709"}}));
    assert!(!check(&a).contains("has 8 bit"), "{}", check(&a));
}
