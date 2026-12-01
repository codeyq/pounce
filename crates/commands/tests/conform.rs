//! Conforming: the rule table, choices that are left to people, the frames that are shown, the lists.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};

const R: FrameRate = FrameRate::new(25, 1);
/// (name, reel, start timecode in frames, rate, width)
fn item(p: &mut Project, name: &str, reel: &str, tc: i64, rate: FrameRate, width: u32, offline: bool) -> Id {
    let v = VideoStream { codec: "h264".into(), width, height: width * 9 / 16, rate, frames: 1000, duration: rate.from_frame(1000), ..Default::default() };
    let info = MediaInfo { video: vec![v], duration: rate.from_frame(1000), start_tc: (tc >= 0).then_some(tc), tc_rate: (tc >= 0).then_some(rate), reel: reel.into(), ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/{}/{name}", if offline { "gone" } else { "here" }), info, offline, ..Default::default() })
}
/// Events on media that are gone; the pool has what could stand for them.
fn kit(name: &str, events: &[(&str, &str, i64)], have: &[(&str, &str, i64, u32)]) -> Kit {
    let k = empty(name);
    let mut p = Project::default();
    let mut clips = vec![];
    for (i, (n, reel, tc)) in events.iter().enumerate() {
        let m = item(&mut p, n, reel, *tc, R, 1920, true);
        clips.push(std::sync::Arc::new(Clip { id: p.new_id(), media: m, name: n.to_string(), start: R.from_frame(50 * i as i64), dur: R.from_frame(50), src_in: R.from_frame(100), ..Default::default() }));
    }
    for (n, reel, tc, w) in have {
        item(&mut p, n, reel, *tc, R, *w, false);
    }
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    p.add_sequence(Sequence { name: "Cut".into(), rate: R, width: 1920, height: 1080, start_tc: Time::SECOND * 3600, video: vec![std::sync::Arc::new(t)], ..Default::default() });
    k.app.engine.doc.reset(p);
    k
}
fn rows(k: &Kit, a: Value) -> Vec<(String, String, String)> {
    let mut q = json!({"op": "report"});
    for (x, v) in a.as_object().unwrap() {
        q[x] = v.clone();
    }
    let get = |r: &Value, f: &str| r[f].as_str().unwrap_or("").split(" (").next().unwrap_or("").to_string();
    k.ok("conform", q)["rows"].as_array().unwrap().iter().map(|r| (get(r, "status"), get(r, "match"), get(r, "rule"))).collect()
}
#[test]
fn the_rule_table() {
    let h = 25 * 3600;
    let events = [("a.mov", "R1", h), ("b.mov", "R2", h), ("c.mov", "", h), ("d.mov", "R4", -1), ("e.mov", "R5", h), ("f.mov", "", h), ("g.mov", "R7", h)];
    let have = [
        // a: reel, timecode and name against one that has only the name
        ("a.mxf", "R1", h, 1920),
        ("a.mov", "R9", 5 * h, 1920),
        // b: another name, but reel and timecode
        ("B002_C001.mxf", "R2", h + 50, 1920),
        // c: name and timecode, no reel; another one of that name at another time
        ("c.mxf", "", h, 1920),
        ("c.mov", "", 9 * h, 1920),
        // d: no timecode at all: the name
        ("d.mxf", "", -1, 1920),
        // e: two of them fit alike
        ("e.mxf", "R5", h, 1920),
        ("e.mov", "R5", h, 1920),
        // f: two that are told apart by their size
        ("f.mxf", "", h, 1920),
        ("f.mov", "", h, 640),
    ];
    let k = kit("conform", &events, &have);
    let want = [
        ("matched", "a.mxf", "reel+timecode+name"),
        ("matched", "B002_C001.mxf", "reel+timecode"),
        ("matched", "c.mxf", "name+timecode"),
        ("matched", "d.mxf", "name+length"),
        ("ambiguous", "e.mxf", "reel+timecode+name"),
        ("matched", "f.mxf", "name+timecode"),
        ("missing", "", ""),
    ];
    let got = rows(&k, json!({}));
    for (g, w) in got.iter().zip(want) {
        assert_eq!((g.0.as_str(), g.1.as_str(), g.2.as_str()), w, "{got:?}");
    }
    // stricter
    let r = rows(&k, json!({"require": ["reel"]}));
    assert_eq!(r.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["matched", "matched", "missing", "missing", "ambiguous", "missing", "missing"]);
    // run: what has one answer is linked, in one step; the rest stays
    let before = k.p();
    let o = k.ok("conform", json!({"op": "run"}));
    assert_eq!((o["linked"].as_u64(), o["ambiguous"].as_u64(), o["missing"].as_u64(), o["failed"].as_array().unwrap().len()), (Some(5), Some(1), Some(1), 0), "{o}");
    let p = k.p();
    let c = |i: usize| p.active().unwrap().video[0].clips[i].clone();
    let name = |i: usize| p.media[&c(i).media].name.clone();
    assert_eq!((0..7).map(name).collect::<Vec<_>>(), ["a.mxf", "B002_C001.mxf", "c.mxf", "d.mxf", "e.mov", "f.mxf", "g.mov"]);
    // the recording begins 50 frames later: the same timecode is shown
    assert_eq!((c(1).src_in, c(0).src_in), (R.from_frame(50), R.from_frame(100)));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*k.p(), *before);
    k.ok("history", json!({"op": "redo"}));
    // by hand
    let id = |n: &str| format!("media:{}", p.media.values().find(|m| m.name == n && !m.offline).unwrap().id);
    k.ok("conform", json!({"op": "link", "clip": format!("clip:{}", c(4).id), "media": id("e.mxf")}));
    k.ok("conform", json!({"op": "link", "clip": format!("clip:{}", c(6).id), "media": id("B002_C001.mxf"), "by": "start"}));
    assert_eq!(k.p().active().unwrap().video[0].clips[6].src_in, R.from_frame(100));
    assert!(k.no("conform", json!({"op": "link", "clip": format!("clip:{}", c(6).id), "media": id("c.mov")})).contains("begins after"));
    assert!(rows(&k, json!({})).is_empty(), "nothing is offline any more");
    assert_eq!(pn_model::validate::validate(&k.p()), Vec::<String>::new());
}
#[test]
fn reports_and_lists() {
    let h = 25 * 3600;
    let k = kit("conform-lists", &[("a.mov", "R1", h), ("b.mov", "R2", h), ("c.mov", "R3", h)], &[("a.mxf", "R1", h, 1920)]);
    k.ok("conform", json!({"op": "run"}));
    let f = k.dir.join("r.csv");
    k.ok("conform", json!({"op": "report", "path": f, "which": "all"}));
    let t = std::fs::read_to_string(&f).unwrap();
    assert_eq!(t.lines().count(), 4, "{t}");
    assert!(k.no("conform", json!({"op": "report", "path": f})).contains("overwrite"));
    // the events without media
    let e = k.dir.join("missing.edl");
    let r = k.ok("conform", json!({"op": "edl", "kind": "missing", "path": e}));
    assert_eq!(r["events"], 2, "{r}");
    let t = std::fs::read_to_string(&e).unwrap();
    assert!(t.contains("R2") && t.contains("R3") && !t.contains("R1") && t.contains("01:00:02:00 01:00:04:00"), "{t}");
    // the cut against a finished master: source is record
    let e = k.dir.join("master.edl");
    k.ok("title", json!({"op": "add", "text": "over", "at": "60f", "dur": "20f"}));
    // (whatever of its own recording a clip shows)
    let (s, c) = (k.p().active().unwrap().id, k.p().active().unwrap().video[0].clips[2].id);
    k.app.engine.doc.edit("slip", "", |p| { p.clip_mut(s, c)?.src_in = R.from_frame(7); Ok(()) }).unwrap();
    let r = k.ok("conform", json!({"op": "edl", "kind": "preconformed", "path": e}));
    assert_eq!(r["events"], 5, "a title on top cuts the picture below: {r}");
    let t = std::fs::read_to_string(&e).unwrap();
    let mut n = 0;
    for l in t.lines().filter(|l| l.contains("MASTER") && l.contains(" V ")) {
        let w: Vec<&str> = l.split_whitespace().collect();
        let tc = &w[w.len() - 4..];
        assert_eq!((tc[0], tc[1]), (tc[2], tc[3]), "{l}");
        n += 1;
    }
    assert_eq!(n, 5, "{t}");
    // read again it is the cut: what is seen, piece by piece, of one recording
    let o = empty("conform-master");
    o.ok("interchange", json!({"op": "import", "path": e, "rate": "25"}));
    let cut: Vec<(i64, i64, i64)> = o.p().active().unwrap().video[0].clips.iter().map(|c| (R.to_frame_round(c.start), R.to_frame_round(c.dur), R.to_frame_round(c.src_in))).collect();
    assert_eq!(cut, [(0, 50, 0), (50, 10, 50), (60, 20, 60), (80, 20, 80), (100, 50, 100)]);
    assert_eq!(o.p().media.len(), 1);
    k.ok("conform", json!({"op": "link", "clip": format!("clip:{}", k.p().active().unwrap().video[0].clips[1].id), "media": format!("media:{}", k.p().media.values().find(|m| !m.offline).unwrap().id)}));
    let _ = k;
}
/// A recording of its own length and rate.
fn other(p: &mut Project, name: &str, reel: &str, tc: i64, rate: FrameRate, size: (u32, u32), frames: i64) -> Id {
    let v = VideoStream { codec: "h264".into(), width: size.0, height: size.1, rate, frames, duration: rate.from_frame(frames), ..Default::default() };
    let info = MediaInfo { video: vec![v], duration: rate.from_frame(frames), start_tc: (tc >= 0).then_some(tc), tc_rate: (tc >= 0).then_some(rate), reel: reel.into(), ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/here/{name}"), info, ..Default::default() })
}
/// The rest of the table: the rate and the size each tell two apart by themselves, the fourth and the fifth rule, a recording that is too short,
/// and what is told apart by one fact for one and by another for the other, which is left to a person.
#[test]
fn rate_size_and_length_decide() {
    let h = 25 * 3600;
    let events = [("rate.mov", "R1", h), ("size.mov", "R2", h), ("both.mov", "R3", h), ("reel.mov", "R4", -1), ("short.mov", "R5", -1), ("late.mov", "R6", h), ("wild.mov", "", -1)];
    let k = kit("conform-facts", &events, &[]);
    let mut p = (*k.p()).clone();
    let (hd, uhd) = ((1920, 1080), (3840, 2160));
    let r24 = FrameRate::new(24, 1);
    let mut add = |n: &str, reel: &str, tc: i64, r: FrameRate, s: (u32, u32), f: i64| other(&mut p, n, reel, tc, r, s, f);
    // the same reel, name and timecode of the clock: at 24 and at 25 frames a second
    add("rate.mxf", "R1", 24 * 3600, r24, hd, 1000);
    add("rate.mp4", "R1", h, R, hd, 1000);
    add("size.mxf", "R2", h, R, uhd, 1000);
    add("size.mp4", "R2", h, R, hd, 1000);
    // one agrees in the rate, the other in the size
    add("both.mxf", "R3", 24 * 3600, r24, hd, 1000);
    add("both.mp4", "R3", h, R, uhd, 1000);
    // without timecode: the reel decides before the name alone
    add("reel.mxf", "", -1, R, hd, 1000);
    add("reel.mp4", "R4", -1, R, hd, 1000);
    // frames 100 to 150 are shown
    add("short.mp4", "R5", -1, R, hd, 120);
    // of this reel and name, but it begins behind what is shown
    add("late.mp4", "R6", h + 5000, R, hd, 1000);
    add("wild.mp4", "", -1, R, uhd, 151);
    k.app.engine.doc.reset(p);
    let full = k.ok("conform", json!({"op": "report"}));
    let got: Vec<(&str, &str, &str)> = full["rows"].as_array().unwrap().iter().map(|r| (r["status"].as_str().unwrap_or(""), r["match"].as_str().unwrap_or("").split(" (").next().unwrap(), r["rule"].as_str().unwrap_or(""))).collect();
    let all = "reel+timecode+name";
    let want = [
        ("matched", "rate.mp4", all),
        ("matched", "size.mp4", all),
        ("ambiguous", "both.mxf", all),
        ("matched", "reel.mp4", "reel+name+length"),
        ("missing", "", ""),
        ("matched", "late.mp4", "reel+name+length"),
        ("matched", "wild.mp4", "name+length"),
    ];
    assert_eq!(got, want);
    // what has to agree by the call
    let of = |q: Value| rows(&k, q).into_iter().map(|r| r.0).collect::<Vec<_>>();
    assert_eq!(of(json!({"require": ["rate"]})), ["matched", "matched", "matched", "matched", "missing", "matched", "matched"]);
    assert_eq!(of(json!({"require": ["size"]})), ["matched", "matched", "matched", "matched", "missing", "matched", "missing"]);
    assert_eq!(of(json!({"require": ["timecode"]})), ["matched", "matched", "ambiguous", "missing", "missing", "missing", "missing"]);
    // the report as a file says what the call says, cell by cell
    let f = k.dir.join("facts.csv");
    k.ok("conform", json!({"op": "report", "path": f}));
    let table = common::csv(&std::fs::read_to_string(&f).unwrap());
    let at = |n: &str| table[0].iter().position(|c| c == n).unwrap_or_else(|| panic!("no column {n}: {:?}", table[0]));
    assert_eq!(table.len(), events.len() + 1);
    for (row, r) in table[1..].iter().zip(full["rows"].as_array().unwrap()) {
        for (column, field) in [("Clip", "clip"), ("Track", "track"), ("Record In", "rec_in"), ("Name", "name"), ("Reel", "reel"), ("Source In", "src_in"), ("Source Out", "src_out"), ("Status", "status"), ("Recording", "match"), ("Rule", "rule")] {
            assert_eq!(row[at(column)], r[field].as_str().unwrap_or(""), "{column}: {r}");
        }
    }
    // a person decides where the rules do not: the other one than the first
    let id = |n: &str| format!("media:{}", k.p().media.values().find(|m| m.name == n).unwrap().id);
    let third = k.p().active().unwrap().video[0].clips[2].id;
    k.ok("conform", json!({"op": "run"}));
    assert!(k.p().media[&k.p().active().unwrap().clip(third).unwrap().media].offline, "an ambiguous event is left alone");
    k.ok("conform", json!({"op": "link", "clip": format!("clip:{third}"), "media": id("both.mp4")}));
    assert_eq!(k.p().media[&k.p().active().unwrap().clip(third).unwrap().media].name, "both.mp4");
}
