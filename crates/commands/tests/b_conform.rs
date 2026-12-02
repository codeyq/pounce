//! Conflicts of a conform, decided the same whatever the order in which recordings came; the lock; reconforming from bins and folders; the cut against a movie
//! of it (xchg-conform-tools).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
/// (name, reel, timecode, width, seconds)
type Rec = (&'static str, &'static str, i64, u32, i64);
fn item(p: &mut Project, (name, reel, tc, width, secs): Rec, folder: &str) -> Id {
    let v = VideoStream { codec: "h264".into(), width, height: width * 9 / 16, rate: R, frames: 25 * secs as u64 as i64, duration: Time::SECOND * secs, ..Default::default() };
    let info = MediaInfo { video: vec![v], duration: Time::SECOND * secs, start_tc: Some(tc), tc_rate: Some(R), reel: reel.into(), ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/{folder}/{name}"), info, ..Default::default() })
}
const H: i64 = 25 * 3600;
/// What fits the three events: the first one, whose own is gone, by everything, two that fit alike; the second one, beside its own; the third has only its own.
const HAVE: [Rec; 5] = [("a.mxf", "R1", H, 1920, 40), ("a_4k.mov", "R1", H, 3840, 40), ("a.mov", "R1", H, 1920, 60), ("b.mxf", "R2", H, 1920, 40), ("z.mov", "R9", H, 1920, 40)];
fn kit(name: &str, order: &[usize]) -> Kit {
    let k = empty(name);
    let mut p = Project::default();
    let mut clips = vec![];
    let add = |p: &mut Project, m: Id, n: &str, i: i64, clips: &mut Vec<ClipRef>| clips.push(Arc::new(Clip { id: p.new_id(), media: m, name: n.into(), start: R.from_frame(50 * i), dur: R.from_frame(50), src_in: R.from_frame(100), ..Default::default() }));
    let own: Vec<Id> = [("a.mov", "R1", H, 1920, 40), ("b_other.mov", "", H, 1920, 40), ("c.mov", "R3", H, 1920, 40)].into_iter().map(|r| item(&mut p, r, "own")).collect();
    Arc::make_mut(p.media.get_mut(&own[0]).unwrap()).offline = true;
    // (the second event is called like another recording)
    for (i, n) in ["a", "b", "c"].iter().enumerate() {
        if i == 1 {
            Arc::make_mut(p.media.get_mut(&own[1]).unwrap()).info.reel = "R2".into();
        }
        add(&mut p, own[i], n, i as i64, &mut clips);
    }
    for i in order {
        item(&mut p, HAVE[*i], "here");
    }
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    p.add_sequence(Sequence { name: "Cut".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    k.app.engine.doc.reset(p);
    k
}
fn linked(k: &Kit) -> Vec<String> {
    let p = k.p();
    p.active().unwrap().video[0].clips.iter().map(|c| format!("{}", p.media[&c.media].path)).collect()
}
fn clip(k: &Kit, i: usize) -> String {
    format!("clip:{}", k.p().active().unwrap().video[0].clips[i].id)
}
#[test]
fn conflicts_are_found_and_decided_whatever_the_order() {
    let mut all: Vec<Vec<String>> = vec![];
    let mut first: Option<Value> = None;
    for order in [[0usize, 1, 2, 3, 4], [4, 3, 2, 1, 0], [2, 0, 4, 1, 3]] {
        let k = kit("b-conform-order", &order);
        let o = k.ok("conform", json!({"op": "conflicts"}));
        let rows = o["rows"].as_array().unwrap();
        // a: its own is gone, two files of that name fit (one that is called otherwise does not); b: another one fits as well as its own
        assert_eq!(rows.iter().map(|r| r["name"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b"], "{o}");
        let names = |r: &Value| -> Vec<String> { r["fit"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_string()).collect() };
        assert_eq!((names(&rows[0]), rows[0]["rule"].as_str().unwrap(), rows[0]["its_own_fits"].as_bool().unwrap()), (vec!["a.mov".into(), "a.mxf".into()], "reel+timecode+name", false));
        assert_eq!((names(&rows[1]), rows[1]["its_own_fits"].as_bool().unwrap(), rows[1]["decided"]["by"].as_str().unwrap()), (vec!["b.mxf".into(), "b_other.mov".into()], true, "linked"), "{o}");
        // what would be taken does not depend on the order in which they came
        let decided: Value = rows.iter().map(|r| json!([r["decided"]["by"], k.p().media[&r["decided"]["media"].as_str().unwrap()[6..].parse::<Id>().unwrap()].path])).collect();
        assert_eq!(first.get_or_insert(decided.clone()), &decided);
        assert_eq!(linked(&k), ["/own/a.mov", "/own/b_other.mov", "/own/c.mov"], "conflicts only says it");
        let before = k.p();
        let o = k.ok("conform", json!({"op": "resolve"}));
        assert!(o["linked"].as_u64().unwrap() >= 1 && o["undecided"] == json!([]), "{o}");
        all.push(linked(&k));
        // one step
        k.app.engine.doc.undo();
        assert_eq!(*k.p(), *before);
        k.app.engine.doc.redo();
        assert_eq!(&linked(&k), all.last().unwrap());
    }
    assert!(all.windows(2).all(|w| w[0] == w[1]), "{all:?}");
    // (the longest of equal size wins for a; b keeps what it has, unless something else is preferred)
    assert_eq!(all[0], ["/here/a.mov", "/own/b_other.mov", "/own/c.mov"]);
    let k = kit("b-conform-order", &[3, 1, 0, 4, 2]);
    k.ok("conform", json!({"op": "resolve", "prefer": ["name"]}));
    assert_eq!(linked(&k), ["/here/a.mov", "/here/b.mxf", "/own/c.mov"]);
}
#[test]
fn what_is_preferred_and_by_hand() {
    let k = kit("b-conform-prefer", &[0, 1, 2, 3, 4]);
    // by name alone, and by a name that does not exist
    k.ok("conform", json!({"op": "resolve", "prefer": ["name"], "clips": [clip(&k, 0)]}));
    assert_eq!(linked(&k)[0], "/here/a.mov");
    let e = k.no("conform", json!({"op": "resolve", "prefer": ["luck"]}));
    assert!(e.contains("luck"), "{e}");
    // two that only the folder tells apart stay undecided when nothing else may decide
    let o = k.ok("conform", json!({"op": "resolve", "prefer": ["rate"], "clips": [clip(&k, 0)]}));
    assert!(o["linked"] == 0 && o["undecided"] == json!([clip(&k, 0)]), "{o}");
    // by hand: one that fits as well, not one that does not
    let id = |n: &str, d: &str| format!("media:{}", k.p().media.values().find(|m| m.path == format!("/{d}/{n}")).unwrap().id);
    k.ok("conform", json!({"op": "resolve", "clips": [clip(&k, 0)], "media": id("a.mxf", "here")}));
    assert_eq!(linked(&k)[0], "/here/a.mxf");
    let e = k.no("conform", json!({"op": "resolve", "clips": [clip(&k, 0)], "media": id("z.mov", "here")}));
    assert!(e.contains("does not fit"), "{e}");
    let e = k.no("conform", json!({"op": "resolve", "media": id("a.mov", "here")}));
    assert!(e.contains("decides one event"), "{e}");
}
#[test]
fn a_locked_clip_keeps_its_recording() {
    let k = kit("b-conform-lock", &[0, 1, 2, 3, 4]);
    let o = k.ok("conform", json!({"op": "lock", "clips": [clip(&k, 0), clip(&k, 1)]}));
    assert_eq!((o["changed"].as_u64(), o["on"].as_bool()), (Some(2), Some(true)));
    let o = k.ok("conform", json!({"op": "conflicts"}));
    assert!(o["conflicts"] == 0 && o["locked"].as_array().unwrap().len() == 2, "{o}");
    assert_eq!(k.ok("conform", json!({"op": "resolve"}))["linked"], 0);
    assert_eq!(k.ok("conform", json!({"op": "run", "which": "all"}))["linked"], 0);
    let e = k.no("conform", json!({"op": "link", "clip": clip(&k, 0), "media": format!("media:{}", k.p().media.values().find(|m| m.path == "/here/a.mxf").unwrap().id)}));
    assert!(e.contains("locked"), "{e}");
    assert_eq!(linked(&k), ["/own/a.mov", "/own/b_other.mov", "/own/c.mov"]);
    // it is kept with the project, comes back with undo, and goes
    let text = serde_json::to_string(&*k.p()).unwrap();
    let p: Project = serde_json::from_str(&text).unwrap();
    assert!(p.active().unwrap().video[0].clips[0].conform_lock && !p.active().unwrap().video[0].clips[2].conform_lock);
    k.app.engine.doc.undo();
    assert!(!k.p().active().unwrap().video[0].clips[0].conform_lock);
    k.app.engine.doc.redo();
    k.ok("conform", json!({"op": "lock", "clips": [clip(&k, 0)], "on": false}));
    assert_eq!(k.ok("conform", json!({"op": "resolve"}))["linked"], 1);
    assert_eq!(linked(&k), ["/here/a.mov", "/own/b_other.mov", "/own/c.mov"]);
}
fn movie(f: &Path, tc: &str, colour: &str, frames: usize) -> bool {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let src = format!("color={colour}:size=160x90:rate=25,trim=end_frame={frames}");
    Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-timecode", tc]).arg(f).status().is_ok_and(|s| s.success())
}
/// From a bin: what lies in it. From a folder of a disk: what fits comes into the project, what does not stays out; by timecode the same moments are shown.
#[test]
fn reconformed_from_a_bin_and_from_a_disk() {
    let k = empty("b-conform-disk");
    let d = k.dir.join("disk");
    // offline copies of a cut, the recordings a minute earlier in their files: the same clock
    if !movie(&d.join("cards/a.mov"), "00:59:58:00", "red", 200) {
        return skips::missing("ffmpeg");
    }
    assert!(movie(&d.join("cards/b.mov"), "01:00:00:00", "green", 200) && movie(&d.join("cards/else.mov"), "05:00:00:00", "blue", 50) && movie(&d.join("other/a.mov"), "09:00:00:00", "white", 200));
    std::fs::write(d.join("cards/notes.txt"), "no movie").unwrap();
    let mut p = Project::default();
    let mut clips = vec![];
    for (i, n) in ["a.mov", "b.mov", "c.mov"].iter().enumerate() {
        let m = item(&mut p, (n, "", H, 160, 8), "gone");
        Arc::make_mut(p.media.get_mut(&m).unwrap()).offline = true;
        clips.push(Arc::new(Clip { id: p.new_id(), media: m, name: file_stem(n).into(), start: R.from_frame(50 * i as i64), dur: R.from_frame(50), src_in: R.from_frame(25), ..Default::default() }));
    }
    let t = Track { id: p.new_id(), clips, ..Default::default() };
    p.add_sequence(Sequence { name: "Cut".into(), rate: R, width: 160, height: 90, video: vec![Arc::new(t)], ..Default::default() });
    k.app.engine.doc.reset(p);
    let had = k.p().media.len();
    k.ok("conform", json!({"op": "lock", "clips": [clip(&k, 1)]}));
    let o = k.ok("conform", json!({"op": "reconform", "folder": d}));
    let row = |i: usize| o["rows"].as_array().unwrap().iter().find(|r| r["clip"] == clip(&k, i)).cloned();
    assert!(o["linked"] == 1 && o["locked"] == json!([clip(&k, 1)]) && row(0).unwrap()["rule"] == "name+timecode" && row(1).is_none() && row(2).unwrap()["state"] == "nothing fits", "{o}");
    let p = k.p();
    let c = p.active().unwrap().video[0].clips[0].clone();
    assert!(p.media[&c.media].path.ends_with("disk/cards/a.mov") && p.media.len() == had + 1, "only what fits comes in: {o}");
    // the recording on the disk begins two seconds earlier: the same timecode is shown
    assert_eq!(c.src_in, R.from_frame(25 + 50));
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&p.active().unwrap().clone(), Time::ZERO, &pn_render::RenderOpts::new(160, 90))).unwrap();
    let px = i.px[i.px.len() / 2];
    assert!(px[0] > 0.8 && px[1] < 0.2, "{px:?}");
    k.app.engine.doc.undo();
    assert_eq!(k.p().media.len(), had);
    // once more without the lock, and again: nothing changes the second time
    k.ok("conform", json!({"op": "lock", "clips": [clip(&k, 1)], "on": false}));
    assert_eq!(k.ok("conform", json!({"op": "reconform", "folder": d}))["linked"], 2);
    let o = k.ok("conform", json!({"op": "reconform", "folder": d}));
    assert!(o["linked"] == 0 && k.p().media.len() == had + 2, "{o}");
    // from a bin: only what lies in it
    k.ok("media_set", json!({"op": "bin_create", "name": "Masters"}));
    let bin = format!("bin:{}", k.p().bins.iter().find(|b| b.name == "Masters").unwrap().id);
    let other = k.ok("media_import", json!({"paths": [d.join("other/a.mov")], "bin": bin}));
    let other = other["imported"][0]["id"].as_str().unwrap().to_string();
    let o = k.ok("conform", json!({"op": "reconform", "bin": bin, "clips": [clip(&k, 0)], "by": "start"}));
    assert!(o["linked"] == 1 && format!("media:{}", k.p().active().unwrap().video[0].clips[0].media) == other, "{o}");
    let e = k.no("conform", json!({"op": "reconform"}));
    assert!(e.contains("bin or from a folder"), "{e}");
}
/// The cut beside a movie of it: where a shot is another one, slipped, or missing.
#[test]
fn the_cut_against_an_offline_reference() {
    let k = empty("b-conform-reference");
    let f = k.dir.join("pan.mov");
    // a picture that moves with every frame
    let src = "testsrc2=size=320x180:rate=25,trim=end_frame=200,scroll=horizontal=0.013:vertical=0.007";
    let made = Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", src, "-c:v", "libx264", "-qp", "10", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-timecode", "01:00:00:00"]).arg(&f).status();
    if !made.is_ok_and(|s| s.success()) {
        return skips::missing("ffmpeg");
    }
    let other = k.dir.join("other.mov");
    assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "mandelbrot=size=320x180:rate=25,trim=end_frame=200", "-c:v", "libx264", "-qp", "10", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]).arg(&other).status().is_ok_and(|s| s.success()));
    let ids: Vec<String> = [&f, &other].iter().map(|f| k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()).collect();
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [320, 180]}));
    let place = |m: &str, a: f64, b: f64| k.ok("place", json!({"source": {"media": m, "in": a, "out": b, "audio": false}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let shots = [place(&ids[0], 0.0, 2.0), place(&ids[0], 2.0, 4.0), place(&ids[0], 4.0, 6.0), place(&ids[0], 6.0, 8.0)];
    // the movie of the cut is the recording itself: the same frames
    let o = k.ok("conform", json!({"op": "compare", "path": f}));
    assert!(o["same"] == true && o["compared"] == 200 && o["by"] == "beginning", "{o}");
    // a range that goes on behind the end ends with it, and that is told
    let o = k.ok("conform", json!({"op": "compare", "path": f, "from": "4s", "to": "9999s"}));
    assert!(o["same"] == true && o["compared"] == 100 && o["clamped"].to_string().contains("to"), "{o}");
    // the second shot is slipped by five frames, the fourth is another picture
    k.ok("trim", json!({"op": "slip", "clip": shots[1], "delta": 0.2}));
    let at = k.p().active().unwrap().duration().secs();
    k.ok("edit", json!({"op": "delete", "clips": [shots[3]]}));
    k.ok("place", json!({"source": {"media": ids[1], "in": 0.0, "out": 2.0, "audio": false}, "mode": "overwrite", "at": at - 2.0}));
    let o = k.ok("conform", json!({"op": "compare", "media": ids[0]}));
    let rows: Vec<(i64, i64, Option<i64>)> = o["rows"].as_array().unwrap().iter().map(|r| (r["frame"].as_i64().unwrap(), r["frames"].as_i64().unwrap(), r["slipped"].as_i64())).collect();
    assert_eq!(rows, [(50, 50, Some(5)), (150, 50, None)], "{o}");
    assert!(o["rows"][0]["clips"] == json!([shots[1]]) && o["same"] == false, "{o}");
    // a part, and a movie that begins elsewhere
    let o = k.ok("conform", json!({"op": "compare", "path": f, "from": "0f", "to": "40f"}));
    assert!(o["same"] == true && o["compared"] == 40, "{o}");
    let o = k.ok("conform", json!({"op": "compare", "path": f, "from": "0f", "to": "40f", "offset": "10f"}));
    assert!(o["same"] == false && o["not_in_the_movie"]["before"] == 10 && o["rows"][0]["slipped"] == 10, "{o}");
    let e = k.no("conform", json!({"op": "compare"}));
    assert!(e.contains("needs the movie"), "{e}");
}
