//! Grades of one edit for the clips of another (color-trace): by timecode, name and likeness, what is ambiguous is left to choose, one step of undo.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
const H: i64 = 25 * 3600;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// (file, reel, timecode): 40 seconds.
fn item(p: &mut Project, path: &str, reel: &str, tc: Option<i64>) -> Id {
    let dur = f(1000);
    let v = VideoStream { codec: "h264".into(), width: 1920, height: 1080, rate: R, frames: 1000, duration: dur, ..Default::default() };
    let info = MediaInfo { video: vec![v], duration: dur, start_tc: tc, tc_rate: tc.map(|_| R), reel: reel.into(), ..Default::default() };
    p.add_media(MediaItem { name: file_name(path).into(), path: path.into(), info, ..Default::default() })
}
fn cut(p: &mut Project, name: &str, events: &[(Id, &str, i64, i64, i64)]) -> Id {
    let clips = events.iter().map(|(m, n, at, len, src)| Arc::new(Clip { id: p.new_id(), media: *m, name: (*n).into(), start: f(*at), dur: f(*len), src_in: f(*src), ..Default::default() })).collect();
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    p.add_sequence(Sequence { name: name.into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() })
}
struct Film {
    k: Kit,
    from: Id,
    to: Id,
}
/// An edit that is graded, and its conform: from the originals instead of the proxies, shots trimmed, split, in another order, and some that are new.
fn film(name: &str) -> Film {
    let k = empty(name);
    let mut p = Project::default();
    let proxy: Vec<Id> = (0..4).map(|i| item(&mut p, &format!("/proxies/A00{i}_px.mp4"), &format!("A00{i}"), Some(H + i * 5000))).collect();
    // no timecode, no reel: the name alone says it
    let plain = item(&mut p, "/proxies/drone 12.mp4", "", None);
    let from = cut(
        &mut p,
        "Graded",
        &[(proxy[0], "a", 0, 50, 100), (proxy[1], "b", 50, 50, 300), (proxy[0], "a", 100, 50, 600), (proxy[2], "c", 150, 100, 0), (plain, "drone", 250, 50, 40), (proxy[3], "d", 300, 50, 10)],
    );
    let orig: Vec<Id> = (0..4).map(|i| item(&mut p, &format!("/cards/R{i}/clip_{i}.mov"), &format!("A00{i}"), Some(H + i * 5000 - 20))).collect();
    let own = item(&mut p, "/cards/drone 12.mov", "", None);
    let new = item(&mut p, "/cards/new.mov", "N1", Some(25 * 1000));
    // (the originals begin 20 frames before the proxies)
    let to = cut(
        &mut p,
        "Conformed",
        &[(orig[2], "c", 0, 40, 30), (orig[0], "a", 40, 40, 130), (new, "new", 80, 30, 0), (orig[1], "b", 110, 60, 310), (orig[0], "a", 170, 20, 625), (own, "drone", 190, 50, 60), (proxy[3], "d", 240, 25, 20), (orig[2], "c", 265, 30, 80)],
    );
    k.app.engine.doc.reset(p);
    let k = Film { k, from, to };
    // every clip its own exposure, and the last one an animated one
    for (i, c) in k.ids(k.from).iter().enumerate() {
        k.k.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": i as f64 * 0.25 + 0.25}, "timeline": format!("timeline:{}", k.from)}));
    }
    k
}
impl Film {
    fn ids(&self, s: Id) -> Vec<Id> {
        self.k.p().seq(s).unwrap().video[0].clips.iter().map(|c| c.id).collect()
    }
    fn exposure(&self, s: Id, i: usize) -> Option<f32> {
        let p = self.k.p();
        let c = p.seq(s).unwrap().video[0].clips[i].clone();
        c.grade.as_ref().map(|g| g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO))
    }
    fn trace(&self, more: Value) -> Value {
        let mut a = json!({"op": "trace", "from_seq": format!("timeline:{}", self.from), "to_seq": format!("timeline:{}", self.to)});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        self.k.ok("grade", a)
    }
    fn all(&self) -> Vec<Option<f32>> {
        (0..self.ids(self.to).len()).map(|i| self.exposure(self.to, i)).collect()
    }
}
fn row(o: &Value, i: usize) -> Value {
    o["rows"][i].clone()
}
/// All that the conform has of the edit gets the grade that it has there; what is new is left; it is one step.
#[test]
fn a_conformed_edit_is_mapped_whole() {
    let k = film("b-trace");
    let want = [Some(1.0), Some(0.25), None, Some(0.5), Some(0.75), Some(1.25), Some(1.5), Some(1.0)];
    // rehearsed: told, and nothing done
    let o = k.trace(json!({"dry_run": true}));
    assert_eq!((o["matched"].as_i64(), o["unmatched"].as_i64(), o["to_choose"].as_i64()), (Some(7), Some(1), Some(0)), "{o}");
    assert!(k.all().iter().all(|x| x.is_none()));
    let before = k.k.p();
    let o = k.trace(json!({}));
    assert_eq!((o["matched"].as_i64(), o["traced"].as_i64(), o["unmatched"].as_i64()), (Some(7), Some(7), Some(1)), "{o}");
    assert_eq!(k.all(), want, "{o}");
    let rules: Vec<&str> = (0..8).map(|i| o["rows"][i]["rule"].as_str().unwrap_or("-")).collect();
    assert_eq!(rules, ["timecode", "timecode", "-", "timecode", "timecode", "name", "timecode", "timecode"]);
    // what the same recording says is sure, what only a name says is looked at where it is another place of it
    assert_eq!(row(&o, 1)["sure"], true);
    assert_eq!(row(&o, 2)["state"], "none");
    // the edit that it came from is as it was, and the whole is one step
    assert_eq!(k.k.p().seq(k.from).unwrap(), before.seq(k.from).unwrap());
    k.k.ok("history", json!({"op": "undo"}));
    assert!(k.all().iter().all(|x| x.is_none()));
    // only some of them
    let first = format!("clip:{}", k.ids(k.to)[0]);
    k.trace(json!({"clips": [first]}));
    assert_eq!(k.all().iter().flatten().count(), 1);
}
/// Keys are on the same picture of the recording as they were, whatever was trimmed off its head.
#[test]
fn keys_stay_on_their_pictures() {
    let k = film("b-trace-keys");
    let a = k.ids(k.from)[0];
    // a shows frames 100 to 150 of the proxy: a key at 10 is on frame 110, which is frame 130 of the original
    k.k.ok("param_set", json!({"target": format!("node:{a}/1"), "values": {"exposure": {"keys": [{"t": 0.0, "v": 0.0}, {"t": 0.4, "v": 2.0}, {"t": 1.6, "v": -1.0}]}}, "timeline": format!("timeline:{}", k.from)}));
    let p = k.k.p();
    let keyed = p.seq(k.from).unwrap().clip(a).unwrap().grade.clone().unwrap();
    assert!(keyed.nodes[0].params.animated("exposure"), "{:?}", keyed.nodes[0].params);
    k.trace(json!({}));
    let p = k.k.p();
    let at = |s: Id, i: usize, frame: i64| {
        let c = p.seq(s).unwrap().video[0].clips[i].clone();
        // the instant at which it shows this frame of its recording
        let local = c.key_origin + (f(frame) - c.src_in);
        c.grade.as_ref().unwrap().nodes[0].params.float(schemas::node(), "exposure", local)
    };
    for frame in [100, 105, 110, 120, 140, 150] {
        assert!((at(k.from, 0, frame) - at(k.to, 1, frame + 20)).abs() < 1e-4, "{frame}: {} {}", at(k.from, 0, frame), at(k.to, 1, frame + 20));
    }
    assert!((at(k.to, 1, 130) - 2.0).abs() < 1e-4);
}
/// Two grades for the same moment: nobody guesses. It is told, chosen by hand, and what is chosen is kept to; a clip that is locked is not touched.
#[test]
fn what_is_ambiguous_is_chosen() {
    let k = film("b-trace-choose");
    // the same shot twice, graded differently
    let (c0, p) = (k.ids(k.from)[0], k.k.p());
    let m = p.seq(k.from).unwrap().clip(c0).unwrap().media;
    let mut q = Project::clone(&p);
    let s = cut(&mut q, "Twice", &[(m, "a", 0, 50, 100), (m, "a", 50, 50, 100)]);
    k.k.app.engine.doc.reset(q);
    let twice = k.ids(s);
    for (c, e) in twice.iter().zip([1.0, 2.0]) {
        k.k.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": e}, "timeline": format!("timeline:{s}")}));
    }
    let go = |more: Value| {
        let mut a = json!({"op": "trace", "from_seq": format!("timeline:{s}"), "to_seq": format!("timeline:{}", k.to)});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        k.k.ok("grade", a)
    };
    let o = go(json!({"clips": [format!("clip:{}", k.ids(k.to)[1])]}));
    assert_eq!((row(&o, 0)["state"].as_str(), o["to_choose"].as_i64(), o["traced"].as_i64()), (Some("choose"), Some(1), Some(0)), "{o}");
    assert_eq!(row(&o, 0)["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(k.exposure(k.to, 1), None);
    let target = format!("clip:{}", k.ids(k.to)[1]);
    let o = go(json!({"clips": [target], "choose": [{"clip": target, "from": format!("clip:{}", twice[1])}]}));
    assert_eq!((row(&o, 0)["state"].as_str(), k.exposure(k.to, 1)), (Some("chosen"), Some(2.0)));
    // left as it is, though one fits
    let other = format!("clip:{}", k.ids(k.to)[3]);
    k.trace(json!({"clips": [other], "choose": [{"clip": other, "from": null}]}));
    assert_eq!(k.exposure(k.to, 3), None);
    // the same grade twice is one
    k.k.ok("grade", json!({"op": "apply", "from": format!("clip:{}", twice[1]), "clips": [format!("clip:{}", twice[0])], "timeline": format!("timeline:{s}")}));
    let o = go(json!({"clips": [target]}));
    assert_eq!(row(&o, 0)["state"], "matched", "{o}");
    // locked
    let track = k.k.p().seq(k.to).unwrap().video[0].id;
    k.k.ok("track", json!({"op": "set", "track": format!("track:{track}"), "values": {"locked": true}, "timeline": format!("timeline:{}", k.to)}));
    let was = k.all();
    let o = k.trace(json!({}));
    assert_eq!((row(&o, 0)["state"].as_str(), o["traced"].as_i64()), (Some("locked"), Some(0)), "{o}");
    assert_eq!(k.all(), was);
    // what cannot be done says why
    let no = |a: Value| k.k.no("grade", a);
    let (u, w) = (format!("timeline:{}", k.from), format!("timeline:{}", k.to));
    assert!(no(json!({"op": "trace", "to_seq": w})).contains("from_seq"));
    assert!(no(json!({"op": "trace", "from_seq": w, "to_seq": w})).contains("same timeline"));
    assert!(no(json!({"op": "trace", "from_seq": "timeline:999", "to_seq": w})).contains("no timeline:999"));
    assert!(no(json!({"op": "trace", "from_seq": u, "to_seq": w, "choose": [{"clip": "clip:1", "from": null}]})).contains("no clip:1"));
    assert!(no(json!({"op": "trace", "from_seq": u, "to_seq": w, "rules": ["magic"]})).contains("magic"));
}
/// Groups come along, and an edit of another project gives its grades too.
#[test]
fn groups_and_other_projects() {
    let k = film("b-trace-other");
    let c = format!("clip:{}", k.ids(k.from)[1]);
    k.k.ok("grade_group", json!({"op": "add", "name": "Night", "clips": [c], "timeline": format!("timeline:{}", k.from)}));
    let file = k.k.dir.join("other.pounce");
    k.k.ok("project", json!({"op": "save_copy", "path": file}));
    let o = k.trace(json!({}));
    assert_eq!(o["groups"], 1, "{o}");
    let p = k.k.p();
    let (a, b) = (p.seq(k.from).unwrap().video[0].clips[1].group, p.seq(k.to).unwrap().video[0].clips[3].group);
    assert!(a != 0 && a == b);
    k.k.ok("history", json!({"op": "undo"}));
    // of the file, in a project that knows the originals alone
    let mut q = Project::clone(&k.k.p());
    q.sequences.remove(&k.from);
    q.active_sequence = k.to;
    k.k.app.engine.doc.reset(q);
    let o = k.k.ok("grade", json!({"op": "trace", "from_seq": format!("timeline:{}@{}", k.from, file.display()), "to_seq": format!("timeline:{}", k.to)}));
    assert_eq!(o["traced"], 7, "{o}");
    assert_eq!(k.exposure(k.to, 3), Some(0.5));
    assert_eq!(k.k.p().seq(k.to).unwrap().video[0].clips[3].group, 0);
}
/// Copies without names, reels or timecode: the pictures say which is which, whatever size they were made in and however they were brightened.
#[test]
fn by_what_the_pictures_show() {
    let k = empty("b-trace-alike");
    let src = ["testsrc2=size=320x180:rate=25,trim=end_frame=100", "mandelbrot=size=320x180:rate=25,trim=end_frame=100,format=yuv420p", "smptehdbars=size=320x180:rate=25,trim=end_frame=100"];
    let mut first = vec![];
    let mut again = vec![];
    for (i, s) in src.iter().enumerate() {
        let a = fixture(&format!("trace-{i}.mov"), &["-f", "lavfi", "-i", s, "-c:v", "prores_ks", "-profile:v", "1"]);
        let b = fixture(&format!("trace-copy-{}.mp4", (i + 1) % 3), &["-f", "lavfi", "-i", &format!("{s},eq=brightness=0.03:contrast=0.9,scale=640:360"), "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]);
        let (Some(_), Some(b)) = (a, b) else { return };
        // (names that say nothing)
        let (a, c) = (k.dir.join(format!("x{i}.mov")), k.dir.join(format!("y{}.mp4", (i + 1) % 3)));
        std::fs::copy(fixture(&format!("trace-{i}.mov"), &[]).unwrap(), &a).unwrap();
        std::fs::copy(b, &c).unwrap();
        first.push(a);
        again.push(c)
    }
    let add = |v: &[std::path::PathBuf]| -> Vec<Id> {
        v.iter().map(|f| k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().and_then(|s| s.split(':').nth(1)).and_then(|s| s.parse().ok()).unwrap()).collect()
    };
    let (a, b) = (add(&first), add(&again));
    let mut p = Project::clone(&k.p());
    let from = cut(&mut p, "From", &[(a[0], "one", 0, 40, 10), (a[1], "two", 40, 40, 10), (a[2], "three", 80, 40, 10)]);
    let to = cut(&mut p, "To", &[(b[2], "u", 0, 30, 12), (b[0], "v", 30, 30, 12), (b[1], "w", 60, 30, 12)]);
    k.app.engine.doc.reset(p);
    let k = Film { k, from, to };
    for (i, c) in k.ids(from).iter().enumerate() {
        k.k.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": i as f64 + 1.0}, "timeline": format!("timeline:{from}")}));
    }
    // words say nothing
    assert_eq!(k.trace(json!({"dry_run": true}))["matched"], 0);
    let o = k.trace(json!({"rules": ["timecode", "name", "similarity"]}));
    assert_eq!((o["matched"].as_i64(), k.all()), (Some(3), vec![Some(3.0), Some(1.0), Some(2.0)]), "{o}");
    assert!((0..3).all(|i| row(&o, i)["rule"] == "similarity"));
}
/// What the clock alone says: another camera is another recording, also where no reel says it; one that nothing tells apart is left to choose; the same camera at the same
/// moment is the same recording, whatever its file is called now.
#[test]
fn the_clock_alone_chooses_nothing() {
    let camera = |p: &mut Project, m: Id, model: &str, serial: &str| {
        let m = p.media_mut(m).unwrap();
        for (k, v) in [("camera.model", model), ("camera.serial", serial)] {
            if !v.is_empty() {
                m.info.meta.insert(k.into(), v.into());
            }
        }
    };
    // (what is known of both cameras; the edit has the graded recording itself; the state, whether it is sure and its exposure)
    type Case = (&'static str, [(&'static str, &'static str); 2], bool, &'static str, Option<bool>, Option<f32>);
    let cases: [Case; 7] = [
        ("nothing is known", [("", ""), ("", "")], false, "choose", Some(false), None),
        ("the edit has both", [("", ""), ("", "")], true, "none", None, None),
        ("two models", [("Zf", ""), ("A7R V", "")], false, "none", None, None),
        ("two of one model", [("Zf", "1"), ("Zf", "2")], false, "none", None, None),
        ("one model, and no number", [("Zf", ""), ("Zf", "")], false, "choose", Some(false), None),
        ("one camera", [("Zf", "1"), ("Zf", "1")], false, "matched", Some(true), Some(0.25)),
        ("one camera, and the edit has both files", [("Zf", "1"), ("Zf", "1")], true, "matched", Some(true), Some(0.25)),
    ];
    for (what, cams, both, state, sure, exposure) in cases {
        let k = empty(&format!("b-trace-clock-{}", what.replace([' ', ','], "-")));
        let mut p = Project::default();
        let a = item(&mut p, "/a/A001.mov", "", Some(H));
        let b = item(&mut p, "/b/other.mov", "", Some(H));
        camera(&mut p, a, cams[0].0, cams[0].1);
        camera(&mut p, b, cams[1].0, cams[1].1);
        let from = cut(&mut p, "From", &[(a, "one", 0, 50, 100)]);
        let mut events = vec![(b, "two", 0, 40, 105)];
        if both {
            events.push((a, "one", 40, 20, 500))
        }
        let to = cut(&mut p, "To", &events);
        k.app.engine.doc.reset(p);
        let k = Film { k, from, to };
        let c = k.ids(from)[0];
        k.k.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": 0.25}, "timeline": format!("timeline:{from}")}));
        let o = k.trace(json!({"rules": ["timecode"]}));
        assert_eq!((row(&o, 0)["state"].as_str(), row(&o, 0)["sure"].as_bool(), k.exposure(to, 0)), (Some(state), sure, exposure), "{what}: {o}");
        // what is left to choose can be chosen
        if state == "choose" {
            assert_eq!(row(&o, 0)["candidates"][0]["from"], json!(format!("clip:{c}")), "{what}");
            let target = format!("clip:{}", k.ids(to)[0]);
            k.trace(json!({"rules": ["timecode"], "choose": [{"clip": target, "from": format!("clip:{c}")}]}));
            assert_eq!(k.exposure(to, 0), Some(0.25), "{what}");
        }
    }
}
/// A name says which recording it is, surely where what is shown of it is the same or nothing is known of that; another place of it, or a recording of the same name that is as
/// long as it is not, is looked at.
#[test]
fn another_place_of_a_name_is_not_sure() {
    let one = |what: &str, paths: [&str; 2], tc: Option<i64>, long: i64, at: i64| -> Value {
        let k = empty(&format!("b-trace-place-{}", what.replace(' ', "-")));
        let mut p = Project::default();
        let a = item(&mut p, paths[0], "", tc);
        let b = if paths[0] == paths[1] { a } else { item(&mut p, paths[1], "", tc) };
        if a != b {
            p.media_mut(b).unwrap().info.duration = f(long)
        }
        let from = cut(&mut p, "From", &[(a, "one", 0, 50, 100)]);
        let to = cut(&mut p, "To", &[(b, "two", 0, 40, at)]);
        k.app.engine.doc.reset(p);
        let k = Film { k, from, to };
        let c = k.ids(from)[0];
        k.k.ok("param_set", json!({"target": format!("node:{c}/1"), "values": {"exposure": 0.25}, "timeline": format!("timeline:{from}")}));
        k.trace(json!({"rules": ["name"]}))
    };
    let path = ["/a/C0001.mov"; 2];
    for (what, paths, tc, long, at, sure) in [
        ("the same place", path, Some(H), 1000, 105, true),
        ("another place", path, Some(H), 1000, 700, false),
        ("another place, by its own time", path, None, 1000, 700, false),
        ("another place of the original", ["/a/C0001.mp4", "/b/C0001.mov"], Some(H), 1000, 700, false),
        ("the original, and no clock", ["/a/C0001.mp4", "/b/C0001.mov"], None, 1000, 700, true),
        ("a name that is another card's", ["/a/C0001.mp4", "/b/C0001.mp4"], None, 700, 105, false),
    ] {
        let o = one(what, paths, tc, long, at);
        assert_eq!((row(&o, 0)["state"].as_str(), row(&o, 0)["sure"].as_bool()), (Some("matched"), Some(sure)), "{what}: {o}");
        assert_eq!(o["check"].as_array().unwrap().is_empty(), sure, "{what}: {o}");
    }
}
