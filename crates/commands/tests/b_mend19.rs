//! Mends of what judge eighteen found : every door that gives up what a person made and did not save goes through one check; what
//! comes back from a backup two deep. Folders: target/scratch/exchange (common), nothing is removed elsewhere.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};

fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
fn bins(k: &Kit) -> Vec<String> {
    k.p().bins.iter().map(|b| b.name.clone()).collect()
}
/// Every door that gives up what the person made and did not save: an agent is refused, told whose it is, and nothing changes; with their word (`discard`) what
/// is given up is a state of the film first. The person decides on their own.
#[test]
fn every_door_asks_whose_it_is() {
    let k = empty("m19-doors");
    let f = k.dir.join("Film.pounce");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("project", json!({"op": "save"}));
    k.ok("media_set", json!({"op": "bin_create", "name": "saved"}));
    k.ok("project", json!({"op": "save"}));
    let other = k.dir.join("Other.pounce");
    k.ok("project", json!({"op": "save_copy", "path": other}));
    let v = k.ok("project", json!({"op": "versions"}))["versions"][0]["id"].clone();
    assert!(v.is_string(), "{v}");
    let doors: Vec<(&str, Value)> = vec![
        ("revert", json!({"op": "revert"})),
        ("open", json!({"op": "open", "path": other})),
        ("new", json!({"op": "new", "name": "N"})),
        ("close", json!({"op": "close"})),
        ("restore", json!({"op": "restore", "path": v})),
    ];
    for (door, call) in doors {
        k.run_as(&person(), "project", json!({"op": "open", "path": f, "discard": true})).unwrap();
        let name = format!("the person's, before {door}");
        k.run_as(&person(), "media_set", json!({"op": "bin_create", "name": name})).unwrap();
        let was = k.p();
        let e = format!("{:#}", k.run("project", call.clone()).unwrap_err());
        assert!(e.contains("the person made here and did not save") && e.contains("discard=true"), "{door}: {e}");
        assert!(k.p().is_as(&was), "{door}: nothing changes");
        let mut with = call.clone();
        with["discard"] = json!(true);
        let o = k.ok("project", with);
        assert!(!bins(&k).contains(&name), "{door}: {o}");
        let states = k.run_as(&person(), "project", json!({"op": "versions", "path": f})).unwrap();
        let there = |s: &Value| s["path"].as_str().is_some_and(|p| String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).contains(&name));
        assert!(states["versions"].as_array().unwrap().iter().any(there), "{door}: among the states of the film: {o}");
    }
    // the person decides on their own
    k.run_as(&person(), "project", json!({"op": "open", "path": f, "discard": true})).unwrap();
    k.run_as(&person(), "media_set", json!({"op": "bin_create", "name": "mine"})).unwrap();
    k.run_as(&person(), "project", json!({"op": "revert"})).unwrap();
    assert!(!bins(&k).contains(&"mine".to_string()));
}
/// Closing the one that is worked in while another is open beside it is the same door.
#[test]
fn closing_beside_another_asks_too() {
    let k = empty("m19-close-beside");
    let f = k.dir.join("Film.pounce");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("project", json!({"op": "save"}));
    let other = k.dir.join("Other.pounce");
    k.ok("project", json!({"op": "save_copy", "path": other}));
    k.run_as(&person(), "media_set", json!({"op": "bin_create", "name": "the person's"})).unwrap();
    k.ok("project", json!({"op": "open", "path": other, "beside": true}));
    k.ok("project", json!({"op": "activate", "id": f}));
    assert!(bins(&k).contains(&"the person's".to_string()));
    let e = format!("{:#}", k.run("project", json!({"op": "close"})).unwrap_err());
    assert!(e.contains("the person made here and did not save"), "{e}");
    assert!(bins(&k).contains(&"the person's".to_string()));
    let o = k.ok("project", json!({"op": "close", "discard": true}));
    assert!(o["kept"]["path"].as_str().is_some_and(|p| String::from_utf8_lossy(&std::fs::read(p).unwrap()).contains("the person's")), "{o}");
}
/// A merge into what is open where b takes the place of what the person made and did not save: asked, and with their word kept as a state.
#[test]
fn a_merge_into_what_is_open_asks() {
    let k = empty("m19-merge");
    let f = k.dir.join("One.pounce");
    k.ok("project", json!({"op": "new", "name": "One", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("media_set", json!({"op": "bin_create", "name": "first"}));
    k.ok("project", json!({"op": "save"}));
    let (base, b) = (k.dir.join("base.pounce"), k.dir.join("b.pounce"));
    std::fs::copy(&f, &base).unwrap();
    std::fs::copy(&f, &b).unwrap();
    let bin = format!("bin:{}", k.p().bins[0].id);
    k.ok("project", json!({"op": "open", "path": b}));
    k.ok("media_set", json!({"op": "bin_rename", "bin": bin, "name": "of b"}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "open", "path": f}));
    k.run_as(&person(), "media_set", json!({"op": "bin_rename", "bin": bin, "name": "the person's"})).unwrap();
    let call = json!({"op": "merge", "base": base, "b": b, "prefer": "b"});
    let e = format!("{:#}", k.run("project", call.clone()).unwrap_err());
    assert!(e.contains("is the unsaved work of person") && bins(&k) == ["the person's"], "{e}");
    // what does not take the person's place needs no word
    k.ok("project", json!({"op": "merge", "base": base, "b": b, "prefer": "a"}));
    assert_eq!(bins(&k), ["the person's"]);
    let mut with = call;
    with["discard"] = json!(true);
    let o = k.ok("project", with);
    assert!(bins(&k) == ["of b"] && o["kept"].as_array().is_some_and(|l| !l.is_empty()), "{o}");
}
// ------------------------------------------------------------------ what comes back from a backup
fn picture(f: &std::path::Path, c: [f32; 3]) {
    let i = pn_media::Image { w: 16, h: 16, px: vec![[c[0], c[1], c[2], 1.0]; 256], color_space: "srgb".into() };
    pn_media::save_image(f, &i, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
/// A compound clip in a compound clip, of a medium in a bin in a bin, all of it gone since a backup: taken over, everything that came back is named, and the medium
/// lies where it lay, in its bins, which came back with it.
#[test]
fn what_comes_back_is_named_and_lies_where_it_lay() {
    let k = empty("m19-deep");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [64, 36], "path": k.dir.join("film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    let s = k.p().active().unwrap().id;
    k.ok("media_set", json!({"op": "bin_create", "name": "Day"}));
    let day = format!("bin:{}", k.p().bins.iter().find(|b| b.name == "Day").unwrap().id);
    k.ok("media_set", json!({"op": "bin_create", "name": "Morning", "parent": day}));
    let morning = format!("bin:{}", k.p().bins.iter().find(|b| b.name == "Morning").unwrap().id);
    let f = k.dir.join("deep.png");
    picture(&f, [0.7, 0.4, 0.1]);
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "bin_move", "ids": [m], "bin": morning}));
    let c = k.ok("place", json!({"source": {"media": m, "duration": "25f"}, "mode": "overwrite", "at": "0f", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
    k.ok("compound", json!({"op": "create", "clips": [c], "name": "Inner"}));
    let inner = format!("clip:{}", k.p().sequences[&s].video[0].clips[0].id);
    k.ok("compound", json!({"op": "create", "clips": [inner], "name": "Outer"}));
    let copy = k.dir.join("backup.pounce");
    k.ok("project", json!({"op": "save_copy", "path": copy}));
    let nested: Vec<Id> = k.p().sequences.keys().copied().filter(|i| *i != s).collect();
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{}", k.p().sequences[&s].video[0].clips[0].id)]}));
    for _ in 0..2 {
        for t in &nested {
            let _ = k.run("timeline", json!({"op": "delete", "timeline": format!("timeline:{t}")}));
        }
    }
    k.ok("media_set", json!({"op": "remove", "ids": [m]}));
    for b in [&morning, &day] {
        let _ = k.run("media_set", json!({"op": "bin_remove", "bin": b}));
    }
    assert!(k.p().bins.is_empty() && k.p().media.is_empty() && k.p().sequences.len() == 1);
    let o = k.ok("timeline", json!({"op": "merge", "timeline": format!("timeline:{s}"), "from": format!("timeline:{s}@{}", copy.display())}));
    let said = o["came_back"].to_string();
    for n in ["timeline 'Outer'", "timeline 'Inner'", "media 'deep.png'", "bin 'Day'", "bin 'Morning'"] {
        assert!(said.contains(n), "{n}: {o}");
    }
    let p = k.p();
    let x = p.media.values().next().unwrap();
    let bin = p.bins.iter().find(|b| b.id == x.bin).expect("in its bin");
    let up = p.bins.iter().find(|b| b.id == bin.parent).expect("in the bin around it");
    assert_eq!((bin.name.as_str(), up.name.as_str(), p.bins.len()), ("Morning", "Day", 2));
    assert!(validate::validate(&p).is_empty());
    k.ok("history", json!({"op": "undo"}));
    assert!(k.p().bins.is_empty() && k.p().media.is_empty(), "one step");
}
// ------------------------------------------------------------------ locked with the keychain
/// A code of 88 characters that is not the film's goes into no keychain; the film's opens it.
#[test]
fn only_the_films_code_is_kept() {
    sealed::keep_keys_here();
    let k = empty("m19-code");
    let f = k.dir.join("Secret.pounce");
    k.ok("project", json!({"op": "new", "name": "Secret", "rate": "25", "size": [64, 36], "path": f}));
    let o = k.run_as(&person(), "project", json!({"op": "seal"})).unwrap();
    let code = o["recovery"].as_str().unwrap().to_string();
    k.ok("project", json!({"op": "new", "name": "x"}));
    let (other, other_code) = sealed::new_key("other").unwrap();
    sealed::forget_keys();
    let e = format!("{:#}", k.run("project", json!({"op": "open", "path": f, "recovery": other_code})).unwrap_err());
    assert!(e.contains("is not that of") && sealed::recovery(&other).is_err(), "{e}");
    let e = format!("{:#}", k.run("project", json!({"op": "open", "path": k.dir.join("nothing.pounce"), "recovery": code})).unwrap_err());
    assert!(!e.is_empty() && sealed::recovery(&other).is_err());
    k.ok("project", json!({"op": "open", "path": f, "recovery": code}));
    assert_eq!(k.p().name, "Secret");
}
/// What is only looked at is taken over by nobody: no lock is put beside it.
#[test]
fn what_is_looked_at_is_not_taken_over() {
    let k = empty("m19-look");
    let f = k.dir.join("One.pounce");
    k.ok("project", json!({"op": "new", "name": "One", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("project", json!({"op": "new", "name": "x"}));
    k.ok("project", json!({"op": "open", "path": f, "readonly": true}));
    for who in [person(), Ctx { actor: "agent:t", ..Ctx::none() }] {
        let e = format!("{:#}", k.run_as(&who, "project", json!({"op": "take_over"})).unwrap_err());
        assert!(e.contains("read-only") && !k.dir.join(".One.pounce.lock").exists(), "{e}");
    }
}
