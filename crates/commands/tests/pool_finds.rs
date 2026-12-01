//! What a search of the pool finds (media-search-sort) and what a colour finds (media-flags-colors), against the model itself, by every way that
//! searches: the list, the table, a smart bin, a timeline made of it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct Kit {
    app: Arc<App>,
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn p(&self) -> ProjectRef {
        self.app.project()
    }
    fn names(&self, ids: impl Iterator<Item = Id>) -> BTreeSet<String> {
        let p = self.p();
        ids.map(|i| p.media[&i].name.clone()).collect()
    }
    fn bin(&self, name: &str, parent: Id) -> Id {
        self.call("media_set", json!({"op": "bin_create", "name": name, "parent": parent}))["bin"].as_u64().unwrap()
    }
}
/// Shoot (a1) > Day 01 (a2, b2) > Cam A (a3); Shoot > Day 02 (a4); Other > Cam A (a5); Left out, disabled (a6) > Inner (a7); the Trash (a8); a0 at the top.
fn kit() -> Kit {
    let mut p = Project::default();
    let item = |p: &mut Project, name: &str, sound: bool| {
        let d = R.from_frame(250);
        let video = VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 250, par: 1.0, ..Default::default() };
        let audio = AudioStream { codec: "pcm".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() };
        let info = MediaInfo { duration: d, video: if sound { vec![] } else { vec![video] }, audio: vec![audio], ..Default::default() };
        p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
    };
    let m: Vec<Id> = ["a0.mov", "a1.mov", "a2.mov", "b2.wav", "a3.mov", "a4.mov", "a5.mov", "a6.mov", "a7.mov", "a8.mov"].into_iter().map(|n| item(&mut p, n, n.ends_with("wav"))).collect();
    p.media_mut(m[4]).unwrap().notes = "the golden hour".into();
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let k = Kit { app };
    let shoot = k.bin("Shoot", 0);
    let one = k.bin("Day 01", shoot);
    let a = k.bin("Cam A", one);
    let two = k.bin("Day 02", shoot);
    let other = k.bin("Other", 0);
    let b = k.bin("Cam A", other);
    let off = k.bin("Left out", 0);
    let inner = k.bin("Inner", off);
    for (bin, ids) in [(shoot, vec![m[1]]), (one, vec![m[2], m[3]]), (a, vec![m[4]]), (two, vec![m[5]]), (b, vec![m[6]]), (off, vec![m[7]]), (inner, vec![m[8]])] {
        let ids: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
        k.call("media_set", json!({"op": "bin_move", "ids": ids, "bin": bin}));
    }
    k.call("media_set", json!({"op": "bin_set", "bin": off, "enabled": false}));
    k.call("media_set", json!({"op": "trash", "ids": [format!("media:{}", m[9])]}));
    k
}
/// Names that the four ways find. A timeline of it takes its first pictures and sounds.
fn found(k: &Kit, q: &str) -> Vec<(&'static str, BTreeSet<String>)> {
    let ids = |v: &Value, key: &str| v[key].as_array().unwrap().iter().map(|x| pn_commands::id_of(if key == "rows" { &x[0] } else { &x["id"] }).unwrap()).collect::<Vec<_>>();
    let list = ids(&k.call("media_get", json!({"text": q})), "items");
    let table = ids(&k.call("media_table", json!({"op": "rows", "text": q})), "rows");
    let smart = k.call("media_set", json!({"op": "bin_create", "name": "Smart", "query": q}))["bin"].as_u64().unwrap();
    let of_smart = ids(&k.call("media_get", json!({"bin": format!("bin:{smart}")})), "items");
    let table_smart = ids(&k.call("media_table", json!({"op": "rows", "bin": format!("bin:{smart}")})), "rows");
    k.app.engine.doc.undo();
    let made = k.app.call(&Ctx::none(), "timeline_build", json!({"op": "media", "text": q, "activate": false}));
    let p = k.p();
    let timeline: Vec<Id> = made.as_ref().ok().and_then(|o| pn_commands::id_of(&o.json["timeline"])).and_then(|i| p.seq(i).cloned()).map_or(vec![], |s| s.tracks().flat_map(|t| t.clips.iter().map(|c| c.media)).collect());
    if made.is_ok() {
        k.app.engine.doc.undo();
    }
    vec![("the list", k.names(list.into_iter())), ("the table", k.names(table.into_iter())), ("a smart bin", k.names(of_smart.into_iter())), ("the table of a smart bin", k.names(table_smart.into_iter())), ("a timeline of it", k.names(timeline.into_iter()))]
}
#[test]
fn a_search_finds_what_lies_in_bins_inside_bins() {
    let k = kit();
    for (q, want) in [
        ("bin:shoot", "a1 a2 b2 a3 a4"),
        ("bin:\"day 01\"", "a2 b2 a3"),
        ("bin:=\"day 01\"", "a2 b2"),
        ("bin:\"cam a\"", "a3 a5"),
        ("bin:=\"cam a\"", "a3 a5"),
        ("bin:shoot/day", "a2 b2 a3 a4"),
        ("bin:\"shoot/day 01/cam a\"", "a3"),
        ("bin:=\"shoot/day 01\"", "a2 b2"),
        ("bin:shoot -bin:\"day 01\"", "a1 a4"),
        ("bin:shoot kind:audio", "b2"),
        ("bin:other", "a5"),
        // by words and names, wherever it lies
        ("golden", "a3"),
        ("name:=a3", "a3"),
        ("name:mov", "a0 a1 a2 a3 a4 a5"),
        ("name:b2", "b2"),
        // a disabled bin takes no part, nor do bins in it, nor the Trash
        ("bin:left", ""),
        ("bin:inner", ""),
        ("name:=a8", ""),
        ("-bin:shoot kind:video", "a0 a5"),
    ] {
        let want: BTreeSet<String> = want.split_whitespace().map(|n| if n == "b2" { "b2.wav".into() } else { format!("{n}.mov") }).collect();
        for (way, got) in found(&k, q) {
            assert_eq!(got, want, "{way}: {q}");
        }
    }
    // what is in a bin without a search is what lies in it
    let of = |bin: &str| k.names(k.call("media_get", json!({"bin": bin}))["items"].as_array().unwrap().iter().map(|x| pn_commands::id_of(&x["id"]).unwrap()));
    assert_eq!((of("Shoot"), of("Left out")), (BTreeSet::from(["a1.mov".to_string()]), BTreeSet::from(["a6.mov".to_string()])));
}
/// Columns sort by what they hold, several of them, and either way; cells that are written are what is found.
#[test]
fn what_a_cell_says_is_found() {
    let k = kit();
    let id = |n: &str| format!("media:{}", k.p().media.values().find(|m| m.name == n).unwrap().id);
    k.call("media_table", json!({"op": "set", "cells": [{"id": id("a3.mov"), "column": "scene", "value": "12"}, {"id": id("a4.mov"), "column": "field:mood", "value": "calm"}, {"id": id("a1.mov"), "column": "rating", "value": 4}]}));
    for (q, want) in [("scene:12", "a3.mov"), ("field:mood=calm", "a4.mov"), ("rating:4", "a1.mov"), ("rating:>=4 bin:shoot", "a1.mov")] {
        for (way, got) in found(&k, q) {
            assert_eq!(got, BTreeSet::from([want.to_string()]), "{way}: {q}");
        }
    }
    let rows = k.call("media_table", json!({"op": "rows", "text": "bin:shoot", "columns": ["name"], "sort": ["-rating", "-name"]}));
    let names: Vec<&str> = rows["rows"].as_array().unwrap().iter().map(|r| r[1].as_str().unwrap()).collect();
    assert_eq!(names, ["a1.mov", "b2.wav", "a4.mov", "a3.mov", "a2.mov"]);
}
/// Every colour finds its own, all of them and no other: media by the searches, clips by the selector, joined and turned round.
#[test]
fn a_colour_finds_exactly_what_has_it() {
    let k = kit();
    let colours: Vec<String> = {
        let none = json!(LabelColor::None);
        let all = [LabelColor::Orange, LabelColor::Apricot, LabelColor::Yellow, LabelColor::Lime, LabelColor::Olive, LabelColor::Green, LabelColor::Teal, LabelColor::Navy, LabelColor::Blue, LabelColor::Purple, LabelColor::Violet, LabelColor::Pink, LabelColor::Tan, LabelColor::Beige, LabelColor::Brown, LabelColor::Chocolate];
        all.iter().map(|c| json!(c)).filter(|c| *c != none).map(|c| c.as_str().unwrap().to_string()).collect()
    };
    let media: Vec<Id> = k.p().media.values().filter(|m| !k.p().quiet_bins().contains(&m.bin)).map(|m| m.id).collect();
    // three of them share a colour, one has none, one differs from another only by its last letters
    let given = ["blue", "navy", "blue", "green", "", "pink", "blue"];
    for (i, c) in media.iter().zip(given).filter(|x| !x.1.is_empty()) {
        k.call("media_set", json!({"op": "set", "ids": [format!("media:{i}")], "values": {"label": c}}));
    }
    let name = |c: LabelColor| json!(c).as_str().unwrap().to_string();
    for c in colours.iter().map(String::as_str).chain(["any"]) {
        let p = k.p();
        let want = k.names(media.iter().copied().filter(|i| if c == "any" { p.media[i].label != LabelColor::None } else { name(p.media[i].label) == c }));
        for (way, got) in found(&k, &format!("label:{c}")) {
            assert_eq!(got, want, "{way}: label:{c}");
        }
        for (way, got) in found(&k, &format!("label:{c} bin:shoot")) {
            let shoot: BTreeSet<String> = ["a1.mov", "a2.mov", "b2.wav", "a3.mov", "a4.mov"].map(String::from).into();
            assert_eq!(got, want.intersection(&shoot).cloned().collect::<BTreeSet<_>>(), "{way}: label:{c} in a bin");
        }
    }
    // clips of a timeline
    k.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    let clips: Vec<String> = (0..8).map(|_| k.call("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
    for (c, l) in clips.iter().zip(["pink", "blue", "pink", "teal", "", "navy", "blue", "pink"]).filter(|x| !x.1.is_empty()) {
        k.call("edit", json!({"op": "label", "clips": [c], "value": l}));
    }
    k.call("flag", json!({"op": "add", "clips": [clips[0], clips[1], clips[4]], "colors": ["pink", "lime"]}));
    k.call("flag", json!({"op": "add", "clips": [clips[6]], "colors": ["teal"]}));
    let scan = |f: &dyn Fn(&Clip) -> bool| k.p().active().unwrap().tracks().flat_map(|t| t.clips.iter()).filter(|c| f(c)).map(|c| format!("clip:{}", c.id)).collect::<BTreeSet<_>>();
    let select = |s: &str| k.call("select", json!({"clips": [s]}))["clips"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().split(' ').find(|w| w.starts_with("clip:")).unwrap().to_string()).collect::<BTreeSet<_>>();
    for c in &colours {
        let has = |x: &Clip| name(x.label) == *c;
        let flagged = |x: &Clip| x.flags.iter().any(|f| name(*f) == *c);
        let n = |s: &BTreeSet<String>| !s.is_empty();
        for (s, want) in [
            (format!("label:{c}"), scan(&has)),
            (format!("not label:{c}"), scan(&|x| !has(x))),
            (format!("flag:{c}"), scan(&flagged)),
            (format!("label:{c} and flag:{c}"), scan(&|x| has(x) && flagged(x))),
            (format!("label:{c} or flag:{c}"), scan(&|x| has(x) || flagged(x))),
        ] {
            if n(&want) {
                assert_eq!(select(&s), want, "{s}");
            } else {
                let e = k.app.call(&Ctx::none(), "select", json!({"clips": [s]})).map(|o| o.json);
                assert!(e.as_ref().map_or(true, |o| o["count"] == 0), "{s}: {e:?}");
            }
        }
    }
    // what is found is what is edited
    k.call("edit", json!({"op": "disable", "clips": ["label:pink and not flag:pink"]}));
    assert_eq!(scan(&|x| !x.enabled), scan(&|x| x.label == LabelColor::Pink && !x.flags.contains(&LabelColor::Pink)));
    assert_eq!(scan(&|x| !x.enabled).len(), 2);
}
/// A timeline of a bin, of a search and of chosen items is in the order of timecode (edit-from-bin): of the time of day, whatever the rate it is counted
/// in; the same time by name; what has none at the end, turned round too.
#[test]
fn a_timeline_is_in_the_order_of_timecode() {
    let mut p = Project::default();
    let n30 = FrameRate::new(30, 1);
    let hour = |r: FrameRate, h: i64, m: i64, s: i64, f: i64| Some((r, r.nominal() * ((h * 60 + m) * 60 + s) + f));
    let list: [(&str, Option<(FrameRate, i64)>); 8] = [
        ("late", hour(R, 1, 0, 10, 10)),
        ("none 10", None),
        ("early", hour(R, 0, 59, 59, 24)),
        ("at fifty", hour(FrameRate::new(50, 1), 1, 0, 0, 0)),
        ("a same", hour(R, 1, 0, 10, 10)),
        ("film", hour(FrameRate::new(24, 1), 1, 0, 1, 0)),
        ("none 2", None),
        ("thirty", hour(n30, 0, 30, 0, 29)),
    ];
    let want = ["thirty", "early", "at fifty", "film", "a same", "late", "none 2", "none 10"];
    let round = ["a same", "late", "film", "at fifty", "early", "thirty", "none 2", "none 10"];
    for (name, tc) in list {
        let d = R.from_frame(50);
        let info = MediaInfo {
            duration: d,
            video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 50, par: 1.0, ..Default::default() }],
            start_tc: tc.map(|t| t.1),
            tc_rate: tc.map(|t| t.0),
            ..Default::default()
        };
        p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}.mov"), info, offline: true, ..Default::default() });
    }
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let k = Kit { app };
    let day = k.bin("Day", 0);
    let ids: Vec<String> = k.p().media.keys().map(|i| format!("media:{i}")).collect();
    k.call("media_set", json!({"op": "bin_move", "ids": ids, "bin": day}));
    for (way, mut a) in [("a bin", json!({"bin": day})), ("a search", json!({"text": "bin:day"})), ("items", json!({"media": ids}))] {
        for (descending, want) in [(false, want), (true, round)] {
            (a["op"], a["order"], a["descending"]) = (json!("media"), json!("timecode"), json!(descending));
            let o = k.call("timeline_build", a.clone());
            let p = k.p();
            let q = p.seq(pn_commands::id_of(&o["timeline"]).unwrap()).unwrap();
            let got: Vec<&str> = q.video[0].clips.iter().map(|c| p.media[&c.media].name.as_str()).collect();
            assert_eq!(got, want, "{way}, descending {descending}");
            assert!(q.video[0].clips.windows(2).all(|w| w[0].end() == w[1].start));
        }
    }
}
