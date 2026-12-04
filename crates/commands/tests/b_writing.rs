//! Spelling, fonts (title-font-tools) and Lottie animations as clips (title-lottie) through commands.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: usize = 200;
const H: usize = 200;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Rig {
    fn new(name: &str) -> Rig {
        assert!(std::env::var("POUNCE_HOME").is_ok_and(|h| !h.is_empty()), "never the real library");
        let dir = std::env::temp_dir().join(format!("pn-writing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { id: 40, name: "T".into(), width: W as u32, height: H as u32, rate: FrameRate::new(30, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() }), Arc::new(Track { id: 6, ..Default::default() })], ..Default::default() });
        Rig { app: App::new(Engine::with(Document::new(p))), dir }
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    fn p(&self) -> ProjectRef {
        self.app.engine.doc.snapshot()
    }
    fn seq(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    fn title(&self, text: &str, at: f64) -> String {
        self.ok("title", json!({"op": "add", "text": text, "at": at, "dur": 1}))["clip"].as_str().unwrap().into()
    }
    fn words(&self, o: &Value) -> Vec<String> {
        o["issues"].as_array().unwrap().iter().map(|i| i["word"].as_str().unwrap().to_string()).collect()
    }
    fn picture(&self, t: f64) -> Vec<[f32; 4]> {
        let o = pn_render::RenderOpts { exact: true, transparent: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
        // the colour of what is there, however much of it is there
        self.app.engine.render_frame(&self.seq(), Time::from_secs(t), &o).unwrap().px.iter().map(|c| if c[3] > 0.0 { [c[0] / c[3], c[1] / c[3], c[2] / c[3], c[3]] } else { *c }).collect()
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ------------------------------------------------------------------ spelling
/// Misspelled words of titles, subtitles, compositions and animations are flagged, where they stand, with what might be meant; what is no misspelling is not.
#[test]
fn misspelled_words_are_flagged() {
    let r = Rig::new("spelling");
    let a = r.title("The quick brwon fox\njumps ovre the dog", 0.0);
    let b = r.title("All is well in {scene} at https://exmaple.com by @jonh #hashtga NASA QXZV 3rd 2026", 2.0);
    let c = r.title("你好，世界 こんにちは", 4.0);
    let o = r.ok("qc", json!({"op": "spelling", "languages": ["en"]}));
    assert_eq!((r.words(&o), &o["pass"], &o["texts"]), (vec!["brwon".to_string(), "ovre".into()], &json!(false), &json!(3)), "{o}");
    let i = &o["issues"][1];
    assert_eq!((&i["address"], &i["from"], &i["to"]), (&json!(a), &json!(26), &json!(30)), "{i}");
    assert!(i["guesses"].as_array().unwrap().contains(&json!("over")) && i["languages"] == json!(["en"]), "{i}");
    assert!(o["not_checked"].as_array().unwrap().iter().any(|x| x["address"] == json!(c)), "{o}");
    // the same by its name in the contract
    assert_eq!(r.words(&r.ok("qc", json!({"profile": "spelling", "clips": [a]}))).len(), 2);
    assert!(r.words(&r.ok("qc", json!({"op": "spelling", "clips": [b], "languages": ["en"]}))).is_empty());
    // another language: in one of two it is a word
    if o["languages"].is_array() && r.ok("app_info", json!({"topic": "fonts"}))["dictionaries"].as_array().unwrap().iter().any(|d| d == "de") {
        let d = r.title("Straßenbahn street Strasenbhan", 6.0);
        assert_eq!(r.words(&r.ok("qc", json!({"op": "spelling", "clips": [d], "languages": ["en", "de"]}))), ["Strasenbhan"]);
        assert_eq!(r.words(&r.ok("qc", json!({"op": "spelling", "clips": [d], "languages": ["en"]}))).len(), 2);
        // subtitles in the language of their track
        r.ok("subtitle", json!({"op": "add", "text": "Die Straßenbahn kommt gleich teh", "at": 8, "dur": 1}));
        let t = r.seq().subs[0].id;
        r.app.engine.doc.edit("language", "", |p| Ok(p.seq_mut(40)?.track_mut(t).unwrap().language = "de".into())).unwrap();
        let o = r.ok("qc", json!({"op": "spelling"}));
        let of_it: Vec<&str> = o["issues"].as_array().unwrap().iter().filter(|i| i["text"].as_str().unwrap().contains("gleich")).map(|i| i["word"].as_str().unwrap()).collect();
        assert_eq!(of_it, ["teh"], "{o}");
        r.app.engine.doc.edit("language", "", |p| Ok(p.seq_mut(40)?.track_mut(t).unwrap().language = "tlh".into())).unwrap();
        let o = r.ok("qc", json!({"op": "spelling"}));
        assert!(o["not_checked"].to_string().contains("no dictionary of 'tlh'"), "{o}");
    }
    // in a composition: once, however many clips show it
    let k = r.ok("generator", json!({"op": "add", "type": "callout.counter", "at": 12, "dur": 1}))["clip"].as_str().unwrap().to_string();
    let p = r.p();
    let (comp, node) = p.comps.iter().find_map(|(id, g)| g.all_nodes().into_iter().find(|n| n.schema().is_some_and(|s| s.def("text").is_some())).map(|n| (*id, n.id))).unwrap();
    let at = format!("comp:{comp}/{node}.text");
    if p.comp(comp).unwrap().find(node).unwrap().params.link("text").is_some() {
        r.ok("link", json!({"op": "remove", "target": at}));
    }
    r.ok("param_set", json!({"target": format!("comp:{comp}/{node}"), "values": {"text": "Toatl"}}));
    r.ok("edit", json!({"op": "duplicate", "clips": [k], "dt": "2s"}));
    let o = r.ok("qc", json!({"op": "spelling", "languages": ["en"]}));
    assert_eq!(o["issues"].as_array().unwrap().iter().filter(|i| i["word"] == "Toatl" && i["address"] == json!(at)).count(), 1, "{o}");
    let e = r.no("qc", json!({"op": "spelling", "languages": ["tlh"]}));
    assert!(e.contains("no dictionary of 'tlh'"), "{e}");
    // limits
    let long = (0..40).map(|i| format!("wrod{}", "x".repeat(i % 5 + 1))).collect::<Vec<_>>().join(" ");
    let l = r.title(&long, 10.0);
    let o = r.ok("qc", json!({"op": "spelling", "clips": [l], "languages": ["en"], "limit": 5, "guesses": false}));
    assert_eq!((r.words(&o).len(), &o["more"], &o["issues"][0]["guesses"]), (5, &json!(35), &json!([])));
}
/// Words that are right in this project are not flagged any more; one step, kept in the file, forgotten again.
#[test]
fn words_that_are_right() {
    let r = Rig::new("right");
    r.title("Pouncey Zfilm ovre", 0.0);
    let q = || r.words(&r.ok("qc", json!({"op": "spelling", "languages": ["en"]})));
    assert_eq!(q(), ["Pouncey", "Zfilm", "ovre"]);
    let before = r.p();
    r.ok("title", json!({"op": "words", "words": ["pouncey", "Zfilm"]}));
    assert_eq!(q(), ["ovre"]);
    let saved: Project = serde_json::from_str(&serde_json::to_string(&*r.p()).unwrap()).unwrap();
    assert_eq!(saved.writing, r.p().writing);
    assert_eq!(r.ok("title", json!({"op": "words"}))["words"], json!(["pouncey", "Zfilm"]));
    assert!(r.no("title", json!({"op": "words", "words": ["POUNCEY"]})).contains("already"));
    r.ok("title", json!({"op": "words", "words": ["zfilm"], "remove": true}));
    assert_eq!(q(), ["Zfilm", "ovre"]);
    assert!(r.no("title", json!({"op": "words", "words": ["zfilm"], "remove": true})).contains("none of these"));
    r.ok("history", json!({"op": "undo", "count": 2}));
    assert!(*r.p() == *before);
    // a misspelling is mended where it stands
    r.ok("title", json!({"op": "replace", "find": "ovre", "with": "over", "whole": true}));
    assert_eq!(q(), ["Pouncey", "Zfilm"]);
}

// ------------------------------------------------------------------ fonts
/// Fonts of this Mac with what is said of them: liked, allowed, used, missing. Others than those that may be used are told.
#[test]
fn fonts_are_listed_liked_and_allowed() {
    let r = Rig::new("fonts");
    let a = r.title("One", 0.0);
    let b = r.title("Two", 2.0);
    r.ok("title", json!({"op": "set", "clips": [a], "values": {"font": "Menlo"}}));
    r.ok("title", json!({"op": "set", "clips": [b], "values": {"font": "Helvetica"}}));
    let info = || r.ok("app_info", json!({"topic": "fonts"}));
    let of = |o: &Value, n: &str| o["fonts"].as_array().unwrap().iter().find(|f| f["font"] == n).cloned().unwrap_or_else(|| panic!("no {n}"));
    let o = info();
    assert_eq!((&of(&o, "Menlo")["used"], &of(&o, "Menlo")["monospaced"], &of(&o, "Helvetica")["used"], &o["not_installed"]), (&json!(1), &json!(true), &json!(1), &json!([])), "{}", of(&o, "Menlo"));
    assert!(of(&o, "PingFang SC")["cjk"] == true && o["dictionaries"].as_array().unwrap().iter().any(|d| d == "en"));
    // what people like is of this Mac, not of the project
    let before = r.p();
    r.ok("title", json!({"op": "font_set", "fonts": ["menlo"], "favourite": true}));
    assert!(info()["favourites"].as_array().unwrap().contains(&json!("Menlo")) && of(&info(), "Menlo")["favourite"] == true && *r.p() == *before);
    r.ok("title", json!({"op": "font_set", "fonts": ["Menlo"], "favourite": false}));
    assert!(!info()["favourites"].as_array().unwrap().contains(&json!("Menlo")));
    // what may be used is of the project
    let q = || r.ok("qc", json!({"op": "spelling", "languages": ["en"]}))["fonts"].as_array().unwrap().iter().map(|f| (f["address"].as_str().unwrap().to_string(), f["font"].as_str().unwrap().to_string(), f["why"].as_str().unwrap().to_string())).collect::<Vec<_>>();
    assert!(q().is_empty());
    r.ok("title", json!({"op": "font_set", "fonts": ["Helvetica", "PingFang SC"], "allowed": true}));
    assert_eq!(q(), [(a.clone(), "Menlo".to_string(), "not one of the fonts that may be used".to_string())]);
    assert!(of(&info(), "Menlo")["not_allowed"] == true && of(&info(), "Helvetica")["not_allowed"].is_null());
    r.ok("history", json!({"op": "undo"}));
    assert!(*r.p() == *before && q().is_empty());
    // not installed
    r.app.engine.doc.edit("gone", "", |p| { let id = a[5..].parse().unwrap(); p.clip_mut(40, id)?.gen_params.set_text("font", "No Such Font"); Ok(()) }).unwrap();
    assert_eq!(q()[0].2, "not installed");
    assert_eq!(info()["not_installed"], json!(["No Such Font"]));
    assert!(r.no("title", json!({"op": "font_set", "fonts": ["No Such Font"], "allowed": true})).contains("not installed"));
    assert!(r.no("title", json!({"op": "font_set", "fonts": ["Menlo"]})).contains("favourite or allowed"));
}

// ------------------------------------------------------------------ Lottie
const DISC: &str = r#"{"v":"5.7.0","fr":30,"ip":0,"op":60,"w":200,"h":200,"assets":[],"fonts":{"list":[{"fName":"F","fFamily":"Helvetica","fStyle":"Bold"}]},"layers":[
{"ty":5,"nm":"Title","ind":1,"ip":0,"op":60,"st":0,"ks":{"p":{"k":[100,40]}},"t":{"d":{"k":[{"t":0,"s":{"s":30,"f":"F","t":"HELLO","j":2,"tr":0,"lh":34,"ls":0,"fc":[1,1,1]}}]},"a":[]}},
{"ty":4,"nm":"Ball","ind":2,"ip":0,"op":60,"st":0,"ks":{"p":{"a":1,"k":[{"t":0,"s":[40,120],"o":{"x":0,"y":0},"i":{"x":1,"y":1}},{"t":60,"s":[160,120]}]},"o":{"k":50}},"shapes":[{"ty":"gr","nm":"G","it":[{"ty":"el","p":{"k":[0,0]},"s":{"k":[60,60]}},{"ty":"fl","nm":"Fill","c":{"k":[1,0,0]},"o":{"k":100}},{"ty":"tr"}]}]}]}"#;
/// The middle of what is red (or of a colour), its size in pixels.
fn ball(px: &[[f32; 4]], on: impl Fn([f32; 4]) -> bool) -> (f64, usize) {
    let v: Vec<usize> = px.iter().enumerate().filter(|(i, c)| i / W > 80 && i / W < 160 && on(**c)).map(|x| x.0 % W).collect();
    (v.iter().sum::<usize>() as f64 / v.len().max(1) as f64 + 0.5, v.len())
}
fn red(c: [f32; 4]) -> bool {
    c[3] > 0.2 && c[0] > 0.5 && c[1] < 0.2
}
/// An animation is imported as a clip with transparency; at another speed, backwards, at one frame; other texts and colours in its place, of each clip its own, one step.
#[test]
fn lottie_files_are_clips() {
    let r = Rig::new("lottie");
    let f = r.dir.join("ball.json");
    std::fs::write(&f, DISC).unwrap();
    let z = r.dir.join("ball.lottie");
    std::fs::write(&z, zip::write(&[("manifest.json".into(), br#"{"animations":[{"id":"a"}]}"#.to_vec()), ("animations/a.json".into(), DISC.as_bytes().to_vec())]).unwrap()).unwrap();
    for (n, f) in [f, z].iter().enumerate() {
        let o = r.ok("media_import", json!({"paths": [f.to_string_lossy()]}));
        let m = r.p().media.values().find(|m| m.path == f.to_string_lossy()).unwrap_or_else(|| panic!("{o}")).clone();
        assert_eq!((m.info.video[0].alpha, m.info.duration.secs(), m.info.video[0].rate.fps(), m.info.slots().len()), (true, 2.0, 30.0, 3));
        let at = n as f64 * 10.0;
        r.ok("place", json!({"source": {"media": format!("media:{}", m.id)}, "at": at, "track": "V1", "mode": "overwrite"}));
        let c = r.seq().video[0].clips.last().unwrap().clone();
        assert_eq!((c.start.secs(), c.dur.secs()), (at, 2.0));
        // where the format says, half transparent
        for k in [0, 12, 45] {
            let (x, size) = ball(&r.picture(at + k as f64 / 30.0), red);
            assert!((x - (40.0 + 2.0 * k as f64)).abs() < 1.0 && size > 1500, "{k}: {x} {size} {:?}", r.picture(at + k as f64 / 30.0)[120 * W + 40]);
        }
        let px = r.picture(at);
        assert!((px[120 * W + 40][3] - 0.5).abs() < 0.02 && px[5][3] == 0.0);
    }
    let c = format!("clip:{}", r.seq().video[0].clips[0].id);
    // twice as fast, backwards, held
    r.ok("param_set", json!({"target": c, "values": {"speed": 2}}));
    assert!((ball(&r.picture(0.5), red).0 - 100.0).abs() < 2.5, "{:?}", ball(&r.picture(0.5), red));
    r.ok("history", json!({"op": "undo"}));
    r.ok("param_set", json!({"target": c, "values": {"reverse": true}}));
    assert!((ball(&r.picture(0.0), red).0 - 158.0).abs() < 2.5);
    r.ok("history", json!({"op": "undo"}));
    // a frame of it stands
    r.ok("edit", json!({"op": "freeze", "clips": [c], "at": 1.0, "dur": 1.0}));
    let at: Vec<f64> = [0.9, 1.0, 1.5, 1.9].map(|t| ball(&r.picture(t), red).0).to_vec();
    assert!((at[0] - 94.0).abs() < 1.0 && at[1..].iter().all(|x| (x - 100.0).abs() < 1.0), "{at:?}");
    r.ok("history", json!({"op": "undo"}));
    // other words, another colour: this clip alone, one step, as it was
    let before = r.p();
    let s = r.ok("title", json!({"op": "slots", "clips": [c]}));
    assert_eq!(s["clips"][0]["slots"].as_array().unwrap().iter().map(|s| (s["id"].as_str().unwrap(), s["value"].as_str().unwrap())).collect::<Vec<_>>(), [("text:Title", "HELLO"), ("color:Title", "#ffffff"), ("color:Ball/G/Fill", "#ff0000")]);
    let white = |px: &[[f32; 4]]| px.iter().filter(|c| c[3] > 0.5 && c[0] > 0.8 && c[1] > 0.8).count();
    let (was, other) = (white(&r.picture(0.1)), white(&r.picture(10.1)));
    r.ok("title", json!({"op": "override", "clips": [c], "values": {"text:Title": "I", "color:Ball/G/Fill": [0, 0, 1]}}));
    let px = r.picture(0.1);
    assert!(white(&px) < was / 3 && ball(&px, |c| c[2] > 0.5 && c[0] < 0.2 && c[3] > 0.2).1 > 1500, "{} of {was}", white(&px));
    assert_eq!(white(&r.picture(10.1)), other, "the other clip says what it said");
    assert_eq!(r.seq().video[0].clips[0].input.over, [("color:Ball/G/Fill".to_string(), "#0000ff".to_string()), ("text:Title".into(), "I".into())].into());
    let saved: Project = serde_json::from_str(&serde_json::to_string(&*r.p()).unwrap()).unwrap();
    assert_eq!(saved.active().unwrap().video[0].clips[0].input, r.seq().video[0].clips[0].input);
    // a misspelling in it is found too
    r.ok("title", json!({"op": "override", "clips": [c], "values": {"text:Title": "ovre"}}));
    assert!(r.ok("qc", json!({"op": "spelling", "languages": ["en"]}))["issues"].to_string().contains("text:Title"));
    r.ok("title", json!({"op": "override", "clips": [c], "values": {"text:Title": null, "color:Ball/G/Fill": "#ff0000"}}));
    assert!(r.seq().video[0].clips[0].input.over.is_empty(), "what the file says is no override");
    r.ok("history", json!({"op": "undo", "count": 3}));
    assert!(*r.p() == *before);
    // refused
    for (v, says) in [(json!({"nope": "x"}), "it has text:Title, color:Title"), (json!({"color:Title": "greenish"}), "color:Title"), (json!({"Title": "x"}), "several of"), (json!({"text:Title": 5}), "is a text"), (json!({}), "values is empty")] {
        let e = r.no("title", json!({"op": "override", "clips": [c], "values": v}));
        assert!(e.contains(says) && *r.p() == *before, "{v}: {e}");
    }
    let t = r.title("x", 30.0);
    assert!(r.no("title", json!({"op": "slots", "clips": [t]})).contains("no animation"));
    // a file of a stranger
    let bad = r.dir.join("bad.lottie");
    std::fs::write(&bad, b"PK nothing").unwrap();
    let o = r.call("media_import", json!({"paths": [bad.to_string_lossy()]}));
    assert!(o.is_err() || o.unwrap().to_string().contains("bad.lottie"));
    assert_eq!(r.p().media.len(), 2);
}
/// It is drawn anew where it is seen larger: an edge is as sharp at four times its size as at its own.
#[test]
fn lottie_is_drawn_at_the_size_it_is_seen() {
    let r = Rig::new("sharp");
    let f = r.dir.join("ball.json");
    std::fs::write(&f, DISC.replace(r#""o":{"k":50}"#, r#""o":{"k":100}"#)).unwrap();
    r.ok("media_import", json!({"paths": [f.to_string_lossy()]}));
    let m = r.p().media.values().next().unwrap().id;
    r.ok("place", json!({"source": {"media": format!("media:{m}")}, "at": 0, "track": "V1", "mode": "overwrite"}));
    let c = r.seq().video[0].clips[0].id;
    r.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"zoom": 4, "position": [0, -80]}}));
    // along a row through the ball at one second: pixels that are neither
    let px = r.picture(1.0);
    let row = &px[(H / 2) * W..(H / 2 + 1) * W];
    let soft = row.iter().filter(|c| c[3] > 0.05 && c[3] < 0.95).count();
    assert!(soft <= 4, "{soft} soft pixels: {:?}", row.iter().map(|c| (c[3] * 10.0) as i32).collect::<Vec<_>>());
}
