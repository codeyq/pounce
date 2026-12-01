//! edit-chapters: markers of the timeline are chapters with a title and the time of a picture; too short ones are found, by themselves and before a
//! render; a file lists the same titles and times, and so does the text for a description. (Movies need an encoder: what one lists is tried with the writer
//! itself in pn-media, `a_movie_lists_its_chapters`; here the file is an M4A, which the same code gives its chapters.)
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
impl Kit {
    fn new(name: &str) -> Kit {
        let d = std::env::temp_dir().join(format!("pn-chapters-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let e = Engine::with(Document::new(Project::default()));
        e.sound.set_silent();
        let k = Kit { app: App::new(e), d };
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "60"}, "mode": "append"}));
        k
    }
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, v: Value, why: &str) {
        let e = self.call(tool, v.clone()).err().unwrap_or_else(|| panic!("{tool} {v} was taken"));
        assert!(e.contains(why), "{tool} {v}: {e}");
    }
    fn add(&self, at: f64, more: Value) -> String {
        let mut a = json!({"op": "add", "at": at});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        format!("marker:{}", self.ok("marker", a)["id"])
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().cloned().unwrap()
    }
    /// Titles and times of a file, as somebody else reads them too.
    fn file(&self, p: &std::path::Path) -> Vec<(f64, String)> {
        let r = self.ok("media_import", json!({"paths": [p]}));
        let l = self.ok("media_text", json!({"op": "list", "id": r["imported"][0]["id"]}));
        let list: Vec<(f64, String)> = l["chapters"].as_array().unwrap().iter().map(|c| (c["at"].as_f64().unwrap(), c["title"].as_str().unwrap().to_string())).collect();
        if let Ok(o) = std::process::Command::new("ffprobe").args(["-v", "error", "-show_chapters", "-of", "json"]).arg(p).output() {
            let v: Value = serde_json::from_slice(&o.stdout).unwrap();
            let read: Vec<(f64, String)> = v["chapters"].as_array().unwrap().iter().map(|c| (c["start_time"].as_str().unwrap().parse().unwrap(), c["tags"]["title"].as_str().unwrap_or("").to_string())).filter(|c| !c.1.is_empty()).collect();
            assert_eq!(read.len(), list.len(), "{read:?} {list:?}");
            for (a, b) in read.iter().zip(&list) {
                assert!((a.0 - b.0).abs() < 0.001 && a.1 == b.1, "{a:?} {b:?}");
            }
        }
        list
    }
}
fn told(v: &Value) -> Vec<(f64, f64, String)> {
    v["chapters"].as_array().unwrap().iter().map(|c| (c["start"].as_f64().unwrap(), c["length"].as_f64().unwrap(), c["title"].as_str().unwrap().to_string())).collect()
}
fn kinds(v: &Value) -> Vec<String> {
    v["faults"].as_array().unwrap().iter().map(|f| format!("{}{}", f["kind"].as_str().unwrap(), f["marker"].as_str().map(|m| format!(" {m}")).unwrap_or_default())).collect()
}
#[test]
fn a_marker_is_a_chapter_with_title_and_picture() {
    let k = Kit::new("role");
    let a = k.add(0.0, json!({"name": "cut", "role": "chapter", "title": " Intro ", "thumbnail": 2.0}));
    let b = k.add(20.0, json!({"name": "Arrival"}));
    let list = |k: &Kit| k.ok("marker", json!({"op": "list"}))["markers"].clone();
    assert_eq!(list(&k)[0]["chapter"]["title"], "Intro");
    assert_eq!(list(&k)[0]["chapter"]["thumbnail"]["s"], 2.0, "{}", list(&k));
    assert!(list(&k)[1]["chapter"].is_null());
    k.ok("marker", json!({"op": "set", "id": b, "role": "chapter"}));
    assert_eq!((list(&k)[1]["chapter"]["title"].as_str(), list(&k)[1]["chapter"]["thumbnail"]["f"].as_i64()), (Some("Arrival"), Some(500)), "its name, its first picture");
    // the picture goes with the marker; title and picture change by themselves
    k.ok("marker", json!({"op": "set", "id": b, "thumbnail": 24.0}));
    k.ok("marker", json!({"op": "set", "id": b, "at": 30.0}));
    k.ok("marker", json!({"op": "set", "id": b, "title": "There"}));
    let x = list(&k)[1].clone();
    assert_eq!((x["at"]["s"].as_f64(), x["chapter"]["thumbnail"]["s"].as_f64(), x["chapter"]["title"].as_str()), (Some(30.0), Some(34.0), Some("There")));
    // another role does not take what it says
    k.ok("marker", json!({"op": "set", "id": b, "role": "chapter"}));
    assert_eq!(list(&k)[1]["chapter"]["title"], "There");
    k.ok("marker", json!({"op": "set", "id": b, "role": "none"}));
    assert!(list(&k)[1]["chapter"].is_null() && list(&k)[1]["name"] == "Arrival");
    for (v, why) in [
        (json!({"op": "set", "id": b, "title": "x"}), "role=chapter makes it one"),
        (json!({"op": "set", "id": b, "thumbnail": 1}), "role=chapter makes it one"),
        (json!({"op": "set", "id": a, "role": "none", "title": "x"}), "role=chapter makes it one"),
        (json!({"op": "set", "id": a, "thumbnail": 61}), "ends at"),
        (json!({"op": "set", "id": a, "role": "scene"}), "chapter"),
        (json!({"op": "set", "id": a, "title": ""}), "title"),
        (json!({"op": "add", "at": 1, "title": "x"}), "role=chapter makes it one"),
        (json!({"op": "add", "at": 1, "clip": "V1", "role": "chapter"}), ""),
        (json!({"op": "list", "role": "chapter"}), "role"),
        (json!({"op": "chapters", "from": 5, "to": 5}), "range is empty"),
    ] {
        k.no("marker", v, why);
    }
    let clip = format!("clip:{}", k.seq().video[0].clips[0].id);
    k.no("marker", json!({"op": "add", "at": 1, "clip": clip, "role": "chapter"}), "a marker of the timeline");
    // as parameters
    k.ok("param_set", json!({"target": b, "values": {"chapter": true, "title": "P", "thumbnail": 31}}));
    let v = k.ok("param_get", json!({"target": b, "params": ["chapter", "title", "thumbnail"]}));
    assert_eq!(v["params"].as_array().unwrap().iter().map(|p| p["value"].clone()).collect::<Vec<_>>(), [json!(true), json!("P"), json!(31)], "{v}");
    k.ok("param_set", json!({"target": b, "values": {"chapter": false}}));
    k.no("param_set", json!({"target": b, "values": {"title": "x"}}), "chapter=true makes it one");
    // one step each, and what a step did is said
    let before = k.seq();
    let o = k.ok("marker", json!({"op": "set", "id": a, "title": "Opening", "thumbnail": 3.0}));
    assert!(o.to_string().contains("title") && o.to_string().contains("thumbnail"), "{o}");
    assert!(k.app.engine.doc.undo() && *k.seq() == *before);
}
#[test]
fn spacing_is_checked() {
    let k = Kit::new("spacing");
    let chapter = |k: &Kit, at: f64, t: &str| k.add(at, json!({"role": "chapter", "title": t}));
    let a = chapter(&k, 0.0, "One");
    let b = chapter(&k, 10.0, "Two");
    let c = chapter(&k, 19.96, "Three");
    let d = chapter(&k, 49.96, "Four");
    let ask = |k: &Kit, more: Value| {
        let mut v = json!({"op": "chapters"});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        k.ok("marker", v)
    };
    let v = ask(&k, json!({}));
    assert_eq!(told(&v), [(0.0, 10.0, "One".into()), (10.0, 9.96, "Two".into()), (19.96, 30.0, "Three".into()), (49.96, 10.04, "Four".into())], "{v}");
    assert_eq!((kinds(&v), v["ok"].as_bool()), (vec![format!("close {b}")], Some(false)), "ten seconds sharp are enough, a frame less is not: {v}");
    assert!(v["faults"][0]["why"].as_str().unwrap().contains("9.96 s"), "{v}");
    assert_eq!(v["text"], "0:00 One\n0:10 Two\n0:19 Three\n0:49 Four");
    assert_eq!(kinds(&ask(&k, json!({"min": "9.96"}))), Vec::<String>::new());
    assert_eq!(kinds(&ask(&k, json!({"min": "12"}))), [format!("close {a}"), format!("close {b}"), format!("close {d}")]);
    // a part of the timeline: from its beginning, to its end
    let v = ask(&k, json!({"from": 10, "to": 55}));
    assert_eq!(told(&v), [(0.0, 9.96, "Two".into()), (9.96, 30.0, "Three".into()), (39.96, 5.04, "Four".into())]);
    assert_eq!(kinds(&v), [format!("close {b}"), format!("close {d}")]);
    k.ok("timeline", json!({"op": "set_range", "in": 5, "out": 30}));
    let v = ask(&k, json!({}));
    assert_eq!((told(&v).len(), kinds(&v)), (2, vec![format!("close {b}"), "start".into(), "few".into()]), "in and out without from and to: {v}");
    assert_eq!(v["text"], "0:05 Two\n0:14 Three");
    k.ok("timeline", json!({"op": "set_range", "in": "", "out": ""}));
    // others
    k.ok("marker", json!({"op": "set", "id": c, "thumbnail": 5}));
    k.ok("param_set", json!({"target": c, "values": {"title": null}}));
    let v = ask(&k, json!({"min": 0}));
    assert_eq!(kinds(&v), [format!("untitled {c}"), format!("thumbnail {c}")], "{v}");
    assert!(!v["text"].as_str().unwrap().contains("0:19"));
    // a render says it before it writes
    let check = |k: &Kit, set: Value| {
        k.ok("render", json!({"op": "set", "job": "job:0", "preset": "master_prores", "values": set}));
        let v = k.ok("render", json!({"op": "check", "job": "job:0"}));
        v["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "chapters").cloned().collect::<Vec<_>>()
    };
    let f = check(&k, json!({"location": k.d, "chapters": true}));
    assert_eq!(f.len(), 2, "{f:?}");
    assert!(f.iter().all(|x| x["level"] == "warning" && x["count"] == 1), "{f:?}");
    assert!(f[0]["names"] == json!(["Two"]) && f[0]["at"] == json!([10.0]) && f[1]["at"] == json!([19.96]), "{f:?}");
    let f = check(&k, json!({"location": k.d, "chapters": false}));
    assert!(f.len() == 1 && f[0]["level"] == "info" && f[0]["count"] == 4, "{f:?}");
    for m in [a, b, c, d] {
        k.ok("marker", json!({"op": "remove", "id": m}));
    }
    k.add(1.0, json!({"name": "only a note"}));
    assert!(check(&k, json!({"location": k.d, "chapters": false})).is_empty(), "notes are not missed");
}
#[test]
fn a_file_lists_the_same_titles_and_times() {
    let k = Kit::new("file");
    // (longer than the list of old players holds: the track has all of it)
    let long = format!("冰川 & more {}", "a very long title ".repeat(20).trim());
    for (at, t) in [(0.0, "Intro"), (12.4, &*long), (30.04, "End")] {
        k.add(at, json!({"name": "working title", "role": "chapter", "title": t}));
    }
    k.add(20.0, json!({"name": "no chapter"}));
    let hidden = k.add(25.0, json!({"role": "chapter", "title": "hidden"}));
    k.ok("marker", json!({"op": "set", "id": hidden, "enabled": false}));
    k.add(40.0, json!({"role": "chapter"}));
    for (name, set) in [("all", json!({})), ("part", json!({"from": 12, "to": 35}))] {
        let mut ask = json!({"op": "chapters"});
        ask.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
        let v = k.ok("marker", ask);
        let want: Vec<(f64, String)> = told(&v).into_iter().filter(|c| !c.2.is_empty()).map(|c| (c.0, c.2)).collect();
        let p = k.d.join(format!("{name}.m4a"));
        let mut add = json!({"op": "add", "path": p, "settings": {"kind": "audio_only", "chapters": true}});
        add.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
        let o = k.ok("render", add);
        let w = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        assert_eq!(w["state"], "done", "{w}");
        let got = k.file(&p);
        assert_eq!(got.len(), want.len(), "{got:?} {want:?}");
        for (a, b) in got.iter().zip(&want) {
            assert!((a.0 - b.0).abs() < 0.001 && a.1 == b.1, "{a:?} {b:?}");
        }
        assert_eq!(got.len(), if name == "all" { 3 } else { 2 }, "{got:?}");
    }
    // not asked for: none
    let p = k.d.join("none.m4a");
    let o = k.ok("render", json!({"op": "add", "path": p, "settings": {"kind": "audio_only"}}));
    assert_eq!(k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}))["state"], "done");
    assert!(k.file(&p).is_empty());
    // and back: the chapters of a file are chapters of a timeline
    let m = k.ok("media_import", json!({"paths": [k.d.join("all.m4a")]}));
    let id = m["imported"][0]["id"].as_str().or(m["existing"][0].as_str()).unwrap().to_string();
    k.ok("timeline", json!({"op": "create", "name": "U", "rate": "25", "size": [64, 36]}));
    k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
    k.ok("media_text", json!({"op": "markers", "id": id}));
    let v = k.ok("marker", json!({"op": "chapters"}));
    assert_eq!(told(&v).into_iter().map(|c| (c.0, c.2)).collect::<Vec<_>>(), [(0.0, "Intro".into()), (12.4, long), (30.04, "End".into())]);
    assert!(k.seq().markers.iter().all(|m| m.chapter.is_some()));
}
