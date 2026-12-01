//! Gate V-6, run 7 (target/scratch/review7-agent/agent-use-7.md): ducking under nothing, the small list, names that are written in two ways. R5, R6, N11.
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
    let d = std::env::temp_dir().join(format!("pn-use7-{n}-{}", std::process::id()));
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
    seq: Id,
    app: Arc<App>,
    dir: PathBuf,
    v: String,
    s: String,
    title: String,
    solid: String,
    sub: String,
    _home: Home,
}
impl Film {
    fn seq(&self) -> Id {
        self.seq
    }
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
    let seq = app.project().active_sequence;
    Film { seq, app, dir, v, s, title, solid, sub, _home }
}
// ------------------------------------------------------------------ R5
/// What ducks under nothing is said in the answer that makes it so, and names the track that is meant.
#[test]
fn r5_ducking_under_nothing_is_said() {
    let f = film("duck");
    let app = &f.app;
    let mut bad = vec![];
    let mut said = |tool: &str, a: Value, words: &[&str]| {
        let w = ok(app, tool, a.clone())["warnings"].to_string();
        bad.extend(words.iter().filter(|x| !w.contains(**x)).map(|x| format!("{tool} {a}: no '{x}' in {w}")));
        if words.is_empty() && w.contains("duck") {
            bad.push(format!("{tool} {a}: {w}"))
        }
    };
    said("param_set", json!({"target": "track:A2", "values": {"duck_on": true}}), &["A2 of 'one'", "target=track:A2", "{\\\"duck_source\\\": \\\"A1\\\"}", "no source"]);
    // and the check names the track that it is about
    let c = ok(app, "render", json!({"op": "check", "job": "job:0"})).to_string();
    let tone = app.project().media.values().find(|m| !m.info.has_video()).unwrap().id;
    assert!(!c.contains("duck under nothing"), "a track without a sound: {c}");
    ok(app, "place", json!({"source": {"media": format!("media:{tone}")}, "mode": "overwrite", "at": 0, "audio_track": "A2"}));
    let c = ok(app, "render", json!({"op": "check", "job": "job:0"})).to_string();
    assert!(c.contains("duck under nothing") && c.contains("target=track:A2"), "{c}");
    // it is so already: said once, by the call that does it
    said("param_set", json!({"target": "track:A2", "values": {"duck_amount": 9}}), &[]);
    said("param_set", json!({"target": "track:A2", "values": {"duck_source": "A1"}}), &[]);
    said("track", json!({"op": "set", "track": "A1", "values": {"muted": true}}), &["A2", "A1", "muted"]);
    said("track", json!({"op": "set", "track": "A1", "values": {"muted": false}}), &[]);
    said("param_set", json!({"target": "track:A1", "values": {"duck_on": true, "duck_source": "A2"}}), &[]);
    said("param_set", json!({"target": "track:A1", "values": {"duck_source": null}}), &["A1", "no source"]);
    said("param_set", json!({"target": "track:A1", "values": {"duck_on": false}}), &[]);
    said("keyframe", json!({"op": "add", "target": "track:A1", "param": "duck_on", "at": 1, "value": true}), &["A1", "no source"]);
    said("batch", json!({"ops": [{"tool": "track", "args": {"op": "add", "kind": "audio"}}, {"tool": "param_set", "args": {"target": "track:A3", "values": {"duck_on": true}}}]}), &["A3", "no source"]);
    said("batch", json!({"ops": [{"tool": "param_set", "args": {"target": "track:A3", "values": {"duck_on": true, "duck_source": "A1"}}}]}), &[]);
    said("track", json!({"op": "remove", "track": "A1"}), &["A2", "not there"]);
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
// ------------------------------------------------------------------ R6
/// A track that ducks does so in another application's file and back, under the track it did.
#[test]
fn r6_the_duck_source_goes_through_otio() {
    let f = film("otio");
    let app = &f.app;
    let tone = app.project().media.values().find(|m| !m.info.has_video()).unwrap().id;
    ok(app, "place", json!({"source": {"media": format!("media:{tone}")}, "mode": "overwrite", "at": 0, "audio_track": "A2"}));
    ok(app, "param_set", json!({"target": "track:A1", "values": {"duck_on": true, "duck_source": "A2", "duck_amount": 9}}));
    let out = f.dir.join("x.otio");
    ok(app, "interchange", json!({"op": "export", "path": out}));
    let o = ok(app, "interchange", json!({"op": "import", "path": out}));
    let p = app.project();
    let s = p.sequences.values().filter(|s| s.name != "one" || s.id != f.seq()).find(|s| s.id != f.seq()).unwrap_or_else(|| panic!("{o}")).clone();
    let shown = run(app, "param_get", json!({"target": "track:A1", "timeline": format!("timeline:{}", s.id), "params": ["duck_source"]})).unwrap().to_string();
    assert!(pn_model::duck::place(&s, &s.audio[0]) == Some(1) && !shown.contains("gone"), "{shown}");
    // one that names a track which the file does not have ducks under none, and that is said; never under a track that happens to have its number
    let t = std::fs::read_to_string(&out).unwrap();
    let mut v: Value = serde_json::from_str(&t).unwrap();
    fn strip(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.remove("ducks_under");
                m.values_mut().for_each(strip)
            }
            Value::Array(l) => l.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut v);
    let old = f.dir.join("old.otio");
    std::fs::write(&old, v.to_string()).unwrap();
    let before: Vec<Id> = app.project().sequences.keys().copied().collect();
    let o = ok(app, "interchange", json!({"op": "import", "path": old}));
    let p = app.project();
    let s = p.sequences.values().find(|s| !before.contains(&s.id)).unwrap();
    assert!(pn_model::duck::source(&s.audio[0].audio).is_none() && o.to_string().contains("duck"), "{o}");
}
/// Captions that lie inside of a compound are in no subtitle file of the timeline around it: said when they go in, and when a file is written.
#[test]
fn r6_captions_inside_are_said() {
    let f = film("captions");
    let app = &f.app;
    ok(app, "subtitle", json!({"op": "add", "text": "two", "at": 2, "dur": 1}));
    let w = ok(app, "compound", json!({"op": "create", "clips": ["all"], "name": "c", "dry_run": true}))["warnings"].to_string();
    assert!(w.contains("2 subtitles") && w.contains("inside"), "{w}");
    let o = ok(app, "compound", json!({"op": "create", "clips": ["all"], "name": "c"}));
    let inner = app.project().sequences.values().find(|s| s.name == "c").unwrap().id;
    let w = o["warnings"].to_string();
    assert!(w.contains("2 subtitles") && w.contains("inside") && w.contains(&format!("timeline:{inner}")), "{w}");
    // a compound without any says nothing
    for (what, a) in [("srt", json!({"op": "export_srt", "path": f.dir.join("x.srt")}))] {
        match run(app, "subtitle", a) {
            Err(e) => assert!(format!("{e:#}").contains(&format!("timeline:{inner}")), "{what}: {e:#}"),
            Ok(o) => panic!("{what}: {o}"),
        }
    }
    assert!(!f.dir.join("x.srt").exists());
    match run(app, "interchange", json!({"op": "export", "path": f.dir.join("y.vtt")})) {
        Err(e) => assert!(format!("{e:#}").contains(&format!("timeline:{inner}")), "{e:#}"),
        Ok(o) => panic!("{o}"),
    }
    ok(app, "subtitle", json!({"op": "export_srt", "path": f.dir.join("in.srt"), "timeline": format!("timeline:{inner}")}));
    assert_eq!(std::fs::read_to_string(f.dir.join("in.srt")).unwrap().matches("-->").count(), 2);
    // some inside and some not: the file has those that are not, and says so
    ok(app, "subtitle", json!({"op": "add", "text": "outside", "at": 5, "dur": 1}));
    let o = ok(app, "subtitle", json!({"op": "export_srt", "path": f.dir.join("z.srt")}));
    assert!(o["count"] == 1 && o["warnings"].to_string().contains(&format!("timeline:{inner}")), "{o}");
    // and one that shows none is made without a word
    let g = film("captions2");
    let w = ok(&g.app, "compound", json!({"op": "create", "clips": [g.v, g.s], "name": "c"}))["warnings"].to_string();
    assert!(!w.contains("subtitle"), "{w}");
}
/// What lies over a picture is not black: only where nothing else is seen.
#[test]
fn r6_overlays_are_not_black() {
    let f = film("overlay");
    let app = &f.app;
    let found = |app: &App| -> Vec<String> {
        let c = ok(app, "render", json!({"op": "check", "job": "job:0"}));
        c["findings"].as_array().or(c["checks"].as_array()).map(|l| l.iter().filter(|x| x["kind"] == "compound").map(|x| x.to_string()).collect()).unwrap_or_else(|| panic!("{c}"))
    };
    // two titles with a gap between them, over the still
    let a = ok(app, "title", json!({"op": "add", "text": "a", "at": 0, "dur": 1, "track": "V2"}))["clip"].clone();
    let b = ok(app, "title", json!({"op": "add", "text": "b", "at": 3, "dur": 1, "track": "V2"}))["clip"].clone();
    ok(app, "edit", json!({"op": "delete", "clips": [f.title, f.solid]}));
    let c = ok(app, "compound", json!({"op": "create", "clips": [a, b], "name": "titles"}))["clip"].as_str().unwrap().to_string();
    let v = found(app);
    assert!(v.is_empty(), "over a picture: {v:#?}");
    // what it lies over is hidden, off, or gone: the gap is black
    for (off, on) in [
        (json!({"tool": "track", "args": {"op": "set", "track": "V1", "values": {"muted": true}}}), json!({"tool": "track", "args": {"op": "set", "track": "V1", "values": {"muted": false}}})),
        (json!({"tool": "edit", "args": {"op": "disable", "clips": [f.v]}}), json!({"tool": "edit", "args": {"op": "enable", "clips": [f.v]}})),
        (json!({"tool": "track", "args": {"op": "set", "track": "V2", "values": {"solo": true}}}), json!({"tool": "track", "args": {"op": "set", "track": "V2", "values": {"solo": false}}})),
        (json!({"tool": "param_set", "args": {"target": f.v, "values": {"opacity": 0}}}), json!({"tool": "param_set", "args": {"target": f.v, "values": {"opacity": 100}}})),
    ] {
        ok(app, off["tool"].as_str().unwrap(), off["args"].clone());
        assert!(found(app).len() == 1 && found(app)[0].contains(&c) && found(app)[0].contains("black"), "{off}: {:#?}", found(app));
        ok(app, on["tool"].as_str().unwrap(), on["args"].clone());
        assert!(found(app).is_empty(), "{on}");
    }
    // half of the gap is covered: the other half is said
    ok(app, "trim", json!({"op": "resize", "clip": f.v, "edge": "tail", "to": 2}));
    assert!(found(app).len() == 1 && found(app)[0].contains("25 of its"), "{:#?}", found(app));
    // one in a compound below that is empty there covers nothing
    ok(app, "trim", json!({"op": "resize", "clip": f.v, "edge": "tail", "to": 4}));
    let under = ok(app, "compound", json!({"op": "create", "clips": [f.v], "name": "under"}))["clip"].as_str().unwrap().to_string();
    assert!(found(app).is_empty(), "{:#?}", found(app));
    let inner = app.project().sequences.values().find(|s| s.name == "under").unwrap().clone();
    ok(app, "edit", json!({"op": "disable", "clips": [format!("clip:{}", inner.video[0].clips[0].id)], "timeline": format!("timeline:{}", inner.id), "force": true}));
    assert!(found(app).iter().any(|x| x.contains(&c)) && found(app).iter().any(|x| x.contains(&under)), "{:#?}", found(app));
}
/// Another project is not written over, also when this session made it.
#[test]
fn r6_another_project_of_this_session_is_not_written_over() {
    let f = film("over");
    let app = &f.app;
    let (a, b, copy) = (f.dir.join("a.pounce"), f.dir.join("b.pounce"), f.dir.join("copy.pounce"));
    let mut bad = Wrong::default();
    ok(app, "project", json!({"op": "save_as", "path": a}));
    ok(app, "project", json!({"op": "save"}));
    ok(app, "project", json!({"op": "save_copy", "path": copy}));
    // its own copy, again
    ok(app, "marker", json!({"op": "add", "at": 1}));
    ok(app, "project", json!({"op": "save_copy", "path": copy, "overwrite": true}));
    ok(app, "project", json!({"op": "save"}));
    let was = std::fs::read(&a).unwrap();
    ok(app, "project", json!({"op": "new", "name": "other", "discard": true}));
    ok(app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
    for (op, p) in [("save_as", &a), ("save_copy", &a), ("save_as", &copy)] {
        bad.no(app, "project", json!({"op": op, "path": p, "overwrite": true}), &["another project", "another name"]);
        bad.no(app, "project", json!({"op": op, "path": p}), &["another"]);
    }
    bad.no(app, "project", json!({"op": "new", "path": a, "overwrite": true, "discard": true}), &["another project"]);
    ok(app, "project", json!({"op": "save_as", "path": b}));
    ok(app, "project", json!({"op": "save"}));
    // the one that is open goes to its own file, and an older one of the same name is not it
    ok(app, "project", json!({"op": "save_as", "path": b}));
    bad.no(app, "project", json!({"op": "save_as", "path": a, "overwrite": true}), &["another project"]);
    assert!(std::fs::read(&a).unwrap() == was, "the first project was changed");
    bad.end()
}
// ------------------------------------------------------------------ N11: names that are written in two ways
#[test]
fn n11_names_of_files_are_the_same_in_both_forms() {
    let f = film("forms");
    let app = &f.app;
    let mut bad = vec![];
    let (nfc, nfd) = ("caf\u{e9} \u{304c}", "cafe\u{301} \u{304b}\u{3099}");
    for (i, (is, asked)) in [(nfc, nfd), (nfd, nfc)].into_iter().enumerate() {
        let d = f.dir.join(format!("d{i}"));
        let file = wav(&d, &format!("{is}.wav"), 1);
        let as_asked = d.join(format!("{asked}.wav"));
        // what lies on the disk, looked for
        let o = ok(app, "media_browse", json!({"op": "list", "path": d, "text": asked}));
        if !o["entries"].as_array().is_some_and(|l| l.len() == 1) {
            bad.push(format!("media_browse list, {asked:?} for {is:?}: {o}"))
        }
        // one file is one recording, whichever way it is named
        ok(app, "media_import", json!({"paths": [file]}));
        let n = app.project().media.len();
        let o = ok(app, "media_import", json!({"paths": [as_asked]}));
        if app.project().media.len() != n {
            bad.push(format!("media_import: one file is two: {o}"))
        }
        // two jobs write to one file
        let (x, y) = (f.dir.join(format!("{is}{i}.mov")), f.dir.join(format!("{asked}{i}.mov")));
        ok(app, "render", json!({"op": "add", "path": x, "start": false}));
        let second = ok(app, "render", json!({"op": "add", "path": y, "start": false}))["job"].clone();
        let c = ok(app, "render", json!({"op": "check", "job": second}));
        if !c["findings"].as_array().is_some_and(|l| l.iter().any(|x| x["kind"] == "same")) {
            bad.push(format!("render: two jobs for one file: {c}"))
        }
        // presets of one's own
        let fx = ok(app, "fx", json!({"op": "add", "target": f.v, "type": "gaussian_blur"}))["fx"][0].clone();
        ok(app, "library", json!({"op": "save", "from": fx, "name": format!("p{i} {is}")}));
        let o = ok(app, "library", json!({"op": "list", "text": format!("p{i} {asked}")}));
        if !o.to_string().contains(&format!("p{i} {is}")) {
            bad.push(format!("library list: {}", o.to_string().chars().take(200).collect::<String>()))
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
