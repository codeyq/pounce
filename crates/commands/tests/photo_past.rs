//! The history of every photo: what was done to it, also before the project was opened.
mod cutting;
mod photos;
use photos::*;
use pn_model::{ClipRef, SequenceRef, edit as ed, schemas};
use serde_json::{Value, json};

fn find(d: &Desk, id: &str) -> (SequenceRef, ClipRef) {
    let id = id.strip_prefix("clip:").unwrap().parse().unwrap();
    d.f.app.project().sequences.values().find_map(|s| Some((s.clone(), s.clip(id)?.clone()))).unwrap()
}
/// An album of so many photos: their clips.
fn album(d: &Desk, n: usize) -> Vec<String> {
    let ids: Vec<String> = (0..n).map(|i| d.photo(&format!("p{i}.jpg"), Taken { at: i as u32, ..USUAL })).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect()
}
/// How a photo looks, whatever numbers its nodes have: its own edit and that of its group.
fn look(d: &Desk, id: &str) -> Value {
    let (p, c) = (d.f.app.project(), find(d, id).1);
    let g = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let of = g.map(|g| ed::photo_edit_plain(&pn_model::Clip { grade: g.post.clone(), fx: g.fx.clone(), ..Default::default() }));
    json!([ed::photo_edit_plain(&c), of])
}
fn edit(d: &Desk, ids: &[&String], values: Value, label: &str) {
    d.f.call("photo", json!({"op": "edit", "ids": ids, "values": values, "label": label}));
}
fn steps(d: &Desk, id: &str) -> Vec<Value> {
    d.f.call("photo", json!({"op": "history", "ids": [id]}))["steps"].as_array().unwrap().clone()
}
fn names(d: &Desk, id: &str) -> Vec<String> {
    steps(d, id).iter().map(|s| format!("{}{}", s["what"].as_str().unwrap(), if s["current"] == true { " *" } else { "" })).collect()
}
fn step(d: &Desk, id: &str, what: &str) -> u64 {
    steps(d, id).iter().find(|s| s["what"] == what).unwrap_or_else(|| panic!("{what}: {:?}", names(d, id)))["id"].as_u64().unwrap()
}
fn back(d: &Desk, id: &str, what: &str) -> Value {
    d.f.call("photo", json!({"op": "go_back", "ids": [id], "step": step(d, id, what)}))
}
fn undo(d: &Desk) {
    d.f.call("history", json!({"op": "undo"}));
}
fn save(d: &Desk, name: &str) -> std::path::PathBuf {
    let f = d.f.dir.join(name);
    d.f.call("project", json!({"op": "save_as", "path": f}));
    f
}
fn open(d: &Desk, f: &std::path::Path) {
    d.f.call("project", json!({"op": "new", "discard": true}));
    d.f.call("project", json!({"op": "open", "path": f}));
}
#[test]
fn it_is_there_when_the_project_is_opened_again() {
    let d = desk("past-open");
    let c = album(&d, 2);
    let a = &c[0];
    assert!(steps(&d, a).is_empty(), "nothing was done to it yet: {:?}", names(&d, a));
    let mut looks = vec![look(&d, a)];
    for (v, l) in [(json!({"exposure": 0.5}), "Exposure +0.50 · p0.jpg"), (json!({"contrast": 20}), "Contrast 20 · p0.jpg"), (json!({"crop": [0.1, 0.1, 0.5, 0.5]}), "Crop · p0.jpg")] {
        edit(&d, &[a], v, l);
        looks.push(look(&d, a))
    }
    let all = ["Crop *", "Contrast 20", "Exposure +0.50", "Start"];
    assert_eq!(names(&d, a), all);
    assert!(steps(&d, &c[1]).is_empty());
    // closed and opened, saved under another name, and the first one is as it was
    let first = save(&d, "one.pounce");
    open(&d, &first);
    assert_eq!(names(&d, a), all);
    let second = save(&d, "two.pounce");
    open(&d, &second);
    assert_eq!(names(&d, a), all);
    edit(&d, &[a], json!({"saturation": 10}), "Saturation 10 · p0.jpg");
    let more = ["Saturation 10 *", "Crop", "Contrast 20", "Exposure +0.50", "Start"];
    assert_eq!(names(&d, a), more);
    d.f.call("project", json!({"op": "save"}));
    open(&d, &first);
    assert_eq!(names(&d, a), all);
    // without looking at it: saved under a third name right after opening
    let third = save(&d, "three.pounce");
    open(&d, &third);
    assert_eq!(names(&d, a), all);
    open(&d, &second);
    assert_eq!(names(&d, a), more);
    // any of them, in any order, as one step; nothing goes from the list
    let newest = look(&d, a);
    for (what, n) in [("Exposure +0.50", 1), ("Start", 0), ("Crop", 3), ("Contrast 20", 2)] {
        let o = back(&d, a, what);
        assert_eq!(look(&d, a), looks[n], "{what}: {o}");
        assert_eq!(steps(&d, a).iter().map(|s| s["what"].as_str().unwrap()).collect::<Vec<_>>(), ["Saturation 10", "Crop", "Contrast 20", "Exposure +0.50", "Start"]);
        assert_eq!(steps(&d, a).iter().find(|s| s["current"] == true).unwrap()["what"], what);
        undo(&d);
        assert_eq!(look(&d, a), newest);
    }
    // what is done from there comes on top
    back(&d, a, "Exposure +0.50");
    edit(&d, &[a], json!({"shadows": 10}), "Shadows 10 · p0.jpg");
    assert_eq!(names(&d, a)[..2], ["Shadows 10 *".to_string(), "Saturation 10".into()]);
    let now = look(&d, a);
    back(&d, a, "Saturation 10");
    back(&d, a, "Shadows 10");
    assert_eq!(look(&d, a), now);
    // and the copy of the file has it too
    d.f.call("project", json!({"op": "save"}));
    let copy = d.f.dir.join("copy.pounce");
    std::fs::copy(&second, &copy).unwrap();
    open(&d, &copy);
    assert_eq!(names(&d, a)[0], "Shadows 10 *");
    let beside = d.f.dir.join("beside.pounce");
    d.f.call("project", json!({"op": "save_copy", "path": beside}));
    open(&d, &beside);
    assert_eq!(names(&d, a)[0], "Shadows 10 *");
    assert!(d.f.no("photo", json!({"op": "go_back", "ids": [a], "step": 999})).contains("photo(op=history"));
}
#[test]
fn photos_that_are_edited_together_have_it_each() {
    let d = desk("past-group");
    let c = album(&d, 3);
    edit(&d, &[&c[0]], json!({"exposure": 0.2}), "Exposure +0.20 · p0.jpg");
    let alone = look(&d, &c[0]);
    d.f.call("photo", json!({"op": "join", "ids": [c[0], c[1]], "to": c[2], "label": "Group"}));
    let p = |i: usize| look(&d, &c[i]);
    edit(&d, &[&c[0]], json!({"exposure": 1.0}), "Exposure +1.00 · Group of 3");
    let then: Vec<Value> = (0..3).map(p).collect();
    edit(&d, &[&c[1]], json!({"contrast": 30}), "Contrast 30 · Group of 3");
    edit(&d, &[&c[2]], json!({"crop": [0.2, 0.2, 0.5, 0.5]}), "Crop · p2.jpg");
    let last: Vec<Value> = (0..3).map(p).collect();
    for i in 0..3 {
        let n = names(&d, &c[i]);
        assert!(n.iter().any(|n| n.starts_with("Contrast 30")) && n.iter().any(|n| n == "Exposure +1.00"), "{n:?}");
        assert_eq!(n[0] == "Crop *", i == 2, "{n:?}")
    }
    // the group goes along, and what is of another photo alone stays
    back(&d, &c[0], "Exposure +1.00");
    assert_eq!((p(0), p(1)), (then[0].clone(), then[1].clone()));
    assert_eq!((&p(2)[0], &p(2)[1]), (&last[2][0], &then[2][1]), "its crop is its own");
    undo(&d);
    assert_eq!((0..3).map(p).collect::<Vec<_>>(), last);
    // alone: the others stay, and it leaves them
    d.f.call("photo", json!({"op": "go_back", "ids": [c[0]], "step": step(&d, &c[0], "Exposure +1.00"), "alone": true}));
    assert_eq!((find(&d, &c[0]).1.group, p(1), p(2)), (0, last[1].clone(), last[2].clone()));
    undo(&d);
    // before it was in the group
    back(&d, &c[0], "Exposure +0.20");
    assert_eq!((p(0), p(1), p(2)), (alone, last[1].clone(), last[2].clone()));
    undo(&d);
    assert_eq!((0..3).map(p).collect::<Vec<_>>(), last);
    // several photos by one call, in no group
    let d = desk("past-several");
    let c = album(&d, 2);
    edit(&d, &[&c[0], &c[1]], json!({"exposure": 0.4}), "Exposure +0.40 · 2 photos");
    edit(&d, &[&c[0], &c[1]], json!({"contrast": 9}), "Contrast 9 · 2 photos");
    assert_eq!(names(&d, &c[0]), names(&d, &c[1]));
    d.f.call("photo", json!({"op": "go_back", "ids": c, "step": step(&d, &c[0], "Exposure +0.40")}));
    assert_eq!(names(&d, &c[1]), ["Contrast 9", "Exposure +0.40 *", "Start"]);
}
#[test]
fn a_slider_is_one_line_and_the_oldest_lines_go() {
    let d = desk("past-slider");
    let c = album(&d, 1);
    let (doc, a) = (d.f.app.engine.doc.clone(), &c[0]);
    edit(&d, &[a], json!({"exposure": 0.1, "contrast": 5}), "Auto · p0.jpg");
    let (s, k) = find(&d, a);
    let pull = |id: &str, from: f32, to: f32, label: &str| {
        doc.gesture_begin("Pull");
        for i in 0..=20 {
            let v = from + (to - from) * i as f32 / 20.0;
            let set = |g: &mut pn_model::Grade| g.nodes.iter_mut().try_for_each(|n| n.params.set_f(schemas::node(), id, v).map(drop));
            doc.gesture(|p| ed::mutate_grade(p, s.id, k.id, set)).unwrap()
        }
        doc.gesture_commit();
        doc.rename_step("Pull", label);
    };
    pull("exposure", 0.1, 0.8, "Exposure +0.80 · p0.jpg");
    assert_eq!(names(&d, a), ["Exposure +0.80 *", "Auto", "Start"]);
    let before = look(&d, a);
    pull("exposure", 0.8, 0.3, "Exposure +0.30 · p0.jpg");
    assert_eq!(names(&d, a), ["Exposure +0.30 *", "Auto", "Start"]);
    pull("saturation", 1.0, 1.2, "Saturation 20 · p0.jpg");
    pull("exposure", 0.3, 0.8, "Exposure +0.80 · p0.jpg");
    assert_eq!(names(&d, a), ["Exposure +0.80 *", "Saturation 20", "Exposure +0.30", "Auto", "Start"]);
    back(&d, a, "Auto");
    assert_ne!(look(&d, a), before);
    undo(&d);
    // by itself, a moment after it was let go
    pull("contrast", 1.0, 1.1, "Contrast 10 · p0.jpg");
    let (s, k) = find(&d, a);
    let t = std::time::Instant::now();
    while d.f.app.past.rows(&d.f.app.project(), &s, &k).is_none_or(|r| r[0].what != "Contrast 10") {
        assert!(t.elapsed().as_secs() < 5);
        std::thread::sleep(std::time::Duration::from_millis(20))
    }
    let mut looks = vec![];
    for i in 0..130 {
        edit(&d, &[a], if i % 2 == 0 { json!({"exposure": i as f64 / 100.0}) } else { json!({"contrast": i}) }, &format!("Step {} · p0.jpg", ["a", "b"][i % 2].repeat(i + 1)));
        looks.push(look(&d, a))
    }
    d.f.call("photo", json!({"op": "edit", "ids": [a], "values": {"shadows": 12, "highlights": -8}}));
    assert_eq!(names(&d, a)[0], "Set highlights, shadows *");
    looks.push(look(&d, a));
    d.f.call("photo", json!({"op": "edit", "ids": [a], "values": {"vignette": -10}}));
    assert_eq!(names(&d, a)[0], "Set vignette *");
    looks.push(look(&d, a));
    let most = pn_commands::tools::photo_past::MOST;
    assert_eq!(steps(&d, a).len(), most);
    let f = save(&d, "many.pounce");
    open(&d, &f);
    let all = steps(&d, a);
    assert_eq!(all.len(), most);
    for i in [0, 57, most - 1] {
        d.f.call("photo", json!({"op": "go_back", "ids": [a], "step": all[i]["id"]}));
        assert_eq!(look(&d, a), looks[131 - i], "{}", all[i])
    }
}
/// Of a project that is locked with a key it is locked too, and nobody reads it without.
#[test]
fn it_is_locked_with_its_project() {
    pn_model::sealed::keep_keys_here();
    let d = desk("past-locked");
    let c = album(&d, 1);
    edit(&d, &[&c[0]], json!({"exposure": 0.5}), "Exposure +0.50 · p0.jpg");
    let f = save(&d, "locked.pounce");
    assert_eq!(names(&d, &c[0]).len(), 2);
    let kept = || pn_commands::versions::home(&d.f.app.project()).join("photos");
    assert!(std::fs::read_to_string(kept()).unwrap().contains("Exposure"));
    d.f.call("project", json!({"op": "seal"}));
    edit(&d, &[&c[0]], json!({"contrast": 9}), "Contrast 9 · p0.jpg");
    d.f.call("project", json!({"op": "save"}));
    let text = std::fs::read_to_string(kept()).unwrap();
    assert!(text.contains("sealed") && !text.contains("Exposure") && !text.contains("Contrast"), "{text}");
    // (as a version that knows nothing of it leaves it)
    open(&d, &f);
    assert_eq!(names(&d, &c[0]), ["Contrast 9 *", "Exposure +0.50", "Start"]);
    back(&d, &c[0], "Exposure +0.50");
    assert_eq!(names(&d, &c[0])[1], "Exposure +0.50 *");
}
/// `cargo test --release -p pn-commands --test photo_past -- --ignored --nocapture`
#[test]
#[ignore = "a measurement: 2000 photos of 30 steps each"]
fn how_long_it_takes() {
    use pn_base::{Id, Time};
    use pn_commands::tools::photo_past::Past;
    use pn_model::*;
    use std::{sync::Arc, time::Instant};
    const LONG: Time = Time::SECOND;
    let _home = pn_base::Home::new();
    let dir = std::env::temp_dir().join(format!("pn-past-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::default();
    let (a, t) = (p.new_id(), p.new_id());
    let track = Arc::new(Track { id: t, kind: TrackKind::Video, ..Default::default() });
    p.sequences.insert(a, Arc::new(Sequence { id: a, name: "A".into(), rate: p.default_rate, width: 3240, height: 2160, album: true, video: vec![track], ..Default::default() }));
    let mut clips = vec![];
    for i in 0..2000i64 {
        let (m, c, n) = (p.new_id(), p.new_id(), [p.new_id(), p.new_id(), p.new_id()]);
        let video = vec![VideoStream { codec: "image".into(), width: 6000, height: 4000, frames: 1, ..Default::default() }];
        p.media.insert(m, Arc::new(MediaItem { id: m, name: format!("DSC_{i:04}.nef"), path: format!("/photos/DSC_{i:04}.nef"), info: MediaInfo { video, ..Default::default() }, ..Default::default() }));
        let mut nodes: Vec<Node> = n.iter().enumerate().map(|(k, id)| Node { id: *id, inputs: if k > 0 { vec![n[k - 1]] } else { Default::default() }, ..Default::default() }).collect();
        for x in &mut nodes {
            for (id, v) in [("contrast", 1.1), ("saturation", 1.2), ("temp", 12.0), ("shadows", 20.0)] {
                x.params.set_f(schemas::node(), id, v).unwrap()
            }
        }
        let grade = Some(Arc::new(Grade { output: n[2], nodes, ..Default::default() }));
        clips.push(Arc::new(Clip { id: c, kind: ClipKind::Media, media: m, name: format!("DSC_{i:04}.nef"), start: Time(LONG.0 * i), dur: LONG, grade, ..Default::default() }))
    }
    let ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
    Arc::make_mut(&mut Arc::make_mut(p.sequences.get_mut(&a).unwrap()).video[0]).clips = clips;
    let set = |p: &mut Project, ids: &[Id], v: f32| ids.iter().try_for_each(|c| ed::mutate_grade(p, a, *c, |g| g.nodes[0].params.set_f(schemas::node(), "exposure", v).map(drop)));
    // (the same without and with it, in turns)
    let drag = |doc: &Document| {
        doc.gesture_begin("Pull");
        let t = Instant::now();
        (0..40).for_each(|i| doc.gesture(|p| set(p, &ids[..1], i as f32 / 100.0)).unwrap());
        let t = t.elapsed();
        doc.gesture_commit();
        t.as_secs_f64() * 1e3 / 40.0
    };
    let save = |doc: &Document, past: Option<&Past>| {
        doc.edit("Name", "", |p| { p.notes.push('x'); Ok(()) }).unwrap();
        let t = Instant::now();
        doc.save(Some(&dir.join(format!("{}.pounce", past.is_some())))).unwrap();
        let t = t.elapsed().as_secs_f64() * 1e3;
        // (behind it, as everything of it)
        past.inspect(|p| p.catch_up());
        t
    };
    let (bare, doc) = (Arc::new(Document::new(p.clone())), Arc::new(Document::new(p)));
    let past = Past::of(&doc);
    for i in 0..30 {
        bare.edit("Step", "", |p| set(p, &ids, i as f32 / 10.0)).unwrap();
        doc.edit(&format!("Step {}", "x".repeat(i + 1)), "", |p| set(p, &ids, i as f32 / 10.0)).unwrap();
        let t = Instant::now();
        past.catch_up();
        if i % 10 == 9 {
            println!("a step of 2000 photos is written down in {:.0} ms, behind it", t.elapsed().as_secs_f64() * 1e3)
        }
    }
    let mut t: [Vec<f64>; 4] = Default::default();
    for _ in 0..41 {
        t[0].push(drag(&bare));
        t[1].push(drag(&doc));
        t[2].push(save(&bare, None));
        t[3].push(save(&doc, Some(&past)))
    }
    let [a0, a1, b0, b1] = t.map(|mut v| { v.sort_by(f64::total_cmp); v[v.len() / 2] });
    println!("a move of a slider: {a0:.3} ms without, {a1:.3} ms with; saving: {b0:.1} ms without, {b1:.1} ms with");
    let file = pn_commands::versions::home(&doc.snapshot()).join("photos");
    let (n, size) = (std::fs::read_to_string(&file).unwrap().lines().count(), std::fs::metadata(&file).unwrap().len());
    let again = Past::of(&doc);
    let t = Instant::now();
    let (p, c) = (doc.snapshot(), doc.snapshot().sequences[&a].video[0].clips[7].clone());
    while again.rows(&p, &p.sequences[&a], &c).is_none() {
        std::thread::sleep(std::time::Duration::from_millis(2))
    }
    println!("{n} lines, {:.1} MB, read in {:.0} ms; the project has {:.1} MB", size as f64 / 1e6, t.elapsed().as_secs_f64() * 1e3, std::fs::metadata(dir.join("true.pounce")).unwrap().len() as f64 / 1e6);
    std::fs::remove_dir_all(&dir).unwrap()
}
