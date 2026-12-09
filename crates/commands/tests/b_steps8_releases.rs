//! Films in which it is written down what moved things (`rel` of a timeline, , in the versions that were published before (release builds, `POUNCE_REL060`, `POUNCE_REL070`): they open one without
//! a word about it, join it as they join one without it, and what they save says nothing of it.
mod common;
mod releases;
use common::*;
use pn_model::serialize::load_project;
use pn_model::*;
use releases::{all_well, release, run};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn places(f: &Path) -> BTreeMap<String, i64> {
    let p = load_project(f).unwrap();
    let s = p.active().unwrap();
    let clips = s.video.iter().flat_map(|t| &t.clips).map(|c| (c.name.clone(), s.rate.to_frame_round(c.start)));
    clips.chain(s.markers.iter().map(|m| (m.name.clone(), s.rate.to_frame_round(m.t)))).collect()
}
fn says(f: &Path) -> bool {
    std::fs::read_to_string(f).unwrap().contains("\"rel\": ")
}
#[test]
fn published_versions_join_it_as_before() {
    for var in ["POUNCE_REL060", "POUNCE_REL070"] {
        let Some(rel) = release(var) else { continue };
        let k = empty(&format!("steps8-{var}"));
        let at = |n: &str| k.dir.join(n);
        let (base, a, b, plain) = (at("base.pounce"), at("a.pounce"), at("b.pounce"), at("plain.pounce"));
        k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": base}));
        k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 3, "audio_tracks": 1}));
        for i in 0..6 {
            let o = k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "25f"}, "mode": "overwrite", "at": format!("{}f", i * 75), "track": "V1"}));
            k.ok("edit", json!({"op": "rename", "clips": [o["video"][0]], "name": format!("c{i}")}));
        }
        k.ok("project", json!({"op": "save"}));
        std::fs::copy(&base, &a).unwrap();
        std::fs::copy(&base, &b).unwrap();
        // here: time is closed, and a hand moves something
        k.ok("project", json!({"op": "open", "path": a}));
        let id = |n: &str| format!("clip:{}", k.p().active().unwrap().video[0].clips.iter().find(|c| c.name == n).unwrap().id);
        k.ok("edit", json!({"op": "ripple_delete", "clips": [id("c1")]}));
        k.ok("edit", json!({"op": "move", "clips": [id("c4")], "dt": "10f"}));
        k.ok("project", json!({"op": "save"}));
        assert!(says(&a) && went::said(k.p().active().unwrap()).unwrap().contains(":10 / "), "{:?}", went::said(k.p().active().unwrap()));
        let mut v: Value = serde_json::from_slice(&std::fs::read(&a).unwrap()).unwrap();
        v["sequences"].as_object_mut().unwrap().values_mut().for_each(|s| drop(s.as_object_mut().unwrap().remove("rel")));
        std::fs::write(&plain, serde_json::to_string_pretty(&v).unwrap()).unwrap();
        k.ok("project", json!({"op": "close"}));
        // there: something else is done to the other file, and the two come together, with the line and without it
        let merge = |b2: &Path, to: &str| ("project", json!({"op": "merge", "base": base, "a": b, "b": b2, "path": at(to)}));
        let calls = [("project", json!({"op": "open", "path": b})), ("marker", json!({"op": "add", "at": "300f", "name": "m"})), ("project", json!({"op": "save"})), merge(&a, "ab.pounce"), merge(&plain, "plain-ab.pounce"), ("project", json!({"op": "open", "path": a}))];
        let o = run(&rel, &at(&format!("home-{var}")), &calls);
        all_well(var, &o, calls.len());
        assert!(o[3]["merged"] == true && o[4]["merged"] == true, "{var}: {o:?}");
        for x in [&o[0], &o[5]] {
            assert!(!x.to_string().contains("does not know"), "{var}: {x}");
        }
        assert_eq!(places(&at("ab.pounce")), places(&at("plain-ab.pounce")), "{var}");
        assert!(!says(&b) && !says(&at("ab.pounce")), "{var}: what it saves says nothing of it");
        // and here: what it saved is brought together with what was made here
        let o = k.ok("project", json!({"op": "merge", "base": base, "a": a, "b": b, "path": at("here.pounce")}));
        assert_eq!(o["merged"], true, "{o}");
        let want: BTreeMap<String, i64> = [("c0", 0), ("c2", 125), ("c3", 200), ("c4", 285), ("c5", 350), ("m", 275)].map(|(n, t)| (n.to_string(), t)).into();
        assert_eq!(places(&at("here.pounce")), want, "{var}");
        assert!(says(&at("here.pounce")));
        let _ = std::fs::remove_dir_all(&k.dir);
    }
}
