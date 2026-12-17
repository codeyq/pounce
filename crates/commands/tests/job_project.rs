//! V-6, Z1: a long call belongs to the project that it was started for, by identity. Whatever is open when it ends (another project, a copy with the
//! same ids, the same file opened again, another one and back again) stays as it is, and the call says so. What was deleted meanwhile is named, the
//! rest is done. On short pieces of the camera kit (media/kit); nothing is encoded, nothing is heard.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const DUNES: &str = "NIKON Z f/DSC_2101.MOV";
const NEON: &str = "HD/CLIP0001.MP4";
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
/// Two seconds of a tone, 48 kHz mono 16 bit.
fn tone(p: &Path, hz: f64) {
    let n = 96_000u32;
    let mut d = b"RIFF".to_vec();
    d.extend((36 + n * 2).to_le_bytes());
    d.extend(b"WAVEfmt ");
    for x in [16u32, 1 | 1 << 16, 48_000, 96_000, 2 | 16 << 16] {
        d.extend(x.to_le_bytes());
    }
    d.extend(b"data");
    d.extend((n * 2).to_le_bytes());
    (0..n).for_each(|i| d.extend((((i as f64 * hz * std::f64::consts::TAU / 48_000.0).sin() * 6000.0) as i16).to_le_bytes()));
    std::fs::write(p, d).unwrap();
}
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
    /// Two clips of the dunes, one of a street at night, three of a tone.
    pics: [Id; 2],
    neon: Id,
    tones: [Id; 3],
    window: Id,
    video: Id,
    sounds: [Id; 2],
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// `film.pounce` is open and saved, `copy.pounce` is a copy of it with the same ids, `other.pounce` is another project.
    fn new(name: &str) -> Option<Rig> {
        let [dunes, neon] = [DUNES, NEON].map(|f| root().join("media/kit").join(f));
        for f in [&dunes, &neon] {
            if !f.is_file() {
                pn_base::skips::missing(&format!("{}", f.display()));
                return None;
            }
        }
        let _home = Home::new();
        set_cache_dir(Some(root().join("target/scratch/vision/jobs")));
        let dir = std::env::temp_dir().join(format!("pn-jobs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sound")).unwrap();
        tone(&dir.join("sound/one.wav"), 440.0);
        tone(&dir.join("sound/two.wav"), 880.0);
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("project", json!({"op": "new", "name": "film", "discard": true}));
        call("media_import", json!({"paths": [dunes, neon, dir.join("sound/one.wav"), dir.join("sound/two.wav")]}));
        let p = app.engine.doc.snapshot();
        let by = |n: &str| p.media.values().find(|m| m.name.starts_with(n)).unwrap_or_else(|| panic!("{n}")).id;
        let (video, sounds) = (by("DSC_2101"), [by("one"), by("two")]);
        call("timeline", json!({"op": "create", "name": "cut", "rate": "25", "size": [360, 360], "video_tracks": 1, "audio_tracks": 1}));
        let place = |m: Id, from: i64, len: i64, video: bool| -> Id {
            let src = json!({"media": format!("media:{m}"), "in": format!("{}s", from as f64 / 25.0), "out": format!("{}s", (from + len) as f64 / 25.0), "video": video, "audio": !video});
            let r = call("place", json!({"source": src, "mode": "append"}));
            r[if video { "video" } else { "audio" }][0].as_str().unwrap_or_else(|| panic!("{r}")).trim_start_matches("clip:").parse().unwrap()
        };
        let pics = [place(video, 60, 12, true), place(video, 90, 12, true)];
        let neon = place(by("CLIP0001"), 10, 8, true);
        let tones = [place(sounds[0], 0, 20, false), place(sounds[1], 0, 20, false), place(sounds[0], 10, 20, false)];
        let w = call("grade_node", json!({"op": "window_add", "clip": format!("clip:{}", pics[0]), "shape": "circle", "values": {"center": [0.78, 0.7], "size": [0.13, 0.15]}}));
        let window = w["window"].as_str().unwrap().trim_start_matches("window:").parse().unwrap();
        // what auto and match find is not what they have
        let seq = app.engine.doc.snapshot().active_sequence;
        let dim = |p: &mut Project| pics.iter().try_for_each(|i| edit::mutate_grade(p, seq, *i, |g| g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).unwrap().params.set_f(schemas::node(), "exposure", 0.83)));
        app.engine.doc.edit("dim", "", dim).unwrap();
        app.engine.doc.save(Some(&dir.join("film.pounce"))).unwrap();
        std::fs::copy(dir.join("film.pounce"), dir.join("copy.pounce")).unwrap();
        let mut other = Project { name: "other".into(), ..Default::default() };
        edit::new_sequence(&mut other, "t", FrameRate::new(25, 1), 64, 64, 1, 1).unwrap();
        serialize::save_project(&other, &dir.join("other.pounce")).unwrap();
        Some(Rig { app, dir, pics, neon, tones, window, video, sounds, _home })
    }
    fn doc(&self) -> Arc<Document> {
        self.app.engine.doc.clone()
    }
    fn open(&self, name: &str) {
        self.doc().switch(Ready::read(&self.dir.join(name)).unwrap());
    }
    fn state(&self) -> String {
        serde_json::to_string(&*self.doc().snapshot()).unwrap()
    }
    fn timeline(&self) -> Id {
        self.doc().snapshot().active_sequence
    }
    /// The call; at its first word about how far it is, or the first question whether it was cancelled, `meanwhile` happens.
    fn with(&self, tool: &str, a: &Value, meanwhile: &(dyn Fn() + Sync)) -> Result<Value> {
        let fired = AtomicBool::new(false);
        let fire = || {
            if !fired.swap(true, Ordering::SeqCst) {
                meanwhile()
            }
        };
        let cancelled = || {
            fire();
            false
        };
        let c = Ctx { progress: &|_, _| fire(), cancelled: &cancelled, actor: "agent:t" };
        let r = pn_gpu::autorelease(|| self.app.call(&c, tool, a.clone())).map(|o| o.json);
        assert!(fired.load(Ordering::SeqCst), "{tool} {a}: never says how far it is");
        r
    }
    /// Every long call that ends with a change of the project.
    fn jobs(&self) -> Vec<(&'static str, Value)> {
        let pics: Vec<String> = self.pics.iter().map(|i| format!("clip:{i}")).collect();
        let tones: Vec<String> = self.tones.iter().map(|i| format!("clip:{i}")).collect();
        let dunes = format!("media:{}", self.video);
        vec![
            ("stabilize", json!({"op": "analyze", "clips": pics, "handles": 0})),
            ("stabilize", json!({"op": "reframe", "clips": pics})),
            ("motion_track", json!({"op": "run", "target": format!("window:{}", self.window), "at": "4f", "from": "0f", "to": "8f"})),
            ("mask", json!({"op": "object", "clip": format!("clip:{}", self.neon), "subject": "objects", "size": 320, "target": format!("node:{}/1", self.neon)})),
            ("media_analyze", json!({"op": "quality", "ids": [dunes], "from": "2s", "to": "2.4s", "write": true})),
            ("media_analyze", json!({"op": "split_at_cuts", "clips": pics, "sensitivity": 1.0})),
            ("audio_process", json!({"op": "normalize", "clips": tones, "mode": "lufs", "level": -20})),
            ("audio_process", json!({"op": "normalize", "target": "master", "mode": "lufs", "level": -20})),
            ("grade", json!({"op": "auto", "clips": pics})),
            ("grade", json!({"op": "match", "clips": [pics[1]], "reference": pics[0]})),
            ("media_import", json!({"paths": [self.dir.join("more")]})),
            ("media_ingest", json!({"paths": [self.dir.join("card")], "to": self.dir.join("copies")})),
            ("media_relink", json!({"op": "auto", "folders": [self.dir.join("moved")]})),
            ("batch", json!({"ops": [{"tool": "audio_process", "args": {"op": "normalize", "clips": tones, "mode": "lufs", "level": -18}}, {"tool": "marker", "args": {"op": "add", "at": "1f", "name": "x"}}]})),
        ]
    }
    fn job(&self, tool: &str) -> Value {
        self.jobs().into_iter().find(|j| j.0 == tool).unwrap().1
    }
    /// What some of them need on disk: files to import, a card, a recording that was moved (for relinking).
    fn prepare(&self, tool: &str) {
        for d in ["more", "card", "moved"] {
            std::fs::create_dir_all(self.dir.join(d)).unwrap();
        }
        tone(&self.dir.join("more/three.wav"), 660.0);
        tone(&self.dir.join("card/four.wav"), 990.0);
        let (a, b) = (self.dir.join("sound/two.wav"), self.dir.join("moved/two.wav"));
        let (from, to) = if tool == "media_relink" { (a, b) } else { (b, a) };
        if from.exists() {
            std::fs::rename(from, to).unwrap();
        }
        self.doc().refresh_offline();
    }
}
/// The split at cuts has nothing to split in a landscape without a cut: the edit is there all the same.
fn changes(tool: &str, a: &Value) -> bool {
    (tool, a["op"].as_str()) != ("media_analyze", Some("split_at_cuts"))
}
#[test]
fn another_project_that_is_open_when_a_call_ends_stays_as_it_is() {
    let Some(r) = Rig::new("switch") else { return };
    let mut bad = vec![];
    type Event<'a> = (&'a str, Box<dyn Fn() + Sync + 'a>, &'a str);
    let events: Vec<Event> = vec![
        ("another project", Box::new(|| r.open("other.pounce")), "other"),
        ("a copy with the same ids", Box::new(|| r.open("copy.pounce")), "film"),
        ("the same file, opened again", Box::new(|| r.open("film.pounce")), "film"),
        ("the file was replaced by a copy", Box::new(|| {
            std::fs::copy(r.dir.join("copy.pounce"), r.dir.join("film.pounce")).unwrap();
            r.open("film.pounce")
        }), "film"),
        ("another one, and back again", Box::new(|| {
            r.open("other.pounce");
            r.open("film.pounce")
        }), "film"),
        ("closed, a new one", Box::new(|| r.doc().reset(Project { name: "new".into(), ..Default::default() })), "new"),
    ];
    for (tool, a) in r.jobs() {
        for (what, event, open) in &events {
            r.open("film.pounce");
            r.prepare(tool);
            let (there, steps) = (std::sync::Mutex::new(String::new()), AtomicBool::new(false));
            let out = r.with(tool, &a, &|| {
                event();
                r.doc().refresh_offline();
                *there.lock().unwrap() = r.state();
                steps.store(r.doc().history().len() == 1, Ordering::SeqCst);
            });
            let at = format!("{tool} {}: {what}", a["op"].as_str().unwrap_or(""));
            if r.state() != *there.lock().unwrap() || r.doc().history().len() != 1 {
                bad.push(format!("{at}: the project that is open was changed: {:?}", r.doc().history().last().map(|h| h.label.clone())));
            }
            let said = match &out {
                Ok(o) => o.to_string(),
                Err(e) => format!("{e:#}"),
            };
            // a copy onto a disk is done, whatever is open; what was not imported is said
            let honest = said.contains("not applied") && said.contains("'film' in ") && said.contains("is not open any more") && said.contains(&format!("another project is open ('{open}'"));
            if changes(tool, &a) && !(honest && (out.is_err() || tool == "media_ingest")) {
                bad.push(format!("{at}: {}", said.chars().take(300).collect::<String>()));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // the copies of the card are named
    r.open("film.pounce");
    r.prepare("media_ingest");
    let o = r.with("media_ingest", &r.job("media_ingest"), &|| r.open("other.pounce")).unwrap().to_string();
    assert!(o.contains("media_import(paths=") && o.contains("copies") && r.dir.join("copies").exists(), "{o}");
    r.open("film.pounce");
    let e = format!("{:#}", r.with("stabilize", &json!({"op": "analyze", "clips": [format!("clip:{}", r.pics[0])], "again": true, "handles": 0}), &|| r.open("copy.pounce")).unwrap_err());
    assert!(e.contains("measurements of 1 clip(s) are on this Mac"), "{e}");
}
/// What was deleted or changed meanwhile is named; the rest is done, as one step that can be taken back.
#[test]
fn what_is_gone_meanwhile_is_named() {
    let Some(r) = Rig::new("gone") else { return };
    r.prepare("");
    let seq = r.timeline();
    let delete = |id: Id| {
        r.doc().edit("delete", "", |p| edit::remove_clips(p, seq, &[id], false, false)).unwrap();
    };
    for (tool, a, gone) in [
        ("stabilize", json!({"op": "analyze", "clips": r.pics.map(|i| format!("clip:{i}")), "handles": 0}), r.pics[1]),
        ("stabilize", json!({"op": "reframe", "clips": r.pics.map(|i| format!("clip:{i}"))}), r.pics[1]),
        ("audio_process", json!({"op": "normalize", "clips": r.tones.map(|i| format!("clip:{i}")), "mode": "lufs", "level": -20}), r.tones[1]),
        ("grade", json!({"op": "auto", "clips": r.pics.map(|i| format!("clip:{i}"))}), r.pics[1]),
    ] {
        let at = format!("{tool} {}", a["op"]);
        r.open("film.pounce");
        let steps = r.doc().history().len();
        let then = std::sync::Mutex::new(String::new());
        let o = r.with(tool, &a, &|| {
            delete(gone);
            *then.lock().unwrap() = r.state();
        });
        let o = o.unwrap_or_else(|e| panic!("{at}: one clip is gone and nothing was done: {e:#}"));
        let left = o["not_applied"].as_array().unwrap_or_else(|| panic!("{at}: {o}"));
        assert!(left.len() == 1 && left[0]["clip"] == format!("clip:{gone}") && left[0]["reason"].as_str().unwrap().contains("deleted meanwhile"), "{at}: {o}");
        let named: Vec<&str> = o["clips"].as_array().unwrap().iter().filter_map(|c| c["clip"].as_str()).collect();
        assert!(!named.is_empty() && !named.contains(&format!("clip:{gone}").as_str()), "{at}: {named:?}");
        // one step for the deletion, one for this; taken back, everything is as it was
        assert_eq!(r.doc().history().len(), steps + 2, "{at}");
        assert_ne!(r.state(), *then.lock().unwrap(), "{at}: nothing was done");
        assert!(r.doc().undo() && r.state() == *then.lock().unwrap(), "{at}: undo");
        assert!(r.doc().redo() && r.state() != *then.lock().unwrap(), "{at}: redo");
        // all of them: an error with the reasons, and nothing changes
        r.open("film.pounce");
        let all: Vec<Id> = if tool == "audio_process" { r.tones.to_vec() } else { r.pics.to_vec() };
        let then = std::sync::Mutex::new(String::new());
        let e = r.with(tool, &a, &|| {
            all.iter().for_each(|i| delete(*i));
            *then.lock().unwrap() = r.state();
        });
        let e = format!("{:#}", e.map(|o| o.to_string()).expect_err(&at));
        assert!(e.contains("nothing was changed") && e.contains("deleted meanwhile") && r.state() == *then.lock().unwrap(), "{at}: {e}");
        // its timeline
        r.open("film.pounce");
        let e = r.with(tool, &a, &|| {
            r.doc().edit("delete", "", |p| { p.sequences.remove(&seq); p.active_sequence = 0; Ok(()) }).unwrap();
        });
        let e = format!("{:#}", e.map(|o| o.to_string()).expect_err(&at));
        assert!(e.contains("its timeline was deleted meanwhile") && r.doc().snapshot().sequences.is_empty(), "{at}: {e}");
    }
    // a clip that shows something else by now keeps what it has
    r.open("film.pounce");
    let a = json!({"op": "analyze", "clips": r.pics.map(|i| format!("clip:{i}")), "handles": 0});
    let o = r.with("stabilize", &a, &|| {
        r.doc().edit("other media", "", |p| { p.clip_mut(seq, r.pics[0])?.media = r.sounds[0]; Ok(()) }).unwrap();
    }).unwrap();
    assert!(o["not_applied"][0]["clip"] == format!("clip:{}", r.pics[0]) && o["not_applied"][0]["reason"].as_str().unwrap().contains("something else"), "{o}");
    let s = r.doc().snapshot().seq(seq).unwrap().clone();
    assert!(s.clip(r.pics[0]).unwrap().stabilization.is_none() && s.clip(r.pics[1]).unwrap().stabilization.is_some());
    // keys of a clip that was slipped belong to other frames
    for (tool, a) in [
        ("stabilize", json!({"op": "reframe", "clips": [format!("clip:{}", r.pics[0])]})),
        ("motion_track", json!({"op": "run", "target": format!("window:{}", r.window), "at": "4f", "from": "0f", "to": "8f"})),
    ] {
        r.open("film.pounce");
        let then = std::sync::Mutex::new(String::new());
        let e = r.with(tool, &a, &|| {
            r.doc().edit("slip", "", |p| { p.clip_mut(seq, r.pics[0])?.src_in += FrameRate::new(25, 1).from_frame(5); Ok(()) }).unwrap();
            *then.lock().unwrap() = r.state();
        });
        let e = format!("{:#}", e.map(|o| o.to_string()).expect_err(tool));
        assert!(e.contains("slipped or retimed meanwhile") && r.state() == *then.lock().unwrap(), "{tool}: {e}");
    }
    // media that were removed
    r.open("film.pounce");
    r.prepare("media_relink");
    let o = r.with("media_relink", &r.job("media_relink"), &|| {
        r.doc().edit("remove", "", |p| { p.media.remove(&r.sounds[1]); p.sequences.remove(&seq); p.active_sequence = 0; Ok(()) }).unwrap();
    });
    let e = format!("{:#}", o.map(|o| o.to_string()).expect_err("the only one is gone"));
    assert!(e.contains("removed meanwhile") && e.contains("moved/two.wav"), "{e}");
}
/// Whatever changes a project, and asks somebody first or is one of several calls: for the project that it began with, also as a rehearsal.
#[test]
fn every_kind_of_change_is_bound() {
    let Some(r) = Rig::new("kinds") else { return };
    r.prepare("");
    let clip = format!("clip:{}", r.pics[0]);
    let kinds = [
        ("edit", json!({"op": "delete", "clips": [clip]})),
        ("edit", json!({"op": "delete", "clips": [clip], "dry_run": true})),
        ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "5f"}, "mode": "append"})),
        ("param_set", json!({"target": clip, "values": {"opacity": 0.5}})),
        ("grade", json!({"op": "reset", "clips": [clip]})),
        ("timeline", json!({"op": "rename", "name": "x"})),
        ("marker", json!({"op": "add", "at": "1f", "name": "x"})),
        ("project_settings", json!({"op": "set", "values": {"notes": "x"}})),
        ("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1f", "name": "x"}}]})),
        ("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1f", "name": "x"}}], "dry_run": true})),
        ("media_set", json!({"op": "bin_create", "name": "x"})),
        ("media_import", json!({"paths": [r.dir.join("more")]})),
        ("media_proxy", json!({"op": "remove", "ids": [format!("media:{}", r.video)]})),
        ("history", json!({"op": "undo"})),
        ("project", json!({"op": "save_as", "path": r.dir.join("elsewhere.pounce")})),
        ("project", json!({"op": "close", "discard": true})),
    ];
    struct Slow(Box<dyn Fn() + Send + Sync>);
    impl pn_commands::activity::Gate for Slow {
        fn admit(&self, _: &pn_commands::activity::Op, _: &Value, _: &(dyn Fn() -> bool + Sync)) -> Result<()> {
            (self.0)();
            Ok(())
        }
    }
    let mut bad = vec![];
    for (tool, a) in &kinds {
        // several calls of one piece of work; a call for which somebody is asked, and meanwhile opens something else
        for asked in [false, true] {
            r.open("film.pounce");
            r.doc().edit("there is something to undo", "", |p| { p.notes = "1".into(); Ok(()) }).unwrap();
            let here = r.app.here();
            let (doc, copy) = (r.doc(), r.dir.join("copy.pounce"));
            let switch = move || {
                doc.switch(Ready::read(&copy).unwrap());
                doc.edit("also there", "", |p| { p.notes = "2".into(); Ok(()) }).unwrap();
            };
            let c = Ctx { actor: if asked { "agent:t" } else { "person" }, ..Ctx::none() };
            let out = match asked {
                true => {
                    r.app.activity.set_gate(Some(Arc::new(Slow(Box::new(switch)))));
                    let o = r.app.call(&c, tool, a.clone());
                    r.app.activity.set_gate(None);
                    o
                }
                false => {
                    switch();
                    r.app.for_project(&here, || r.app.call(&c, tool, a.clone()))
                }
            };
            let said = out.map_or_else(|e| format!("{e:#}"), |o| format!("done: {}", o.json));
            let p = r.doc().snapshot();
            if !said.contains("not applied: 'film'") || p.notes != "2" || r.doc().history().len() != 2 || !r.dir.join("elsewhere.pounce").symlink_metadata().is_err() {
                bad.push(format!("{tool} {a} (asked: {asked}): {said}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // what only reads tells of the project it began with
    r.open("film.pounce");
    let here = r.app.here();
    r.open("other.pounce");
    let o = r.app.for_project(&here, || r.app.call(&Ctx::none(), "timeline_get", json!({}))).unwrap().json.to_string();
    assert!(o.contains("DSC_2101"), "{o}");
    // afterwards a call is about what is open
    r.app.call(&Ctx::none(), "marker", json!({"op": "add", "at": "1f", "name": "x"})).unwrap();
    assert_eq!(r.doc().snapshot().active().unwrap().markers.len(), 1);
    // a call that opens a project itself goes on with that one
    r.app.call(&Ctx::none(), "project", json!({"op": "open", "path": r.dir.join("film.pounce"), "discard": true})).unwrap();
    r.app.call(&Ctx::none(), "batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1f", "name": "x"}}]})).unwrap();
}
/// Commands edit through what binds them (`mutate`, `batch`, imports), never the document itself.
#[test]
fn commands_do_not_edit_past_the_binding() {
    fn rs(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            match e.path() {
                // (what is for tests only is no command)
                p if p.ends_with("tests") => {}
                p if p.is_dir() => rs(&p, out),
                p if p.extension().is_some_and(|x| x == "rs") => out.push(p),
                _ => {}
            }
        }
    }
    let mut files = vec![];
    rs(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    rs(&root().join("crates/engine/src"), &mut files);
    let mut bound = 0;
    // (a module that is for tests only is not a command)
    let lib = std::fs::read_to_string(root().join("crates/engine/src/lib.rs")).unwrap().split_whitespace().collect::<String>();
    files.retain(|f| !lib.contains(&format!("#[cfg(test)]mod{};", f.file_stem().unwrap().to_string_lossy())));
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let code: String = text.split("#[cfg(test)]").next().unwrap().split_whitespace().collect();
        for no in ["doc.edit(", "doc.edit_if(", "doc().edit(", ".edit_in(None"] {
            assert!(!code.contains(no), "{}: {no}", f.display());
        }
        bound += code.matches(".edit_in(").count();
    }
    assert_eq!(bound, 14, "mutate (and of what a measured effect sees), batch, import; edits of several editors, taking back, takes, what the sampler played, recordings of screens, proxies, the rest of a file of a watched folder, the pictures that a sequence of a watched folder grows by, a photo that its program wrote again into a followed folder, what a check of the finished pictures looked at");
}
/// A bin that is deleted while its files are read; one that never was there; one of two of the same name.
#[test]
fn imports_into_a_bin() {
    let Some(r) = Rig::new("bin") else { return };
    r.prepare("");
    let bin = |name: &str| {
        r.doc().edit("bin", "", |p| {
            let id = p.new_id();
            p.bins.push(Bin { id, name: name.into(), ..Default::default() });
            Ok(id)
        }).unwrap()
    };
    let (day, twin) = (bin("Day"), bin("Day"));
    for (tool, key) in [("media_import", "more"), ("media_ingest", "card")] {
        let mut a = r.job(tool);
        for (b, want) in [(json!("Day"), format!("bin:{day}")), (json!("Day"), format!("bin:{twin}")), (json!("bin:999"), "no bin".into())] {
            a["bin"] = b;
            let e = format!("{:#}", r.app.call(&Ctx::none(), tool, a.clone()).map(|o| o.json.to_string()).expect_err(tool));
            assert!(e.contains(&want) && !r.dir.join("copies").exists(), "{tool}: {e}");
        }
        a["bin"] = json!(format!("bin:{day}"));
        a["bins"] = json!(false);
        let o = r.with(tool, &a, &|| {
            r.doc().edit("remove the bin", "", |p| { p.bins.retain(|b| b.id != day); Ok(()) }).unwrap();
        });
        let o = o.unwrap_or_else(|e| panic!("{tool}: {e:#}"));
        assert!(o["warnings"].to_string().contains("the bin was deleted meanwhile") && o["imported"].as_array().unwrap().len() == 1, "{tool}: {o}");
        let p = r.doc().snapshot();
        let m = p.media.values().find(|m| m.path.contains(if key == "more" { "three" } else { "four" })).unwrap();
        assert!(m.bin == 0 && validate::validate(&p).is_empty(), "{tool}: {:?}", m.bin);
        r.doc().edit("the bin again", "", |p| { p.bins.push(Bin { id: day, name: "Day".into(), ..Default::default() }); Ok(()) }).unwrap();
    }
}
/// An import while another project is opened at any moment of it: before it looks at what is there, and while the files are read.
#[test]
fn an_import_looks_at_its_own_project() {
    let Some(r) = Rig::new("known") else { return };
    r.prepare("");
    let a = json!({"paths": [r.dir.join("more")]});
    // where it is imported already
    r.app.call(&Ctx::none(), "media_import", a.clone()).unwrap();
    r.doc().save(Some(&r.dir.join("later.pounce"))).unwrap();
    for to in ["later.pounce", "copy.pounce"] {
        for probing in [true, false] {
            r.open("film.pounce");
            let there = std::sync::Mutex::new(String::new());
            let c = Ctx {
                progress: &|_, note| {
                    if probing == (note == "probing") && there.lock().unwrap().is_empty() {
                        r.open(to);
                        *there.lock().unwrap() = r.state();
                    }
                },
                ..Ctx::none()
            };
            let o = r.app.call(&c, "media_import", a.clone());
            let e = format!("{:#}", o.map(|o| o.json.to_string()).expect_err(&format!("{to} {probing}")));
            assert!(e.contains("not applied: 'film'") && r.state() == *there.lock().unwrap() && r.doc().history().len() == 1, "{to} {probing}: {e}");
        }
    }
}
/// A clip with a cut in it, in a file of single pictures.
#[test]
fn cuts_are_made_where_the_clip_is() {
    let Some(r) = Rig::new("cuts") else { return };
    let picture = |base: [f32; 3]| {
        let px = (0..64 * 48).map(|i| { let x = ((i % 64 / 8 + i / 64 / 8) % 2) as f32 * 0.1; [base[0] + x, base[1] + x, base[2] + x, 1.0] }).collect();
        pn_media::encode_image(&pn_media::Image { w: 64, h: 48, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap()
    };
    let chunk = |id: &[u8; 4], d: &[u8]| {
        let mut v = [&id[..], &(d.len() as u32).to_le_bytes(), d].concat();
        v.resize(v.len().next_multiple_of(2), 0);
        v
    };
    let list = |id: &[u8; 4], d: &[u8]| chunk(b"LIST", &[&id[..], d].concat());
    let mut strh = b"vidsMJPG".to_vec();
    for x in [0u32, 0, 0, 1, 25, 0, 40, 0, 0, 0, 0, 0] {
        strh.extend(x.to_le_bytes());
    }
    let mut strf = vec![];
    for x in [40u32, 64, 48, 1 | 24 << 16, u32::from_le_bytes(*b"MJPG"), 0, 0, 0, 0, 0] {
        strf.extend(x.to_le_bytes());
    }
    let hdrl = list(b"hdrl", &list(b"strl", &[chunk(b"strh", &strh), chunk(b"strf", &strf)].concat()));
    let (dark, light) = (picture([0.1, 0.2, 0.6]), picture([0.8, 0.5, 0.1]));
    let movi = list(b"movi", &(0..40).flat_map(|i| chunk(b"00dc", if i < 20 { &dark } else { &light })).collect::<Vec<u8>>());
    let body = [&b"AVI "[..], &hdrl, &movi].concat();
    std::fs::write(r.dir.join("cut.avi"), chunk(b"RIFF", &body)).unwrap();
    let call = |tool: &str, a: Value| r.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let m = call("media_import", json!({"paths": [r.dir.join("cut.avi")]}))["imported"][0]["id"].clone();
    let mut clips = vec![];
    for _ in 0..2 {
        let o = call("place", json!({"source": {"media": m}, "mode": "append"}));
        clips.push(o["video"][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string());
    }
    r.doc().save(Some(&r.dir.join("film.pounce"))).unwrap();
    std::fs::copy(r.dir.join("film.pounce"), r.dir.join("copy.pounce")).unwrap();
    let a = json!({"op": "split_at_cuts", "clips": clips});
    let seq = r.timeline();
    let n = || r.doc().snapshot().seq(seq).unwrap().video[0].clips.len();
    let had = n();
    // in peace: both, as one step
    let before = r.state();
    let o = call("media_analyze", a.clone());
    assert!(o["cuts"] == 2 && n() == had + 2 && o["not_applied"].is_null(), "{o}");
    assert!(r.doc().undo() && r.state() == before);
    // the cuts of a clip that was moved or trimmed meanwhile are somewhere else
    let second: Id = clips[1].trim_start_matches("clip:").parse().unwrap();
    r.open("film.pounce");
    let o = r.with("media_analyze", &a, &|| {
        r.doc().edit("trim", "", |p| { p.clip_mut(seq, second)?.dur -= FrameRate::new(25, 1).from_frame(4); Ok(()) }).unwrap();
    }).unwrap();
    assert!(n() == had + 1 && o["not_applied"][0]["clip"] == clips[1].as_str() && o["not_applied"][0]["reason"].as_str().unwrap().contains("moved or trimmed"), "{o}");
    // a copy is open by then
    r.open("film.pounce");
    let e = format!("{:#}", r.with("media_analyze", &a, &|| r.open("copy.pounce")).unwrap_err());
    assert!(e.contains("not applied: 'film'") && e.contains("2 cuts were found") && n() == had && r.doc().history().len() == 1, "{e}");
}
/// The measurements of a project that was closed meanwhile are taken at once when it is asked for again.
#[test]
fn a_measurement_is_not_lost() {
    let Some(r) = Rig::new("again") else { return };
    let a = json!({"op": "analyze", "clips": [format!("clip:{}", r.pics[0])], "handles": 0, "again": true});
    r.with("stabilize", &a, &|| r.open("other.pounce")).unwrap_err();
    r.open("film.pounce");
    let before = r.state();
    let o = r.app.call(&Ctx::none(), "stabilize", json!({"op": "analyze", "clips": [format!("clip:{}", r.pics[0])], "handles": 0})).unwrap().json;
    assert!(o["not_applied"].is_null() && o["clips"][0]["clip"] == format!("clip:{}", r.pics[0]), "{o}");
    assert!(r.state() != before && r.doc().undo() && r.state() == before);
}
/// expect_rev protects as before: whatever was changed meanwhile.
#[test]
fn expect_rev_protects() {
    let Some(r) = Rig::new("rev") else { return };
    for (tool, mut a) in r.jobs().into_iter().filter(|j| matches!(j.0, "stabilize" | "audio_process" | "grade")) {
        r.open("film.pounce");
        a["expect_rev"] = json!(r.doc().revision());
        let then = std::sync::Mutex::new(String::new());
        let e = r.with(tool, &a, &|| {
            r.doc().edit("note", "", |p| { p.notes = "meanwhile".into(); Ok(()) }).unwrap();
            *then.lock().unwrap() = r.state();
        });
        let e = format!("{:#}", e.map(|o| o.to_string()).expect_err(tool));
        assert!(e.contains("expected revision") && r.state() == *then.lock().unwrap(), "{tool}: {e}");
        // and without it an edit beside it does not stop the call
        a["expect_rev"] = Value::Null;
        a.as_object_mut().unwrap().remove("expect_rev");
        r.open("film.pounce");
        r.with(tool, &a, &|| {
            r.doc().edit("note", "", |p| { p.notes = "meanwhile".into(); Ok(()) }).unwrap();
        })
        .unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        assert_eq!(r.doc().snapshot().notes, "meanwhile");
    }
}
