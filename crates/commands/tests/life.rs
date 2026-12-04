//! V-6, N1 of round 14: every change of the project and every file asks the life of the request that it is for. Here nobody looks whether the call was
//! cancelled (`Ctx::cancelled` says no): what refuses is the change itself. crates/pounce/tests/cancelled.rs has the real server and any time.
use pn_base::life::{self, Life};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat, save_image};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    clips: Vec<String>,
    sound: String,
    window: String,
    title: String,
    home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn files(d: &Path) -> BTreeMap<String, Vec<u8>> {
    let (mut out, mut todo) = (BTreeMap::new(), vec![d.to_path_buf()]);
    while let Some(x) = todo.pop() {
        for e in std::fs::read_dir(&x).into_iter().flatten().flatten() {
            let name = e.path().strip_prefix(d).unwrap().to_string_lossy().into_owned();
            if e.path().is_dir() {
                todo.push(e.path());
                out.insert(name + "/", vec![]);
            } else {
                out.insert(name, std::fs::read(e.path()).unwrap_or_default());
            }
        }
    }
    out
}
/// Names of files that are not the same.
fn others<'a>(a: &'a BTreeMap<String, Vec<u8>>, b: &'a BTreeMap<String, Vec<u8>>) -> impl Iterator<Item = &'a String> {
    a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))).filter(|k| a.get(*k) != b.get(*k))
}
impl Rig {
    fn new(name: &str) -> Rig {
        let home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-life-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        ["media", "more", "card", "luts"].iter().for_each(|x| std::fs::create_dir_all(dir.join(x)).unwrap());
        let picture = |f: PathBuf, d: f32| {
            let (w, h) = (320u32, 180u32);
            let px = (0..w * h).map(|k| ((k % w) as f32 + d, (k / w) as f32)).map(|(x, y)| [0.4 + 0.2 * (x * 0.31 + y * 0.17).sin(), 0.4 + 0.2 * (x * 0.13 - y * 0.29).cos(), 0.3, 1.0]).collect();
            save_image(&f, &Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 0.9).unwrap();
        };
        (0..40).for_each(|i| picture(dir.join(format!("media/s_{i:04}.jpg")), if i < 20 { 4.0 * (i as f32).sin() } else { 900.0 + i as f32 }));
        (0..4).for_each(|i| picture(dir.join(format!("more/a{i} x.jpg")), i as f32 * 7.0));
        (0..3u8).for_each(|i| std::fs::write(dir.join(format!("card/C{i}.MOV")), vec![i + 1; 3_000_000]).unwrap());
        std::fs::write(dir.join("luts/a.cube"), "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
        let wave: Vec<f32> = (0..96_000).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        pn_media::write_wav(&dir.join("media/tone.wav"), 48_000, 1, 16, &wave).unwrap();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]}));
        let m = call("media_import", json!({"paths": [dir.join("media/s_0000.jpg")], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].clone();
        let wav = call("media_import", json!({"paths": [dir.join("media/tone.wav")]}))["imported"][0]["id"].clone();
        let clips: Vec<String> = (0..2).map(|_| call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
        let sound = call("place", json!({"source": {"media": wav}, "mode": "overwrite", "at": 0}))["audio"][0].as_str().unwrap().to_string();
        let window = call("grade_node", json!({"op": "window_add", "clip": clips[0], "shape": "circle"}))["window"].as_str().unwrap().to_string();
        call("subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 1}));
        let title = call("title", json!({"op": "add", "text": "a", "at": 0, "dur": 1}))["clip"].as_str().unwrap().to_string();
        // media that moved
        std::fs::create_dir_all(dir.join("gone")).unwrap();
        std::fs::copy(dir.join("more/a0 x.jpg"), dir.join("gone/lost x.jpg")).unwrap();
        call("media_import", json!({"paths": [dir.join("gone/lost x.jpg")]}));
        std::fs::rename(dir.join("gone"), dir.join("found")).unwrap();
        call("project", json!({"op": "save_as", "path": dir.join("film.pounce")}));
        call("project", json!({"op": "save_copy", "path": dir.join("other.pounce")}));
        call("marker", json!({"op": "add", "at": 1, "name": "unsaved"}));
        Rig { app, dir, clips, sound, window, title, home }
    }
    /// What may take a while, or changes something outside of the project.
    fn calls(&self) -> Vec<(&'static str, Value)> {
        let d = |f: &str| self.dir.join(f);
        let many: Vec<Value> = (0..30).map(|i| json!({"tool": "marker", "args": {"op": "add", "at": i as f64 / 25.0, "name": format!("m{i}")}})).collect();
        vec![
            ("stabilize", json!({"op": "analyze", "clips": self.clips, "again": true})),
            ("motion_track", json!({"op": "run", "target": self.window, "range": "clip", "at": 0, "direction": "forward"})),
            ("media_analyze", json!({"op": "split_at_cuts", "clips": self.clips, "sensitivity": 1.0})),
            ("audio_process", json!({"op": "normalize", "clips": [self.sound], "mode": "lufs", "level": -20})),
            ("grade", json!({"op": "auto", "clips": self.clips})),
            ("grade", json!({"op": "match", "clips": [self.clips[1]], "reference": self.clips[0]})),
            ("media_import", json!({"paths": [d("more")], "as_sequence": false})),
            ("media_relink", json!({"op": "auto", "folders": [d("found")], "loose": true})),
            ("media_ingest", json!({"paths": [d("card")], "to": d("copies")})),
            ("project", json!({"op": "archive", "path": d("archive")})),
            ("frame_save", json!({"op": "contact_sheet", "path": d("sheet.jpg"), "count": 6})),
            ("batch", json!({"ops": many})),
            ("interchange", json!({"op": "export", "format": "otio", "path": d("out/f.otio")})),
            ("subtitle", json!({"op": "export_srt", "path": d("a.srt")})),
            ("lut", json!({"op": "import", "paths": [d("luts")]})),
            ("grade", json!({"op": "save", "clip": self.clips[0], "name": "mine"})),
            ("grade", json!({"op": "cdl_export", "path": d("a.cdl"), "clips": self.clips})),
            ("lut", json!({"op": "export", "clip": self.clips[0], "path": d("a.cube")})),
            ("library", json!({"op": "save", "from": self.title, "name": "mine"})),
            ("history", json!({"op": "jump", "index": 0})),
            ("project", json!({"op": "save"})),
            ("project", json!({"op": "save_copy", "path": d("b.pounce")})),
            ("project", json!({"op": "save_as", "path": d("c.pounce")})),
            // (what the person made and did not save is given up with a word: 280db4db8)
            ("project", json!({"op": "new", "path": d("n.pounce"), "discard": true})),
            ("project", json!({"op": "open", "path": d("other.pounce"), "discard": true})),
            ("media_proxy", json!({"op": "generate", "height": 180})),
            ("project", json!({"op": "autosave"})),
            ("marker", json!({"op": "add", "at": 1, "name": "x"})),
            ("media_manage", json!({"op": "copy", "to": d("all")})),
            ("project_package", json!({"op": "archive", "path": d("pack")})),
            ("project_package", json!({"op": "write", "path": d("film")})),
            ("still_export", json!({"op": "times", "at": [0, 0.5, 1], "folder": d("stills")})),
            ("project_template", json!({"op": "save", "name": "mine"})),
            ("snapshot", json!({"op": "add", "name": "s"})),
            ("sound_library", json!({"op": "index", "paths": [d("media")]})),
            ("project_manager", json!({"op": "duplicate", "path": d("other.pounce")})),
        ]
    }
    /// The film as it was saved, and one step.
    fn again(&self) {
        self.app.call(&Ctx::none(), "project", json!({"op": "open", "path": self.dir.join("film.pounce"), "discard": true})).unwrap();
        self.app.call(&Ctx::none(), "marker", json!({"op": "add", "at": 1, "name": "unsaved"})).unwrap();
    }
    fn state(&self) -> (u64, u64, String, BTreeMap<String, Vec<u8>>, BTreeMap<String, Vec<u8>>) {
        let mut home = files(self.home.path());
        // caches are nobody's, and the log has what was asked, also what was refused
        home.retain(|k, _| !k.starts_with("cache") && !(k.starts_with("Projects/") && (k.ends_with('/') || k.ends_with("/calls.jsonl"))));
        let doc = &self.app.engine.doc;
        (doc.revision(), doc.opened(), serde_json::to_string(&*self.app.project()).unwrap(), files(&self.dir), home)
    }
}
/// The life is over before it begins: every one of them is refused, and nothing is changed anywhere.
#[test]
fn nothing_is_begun_for_a_request_that_is_over() {
    let r = Rig::new("before");
    // (nothing is rendered)
    r.app.engine.exporter.close();
    let before = r.state();
    for (tool, a) in r.calls() {
        let l = Life::new();
        l.end();
        let e = life::of(l, || r.app.call(&Ctx { actor: "agent:x", ..Ctx::none() }, tool, a.clone()));
        let e = e.map(|o| o.json).expect_err(&format!("{tool} {a}"));
        assert!(format!("{e:#}").contains("cancelled; nothing was changed"), "{tool} {a}: {e:#}");
        let now = r.state();
        assert!(now.3 == before.3 && now.4 == before.4, "{tool} {a}: files {:?}", others(&before.3, &now.3).chain(others(&before.4, &now.4)).collect::<Vec<_>>());
        assert!(now == before, "{tool} {a}");
    }
    // none of them is wrong in another way
    for (tool, a) in r.calls() {
        let o = r.app.call(&Ctx { actor: "agent:x", ..Ctx::none() }, tool, a.clone());
        assert!(o.is_ok() || ["save", "archive"].contains(&a["op"].as_str().unwrap_or("")) && format!("{:#}", o.as_ref().err().unwrap()).contains("cannot"), "{tool} {a}: {:#}", o.err().unwrap());
        r.again();
    }
}
/// The life ends while it works (at each time that it reports), and nobody tells it to stop: what it found is not applied, and no file of it is left
/// but whole copies that were named.
#[test]
fn what_was_found_is_not_applied_after_the_end() {
    let r = Rig::new("within");
    r.app.engine.exporter.close();
    let before = r.state();
    let mut hit = 0;
    for (tool, a) in r.calls() {
        // how often it reports
        let n = AtomicUsize::new(0);
        let l = Life::new();
        let count = |_: f64, _: &str| _ = n.fetch_add(1, SeqCst);
        life::of(l.clone(), || {
            // the end comes at the last report: whatever it does after it
            let _ = r.app.call(&Ctx { progress: &count, cancelled: &|| false, actor: "agent:x" }, tool, if tool == "media_import" { json!({"paths": [r.dir.join("more")], "as_sequence": false, "dry_run": true}) } else { a.clone() });
        });
        let all = n.load(SeqCst);
        r.again();
        for d in ["copies", "archive", "all", "pack", "stills"] {
            let _ = std::fs::remove_dir_all(r.dir.join(d));
        }
        for f in files(&r.dir).keys().filter(|f| !before.3.contains_key(*f) && !f.ends_with('/')) {
            std::fs::remove_file(r.dir.join(f)).unwrap();
        }
        let _ = std::fs::remove_dir_all(r.dir.join("out"));
        let start = r.state();
        for at in [1, all / 2, all] {
            if at == 0 {
                continue;
            }
            let l = Life::new();
            let seen = AtomicUsize::new(0);
            let end = |_: f64, _: &str| {
                if seen.fetch_add(1, SeqCst) + 1 == at {
                    l.end()
                }
            };
            let o = life::of(l.clone(), || r.app.call(&Ctx { progress: &end, cancelled: &|| false, actor: "agent:x" }, tool, a.clone()));
            let now = r.state();
            if seen.load(SeqCst) < at {
                // it took another way this time
                r.again();
                continue;
            }
            hit += 1;
            assert_eq!((now.0, now.1), (start.0, start.1), "{tool} {a}, ended at {at} of {all}: {:?}", o.map(|o| o.json));
            assert!(now.2 == start.2 && now.4 == start.4, "{tool} {a}, ended at {at} of {all}: {:?}", others(&start.4, &now.4).collect::<Vec<_>>());
            let left: Vec<&String> = now.3.keys().filter(|k| !start.3.contains_key(*k)).collect();
            let did = l.did().join(", ");
            for f in left.iter().filter(|f| !f.ends_with('/')) {
                let name = f.rsplit('/').next().unwrap();
                let copies = ["media_ingest", "media_manage", "still_export"].contains(&tool);
                // (twenty are named, then how many more)
                assert!(copies && (name.ends_with(".mhl") || did.contains(name) || did.ends_with(" more")), "{tool} {a}, ended at {at} of {all}: {f} is left; {did}");
            }
            ["copies", "all", "stills"].iter().for_each(|d| _ = std::fs::remove_dir_all(r.dir.join(d)));
        }
    }
    assert!(hit > 20, "{hit}");
}
/// Media that are moved: stopped, what was whole is linked and its original gone; whoever is gone has nothing linked, and every original stays.
#[test]
fn a_move_that_is_stopped_keeps_its_part_and_one_that_is_over_does_not() {
    for over in [false, true] {
        let r = Rig::new(&format!("move-{over}"));
        r.app.engine.exporter.close();
        r.app.allow("all").unwrap();
        for n in ["u.wav", "v.wav"] {
            std::fs::copy(r.dir.join("media/tone.wav"), r.dir.join("more").join(n)).unwrap();
        }
        let o = r.app.call(&Ctx::none(), "media_import", json!({"paths": [r.dir.join("more/u.wav"), r.dir.join("more/v.wav")]})).unwrap().json;
        let ids: Vec<Value> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let (l, before) = (Life::new(), r.state());
        let told = |_: f64, what: &str| {
            if what.contains("v.wav") {
                if over { l.end() } else { l.stop() }
            }
        };
        let gone = || l.is_stopped();
        let o = life::of(l.clone(), || r.app.call(&Ctx { progress: &told, cancelled: &gone, actor: "agent:x" }, "media_manage", json!({"op": "move", "to": r.dir.join("moved"), "ids": ids})));
        let now = r.state();
        if over {
            let e = format!("{:#}", o.map(|o| o.json).unwrap_err());
            assert!(e.starts_with("cancelled; before that: ") && e.contains("u.wav"), "{e}");
            assert!((now.0, now.1, &now.2) == (before.0, before.1, &before.2));
            assert!(["u.wav", "v.wav"].iter().all(|n| r.dir.join("more").join(n).exists()));
        } else {
            let o = o.unwrap().json;
            assert!(o["cancelled"] == true && o["removed"].as_array().unwrap().len() == 1, "{o}");
            assert!(r.dir.join("moved/u.wav").exists() && !r.dir.join("more/u.wav").exists() && r.dir.join("more/v.wav").exists(), "{o}");
            assert!(r.app.project().media.values().any(|m| m.path.ends_with("moved/u.wav")));
        }
    }
}
