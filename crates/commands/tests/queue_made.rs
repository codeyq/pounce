//! Gate V-6, run 11 (target/scratch/review11-agent/agent-use-11.md): what a job of the render queue is made of. V1: without a preset it is the timeline as it
//! is, and what `validate` says of a call is what `add` makes of it. V2: the timeline that the draft was given.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, PRESETS};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

fn run_as(app: &App, actor: &'static str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    run_as(app, "agent:alice", tool, a)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn rig(n: &str) -> Rig {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-made-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "made", "rate": "25", "discard": true}));
    let r = Rig { app, dir, _home };
    r.timeline("HD", [1920, 1080], "25", 48000);
    r
}
impl Rig {
    fn timeline(&self, name: &str, size: [u32; 2], rate: &str, sound: u32) -> String {
        ok(&self.app, "timeline", json!({"op": "create", "name": name, "rate": rate, "size": size}));
        if sound != 48000 {
            ok(&self.app, "param_set", json!({"target": format!("timeline:{}", self.app.project().active_sequence), "values": {"sample_rate": sound.to_string()}}));
        }
        ok(&self.app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 2}, "mode": "overwrite", "at": 0, "track": "V1"}));
        format!("timeline:{}", self.app.project().active_sequence)
    }
    fn job(&self, o: &Value) -> pn_model::RenderJob {
        self.app.project().queue.iter().find(|j| Some(format!("job:{}", j.id).as_str()) == o["job"].as_str()).cloned().unwrap_or_else(|| panic!("{o}"))
    }
    fn settings(&self, o: &Value) -> ExportSettings {
        ExportSettings::from_params(&self.job(o).params).unwrap()
    }
}
/// The simplest call there is: the timeline as it is, whatever the window has chosen for its next job.
#[test]
fn v1_a_job_without_a_preset_is_the_timeline_as_it_is() {
    let r = rig("plain");
    let app = &r.app;
    let mut bad: Vec<String> = vec![];
    for (name, size, rate) in [("a", [1920, 1080], "25"), ("b", [1280, 720], "30"), ("c", [3840, 2160], "24"), ("d", [1080, 1920], "50"), ("e", [7680, 4320], "23.976"), ("f", [640, 480], "25")] {
        r.timeline(name, size, rate, 48000);
        for chosen in [None, Some("youtube_4k"), Some("master_prores")] {
            if let Some(p) = chosen {
                run_as(app, "person", "render", json!({"op": "set", "job": "job:0", "preset": p, "values": {"loudness_on": true, "bitrate_mbps": 5}})).unwrap();
            }
            for actor in ["agent:alice", "cli"] {
                for (k, (path, values, codec)) in [("x.mov", None, "hevc10"), ("x.mp4", None, "hevc10"), ("", None, "hevc10"), ("y.mov", Some(json!({"codec": "prores422_hq"})), "prores422_hq"), ("z.mp4", Some(json!({"codec": "hevc", "audio": "none"})), "hevc"), ("", Some(json!({"timecode_track": false})), "hevc10")].into_iter().enumerate() {
                    let mut a = json!({"op": "add", "start": false, "dry_run": false});
                    if !path.is_empty() {
                        a["path"] = json!(r.dir.join(format!("{name}{k}{path}")));
                    }
                    if let Some(v) = &values {
                        a["values"] = v.clone();
                    }
                    let o = run_as(app, actor, "render", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
                    let d = &o["delivery"];
                    let fits = d["preset"].is_null() && d["size"] == json!(size) && d["rate"] == rate && d["codec"] == codec && d["loudness"]["target_lufs"].is_null() && d["loudness"]["why"].as_str().is_some_and(|w| w.contains(if d["audio"].is_null() { "no sound" } else { "mix as it is" }));
                    if !fits {
                        bad.push(format!("{name} {chosen:?} {actor} {a}: {d}"));
                    }
                    let s = r.settings(&o);
                    if (s.width, s.height, s.rate, s.loudness_lufs, s.bitrate_mbps) != (0, 0, None, None, 0.0) {
                        bad.push(format!("{name} {chosen:?} {actor} {a}: {s:?}"));
                    }
                    // that the draft has other settings is said, and how it is queued as it is
                    let w = o["warnings"].to_string();
                    if chosen.is_some() != (w.contains("job:0") && w.contains("duplicate") && w.contains(chosen.unwrap_or(""))) {
                        bad.push(format!("{name} {chosen:?} {actor} {a}: {w}"));
                    }
                    app.engine.doc.undo();
                }
            }
            // the window's own new job is what it shows, and what it is made of is said
            let o = run_as(app, "person", "render", json!({"op": "add", "start": false})).unwrap();
            let want = chosen.unwrap_or("youtube_4k");
            if o["delivery"]["preset"] != want || o["delivery"]["loudness"]["target_lufs"].is_null() || !o["warnings"].is_null() && o["warnings"].to_string().contains("duplicate") {
                bad.push(format!("{name} {chosen:?}: the window: {o}"));
            }
            app.engine.doc.undo();
            // as it is
            let o = ok(app, "render", json!({"op": "duplicate", "job": "job:0"}));
            if o["delivery"]["preset"] != want {
                bad.push(format!("{name} {chosen:?}: copied: {o}"));
            }
            app.engine.doc.undo();
            if chosen.is_some() {
                app.engine.doc.undo();
            }
        }
    }
    assert!(bad.is_empty(), "{}: {:#?}", bad.len(), &bad[..bad.len().min(12)]);
}
/// Where it goes and what it is called come from the draft; with a preset or settings nothing is said of it.
#[test]
fn v1_the_place_is_the_drafts() {
    let r = rig("place");
    let app = &r.app;
    ok(app, "render", json!({"op": "set", "job": "job:0", "preset": "master_prores", "values": {"location": r.dir, "file_name": "{timeline} x"}}));
    for a in [json!({}), json!({"preset": "h264_1080"}), json!({"settings": {}}), json!({"values": {"codec": "h264"}})] {
        let mut a = a;
        (a["op"], a["start"]) = (json!("add"), json!(false));
        let o = ok(app, "render", a.clone());
        let path = o["path"].as_str().unwrap();
        assert!(path.starts_with(r.dir.to_str().unwrap()) && path.contains("HD x"), "{a}: {o}");
        assert_eq!(o["warnings"].to_string().contains("duplicate"), a.get("preset").is_none() && a.get("settings").is_none(), "{a}: {o}");
        app.engine.doc.undo();
    }
    // and without preset and settings the part of the timeline: what its range says, its begin and end
    ok(app, "timeline", json!({"op": "set_range", "in": "1", "out": "1.4"}));
    let frames = |a: Value| ok(app, "render", a)["range"]["frames"].as_i64();
    let add = json!({"op": "add", "start": false});
    assert_eq!(frames(add.clone()), Some(10));
    ok(app, "render", json!({"op": "set", "job": "job:0", "values": {"range": "all"}}));
    assert_eq!(frames(add.clone()), Some(50));
    ok(app, "render", json!({"op": "set", "job": "job:0", "values": {"range": "in_out"}, "to": "1.2s"}));
    assert_eq!(frames(add), Some(5));
}
/// Settings that an agent gives the draft are said not to be what `add` takes, with what does; a person's are, and what `add` does take says nothing.
#[test]
fn v1_settings_of_the_draft_are_said() {
    let r = rig("said");
    let app = &r.app;
    let said = |o: &Value| o["warnings"].to_string().contains("not its settings");
    for (a, want) in [
        (json!({"preset": "master_prores"}), true),
        (json!({"values": {"codec": "h264"}}), true),
        (json!({"values": {"loudness_on": false, "file_name": "x"}}), true),
        (json!({"values": {"file_name": "x", "location": r.dir, "range": "all", "title": "t"}}), false),
        (json!({"from": "1s"}), false),
        (json!({"timeline": "HD"}), false),
        (json!({"name": "n"}), false),
    ] {
        let mut x = a.clone();
        (x["op"], x["job"]) = (json!("set"), json!("job:0"));
        for (tool, x) in [Some(("render", x)), a.get("values").map(|v| ("param_set", json!({"target": "job:0", "values": v})))].into_iter().flatten() {
            let at = app.engine.doc.position().0;
            let back = || while app.engine.doc.position().0 > at && app.engine.doc.undo() {};
            assert!(!said(&run_as(app, "person", tool, x.clone()).unwrap()), "{x}");
            back();
            assert_eq!(said(&ok(app, tool, x.clone())), want, "{x}");
            // it has that already
            assert!(!said(&ok(app, tool, x.clone())), "{x}");
            // and what was said when it was set is said when a job is added
            let o = ok(app, "render", json!({"op": "add", "start": false, "timeline": "HD"}));
            assert_eq!(o["warnings"].to_string().contains("duplicate"), want, "{x}: {o}");
            back();
            assert!(app.project().queue.is_empty() && app.project().draft == pn_model::RenderJob::default(), "{x}: {:?}", app.project().draft);
        }
    }
    ok(app, "render", json!({"op": "set", "job": "job:0", "preset": "wav"}));
    let j = ok(app, "render", json!({"op": "duplicate", "job": "job:0"}))["job"].clone();
    assert!(!said(&ok(app, "render", json!({"op": "set", "job": j, "preset": "h264_1080"}))), "a job of the queue has its own");
}
/// What a job will be stands in every answer that makes or shows one: preset, size, rate, codec, and the loudness with the reason for it.
#[test]
fn v1_what_a_job_is_made_of_is_named() {
    let r = rig("named");
    let app = &r.app;
    let mut bad: Vec<String> = vec![];
    let cases = [
        (json!({"preset": "youtube_4k"}), json!({"preset": "youtube_4k", "size": [3840, 2160], "rate": "25", "codec": "hevc10", "audio": "aac"}), Some((-14.0, "youtube_4k"))),
        (json!({"preset": "h264_1080"}), json!({"preset": "h264_1080", "size": [1920, 1080], "rate": "25", "codec": "h264", "audio": "aac"}), None),
        (json!({"preset": "youtube_1080", "values": {"loudness_lufs": -16}}), json!({"preset": "youtube_1080", "size": [1920, 1080], "codec": "hevc10"}), Some((-16.0, "this job"))),
        (json!({"preset": "youtube_1080", "values": {"loudness_on": false}}), json!({"preset": "youtube_1080"}), None),
        (json!({"settings": {"codec": "prores422", "audio": "pcm24", "rate": "50", "width": 1280, "height": 720}}), json!({"preset": null, "size": [1280, 720], "rate": "50", "codec": "prores422", "audio": "pcm24"}), None),
        (json!({"settings": {"loudness_lufs": -23}}), json!({"preset": null, "size": [1920, 1080], "codec": "hevc10"}), Some((-23.0, "this job"))),
        (json!({"preset": "wav"}), json!({"preset": "wav", "size": null, "rate": null, "codec": "pcm24", "audio": "pcm24"}), None),
        (json!({"preset": "exr_acescg"}), json!({"preset": "exr_acescg", "size": [1920, 1080], "rate": "25", "codec": "exr", "audio": null}), None),
        (json!({"settings": {"kind": "still", "image_format": "png8"}}), json!({"preset": null, "size": [1920, 1080], "rate": null, "codec": "png8", "audio": null}), None),
        (json!({"settings": {"audio": "none"}}), json!({"codec": "hevc10", "audio": null}), None),
        (json!({"settings": {"audio": "none", "loudness_lufs": -14}}), json!({"codec": "hevc10", "audio": null}), None),
        (json!({"values": {"size": [960, 0]}}), json!({"preset": null, "size": [960, 540], "codec": "hevc10"}), None),
    ];
    for (more, want, loud) in cases {
        let mut a = json!({"op": "add", "start": false});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        let o = ok(app, "render", a.clone());
        let j = o["job"].as_str().unwrap().to_string();
        let mut looks = |what: &str, d: &Value| {
            let mut wrong: Vec<String> = want.as_object().unwrap().iter().filter(|(k, v)| d[*k] != **v).map(|(k, v)| format!("{k} {} not {v}", d[k])).collect();
            let l = &d["loudness"];
            let why = l["why"].as_str().unwrap_or("");
            match loud {
                Some((n, w)) if l["target_lufs"] == n && why.contains(w) => {}
                None if l.is_object() && l["target_lufs"].is_null() && (why.contains("mix as it is") || why.contains("no sound")) => {}
                _ => wrong.push(format!("loudness {l}, not {loud:?}")),
            }
            if !wrong.is_empty() {
                bad.push(format!("{what} {more}: {wrong:?}"));
            }
        };
        looks("add", &o["delivery"]);
        looks("get", &ok(app, "job", json!({"op": "get", "job": j}))["delivery"]);
        looks("list", &ok(app, "job", json!({"op": "list"}))["jobs"].as_array().unwrap().iter().find(|x| x["job"] == j.as_str()).unwrap()["delivery"]);
        looks("check", &ok(app, "render", json!({"op": "check", "job": j}))["delivery"]);
        looks("duplicate", &ok(app, "render", json!({"op": "duplicate", "job": j}))["delivery"]);
        looks("set", &ok(app, "render", json!({"op": "set", "job": j, "name": "n"}))["delivery"]);
        let o = ok(app, "render", json!({"op": "set", "job": j, "preset": "master_prores"}));
        if o["delivery"]["preset"] != "master_prores" || o["delivery"]["codec"] != "prores422_hq" || !o["delivery"]["loudness"]["target_lufs"].is_null() {
            bad.push(format!("set to another preset: {o}"));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
/// What `validate` says of a call is what `add` makes of it, for every path, codec, size of the timeline and preset, by settings and by values.
#[test]
fn v1_validate_says_what_add_makes() {
    let r = rig("same");
    let app = &r.app;
    let codecs = ["", "h264", "hevc", "hevc10", "hevc42210", "prores422_proxy", "prores422_lt", "prores422", "prores422_hq", "prores4444", "prores4444_xq"];
    let presets: Vec<&str> = std::iter::once("").chain(PRESETS.iter().map(|p| p.id)).collect();
    let more = [json!({}), json!({"kind": "audio_only"}), json!({"kind": "still", "image_format": "png16"}), json!({"kind": "image_sequence", "image_format": "exr"}), json!({"audio": "none"}), json!({"audio": "pcm24"})];
    let paths = ["a.mov", "a.mp4", "a.wav", "a.png", "a.exr", "a.tif", "a.jpg", "a.heic", "a.dpx", "a.mkv", "a", "A.MOV"];
    let (mut n, mut taken, mut refused, mut bad) = (0, 0, 0, vec![]);
    for (name, size, rate, sound) in [("HD2", [1920, 1080], "25", 48000), ("UHD", [3840, 2160], "24", 48000), ("up", [1080, 1920], "30", 96000), ("odd", [642, 362], "50", 44100), ("8K", [7680, 4320], "23.976", 48000)] {
        r.timeline(name, size, rate, sound);
        for preset in &presets {
            for (c, codec) in codecs.iter().enumerate() {
                for (p, path) in paths.iter().enumerate() {
                    // every pair, and the rest in turn
                    let m = &more[(c + p + n) % more.len()];
                    let mut a = json!({"path": r.dir.join(path)});
                    if !preset.is_empty() {
                        a["preset"] = json!(preset);
                    }
                    let mut v = m.clone();
                    if !codec.is_empty() {
                        v["codec"] = json!(codec);
                    }
                    let key = if n % 2 == 0 { "settings" } else { "values" };
                    if v.as_object().is_some_and(|o| !o.is_empty()) {
                        a[key] = v;
                    }
                    if n % 7 == 0 {
                        a["from"] = json!("1s");
                    }
                    n += 1;
                    let with = |op: &str| {
                        let mut a = a.clone();
                        a["op"] = json!(op);
                        if op == "add" {
                            a["start"] = json!(false);
                        }
                        run(app, "render", a)
                    };
                    match (with("validate"), with("add")) {
                        (Ok(v), Ok(o)) => {
                            taken += 1;
                            let s = r.settings(&o);
                            let said: ExportSettings = serde_json::from_value(v["settings"].clone()).unwrap();
                            let same = serde_json::to_value(&said).unwrap() == serde_json::to_value(&s).unwrap() && v["frames"] == o["range"]["frames"] && v["delivery"] == o["delivery"] && v["path"] == o["path"] && v["timeline"] == o["timeline"];
                            if !same {
                                bad.push(format!("{name} {a}: validate {} {}, add {} {s:?}", v["settings"], v["delivery"], o["delivery"]));
                            }
                            app.engine.doc.undo();
                        }
                        (Err(_), Err(_)) => refused += 1,
                        (v, o) => {
                            if o.is_ok() {
                                app.engine.doc.undo();
                            }
                            bad.push(format!("{name} {a}: validate {v:?}, add {o:?}"))
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of {n}: {:#?}", bad.len(), &bad[..bad.len().min(8)]);
    assert!(taken > 1200 && refused > 2000, "{n}: {taken} taken, {refused} refused");
}
/// V2: the timeline that the draft was given is the one that is queued, by every way that shows and adds it; one that is gone is not.
#[test]
fn v2_the_timeline_of_the_draft() {
    let r = rig("draft");
    let app = &r.app;
    let one = format!("timeline:{}", app.project().active_sequence);
    let two = r.timeline("two", [640, 360], "50", 48000);
    ok(app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 5}, "mode": "overwrite", "at": 0, "track": "V1"}));
    ok(app, "timeline", json!({"op": "activate", "timeline": one}));
    // none of its own: the one that is open
    let o = ok(app, "render", json!({"op": "add", "start": false}));
    assert_eq!((o["timeline"].as_str(), o["range"]["frames"].as_i64()), (Some(one.as_str()), Some(50)), "{o}");
    ok(app, "render", json!({"op": "set", "job": "job:0", "timeline": "two", "from": "1s"}));
    for (what, a) in [("plain", json!({})), ("with a preset", json!({"preset": "h264_1080"})), ("with values", json!({"values": {"codec": "h264"}})), ("with settings", json!({"settings": {"codec": "h264"}})), ("with a path", json!({"path": r.dir.join("v.mov")}))] {
        for op in ["add", "validate", "check"] {
            let mut x = a.clone();
            x["op"] = json!(op);
            match op {
                "add" => x["start"] = json!(false),
                "validate" if x["path"].is_null() => x["path"] = json!(r.dir.join("w.mov")),
                "check" => x = json!({"op": "check", "job": "job:0"}),
                _ => {}
            }
            let o = ok(app, "render", x.clone());
            assert_eq!(o["timeline"].as_str(), Some(two.as_str()), "{what} {x}: {o}");
            if op == "add" {
                assert_eq!(format!("timeline:{}", r.job(&o).sequence), two, "{what}");
                assert_eq!(o["delivery"]["rate"], "50", "{what}: {o}");
                assert_eq!(o["range"]["from"]["f"], if a.get("preset").is_some() || a.get("settings").is_some() { 0 } else { 50 }, "{what}: {o}");
            }
        }
    }
    // one that is named, and the window's: the one that is open
    let o = ok(app, "render", json!({"op": "add", "start": false, "timeline": one}));
    assert_eq!((o["timeline"].as_str(), o["range"]["from"]["f"].as_i64(), o["range"]["frames"].as_i64()), (Some(one.as_str()), Some(0), Some(50)), "its times are of its timeline: {o}");
    let o = run_as(app, "person", "render", json!({"op": "add", "start": false})).unwrap();
    assert_eq!((o["timeline"].as_str(), o["range"]["frames"].as_i64()), (Some(one.as_str()), Some(50)), "{o}");
    // rehearsed and in a batch
    let o = ok(app, "render", json!({"op": "add", "start": false, "dry_run": true}));
    assert_eq!(o["timeline"].as_str(), Some(two.as_str()), "{o}");
    let o = ok(app, "batch", json!({"ops": [{"tool": "render", "args": {"op": "add", "start": false}}]}));
    assert_eq!(o["results"][0]["timeline"].as_str(), Some(two.as_str()), "{o}");
    // gone: refused as check says it
    ok(app, "timeline", json!({"op": "delete", "timeline": two}));
    let c = ok(app, "render", json!({"op": "check", "job": "job:0"}));
    assert!(c["ok"] == false && c["findings"].to_string().contains("there is no timeline to render"), "{c}");
    let (p, rev) = (app.project(), app.engine.doc.revision());
    for a in [json!({"op": "add", "start": false}), json!({"op": "add", "start": false, "preset": "h264_1080"}), json!({"op": "add", "start": false, "dry_run": true}), json!({"op": "validate", "path": r.dir.join("u.mov")}), json!({"op": "duplicate", "job": "job:0"})] {
        let e = run(app, "render", a.clone()).map(|o| panic!("{a} was done: {o}")).unwrap_err();
        let e = format!("{e:#}");
        assert!(["there is no timeline to render", "job:0", &two, "timeline="].iter().all(|w| e.contains(w)), "{a}: {e}");
    }
    assert!(app.project() == p && app.engine.doc.revision() == rev);
    let o = ok(app, "render", json!({"op": "add", "start": false, "timeline": one}));
    assert_eq!(o["timeline"].as_str(), Some(one.as_str()), "one that is named is there: {o}");
    ok(app, "render", json!({"op": "set", "job": "job:0", "timeline": one, "from": ""}));
    let o = ok(app, "render", json!({"op": "add", "start": false}));
    assert_eq!((o["timeline"].as_str(), o["range"]["frames"].as_i64()), (Some(one.as_str()), Some(50)), "{o}");
}
