//! The rest of round 14 (target/scratch/review14-agent/agent-use-14.md): N6 (captions of a range), N7 (SRT), N9.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
#[track_caller]
fn no(app: &App, tool: &str, a: Value) -> String {
    match as_(app, "agent:alice", tool, a.clone()) {
        Ok(o) => panic!("{tool} {a}: {o}"),
        Err(e) => format!("{e:#}"),
    }
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
struct Dir(PathBuf);
impl Dir {
    fn new(n: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("pn-r14-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d.canonicalize().unwrap())
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
// ------------------------------------------------------------------ N6
#[test]
fn captions_of_a_range_are_counted() {
    let d = Dir::new("captions");
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
    let ids: Vec<String> = [0.0, 2.0, 4.0, 9.0].iter().map(|t| {
        let o = ok(&app, "subtitle", json!({"op": "add", "text": format!("at {t}"), "at": t, "dur": 1.5}));
        o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or_else(|| panic!("{o}")).to_string()
    }).collect();
    for f in ["srt", "vtt"] {
        let go = |from: Value, to: Value| {
            let p = d.0.join(format!("x.{f}"));
            let o = ok(&app, "interchange", json!({"op": "export", "format": f, "path": p, "overwrite": true, "from": from, "to": to}));
            (o, std::fs::read_to_string(p).unwrap())
        };
        let (o, text) = go(json!(2), json!(5));
        assert!(o["count"] == 2 && o["cut_at_edges"] == json!([ids[2]]) && text.matches("at ").count() == 2, "{o} {text}");
        let (o, text) = go(json!(0), json!(6));
        assert!(o["count"] == 3 && o["cut_at_edges"].is_null() && text.matches("at ").count() == 3, "{o} {text}");
        let (o, text) = go(json!(7), json!(8));
        assert!(o["count"] == 0 && said(&o).iter().any(|w| w.contains("no caption of S1 lies in the range")) && !text.contains("at "), "{o} {text}");
        let o = ok(&app, "interchange", json!({"op": "export", "format": f, "path": d.0.join(format!("all.{f}")), "overwrite": true}));
        assert!(o["count"] == 4 && o["cut_at_edges"].is_null() && !said(&o).iter().any(|w| w.contains("no caption")), "{o}");
        // one that is off is in no file
        ok(&app, "edit", json!({"op": "disable", "clips": [ids[0]]}));
        let (o, text) = go(json!(0), json!(3));
        assert!(o["count"] == 1 && text.matches("at ").count() == 1, "{o} {text}");
        ok(&app, "edit", json!({"op": "enable", "clips": [ids[0]]}));
    }
}
// ------------------------------------------------------------------ N9, multicam
#[test]
fn a_switch_says_what_is_seen_and_heard() {
    let home = Home::new();
    let d = Dir::new("multicam");
    let app: Arc<App> = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [32, 18]}));
    let mut media = vec![];
    for k in 0..2 {
        for i in 0..100 {
            let px = vec![[k as f32 * 0.5, i as f32 / 100.0, 0.3, 1.0]; 32 * 18];
            pn_media::save_image(&d.0.join(format!("cam{k}_{i:04}.png")), &pn_media::Image { w: 32, h: 18, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        }
        media.push(ok(&app, "media_import", json!({"paths": [d.0.join(format!("cam{k}_0000.png"))], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].clone());
    }
    let o = ok(&app, "compound", json!({"op": "multicam", "media": media, "name": "mc", "offsets": [0, 0]}));
    let mc = o["timeline"].as_str().unwrap().to_string();
    // placed without its kind it is one clip, and that is said
    let whole = ok(&app, "place", json!({"source": {"kind": "compound", "timeline": mc}, "mode": "append"}))["video"][0].clone();
    for (tool, a) in [("compound", json!({"op": "switch", "clip": whole, "angle": 1, "at": 1})), ("multicam", json!({"op": "switch", "clip": whole, "angle": 1, "at": 1}))] {
        let e = no(&app, tool, a);
        assert!(e.contains("kind: multicam") && e.contains(&mc), "{tool}: {e}");
    }
    let c = ok(&app, "place", json!({"source": {"kind": "multicam", "timeline": mc}, "mode": "append"}))["video"][0].clone();
    let start = 4.0;
    for tool in ["compound", "multicam"] {
        // the whole clip: a place outside of it is a mistake
        let e = no(&app, tool, json!({"op": "switch", "clip": c, "angle": 1, "at": 100, "cut": false}));
        assert!(e.contains("is not inside clip:") && e.contains("without at"), "{tool}: {e}");
        let o = ok(&app, tool, json!({"op": "switch", "clip": c, "angle": 1, "cut": false}));
        assert!(o["picture"]["angle"] == 1 && o["picture"]["clip"] == c && o["picture"]["name"].is_string(), "{tool}: {o}");
        ok(&app, tool, json!({"op": "switch", "clip": c, "angle": 0, "cut": false}));
        for dry in [true, false] {
            let o = ok(&app, tool, json!({"op": "switch", "clip": c, "angle": 1, "at": start + 1.0, "dry_run": dry}));
            assert!(o["picture"]["angle"] == 1 && o["picture"]["clip"] != c, "{tool}: {o}");
        }
        ok(&app, "history", json!({"op": "undo"}));
    }
    // pictures and sound: which angle is heard, and that it stays
    let wav = d.0.join("t.wav");
    pn_media::write_wav(&wav, 48_000, 1, 16, &vec![0.1; 192_000]).unwrap();
    let w = ok(&app, "media_import", json!({"paths": [wav]}))["imported"][0]["id"].clone();
    let q = ok(&app, "timeline", json!({"op": "create", "name": "av", "rate": "25", "size": [32, 18]}))["timeline"].as_str().unwrap().to_string();
    for k in [1, 2] {
        ok(&app, "place", json!({"source": {"media": media[0]}, "mode": "overwrite", "at": 0, "track": format!("V{k}"), "timeline": q}));
        ok(&app, "place", json!({"source": {"media": w}, "mode": "overwrite", "at": 0, "audio_track": format!("A{k}"), "timeline": q}));
    }
    let id: Id = q.trim_start_matches("timeline:").parse().unwrap();
    app.engine.doc.edit("multicam", "", |p| Ok(p.seq_mut(id)?.multicam = true)).unwrap();
    assert!(app.project().seq(id).unwrap().audio.iter().take(2).all(|t| t.clips.len() == 1), "each angle has its sound");
    let t = ok(&app, "timeline", json!({"op": "create", "name": "t2", "rate": "25", "size": [32, 18]}))["timeline"].clone();
    let o = ok(&app, "place", json!({"source": {"kind": "multicam", "timeline": q}, "mode": "append", "timeline": t}));
    let (v, a) = (o["video"][0].clone(), o["audio"][0].clone());
    assert!(a.is_string(), "{o}");
    for tool in ["compound", "multicam"] {
        let o = ok(&app, tool, json!({"op": "switch", "clip": v, "angle": 1, "cut": false, "timeline": t}));
        assert!(o["picture"]["angle"] == 1 && o["sound"][0]["angle"] == 0 && o["sound"][0]["clip"] == a, "{tool}: {o}");
        assert!(o["note"].as_str().unwrap().contains("the sound stays angle 0") && o["note"].as_str().unwrap().contains("av=both"), "{tool}: {o}");
        let o = ok(&app, tool, json!({"op": "switch", "clip": v, "angle": 0, "cut": false, "timeline": t}));
        assert!(o["note"].is_null() && o["sound"][0]["angle"] == 0, "{tool}: {o}");
    }
    let o = ok(&app, "multicam", json!({"op": "switch", "clip": v, "angle": 1, "av": "both", "cut": false, "timeline": t}));
    assert!(o["note"].is_null() && o["sound"][0]["angle"] == 1 && o["picture"]["angle"] == 1, "{o}");
    drop(home);
}
// ------------------------------------------------------------------ N9, the rest
fn cube(p: &std::path::Path) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let n = p.file_stem().unwrap().to_string_lossy().to_string();
    let v = (0..8).map(|i| format!("{} {} {}\n", i & 1, i >> 1 & 1, i >> 2 & 1)).collect::<String>();
    std::fs::write(p, format!("TITLE \"{n}\"\nLUT_3D_SIZE 2\n{v}")).unwrap();
}
#[test]
fn what_lies_deeper_is_said() {
    let _home = Home::new();
    let d = Dir::new("luts");
    let app = App::new(Engine::new());
    let top = d.0.join("looks");
    for f in ["a.cube", "film/b.cube", "film/c.cube", "film/old/d.cube", "notes/x.txt"] {
        if f.ends_with("txt") { std::fs::create_dir_all(top.join("notes")).unwrap(); std::fs::write(top.join(f), "x").unwrap() } else { cube(&top.join(f)) }
    }
    let o = ok(&app, "lut", json!({"op": "import", "paths": [top]}));
    let w = said(&o).join("\n");
    assert!(o["imported"].as_array().unwrap().len() == 1 && w.contains("film (2)") && !w.contains("notes") && w.contains("were not imported"), "{o}");
    let o = ok(&app, "lut", json!({"op": "import", "paths": [top.join("notes"), top.join("film/old")]}));
    assert!(o["imported"].as_array().unwrap().len() == 1 && said(&o).iter().any(|w| w.contains("there is no LUT in") && w.contains("notes")) && said(&o).len() == 1, "{o}");
    let o = ok(&app, "lut", json!({"op": "import", "paths": [top.join("film/b.cube")]}));
    assert!(said(&o).is_empty(), "{o}");
}
#[test]
fn a_rule_says_what_it_is() {
    let _home = Home::new();
    let app = App::new(Engine::new());
    for dry in [true, false] {
        let o = ok(&app, "color_manage", json!({"op": "rule_set", "match": "model:ILCE-7RM5", "look_mix": 0.5, "dry_run": dry}));
        assert!(o["rule"]["match"] == "model:ILCE-7RM5" && o["rule"]["values"].to_string().contains("0.5"), "{o}");
    }
    let o = ok(&app, "color_manage", json!({"op": "rule_remove", "match": "model:ILCE-7RM5"}));
    assert!(o["rule"].is_null(), "{o}");
}
#[test]
fn a_timeline_that_goes_names_its_jobs() {
    let _home = Home::new();
    let d = Dir::new("jobs");
    let app = App::new(Engine::new());
    let t = |n: &str| ok(&app, "timeline", json!({"op": "create", "name": n, "rate": "25", "size": [64, 36]}))["timeline"].as_str().unwrap().to_string();
    let (one, two, three) = (t("one"), t("two"), t("three"));
    let job = |t: &str, n: &str| ok(&app, "render", json!({"op": "add", "timeline": t, "path": d.0.join(n)}))["job"].as_str().unwrap().to_string();
    for q in [&one, &two] {
        ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append", "timeline": q}));
    }
    let (a, b, c) = (job(&one, "a.mov"), job(&one, "b.mov"), job(&two, "c.mov"));
    for dry in [true, false] {
        let o = ok(&app, "timeline", json!({"op": "delete", "timeline": one, "dry_run": dry}));
        let w = said(&o).join("\n");
        assert!(w.contains(&a) && w.contains(&b) && !w.contains(&c) && w.contains("are of it") && w.contains("render(op=remove)"), "{o}");
    }
    ok(&app, "history", json!({"op": "undo"}));
    let o = ok(&app, "timeline", json!({"op": "delete", "timeline": two}));
    assert!(said(&o).iter().any(|w| w.contains(&c) && w.contains("is of it")), "{o}");
    ok(&app, "history", json!({"op": "undo"}));
    let o = ok(&app, "timeline", json!({"op": "delete", "timeline": three}));
    assert!(!said(&o).iter().any(|w| w.contains("of the queue")), "{o}");
    let o = as_(&app, "person", "timeline", json!({"op": "delete", "timeline": one})).unwrap();
    assert!(!said(&o).iter().any(|w| w.contains("of the queue")), "{o}");
}
#[test]
fn a_copy_over_its_first_keeps_the_sound() {
    let _home = Home::new();
    let d = Dir::new("dup");
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [32, 18], "video_tracks": 3, "audio_tracks": 2}));
    let (png, wav) = (d.0.join("a.png"), d.0.join("t.wav"));
    pn_media::save_image(&png, &pn_media::Image { w: 32, h: 18, px: vec![[0.5, 0.5, 0.5, 1.0]; 32 * 18], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    pn_media::write_wav(&wav, 48_000, 1, 16, &vec![0.1; 192_000]).unwrap();
    let m = ok(&app, "media_import", json!({"paths": [png, wav]}));
    let of = |n: &str| m["imported"].as_array().unwrap().iter().find(|x| x["name"].as_str().unwrap().starts_with(n)).unwrap()["id"].clone();
    let v = ok(&app, "place", json!({"source": {"media": of("a"), "duration": 4}, "mode": "overwrite", "at": 0, "track": "V1"}))["video"][0].clone();
    let a = ok(&app, "place", json!({"source": {"media": of("t")}, "mode": "overwrite", "at": 0, "audio_track": "A1"}))["audio"][0].clone();
    ok(&app, "edit", json!({"op": "link", "clips": [v, a]}));
    let rev = app.engine.doc.revision();
    for x in [&v, &a] {
        let e = no(&app, "edit", json!({"op": "duplicate", "clips": [x], "dt": 0, "dtrack": 1}));
        assert!(e.contains("linked=false") && e.contains(if x == &v { &a } else { &v }.as_str().unwrap()), "{e}");
    }
    assert_eq!(app.engine.doc.revision(), rev);
    // as it says, and the ways that were right
    let o = ok(&app, "edit", json!({"op": "duplicate", "clips": [v], "dt": 0, "dtrack": 1, "linked": false}));
    assert_eq!(o["clips"].as_array().unwrap().len(), 1, "{o}");
    let q = app.project().active().unwrap().clone();
    let link = |x: &Value| q.clip(x.as_str().unwrap()[5..].parse().unwrap()).unwrap().link;
    assert!(link(&a) == link(&v) && link(&a) != 0, "the first is as it was");
    ok(&app, "history", json!({"op": "undo"}));
    ok(&app, "edit", json!({"op": "duplicate", "clips": [v, a], "dt": 0, "dtrack": 1}));
    ok(&app, "history", json!({"op": "undo"}));
    ok(&app, "edit", json!({"op": "duplicate", "clips": [v], "dt": 5}));
    ok(&app, "history", json!({"op": "undo"}));
    as_(&app, "person", "edit", json!({"op": "duplicate", "clips": [v], "dt": 0, "dtrack": 1})).unwrap();
}
#[test]
fn a_proxy_says_how_it_was_compared() {
    let _home = Home::new();
    let d = Dir::new("proxy");
    let app = App::new(Engine::new());
    let one = |n: &str, v: u8| {
        let p = d.0.join(n);
        let s = pn_media::AnimationSettings { format: pn_media::AnimationKind::Gif, width: 32, height: 18, rate: FrameRate::new(25, 1), plays: 0, alpha: false, colors: 256, dither: 2, quality: 1.0, replace: true, only: None };
        let mut w = pn_media::Animation::create(&p, &s).unwrap();
        (0..25u8).for_each(|k| w.add(&[v + k, v, v, 255].repeat(32 * 18)).unwrap());
        w.finish().unwrap();
        p
    };
    // another recording of the same length: what was compared is said, and what was not
    let m = ok(&app, "media_import", json!({"paths": [one("a.gif", 10)]}))["imported"][0]["id"].clone();
    let o = ok(&app, "media_proxy", json!({"op": "attach", "ids": [m], "path": one("b.gif", 120)}));
    assert!(o["compared"].as_str().unwrap().contains("not the pictures") && o["diff"].is_object(), "{o}");
}
#[test]
fn a_job_says_what_would_not_be_meant() {
    let _home = Home::new();
    let d = Dir::new("meant");
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}));
    let path = d.0.join("x.mov");
    let same = |o: &Value| said(o).iter().any(|w| w.contains("writes the same file"));
    let o = ok(&app, "render", json!({"op": "add", "path": path, "start": false}));
    assert!(!same(&o) && !same(&ok(&app, "render", json!({"op": "validate", "path": d.0.join("y.mov")}))), "{o}");
    let first = o["job"].as_str().unwrap().to_string();
    for (op, dry) in [("validate", false), ("add", true), ("add", false)] {
        let mut a = json!({"op": op, "path": path});
        if op == "add" {
            a["start"] = json!(false);
            a["dry_run"] = json!(dry);
        }
        let o = ok(&app, "render", a);
        assert!(same(&o) && said(&o).iter().any(|w| w.contains(&first)), "{op} {o}");
    }
    let o = as_(&app, "person", "render", json!({"op": "add", "path": path, "start": false})).unwrap();
    assert!(!same(&o), "{o}");
    // media whose file is another recording now
    let wav = d.0.join("t.wav");
    let put = |v: i32| {
        let x: Vec<f32> = (0..96_000).map(|i| ((i * v) as f32 * 0.01).sin() * 0.5).collect();
        pn_media::write_wav(&wav, 48_000, 1, 16, &x).unwrap()
    };
    put(1);
    let m = ok(&app, "media_import", json!({"paths": [wav]}))["imported"][0]["id"].as_str().unwrap().to_string();
    ok(&app, "place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    let other = |o: &Value| said(o).iter().any(|w| w.contains("another recording") && w.contains(&m));
    assert!(!other(&ok(&app, "render", json!({"op": "validate", "path": d.0.join("z.mov")}))));
    std::fs::remove_file(&wav).unwrap();
    put(3);
    app.engine.doc.refresh_media(pn_model::Looked::Glance);
    for (op, name) in [("validate", "z.mov"), ("add", "z.mov")] {
        let mut a = json!({"op": op, "path": d.0.join(name)});
        if op == "add" {
            a["start"] = json!(false)
        }
        let o = ok(&app, "render", a);
        assert!(other(&o), "{op}: {o}");
    }
}
// ------------------------------------------------------------------ N7
#[test]
fn text_without_a_number_is_said() {
    let _home = Home::new();
    let d = Dir::new("srt");
    let app = App::new(Engine::new());
    let go = |name: &str, text: &str| {
        let p = d.0.join(name);
        std::fs::write(&p, text).unwrap();
        ok(&app, "timeline", json!({"op": "create", "name": name, "rate": "25"}));
        let o = ok(&app, "interchange", json!({"op": "import", "path": p}));
        let t: Vec<String> = app.project().active().unwrap().subs.iter().flat_map(|t| &t.clips).map(|c| c.gen_params.text("text").to_string()).collect();
        (o.to_string(), t)
    };
    let told = |o: &str| o.contains("after an empty line");
    let (o, t) = go("bad.srt", "1\n00:00:01,000 --> 00:00:02,000\none\n\nbad block\n\n2\n00:00:03,000 --> 00:00:04,000\ntwo\n");
    assert!(told(&o) && o.contains("line 5") && t.len() == 2 && t[0].contains("bad block"), "{o} {t:?}");
    // the last one, and one with two texts
    let (o, t) = go("last.srt", "1\r\n00:00:01,000 --> 00:00:02,000\r\none\r\n\r\n\r\nbad\r\n\r\n");
    assert!(told(&o) && o.contains("line 6") && t.len() == 1, "{o} {t:?}");
    for (n, text) in [
        ("plain.srt", "1\n00:00:01,000 --> 00:00:02,000\none\ntwo lines\n\n2\n00:00:03,000 --> 00:00:04,000\ntwo\n\n\n"),
        ("numbers.srt", "1\n00:00:01,000 --> 00:00:02,000\none\n\n\n\n2\n00:00:03,000 --> 00:00:04,000\ntwo"),
        ("late.srt", "1\n00:00:01,000 --> 00:00:02,000\n\none\n\n2\n00:00:03,000 --> 00:00:04,000\ntwo"),
        ("bare.srt", "00:00:01,000 --> 00:00:02,000\none\n\n00:00:03,000 --> 00:00:04,000\ntwo"),
    ] {
        let (o, t) = go(n, text);
        assert!(!told(&o) && t.len() == 2, "{n}: {o} {t:?}");
    }
}
/// Two sessions that save a look under one name in one moment: both have theirs.
#[test]
fn one_name_for_two_looks() {
    let _home = Home::new();
    let film = || {
        let app = App::new(Engine::new());
        ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [32, 18]}));
        let c = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
        let n = ok(&app, "grade_node", json!({"op": "add", "clip": c}));
        (app, c, n)
    };
    let (a, b) = (film(), film());
    let n = ok(&b.0, "grade_node", json!({"op": "add", "clip": b.1}));
    assert!(n.is_object());
    let start = std::sync::Barrier::new(2);
    let mut paths = std::collections::HashSet::new();
    for k in 0..12 {
        let save = |x: &(Arc<App>, String, Value)| {
            start.wait();
            let o = ok(&x.0, "grade", json!({"op": "save", "clip": x.1, "name": format!("look {k}")}));
            (o["path"].as_str().unwrap().to_string(), o["nodes"].as_u64().unwrap())
        };
        let two = std::thread::scope(|s| {
            let h = [s.spawn(|| save(&a)), s.spawn(|| save(&b))];
            h.map(|h| h.join().unwrap())
        });
        for (p, nodes) in &two {
            let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
            assert!(paths.insert(p.clone()), "{k}: both have {p}");
            assert_eq!(v["grade"]["nodes"].as_array().unwrap().len() as u64, *nodes, "{p}");
            assert_eq!(v["name"], std::path::Path::new(p).file_stem().unwrap().to_str().unwrap());
        }
    }
}
/// What the library keeps is used by the tools that make such things.
#[test]
fn presets_of_ones_own_are_used() {
    let _home = Home::new();
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25", "size": [64, 36]}));
    let get = |c: &str| app.project().active().unwrap().clip(c[5..].parse().unwrap()).unwrap().gen_params.clone();
    let first = |o: Value| o["clip"].as_str().or(o["video"][0].as_str()).unwrap_or_else(|| panic!("{o}")).to_string();
    let t = first(ok(&app, "title", json!({"op": "add", "text": "one", "dur": 2, "values": {"size": 77, "tracking": 12}})));
    let title = ok(&app, "library", json!({"op": "save", "from": t, "name": "big"}))["key"].as_str().unwrap().to_string();
    let g = first(ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s", "params": {"color": [0.2, 0.4, 0.6]}}, "mode": "append"})));
    let solid = ok(&app, "library", json!({"op": "save", "from": g, "name": "sea"}))["key"].as_str().unwrap().to_string();
    let num = |c: &str, k: &str| {
        let q = app.project().active().unwrap().clip(c[5..].parse().unwrap()).unwrap().clone();
        let s = if q.kind == pn_model::ClipKind::Title { pn_model::schemas::title() } else { pn_model::schemas::generator(&q.generator).unwrap() };
        q.gen_params.to_view(s, None)[k].to_string()
    };
    // a title that is added, and one that is placed, with what the call gives over it
    let a = first(ok(&app, "title", json!({"op": "add", "text": "two", "preset": title, "dur": 2, "values": {"tracking": 3}})));
    assert!(num(&a, "size").contains("77") && num(&a, "tracking").contains('3') && !num(&a, "tracking").contains("12") && get(&a).text("text") == "two");
    let b = first(ok(&app, "place", json!({"source": {"kind": "title", "preset": title, "text": "three", "duration": "2s"}, "mode": "append"})));
    assert!(num(&b, "size").contains("77") && num(&b, "tracking").contains("12") && get(&b).text("text") == "three");
    // one that is there gets its look and keeps its words
    let c = first(ok(&app, "title", json!({"op": "add", "text": "four", "dur": 2, "values": {"size": 20}})));
    ok(&app, "title", json!({"op": "set", "clips": [c], "preset": title}));
    assert!(num(&c, "size").contains("77") && get(&c).text("text") == "four");
    // a generator
    let d = first(ok(&app, "place", json!({"source": {"kind": "generator", "generator": solid, "duration": "2s"}, "mode": "append"})));
    let q = app.project().active().unwrap().clone();
    let clip = |x: &str| q.clip(x[5..].parse().unwrap()).unwrap().clone();
    assert!(clip(&d).generator == clip(&g).generator && num(&d, "color") == num(&g, "color") && !num(&d, "color").is_empty());
    // of another kind, or none
    for (tool, a) in [
        ("title", json!({"op": "add", "text": "x", "preset": solid})),
        ("title", json!({"op": "set", "clips": [c], "preset": "own:999"})),
        ("place", json!({"source": {"kind": "title", "preset": solid}, "mode": "append"})),
        ("place", json!({"source": {"kind": "generator", "generator": title}, "mode": "append"})),
    ] {
        let e = no(&app, tool, a.clone());
        assert!(e.contains("there is no preset own:") && e.contains("library(op=list"), "{tool} {a}: {e}");
    }
}
/// What an SRT of `subtitle export_srt` does not say is named, beside what else there is to tell.
#[test]
fn a_style_that_stays_behind_is_named() {
    let _home = Home::new();
    let d = Dir::new("style");
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
    let c: Vec<String> = (0..3).map(|k| {
        let o = ok(&app, "subtitle", json!({"op": "add", "text": "x", "at": k * 3, "dur": 2}));
        o["clip"].as_str().or(o["clips"][0].as_str()).unwrap_or_else(|| panic!("{o}")).to_string()
    }).collect();
    let go = |n: &str| said(&ok(&app, "subtitle", json!({"op": "export_srt", "path": d.0.join(n)}))).join("\n");
    assert!(!go("plain.srt").contains("color"));
    ok(&app, "param_set", json!({"target": format!("title:{}", &c[0][5..]), "values": {"color": [1, 0, 0], "italic": true}}));
    ok(&app, "edit", json!({"op": "disable", "clips": [c[2]]}));
    let w = go("style.srt");
    assert!(w.contains("color") && w.contains("italic") && w.contains("1 disabled subtitle"), "{w}");
}
/// Markers of clips are in the list of markers.
#[test]
fn markers_of_clips_are_listed() {
    let _home = Home::new();
    let app = App::new(Engine::new());
    ok(&app, "timeline", json!({"op": "create", "name": "t", "rate": "25"}));
    let c = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "mode": "append"}))["video"][0].clone();
    ok(&app, "marker", json!({"op": "add", "at": 1, "clip": c, "name": "on the clip"}));
    let o = ok(&app, "marker", json!({"op": "list"}));
    assert!(o["markers"].as_array().unwrap().iter().any(|m| m["name"] == "on the clip" && m["clip"] == c), "{o}");
}
