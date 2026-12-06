//! Photographs that are developed together: which belong together, what a change of one does to the others, and what stays its own.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_media::Image;
use pn_model::{NodeType, ParamSet};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn sizes(o: &Value) -> Vec<usize> {
    o["groups"].as_array().unwrap().iter().map(|g| g["photos"].as_array().unwrap().len()).collect()
}
/// Two bursts and a photo between them.
fn day() -> Vec<Taken> {
    let mut v: Vec<Taken> = (0..4).map(|i| Taken { at: i / 2, moved: 0.02 * i as f32, ..USUAL }).collect();
    v.push(Taken { at: 200, scene: 1, ..USUAL });
    v.extend((0..3).map(|i| Taken { at: 400 + i, scene: 2, moved: 0.01 * i as f32, ..USUAL }));
    v
}
#[test]
fn bursts_are_found() {
    let d = desk("bursts");
    let clips = d.album(&day());
    let before = serde_json::to_string(&*d.f.app.project()).unwrap();
    let o = d.f.call("photo", json!({"op": "group", "album": "A", "dry_run": true}));
    println!("{o:#}");
    assert_eq!(sizes(&o), [4, 3]);
    assert_eq!(serde_json::to_string(&*d.f.app.project()).unwrap(), before, "a rehearsal leaves nothing");
    let o = d.f.call("photo", json!({"op": "group", "album": "A"}));
    assert_eq!((sizes(&o), &o["alone"]), (vec![4, 3], &json!(1)));
    assert_eq!(o["groups"][0]["photos"], json!(clips[..4]));
    let g = d.f.call("photo", json!({"op": "get", "ids": [clips[0]]}));
    assert_eq!(g["photos"][0]["group"]["photos"], 4);
    // what is in a group stays there
    let e = d.f.no("photo", json!({"op": "group", "ids": clips[..4]}));
    assert!(e.contains("in a group already"), "{e}");
}
/// The largest difference of two pictures, in codes of 0..1.
fn apart(a: &Image, b: &Image) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
/// Changed through its group, a photo looks as if it had been changed itself, and so do the others of the group; nothing else moves.
#[test]
fn a_change_of_one_is_a_change_of_all() {
    let look = json!({"exposure": 0.7, "contrast": 15, "saturation": -20, "temp": 9});
    // each photo by itself
    let d = desk("each");
    d.album(&day());
    let was = d.out("was");
    d.f.call("photo", json!({"op": "edit", "album": "A", "values": look}));
    let each = d.out("each");
    let d = desk("together");
    let clips = d.album(&day());
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    let state = serde_json::to_string(&*d.f.app.project()).unwrap();
    let o = d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "values": look}));
    assert_eq!(o["changed_with_their_group"], json!([clips[0], clips[2], clips[3]]));
    let check = |name: &str, changed: &[usize]| {
        for (i, x) in d.out(name).iter().enumerate() {
            let (want, not) = if changed.contains(&i) { (&each, &was) } else { (&was, &each) };
            assert!(apart(&x.0, &want[i].0) < 0.002, "{name}, photo {i}: {}", apart(&x.0, &want[i].0));
            assert!(apart(&x.0, &not[i].0) > 0.02, "{name}: photo {i} can be told from the other");
        }
    };
    check("group", &[0, 1, 2, 3]);
    // one step back, and everything is as it was
    d.f.undo();
    assert_eq!(serde_json::to_string(&*d.f.app.project()).unwrap(), state);
    let o = d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "alone": true, "values": look}));
    assert!(o.get("changed_with_their_group").is_none(), "{o}");
    check("alone", &[1]);
    // a crop is of one photo
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"crop": [0.25, 0.25, 0.5, 0.5]}}));
    let now = d.out("cropped");
    assert_eq!((now[0].0.w, now[1].0.w), (300, 600));
}
/// The camera let in half and twice as much light in the middle of a burst: they come out alike. A cloud that the camera made up for is left as it is.
#[test]
fn a_jumping_exposure_is_evened() {
    let d = desk("even");
    let clips = d.album(&[USUAL, Taken { shutter: 500, ..USUAL }, Taken { shutter: 125, ..USUAL }, Taken { shutter: 150, light: 0.6, ..USUAL }]);
    let was = d.out("was");
    assert!(was[1].1 / was[0].1 < 0.6 && was[2].1 / was[0].1 > 1.8, "they differ");
    let o = d.f.call("photo", json!({"op": "group", "album": "A"}));
    println!("{o:#}");
    assert_eq!(sizes(&o), [4]);
    let by = &o["groups"][0]["evened_stops"];
    assert!(by.get(&clips[3]).is_none(), "{by}");
    let now = d.out("now");
    for i in 1..4 {
        let k = now[i].1 / now[0].1;
        assert!((k - 1.0).abs() < 0.04, "photo {i}: {k}");
    }
    // as the camera made them
    let d = desk("uneven");
    d.album(&[USUAL, Taken { shutter: 500, ..USUAL }]);
    let o = d.f.call("photo", json!({"op": "group", "album": "A", "even": false}));
    assert!(o["groups"][0].get("evened_stops").is_none());
}
/// Mean light, in stops. (The middle pixel of a chequered picture is one of two tones.)
fn mean(i: &Image) -> f64 {
    let y: f64 = i.px.iter().map(|p| [0.2126, 0.7152, 0.0722].iter().zip(p).map(|(k, v)| k * pn_color::Transfer::Srgb.decode(*v as f64)).sum::<f64>()).sum();
    (y / i.px.len() as f64).log2()
}
/// Camera RAW that lies and camera RAW that stands in one album: as bright as the camera showed each, the two of a burst by the same values, and what a person
/// sets begins at nothing.
#[test]
fn camera_raw_begins_as_the_camera_showed_it() {
    let d = desk("start");
    let files: Vec<PathBuf> = [(600u32, 400u32, 0u32, 0u32), (600, 400, 1, 0), (400, 600, 500, 1)].iter().enumerate().map(|(i, (w, h, at, scene))| {
        let p = d.dir.join(format!("RAW_{i}.DNG"));
        let t = Taken { scene: *scene, ..USUAL };
        dng::write(&p, *w, *h, &format!("2026:05:04 10:{:02}:{:02}", at / 60, at % 60), |x, y| light(&t, x as f32 / *w as f32, y as f32 / *h as f32).map(|v| v as f64));
        p
    }).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    d.f.call("photo", json!({"op": "album", "plain": true, "name": "A", "ids": ids}));
    let seen: Vec<f64> = files.iter().map(|f| mean(&pn_media::preview(f, 448).unwrap())).collect();
    let off = |name: &str| -> Vec<f64> { d.out(name).iter().zip(&seen).map(|(i, s)| mean(&i.0) - s).collect() };
    let was = off("was");
    assert_eq!(sizes(&d.f.call("photo", json!({"op": "group", "album": "A"}))), [2]);
    let o = d.f.call("photo", json!({"op": "auto", "album": "A"}));
    let now = off("now");
    println!("off before {was:?}, after {now:?}\n{}", o["developed"]);
    assert!(was.iter().any(|w| w.abs() > 0.3), "there is something to do: {was:?}");
    assert!(now.iter().all(|n| n.abs() < 0.12), "{now:?}");
    assert_eq!(o["developed"].as_array().unwrap().len(), 2, "a set is judged once");
    // what a person sets is as it was
    let p = d.f.app.project();
    let g = p.groups[0].post.as_ref().unwrap();
    assert!(g.nodes.iter().all(|n| n.params == ParamSet::default()));
    for c in p.sequences.values().find(|s| s.album).unwrap().video[0].clips.iter() {
        let first = c.grade.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Corrector).unwrap();
        assert!(first.label.is_empty() && first.params == ParamSet::default());
    }
    // a second time changes nothing
    let was = d.out("once");
    d.f.call("photo", json!({"op": "auto", "album": "A"}));
    assert!(d.out("twice").iter().zip(&was).all(|(a, b)| apart(&a.0, &b.0) < 0.01));
}
/// Camera RAW of one burst that the camera gave other white balances and exposures: together they come out alike, also where each was developed by itself before, and
/// `auto` judges the set by the photo that the others were evened to.
#[test]
fn camera_raw_of_a_burst_comes_out_alike() {
    let d = desk("burst");
    // the second one a stop darker, the third one with the white balance of another light
    let other = [dng::NEUTRAL[0] * 1.35, dng::NEUTRAL[1], dng::NEUTRAL[2] * 0.75];
    let files: Vec<PathBuf> = [(250u32, dng::NEUTRAL), (500, dng::NEUTRAL), (250, other)].iter().enumerate().map(|(i, (shutter, white))| {
        let p = d.dir.join(format!("RAW_{i}.DNG"));
        let t = Taken { shutter: *shutter, ..USUAL };
        dng::write_taken(&p, (600, 400), &format!("2026:05:04 10:00:0{i}"), *shutter, *white, |x, y| light(&t, x as f32 / 600.0, y as f32 / 400.0).map(|v| v as f64));
        p
    }).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    d.f.call("photo", json!({"op": "album", "plain": true, "name": "A", "ids": ids}));
    let was = d.out("was");
    println!("apart before: {} {}", apart(&was[0].0, &was[1].0), apart(&was[0].0, &was[2].0));
    assert!(apart(&was[0].0, &was[1].0) > 0.03 && apart(&was[0].0, &was[2].0) > 0.02, "they differ");
    // each by itself first
    d.f.call("photo", json!({"op": "auto", "album": "A"}));
    let start = || -> Vec<Option<ParamSet>> {
        let p = d.f.app.project();
        let clips = p.sequences.values().find(|s| s.album).unwrap().video[0].clips.clone();
        clips.iter().map(|c| c.grade.as_ref().and_then(|g| g.nodes.iter().find(|n| n.label == "As the camera showed it").map(|n| n.params.clone()))).collect()
    };
    let alone = start();
    println!("alone: {alone:?}");
    let o = d.f.call("photo", json!({"op": "group", "album": "A"}));
    println!("{o:#}");
    assert_eq!(sizes(&o), [3]);
    // what each began with becomes what all of them begin with
    assert!(start().windows(2).all(|w| w[0] == w[1] && w[0].is_some()), "{:?}", start());
    assert!(alone.windows(2).any(|w| w[0] != w[1]), "they began otherwise");
    assert!(o["groups"][0]["white_balance_k"].as_f64().is_some(), "{o}");
    let alike = |name: &str| {
        let now = d.out(name);
        let a = [apart(&now[0].0, &now[1].0), apart(&now[0].0, &now[2].0)];
        println!("{name}: {a:?}");
        assert!(a.iter().all(|x| *x < 0.02), "{name}: {a:?}");
        now
    };
    alike("together");
    d.f.call("photo", json!({"op": "auto", "album": "A"}));
    let now = alike("developed");
    // as bright as the camera showed the one that the others were evened to
    let p = d.f.app.project();
    let clips = p.sequences.values().find(|s| s.album).unwrap().video[0].clips.clone();
    let like = clips.iter().position(|c| !c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| n.label == "Even exposure"))).unwrap();
    let off = mean(&now[like].0) - mean(&pn_media::preview(&files[like], 448).unwrap());
    assert!(off.abs() < 0.15, "photo {like} is {off} stops off");
}
/// A photo that is taken out of its set by collapse has the grade of the set as its own: it looks the same, and nobody is told that its look changes.
#[test]
fn collapse_says_nothing_of_a_look_that_stays() {
    let d = desk("collapse");
    let clips = d.album(&[USUAL, Taken { at: 1, moved: 0.01, ..USUAL }]);
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": 1.0}}));
    let album = d.f.app.project().sequences.values().find(|s| s.album).unwrap().id;
    let was = d.out("was");
    let o = d.f.call("grade_group", json!({"op": "collapse", "clips": [clips[1]], "timeline": format!("timeline:{album}")}));
    assert!(apart(&was[1].0, &d.out("now")[1].0) < 0.01);
    assert!(!o["warnings"].to_string().contains("look changes"), "{o}");
    // taken out without it, it does change, and that is told
    let o = d.f.call("grade_group", json!({"op": "remove", "clips": [clips[0]], "timeline": format!("timeline:{album}")}));
    assert!(o["warnings"].to_string().contains("look changes"), "{o}");
}
/// Exported once more into the same folder on another day, when nobody remembers who made what is there: what was exported is replaced, what a camera
/// recorded never is.
#[test]
fn exports_can_be_made_again() {
    let d = desk("again");
    d.album(&[USUAL]);
    let to = |folder: &Path, name: &str| json!({"op": "export", "album": "A", "folder": folder, "name": name, "format": "jpeg", "overwrite": true});
    let o = d.f.call("photo", to(&d.dir.join("out"), "a"));
    let f = PathBuf::from(o["photos"][0]["path"].as_str().unwrap());
    assert!(pn_media::says(&f).unwrap()["camera.model"].contains("NIKON Z f"), "it says what it was taken with");
    let next = desk("another day");
    next.album(&[USUAL]);
    next.f.call("photo", json!({"op": "edit", "album": "A", "values": {"exposure": 1.0}}));
    let was = std::fs::read(&f).unwrap();
    next.f.call("photo", to(&d.dir.join("out"), "a"));
    assert!(std::fs::read(&f).unwrap() != was, "the new one is there");
    let original = d.dir.join("DSC_0000.jpg");
    let was = std::fs::read(&original).unwrap();
    let e = next.f.no("photo", to(&d.dir, "DSC_0000"));
    assert!(e.contains("it is an original, recorded by"), "{e}");
    assert!(std::fs::read(&original).unwrap() == was);
}
/// Effects by one number: of the whole set, of one photo alone, gone at 0, and one step.
#[test]
fn effects_by_one_number() {
    let d = desk("effects");
    let clips = d.album(&day());
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    let was = d.out("was");
    for k in ["dehaze", "clarity", "texture", "vignette", "grain", "black_and_white"] {
        let state = serde_json::to_string(&*d.f.app.project()).unwrap();
        d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "values": {k: 80}}));
        for (i, x) in d.out(k).iter().enumerate() {
            let a = apart(&x.0, &was[i].0);
            assert!(if i < 4 { a > 0.02 } else { a < 0.002 }, "{k}, photo {i}: {a}");
        }
        d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "values": {k: 0}}));
        assert!(apart(&d.out(&format!("{k} none"))[1].0, &was[1].0) < 0.002, "{k} at 0");
        d.f.undo();
        d.f.undo();
        assert_eq!(serde_json::to_string(&*d.f.app.project()).unwrap(), state, "{k}");
    }
    d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "alone": true, "values": {"black_and_white": 100}}));
    let now = d.out("alone");
    assert!(apart(&now[0].0, &was[0].0) < 0.002 && now[1].0.px.iter().all(|p| (p[0] - p[2]).abs() < 0.01));
}
/// What stands in a photo, or its sky, is found without film: one window of a set, and a mask for each of its photos. Following stays with film.
#[test]
fn a_part_of_every_photo_of_a_set_is_found() {
    let d = desk("parts");
    let clips = d.album(&day());
    let o = d.f.call("photo", json!({"op": "group", "album": "A"}));
    let g = o["groups"][0]["group"].as_str().unwrap().to_string();
    let n = d.f.call("grade_group", json!({"op": "grade", "group": g, "side": "after"}))["nodes"][0].as_str().unwrap().to_string();
    let o = d.f.call("mask", json!({"op": "object", "target": n, "subject": "sky", "timeline": "A"}));
    assert_eq!(o["clips"], json!(clips[..4]));
    let e = d.f.no("stabilize", json!({"op": "analyze", "clips": [clips[0]], "timeline": "A"}));
    assert!(e.contains("no moving picture"), "{e}");
}
/// Camera RAW of a folder that POUNCE_RAW_SAMPLES names: prints what belongs together, how long it took, and writes a small picture of each photo before and
/// after one of a group is changed.
#[test]
#[ignore = "needs camera RAW files: POUNCE_RAW_SAMPLES=folder"]
fn camera_raw() {
    let from = PathBuf::from(std::env::var("POUNCE_RAW_SAMPLES").expect("POUNCE_RAW_SAMPLES"));
    let d = desk("raw");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&from).unwrap().flat_map(|f| std::fs::read_dir(f.unwrap().path()).into_iter().flatten()).map(|f| f.unwrap().path()).collect();
    files.sort();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), files.len(), "{o}");
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let name: std::collections::HashMap<String, String> = o["added"].as_array().unwrap().iter().zip(&files).map(|(c, f)| (c["clip"].as_str().unwrap().to_string(), f.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned())).collect();
    let t = std::time::Instant::now();
    let o = d.f.call("photo", json!({"op": "group", "album": "A"}));
    println!("{} photos compared in {:.2} s, alone {}, not read {}", files.len(), t.elapsed().as_secs_f32(), o["alone"], o["not_read"]);
    let mut first = None;
    for g in o["groups"].as_array().unwrap() {
        let of: Vec<&str> = g["photos"].as_array().unwrap().iter().map(|c| name[c.as_str().unwrap()].as_str()).collect();
        println!("{of:?} alike {} pause {} s evened {} white {}", g["alike"], g["longest_pause_s"], g["evened_stops"], g["white_balance_k"]);
        first = first.or(g["photos"][0].as_str().map(str::to_string));
    }
    let out = |n: &str| {
        let t = std::time::Instant::now();
        let o = d.f.call("photo", json!({"op": "export", "album": "A", "folder": from.join(format!("../raw-out/{n}")), "format": "jpeg", "within": {"long": 480}, "space": "srgb", "overwrite": true}));
        println!("{n}: {} exported in {:.1} s", o["photos"].as_array().unwrap().len(), t.elapsed().as_secs_f32());
    };
    let t = std::time::Instant::now();
    let o = d.f.call("photo", json!({"op": "auto", "album": "A"}));
    println!("as the camera showed it, {:.1} s: {}", t.elapsed().as_secs_f32(), o["developed"]);
    if let Ok(p) = std::env::var("POUNCE_RAW_PROJECT") {
        d.f.call("project", json!({"op": "save", "path": p}));
    }
    out("before");
    if let Some(c) = first {
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"exposure": 0.6, "temp": 25, "contrast": 15}}));
        out("after");
    }
}
