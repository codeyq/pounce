//! Gate V-6, run 6 (target/scratch/review6-agent/agent-use-6.md): N5, N7 and the list of N11.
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
    let d = std::env::temp_dir().join(format!("pn-use6-{n}-{}", std::process::id()));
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
// ------------------------------------------------------------------ N5
struct Lfsr(u64);
impl Lfsr {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, l: &'a [T]) -> &'a T {
        &l[self.below(l.len())]
    }
}
fn selected(app: &App, s: &str) -> std::result::Result<Vec<String>, String> {
    let (j, rev) = (run(app, "edit", json!({"op": "copy", "clips": [s], "linked": false})), app.engine.doc.revision());
    assert_eq!(rev, app.engine.doc.revision());
    j.map_err(|e| format!("{e:#}"))?;
    // which they are: what a rehearsal of a rename would touch
    let o = run(app, "edit", json!({"op": "delete", "clips": [s], "linked": false, "dry_run": true})).map_err(|e| format!("{e:#}"))?;
    let t = o["diff"].to_string();
    let mut v: Vec<String> = t.split(|c: char| !(c.is_ascii_alphanumeric() || c == ':')).filter(|w| w.starts_with("clip:")).map(str::to_string).collect();
    v.sort();
    v.dedup();
    Ok(v)
}
/// An empty half of an operator, wherever it stands, is refused with the place.
#[test]
fn n5_an_empty_half_is_refused() {
    let f = film("half");
    ok(&f.app, "param_set", json!({"target": f.solid, "values": {"name": "rock and roll"}}));
    let mut bad = Wrong::default();
    for (s, w) in [
        ("track:V1 and ", "'and'"), ("track:V1 and", "'and'"), ("all and ", "'and'"), (" and track:V1", "'and'"), ("and track:V1", "'and'"), ("name:still and ", "'and'"), ("name:still and", "'and'"),
        ("track:V1 and  and video", "'and'"), ("track:V1 and and video", "'and'"), ("track:V1 or ", "'or'"), ("track:V1 or", "'or'"), ("or track:V1", "'or'"), ("video or or audio", "'or'"), ("video or and audio", "'or'"),
        ("video and or audio", "'and'"), ("track:V1 and not ", "'not'"), ("track:V1 and not", "'not'"), ("not", "'not'"), ("not ", "'not'"), ("not and video", "'not'"), ("not not video", "'not'"), ("video and not or audio", "'not'"),
        ("track:V1 and\u{3000}", "'and'"), ("track:V1 and \u{200b}", "'and'"), ("track:V1\tand\t", "'and'"), ("track:V1 and\n", "'and'"), ("track:V1 AND ", "'AND'"), ("track:V1 And", "'And'"), ("video OR", "'OR'"), ("NOT", "'NOT'"),
        ("track:V1 and \"\"", "\"\""), ("track:V1 and ''", "''"), ("name:still and \"", "\""), ("name:\"still", "\""), ("name:\"still and video", "\""), ("name:'still and video", "'"), ("name:\"still\" x", "\""), ("name:\"still\"and video", "\""),
        // (what matches nothing is everything behind 'not')
        ("video and not name:\"still\" x", "behind a closed quote"), ("not name:'still' video", "behind a closed quote"), ("not \"still\" video", "behind a closed quote"), ("not (video", "("),
        ("(track:V1 and )", ")"), ("(track:V1 and) video", ")"), ("()", "()"), ("(track:V1)", "("), ("track:V1 and (video or )", "("), ("track:V1,", "V1,"), ("track:V1,,track:V2", "V1,,"), (",track:V1", ","), ("video,", "video,"), ("all,", "all,"),
        ("all # and", "all # and"), ("all -- video", "all --"), ("all /* x */", "all /*"), ("all;", "all;"), ("track:V1 & video", "&"), ("track:V1 && ", "&&"), ("video | audio", "|"), ("video + audio", "+"), ("! video", "!"), ("-video", "-video"),
        ("clip:1 and ", "'and'"), ("name:still or name:", "name:"), ("name:still and name: and video", "name:"),
    ] {
        bad.no(&f.app, "grade", json!({"op": "reset", "clips": [s]}), &[w]);
        bad.no(&f.app, "edit", json!({"op": "delete", "clips": [s]}), &[w]);
        bad.no(&f.app, "edit", json!({"op": "delete", "clips": ["video", s]}), &[w]);
        bad.no(&f.app, "param_set", json!({"targets": [s], "values": {"enabled": false}}), &[]);
    }
    for l in [json!(["video", ""]), json!(["", "video"]), json!(["video", " and "]), json!(["video", "\u{3000}"]), json!("video and "), json!(["video", null])] {
        bad.no(&f.app, "edit", json!({"op": "delete", "clips": l}), &[]);
    }
    // what is in quotes is text, and operators in any case are operators
    for (s, n) in [("name:\"rock and roll\"", 1), ("name:'rock and roll'", 1), ("video and name:\"rock and roll\"", 1), ("track:V1 OR track:V2", 2), ("video And not track:V1", 2), ("\tvideo \u{3000} and\n not  track:V1 ", 2), ("not video", 2)] {
        match selected(&f.app, s) {
            Ok(v) if v.len() == n => {}
            r => bad.0.push(format!("{s:?}: {r:?}, not {n}")),
        }
    }
    bad.end()
}
/// What is accepted means something: selectors made at random, against a reading of their own. Words between operators are one selector; every operator
/// has both of its halves, `not` the one behind it; nothing else is accepted.
#[test]
fn n5_every_accepted_selector_means_what_it_says() {
    let f = film("grammar");
    let terms = ["all", "video", "audio", "track:V1", "track:V2", "name:still", "name:\"still.png\"", "kind:title", "disabled", "ungraded", "first", "name:'tone'"];
    // of each alone (first is of what is left of the others: at the end)
    let alone: std::collections::HashMap<&str, Vec<String>> = terms.iter().map(|t| (*t, selected(&f.app, t).unwrap_or_default())).collect();
    let all = alone["all"].clone();
    let junk = ["(", ")", "()", ",", ";", "#", "&", "|", "\"", "'", "\"\"", "and:", "x", "name:", "-"];
    let gaps = [" ", "  ", "\t", " \u{3000}", "\n", " \u{200b} "];
    let mut r = Lfsr(0x9e37_79b9_7f4a_7c15);
    let (mut good, mut refused, mut bad) = (0, 0, vec![]);
    for _ in 0..6000 {
        let n = 1 + r.below(7);
        let mut words: Vec<&str> = vec![];
        for i in 0..n {
            words.push(match r.below(20) {
                0..8 if i % 2 == 0 => r.pick(&terms),
                0..14 if i % 2 == 1 => r.pick(&["and", "or", "AND", "Or"]),
                8..11 => r.pick(&["not", "NOT", "and", "or"]),
                11 => r.pick(&junk),
                12 => r.pick(&["", "\u{200b}"]),
                _ => r.pick(&terms),
            });
        }
        // the text
        let mut s = String::new();
        for (i, w) in words.iter().enumerate() {
            if i > 0 {
                s.push_str(r.pick(&gaps))
            }
            s.push_str(w)
        }
        if r.below(4) == 0 {
            s.push_str(r.pick(&gaps))
        }
        // its meaning, read word by word
        let w: Vec<&str> = words.iter().copied().filter(|w| !w.is_empty() && *w != "\u{200b}").collect();
        // (text behind a name is part of the name)
        if w.windows(2).any(|x| x[0].starts_with("name:") && !matches!(x[1].to_lowercase().as_str(), "and" | "or")) {
            continue;
        }
        let meaning = (|| -> Option<Vec<String>> {
            let mut out: Vec<String> = vec![];
            for alt in w.split(|x| x.eq_ignore_ascii_case("or")) {
                let mut set = all.clone();
                let mut items: Vec<(bool, &str)> = vec![];
                for item in alt.split(|x| x.eq_ignore_ascii_case("and")) {
                    let (not, t) = match item {
                        [t] => (false, *t),
                        [n, t] if n.eq_ignore_ascii_case("not") => (true, *t),
                        _ => return None,
                    };
                    items.push((not, t));
                }
                items.sort_by_key(|x| x.1 == "first");
                for (not, t) in items {
                    let own = alone.get(t)?;
                    let own = if t == "first" { set.iter().filter(|c| own.contains(c) || set.len() == 1).cloned().collect() } else { own.clone() };
                    set.retain(|c| own.contains(c) != not);
                }
                out.extend(set);
            }
            out.sort();
            out.dedup();
            Some(out)
        })();
        // ('first' of a part is another clip than 'first' of all)
        let vague = w.contains(&"first");
        match (meaning, selected(&f.app, &s)) {
            (Some(m), Ok(v)) if m == v || vague => good += 1,
            (Some(m), Err(e)) if m.is_empty() && (e.contains("fits none") || e.contains("matched no clips")) || vague && e.contains("fits none") => good += 1,
            (None, Err(_)) => refused += 1,
            (m, v) => bad.push(format!("{s:?}: means {m:?}, is {v:?}")),
        }
    }
    assert!(bad.is_empty() && good > 400 && refused > 1500, "{good} {refused} {}: {:#?}", bad.len(), &bad[..bad.len().min(20)]);
}
// ------------------------------------------------------------------ N7
/// What is taken has an effect, or it is said what it waits for.
#[test]
fn n7_what_does_nothing_is_not_done_silently() {
    let f = film("nothing");
    let mut bad = Wrong::default();
    for t in ["track:V1", "track:S1"] {
        for k in ["reverb", "compressor", "noise_reduction"] {
            bad.no(&f.app, "fx", json!({"op": "add", "target": t, "type": k, "domain": "audio"}), &["sound", "A1"]);
        }
    }
    // a track of pictures has effects of its own (b_fx), one of captions has none
    bad.no(&f.app, "fx", json!({"op": "add", "target": "track:S1", "type": "gaussian_blur"}), &["S1 is a track of subtitles"]);
    let own = ok(&f.app, "fx", json!({"op": "add", "target": "track:A1", "type": "reverb"}))["fx"][0].clone();
    for op in ["move", "copy"] {
        bad.no(&f.app, "fx", json!({"op": op, "fx": own, "target": "track:V1"}), &["sound"]);
    }
    for (k, v) in [("duck_on", json!(true)), ("duck_amount", json!(20)), ("duck_source", json!("A1")), ("duck_threshold", json!(-30)), ("duck_attack", json!(10)), ("duck_release", json!(100))] {
        bad.no(&f.app, "param_set", json!({"target": "master", "values": {k: v}}), &[k, "main output"]);
        bad.no(&f.app, "keyframe", json!({"op": "add", "target": "master", "param": k, "at": 1, "value": v}), &[k]);
    }
    if run(&f.app, "param_get", json!({"target": "master", "all": true})).unwrap().to_string().contains("duck_") {
        bad.0.push("the main output offers ducking".into());
    }
    // what is off: taken, and what it waits for is said; not when it is switched on with it
    let mut said = |t: &str, v: Value, words: &[&str]| {
        let o = run(&f.app, "param_set", json!({"target": t, "values": v, "dry_run": true})).map_or_else(|e| json!(format!("{e:#}")), |o| o["warnings"].clone());
        let o = if o.is_null() { String::new() } else { o.to_string() };
        match words {
            [] if !o.is_empty() => bad.0.push(format!("{t} {v}: {o}")),
            _ => bad.0.extend(words.iter().filter(|w| !o.contains(**w)).map(|w| format!("{t} {v}: no '{w}' in '{o}'"))),
        }
    };
    for t in ["track:A1", "master"] {
        said(t, json!({"comp_threshold": -30}), &["comp_threshold", "comp_on"]);
        said(t, json!({"eq1_gain": 3}), &["eq1_gain", "eq_on"]);
        said(t, json!({"eq3_freq": 900}), &["eq_on"]);
        said(t, json!({"gate_range": 10}), &["gate_on"]);
        said(t, json!({"lim_ceiling": -3}), &["lim_on"]);
        said(t, json!({"comp_on": true, "comp_threshold": -30}), &[]);
        said(t, json!({"eq_on": true, "eq3_freq": 900}), &[]);
        said(t, json!({"eq_on": true}), &[]);
        said(t, json!({"volume": -3, "pan": 10}), &[]);
        // what it has already is no change
        said(t, json!({"comp_threshold": -18}), &[]);
    }
    said("track:A1", json!({"duck_amount": 20}), &["duck_on"]);
    said("track:A1", json!({"eq_on": true, "eq1_type": "off", "eq1_gain": 3}), &["eq1_type"]);
    said("track:A1", json!({"eq_on": true, "eq1_type": "low_cut", "eq1_gain": 3}), &["eq1_gain", "low_cut"]);
    let node = format!("node:{}/1", &f.v[5..]);
    said(&node, json!({"qual_lum": [0.2, 0.8, 0.1, 0.1]}), &["qual_on"]);
    said(&node, json!({"qual_on": true, "qual_lum": [0.2, 0.8, 0.1, 0.1]}), &[]);
    let title = format!("title:{}", &f.title[5..]);
    // (the basic title has one)
    ok(&f.app, "param_set", json!({"target": title, "values": {"shadow": false}}));
    said(&title, json!({"shadow_blur": 4}), &["shadow"]);
    said(&title, json!({"box_radius": 4}), &["box"]);
    said(&title, json!({"line_width": 2}), &["line"]);
    said(&title, json!({"box": true, "box_radius": 4}), &[]);
    // and by keys, which have no value before
    let o = run(&f.app, "keyframe", json!({"op": "add", "target": "track:A1", "param": "comp_threshold", "at": 1, "value": -30, "dry_run": true})).unwrap();
    if !o["warnings"].to_string().contains("comp_on") {
        bad.0.push(format!("a key of a compressor that is off: {o}"))
    }
    bad.end()
}
// ------------------------------------------------------------------ N11
/// Pictures that are hidden by a solo, or off, are in the check, as sounds are.
#[test]
fn n11_hidden_pictures_are_in_the_check() {
    let f = film("hidden");
    let check = || ok(&f.app, "render", json!({"op": "check"}))["findings"].clone();
    let none = check();
    assert!(!none.to_string().contains("V2"), "{none}");
    ok(&f.app, "track", json!({"op": "set", "track": "V1", "values": {"solo": true}}));
    let c = check();
    assert!(c.to_string().contains("solo") && c.to_string().contains("V2") && c.to_string().contains("V3"), "{c}");
    ok(&f.app, "track", json!({"op": "set", "track": "V1", "values": {"solo": false}}));
    ok(&f.app, "track", json!({"op": "set", "track": "V2", "values": {"hidden": true}}));
    let c = check();
    assert!(c.to_string().contains("V2") && c.to_string().contains("hidden") && !c.to_string().contains("V3"), "{c}");
    // a render of sound alone shows none of them
    ok(&f.app, "render", json!({"op": "set", "job": "job:0", "values": {"kind": "audio_only", "audio": "pcm24"}}));
    assert!(!check().to_string().contains("hidden"), "{}", check());
}
/// What makes a nested timeline invisible, or another shape, is said to whom it is shown.
#[test]
fn n11_who_shows_a_timeline_that_cannot_be_seen() {
    let f = film("shown");
    let doc = f.app.project().active_sequence;
    let inner = ok(&f.app, "timeline", json!({"op": "create", "name": "Inner", "rate": "25", "size": [64, 64]}))["timeline"].clone();
    let c = ok(&f.app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}}))["video"][0].clone();
    let d = ok(&f.app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 4}}))["video"][0].clone();
    ok(&f.app, "timeline", json!({"op": "activate", "timeline": format!("timeline:{doc}")}));
    let shows = ok(&f.app, "place", json!({"source": {"kind": "compound", "timeline": inner}, "mode": "overwrite", "at": 20, "track": "V1"}))["video"][0].clone();
    let mut bad = vec![];
    // one of two: a part is empty, and it is said
    for v in [json!({"opacity": 0}), json!({"position": [9999, 0]}), json!({"zoom": [0, 0]}), json!({"crop": [64, 0, 0, 0]})] {
        let o = ok(&f.app, "param_set", json!({"target": c, "timeline": inner, "values": v, "dry_run": true}));
        let s = &o["shown_in"][0];
        if s["clip"] != shows || s["empty_f"] != 100 || s["of_f"] != 200 {
            bad.push(format!("{v}: {o}"))
        }
        // all of it: refused, unless it is meant
        let all = json!({"targets": [c, d], "timeline": inner, "values": v, "dry_run": true});
        match run(&f.app, "param_set", all.clone()) {
            Err(e) if format!("{e:#}").contains("would leave nothing") => {}
            r => bad.push(format!("{all}: {r:?}")),
        }
        if let Err(e) = run(&f.app, "batch", json!({"ops": [{"tool": "param_set", "args": all}], "force": true})) {
            bad.push(format!("force: {e:#}"))
        }
    }
    // what can still be seen is no gap: moved, small, faint, with keys
    for v in [json!({"opacity": 1}), json!({"position": [40, 0]}), json!({"zoom": [0.2, 0.2]}), json!({"rotation": 90}), json!({"opacity": {"keys": [{"t": 0, "v": 0}, {"t": 2, "v": 100}]}}), json!({"crop": [10, 10, 10, 10]})] {
        let o = ok(&f.app, "param_set", json!({"targets": [c, d], "timeline": inner, "values": v, "dry_run": true}));
        if !o["shown_in"].is_null() {
            bad.push(format!("{v}: {o}"))
        }
    }
    // another size or rate: whoever shows it
    for v in [json!({"timeline_size": [128, 32]}), json!({"timeline_rate": "50"})] {
        ok(&f.app, "timeline", json!({"op": "activate", "timeline": inner}));
        let o = ok(&f.app, "project_settings", json!({"op": "set", "values": v, "dry_run": true}));
        if o["shown_in"][0]["clip"] != shows || !o["warnings"].to_string().contains(shows.as_str().unwrap()) {
            bad.push(format!("{v}: {o}"))
        }
        ok(&f.app, "timeline", json!({"op": "activate", "timeline": format!("timeline:{doc}")}));
        let o = ok(&f.app, "project_settings", json!({"op": "set", "values": v, "dry_run": true}));
        if !o["shown_in"].is_null() {
            bad.push(format!("of the timeline that nobody shows: {o}"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The pitch of a picture is its tilt: a key of it is none of a sound.
#[test]
fn n11_pitch_is_written_once() {
    let f = film("pitch");
    let of = |c: &str| f.app.project().sequences.values().find_map(|s| s.clip(c[5..].parse().unwrap()).cloned()).unwrap();
    let keys = |c: &str| { let c = of(c); (c.video.keys("pitch").map_or(0, |k| k.len()), c.audio.keys("pitch").map_or(0, |k| k.len())) };
    ok(&f.app, "keyframe", json!({"op": "add", "target": f.v, "param": "pitch", "at": 1, "value": 10}));
    ok(&f.app, "keyframe", json!({"op": "edit", "edits": [{"target": f.v, "param": "pitch", "at": 2, "add": true, "v": 20}]}));
    assert_eq!(keys(&f.v), (2, 0));
    ok(&f.app, "param_set", json!({"target": f.v, "values": {"pitch": 5}, "at": 1}));
    ok(&f.app, "keyframe", json!({"op": "move", "target": f.v, "param": "pitch", "at": 2, "to": 3}));
    ok(&f.app, "keyframe", json!({"op": "ease", "target": f.v, "param": "pitch", "at": 1, "interp": "bezier"}));
    ok(&f.app, "keyframe", json!({"op": "remove", "target": f.v, "param": "pitch", "at": 3}));
    assert_eq!(keys(&f.v), (1, 0));
    let o = ok(&f.app, "keyframe", json!({"op": "list", "target": f.v, "param": "pitch"}));
    assert_eq!(o["value"]["keys"].as_array().map(Vec::len), Some(1), "{o}");
    ok(&f.app, "keyframe", json!({"op": "clear", "target": f.v, "param": "pitch", "at": 1}));
    let c = of(&f.v);
    assert!(keys(&f.v) == (0, 0) && c.audio.iter().next().is_none(), "{:?}", c.audio.iter().map(|p| p.id.to_string()).collect::<Vec<_>>());
    // of a sound it is the height
    ok(&f.app, "keyframe", json!({"op": "add", "target": f.s, "param": "pitch", "at": 1, "value": 3}));
    assert_eq!(keys(&f.s), (0, 1));
}
/// The state before the first edit of an agent stays among the backups, however often is saved.
#[test]
fn n11_the_state_before_the_agent_is_kept() {
    let f = film("before");
    let (a, b) = (f.dir.join("a.pounce"), f.dir.join("b.pounce"));
    run_as(&f.app, "person", "project", json!({"op": "save_as", "path": a})).unwrap();
    f.app.engine.doc.unlock();
    let one = App::new(Engine::new());
    let person = |tool: &str, v: Value| run_as(&one, "person", tool, v).unwrap();
    person("project", json!({"op": "open", "path": a, "discard": true}));
    let names = |p: &Path| -> Vec<String> { pn_model::serialize::load_project(p).unwrap().active().map_or(vec![], |s| s.markers.iter().map(|m| m.name.clone()).collect()) };
    // a person, unsaved at the end
    person("marker", json!({"op": "add", "at": 1, "name": "person"}));
    person("project", json!({"op": "save"}));
    person("marker", json!({"op": "add", "at": 2, "name": "unsaved"}));
    for i in 0..40 {
        ok(&one, "marker", json!({"op": "add", "at": 3, "name": format!("agent {i}")}));
        ok(&one, "project", json!({"op": "save"}));
    }
    let find = |app: &App| -> Vec<(String, Vec<String>)> {
        ok(app, "project", json!({"op": "versions"}))["versions"].as_array().unwrap().iter().map(|v| (v["id"].as_str().unwrap().to_string(), names(Path::new(v["path"].as_str().unwrap())))).collect()
    };
    let v = find(&one);
    let mine: Vec<_> = v.iter().filter(|x| x.1 == ["person", "unsaved"]).collect();
    let backups = |v: &[(String, Vec<String>)]| v.iter().filter(|x| x.0.starts_with("backup:")).count();
    assert!(mine.len() == 1 && backups(&v) <= 5 + 7 + 12 + 3, "{v:#?}");
    // and what the person saved last
    let saved = |v: &[(String, Vec<String>)]| v.iter().any(|x| x.0 == "backup:person" && x.1 == ["person"]);
    assert!(saved(&v), "{v:#?}");
    // it can be opened and brought back like the others
    ok(&one, "project", json!({"op": "restore", "path": mine[0].0}));
    assert_eq!(one.project().active().unwrap().markers.len(), 2);
    ok(&one, "project", json!({"op": "save"}));
    // another session: its own beginning; the one before stays too, until a person saves
    let app = App::new(Engine::new());
    one.engine.doc.unlock();
    ok(&app, "project", json!({"op": "open", "path": a, "discard": true}));
    ok(&app, "marker", json!({"op": "add", "at": 4, "name": "second"}));
    ok(&app, "project", json!({"op": "save"}));
    let v = find(&app);
    assert!(v.iter().filter(|x| x.1 == ["person", "unsaved"]).count() >= 1, "{v:#?}");
    for i in 0..9 {
        ok(&app, "marker", json!({"op": "add", "at": 5, "name": format!("more {i}")}));
        ok(&app, "project", json!({"op": "save"}));
    }
    let v = find(&app);
    assert!(backups(&v) <= 5 + 7 + 12 + 3 && v.iter().any(|x| x.1 == ["person", "unsaved"]) && saved(&v), "{v:#?}");
    // of a third one too (R4: the person's film was in no version any more)
    let third = App::new(Engine::new());
    app.engine.doc.unlock();
    ok(&third, "project", json!({"op": "open", "path": a, "discard": true}));
    for i in 0..30 {
        ok(&third, "marker", json!({"op": "add", "at": 6, "name": format!("third {i}")}));
        ok(&third, "project", json!({"op": "save"}));
    }
    let v = find(&third);
    assert!(v.iter().any(|x| x.0 == "backup:before-agents" && x.1 == ["person", "unsaved"]) && saved(&v) && backups(&v) <= 5 + 7 + 12 + 3, "{v:#?}");
    // ten saves of nothing
    for _ in 0..10 {
        ok(&third, "project", json!({"op": "save"}));
    }
    assert_eq!(find(&third), v);
    ok(&third, "project", json!({"op": "restore", "path": "backup:person"}));
    assert_eq!(third.project().active().unwrap().markers.len(), 1);
    // what only a person edits keeps nothing besides
    let app = App::new(Engine::new());
    run_as(&app, "person", "project", json!({"op": "new", "name": "b", "path": b, "discard": true})).unwrap();
    run_as(&app, "person", "timeline", json!({"op": "create", "name": "t", "rate": "25"})).unwrap();
    for _ in 0..3 {
        run_as(&app, "person", "marker", json!({"op": "add", "at": 1})).unwrap();
        run_as(&app, "person", "project", json!({"op": "save"})).unwrap();
    }
    assert!(find(&app).iter().all(|x| x.0.trim_start_matches("backup:").parse::<u64>().is_ok() || x.0.starts_with("kept:")), "{:?}", find(&app));
}
/// A save that fails turns nothing out of the backups, and one that a process that died had not turned yet is not lost for the state before the agent.
#[test]
fn n11_keeping_it_loses_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let f = film("loses");
    let dir = f.dir.join("work");
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.pounce");
    run_as(&f.app, "person", "project", json!({"op": "save_as", "path": a})).unwrap();
    f.app.engine.doc.unlock();
    let saves = pn_model::serialize::saves_of(&a);
    let inside = || -> std::collections::BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(&saves).map(|d| d.map(|e| e.unwrap()).map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect()).unwrap_or_default()
    };
    for round in 0..2 {
        let earlier = inside().remove("before-agent.pounce");
        assert_eq!(earlier.is_some(), round == 1);
        let app = App::new(Engine::new());
        run_as(&app, "person", "project", json!({"op": "open", "path": a, "discard": true})).unwrap();
        for i in 0..7 {
            run_as(&app, "person", "marker", json!({"op": "add", "at": 1, "name": format!("person {round} {i}")})).unwrap();
            run_as(&app, "person", "project", json!({"op": "save"})).unwrap();
        }
        ok(&app, "marker", json!({"op": "add", "at": 3, "name": format!("agent {round}")}));
        let before = inside();
        assert!(before.keys().filter(|k| ["1", "2", "3", "4", "5"].contains(&k.trim_end_matches(".pounce"))).count() == 5, "{:?}", before.keys());
        // the folder takes no new file
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = run(&app, "project", json!({"op": "save"}));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(r.is_err(), "{r:?}");
        // (who was about to save is written down before)
        let states = |m: std::collections::BTreeMap<String, Vec<u8>>| m.into_iter().filter(|x| x.0.ends_with(".pounce")).collect::<Vec<_>>();
        assert!(states(inside()) == states(before.clone()), "a save that failed changed the backups: {:?}, {:?}", before.keys(), inside().keys());
        // a copy of a process that died before it was turned
        let dead = b"what a process that died had replaced".to_vec();
        std::fs::write(saves.join("replaced"), &dead).unwrap();
        ok(&app, "project", json!({"op": "save"}));
        let now = inside();
        assert!(now.values().any(|b| *b == dead), "round {round}: {:?}", now.keys());
        assert!(now.keys().any(|k| k == "before-agent.pounce") && !now.contains_key("replaced"), "round {round}: {:?}", now.keys());
        // the one of the earlier session is another now: a person saved since
        if let Some(e) = earlier {
            assert!(now["before-agent.pounce"] != e, "{:?}", now.keys());
        }
        app.engine.doc.unlock();
    }
}
/// A letter with an accent is one, however it is written, in every name that is compared.
#[test]
fn n11_composed_and_decomposed_names_are_the_same() {
    let f = film("accent");
    let (nfc, nfd) = ("caf\u{e9} \u{304c} \u{ac00}", "cafe\u{301} \u{304b}\u{3099} \u{1100}\u{1161}");
    let mut bad = vec![];
    for (i, (is, asked)) in [(nfc, nfd), (nfd, nfc)].into_iter().enumerate() {
        let n = |k: &str| format!("{k}{i} {is}");
        let q = |k: &str| format!("{k}{i} {asked}");
        let app = &f.app;
        let mut done = |what: &str, r: Result<Value>| if let Err(e) = r { bad.push(format!("{what} ({}): {e:#}", if is == nfc { "asked decomposed" } else { "asked composed" })) };
        // (made by a person, so that names are what they are)
        let tl = ok(app, "timeline", json!({"op": "create", "name": n("timeline"), "rate": "25"}));
        ok(app, "timeline", json!({"op": "activate", "timeline": "one"}));
        ok(app, "marker", json!({"op": "add", "at": 1, "name": n("marker")}));
        ok(app, "param_set", json!({"target": f.v, "values": {"name": n("clip")}}));
        ok(app, "track", json!({"op": "set", "track": "V2", "values": {"name": n("track")}}));
        ok(app, "media_set", json!({"op": "bin_create", "name": n("bin")}));
        let m = app.project().media.values().find(|m| m.info.has_video()).unwrap().id;
        ok(app, "media_set", json!({"op": "set", "ids": [format!("media:{m}")], "values": {"name": n("media"), "keywords": [n("key")], "notes": n("note")}}));
        ok(app, "grade_group", json!({"op": "add", "clips": [f.v], "name": n("group")}));
        done("timeline", run(app, "timeline_get", json!({"timeline": q("timeline")})));
        done("marker", run(app, "marker", json!({"op": "add", "at": format!("marker:{}", q("marker")), "name": "x"})));
        done("name:", run(app, "edit", json!({"op": "copy", "clips": [format!("name:{}", q("clip"))]})));
        done("track", run(app, "timeline_get", json!({"tracks": [q("track")]})));
        done("track:", run(app, "edit", json!({"op": "copy", "clips": [format!("track:{}", q("track"))]})));
        done("group:", run(app, "edit", json!({"op": "copy", "clips": [format!("group:{}", q("group"))]})));
        done("bin", run(app, "media_get", json!({"bin": q("bin")})));
        done("media", run(app, "place", json!({"source": {"media": q("media"), "duration": 1}, "mode": "overwrite", "at": 30, "dry_run": true})));
        for text in [q("media"), format!("\"{}\"", q("note")), format!("key:\"{}\"", q("key")), format!("note:\"{}\"", q("note"))] {
            let o = ok(app, "media_get", json!({"text": text}));
            done(&format!("media_get {text}"), if o["total"] == 1 { Ok(o) } else { Err(anyhow!("{}", o["total"])) });
        }
        // and two of one name are two of one name
        ok(app, "timeline", json!({"op": "create", "name": q("timeline"), "rate": "25"}));
        ok(app, "timeline", json!({"op": "activate", "timeline": "one"}));
        match run(app, "timeline_get", json!({"timeline": q("timeline")})) {
            Err(e) if format!("{e:#}").contains("2 timelines") => {}
            r => bad.push(format!("two timelines of one name: {r:?}")),
        }
        let _ = tl;
        for s in app.project().sequences.values().filter(|s| s.name != "one") {
            ok(app, "timeline", json!({"op": "delete", "timeline": format!("timeline:{}", s.id)}));
        }
        ok(app, "media_set", json!({"op": "bin_remove", "bin": n("bin")}));
        for m in &app.project().active().unwrap().markers {
            ok(app, "marker", json!({"op": "remove", "id": format!("marker:{}", m.id)}));
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
}
