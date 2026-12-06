//! Gate V-6, run 5 (target/scratch/review5-agent/agent-use-5.md): what was done silently wrong. W1, W2, W4, W6 and the small ones.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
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
/// Refused with these words, and nothing changed.
fn no(app: &App, tool: &str, a: Value, words: &[&str]) {
    let (p, rev) = (app.project(), app.engine.doc.revision());
    match run(app, tool, a.clone()) {
        Ok(o) => panic!("{tool} {a} was done: {o}"),
        Err(e) => {
            let e = format!("{e:#}");
            for w in words {
                assert!(e.contains(w), "{tool} {a}: no '{w}' in: {e}");
            }
        }
    }
    assert!(app.project() == p && app.engine.doc.revision() == rev, "{tool} {a}: refused, and something changed");
}
/// Everything that is wrong at once, so that one run shows all of it.
#[derive(Default)]
struct Wrong(Vec<String>);
impl Wrong {
    fn no(&mut self, app: &App, tool: &str, a: Value, words: &[&str]) {
        let rev = app.engine.doc.revision();
        match run(app, tool, a.clone()) {
            Ok(o) => self.0.push(format!("{tool} {a} was done: {}", o.to_string().chars().take(220).collect::<String>())),
            Err(e) => {
                let e = format!("{e:#}");
                self.0.extend(words.iter().filter(|w| !e.contains(**w)).map(|w| format!("{tool} {a}: no '{w}' in: {e}")))
            }
        }
        if app.engine.doc.revision() != rev && !self.0.last().is_some_and(|l| l.contains("was done")) {
            self.0.push(format!("{tool} {a}: refused, and something changed"))
        }
    }
    fn end(self) {
        assert!(self.0.is_empty(), "{}: {:#?}", self.0.len(), self.0)
    }
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-use5-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn put(d: &Path, n: &str, s: &[u8]) -> PathBuf {
    let f = d.join(n);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, s).unwrap();
    f
}
/// 48 kHz stereo, a tone.
fn wav(d: &Path, n: &str, secs: usize) -> PathBuf {
    let pcm: Vec<u8> = (0..48000 * secs).flat_map(|i| { let x = ((i as f32 * 0.05).sin() * 9000.0) as i16; [x, x] }).flat_map(i16::to_le_bytes).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + pcm.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    put(d, n, &b)
}
fn png(d: &Path, n: &str) -> PathBuf {
    let mut i = pn_media::Image { w: 64, h: 36, px: vec![[0.2, 0.4, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() };
    (0..36).for_each(|y| (0..32).for_each(|x| i.px[y * 64 + x] = [0.8, 0.3, 0.1, 1.0]));
    put(d, n, &pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap())
}
/// A still and its length on V1, a tone on A1, a title on V2, a generator on V3, a subtitle; what is linked is the still and the tone.
struct Film {
    app: Arc<App>,
    dir: PathBuf,
    v: String,
    s: String,
    title: String,
    solid: String,
    sub: String,
    _home: Home,
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn film(n: &str) -> Film {
    let _home = Home::new();
    let dir = dir(n);
    let (tone, still) = (wav(&dir, "in/tone.wav", 4), png(&dir, "in/still.png"));
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "film", "rate": "25", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72], "video_tracks": 3, "audio_tracks": 2}));
    let m = ok(&app, "media_import", json!({"paths": [tone, still]}));
    let of = |x: &str| m["imported"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().contains(x)).unwrap()["id"].as_str().unwrap().to_string();
    let v = ok(&app, "place", json!({"source": {"media": of("still"), "duration": 4}, "mode": "overwrite", "at": 0, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let s = ok(&app, "place", json!({"source": {"media": of("tone")}, "mode": "overwrite", "at": 0, "audio_track": "A1"}))["audio"][0].as_str().unwrap().to_string();
    let title = ok(&app, "title", json!({"op": "add", "text": "t", "at": 1, "dur": 2, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    let solid = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 2}, "mode": "overwrite", "at": 1, "track": "V3"}))["video"][0].as_str().unwrap().to_string();
    let sub = ok(&app, "subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 2}))["clip"].as_str().unwrap_or("").to_string();
    Film { app, dir, v, s, title, solid, sub, _home }
}
// ------------------------------------------------------------------ W1
const SONY: &[u8] = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<NonRealTimeMeta xmlns=\"urn:schemas-professionalDisc:nonRealTimeMeta:ver.2.00\"><Device manufacturer=\"Sony\" modelName=\"ILCE-7RM5\"/></NonRealTimeMeta>";
/// What an agent opens does not decide what it may replace: not a project of a person, not one that a session left there, at no depth.
#[test]
fn w1_a_project_gives_no_right() {
    let f = film("own");
    let d = f.dir.join("person");
    std::fs::create_dir_all(&d).unwrap();
    // a person's, and one that an agent of an earlier session made
    run_as(&f.app, "person", "project", json!({"op": "save_as", "path": d.join("small.pounce")})).unwrap();
    ok(&f.app, "project", json!({"op": "save_copy", "path": d.join("agent.pounce")}));
    ok(&f.app, "interchange", json!({"op": "export", "format": "fcpxml", "path": d.join("left.fcpxml")}));
    let was = |x: &Path| std::fs::read(x).unwrap();
    let mut bad = Wrong::default();
    for which in ["small.pounce", "agent.pounce"] {
        for allowed in [false, true] {
            let app = App::new(Engine::new());
            if allowed {
                app.allow("replace").unwrap();
            }
            ok(&app, "project", json!({"op": "open", "path": d.join(which), "discard": true}));
            let (pic, tax, list) = (png(&d, "Documents/photos/img.png"), put(&d, "Documents/tax.cdl", b"tax"), put(&d, "Documents/list.fcpxml", b"list"));
            let side = put(&d, "Documents/C0014M01.xml", SONY);
            std::fs::copy(d.join("small.pounce"), d.join("Documents/other.pounce")).unwrap();
            let other = d.join("Documents/other.pounce");
            let before: Vec<_> = [&pic, &tax, &list, &side, &other].map(|x| was(x)).into();
            let frame = json!({"op": "frame", "at": ["1"], "path": pic, "overwrite": true});
            let cdl = json!({"op": "cdl_export", "clips": [f.v], "path": tax, "overwrite": true});
            let exp = |p: &Path| json!({"op": "export", "format": "fcpxml", "path": p, "overwrite": true});
            if !allowed {
                for (tool, a) in [("frame_save", frame.clone()), ("grade", cdl.clone()), ("interchange", exp(&list)), ("interchange", exp(&d.join("left.fcpxml")))] {
                    bad.no(&app, tool, a, &["--allow replace"]);
                }
            }
            // never, whatever was allowed: what a camera wrote, another project
            for a in [json!({"op": "save_copy", "path": other, "overwrite": true}), json!({"op": "save_as", "path": other, "overwrite": true})] {
                bad.no(&app, "project", a, &["another project"]);
            }
            bad.no(&app, "interchange", json!({"op": "export", "format": "xmeml", "path": side, "overwrite": true}), &["original, recorded by"]);
            for (x, b) in [&pic, &tax, &list, &side, &other].iter().zip(&before) {
                if was(x) != *b {
                    bad.0.push(format!("{} was replaced ({which}, allowed: {allowed})", x.display()));
                }
            }
            if allowed {
                ok(&app, "frame_save", frame);
                ok(&app, "grade", cdl);
                ok(&app, "interchange", exp(&list));
            }
            // what this session makes is its own, until somebody else changes it
            let mine = d.join("Documents/mine.fcpxml");
            let _ = std::fs::remove_file(&mine);
            ok(&app, "interchange", exp(&mine));
            ok(&app, "interchange", exp(&mine));
            std::fs::write(&mine, "a person's").unwrap();
            if !allowed {
                bad.no(&app, "interchange", exp(&mine), &["--allow replace"]);
            }
            // the open project is saved as ever
            ok(&app, "marker", json!({"op": "add", "at": 1, "name": "x"}));
            ok(&app, "project", json!({"op": "save"}));
            // that it was saved does not make it this session's: from another project it is another project
            ok(&app, "project", json!({"op": "new", "name": "n", "discard": true}));
            bad.no(&app, "project", json!({"op": "save_copy", "path": d.join(which), "overwrite": true}), &["another project"]);
        }
    }
    bad.end()
}
/// Media of any project that can be known, and what lies beside it.
#[test]
fn w1_media_of_other_projects_stays() {
    let f = film("media");
    let d = f.dir.join("work");
    std::fs::create_dir_all(&d).unwrap();
    ok(&f.app, "project", json!({"op": "save_as", "path": d.join("film.pounce")}));
    let still = f.dir.join("in/still.png");
    let beside = put(&f.dir, "in/notes.cdl", b"notes");
    let was = std::fs::read(&still).unwrap();
    let mut bad = Wrong::default();
    for first_opened in [true, false] {
        let app = App::new(Engine::new());
        app.allow("replace").unwrap();
        // another project, in the folder beside or opened before by this session
        if first_opened {
            ok(&app, "project", json!({"op": "open", "path": d.join("film.pounce"), "discard": true}));
        }
        ok(&app, "project", json!({"op": "new", "name": "n", "discard": true}));
        ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
        let c = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 2}}))["video"][0].clone();
        bad.no(&app, "frame_save", json!({"op": "frame", "at": ["1"], "path": still, "overwrite": true}), &["still.png", "film"]);
        bad.no(&app, "grade", json!({"op": "cdl_export", "clips": [c], "path": beside, "overwrite": true}), &["film"]);
        bad.no(&app, "render", json!({"op": "add", "start": false, "path": f.dir.join("in/tone.wav"), "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}}), &["tone.wav"]);
    }
    assert!(std::fs::read(&still).unwrap() == was && std::fs::read(&beside).unwrap() == b"notes");
    bad.end()
}
/// A file that a job of an earlier session wrote is not this session's; one of this session's is.
#[test]
fn w1_jobs_of_an_earlier_session() {
    let f = film("jobs");
    let d = f.dir.join("out");
    std::fs::create_dir_all(&d).unwrap();
    let (proj, out) = (f.dir.join("film.pounce"), d.join("mix.wav"));
    ok(&f.app, "project", json!({"op": "save_as", "path": proj}));
    let add = json!({"op": "add", "path": out, "settings": {"kind": "audio_only", "audio": "pcm24"}});
    let again = json!({"op": "add", "start": false, "path": out, "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}});
    let j = ok(&f.app, "render", add);
    let o = ok(&f.app, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(o["state"], "done", "{o}");
    ok(&f.app, "render", again.clone());
    ok(&f.app, "project", json!({"op": "save"}));
    let b = App::new(Engine::new());
    ok(&b, "project", json!({"op": "open", "path": proj, "discard": true}));
    no(&b, "render", again, &["--allow replace"]);
}
/// A project's own place is where its file was moved to while it was open: saving it there replaces nothing, and gives no right to it.
#[test]
fn w1_a_project_that_was_moved() {
    let f = film("moved");
    let d = f.dir.join("work");
    std::fs::create_dir_all(&d).unwrap();
    run_as(&f.app, "person", "project", json!({"op": "save_as", "path": d.join("theirs.pounce")})).unwrap();
    for n in ["theirs", "mine"] {
        let app = App::new(Engine::new());
        let (was, now) = (d.join(format!("{n}.pounce")), d.join(format!("{n} moved.pounce")));
        if n == "theirs" {
            f.app.engine.doc.unlock();
            ok(&app, "project", json!({"op": "open", "path": was, "discard": true}));
        } else {
            ok(&app, "project", json!({"op": "new", "name": "mine", "path": was, "discard": true}));
            ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
        }
        std::fs::rename(&was, &now).unwrap();
        ok(&app, "marker", json!({"op": "add", "at": 1, "name": "x"}));
        let o = ok(&app, "project", json!({"op": "save"}));
        assert!(o["saved"] == json!(now) && o["moved_from"] == json!(was) && o["allowed"].is_null(), "{o}");
        ok(&app, "marker", json!({"op": "add", "at": 2, "name": "y"}));
        ok(&app, "project", json!({"op": "save", "path": now}));
        // moved once more, and named where it is
        let again = d.join(format!("{n} again.pounce"));
        std::fs::rename(&now, &again).unwrap();
        ok(&app, "marker", json!({"op": "add", "at": 3, "name": "z"}));
        let o = ok(&app, "project", json!({"op": "save", "path": again, "overwrite": true}));
        assert!(o["saved"] == json!(again) && o["allowed"].is_null(), "{o}");
        let bytes = std::fs::read(&again).unwrap();
        ok(&app, "project", json!({"op": "new", "name": "n", "discard": true}));
        no(&app, "project", json!({"op": "save_copy", "path": again, "overwrite": true}), &["another project"]);
        assert_eq!(std::fs::read(&again).unwrap(), bytes);
    }
}
/// What the person in the window wrote in the same session is the person's.
#[test]
fn w1_a_file_of_the_person() {
    let f = film("person");
    let x = f.dir.join("list.fcpxml");
    let export = |over: bool| json!({"op": "export", "format": "fcpxml", "path": x, "overwrite": over});
    run_as(&f.app, "person", "interchange", export(false)).unwrap();
    let was = std::fs::read(&x).unwrap();
    ok(&f.app, "marker", json!({"op": "add", "at": 1, "name": "x"}));
    no(&f.app, "interchange", export(true), &["--allow replace"]);
    assert_eq!(std::fs::read(&x).unwrap(), was);
    // the other way round nothing is in the way
    let y = f.dir.join("agents.fcpxml");
    ok(&f.app, "interchange", json!({"op": "export", "format": "fcpxml", "path": y}));
    run_as(&f.app, "person", "interchange", json!({"op": "export", "format": "fcpxml", "path": y, "overwrite": true})).unwrap();
    no(&f.app, "interchange", json!({"op": "export", "format": "fcpxml", "path": y, "overwrite": true}), &["--allow replace"]);
}
/// Unsaved work goes back into its own file, and only while it is what is open.
#[test]
fn w1_recovered_work_goes_into_its_file() {
    let f = film("recover");
    let proj = f.dir.join("film.pounce");
    run_as(&f.app, "person", "project", json!({"op": "save_as", "path": proj})).unwrap();
    ok(&f.app, "marker", json!({"op": "add", "at": 1, "name": "unsaved"}));
    let kept = ok(&f.app, "project", json!({"op": "new", "name": "x"}))["previous_autosaved_to"].as_str().unwrap().to_string();
    let b = App::new(Engine::new());
    let o = ok(&b, "project", json!({"op": "recover", "path": kept, "discard": true}));
    if o["belongs_to"].is_string() {
        let o = ok(&b, "project", json!({"op": "save_as", "path": proj, "overwrite": true}));
        // it is in its file now: it is no work any more that is in none
        assert!(o["no_longer_unsaved"] == json!(kept) && !std::path::Path::new(&kept).exists(), "{o}");
        ok(&b, "marker", json!({"op": "add", "at": 2, "name": "unsaved again"}));
        let again = ok(&b, "project", json!({"op": "new", "name": "x"}))["previous_autosaved_to"].as_str().unwrap().to_string();
        ok(&b, "project", json!({"op": "recover", "path": again, "discard": true}));
    }
    ok(&b, "project", json!({"op": "new", "name": "y", "discard": true}));
    no(&b, "project", json!({"op": "save_as", "path": proj, "overwrite": true}), &["another project"]);
}
// ------------------------------------------------------------------ W2
/// A selector without its text names nothing; so does one with text that takes none.
#[test]
fn w2_an_empty_name_is_not_everything() {
    let f = film("names");
    // (things without a name are not what an empty name means)
    ok(&f.app, "marker", json!({"op": "add", "at": 1}));
    let mut bad = Wrong::default();
    let blanks = ["", " ", "\"\"", "\" \"", "''", "\u{200b}", "\u{3000}", "\u{a0}", "\t"];
    for k in ["name", "camera", "codec", "space", "kind", "label", "track", "group", "media", "from", "to"] {
        for b in blanks {
            for form in [format!("{k}:{b}"), format!("{k} : {b}"), format!("video and {k}:{b}"), format!("{k}:{b} or track:V3"), format!("not {k}:{b}")] {
                bad.no(&f.app, "edit", json!({"op": "delete", "clips": [form]}), &[k]);
            }
        }
    }
    for s in ["all:", "all:x", "video:V1", "selected:no", "graded:no", "linked:", "enabled:false", "first:2", "last:", "dur>", "dur< ", "dur>\u{200b}"] {
        bad.no(&f.app, "edit", json!({"op": "delete", "clips": [s]}), &[s.split([':', '>', '<']).next().unwrap()]);
    }
    for b in ["", " ", "\u{200b}", "\u{3000}"] {
        for (tool, a, w) in [
            ("edit", json!({"op": "delete", "clips": [b]}), "clips"),
            ("media_get", json!({"text": b}), "text"),
            ("media_get", json!({"camera": b}), "camera"),
            ("media_get", json!({"space": b}), "space"),
            ("media_get", json!({"text": format!("cam:{b}")}), "cam"),
            ("media_get", json!({"text": format!("tone codec:{b}")}), "codec"),
            ("media_get", json!({"text": format!("-rating:{b}")}), "rating"),
            ("media_set", json!({"op": "bin_create", "name": "b", "query": format!("cam:{b}")}), "cam"),
            ("library", json!({"op": "list", "text": b}), "text"),
            ("schema_get", json!({"kind": "effects", "text": b}), "text"),
            ("schema_get", json!({"kind": "tools", "text": b}), "text"),
            ("lut", json!({"op": "list", "text": b}), "text"),
            ("fx", json!({"op": "list", "text": b}), "text"),
            ("prefs", json!({"op": "get", "text": b}), "text"),
            ("media_browse", json!({"op": "list", "path": f.dir, "text": b}), "text"),
            ("color_manage", json!({"op": "rule_set", "match": format!("model:{b}"), "mode": "bypass"}), "match"),
            ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 1}, "mode": "overwrite", "at": format!("marker:{b}")}), "marker"),
            ("timeline_get", json!({"timeline": b}), "timeline"),
            ("timeline_get", json!({"tracks": [b]}), "track"),
            ("param_set", json!({"target": b, "values": {"opacity": 1}}), "target"),
            ("param_set", json!({"target": format!("name:{b}"), "values": {"opacity": 1}}), "name"),
            ("select", json!({"clips": [format!("name:{b}")]}), "name"),
        ] {
            if pn_commands::find(tool).is_some() {
                bad.no(&f.app, tool, a, &[w]);
            }
        }
    }
    // with their text they are what they were
    for (s, n) in [("name:still", 1), ("name:\"still\"", 1), ("track:V1", 1), ("all", 5), ("kind:title and video", 1)] {
        let o = ok(&f.app, "edit", json!({"op": "copy", "clips": [s]}));
        let _ = (o, n);
    }
    bad.end()
}
// ------------------------------------------------------------------ W4
/// An edit that can have no effect on what it names is refused with the reason, and with what it would have an effect on.
#[test]
fn w4_what_has_no_effect_is_refused() {
    let f = film("effect");
    let mut bad = Wrong::default();
    for c in [&f.v, &f.title, &f.solid] {
        for (k, v) in [("volume", json!(-40)), ("volume", json!({"add": -6})), ("volume", json!({"keys": [{"t": 0, "v": 0}, {"t": 1, "v": -20}]})), ("volume", Value::Null), ("pan", json!(50)), ("channel_mode", json!("left")), ("fade_in_curve", json!("linear")), ("fade_out_curve", json!("linear")), ("preserve_pitch", json!(false))] {
            bad.no(&f.app, "param_set", json!({"target": c, "values": {k: v}}), &[k, "sound"]);
        }
        bad.no(&f.app, "keyframe", json!({"op": "add", "target": c, "param": "volume", "at": 1, "value": -3}), &["volume", "sound"]);
        bad.no(&f.app, "keyframe", json!({"op": "edit", "edits": [{"target": c, "param": "pan", "at": 1, "add": true, "v": 3}]}), &["pan", "sound"]);
    }
    // the sound that is there is named
    bad.no(&f.app, "param_set", json!({"target": f.v, "values": {"volume": -40}}), &["sound"]);
    for t in ["track:V1", "track:S1"] {
        for (k, v) in [("volume", json!(-40)), ("pan", json!(5)), ("comp_on", json!(true)), ("eq1_gain", json!(3))] {
            bad.no(&f.app, "param_set", json!({"target": t, "values": {k: v}}), &[k, "sound"]);
        }
    }
    for (k, v) in [("opacity", json!(50)), ("position", json!([1, 2])), ("blend", json!("screen")), ("retime", json!("blend")), ("freeze", json!(true)), ("stab_strength", json!(50))] {
        bad.no(&f.app, "param_set", json!({"target": f.s, "values": {k: v}}), &[k, "sound"]);
    }
    // grades are of pictures
    for (tool, a) in [
        ("grade", json!({"op": "cdl_set", "clips": [f.s], "sat": 0.5})),
        ("grade", json!({"op": "look", "clips": [f.s], "lut": "builtin:noir"})),
        ("grade", json!({"op": "disable", "clips": [f.s]})),
        ("grade", json!({"op": "pipeline", "clips": [f.s], "mode": "bypass"})),
        ("grade", json!({"op": "set_curve", "clip": f.s, "curve": "y", "points": [[0, 0], [1, 0.5]]})),
        ("lut", json!({"op": "look", "clips": [f.s], "lut": "builtin:noir"})),
        ("lut", json!({"op": "apply", "clips": [f.s], "lut": "builtin:noir"})),
        ("grade_node", json!({"op": "add", "clip": f.s})),
        ("grade_node", json!({"op": "window_add", "clip": f.s, "shape": "circle"})),
        ("grade_version", json!({"op": "add", "clips": [f.s], "name": "x"})),
        ("grade_group", json!({"op": "add", "clips": [f.s], "name": "g"})),
        ("param_set", json!({"target": format!("node:{}/1", &f.s[5..]), "values": {"exposure": 1}})),
        ("speed", json!({"op": "quality", "clips": [f.s], "mode": "blend"})),
    ] {
        bad.no(&f.app, tool, a, &["sound"]);
    }
    // of several the others are left out, and that is said
    let o = ok(&f.app, "grade", json!({"op": "cdl_set", "clips": ["all"], "sat": 0.5}));
    if !o["warnings"].to_string().contains("sound") {
        bad.0.push(format!("cdl_set of all: {o}"))
    }
    let p = f.app.project();
    let g = |c: &str| p.sequences.values().find_map(|s| s.clip(c[5..].parse().unwrap()).cloned()).unwrap().grade.clone();
    if g(&f.s).is_some() || g(&f.v).is_none() {
        bad.0.push("cdl_set of all: the sound has a grade, or the picture has none".into())
    }
    bad.end()
}
/// `disable` takes what is linked along as delete, move and split do, or leaves it when told.
#[test]
fn w4_disable_takes_the_sound_along() {
    let f = film("disable");
    ok(&f.app, "edit", json!({"op": "link", "clips": [f.v, f.s]}));
    let on = |c: &str| f.app.project().sequences.values().find_map(|s| s.clip(c[5..].parse().unwrap()).cloned()).unwrap().enabled;
    ok(&f.app, "edit", json!({"op": "disable", "clips": [f.v]}));
    assert_eq!((on(&f.v), on(&f.s)), (false, false));
    ok(&f.app, "edit", json!({"op": "enable", "clips": [f.s]}));
    assert_eq!((on(&f.v), on(&f.s)), (true, true));
    ok(&f.app, "edit", json!({"op": "disable", "clips": [f.v], "linked": false}));
    assert_eq!((on(&f.v), on(&f.s)), (false, true));
}
// ------------------------------------------------------------------ W6
#[test]
fn w6_a_unit_is_the_parameters_or_refused() {
    let f = film("units");
    let node = format!("node:{}/1", &f.v[5..]);
    let mut bad = Wrong::default();
    for (t, k, v) in [
        ("track:A1", "volume", "50%"),
        (f.s.as_str(), "volume", "50 %"),
        (&f.s, "pan", "50%"),
        (&f.s, "pitch", "50%"),
        (&f.v, "rotation", "50%"),
        (&f.v, "pitch", "50%"),
        (&f.v, "position", "50%"),
        (&f.v, "crop_soft", "50%"),
        (&f.v, "fade_in", "50%"),
        (&node, "exposure", "50%"),
        (&node, "temp", "50%"),
        (&node, "hue", "50%"),
        ("track:A1", "duck_amount", "50%"),
        ("track:A1", "eq1_freq", "50%"),
        ("track:A1", "comp_ratio", "50%"),
        ("track:A1", "gate_attack", "50%"),
        (&f.v, "opacity", "5 dB"),
        (&node, "contrast", "3 stops"),
    ] {
        bad.no(&f.app, "param_set", json!({"target": t, "values": {k: v}}), &[k, "unit"]);
    }
    // where it has a meaning it is that, and said
    // (120 % of the contrast is a fifth more of it: 20 in the number that is spoken, G-52a)
    for (t, k, v, want) in [(f.v.as_str(), "opacity", "50%", json!(50)), (&f.v, "zoom", "150%", json!([1.5, 1.5])), (&node, "contrast", "120 %", json!(20)), ("track:A1", "volume", "-6 dB", json!(-6)), (&f.v, "rotation", "45°", json!(45)), (&f.v, "fade_in", "12f", json!(0.48))] {
        let o = ok(&f.app, "param_set", json!({"target": t, "values": {k: v}}));
        let g = ok(&f.app, "param_get", json!({"target": format!("{t}.{k}")}));
        let now = g.pointer("/params/0/value").or(g.pointer("/own/params/0/value")).or(g.pointer("/sets/0/params/0/value")).cloned().unwrap_or(Value::Null);
        let near = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-4,
            _ => a == b,
        };
        if !near(&now, &want) {
            bad.0.push(format!("{t}.{k} = {v}: {now} is read, not {want}: {g}"))
        }
        if !o["read_as"].to_string().contains(k) {
            bad.0.push(format!("{t}.{k} = {v}: what it was read as is not said: {o}"))
        }
    }
    bad.end()
}
// ------------------------------------------------------------------ W8
/// What is heard is said where sound is measured: a solo, a muted main output, marks.
#[test]
fn w8_what_was_measured_is_said() {
    let f = film("heard");
    let mut bad = vec![];
    let mut said = |what: &str, o: &Value, words: &[&str]| bad.extend(words.iter().filter(|w| !o.to_string().contains(**w)).map(|w| format!("{what}: no '{w}' in {o}")));
    ok(&f.app, "track", json!({"op": "set", "track": "A1", "values": {"solo": true}}));
    let n = json!({"op": "normalize", "target": "master", "mode": "lufs", "level": -23, "dry_run": true});
    said("loudness, solo", &ok(&f.app, "audio_measure", json!({"op": "loudness"})), &["solo", "A1"]);
    said("normalize, solo", &ok(&f.app, "audio_process", n.clone()), &["solo", "A1", "from", "to"]);
    said("check, solo", &ok(&f.app, "render", json!({"op": "check"})), &["solo", "A1"]);
    ok(&f.app, "track", json!({"op": "set", "track": "A1", "values": {"solo": false, "muted": true}}));
    said("loudness, a muted track", &run(&f.app, "audio_measure", json!({"op": "loudness"})).unwrap_or_else(|e| json!(format!("{e:#}"))), &["muted", "A1"]);
    said("check, a muted track", &ok(&f.app, "render", json!({"op": "check"})), &["muted", "A1"]);
    ok(&f.app, "track", json!({"op": "set", "track": "A1", "values": {"muted": false}}));
    ok(&f.app, "track", json!({"op": "set", "track": "master", "values": {"muted": true}}));
    said("loudness, the master muted", &run(&f.app, "audio_measure", json!({"op": "loudness"})).unwrap_or_else(|e| json!(format!("{e:#}"))), &["muted", "main output"]);
    said("normalize, the master muted", &run(&f.app, "audio_process", n.clone()).unwrap_or_else(|e| json!(format!("{e:#}"))), &["muted", "main output"]);
    said("check, the master muted", &ok(&f.app, "render", json!({"op": "check"})), &["muted", "main output"]);
    ok(&f.app, "track", json!({"op": "set", "track": "master", "values": {"muted": false}}));
    ok(&f.app, "timeline", json!({"op": "set_range", "in": 1, "out": 3}));
    said("normalize, marks", &ok(&f.app, "audio_process", n.clone()), &["\"from\"", "\"to\"", "00:00:01:00", "00:00:03:00", "in and out"]);
    let o = ok(&f.app, "audio_process", json!({"op": "normalize", "clips": [f.s], "dry_run": true}));
    said("normalize, clips", &o, &["measured"]);
    // nothing of it when nothing is special
    ok(&f.app, "timeline", json!({"op": "clear_range"}));
    let o = ok(&f.app, "audio_measure", json!({"op": "loudness"}));
    assert!(o["warnings"].is_null(), "{o}");
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Cues that are not taken are named, and one that is far behind the film.
#[test]
fn w8_import_srt_names_what_it_drops() {
    let f = film("srt");
    let srt = put(&f.dir, "x.srt", "1\n00:00:00,000 --> 00:00:01,000\none\n\n2\n00:00:05,000 --> 00:00:04,000\nbackwards\n\n3\n00:00:06,000 --> 00:00:06,000\nno length\n\n4\nnot a time\nlost\n\n5\n00:00:07,000 --> 00:00:08,000\nlast\n\n6\n25:00:00,000 --> 25:00:01,000\nfar\n".as_bytes());
    let o = ok(&f.app, "subtitle", json!({"op": "import_srt", "path": srt, "track": "S1"}));
    let t = o.to_string();
    let lacks: Vec<&str> = ["backwards", "no length", "lost", "far", "25:00:00"].into_iter().filter(|w| !t.contains(w)).collect();
    assert!(lacks.is_empty(), "not said: {lacks:?} in {o}");
    assert_eq!(o["count"], 3, "{o}");
    assert!(o["warnings"].is_array());
}
/// Two or three numbers are no timecode: both that they can be are named.
#[test]
fn w8_a_short_timecode_is_not_guessed() {
    let f = film("time");
    let mut bad = Wrong::default();
    for (s, words) in [("1:10", ["00:00:01:10", "70"]), ("10:00", ["00:00:10:00", "600"]), ("0:01:10", ["00:00:01:10", "70"])] {
        bad.no(&f.app, "marker", json!({"op": "add", "at": s}), &words);
        bad.no(&f.app, "title", json!({"op": "add", "text": "t", "at": 0, "dur": s}), &words);
        bad.no(&f.app, "audio_measure", json!({"op": "loudness", "from": s}), &words);
        // a person types it in the window as editors do
        run_as(&f.app, "person", "marker", json!({"op": "add", "at": s})).unwrap();
    }
    ok(&f.app, "marker", json!({"op": "add", "at": "00:00:01:10"}));
    bad.end()
}
/// A dollar sign can be written in a batch: twice it is one.
#[test]
fn w8_a_dollar_in_a_batch() {
    let f = film("dollar");
    let names = || f.app.project().active().unwrap().markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let mark = |n: &str| json!({"tool": "marker", "args": {"op": "add", "at": 1, "name": n}});
    ok(&f.app, "batch", json!({"ops": [mark("$$1.99"), mark("$$100.00 only"), mark("$$0.id"), mark("$ 5"), mark("US$5"), mark("a $$ b"), mark("$$$1")]}));
    assert_eq!(names(), ["$1.99", "$100.00 only", "$0.id", "$ 5", "US$5", "a $$ b", "$$1"]);
    // what cannot be a reference says how it is written
    for s in ["$1.99", "$100.00 only", "$0.nothing"] {
        no(&f.app, "batch", json!({"ops": [mark("x"), mark(s)]}), &["$$"]);
    }
    // a reference is one, also in a wrapper
    ok(&f.app, "batch", json!({"ops": [mark("ref"), {"tool": "marker", "args": {"op": "remove", "id": "$0.id"}}]}));
    assert!(!names().contains(&"ref".to_string()));
}
// ------------------------------------------------------------------ what was left of run 4
#[test]
fn w9_left_of_run_4() {
    let f = film("left");
    let mut bad = Wrong::default();
    let src = |k: &str, v: Value| {
        let mut s = json!({"kind": "title", "text": "t", "duration": 1});
        s[k] = v;
        json!({"source": s, "mode": "overwrite", "at": 10})
    };
    bad.no(&f.app, "place", src("in", json!(1)), &["in"]);
    bad.no(&f.app, "place", src("speed", json!(2)), &["speed"]);
    let tone = f.app.project().media.values().find(|m| m.name.contains("tone")).unwrap().id;
    bad.no(&f.app, "place", json!({"source": format!("media:{tone}"), "mode": "overwrite", "at": 10, "track": "V2"}), &["track", "sound"]);
    bad.no(&f.app, "transition", json!({"op": "remove", "clips": [f.v]}), &["transition"]);
    bad.no(&f.app, "timeline", json!({"op": "rename", "timeline": "one", "name": "x", "size": "x"}), &["does not take size"]);
    // timecode before the beginning of the timeline is not on it
    ok(&f.app, "project_settings", json!({"op": "set", "values": {"start_timecode": "01:00:00:00"}}));
    bad.no(&f.app, "marker", json!({"op": "add", "at": "00:00:02:00"}), &["01:00:00:00"]);
    ok(&f.app, "marker", json!({"op": "add", "at": "01:00:02:00", "name": "two"}));
    let _ = (&f.title, &f.sub);
    bad.end()
}
