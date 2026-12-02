//! Shots that leave for visual effects and come back (xchg-vfx-pulls): names, plates with handles and slate, the count sheet, and returned versions, which
//! land on the right shots, frame for frame. Pictures are written and read: the encoder is not used.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn exr(f: &Path, (w, h): (u32, u32), v: f32) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    pn_media::save_image(f, &pn_media::Image { w, h, px: vec![[v, v, v, 1.0]; (w * h) as usize], color_space: "linear-rec709".into() }, pn_media::ImageFormat::Exr, 1.0).unwrap();
}
/// Pictures whose grey says which they are: `v0` and 0.01 more each.
fn recording(k: &Kit, name: &str, n: usize, rate: &str, size: (u32, u32), v0: f32) -> String {
    let d = k.dir.join(name);
    for i in 0..n {
        exr(&d.join(format!("{name}.{i:04}.exr")), size, v0 + i as f32 * 0.01);
    }
    k.ok("media_import", json!({"paths": [d.join(format!("{name}.0000.exr"))], "as_sequence": true, "rate": rate}))["imported"][0]["id"].as_str().unwrap().to_string()
}
/// Recordings A (60 frames of 25) and B (100 of 50, larger) and a cut: A 10..20, B 20..40, A 2..8, A 30..40.
fn film(name: &str) -> (Kit, Vec<String>) {
    let k = empty(name);
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("linear-rec709".into(), "linear-rec709".into(), "none".into());
    p.active_sequence = edit::new_sequence(&mut p, "T", FrameRate::new(25, 1), 64, 36, 1, 1).unwrap();
    k.app.engine.doc.reset(p);
    let (a, b) = (recording(&k, "A", 60, "25", (64, 36), 0.1), recording(&k, "B", 100, "50", (96, 54), 0.1));
    let mut clips = vec![];
    for (m, i, o) in [(&a, 10.0 / 25.0, 20.0 / 25.0), (&b, 20.0 / 50.0, 40.0 / 50.0), (&a, 2.0 / 25.0, 8.0 / 25.0), (&a, 30.0 / 25.0, 40.0 / 25.0)] {
        clips.push(k.ok("place", json!({"source": {"media": m, "in": i, "out": o}, "mode": "append"}))["video"][0].as_str().unwrap().to_string());
    }
    (k, clips)
}
fn of_a(f: usize) -> f32 {
    0.1 + f as f32 * 0.01
}
/// The grey of frames of the timeline.
fn greys(k: &Kit, frames: std::ops::Range<i64>) -> Vec<f32> {
    let p = k.p();
    let s = p.active().unwrap().clone();
    frames
        .map(|f| {
            let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&s, s.rate.from_frame(f), &RenderOpts::new(64, 36))).unwrap();
            i.px[(i.w * (i.h / 2) + i.w / 2) as usize][1]
        })
        .collect()
}
#[track_caller]
fn near(got: &[f32], want: &[f32], what: &str) {
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.002), "{what}: {got:?}, {want:?}");
}
fn name_of(k: &Kit, clip: &str) -> String {
    let p = k.p();
    p.active().unwrap().clip(clip[5..].parse().unwrap()).unwrap().name.clone()
}
#[test]
fn shots_have_names() {
    let (k, clips) = film("b-vfx-names");
    let o = k.ok("vfx", json!({"op": "name", "clips": clips}));
    assert_eq!(o["shots"].as_array().unwrap().iter().map(|x| x["shot"].as_str().unwrap()).collect::<Vec<_>>(), ["SH0010", "SH0020", "SH0030", "SH0040"]);
    assert_eq!(clips.iter().map(|c| name_of(&k, c)).collect::<Vec<_>>(), ["SH0010", "SH0020", "SH0030", "SH0040"]);
    // asked again nothing changes; one that came between gets a number between, at both ends too
    assert_eq!(k.ok("vfx", json!({"op": "name", "clips": clips}))["named"], 0);
    let m = k.p().active().unwrap().clip(clips[0][5..].parse().unwrap()).unwrap().media;
    let new = |at: f64| k.ok("place", json!({"source": {"media": format!("media:{m}"), "in": 0.0, "out": 0.08}, "mode": "insert", "at": at}))["video"][0].as_str().unwrap().to_string();
    let end = k.p().active().unwrap().duration().secs();
    let (last, mid, first) = (new(end), new(0.4), new(0.0));
    let all = k.ok("vfx", json!({"op": "name"}));
    assert_eq!(all["shots"].as_array().unwrap().iter().map(|x| x["shot"].as_str().unwrap()).collect::<Vec<_>>(), ["SH0004", "SH0010", "SH0015", "SH0020", "SH0030", "SH0040", "SH0050"], "{all}");
    assert_eq!((name_of(&k, &first), name_of(&k, &mid), name_of(&k, &last)), ("SH0004".into(), "SH0015".into(), "SH0050".into()));
    // from the beginning, with words and another step; one undo step
    k.ok("vfx", json!({"op": "name", "again": true, "pattern": "{timeline}_x###", "start": 1, "step": 1}));
    assert_eq!(name_of(&k, &first), "T_x001");
    k.app.engine.doc.undo();
    assert_eq!(name_of(&k, &first), "SH0004");
    for (v, why) in [(json!({"pattern": "SH"}), "place of the number"), (json!({"pattern": "{nothing}##"}), "there is no word"), (json!({"pattern": "a/b##"}), "cannot be a shot name"), (json!({"step": 0}), "step")] {
        let mut a = json!({"op": "name"});
        a.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        let e = k.no("vfx", a);
        assert!(e.contains(why), "{e}");
    }
}
/// What was written: the files of each name, in order, as (size, grey of the middle, the picture has one colour).
fn written(d: &Path) -> BTreeMap<String, Vec<((u32, u32), f32, bool)>> {
    let mut names: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".exr")).collect();
    names.sort();
    let mut out: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for n in names {
        let stem = n.rsplit_once('.').unwrap().0.rsplit_once('.').unwrap().0.to_string();
        let i = pn_media::load_image(&d.join(&n)).unwrap();
        let mid = i.px[i.px.len() / 2 + i.w as usize / 2][1];
        out.entry(stem).or_default().push(((i.w, i.h), mid, i.px.iter().all(|p| (p[1] - mid).abs() < 0.01)));
    }
    out
}
#[test]
fn plates_have_their_handles_and_a_slate() {
    let (k, clips) = film("b-vfx-pull");
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    // a grade is no part of a plate
    let n = k.ok("grade_node", json!({"op": "add", "clip": clips[0]}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &clips[0][5..]), "values": {"exposure": 2.0}}));
    // nor that which the recording has wherever it is placed
    k.app.engine.doc.edit("x", "", |p| {
        let (s, c) = (p.active_sequence, clips[0][5..].parse().unwrap());
        let v = edit::share_version(p, s, c, "Day")?;
        let m = p.seq(s).unwrap().clip(c).unwrap().media;
        p.media_mut(m).unwrap().default_grade = v;
        Ok(())
    }).unwrap();
    let d = k.dir.join("plates");
    let o = k.ok("vfx", json!({"op": "pull", "clips": clips, "handles": 4, "folder": d, "settings": {"kind": "image_sequence", "image_format": "exr", "color_space": "linear-rec709"}}));
    // it renders nothing by itself: the call that does is in the answer
    assert!(o.get("job").is_none() && o["render"]["tool"] == "render", "{o}");
    let r = k.ok("render", o["render"]["args"].clone());
    let w = k.ok("job", json!({"op": "wait", "job": r["job"], "timeout": 25}));
    assert_eq!(w["state"], "done", "{w}");
    let w = written(&d);
    assert_eq!(w.keys().collect::<Vec<_>>(), ["SH0010", "SH0020", "SH0030", "SH0040"]);
    let of_b = |f: usize| 0.1 + f as f32 * 0.01;
    for (shot, size, want) in [
        ("SH0010", (64, 36), (6..24).map(of_a).collect::<Vec<_>>()),
        // its own rate and size: frames 16 to 43 of fifty a second
        ("SH0020", (96, 54), (16..44).map(of_b).collect()),
        // as far as the recording goes
        ("SH0030", (64, 36), (0..12).map(of_a).collect()),
        ("SH0040", (64, 36), (26..44).map(of_a).collect()),
    ] {
        let v = &w[shot];
        assert!(!v[0].2 && v[0].0 == size, "{shot}: the slate has words");
        assert!(v[1..].iter().all(|x| x.0 == size && x.2), "{shot}");
        near(&v[1..].iter().map(|x| x.1).collect::<Vec<_>>(), &want, shot);
    }
    let s = &o["shots"][2];
    assert!(s["handles"] == json!([2, 4]) && s["cut"] == json!([3, 8]) && s["frames"] == 13 && s["shot"] == "SH0030", "{s}");
    // the count sheet says the same
    let f = k.dir.join("count.csv");
    assert_eq!(k.ok("report", json!({"op": "write", "list": "vfx", "path": f}))["rows"], 4);
    let t = std::fs::read_to_string(&f).unwrap();
    let rows: Vec<Vec<&str>> = t.trim_start_matches('\u{feff}').lines().map(|l| l.split(',').collect()).collect();
    let at = |row: usize, c: &str| rows[row][rows[0].iter().position(|h| *h == c).unwrap_or_else(|| panic!("{c}: {:?}", rows[0]))];
    for (row, frames, before, after, first, last, rate) in [(1, "19", "4", "4", "5", "14", "25"), (2, "29", "4", "4", "5", "24", "50"), (3, "13", "2", "4", "3", "8", "25"), (4, "19", "4", "4", "5", "14", "25")] {
        assert_eq!((at(row, "Plate frames"), at(row, "Handle before"), at(row, "Handle after"), at(row, "Cut begins at"), at(row, "Cut ends at"), at(row, "Rate")), (frames, before, after, first, last, rate), "{t}");
    }
    assert!(at(2, "Size") == "96x54" && at(1, "Shot") == "SH0010" && at(1, "Slate") == "1", "{t}");
    // it is in the project too: the job that renders it is one step, the plates are another
    assert_eq!(k.p().sequences.len(), 6);
    k.app.engine.doc.undo();
    assert!(k.p().queue.is_empty() && k.p().sequences.len() == 6);
    k.app.engine.doc.undo();
    assert_eq!(k.p().sequences.len(), 1);
    // without a slate, and what cannot be pulled
    let o = k.ok("vfx", json!({"op": "pull", "clips": [clips[0]], "handles": 0, "slate": false}));
    assert!(o["shots"][0]["frames"] == 10 && o["shots"][0]["cut"] == json!([0, 9]) && o["render"]["args"]["settings"]["mode"] == "individual", "{o}");
    k.ok("param_set", json!({"target": clips[1], "values": {"name": "SH0010"}}));
    let e = k.no("vfx", json!({"op": "pull", "clips": [clips[0], clips[1]]}));
    assert!(e.contains("both called"), "{e}");
}
/// A version that came back: as many frames as its plate, the grey of shot and frame.
fn vendor(k: &Kit, dir: &str, file: &str, n: usize, v0: f32, size: (u32, u32)) -> std::path::PathBuf {
    let d = k.dir.join(dir);
    for i in 0..n {
        exr(&d.join(format!("{file}.{:04}.exr", 1001 + i)), size, v0 + i as f32 * 0.002);
    }
    d
}
#[test]
fn versions_land_on_their_shots() {
    let (k, clips) = film("b-vfx-return");
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    k.ok("vfx", json!({"op": "pull", "clips": clips, "handles": 4}));
    let was = greys(&k, 0..36);
    // shots 1, 2 and 4 come back, in a folder each or not, one of them without the slate; beside them what is nobody's
    let back = |f: usize, v0: f32| v0 + f as f32 * 0.002;
    vendor(&k, "back", "SH0010_v001", 19, 0.3, (64, 36));
    vendor(&k, "back/sh0020", "sh0020-comp-v2", 29, 0.5, (96, 54));
    vendor(&k, "back/sh0020/old", "sh0020-comp-v1", 29, 0.9, (96, 54));
    vendor(&k, "back/four", "SH0040_v003_final", 18, 0.7, (64, 36));
    vendor(&k, "back/else", "SH0400_v001", 5, 0.9, (64, 36));
    let dir = k.dir.join("back");
    let rev = k.app.engine.doc.revision();
    let o = k.ok("vfx", json!({"op": "return", "paths": [dir], "dry": true}));
    assert!(o["placed"] == 3 && k.app.engine.doc.revision() == rev, "{o}");
    let o = k.ok("vfx", json!({"op": "return", "paths": [dir]}));
    let state = |o: &Value, shot: &str| -> Vec<String> { o["shots"].as_array().unwrap().iter().filter(|r| r["shot"] == shot).map(|r| format!("{} {}", r["state"].as_str().unwrap(), r["version"])).collect() };
    assert_eq!((state(&o, "SH0010"), state(&o, "SH0020"), state(&o, "SH0030"), state(&o, "SH0040")), (vec!["placed 1".into()], vec!["older 1".into(), "placed 2".into()], vec!["nothing came back null".into()], vec!["placed 3".into()]), "{o}");
    assert!(o["others"].as_array().unwrap().iter().any(|x| x["file"].as_str().unwrap().contains("SH0400")), "{o}");
    // frame for frame: slate and handles are passed over
    let want = |one: f32, two: f32, four: f32| -> Vec<f32> {
        let mut v: Vec<f32> = (0..10).map(|f| back(5 + f, one)).collect();
        v.extend((0..10).map(|f| back(5 + f * 2, two)));
        v.extend(&was[20..26]);
        v.extend((0..10).map(|f| back(4 + f, four)));
        v
    };
    near(&greys(&k, 0..36), &want(0.3, 0.5, 0.7), "first versions");
    assert_eq!(clips.iter().map(|c| name_of(&k, c)).collect::<Vec<_>>(), ["SH0010", "SH0020", "SH0030", "SH0040"], "a shot keeps its name");
    // one step back and forth
    k.app.engine.doc.undo();
    near(&greys(&k, 0..36), &was, "undone");
    k.app.engine.doc.redo();
    near(&greys(&k, 0..36), &want(0.3, 0.5, 0.7), "done again");
    // the same folder once more changes nothing
    let o = k.ok("vfx", json!({"op": "return", "paths": [dir]}));
    assert!(o["placed"] == 0 && state(&o, "SH0010") == ["shown already 1"], "{o}");
    // a next version; what was there stays as a take, and so does the recording
    vendor(&k, "back2", "SH0010_v10", 19, 0.4, (64, 36));
    vendor(&k, "back2", "SH0010_v9", 19, 0.9, (64, 36));
    k.ok("vfx", json!({"op": "return", "paths": [k.dir.join("back2")]}));
    near(&greys(&k, 0..10), &(0..10).map(|f| back(5 + f, 0.4)).collect::<Vec<_>>(), "the second version");
    let l = k.ok("vfx", json!({"op": "list", "clips": [clips[0]]}));
    assert!(l["shots"][0]["versions"] == json!([1, 10]) && l["shots"][0]["shown"] == 10 && l["shots"][0]["plate_frames"] == 19, "{l}");
    k.ok("take", json!({"op": "select", "clip": clips[0], "take": 0}));
    near(&greys(&k, 0..10), &was[..10], "the recording");
    k.ok("take", json!({"op": "select", "clip": clips[0], "take": 1}));
    near(&greys(&k, 0..10), &(0..10).map(|f| back(5 + f, 0.3)).collect::<Vec<_>>(), "the first version");
    // a grade on the clip is on what came back
    k.ok("take", json!({"op": "select", "clip": clips[0], "take": 2}));
    let n = k.ok("grade_node", json!({"op": "add", "clip": clips[0]}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &clips[0][5..]), "values": {"exposure": 1.0}}));
    near(&greys(&k, 0..1), &[back(5, 0.4) * 2.0], "graded");
    // (and the sheet says which version is shown)
    let f = k.dir.join("count.csv");
    k.ok("report", json!({"op": "write", "list": "vfx", "path": f}));
    let t = std::fs::read_to_string(&f).unwrap();
    assert!(t.lines().any(|l| l.contains("SH0010") && l.contains("v010")) && t.lines().any(|l| l.contains("SH0040") && l.contains("v003")), "{t}");
}
/// The cut goes on while the shots are away: clips that were trimmed, moved and slipped get the frames that they show.
#[test]
fn a_cut_that_went_on() {
    let (k, clips) = film("b-vfx-trimmed");
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    k.ok("vfx", json!({"op": "pull", "clips": clips, "handles": 4}));
    let back = |f: usize, v0: f32| v0 + f as f32 * 0.002;
    // the first one begins two frames earlier, into its handle; the last one later and ends earlier
    k.ok("trim", json!({"op": "ripple", "clip": clips[0], "edge": "head", "delta": -0.08}));
    k.ok("trim", json!({"op": "ripple", "clip": clips[3], "edge": "head", "delta": 0.12}));
    k.ok("trim", json!({"op": "ripple", "clip": clips[3], "edge": "tail", "delta": -0.04}));
    let p = k.p();
    let s = p.active().unwrap().clone();
    let at = |c: &str| -> (i64, i64) {
        let c = s.clip(c[5..].parse().unwrap()).unwrap();
        (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end()))
    };
    let ((a, b), (c, d)) = (at(&clips[0]), at(&clips[3]));
    assert_eq!((b - a, d - c), (12, 6));
    vendor(&k, "back", "SH0010_v001", 19, 0.3, (64, 36));
    vendor(&k, "back", "SH0040_v001", 19, 0.7, (64, 36));
    let o = k.ok("vfx", json!({"op": "return", "paths": [k.dir.join("back")]}));
    assert_eq!(o["placed"], 2, "{o}");
    near(&greys(&k, a..b), &(0..12).map(|f| back(3 + f, 0.3)).collect::<Vec<_>>(), "into the handle");
    near(&greys(&k, c..d), &(0..6).map(|f| back(8 + f, 0.7)).collect::<Vec<_>>(), "later and shorter");
    // trimmed again while the version is shown, and the next version
    k.ok("trim", json!({"op": "ripple", "clip": clips[0], "edge": "head", "delta": 0.12}));
    vendor(&k, "back2", "SH0010_v002", 18, 0.5, (64, 36));
    k.ok("vfx", json!({"op": "return", "paths": [k.dir.join("back2")]}));
    let (a, b) = {
        let p = k.p();
        let c = p.active().unwrap().clip(clips[0][5..].parse().unwrap()).unwrap().clone();
        let r = p.active().unwrap().rate;
        (r.to_frame_round(c.start), r.to_frame_round(c.end()))
    };
    // (this one has no slate)
    near(&greys(&k, a..b), &(0..9).map(|f| back(5 + f, 0.5)).collect::<Vec<_>>(), "the next version");
}
/// A clip at twice its speed shows every second frame of what came back.
#[test]
fn a_shot_at_another_speed() {
    let (k, clips) = film("b-vfx-speed");
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    k.ok("speed", json!({"op": "set", "clips": [clips[3]], "percent": 200}));
    let o = k.ok("vfx", json!({"op": "pull", "clips": [clips[3]], "handles": 2}));
    let n = o["shots"][0]["frames"].as_u64().unwrap() as usize;
    let before = o["shots"][0]["handles"][0].as_u64().unwrap() as usize;
    vendor(&k, "back", "SH0040_v001", n, 0.3, (64, 36));
    let o = k.ok("vfx", json!({"op": "return", "paths": [k.dir.join("back")]}));
    assert_eq!(o["placed"], 1, "{o}");
    let p = k.p();
    let c = p.active().unwrap().clip(clips[3][5..].parse().unwrap()).unwrap().clone();
    let r = p.active().unwrap().rate;
    let (a, b) = (r.to_frame_round(c.start), r.to_frame_round(c.end()));
    assert!((c.speed - 2.0).abs() < 1e-9);
    near(&greys(&k, a..b), &(0..(b - a) as usize).map(|f| 0.3 + (1 + before + 2 * f) as f32 * 0.002).collect::<Vec<_>>(), "twice as fast");
}
#[test]
fn what_does_not_fit_is_told_and_not_placed() {
    let (k, clips) = film("b-vfx-wrong");
    k.ok("vfx", json!({"op": "name", "clips": clips}));
    k.ok("vfx", json!({"op": "pull", "clips": [clips[0], clips[1], clips[3]], "handles": 4}));
    let was = greys(&k, 0..36);
    vendor(&k, "back/a", "SH0010_v001", 17, 0.3, (64, 36));
    vendor(&k, "back/b", "SH0020_v001", 29, 0.3, (96, 54));
    vendor(&k, "back/c", "SH0020_v001", 29, 0.3, (96, 54));
    vendor(&k, "back/d", "SH0030_v001", 13, 0.3, (64, 36));
    let o = k.ok("vfx", json!({"op": "return", "paths": [k.dir.join("back")]}));
    let why = |shot: &str| o["shots"].as_array().unwrap().iter().find(|r| r["shot"] == shot).and_then(|r| r["why"].as_str()).unwrap_or("").to_string();
    assert!(o["placed"] == 0 && why("SH0010").contains("17 frames, its plate 19") && why("SH0020").contains("2 times") && why("SH0030").contains("no plate"), "{o}");
    near(&greys(&k, 0..36), &was, "nothing changed");
    // beyond the handles
    k.ok("trim", json!({"op": "ripple", "clip": clips[3], "edge": "head", "delta": -0.28}));
    vendor(&k, "late", "SH0040_v001", 19, 0.3, (64, 36));
    let o = k.ok("vfx", json!({"op": "return", "paths": [k.dir.join("late")]}));
    assert!(o["placed"] == 0 && o["shots"].as_array().unwrap().iter().any(|r| r["why"].as_str().is_some_and(|w| w.contains("beyond the handles"))), "{o}");
    let e = k.no("vfx", json!({"op": "return"}));
    assert!(e.contains("paths are required"), "{e}");
}
