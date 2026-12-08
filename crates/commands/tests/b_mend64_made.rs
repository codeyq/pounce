//! b-mend64, ai-provenance ("record AI operations per clip"): what an agent made and the person saves as a picture, a template or captions names that agent where it comes back; what
//! is the person's own in the same film names nobody.
mod common;
use common::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn go(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn agent(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// Three stills, a second each; the agent graded the first.
fn film(name: &str) -> Kit {
    let k = empty(name);
    go(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [128, 72]}));
    go(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [128, 72]}));
    for i in 0..3 {
        let f = k.dir.join(format!("own{i}.png"));
        let img = pn_media::Image { w: 64, h: 36, px: vec![[0.2 + 0.2 * i as f32, 0.4, 0.4, 1.0]; 64 * 36], color_space: "srgb".into() };
        std::fs::write(&f, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        let m = go(&k, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        go(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    }
    let c = k.p().active().unwrap().video[0].clips[0].id;
    agent(&k, "grade", json!({"op": "cdl_set", "clips": [format!("clip:{c}")], "slope": [1.4, 1.0, 0.7], "offset": [0.02, 0.0, -0.02], "power": [0.9, 1.0, 1.1], "sat": 1.3}));
    k
}
fn other(k: &Kit) {
    k.run_as(&PERSON, "project", json!({"op": "new", "name": "Other", "discard": true})).unwrap();
    go(k, "timeline", json!({"op": "create", "name": "Own", "rate": "24", "size": [128, 72]}));
}
fn named(k: &Kit) -> Vec<String> {
    let p = k.p();
    let s = p.active().unwrap();
    by_ai::read(&p, s, (pn_base::Time::ZERO, pn_base::Time::from_secs(60.0)), &mut |_, _| {}).into_iter().map(|x| x.0).collect()
}
/// Media of the open project by name, and whether an agent is named on each.
fn media(k: &Kit) -> Vec<(String, bool)> {
    let mut v: Vec<_> = k.p().media.values().map(|m| (m.name.clone(), m.by_ai.contains_key("t"))).collect();
    v.sort();
    v
}
/// A frame of what the agent graded, one of what they did not touch, a sheet of both; stills of a list; by a folder, under other names, beside the person's own.
#[test]
fn frames_that_are_saved_are_whose_they_show() {
    let _home = pn_base::Home::new();
    let k = film("bm64-frames");
    let d = k.dir.join("out");
    std::fs::create_dir_all(&d).unwrap();
    go(&k, "frame_save", json!({"op": "frame", "at": "0.5s", "path": d.join("agents.png")}));
    go(&k, "frame_save", json!({"op": "frame", "at": "1.5s", "path": d.join("own.png")}));
    go(&k, "frame_save", json!({"op": "grid", "at": ["0.5s", "1.5s"], "width": 256, "path": d.join("sheet.jpg")}));
    go(&k, "still_export", json!({"op": "times", "at": ["0.25s", "2.5s"], "folder": d.join("stills")}));
    // (an agent that saves a frame of the person's has made nothing of it)
    agent(&k, "frame_save", json!({"op": "frame", "at": "2.5s", "path": d.join("saved by the agent.png")}));
    std::fs::copy(d.join("agents.png"), d.join("renamed.png")).unwrap();
    let mut changed = std::fs::read(d.join("agents.png")).unwrap();
    let n = changed.len();
    changed[n / 2] ^= 1;
    changed[40] ^= 1;
    std::fs::write(d.join("changed.png"), changed).unwrap();
    std::fs::copy(k.dir.join("own1.png"), d.join("a picture.png")).unwrap();
    let stills: Vec<String> = { let mut v: Vec<_> = std::fs::read_dir(d.join("stills")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(); v.sort(); v };
    assert_eq!(stills.len(), 2, "{stills:?}");
    other(&k);
    let _ = k.run_as(&PERSON, "media_import", json!({"paths": [d]})).unwrap();
    let seen = media(&k);
    for (name, is) in [("agents.png", true), ("own.png", false), ("sheet.jpg", true), ("renamed.png", true), ("a picture.png", false), ("saved by the agent.png", false), (&stills[0], true), (&stills[1], false)] {
        assert_eq!(seen.iter().find(|x| x.0 == name).map(|x| x.1), Some(is), "{name}: {seen:?}");
    }
    // taken back and made again, it is so again
    go(&k, "history", json!({"op": "undo"}));
    assert!(k.p().media.is_empty());
    go(&k, "history", json!({"op": "redo"}));
    assert_eq!(media(&k), seen);
    // in the film
    let id = |name: &str| k.p().media.values().find(|m| m.name == name).map(|m| format!("media:{}", m.id)).unwrap();
    go(&k, "place", json!({"source": {"media": id("own.png"), "duration": 1}, "mode": "append"}));
    assert!(named(&k).is_empty(), "{:?}", named(&k));
    go(&k, "place", json!({"source": {"media": id("renamed.png"), "duration": 1}, "mode": "append"}));
    assert_eq!(named(&k), ["t"]);
}
/// Captions of the person's in a film of which an agent graded something: nobody is named by either way; the agent's captions are theirs.
#[test]
fn captions_are_whose_they_are() {
    for tool in ["subtitle", "interchange"] {
        for who in ["person", "agent:t"] {
            let _home = pn_base::Home::new();
            let k = film(&format!("bm64-captions-{tool}-{}", who.len()));
            k.run_as(&Ctx { actor: who, ..Ctx::none() }, "subtitle", json!({"op": "add", "at": "1s", "dur": "1s", "text": "said"})).unwrap();
            let f = k.dir.join("x.srt");
            go(&k, tool, json!({"op": "export", "path": f}));
            other(&k);
            go(&k, "interchange", json!({"op": "import", "path": f}));
            assert_eq!(named(&k), if who == "person" { vec![] } else { vec!["t".to_string()] }, "{tool} {who}");
        }
    }
}
/// A template of a composition, as a file.
#[test]
fn a_template_of_a_composition_names_its_agent() {
    for mine in [true, false] {
        let _home = pn_base::Home::new();
        let k = film(&format!("bm64-comp-{mine}"));
        let c = k.p().active().unwrap().video[0].clips[1].id;
        let t = k.run_as(&Ctx { actor: if mine { "person" } else { "agent:t" }, ..Ctx::none() }, "title", json!({"op": "add", "at": "1s", "dur": "1s", "text": "Who wrote it", "values": {"size": 20}})).unwrap();
        let id = t["clip"].as_str().or(t["id"].as_str()).unwrap().to_string();
        let _ = c;
        let f = k.dir.join("a folder");
        std::fs::create_dir_all(&f).unwrap();
        go(&k, "title", json!({"op": "template_save", "clip": id, "name": "Mine", "path": f.join("x.pouncetemplate")}));
        std::fs::rename(f.join("x.pouncetemplate"), f.join("y.pouncetemplate")).unwrap();
        other(&k);
        go(&k, "title", json!({"op": "template_apply", "path": f.join("y.pouncetemplate"), "at": "0s"}));
        assert_eq!(named(&k), if mine { vec![] } else { vec!["t".to_string()] });
    }
}
