//! V-6, Z8: a name that several objects have is refused with all of them and their ids, in every tool; the first one of a list is never taken.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    _home: Home,
}
/// Two timelines "Same" with a clip each and one "Other"; in the open one two tracks "Cam", two markers "a" and one "b", two bins "Day", two groups "night".
fn kit() -> Kit {
    let _home = Home::new();
    let app = App::new(Engine::new());
    let k = Kit { app, _home };
    k.ok("project", json!({"op": "new", "name": "film", "discard": true}));
    for (n, len) in [("Other", 25), ("Same", 50), ("Same", 75)] {
        k.ok("timeline", json!({"op": "create", "name": n, "rate": "25", "size": [64, 64], "video_tracks": 2, "audio_tracks": 1}));
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": format!("{len}f")}, "mode": "append"}));
    }
    for (at, n) in [("10f", "a"), ("20f", "b"), ("30f", "a")] {
        k.ok("marker", json!({"op": "add", "at": at, "name": n}));
    }
    for t in ["V1", "V2"] {
        k.ok("track", json!({"op": "set", "track": t, "values": {"name": "Cam"}}));
    }
    k.app.engine
        .doc
        .edit("names", "", |p| {
            for parent in [0, 1] {
                let id = p.new_id();
                let outer = p.bins.first().map_or(0, |b| b.id);
                p.bins.push(Bin { id, name: "Day".into(), parent: if parent == 1 { outer } else { 0 }, ..Default::default() });
            }
            for _ in 0..2 {
                let id = p.new_id();
                p.groups.push(GradeGroup { id, name: "night".into(), ..Default::default() });
            }
            Ok(())
        })
        .unwrap();
    k
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn state(&self) -> String {
        serde_json::to_string(&*self.app.project()).unwrap()
    }
    /// Refused with every one of `ids`, and nothing changed.
    #[track_caller]
    fn several(&self, tool: &str, a: Value, kind: &str, ids: &[Id]) {
        let (before, steps) = (self.state(), self.app.engine.doc.history().len());
        let e = match self.run(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {o}"),
            Err(e) => format!("{e:#}"),
        };
        for id in ids {
            assert!(e.contains(&format!("{kind}:{id}")), "{tool} {a}: {kind}:{id} is not named: {e}");
        }
        assert!(e.contains("by its id"), "{tool} {a}: {e}");
        assert_eq!((self.state() == before, self.app.engine.doc.history().len()), (true, steps), "{tool} {a}: something changed");
    }
    fn timelines(&self, name: &str) -> Vec<Id> {
        self.app.project().sequences.values().filter(|s| s.name == name).map(|s| s.id).collect()
    }
}
#[test]
fn timelines() {
    let k = kit();
    let same = k.timelines("Same");
    assert_eq!(same.len(), 2);
    for op in [
        json!({"op": "activate"}),
        json!({"op": "rename", "name": "x"}),
        json!({"op": "duplicate", "name": "x"}),
        json!({"op": "delete"}),
        json!({"op": "set_range", "in": "1f", "out": "5f"}),
        json!({"op": "clear_range"}),
    ] {
        let mut a = op;
        a["timeline"] = json!("Same");
        k.several("timeline", a, "timeline", &same);
    }
    // every other tool that takes a timeline
    for (tool, a) in [
        ("timeline_get", json!({})),
        ("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "5f"}, "mode": "append"})),
        ("edit", json!({"op": "delete", "clips": "all"})),
        ("select", json!({"clips": "all"})),
        ("marker", json!({"op": "add", "at": "1f", "name": "x"})),
        ("track", json!({"op": "add", "kind": "video"})),
        ("title", json!({"op": "add", "text": "t", "at": "0f", "dur": "10f"})),
        ("render", json!({"op": "add", "start": false, "path": "/tmp/names.mov"})),
        ("project_settings", json!({"op": "get"})),
        ("interchange", json!({"op": "export", "path": "/tmp/names.edl"})),
    ] {
        let mut a = a;
        a["timeline"] = json!("Same");
        k.several(tool, a, "timeline", &same);
    }
    // an id says which one; a name that one has is enough; a capital letter decides between two
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{}", same[0])}));
    assert_eq!(k.app.project().active_sequence, same[0]);
    k.ok("timeline", json!({"op": "rename", "timeline": format!("timeline:{}", same[1]), "name": "same"}));
    k.ok("timeline", json!({"op": "activate", "timeline": "same"}));
    assert_eq!(k.app.project().active_sequence, same[1]);
    k.ok("timeline", json!({"op": "activate", "timeline": "Other"}));
}
#[test]
fn delete_says_which() {
    let k = kit();
    let all: Vec<Id> = k.app.project().sequences.keys().copied().collect();
    let before = k.state();
    let e = format!("{:#}", k.run("timeline", json!({"op": "delete"})).expect_err("one of three was deleted without a name"));
    assert!(e.contains("timeline is required") && all.iter().all(|i| e.contains(&format!("timeline:{i}"))) && k.state() == before, "{e}");
    // which one is open in the place of the one that is gone
    let gone = k.app.project().active_sequence;
    let o = k.ok("timeline", json!({"op": "delete", "timeline": format!("timeline:{gone}")}));
    let now = k.app.project().active_sequence;
    assert!(o["deleted"]["timeline"] == format!("timeline:{gone}") && o["active"]["timeline"] == format!("timeline:{now}") && now != gone, "{o}");
    let other = *k.app.project().sequences.keys().find(|i| **i != now).unwrap();
    let o = k.ok("timeline", json!({"op": "delete", "timeline": format!("timeline:{other}")}));
    assert!(o["active"].is_null() && k.app.project().active_sequence == now, "{o}");
    // there is one: it needs no name
    k.ok("timeline", json!({"op": "delete"}));
    assert!(k.app.project().sequences.is_empty());
}
#[test]
fn markers_tracks_bins_and_groups() {
    let k = kit();
    let s = k.app.project().active().unwrap().clone();
    let a: Vec<Id> = s.markers.iter().filter(|m| m.name == "a").map(|m| m.id).collect();
    assert_eq!(a.len(), 2);
    for (tool, x) in [
        ("edit", json!({"op": "split", "clips": "all", "at": "marker:a"})),
        ("timeline", json!({"op": "set_range", "in": "marker:a", "out": "40f"})),
        ("marker", json!({"op": "add", "at": "marker:a", "name": "c"})),
        ("frame_get", json!({"op": "frame", "at": ["marker:a"], "width": 64})),
    ] {
        k.several(tool, x, "marker", &a);
    }
    k.ok("marker", json!({"op": "add", "at": "marker:b", "name": "on b"}));
    k.ok("marker", json!({"op": "add", "at": format!("marker:{}", a[1]), "name": "on the second"}));
    let s = k.app.project().active().unwrap().clone();
    let at = |n: &str| s.rate.to_frame_round(s.markers.iter().find(|m| m.name == n).unwrap().t);
    assert_eq!((at("on b"), at("on the second")), (20, 30));
    // a marker that is called like the id of another one: the id counts, as everywhere
    k.ok("marker", json!({"op": "add", "at": "5f", "name": a[1].to_string()}));
    k.ok("marker", json!({"op": "add", "at": format!("marker:{}", a[1]), "name": "by id"}));
    let s = k.app.project().active().unwrap().clone();
    assert_eq!(s.rate.to_frame_round(s.markers.iter().find(|m| m.name == "by id").unwrap().t), 30);

    let tracks: Vec<Id> = s.video.iter().map(|t| t.id).collect();
    for (tool, x) in [
        ("track", json!({"op": "set", "track": "Cam", "values": {"locked": true}})),
        ("track", json!({"op": "remove", "track": "Cam"})),
        ("edit", json!({"op": "lift", "from": "0f", "to": "5f", "tracks": ["Cam"]})),
        ("select", json!({"clips": "track:Cam"})),
    ] {
        k.several(tool, x, "track", &tracks);
    }
    k.ok("track", json!({"op": "set", "track": "V2", "values": {"name": "Cam 2"}}));
    k.ok("track", json!({"op": "set", "track": "Cam", "values": {"height": 77}}));
    assert_eq!(k.app.project().active().unwrap().video[0].height, 77.0);

    let bins: Vec<Id> = k.app.project().bins.iter().map(|b| b.id).collect();
    for (tool, x) in [
        ("media_set", json!({"op": "bin_create", "name": "x", "parent": "Day"})),
        ("media_set", json!({"op": "bin_rename", "bin": "Day", "name": "x"})),
        ("media_get", json!({"bin": "Day"})),
    ] {
        k.several(tool, x, "bin", &bins);
    }
    let groups: Vec<Id> = k.app.project().groups.iter().map(|g| g.id).collect();
    k.several("select", json!({"clips": "group:night"}), "group", &groups);
    k.several("edit", json!({"op": "delete", "clips": "group:NIGHT"}), "group", &groups);
    // a group that is called like the id of another one
    let (s, video) = (s.id, s.video[0].clips[0].id);
    k.app.engine.doc.edit("groups", "", |p| { p.groups[1].name = groups[0].to_string().into(); p.clip_mut(s, video)?.group = groups[0]; Ok(()) }).unwrap();
    k.ok("edit", json!({"op": "rename", "clips": format!("group:{}", groups[0]), "name": "in it"}));
    assert_eq!(k.app.project().active().unwrap().clip(video).unwrap().name, "in it");
}
/// A frame is frozen in one clip: of several the one that is there, never the first of the list.
#[test]
fn freeze_takes_the_clip_that_is_there() {
    let k = kit();
    let m = k.app.engine.doc.edit("footage", "", |p| {
        let mut m = MediaItem { name: "a.mov".into(), path: "/no/a.mov".into(), ..Default::default() };
        m.info.video.push(VideoStream { width: 640, height: 360, rate: FrameRate::new(25, 1), frames: 75, ..Default::default() });
        m.info.duration = FrameRate::new(25, 1).from_frame(75);
        Ok(p.add_media(m))
    });
    let source = json!({"media": format!("media:{}", m.unwrap())});
    k.ok("place", json!({"source": source, "mode": "overwrite", "track": "V1", "at": "0f"}));
    k.ok("edit", json!({"op": "split", "clips": "all", "at": "30f"}));
    let v: Vec<String> = k.app.project().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    assert_eq!(v.len(), 2);
    let before = k.state();
    let o = k.ok("edit", json!({"op": "freeze", "clips": v, "at": "40f", "dur": "5f"}));
    let s = k.app.project().active().unwrap().clone();
    let f = s.clip(o["clip"].as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap().clone();
    assert_eq!((s.rate.to_frame_round(f.start), s.rate.to_frame_round(f.dur)), (40, 5));
    k.app.engine.doc.undo();
    // the cut belongs to the clip that begins there
    k.ok("edit", json!({"op": "freeze", "clips": v, "at": "30f", "dur": "5f"}));
    k.app.engine.doc.undo();
    let e = format!("{:#}", k.run("edit", json!({"op": "freeze", "clips": v, "at": "500f", "dur": "5f"})).unwrap_err());
    assert!(e.contains("takes one clip, and 0 of these 2") && k.state() == before, "{e}");
    let up = k.ok("place", json!({"source": source, "mode": "overwrite", "track": "V2", "at": "0f"}));
    let (both, before) = (json!([v[1], up["video"][0]]), k.state());
    let e = format!("{:#}", k.run("edit", json!({"op": "freeze", "clips": both, "at": "40f", "dur": "5f"})).unwrap_err());
    assert!(e.contains("2 of these 2") && e.contains(&v[1]) && k.state() == before, "{e}");
    assert_eq!(k.ok("edit", json!({"op": "close_all_gaps"}))["track"], "V1");
}
/// Lists of which one is meant: a file of corrections, a file that holds one.
#[test]
fn the_first_of_a_list_is_not_taken() {
    let k = kit();
    let dir = std::env::temp_dir().join(format!("pn-names-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    k.ok("edit", json!({"op": "split", "clips": "all", "at": "30f"}));
    let clips: Vec<Id> = k.app.project().active().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    for (i, n) in clips.iter().zip(["one", "two"]) {
        k.ok("edit", json!({"op": "rename", "clips": [format!("clip:{i}")], "name": n}));
        k.ok("grade", json!({"op": "cdl_set", "clips": [format!("clip:{i}")], "slope": [if n == "one" { 1.5 } else { 0.5 }, 1.0, 1.0]}));
    }
    let both: Vec<String> = clips.iter().map(|i| format!("clip:{i}")).collect();
    let (cdl, cc) = (dir.join("both.cdl"), dir.join("one.cc"));
    k.ok("grade", json!({"op": "cdl_export", "clips": both, "path": cdl}));
    let e = format!("{:#}", k.run("grade", json!({"op": "cdl_export", "clips": both, "path": cc})).expect_err("one of two was written"));
    assert!(e.contains("holds one correction, not 2") && !cc.exists(), "{e}");
    k.ok("grade", json!({"op": "cdl_export", "clips": [both[1]], "path": cc}));
    // the file has no correction of that name
    k.ok("edit", json!({"op": "rename", "clips": [both[0]], "name": "three"}));
    let before = k.state();
    let e = format!("{:#}", k.run("grade", json!({"op": "cdl_import", "clips": [both[0]], "path": cdl})).expect_err("the first was taken"));
    assert!(e.contains("'one'") && e.contains("'two'") && e.contains("'three'") && k.state() == before, "{e}");
    // the one of its name, and the only one
    let slope = |i: usize| {
        k.ok("grade", json!({"op": "cdl_export", "clips": [both[i]], "path": dir.join("is.cc"), "overwrite": true}));
        let t = std::fs::read_to_string(dir.join("is.cc")).unwrap();
        t.split("<Slope>").nth(1).unwrap().split_whitespace().next().unwrap().parse::<f64>().unwrap()
    };
    k.ok("grade", json!({"op": "cdl_set", "clips": both, "slope": [1.0, 1.0, 1.0]}));
    k.ok("grade", json!({"op": "cdl_import", "clips": [both[1]], "path": cdl}));
    assert!((slope(1) - 0.5).abs() < 1e-3 && (slope(0) - 1.0).abs() < 1e-3, "{} {}", slope(0), slope(1));
    k.ok("grade", json!({"op": "cdl_import", "clips": [both[0]], "path": cc}));
    assert!((slope(0) - 0.5).abs() < 1e-3, "{}", slope(0));
    let _ = std::fs::remove_dir_all(dir);
}
