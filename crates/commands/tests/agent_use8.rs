//! Gate V-6, run 8 (target/scratch/review8-agent/agent-use-8.md): the rest of R6, and names that are found as they are read. R6, S7.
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
    let d = std::env::temp_dir().join(format!("pn-use8-{n}-{}", std::process::id()));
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
// ------------------------------------------------------------------ R6
/// What helps goes where it helps: the `force` of an operation into its arguments, not into the batch around it.
#[test]
fn r6_force_of_an_operation_in_a_batch() {
    let f = film("force");
    let mut bad = Wrong::default();
    // the still and the solid without the title between them
    let c = json!({"tool": "compound", "args": {"op": "create", "clips": [f.v, f.solid], "name": "c"}});
    let m = json!({"tool": "marker", "args": {"op": "add", "at": 1}});
    bad.no(&f.app, "compound", c["args"].clone(), &["look or sound different", "force=true"]);
    bad.no(&f.app, "batch", json!({"ops": [m, c]}), &["force=true", "the args of ops[1]"]);
    bad.no(&f.app, "batch", json!({"ops": [m, c], "force": true}), &["force=true", "the args of ops[1]"]);
    bad.no(&f.app, "batch", json!({"ops": [c], "force": true, "dry_run": true}), &["the args of ops[0]"]);
    // what has nothing to do with it is not told so
    if let Err(e) = run(&f.app, "batch", json!({"ops": [{"tool": "edit", "args": {"op": "delete", "clips": ["clip:99999"]}}], "force": true})) {
        bad.0.extend(format!("{e:#}").contains("the args of ops").then(|| format!("{e:#}")));
    }
    bad.end();
    let mut c = c;
    c["args"]["force"] = json!(true);
    ok(&f.app, "batch", json!({"ops": [m, c]}));
}
/// A value of a text, or of a generator, that is asked of the clip: the answer is where it is.
#[test]
fn r6_the_text_of_a_clip() {
    let f = film("text");
    let mut bad = Wrong::default();
    let sub = format!("clip:{}", f.app.project().active().unwrap().subs[0].clips[0].id);
    let at = |k: &str, c: &str| format!("target {k}:{}", &c[5..]);
    for (c, id, v, w) in [
        (&f.title, "size", json!(30), at("title", &f.title)),
        (&f.title, "line_spacing", json!(1.5), at("title", &f.title)),
        (&sub, "size", json!(30), at("title", &sub)),
        (&f.solid, "color", json!("#ff0000"), at("generator", &f.solid)),
    ] {
        bad.no(&f.app, "param_set", json!({"target": c, "values": {id: v}}), &[id, &w]);
        bad.no(&f.app, "keyframe", json!({"op": "add", "target": c, "param": id, "at": 1, "value": v}), &[id, &w]);
        // and there it is
        let there = w.trim_start_matches("target ").to_string();
        if let Err(e) = run(&f.app, "param_set", json!({"target": there, "values": {id: v}, "dry_run": true})) {
            bad.0.push(format!("{there}.{id}: {e:#}"))
        }
    }
    // a clip that has none says so
    bad.no(&f.app, "param_set", json!({"target": f.v, "values": {"line_spacing": 1.5}}), &["line_spacing", "titles", "is not"]);
    bad.no(&f.app, "param_set", json!({"target": f.s, "values": {"line_spacing": 1.5}}), &["line_spacing", "titles", "is not"]);
    bad.end()
}
/// Which subtitles are taken away is asked where there are several tracks of them, as it is for a file.
#[test]
fn r6_subtitles_are_cleared_by_their_track() {
    let f = film("clear");
    let app = &f.app;
    let mut bad = Wrong::default();
    let n = |app: &App| app.project().active().unwrap().subs.iter().map(|t| t.clips.len()).collect::<Vec<_>>();
    // what is no track of subtitles is not cleared silently
    bad.no(app, "subtitle", json!({"op": "clear", "track": "V1"}), &["V1", "S1"]);
    bad.no(app, "subtitle", json!({"op": "clear", "track": "S9"}), &["S9"]);
    ok(app, "track", json!({"op": "add", "kind": "subtitle"}));
    ok(app, "subtitle", json!({"op": "add", "text": "zwei", "at": 1, "dur": 1, "track": "S2"}));
    assert_eq!(n(app), [1, 1]);
    bad.no(app, "subtitle", json!({"op": "clear"}), &["S1", "S2", "track"]);
    bad.no(app, "subtitle", json!({"op": "clear", "dry_run": true}), &["S1", "S2", "track"]);
    bad.no(app, "batch", json!({"ops": [{"tool": "subtitle", "args": {"op": "clear"}}]}), &["S1", "S2", "track"]);
    assert_eq!(n(app), [1, 1]);
    ok(app, "subtitle", json!({"op": "clear", "track": "S2"}));
    assert_eq!(n(app), [1, 0]);
    // the only one that has any is meant
    ok(app, "subtitle", json!({"op": "clear"}));
    assert_eq!(n(app), [0, 0]);
    bad.no(app, "subtitle", json!({"op": "clear"}), &["no subtitles"]);
    // the window clears what it shows
    ok(app, "subtitle", json!({"op": "add", "text": "a", "at": 1, "dur": 1, "track": "S1"}));
    ok(app, "subtitle", json!({"op": "add", "text": "b", "at": 1, "dur": 1, "track": "S2"}));
    run_as(app, "person", "subtitle", json!({"op": "clear"})).unwrap();
    assert_eq!(n(app), [0, 0]);
    bad.end()
}
// ------------------------------------------------------------------ S7
/// One name as it can be written: in either case, each composed and decomposed.
const NAMES: &[[&str; 4]] = &[
    ["\u{dc}ber Caf\u{e9}", "U\u{308}ber Cafe\u{301}", "\u{fc}ber caf\u{e9}", "u\u{308}ber cafe\u{301}"],
    ["\u{c9}COLE \u{d1}and\u{fa}", "E\u{301}COLE N\u{303}andu\u{301}", "\u{e9}cole \u{f1}and\u{fa}", "e\u{301}cole n\u{303}andu\u{301}"],
    ["\u{401}\u{43b}\u{43a}\u{430} \u{419}\u{43e}\u{434}", "\u{415}\u{308}\u{43b}\u{43a}\u{430} \u{418}\u{306}\u{43e}\u{434}", "\u{451}\u{43b}\u{43a}\u{430} \u{439}\u{43e}\u{434}", "\u{435}\u{308}\u{43b}\u{43a}\u{430} \u{438}\u{306}\u{43e}\u{434}"],
    ["\u{39f}\u{394}\u{39f}\u{3a3} \u{3a3}\u{391}\u{3a3}", "\u{39f}\u{394}\u{39f}\u{3a3} \u{3a3}\u{391}\u{3a3}", "\u{3bf}\u{3b4}\u{3bf}\u{3c2} \u{3c3}\u{3b1}\u{3c2}", "\u{3bf}\u{3b4}\u{3bf}\u{3c2} \u{3c3}\u{3b1}\u{3c2}"],
    ["\u{3bf}\u{3b4}\u{3cc}\u{3c2} \u{389}\u{3bb}\u{3b9}\u{3bf}\u{3c2}", "\u{3bf}\u{3b4}\u{3bf}\u{301}\u{3c2} \u{397}\u{301}\u{3bb}\u{3b9}\u{3bf}\u{3c2}", "\u{39f}\u{394}\u{38c}\u{3a3} \u{389}\u{39b}\u{399}\u{39f}\u{3a3}", "\u{39f}\u{394}\u{39f}\u{301}\u{3a3} \u{397}\u{301}\u{39b}\u{399}\u{39f}\u{3a3}"],
    ["STRA\u{1e9e}E", "STRA\u{1e9e}E", "stra\u{df}e", "stra\u{df}e"],
    ["\u{110}or\u{111}e \u{17d}i\u{17e}ek", "\u{110}or\u{111}e Z\u{30c}iz\u{30c}ek", "\u{111}or\u{111}e \u{17e}i\u{17e}ek", "\u{111}or\u{111}e z\u{30c}iz\u{30c}ek"],
    ["\u{18f}li \u{11e}", "\u{18f}li G\u{306}", "\u{259}li \u{11f}", "\u{259}li g\u{306}"],
    ["\u{531}\u{532}\u{533}", "\u{531}\u{532}\u{533}", "\u{561}\u{562}\u{563}", "\u{561}\u{562}\u{563}"],
    ["\u{10400}\u{10401}", "\u{10400}\u{10401}", "\u{10428}\u{10429}", "\u{10428}\u{10429}"],
    ["\u{304c} \u{30d1}\u{30ea}", "\u{304b}\u{3099} \u{30cf}\u{309a}\u{30ea}", "\u{304c} \u{30d1}\u{30ea}", "\u{304b}\u{3099} \u{30cf}\u{309a}\u{30ea}"],
    ["\u{d55c}\u{ae00} \u{ac01}", "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} \u{1100}\u{1161}\u{11a8}", "\u{d55c}\u{ae00} \u{ac01}", "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af} \u{1100}\u{1161}\u{11a8}"],
    ["Vi\u{1ec7}t Nam", "Vie\u{323}\u{302}t Nam", "VI\u{1ec6}T nam", "VIE\u{323}\u{302}T nam"],
];
#[test]
fn s7_names_are_found_as_they_are_read() {
    let f = film("names");
    let app = &f.app;
    let mut bad = vec![];
    for (i, forms) in NAMES.iter().enumerate() {
        for (j, is) in forms.iter().enumerate() {
            let key = format!("k{i}x{j}");
            ok(app, "param_set", json!({"target": f.v, "values": {"name": format!("{key} {is}")}}));
            ok(app, "grade_group", json!({"op": "add", "clips": [f.v], "name": format!("{key} {is}")}));
            let m = app.project().media.values().find(|m| m.info.has_video()).unwrap().id;
            ok(app, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"notes": format!("{key} {is}")}}));
            let d = f.dir.join(&key);
            if j < 2 {
                put(&d, &format!("{is}.wav"), b"x");
            }
            for asked in forms {
                let mut no = |what: &str, e: String| bad.push(format!("{what}, {asked:?} for {is:?}: {}", e.chars().take(160).collect::<String>()));
                for sel in [format!("name:\"{key} {asked}\""), format!("name:\"{asked}\""), format!("group:\"{key} {asked}\"")] {
                    match run(app, "edit", json!({"op": "copy", "clips": [sel], "linked": false})) {
                        Ok(_) => {}
                        Err(e) => no(&sel, format!("{e:#}")),
                    }
                }
                let o = ok(app, "media_get", json!({"text": format!("note:\"{asked}\"")}));
                if o["total"] != 1 {
                    no("media_get", o.to_string())
                }
                if j < 2 {
                    let o = ok(app, "media_browse", json!({"op": "list", "path": d, "text": asked}));
                    if !o["entries"].as_array().is_some_and(|l| l.len() == 1) {
                        no("media_browse", o.to_string())
                    }
                }
            }
            ok(app, "grade_group", json!({"op": "remove", "clips": [f.v]}));
        }
    }
    // another letter is another letter
    ok(app, "param_set", json!({"target": f.v, "values": {"name": "\u{dc}ber"}}));
    for asked in ["uber", "ober", "\u{f6}ber", "u\u{300}ber"] {
        if run(app, "edit", json!({"op": "copy", "clips": [format!("name:{asked}")], "linked": false})).is_ok() {
            bad.push(format!("{asked:?} is found for another letter"))
        }
    }
    assert!(bad.is_empty(), "{}: {:#?}", bad.len(), &bad[..bad.len().min(40)]);
}
/// A second timeline or bin whose name reads the same is made, and it is said that the name alone means neither any more.
#[test]
fn s7_a_name_that_is_there_already_is_said() {
    let f = film("twice");
    let app = &f.app;
    let mut bad = vec![];
    let (nfc, nfd) = ("Caf\u{e9}", "Cafe\u{301}");
    for (n, second) in [nfc, nfd].into_iter().enumerate() {
        let first = [nfc, nfc][n];
        let (tl, bin) = (format!("t{n} {first}"), format!("b{n} {first}"));
        let other = |k: &str| format!("{k}{n} {second}");
        let a = ok(app, "timeline", json!({"op": "create", "name": tl, "rate": "25"}));
        bad.extend((!a["warnings"].is_null()).then(|| format!("the first: {a}")));
        let id = app.project().sequences.values().find(|s| s.name == tl).unwrap().id;
        let o = ok(app, "timeline", json!({"op": "create", "name": other("t"), "rate": "25"}));
        bad.extend((!o["warnings"].to_string().contains(&format!("timeline:{id}"))).then(|| format!("timeline {second:?}: {o}")));
        let b = ok(app, "media_set", json!({"op": "bin_create", "name": bin}));
        bad.extend((!b["warnings"].is_null()).then(|| format!("the first: {b}")));
        let id = app.project().bins.iter().find(|b| b.name == bin).unwrap().id;
        let o = ok(app, "media_set", json!({"op": "bin_create", "name": other("b")}));
        bad.extend((!o["warnings"].to_string().contains(&format!("bin:{id}"))).then(|| format!("bin {second:?}: {o}")));
        // by another name, and to it
        let x = ok(app, "media_set", json!({"op": "bin_create", "name": format!("x{n}")}))["bin"].to_string();
        let o = ok(app, "media_set", json!({"op": "bin_rename", "bin": format!("bin:{x}"), "name": other("b")}));
        bad.extend((!o["warnings"].to_string().contains(&format!("bin:{id}"))).then(|| format!("bin_rename {second:?}: {o}")));
        let o = ok(app, "media_set", json!({"op": "bin_rename", "bin": format!("bin:{x}"), "name": format!("y{n}")}));
        bad.extend((!o["warnings"].is_null()).then(|| format!("a name of its own: {o}")));
        // in another bin it is another place
        let o = ok(app, "media_set", json!({"op": "bin_create", "name": other("b"), "parent": format!("bin:{x}")}));
        bad.extend((!o["warnings"].is_null()).then(|| format!("in another bin: {o}")));
        let t = ok(app, "timeline", json!({"op": "create", "name": format!("z{n}"), "rate": "25"}));
        let _ = t;
        let z = app.project().sequences.values().find(|s| s.name == format!("z{n}")).unwrap().id;
        let o = ok(app, "timeline", json!({"op": "rename", "timeline": format!("timeline:{z}"), "name": other("t")}));
        bad.extend((!o["warnings"].to_string().contains("timeline:")).then(|| format!("rename {second:?}: {o}")));
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
