//! Sounds that come with Pounce (`sound_library`): they are found, laid on the timeline, and go with the project; `accent` lays them where something moves.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn film(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180]}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("Film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [320, 180]}));
    for g in ["smpte_bars", "gradient", "grid", "ramp"] {
        k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
    }
    k
}
fn sounds(k: &Kit) -> Vec<(String, f64, f64)> {
    let p = k.p();
    let mut v: Vec<(String, f64, f64)> = p.active().unwrap().audio.iter().flat_map(|t| &t.clips).filter_map(|c| Some((p.media.get(&c.media)?.name.clone(), c.start.secs(), c.end().secs()))).collect();
    v.sort_by(|a, b| a.1.total_cmp(&b.1));
    v
}
/// They are there from the start, under both of their names; one who takes their folder out of the library does not get it again.
#[test]
fn they_are_there_from_the_start() {
    let _home = pn_base::Home::new();
    let k = film("sounds-own");
    // a rehearsal leaves the library as it was
    for a in [json!({"op": "state", "dry_run": true}), json!({"op": "search", "text": "whoosh", "dry_run": true}), json!({"op": "add", "sound": "ding", "at": 1, "dry_run": true})] {
        let _ = k.run("sound_library", a);
        assert!(!pn_engine::sounds::own_dir().exists());
    }
    let o = k.ok("sound_library", json!({"op": "state"}));
    let here = o["folders"].as_array().unwrap().iter().find(|f| f.as_str().unwrap().ends_with("Sound/Pounce")).unwrap_or_else(|| panic!("{o}")).clone();
    for (text, id) in [("whoosh", "whoosh"), ("嗖", "swish"), ("快门", "shutter"), ("rain", "rain"), ("键盘", "typing"), ("心跳", "heart"), ("重击", "hit")] {
        let o = k.ok("sound_library", json!({"op": "search", "text": text}));
        assert!(o["sounds"].as_array().unwrap().iter().any(|s| s["sound"] == id), "{text}: {o}");
    }
    k.ok("sound_library", json!({"op": "forget", "path": here}));
    let o = k.ok("sound_library", json!({"op": "state"}));
    assert!(!o["folders"].as_array().unwrap().contains(&here), "{o}");
}
/// One is laid where it is loudest; its file lies beside the project, once; a rehearsal writes nothing.
#[test]
fn one_is_laid_on_the_timeline() {
    let k = film("sounds-add");
    let dir = k.dir.join("Sounds");
    k.ok("sound_library", json!({"op": "add", "sound": "ding", "at": "2s", "dry_run": true}));
    assert!(!dir.exists());
    let o = k.ok("sound_library", json!({"op": "add", "sound": "whoosh", "at": "4s", "sync": "peak"}));
    assert!(o["peak_s"].as_f64().unwrap() > 0.2, "{o}");
    k.ok("sound_library", json!({"op": "add", "sound": "Whoosh", "at": "8s"}));
    k.ok("sound_library", json!({"op": "add", "sound": "叮", "at": "12s"}));
    let files: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(files.len(), 2, "{files:?}");
    let p = k.p();
    assert!(p.media.values().all(|m| Path::new(&m.path).starts_with(&dir)), "{:?}", p.media.values().map(|m| &m.path).collect::<Vec<_>>());
    assert_eq!(sounds(&k).len(), 3);
    assert!(k.no("sound_library", json!({"op": "add", "sound": "quack"})).contains("whoosh"), "says which there are");
    assert_eq!(validate::validate(&k.p()), Vec::<String>::new());
    // what is imported from their folder goes with the project too
    let f = pn_engine::sounds::own_ready(pn_engine::sounds::own_named("pop").unwrap()).unwrap();
    let o = k.ok("media_import", json!({"paths": [f]}));
    let m = &k.p().media[&pn_commands::id_of(&o["imported"][0]["id"]).unwrap()].path.clone();
    assert!(Path::new(m).starts_with(&dir), "{m}");
}
/// What moves is heard, what fades is not; once, whatever is done; on a track of their own; one step takes them back.
#[test]
fn what_moves_is_heard() {
    let k = film("sounds-accent");
    let c: Vec<Id> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    let o = k.ok("sound_library", json!({"op": "accent"}));
    assert!(o["placed"].as_array().unwrap().is_empty() && o["note"].as_str().unwrap().contains("silent"), "{o}");
    for (i, kind) in [(1, "push"), (2, "cross_dissolve"), (3, "whip_pan")] {
        k.ok("transition", json!({"op": "set", "edits": [format!("clip:{}.head", c[i])], "type": kind, "dur": if i == 1 { "1s" } else { "8f" }}));
    }
    k.ok("title", json!({"op": "add", "text": "Boom", "at": "5s", "dur": "2s", "preset": "impact"}));
    k.ok("title", json!({"op": "add", "text": "quiet", "at": "9s", "dur": "2s", "preset": "basic"}));
    k.ok("title", json!({"op": "add", "text": "2026", "at": "14s", "dur": "1.5s", "preset": "typewriter"}));
    let (was, dry) = (k.p(), k.ok("sound_library", json!({"op": "accent", "dry_run": true})));
    assert_eq!(*k.p(), *was, "{dry}");
    let o = k.ok("sound_library", json!({"op": "accent"}));
    let said: Vec<(&str, &str)> = o["placed"].as_array().unwrap().iter().map(|x| (x["sound"].as_str().unwrap(), x["at"].as_str().unwrap())).collect();
    assert_eq!(said.iter().map(|s| s.0).collect::<Vec<_>>(), ["whoosh", "hit", "swish", "typing"], "{o}");
    let p = k.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let tracks: Vec<&TrackRef> = p.active().unwrap().audio.iter().filter(|t| t.clips.iter().any(|c| c.media != 0)).collect();
    assert!(tracks.iter().all(|t| t.name == "SFX"), "{:?}", tracks.iter().map(|t| &t.name).collect::<Vec<_>>());
    // (the push is in the middle of the cut at 4 s: the whoosh is loudest there)
    let v = sounds(&k);
    let w = v.iter().find(|s| s.0.starts_with("Whoosh")).unwrap();
    assert!(w.1 > 3.0 && w.1 < 4.0 && w.2 > 4.0, "{v:?}");
    let t = v.iter().find(|s| s.0.starts_with("Typing")).unwrap();
    assert!((t.1 - 14.0).abs() < 0.05 && t.2 - t.1 < 1.4, "{v:?}");
    // again: nothing more
    let again: Value = k.ok("sound_library", json!({"op": "accent"}));
    assert!(again["placed"].as_array().unwrap().is_empty() && again["had"] == 4, "{again}");
    assert_eq!(sounds(&k).len(), 4);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(sounds(&k).len(), 0);
    let o = k.ok("sound_library", json!({"op": "accent", "on": ["titles"], "volume": -20}));
    assert_eq!(o["placed"].as_array().unwrap().len(), 2, "{o}");
    assert!(k.no("sound_library", json!({"op": "accent", "on": ["cuts"]})).contains("neither"));
}
