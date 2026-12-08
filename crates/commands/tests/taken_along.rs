//! Audit after V-6, rounds 10 to 13: what leaves the house has all of it, or its answer says what is not there. Archives (A1), captions (A2), transitions that
//! are off (A3), clips of a group in another project (A4), attributes (A5).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn run_as(app: &App, actor: &'static str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn run(app: &App, tool: &str, a: Value) -> Result<Value> {
    run_as(app, "agent:alice", tool, a)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
#[track_caller]
fn says(o: &Value, words: &[&str]) {
    let w = said(o);
    for x in words {
        assert!(w.iter().any(|w| w.contains(x)), "no '{x}' in {w:#?}\n{o}");
    }
}
struct Film {
    app: Arc<App>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for Film {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn picture(p: &Path, c: f32) {
    let m = pn_media::Image { w: 64, h: 36, px: vec![[c, 0.4, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, pn_media::encode_image(&m, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}
fn film(n: &str) -> Film {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-along-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "along", "rate": "25", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72], "video_tracks": 2}));
    Film { app, dir, _home }
}
impl Film {
    fn ok(&self, tool: &str, a: Value) -> Value {
        ok(&self.app, tool, a)
    }
    fn still(&self, n: &str, at: f64) -> (String, String) {
        picture(&self.dir.join("in").join(n), 0.1 + at as f32 * 0.1);
        let m = self.ok("media_import", json!({"paths": [self.dir.join("in").join(n)]}))["imported"][0]["id"].as_str().unwrap().to_string();
        let c = self.ok("place", json!({"source": {"media": m, "duration": 1}, "mode": "overwrite", "at": at, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        (m, c)
    }
}
// ------------------------------------------------------------------ A1
/// An archive says what of the project is not in it.
#[test]
fn a1_an_archive_says_what_is_not_in_it() {
    let f = film("archive");
    let (_, c) = f.still("a.png", 0.0);
    let out = |n: &str| f.dir.join(n);
    let o = f.ok("project", json!({"op": "archive", "path": out("whole")}));
    assert!(said(&o).is_empty() && o["files"] == 1, "{o}");
    // a LUT in a node, one as an effect, a recording that is gone, a sequence with a hole, a still, a font (LUTs and pictures of stills are in it: b-mend69)
    let cube = "LUT_3D_SIZE 2\n".to_string() + &(0..8).map(|i| format!("{} {} {}\n", i & 1, i >> 1 & 1, i >> 2)).collect::<String>();
    for n in ["node.cube", "effect.cube", "group.cube"] {
        std::fs::write(f.dir.join(n), &cube).unwrap();
    }
    f.ok("lut", json!({"op": "apply", "clips": [c], "lut": f.dir.join("node.cube")}));
    f.ok("fx", json!({"op": "add", "clips": [c], "type": "lut", "values": {"path": f.dir.join("effect.cube")}}));
    let (gone, _) = f.still("gone.png", 1.0);
    (1..=10).for_each(|i| picture(&f.dir.join(format!("in/shot/s.{i:04}.png")), 0.5));
    let shot = f.ok("media_import", json!({"paths": [f.dir.join("in/shot")], "as_sequence": true}))["imported"][0]["id"].as_str().unwrap().to_string();
    f.ok("place", json!({"source": {"media": shot}, "mode": "overwrite", "at": 3, "track": "V1"}));
    f.ok("still", json!({"op": "grab", "clip": c}));
    f.ok("title", json!({"op": "add", "text": "t", "at": 0, "dur": 1, "track": "V2", "values": {"font": "Menlo"}}));
    std::fs::remove_file(f.dir.join("in/gone.png")).unwrap();
    std::fs::remove_file(f.dir.join("in/shot/s.0005.png")).unwrap();
    for (name, offline) in [("now", false), ("known", true)] {
        if offline {
            f.ok("project_get", json!({}));
        }
        let o = f.ok("project", json!({"op": "archive", "path": out(name)}));
        assert!(o["files"] == 13, "{o}");
        says(&o, &["gone.png", "s.0005.png", "Menlo"]);
        let there = |p: &str| out(name).join(p).is_file();
        assert!(there("LUTs/node.cube") && there("LUTs/effect.cube") && std::fs::read_dir(out(name).join("Stills")).unwrap().count() == 1, "{o}");
    }
    let o = f.ok("project", json!({"op": "archive", "path": out("bare"), "media": false}));
    says(&o, &["media are not in it, as asked (3)", "Menlo"]);
    // one that is known not to be there, whatever lies at its place
    let mut p = (*f.app.project()).clone();
    let id: Id = gone[6..].parse().unwrap();
    picture(&f.dir.join("in/gone.png"), 0.9);
    Arc::make_mut(p.media.get_mut(&id).unwrap()).offline = true;
    f.app.engine.doc.reset(p);
    let o = f.ok("project", json!({"op": "archive", "path": out("another")}));
    says(&o, &["gone.png"]);
    // what was archived opens, with what is there
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "open", "path": out("now").join("along.pounce")}));
    assert!(app.project().media.values().filter(|m| m.path.contains("/now/")).count() == 2);
    // a person's archive is the same, and tells the same
    let o = run_as(&f.app, "person", "project", json!({"op": "archive", "path": out("person")})).unwrap();
    says(&o, &["gone.png", "Menlo"]);
}
// ------------------------------------------------------------------ A2
const CAPTIONS: [&str; 8] = ["srt", "vtt", "ass", "ttml", "itt", "sbv", "lrc", "text"];
fn ext(format: &str) -> &str {
    match format {
        "text" => "txt",
        "xmeml" => "xml",
        "marker_edl" => "edl",
        "marker_csv" | "clip_csv" | "shot_csv" => "csv",
        x => x,
    }
}
impl Film {
    fn export(&self, format: &str, more: Value) -> Result<Value> {
        let mut a = json!({"op": "export", "path": self.dir.join(format!("x.{}", ext(format))), "format": format, "overwrite": true});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        run(&self.app, "interchange", a)
    }
    fn written(&self, format: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(format!("x.{}", ext(format)))).unwrap()
    }
    fn all(o: &Value) -> Vec<u8> {
        o["files"].as_array().unwrap().iter().flat_map(|f| std::fs::read(f.as_str().unwrap()).unwrap()).collect()
    }
}
/// A file holds the captions of one track: which, is asked; those that are not shown, and what of them a file cannot say, is said.
#[test]
fn a2_captions_say_which_and_what_is_left_out() {
    let f = film("captions");
    f.still("a.png", 0.0);
    let sub = |text: &str, at: f64, track: &str| f.ok("subtitle", json!({"op": "add", "text": text, "at": at, "dur": 0.4, "track": track}))["clips"][0].as_str().unwrap().to_string();
    f.ok("subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 0.4}));
    let two = sub("two", 0.5, "S1");
    for format in CAPTIONS {
        let o = f.export(format, json!({})).unwrap();
        assert!(o["track"] == "S1" && o["count"] == 2 && !said(&o).iter().any(|w| w.contains("other tracks") || w.contains("disabled")), "{format}: {o}");
    }
    // what is not shown
    f.ok("edit", json!({"op": "disable", "clips": [two]}));
    for format in CAPTIONS {
        let o = f.export(format, json!({})).unwrap();
        assert!(o["count"] == 1 && !String::from_utf8_lossy(&f.written(format)).contains("two"), "{format}: {o}");
        says(&o, &["not carried over: disabled captions"]);
    }
    let o = f.ok("subtitle", json!({"op": "export_srt", "path": f.dir.join("e.srt")}));
    assert!(o["count"] == 1 && !std::fs::read_to_string(f.dir.join("e.srt")).unwrap().contains("two"), "{o}");
    says(&o, &["1 disabled"]);
    f.ok("edit", json!({"op": "enable", "clips": [two]}));
    // what was done to one of them
    f.ok("param_set", json!({"target": two, "values": {"position": [0, -200]}}));
    for format in CAPTIONS {
        says(&f.export(format, json!({})).unwrap(), &["not carried over: transforms of captions"]);
    }
    let o = f.ok("subtitle", json!({"op": "export_srt", "path": f.dir.join("e.srt"), "overwrite": true}));
    says(&o, &["1 caption has a place, size, opacity or blend of its own"]);
    f.ok("param_set", json!({"target": two, "values": {"position": null}}));
    // a hidden track is written, and that is said
    f.ok("track", json!({"op": "set", "track": "S1", "values": {"muted": true}}));
    for format in CAPTIONS {
        says(&f.export(format, json!({})).unwrap(), &["assumed: captions of a hidden track are meant"]);
    }
    says(&f.ok("subtitle", json!({"op": "export_srt", "path": f.dir.join("e.srt"), "overwrite": true})), &["S1 is hidden"]);
    f.ok("track", json!({"op": "set", "track": "S1", "values": {"muted": false}}));
    // an empty second track is none
    f.ok("track", json!({"op": "add", "kind": "subtitle"}));
    assert!(f.export("srt", json!({})).is_ok());
    sub("deux", 0.2, "S2");
    for format in CAPTIONS {
        let e = format!("{:#}", f.export(format, json!({})).unwrap_err());
        assert!(e.contains("several subtitle tracks") && e.contains("S1 (2 subtitles)") && e.contains("S2 (1 subtitles)"), "{format}: {e}");
        for (track, has, not) in [("S1", "one", "deux"), ("S2", "deux", "one")] {
            let o = f.export(format, json!({"track": track})).unwrap();
            let t = String::from_utf8_lossy(&f.written(format)).to_string();
            assert!(o["track"] == track && t.contains(has) && !t.replace("- one", "").replace("Title: one", "").replace(">one</ttm:title", "").contains(&format!("{not}\n")), "{format} {track}: {t}");
        }
        // a person's dialog writes the first, and is told
        let o = run_as(&f.app, "person", "interchange", json!({"op": "export", "path": f.dir.join(format!("p.{}", ext(format))), "format": format, "overwrite": true})).unwrap();
        assert!(o["track"] == "S1");
        says(&o, &["not carried over: captions of other tracks"]);
    }
}
// ------------------------------------------------------------------ A7
/// An option that a format does not take is refused: it is never written as if it had not been given.
#[test]
fn a7_an_option_is_taken_or_refused() {
    let f = film("options");
    f.still("a.png", 0.0);
    f.still("b.png", 1.0);
    for (t, at) in [("eins <b>fett</b>", 0.2), ("zwei", 1.2)] {
        let c = f.ok("subtitle", json!({"op": "add", "text": t, "at": at, "dur": 0.6}))["clips"][0].as_str().unwrap().replace("clip:", "title:");
        f.ok("param_set", json!({"target": c, "values": {"italic": true}}));
        f.ok("marker", json!({"op": "add", "at": at, "name": format!("m\u{e4}rk {t}")}));
    }
    f.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 1}, "mode": "overwrite", "at": 0, "track": "V2"}));
    let formats: Vec<String> = f.ok("interchange", json!({"op": "formats"}))["formats"].as_array().unwrap().iter().filter(|x| x["export"] == true).map(|x| x["id"].as_str().unwrap().to_string()).collect();
    let (mut bad, mut taken, mut refused) = (vec![], 0, 0);
    for format in formats.iter().filter(|x| *x != "otiod") {
        let plain = match f.export(format, json!({})) {
            Ok(o) => Film::all(&o),
            Err(e) => panic!("{format}: {e:#}"),
        };
        for (k, v) in [("from", json!(1)), ("to", json!(1)), ("track", json!("S1")), ("track", json!("V2")), ("offset", json!(3)), ("timed_for", json!("30")), ("plain_text", json!(true)), ("language", json!("de")), ("encoding", json!("utf16le"))] {
            match f.export(format, json!({k: v})) {
                Err(e) => {
                    let e = format!("{e:#}");
                    refused += 1;
                    if !e.contains(k) && !e.contains("track") && !e.contains("chosen") {
                        bad.push(format!("{format} {k}={v}: {e}"));
                    }
                }
                Ok(o) => {
                    taken += 1;
                    // (the only track there is; text that has no styles is plain already)
                    let same = Film::all(&o) == plain && !(k == "track" && o["track"] == v) && !(k == "plain_text" && ["text", "sbv", "lrc"].contains(&&**format));
                    if same {
                        bad.push(format!("{format} {k}={v}: taken, and the file is the same"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:#?}", bad.len());
    assert!(taken > 30 && refused > 60, "{taken}, {refused}");
    // in again
    let own = format!("timeline:{}", f.app.project().active_sequence);
    for (format, opts) in [("otio", ["offset", "timed_for"]), ("xmeml", ["offset", "timed_for"]), ("fcpxml", ["offset", "timed_for"]), ("edl", ["offset", "timed_for"]), ("srt", ["search", "rate"]), ("marker_csv", ["search", "timed_for"])] {
        let path = PathBuf::from(f.export(format, json!({"timeline": own})).unwrap()["files"][0].as_str().unwrap());
        for k in opts {
            let v = match k { "offset" => json!(2), "search" => json!([f.dir]), _ => json!("30") };
            let before = f.app.project();
            let e = run(&f.app, "interchange", json!({"op": "import", "path": path, "kind": format, k: v})).map(|o| panic!("{format} {k}: {o}")).unwrap_err();
            assert!(format!("{e:#}").contains(k) && f.app.project() == before, "{format} {k}: {e:#}");
        }
        f.ok("interchange", json!({"op": "import", "path": path, "kind": format}));
    }
}
// ------------------------------------------------------------------ A3
/// A transition that is off plays as a cut, and is one in a document.
#[test]
fn a3_a_transition_that_is_off_is_a_cut() {
    let f = film("off");
    f.still("a.png", 0.0);
    let (_, b) = f.still("b.png", 1.0);
    let plain: Vec<Vec<u8>> = ["edl", "xmeml", "fcpxml"].iter().map(|x| Film::all(&f.export(x, json!({})).unwrap())).collect();
    f.ok("transition", json!({"op": "set", "clip": b, "edge": "head", "type": "cross_dissolve", "dur": 0.4}));
    f.ok("transition", json!({"op": "set", "clip": b, "edge": "tail", "type": "cross_dissolve", "dur": 0.4}));
    for (x, cut) in ["edl", "xmeml", "fcpxml"].iter().zip(&plain) {
        let o = f.export(x, json!({})).unwrap();
        assert!(Film::all(&o) != *cut && !said(&o).iter().any(|w| w.contains("disabled")), "{x}: {o}");
    }
    for e in ["head", "tail"] {
        f.ok("param_set", json!({"target": format!("transition:{}.{e}", &b[5..]), "values": {"enabled": false}}));
    }
    for (x, cut) in ["edl", "xmeml", "fcpxml"].iter().zip(&plain) {
        let o = f.export(x, json!({})).unwrap();
        assert!(Film::all(&o) == *cut, "{x}: {}", String::from_utf8_lossy(&Film::all(&o)));
        says(&o, &["not carried over: disabled transitions (2×"]);
    }
    // and a marker that is off is not written
    f.ok("marker", json!({"op": "add", "at": 0.5, "name": "off", "enabled": false}));
    f.ok("marker", json!({"op": "add", "at": 0.6, "name": "on"}));
    for x in ["edl", "xmeml", "fcpxml", "otio", "marker_edl", "marker_csv"] {
        let o = f.export(x, json!({})).unwrap();
        says(&o, &["not carried over: disabled markers"]);
        if ["edl", "fcpxml", "otio", "xmeml"].contains(&x) {
            let tl = format!("timeline:{}", f.app.project().active_sequence);
            let i = f.ok("interchange", json!({"op": "import", "path": o["files"][0], "kind": x}));
            assert_eq!(i["markers"], f.app.project().active().unwrap().markers.len(), "{x}: {i}");
            assert!(i["markers"] == 1 || x == "fcpxml", "{x}: {i}");
            f.ok("timeline", json!({"op": "activate", "timeline": tl}));
        }
    }
    let o = f.export("otio", json!({})).unwrap();
    f.ok("subtitle", json!({"op": "add", "text": "t", "at": 0, "dur": 0.4}));
    let c = f.app.project().active().unwrap().subs[0].clips[0].id;
    assert!(!said(&f.export("srt", json!({})).unwrap()).iter().any(|w| w.contains("markers")), "captions have none");
    assert!(!said(&f.export("fcpxml", json!({})).unwrap()).iter().any(|w| w.contains("transforms")));
    f.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"position": [0, -20]}}));
    says(&f.export("fcpxml", json!({})).unwrap(), &["not carried over: transforms of captions"]);
    f.ok("subtitle", json!({"op": "clear", "track": "S1"}));
    let _ = o;
    // Pounce's own keep it
    let o = f.export("otio", json!({})).unwrap();
    assert!(!said(&o).iter().any(|w| w.contains("disabled transitions")));
    f.ok("interchange", json!({"op": "import", "path": o["files"][0]}));
    let p = f.app.project();
    assert!(p.active().unwrap().video[0].clips.last().unwrap().head.as_ref().is_some_and(|t| t.off));
}
// ------------------------------------------------------------------ A4
fn mean(app: &App, at: f64) -> Value {
    ok(app, "frame_get", json!({"op": "frame", "at": at, "stats": true}))["frames"][0]["stats"]["r"]["mean"].clone()
}
/// A clip that is copied into another project is graded there as it was: its group goes along, once.
#[test]
fn a4_a_group_goes_along_into_another_project() {
    let f = film("group");
    let app = &f.app;
    let (_, a) = f.still("a.png", 0.0);
    let (_, b) = f.still("b.png", 1.0);
    f.ok("grade_group", json!({"op": "add", "clips": [a, b], "name": "Look"}));
    let g = format!("group:{}", app.project().groups[0].id);
    for (side, v) in [("before", json!({"exposure": 0.7})), ("after", json!({"saturation": -70}))] {
        f.ok("grade_group", json!({"op": "grade", "group": g, "side": side}));
        let p = app.project();
        let x = if side == "before" { &p.groups[0].pre } else { &p.groups[0].post };
        f.ok("param_set", json!({"target": format!("node:{g}/{}", x.as_ref().unwrap().nodes[0].id), "values": v}));
    }
    let seen = [mean(app, 0.5), mean(app, 1.5)];
    f.ok("compound", json!({"op": "create", "clips": [b], "name": "inner"}));
    f.ok("project", json!({"op": "save_as", "path": f.dir.join("one.pounce")}));
    let c = app.project().active().unwrap().video[0].clips.last().map(|c| format!("clip:{}", c.id)).unwrap();
    f.ok("edit", json!({"op": "copy", "clips": [a, c]}));
    f.ok("project", json!({"op": "new", "name": "two", "rate": "25", "discard": true}));
    f.ok("timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [128, 72]}));
    let o = f.ok("edit", json!({"op": "paste", "at": 0}));
    assert!(o["diff"].to_string().contains("Look"), "{o}");
    let p = app.project();
    assert!(p.groups.len() == 1 && p.groups[0].name == "Look" && p.groups[0].pre.is_some() && p.groups[0].post.is_some());
    assert_eq!([mean(app, 0.5), mean(app, 1.5)], seen, "the clip and the one inside of the compound");
    // again: it is the same group; one of that name with another grade is another one
    f.ok("edit", json!({"op": "paste", "at": 4}));
    assert_eq!(app.project().groups.len(), 1);
    let n = app.project().groups[0].pre.as_ref().unwrap().nodes[0].id;
    f.ok("param_set", json!({"target": format!("node:group:{}/{n}", app.project().groups[0].id), "values": {"exposure": 0.1}}));
    f.ok("edit", json!({"op": "paste", "at": 8}));
    assert_eq!(app.project().groups.len(), 2);
    assert_eq!([mean(app, 8.5), mean(app, 9.5)], seen);
    // undone, it is gone
    while app.engine.doc.undo() {}
    assert!(app.project().groups.is_empty());
    // at home it is the one that is there
    f.ok("project", json!({"op": "open", "path": f.dir.join("one.pounce"), "discard": true}));
    f.ok("edit", json!({"op": "copy", "clips": [a]}));
    f.ok("edit", json!({"op": "paste", "at": 6}));
    let p = app.project();
    assert!(p.groups.len() == 1 && p.active().unwrap().video.iter().flat_map(|t| &t.clips).filter(|c| c.group == p.groups[0].id).count() == 2);
    assert_eq!(mean(app, 6.5), seen[0]);
}
// ------------------------------------------------------------------ A5
/// Pasting attributes says which kinds it put and what the copied clip has beside them.
#[test]
fn a5_pasted_attributes_are_named() {
    let f = film("attributes");
    (1..=60).for_each(|i| picture(&f.dir.join(format!("in/shot/s.{i:04}.png")), 0.5));
    let m = f.ok("media_import", json!({"paths": [f.dir.join("in/shot")], "as_sequence": true}))["imported"][0]["id"].as_str().unwrap().to_string();
    let put = |at: f64| f.ok("place", json!({"source": {"media": m, "in": 0.2, "duration": 0.8}, "mode": "overwrite", "at": at, "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    let (a, b) = (put(0.0), put(2.0));
    f.ok("edit", json!({"op": "copy", "clips": [a]}));
    let paste = |more: Value| {
        let mut x = json!({"op": "paste_attributes", "clips": [b]});
        more.as_object().unwrap().iter().for_each(|(k, v)| x[k] = v.clone());
        f.ok("edit", x)
    };
    let o = paste(json!({}));
    assert!(o["pasted"] == json!(["video", "audio", "effects", "grade", "pipeline", "title_style"]) && o["of"] == json!([a]) && said(&o).is_empty(), "{o}");
    let o = paste(json!({"what": ["transform"]}));
    assert!(o["pasted"] == json!(["transform"]) && said(&o).is_empty(), "{o}");
    let mut copied = |tool: &str, call: Value| {
        f.ok(tool, call);
        f.ok("edit", json!({"op": "copy", "clips": [a]}));
        let (o, s) = (paste(json!({})), paste(json!({"what": ["speed"]})));
        while f.app.engine.doc.position().0 > 4 && f.app.engine.doc.undo() {}
        (said(&o), said(&s), s)
    };
    let at = f.app.engine.doc.position().0;
    assert!(at >= 4);
    let (w, s, o) = copied("speed", json!({"op": "set", "clips": [a], "speed": 0.5, "reverse": true, "keep_duration": true}));
    assert!(w.iter().any(|w| w.contains("plays at 0.5, reversed") && w.contains("what=[\"speed\"]")) && s.is_empty() && o["pasted"] == json!(["speed"]), "{w:?} {s:?} {o}");
    let (w, s, _) = copied("speed", json!({"op": "points", "clip": a, "ripple": false, "points": [{"t": 0, "src": 0.2}, {"t": 0.4, "src": 0.4}, {"t": 0.8, "src": 1.2}]}));
    assert!([w, s].iter().all(|w| w.iter().any(|w| w.contains("has a speed ramp") && w.contains("op=points"))));
    let (w, s, _) = copied("speed", json!({"op": "freeze", "clip": a, "at": 0.4}));
    assert!([w, s].iter().all(|w| w.iter().any(|w| w.contains("is frozen") && w.contains("op=freeze"))));
    let p = run_as(&f.app, "person", "edit", json!({"op": "paste_attributes", "clips": [b]})).unwrap();
    assert!(said(&p).is_empty(), "a person sees the clip: {p}");
}
// ------------------------------------------------------------------ A8
/// What was chosen because nothing was said is in the answer: the timeline that is looked at, where angles begin, marks that are not used, a key nobody sees.
#[test]
fn a8_what_was_chosen_is_named() {
    let f = film("chosen");
    let (m, a) = f.still("a.png", 0.0);
    f.still("b.png", 1.0);
    f.ok("param_set", json!({"target": format!("node:{}/1", &a[5..]), "values": {"exposure": 0.2}}));
    let tl = format!("timeline:{}", f.app.project().active_sequence);
    let out = |n: &str| f.dir.join(n);
    for (tool, call) in [
        ("frame_get", json!({"op": "frame", "at": 0.1})),
        ("frame_get", json!({"op": "contact_sheet", "count": 2})),
        ("frame_save", json!({"op": "frame", "path": out("a.png"), "at": 0.1})),
        ("frame_save", json!({"op": "grid", "path": out("b.png"), "at": [0.1, 1.1]})),
        ("scope_read", json!({"at": 0.1})),
        ("audio_measure", json!({"op": "loudness"})),
    ] {
        if tool == "audio_measure" {
            let v: Vec<f32> = (0..96000).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
            pn_media::write_wav(&out("t.wav"), 48000, 2, 16, &v).unwrap();
            let t = f.ok("media_import", json!({"paths": [out("t.wav")]}))["imported"][0]["id"].clone();
            f.ok("place", json!({"source": {"media": t}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
        }
        let o = f.ok(tool, call.clone());
        assert_eq!(o["timeline"], tl.as_str(), "{tool} {call}: {o}");
    }
    // a key
    let p = f.app.project();
    let n = p.active().unwrap().clip(a[5..].parse().unwrap()).unwrap().grade.as_ref().unwrap().nodes[0].id;
    let key = format!("node:{}/{n}", &a[5..]);
    assert!(said(&f.ok("frame_get", json!({"op": "frame", "at": 0.1, "key": key}))).is_empty());
    says(&f.ok("frame_get", json!({"op": "frame", "at": 1.5, "key": key})), &["is not there at 00:00:01:13"]);
    f.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 0.4}, "mode": "overwrite", "at": 0.4, "track": "V2"}));
    says(&f.ok("frame_save", json!({"op": "frame", "path": out("k.png"), "at": 0.5, "key": key})), &["over clip:", "where nothing covers it"]);
    // angles, marks, the time of a match
    let o = f.ok("compound", json!({"op": "multicam", "media": [m, m], "name": "mc"}));
    assert!(o["angles"][1] == json!({"angle": 1, "media": m, "offset_s": 0.0}), "{o}");
    says(&o, &["the angles begin together"]);
    let o = f.ok("compound", json!({"op": "multicam", "media": [m, m], "name": "mc", "offsets": [0, 0.5]}));
    assert!(said(&o).is_empty() && o["angles"][1]["offset_s"] == 0.5, "{o}");
    let o = f.ok("timeline", json!({"op": "from_media", "media": [m], "name": "whole"}));
    assert!(said(&o).is_empty(), "{o}");
    f.ok("timeline", json!({"op": "activate", "timeline": tl}));
    f.ok("media_set", json!({"op": "mark", "ids": [m], "in": 0.2}));
    says(&f.ok("timeline", json!({"op": "from_media", "media": [m], "name": "marked"})), &["1 media has in and out marks", m.as_str()]);
}
// ------------------------------------------------------------------ A9
/// A preset holds values: what is animated, and what the clip has beside, is named.
#[test]
fn a9_a_preset_says_what_is_not_in_it() {
    let f = film("preset");
    let (_, a) = f.still("a.png", 0.0);
    let t = f.ok("title", json!({"op": "add", "text": "t", "at": 0, "dur": 1, "track": "V2"}))["clip"].as_str().unwrap().to_string();
    let save = |from: &str, more: Value| {
        let mut x = json!({"op": "save", "name": "p", "from": from});
        more.as_object().unwrap().iter().for_each(|(k, v)| x[k] = v.clone());
        f.ok("library", x)
    };
    let fx = f.ok("fx", json!({"op": "add", "clips": [a], "type": "gaussian_blur"}))["fx"][0].as_str().unwrap().to_string();
    f.ok("transition", json!({"op": "set", "clip": a, "edge": "tail", "type": "wipe", "dur": 0.4}));
    for (from, more) in [(&t, json!({})), (&fx, json!({})), (&a, json!({"edge": "tail"}))] {
        assert!(said(&save(from, more)).is_empty(), "{from}");
    }
    let keys = |target: &str, param: &str| f.ok("param_set", json!({"target": target, "values": {param: {"keys": [{"t": 0, "v": 10}, {"t": 0.5, "v": 20}]}}}));
    keys(&t.replace("clip:", "title:"), "size");
    keys(&fx, "radius");
    f.ok("param_set", json!({"target": t, "values": {"opacity": 40}}));
    f.ok("fx", json!({"op": "add", "clips": [t], "type": "vignette"}));
    says(&save(&t, json!({})), &["size has keys and is not in it", "the preset has what it shows, not opacity, 1 effect"]);
    // (an effect's preset has its keys since the presets hold stacks: b_fx)
    let o = save(&fx, json!({}));
    assert!(said(&o).is_empty() && o["values"]["radius"]["keys"].as_array().is_some_and(|k| k.len() == 2), "{o}");
}
/// A grade is of the space that it was made in: another one is said, where the project is given it and where a saved grade comes into it.
#[test]
fn a9_a_grade_is_of_its_working_space() {
    let f = film("space");
    let (_, a) = f.still("a.png", 0.0);
    let (_, b) = f.still("b.png", 1.0);
    let set = |s: &str| f.ok("color_manage", json!({"op": "set", "values": {"working": s}}));
    assert!(said(&set("acescct")).is_empty(), "nothing is graded");
    set("davinci-intermediate");
    f.ok("param_set", json!({"target": format!("node:{}/1", &a[5..]), "values": {"exposure": 0.4}}));
    let look = f.ok("grade", json!({"op": "save", "clip": a, "name": "look"}))["path"].clone();
    assert!(said(&f.ok("grade", json!({"op": "load", "path": look, "clips": [b]}))).is_empty());
    says(&set("acescct"), &["2 graded clips work in acescct now and were made in davinci-intermediate"]);
    says(&f.ok("grade", json!({"op": "load", "path": look, "clips": [b]})), &["saved in a project that works in davinci-intermediate", "works in acescct"]);
    f.app.engine.doc.undo();
    f.app.engine.doc.undo();
    says(&f.ok("param_set", json!({"target": "project", "values": {"working": "acescct"}})), &["2 graded clips"]);
    f.app.engine.doc.undo();
    says(&f.ok("batch", json!({"ops": [{"tool": "color_manage", "args": {"op": "set", "values": {"working": "acescct"}}}]})), &["2 graded clips"]);
    f.app.engine.doc.undo();
    // a person is not told of the grades; what alice undid and this step drops is kept and said (5fd25747a)
    let o = run_as(&f.app, "person", "color_manage", json!({"op": "set", "values": {"working": "acescct"}})).unwrap();
    assert!(said(&o).iter().all(|w| w.starts_with("the steps of agent:alice that were undone ('Batch') went with this one")) && o["kept"]["whose"] == "agent:alice", "{o}");
}
