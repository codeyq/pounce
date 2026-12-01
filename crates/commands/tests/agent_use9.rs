//! Gate V-6, run 9 (target/scratch/review9-agent/agent-use-9.md): which subtitles have a style, names that are found in capitals, names with words of the
//! selector in them. T5, S7.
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
        let (rev, p) = (app.engine.doc.revision(), app.project());
        match run(app, tool, a.clone()) {
            Ok(o) => {
                self.0.push(format!("{tool} {a} was done: {}", o.to_string().chars().take(220).collect::<String>()));
                // what was done wrongly is not in the way of the next
                if app.project() != p {
                    app.engine.doc.undo();
                }
            }
            Err(e) => {
                let e = format!("{e:#}");
                self.0.extend(words.iter().filter(|w| !e.contains(**w)).map(|w| format!("{tool} {a}: no '{w}' in: {e}")));
                if app.engine.doc.revision() != rev {
                    self.0.push(format!("{tool} {a}: refused, and something changed"))
                }
            }
        }
    }
    fn check(&mut self, what: bool, text: &str) {
        if !what {
            self.0.push(text.into())
        }
    }
    fn end(self) {
        assert!(self.0.is_empty(), "{}: {:#?}", self.0.len(), self.0)
    }
}
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-use9-{n}-{}", std::process::id()));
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
// ------------------------------------------------------------------ T5
/// A style is of the track that is named, or of the only one that has subtitles.
#[test]
fn t5_a_style_is_of_its_track() {
    let f = film("style");
    let app = &f.app;
    let mut bad = Wrong::default();
    let sizes = |app: &App| -> Vec<f32> { app.project().active().unwrap().subs.iter().map(|t| t.style.float(pn_model::schemas::title(), "size", Time::ZERO)).collect() };
    let was = sizes(app)[0];
    bad.no(app, "subtitle", json!({"op": "style", "track": "V1", "values": {"size": 20}}), &["V1", "S1"]);
    bad.no(app, "subtitle", json!({"op": "style", "track": "S9", "values": {"size": 20}}), &["S9"]);
    bad.no(app, "subtitle", json!({"op": "style", "values": {}}), &["values"]);
    bad.no(app, "subtitle", json!({"op": "style"}), &["values"]);
    // the only track
    ok(app, "subtitle", json!({"op": "style", "values": {"size": 21}}));
    assert_eq!(sizes(app), [21.0]);
    // the only one that has any: an empty one keeps what it has
    ok(app, "track", json!({"op": "add", "kind": "subtitle"}));
    ok(app, "subtitle", json!({"op": "style", "values": {"size": 22}}));
    assert_eq!(sizes(app), [22.0, was]);
    ok(app, "subtitle", json!({"op": "style", "track": "S2", "values": {"size": 23}}));
    assert_eq!(sizes(app), [22.0, 23.0]);
    ok(app, "subtitle", json!({"op": "add", "text": "zwei", "at": 1, "dur": 1, "track": "S2"}));
    for a in [json!({"op": "style", "values": {"size": 24}}), json!({"op": "style", "values": {"size": 24}, "dry_run": true})] {
        bad.no(app, "subtitle", a, &["S1", "S2", "track"]);
    }
    bad.no(app, "batch", json!({"ops": [{"tool": "subtitle", "args": {"op": "style", "values": {"size": 24}}}]}), &["S1", "S2", "track"]);
    assert_eq!(sizes(app), [22.0, 23.0]);
    // none has any: which is meant is asked as well
    ok(app, "subtitle", json!({"op": "clear", "track": "S1"}));
    ok(app, "subtitle", json!({"op": "clear", "track": "S2"}));
    bad.no(app, "subtitle", json!({"op": "style", "values": {"size": 24}}), &["S1", "S2", "track"]);
    // the window styles what it shows
    run_as(app, "person", "subtitle", json!({"op": "style", "values": {"size": 25}})).unwrap();
    assert_eq!(sizes(app), [25.0, 25.0]);
    bad.end()
}
// ------------------------------------------------------------------ S7
/// Every name is found in small letters, in capitals, and as it is, in every place that looks for names.
#[test]
fn s7_names_are_found_in_capitals() {
    let f = film("capitals");
    let app = &f.app;
    let mut bad = vec![];
    let names = [
        "stra\u{df}e", "\u{130}stanbul \u{131}l\u{131}k", "I\u{307}zmir", "\u{fb01}le \u{fb03}ne", "\u{149}amaak", "\u{3bf}\u{3b4}\u{3cc}\u{3c2} \u{3c3}\u{3ac}\u{3c2}", "\u{1fb3} \u{1ff7}", "\u{587}reka",
        "\u{1f0}oke", "i\u{307}\u{301}", "i\u{323}\u{307}", "\u{390}", "\u{1e9e}", "\u{1c6}ep \u{1c5}ep", "\u{13a0}\u{13a1}", "\u{10d0}\u{10d1}", "Ma\u{df} f\u{fc}r Ma\u{df}", "\u{fb13}",
    ];
    for (i, is) in names.iter().enumerate() {
        ok(app, "param_set", json!({"target": f.v, "values": {"name": is}}));
        ok(app, "grade_group", json!({"op": "add", "clips": [f.v], "name": format!("g{i} {is}")}));
        let m = app.project().media.values().find(|m| m.info.has_video()).unwrap().id;
        ok(app, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"notes": is}}));
        let d = f.dir.join(format!("d{i}"));
        put(&d, &format!("{is}.wav"), b"x");
        let mut forms: Vec<String> = [is.to_string(), is.to_uppercase(), is.to_lowercase()].into();
        forms.extend(forms.clone().iter().flat_map(|x| [x.to_uppercase(), x.to_lowercase(), pn_base::sys::nfc(x).into_owned()]).collect::<Vec<_>>());
        // as they are typed where the letter is not on the keys
        let typed = [("\u{130}stanbul \u{131}l\u{131}k", "istanbul ilik"), ("\u{130}stanbul \u{131}l\u{131}k", "ISTANBUL ILIK"), ("I\u{307}zmir", "izmir"), ("stra\u{df}e", "STRASSE"), ("\u{fb01}le \u{fb03}ne", "file FFINE")];
        forms.extend(typed.iter().filter(|x| x.0 == *is).map(|x| x.1.to_string()));
        forms.sort();
        forms.dedup();
        for asked in &forms {
            let mut no = |what: &str, e: String| bad.push(format!("{what}, {asked:?} for {is:?}: {}", e.chars().take(120).collect::<String>()));
            for sel in [format!("name:\"{asked}\""), format!("group:\"g{i} {asked}\"")] {
                if let Err(e) = run(app, "edit", json!({"op": "copy", "clips": [sel], "linked": false})) {
                    no(&sel, format!("{e:#}"))
                }
            }
            let o = ok(app, "media_get", json!({"text": format!("note:\"{asked}\"")}));
            if o["total"] != 1 {
                no("media_get", o.to_string())
            }
            let o = ok(app, "media_browse", json!({"op": "list", "path": d, "text": asked}));
            if !o["entries"].as_array().is_some_and(|l| l.len() == 1) {
                no("media_browse", o.to_string())
            }
        }
        ok(app, "grade_group", json!({"op": "remove", "clips": [f.v]}));
    }
    // what is another letter in both cases is another letter
    for (is, asked) in [("\u{fc}ber", "uber"), ("\u{fc}ber", "\u{f6}ber"), ("caf\u{e9}", "cafe"), ("\u{e7}a", "ca"), ("\u{e5}r", "ar"), ("\u{43b}", "\u{434}"), ("\u{e9}t\u{e9}", "\u{e8}t\u{e8}"), ("n\u{303}", "n\u{301}")] {
        ok(app, "param_set", json!({"target": f.v, "values": {"name": is}}));
        if run(app, "edit", json!({"op": "copy", "clips": [format!("name:{asked}")], "linked": false})).is_ok() {
            bad.push(format!("{asked:?} is found for {is:?}"))
        }
    }
    assert!(bad.is_empty(), "{}: {:#?}", bad.len(), &bad[..bad.len().min(30)]);
}
/// A name with words of the selector in it is named in quotes, whatever it has, and whoever writes it without is told how.
#[test]
fn s7_names_with_words_of_the_selector() {
    let f = film("words");
    let app = &f.app;
    let mut bad = Wrong::default();
    let found = |sel: &str| -> std::result::Result<bool, String> {
        run(app, "edit", json!({"op": "copy", "clips": [sel], "linked": false})).map_err(|e| format!("{e:#}"))?;
        let o = run(app, "edit", json!({"op": "delete", "clips": [sel], "linked": false, "dry_run": true})).map_err(|e| format!("{e:#}"))?;
        let t = o["diff"].to_string();
        Ok(t.split(|c: char| !(c.is_ascii_alphanumeric() || c == ':')).filter(|w| w.starts_with("clip:")).collect::<std::collections::BTreeSet<_>>() == [f.v.as_str()].into())
    };
    for (name, written) in [
        ("Zo\u{eb} & Tom and Jerry", "name:\"Zo\u{eb} & Tom and Jerry\""),
        ("to be or not to be", "name:\"to be or not to be\""),
        ("be not afraid", "name:\"be not afraid\""),
        ("Tom AND Jerry", "name:\"Tom AND Jerry\""),
        ("one and two and three", "name:\"one and two and three\""),
        ("take \"one\" and two", "name:'take \"one\" and two'"),
        ("Tom's and Ann's", "name:\"Tom's and Ann's\""),
        ("Tom's \"best\" and more", "name:\"Tom's \"\"best\"\" and more\""),
        ("odds and", "name:\"odds and\""),
        ("life or (death)", "name:\"life or (death)\""),
    ] {
        ok(app, "param_set", json!({"target": f.v, "values": {"name": name}}));
        match found(written) {
            Ok(true) => {}
            r => bad.0.push(format!("{written}: {r:?}")),
        }
        // without quotes it says how
        bad.no(app, "edit", json!({"op": "delete", "clips": [format!("name:{name}")]}), &[written]);
        bad.no(app, "select", json!({"clips": [format!("name:{name}")]}), &[written]);
    }
    // also where nothing is called so
    ok(app, "param_set", json!({"target": f.v, "values": {"name": "x"}}));
    for (sel, written) in [
        ("name:Tom and Jerry", "name:\"Tom and Jerry\""), ("video and name:Tom and Jerry", "name:\"Tom and Jerry\""), ("name:be not afraid", "name:\"be not afraid\""), ("name:odds and", "name:\"odds and\""),
        ("name:life or (death)", "name:\"life or (death)\""), ("group:war and peace", "group:\"war and peace\""), ("name:\"a\" and name:Tom and Jerry and video", "name:\"Tom and Jerry\""),
    ] {
        bad.no(app, "edit", json!({"op": "delete", "clips": [sel]}), &[written]);
    }
    // a selector that is none has nothing to do with a name, nor one that stands in quotes
    for sel in ["video and Jerry", "name:\"a\" and Jerry", "Jerry and name:x"] {
        match run(app, "edit", json!({"op": "delete", "clips": [sel]})) {
            Err(e) if format!("{e:#}").contains("unknown selector 'Jerry'") && !format!("{e:#}").contains("in quotes") => {}
            r => bad.0.push(format!("{sel}: {:?}", r.map_err(|e| format!("{e:#}")))),
        }
    }
    // it could be two selectors, and it is the name of a clip: what is meant is asked, never guessed
    ok(app, "param_set", json!({"target": f.v, "values": {"name": "black and video"}}));
    ok(app, "param_set", json!({"target": f.solid, "values": {"name": "Nothing or all"}}));
    for (sel, ways) in [
        ("name:black and video", ["name:\"black and video\"", "name:\"black\" and video"]),
        ("name:Nothing or all", ["name:\"Nothing or all\"", "name:\"Nothing\" or all"]),
        ("name:nothing OR all", ["name:\"nothing OR all\"", "name:\"nothing\" OR all"]),
        ("track:V1 and name:black and video", ["name:\"black and video\"", "name:\"black\" and video"]),
    ] {
        bad.no(app, "edit", json!({"op": "delete", "clips": [sel]}), &[ways[0], ways[1], "two ways"]);
        for w in ways {
            if let Err(e) = run(app, "edit", json!({"op": "copy", "clips": [w], "linked": false})) {
                bad.0.push(format!("{w}: {e:#}"))
            }
        }
    }
    bad.check(found("name:\"black and video\"") == Ok(true), "name:\"black and video\"");
    // where no clip is called so, two selectors are two selectors
    ok(app, "param_set", json!({"target": f.v, "values": {"name": "black"}}));
    bad.check(found("name:black and video") == Ok(true), "name:black and video");
    bad.check(found("video and name:black and not track:V2") == Ok(true), "video and name:black and not track:V2");
    // tracks and groups have names too
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"name": "Tom and Jerry"}}));
    ok(app, "grade_group", json!({"op": "add", "clips": [f.v], "name": "war and peace"}));
    for (sel, written) in [("track:Tom and Jerry", "track:\"Tom and Jerry\""), ("group:war and peace", "group:\"war and peace\"")] {
        bad.check(found(written) == Ok(true), written);
        bad.no(app, "edit", json!({"op": "delete", "clips": [sel]}), &[written]);
    }
    // and they can be read in two ways as well
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"name": "Tom and video"}}));
    ok(app, "track", json!({"op": "set", "track": "V2", "values": {"name": "Tom"}}));
    ok(app, "grade_group", json!({"op": "add", "clips": [f.v], "name": "war and video"}));
    ok(app, "grade_group", json!({"op": "add", "clips": [f.solid], "name": "war"}));
    for k in ["track:Tom", "group:war"] {
        let (key, n) = k.split_once(':').unwrap();
        let (name, joined) = (format!("{key}:\"{n} and video\""), format!("{key}:\"{n}\" and video"));
        bad.no(app, "edit", json!({"op": "delete", "clips": [format!("{k} and video")]}), &["two ways", &name, &joined]);
        bad.check(found(&name) == Ok(true), &name);
        bad.check(found(&joined) == Ok(false), &joined);
    }
    // what has its quotes is read in one way, also when something is called like the whole of it
    ok(app, "param_set", json!({"target": f.v, "values": {"name": "\"one\" and video"}}));
    ok(app, "param_set", json!({"target": f.solid, "values": {"name": "one"}}));
    bad.check(found("name:\"one\" and track:V1").is_ok(), "name:\"one\" and track:V1");
    bad.check(found("name:\"one\" and video").is_ok(), "name:\"one\" and video");
    bad.check(found("name:'\"one\" and video'") == Ok(true), "name:'\"one\" and video'");
    // a quote in a quoted name is written twice; what is open or empty is not a name
    for (sel, w) in [("name:\"black", "not closed"), ("name:\"\"", "names nothing"), ("name:\"a\"b", "right behind a closed quote"), ("name:\"a\" b", "behind a closed quote"), ("name:\"\"\"", "not closed"), ("name:''", "names nothing")] {
        bad.no(app, "edit", json!({"op": "delete", "clips": [sel]}), &[w]);
    }
    bad.end()
}
