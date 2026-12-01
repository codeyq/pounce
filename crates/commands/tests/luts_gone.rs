//! Gate V-6, run 14 (target/scratch/review14-agent/agent-use-14.md), N3: a LUT file that is not there. What is measured, taken or judged without it says so, by the
//! file and the clip; a LUT that would be written without it is refused.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn cube(p: &Path, gain: f32) {
    let mut s = String::from("LUT_3D_SIZE 2\n");
    for i in 0..8 {
        let c = [i & 1, i >> 1 & 1, i >> 2 & 1].map(|v| v as f32 * gain);
        s += &format!("{} {} {}\n", c[0], c[1] * 0.5, c[2]);
    }
    std::fs::write(p, s).unwrap();
}
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    media: String,
    /// `a` has the LUT in its own node, `b` in its group's, `c` as its camera LUT, `d` has none.
    clips: [String; 4],
    _home: Home,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn kit(n: &str) -> Kit {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-luts-gone-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut media = vec![];
    for k in 0..2 {
        let px = (0..128 * 72).map(|i| [(i % 128) as f32 / 127.0, (i / 128) as f32 / 71.0, 0.2 + 0.2 * k as f32, 1.0]).collect();
        let f = dir.join(format!("p{k}.png"));
        std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w: 128, h: 72, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
        media.push(f);
    }
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [128, 72]}));
    let m: Vec<String> = media.iter().map(|f| ok(&app, "media_import", json!({"paths": [f], "as_sequence": false}))["imported"][0]["id"].as_str().unwrap().to_string()).collect();
    let clips: [String; 4] = std::array::from_fn(|i| ok(&app, "place", json!({"source": {"media": m[(i == 2) as usize], "duration": "1s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string());
    for (i, f) in ["own", "group", "camera"].iter().enumerate() {
        cube(&dir.join(format!("{f}.cube")), 0.5 + 0.1 * i as f32);
    }
    ok(&app, "lut", json!({"op": "apply", "lut": dir.join("own.cube"), "clips": [clips[0]]}));
    let g = ok(&app, "grade_group", json!({"op": "add", "clips": [clips[1]], "name": "Look"}))["group"].clone();
    let n = ok(&app, "grade_group", json!({"op": "grade", "group": g, "side": "after"}))["nodes"][0].clone();
    ok(&app, "lut", json!({"op": "apply", "lut": dir.join("group.cube"), "targets": [n]}));
    ok(&app, "media_set", json!({"op": "transform", "ids": [m[1]], "mode": "lut", "lut": dir.join("camera.cube")}));
    for c in &clips {
        ok(&app, "grade_node", json!({"op": "add", "clip": c}));
    }
    Kit { app, dir, media: m[1].clone(), clips, _home }
}
/// All of them, and the LUT whose name is in the answer of each clip.
fn calls(k: &Kit, c: &str, i: usize) -> Vec<(&'static str, Value)> {
    let d = |f: &str| k.dir.join(format!("{i}-{f}"));
    vec![
        ("scope_read", json!({"clip": c})),
        ("scope_read", json!({"clips": [c], "format": "compact"})),
        ("grade", json!({"op": "match", "clips": [c], "reference": k.clips[3], "dry_run": true})),
        ("grade", json!({"op": "match", "clips": [k.clips[3]], "reference": c, "dry_run": true})),
        ("grade", json!({"op": "auto", "clips": [c], "dry_run": true})),
        ("still", json!({"op": "grab", "clip": c})),
        ("frame_compare", json!({"a": c, "b": k.clips[3]})),
        ("lut", json!({"op": "export", "clip": c, "path": d("x.cube")})),
    ]
}
#[test]
fn what_is_done_without_a_lut_says_so() {
    let k = kit("says");
    let luts = ["own.cube", "group.cube", "camera.cube"];
    let run = |tool: &str, a: &Value| {
        let o = as_(&k.app, "agent:alice", tool, a.clone());
        o.map_or_else(|e| format!("refused: {e:#}"), |o| o["warnings"].to_string())
    };
    // as long as they are there: nothing of it
    for (i, c) in k.clips.iter().enumerate() {
        for (tool, a) in calls(&k, c, i) {
            let w = run(tool, &a);
            assert!(!w.contains("not there") && !w.starts_with("refused"), "{tool} {a}: {w}");
        }
    }
    let own = k.dir.join("0-x.cube");
    let right = std::fs::read(&own).unwrap();
    for f in luts {
        std::fs::rename(k.dir.join(f), k.dir.join(format!("{f}.away"))).unwrap();
    }
    for (i, c) in k.clips.iter().enumerate() {
        for (tool, a) in calls(&k, c, i + 10) {
            let w = run(tool, &a);
            let Some(f) = luts.get(i) else {
                assert!(!w.contains("not there"), "{tool} {a}: it has none: {w}");
                continue;
            };
            assert!(w.contains(&format!("{f} is not there")) && luts.iter().filter(|x| x != &f).all(|x| !w.contains(&format!("{x} is"))), "{tool} {a}: {f} is not named: {w}");
            if a["op"] == "export" {
                assert!(w.starts_with("refused") && w.contains("Nothing was written") && !Path::new(a["path"].as_str().unwrap()).exists(), "{w}");
            } else {
                assert!(!w.starts_with("refused"), "{tool} {a}: {w}");
            }
        }
    }
    // a grade as a file keeps the path of its own LUT; that of the group is not in it
    let w = run("grade", &json!({"op": "save", "clip": k.clips[0], "name": "x"}));
    assert!(w.contains("own.cube") && w.contains("is not there"), "{w}");
    let w = run("grade", &json!({"op": "save", "clip": k.clips[1], "name": "y"}));
    assert!(!w.contains("group.cube is not there") && w.contains("the group 'Look'"), "{w}");
    // a file of another kind is none either; one that is there again is used
    std::fs::write(k.dir.join("own.cube"), "nothing").unwrap();
    let w = run("lut", &json!({"op": "export", "clip": k.clips[0], "path": k.dir.join("bad.cube")}));
    assert!(w.starts_with("refused") && w.contains("cannot be read"), "{w}");
    std::fs::remove_file(k.dir.join("own.cube")).unwrap();
    std::fs::rename(k.dir.join("own.cube.away"), k.dir.join("own.cube")).unwrap();
    let w = run("lut", &json!({"op": "export", "clip": k.clips[0], "path": k.dir.join("again.cube")}));
    assert!(!w.starts_with("refused") && std::fs::read(k.dir.join("again.cube")).unwrap() == right, "{w}");
    // that of the timeline's own grade
    let t = k.app.project().active().unwrap().id;
    let n = ok(&k.app, "grade_node", json!({"op": "add", "clip": format!("timeline:{t}")}))["node"].to_string().replace('"', "");
    cube(&k.dir.join("whole.cube"), 0.9);
    ok(&k.app, "lut", json!({"op": "apply", "lut": k.dir.join("whole.cube"), "targets": [format!("node:timeline:{t}/{}", n.rsplit('/').next().unwrap().trim_start_matches("node:"))]}));
    let x = json!({"clip": k.clips[3]});
    assert!(!run("scope_read", &x).contains("whole.cube"));
    std::fs::remove_file(k.dir.join("whole.cube")).unwrap();
    let w = run("scope_read", &x);
    assert!(w.contains("whole.cube is not there: 't' (timeline:"), "{w}");
    assert!(!run("scope_read", &json!({"clip": k.clips[3], "bypass_grades": true})).contains("whole.cube"));
    // inside of a compound
    let o = ok(&k.app, "compound", json!({"op": "create", "clips": [k.clips[1]], "name": "inner"}));
    let c = o["clip"].as_str().or(o["video"].as_str()).or(o["video"][0].as_str()).unwrap_or_else(|| panic!("{o}")).to_string();
    let w = run("scope_read", &json!({"clip": c}));
    assert!(w.contains("group.cube is not there: clip:"), "{w}");
    // a node that is off takes no part
    std::fs::remove_file(k.dir.join("own.cube")).unwrap();
    let x = json!({"op": "export", "clip": k.clips[0], "path": k.dir.join("off.cube")});
    assert!(run("lut", &x).contains("own.cube is not there"));
    let id = k.app.project().active().unwrap().clip(k.clips[0].trim_start_matches("clip:").parse().unwrap()).unwrap().grade.as_ref().unwrap().nodes.iter().find(|n| !n.lut.is_empty()).unwrap().id;
    ok(&k.app, "grade_node", json!({"op": "set", "clip": k.clips[0], "node": id, "values": {"enabled": false}}));
    assert!(!run("lut", &x).starts_with("refused") && !run("scope_read", &json!({"clip": k.clips[0]})).contains("own.cube"));
    // a LUT as an effect of a clip, and of a node: here, and in what a check finds
    cube(&k.dir.join("fx.cube"), 0.7);
    ok(&k.app, "fx", json!({"op": "add", "clips": [k.clips[3]], "type": "lut", "values": {"path": k.dir.join("fx.cube")}}));
    let found = || ok(&k.app, "project", json!({"op": "validate"}))["findings"].to_string();
    assert!(!found().contains("fx.cube") && !run("scope_read", &json!({"clip": k.clips[3]})).contains("fx.cube"));
    std::fs::remove_file(k.dir.join("fx.cube")).unwrap();
    assert!(run("scope_read", &json!({"clip": k.clips[3]})).contains("fx.cube is not there: clip:"));
    assert!(found().contains("fx.cube is not there"), "{}", found());
    // the window has words of its own
    let o = as_(&k.app, "person", "scope_read", json!({"clip": c})).unwrap();
    assert!(o["frames"].is_array() && o["warnings"].is_null(), "{o}");
    let _ = &k.media;
}
/// Round 15, F2: what is delivered without a LUT: validate, add (waiting, at once, as a rehearsal) and start say so, as check does. Nothing is rendered here.
#[test]
fn a_delivery_without_a_lut_says_so() {
    let k = kit("deliver");
    k.app.engine.exporter.close();
    let out = |n: &str| k.dir.join(format!("{n}.mov"));
    let n = std::cell::Cell::new(0);
    let calls = |x: Value| -> Vec<(&str, String)> {
        n.set(n.get() + 1);
        let with = |a: Value| {
            let mut a = a.clone();
            x.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
            a
        };
        let words = |o: Value| o["warnings"].to_string();
        let i = n.get();
        let waits = ok(&k.app, "render", with(json!({"op": "add", "path": out(&format!("w{i}")), "start": false})));
        let job = waits["job"].clone();
        vec![
            ("validate", words(ok(&k.app, "render", with(json!({"op": "validate", "path": out(&format!("v{i}"))}))))),
            ("rehearsed", words(ok(&k.app, "render", with(json!({"op": "add", "path": out(&format!("d{i}")), "start": false, "dry_run": true}))))),
            ("waits", words(waits)),
            ("at once", words(ok(&k.app, "render", with(json!({"op": "add", "path": out(&format!("o{i}"))}))))),
            ("start", words(ok(&k.app, "render", json!({"op": "start", "job": job})))),
        ]
    };
    for (what, w) in calls(json!({})) {
        assert!(!w.contains(".cube"), "{what}: {w}");
    }
    let luts = ["own.cube", "group.cube", "camera.cube"];
    for f in luts {
        std::fs::remove_file(k.dir.join(f)).unwrap();
    }
    for (what, w) in calls(json!({})) {
        for (f, c) in luts.iter().zip(&k.clips) {
            assert!(w.contains(&format!("{f} is not there")) && w.contains(c), "{what}: {f}: {w}");
        }
    }
    // a part of it has only what lies there
    for (what, w) in calls(json!({"from": "1s", "to": "2s"})) {
        assert!(w.contains("group.cube") && !w.contains("own.cube") && !w.contains("camera.cube"), "{what}: {w}");
    }
    for (what, w) in calls(json!({"from": "3s"})) {
        assert!(!w.contains(".cube"), "{what}: {w}");
    }
    // sound alone has no LUTs
    let w = ok(&k.app, "render", json!({"op": "add", "path": k.dir.join("s.wav"), "start": false, "settings": {"kind": "audio_only", "audio": "pcm24"}}));
    assert!(!w["warnings"].to_string().contains(".cube"), "{w}");
    let w = as_(&k.app, "person", "render", json!({"op": "add", "path": out("p"), "start": false})).unwrap();
    assert!(!w["warnings"].to_string().contains(".cube"), "{w}");
}
