//! One film on storage that several computers share: the commands. Two sessions of their own on one file; who is there, what is locked, what others have saved.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;

fn generator(k: &Kit, g: &str, at: i64) -> String {
    k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": "25f"}, "mode": "overwrite", "at": format!("{at}f"), "track": "V1"}))["video"][0].as_str().unwrap().to_string()
}
/// A film that Ann shares, with two timelines and two bins; and Bo, who has opened it.
fn two(name: &str) -> (Kit, Kit, PathBuf) {
    let a = empty(name);
    let f = a.dir.join("film.pounce");
    a.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    a.ok("media_set", json!({"op": "bin_create", "name": "Day 1"}));
    a.ok("timeline", json!({"op": "create", "name": "Scene", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    generator(&a, "solid", 0);
    a.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    generator(&a, "smpte_bars", 0);
    generator(&a, "noise", 50);
    a.ok("project", json!({"op": "save"}));
    assert!(a.no("collab", json!({"op": "lock", "objects": ["bin:1"]})).contains("not shared"));
    assert!(a.ok("collab", json!({"op": "list"}))["sharing"].is_null());
    let o = a.ok("collab", json!({"op": "share", "name": "Ann"}));
    assert!(o["note"].as_str().unwrap().contains("undo does not go behind"), "{o}");
    let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
    let o = b.ok("project", json!({"op": "open", "path": f}));
    assert!(o["read_only"].is_null(), "it can be worked on here: {o}");
    b.ok("collab", json!({"op": "share", "name": "Bo"}));
    (a, b, f)
}
fn line(k: &Kit, name: &str) -> String {
    format!("timeline:{}", k.p().sequences.values().find(|s| s.name == name).unwrap().id)
}
fn clips(k: &Kit, name: &str) -> Vec<String> {
    k.p().sequences.values().find(|s| s.name == name).unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect()
}
fn bo() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
#[test]
fn locks_hold_against_everybody_else() {
    let (a, b, _f) = two("sharing-locks");
    let l = a.ok("collab", json!({"op": "list"}));
    let who: Vec<&str> = l["sharing"]["present"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert!(who.len() == 2 && who.contains(&"Ann") && who.contains(&"Bo"), "{l}");
    b.ok("collab", json!({"op": "say", "note": "grading Cut"}));
    assert!(a.ok("collab", json!({"op": "list"}))["sharing"]["present"].to_string().contains("grading Cut"));
    let (cut, scene) = (line(&a, "Cut"), line(&a, "Scene"));
    let (c, d) = (clips(&a, "Cut"), clips(&a, "Scene"));
    let bin = format!("bin:{}", a.p().bins.iter().find(|b| b.name == "Day 1").unwrap().id);
    a.ok("collab", json!({"op": "lock", "objects": [scene, c[0]]}));
    std::thread::sleep(std::time::Duration::from_millis(2600));
    let e = b.no("collab", json!({"op": "lock", "objects": [cut, scene]}));
    assert!(e.contains("is locked by Ann"), "{e}");
    let l = b.ok("collab", json!({"op": "list"}));
    assert_eq!(l["sharing"]["locks"].as_array().unwrap().len(), 2, "all or none: {l}");
    // a clip: itself; not what lies beside it
    let edit = |k: &Kit, who: &Ctx, tool: &str, v: Value| k.run_as(who, tool, v).map_err(|e| format!("{e:#}"));
    for who in [Ctx { actor: "agent:x", ..Ctx::none() }, bo()] {
        for (tool, v) in [
            ("param_set", json!({"target": c[0], "values": {"opacity": 10}})),
            ("edit", json!({"op": "move", "clips": [c[0]], "dt": "5f"})),
            ("edit", json!({"op": "delete", "clips": [c[0]]})),
            ("param_set", json!({"target": d[0], "timeline": scene, "values": {"opacity": 10}})),
            ("timeline", json!({"op": "rename", "timeline": scene, "name": "x"})),
            ("timeline", json!({"op": "delete", "timeline": scene})),
            ("batch", json!({"ops": [{"tool": "param_set", "args": {"target": c[1], "values": {"opacity": 10}}}, {"tool": "param_set", "args": {"target": c[0], "values": {"opacity": 10}}}]})),
        ] {
            let was = b.p();
            let e = edit(&b, &who, tool, v.clone()).unwrap_err();
            assert!(e.contains("is locked by Ann") && e.contains("nothing was changed"), "{tool} {v}: {e}");
            assert_eq!(*b.p(), *was);
        }
    }
    b.ok("param_set", json!({"target": c[1], "values": {"opacity": 30}}));
    a.ok("param_set", json!({"target": c[0], "values": {"opacity": 20}}));
    a.ok("param_set", json!({"target": d[0], "timeline": scene, "values": {"opacity": 20}}));
    // a bin: what is in it
    a.ok("collab", json!({"op": "lock", "objects": [bin]}));
    std::thread::sleep(std::time::Duration::from_millis(2600));
    for v in [json!({"op": "bin_rename", "bin": bin, "name": "x"}), json!({"op": "bin_move", "ids": [cut], "bin": bin}), json!({"op": "bin_remove", "bin": bin})] {
        let e = b.no("media_set", v.clone());
        assert!(e.contains("'Day 1' is locked by Ann"), "{v}: {e}");
    }
    assert_eq!(a.ok("collab", json!({"op": "unlock", "objects": [scene]}))["unlocked"], 1);
    assert!(a.no("collab", json!({"op": "unlock", "objects": [scene]})).contains("is not locked"));
    std::thread::sleep(std::time::Duration::from_millis(2600));
    b.ok("param_set", json!({"target": d[0], "timeline": scene, "values": {"opacity": 40}}));
    assert_eq!(a.ok("collab", json!({"op": "unlock"}))["unlocked"], 2);
    for x in ["track:V1", "clip:9999", "x", "project:"] {
        a.no("collab", json!({"op": "lock", "objects": [x]}));
    }
    assert!(a.no("collab", json!({"op": "unshare"})).contains("Bo"));
    b.ok("project", json!({"op": "new", "name": "away"}));
    a.ok("collab", json!({"op": "unshare"}));
}
#[test]
fn what_others_saved_comes_in_with_a_word() {
    let (a, b, f) = two("sharing-refresh");
    let c = clips(&a, "Cut");
    a.ok("param_set", json!({"target": c[0], "values": {"opacity": 20}}));
    a.ok("project", json!({"op": "save"}));
    let l = b.ok("collab", json!({"op": "list"}));
    assert!(l["sharing"]["note"].as_str().unwrap().contains("collab(op=refresh)"), "{l}");
    b.ok("param_set", json!({"target": c[1], "values": {"opacity": 30}}));
    let o = b.ok("collab", json!({"op": "refresh"}));
    assert!(o["changed"] == true && o["diff"].to_string().contains("20"), "{o}");
    let opacity = |k: &Kit, i: usize| k.p().sequences.values().find(|s| s.name == "Cut").unwrap().video[0].clips[i].video.float(schemas::clip_video(), "opacity", Time::ZERO);
    assert_eq!((opacity(&b, 0), opacity(&b, 1)), (20.0, 30.0));
    // undo takes back one's own from under it, and nothing of theirs; a jump does not go behind it
    let here = b.app.engine.doc.position().0;
    let o = b.ok("history", json!({"op": "undo"}));
    assert_eq!((opacity(&b, 0), opacity(&b, 1)), (20.0, 100.0), "{o}");
    let e = b.no("history", json!({"op": "jump", "index": 0}));
    assert!(e.contains("undo does not go behind it"), "{e}");
    b.ok("history", json!({"op": "jump", "index": here}));
    assert_eq!((opacity(&b, 0), opacity(&b, 1)), (20.0, 30.0));
    b.ok("project", json!({"op": "save"}));
    // both changed one
    a.ok("collab", json!({"op": "refresh"}));
    a.ok("param_set", json!({"target": c[0], "values": {"opacity": 50}}));
    a.ok("project", json!({"op": "save"}));
    b.ok("param_set", json!({"target": c[0], "values": {"opacity": 60}}));
    let e = b.no("project", json!({"op": "save"}));
    assert!(e.contains(&c[0]) && e.contains("nothing was written"), "{e}");
    let o = b.ok("collab", json!({"op": "refresh"}));
    assert_eq!((&o["done"], o["conflicts"].as_array().unwrap().len()), (&json!(false), 1), "{o}");
    let key = o["conflicts"][0]["key"].as_str().unwrap().to_string();
    for v in [json!({"op": "refresh", "prefer": "both"}), json!({"op": "refresh", "resolve": {key.clone(): "b"}})] {
        b.no("collab", v);
    }
    let o = b.ok("collab", json!({"op": "refresh", "resolve": {key.clone(): "theirs", "clip:99999": "mine"}}));
    assert_eq!(o["no_conflict"], json!(["clip:99999"]), "{o}");
    assert_eq!(o["settled"][0], json!({"key": key, "holds": "theirs"}), "{o}");
    assert_eq!(opacity(&b, 0), 50.0);
    b.ok("project", json!({"op": "save"}));
    assert_eq!(b.ok("collab", json!({"op": "refresh"}))["note"], "nobody has saved since");
    // it is opened by somebody who does not share it: they find it open
    let q = serialize::load_project(&f).unwrap();
    assert!(validate::validate(&q).is_empty());
}
