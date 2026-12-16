//! Document: undo history, direct-manipulation gestures, files.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time { R24.from_frame(n) }
fn doc() -> (Document, Id, Id) {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    g.put(100, 300, 400);
    (Document::new(g.p), g.s, v)
}
fn labels(d: &Document) -> Vec<String> { d.history().into_iter().map(|h| h.label).collect() }
fn nudge(d: &Document, s: Id, v: Id, n: i64) -> Result<Vec<Id>> { d.gesture(|p| move_clips(p, s, &[v], f(n), 0, PlaceMode::Overwrite, false, true)) }

#[test]
fn a_drag_is_one_undo_entry_computed_from_its_start() {
    let (d, s, v) = doc();
    let before = d.snapshot();
    d.gesture_begin("Move");
    assert!(d.gesture_base().is_some_and(|b| Arc::ptr_eq(&b, &before)));
    for n in 1..=40 { nudge(&d, s, v, n).unwrap(); }
    assert_eq!(d.snapshot().seq(s).unwrap().clip(v).unwrap().start, f(40), "not accumulated");
    d.gesture_commit();
    assert_eq!(labels(&d), ["New project", "Move"]);
    let after = d.snapshot();
    assert!(d.undo() && *d.snapshot() == *before && d.redo() && *d.snapshot() == *after && !d.redo());
}
#[test]
fn escape_restores_exactly_and_keeps_the_redo_list() {
    let (d, s, v) = doc();
    d.edit("Split", "", |p| split(p, s, f(50), &[], true)).unwrap();
    d.undo();
    let before = d.snapshot();
    d.gesture_begin("Move");
    for n in [300, 5, 77] { nudge(&d, s, v, n).unwrap(); }
    d.gesture_cancel();
    assert!(Arc::ptr_eq(&d.snapshot(), &before));
    assert_eq!((labels(&d), d.redo_label()), (vec!["New project".into(), "Split".into()], Some("Split".into())));
    assert!(d.redo() && d.snapshot().seq(s).unwrap().video[0].clips.len() == 3);
    // nothing moved at all: no entry, redo list kept
    d.undo();
    d.gesture_begin("Move");
    nudge(&d, s, v, 10).unwrap();
    nudge(&d, s, v, 0).unwrap();
    d.gesture_commit();
    assert_eq!(d.redo_label().as_deref(), Some("Split"));
    assert!(*d.snapshot() == *before && !d.can_undo());
    d.gesture_begin("Move");
    d.gesture_commit();
    d.gesture_cancel();
    assert!(*d.snapshot() == *before);
}
#[test]
fn a_failing_update_keeps_the_last_good_state() {
    let (d, s, v) = doc();
    d.gesture_begin("Move");
    nudge(&d, s, v, 30).unwrap();
    let good = d.snapshot();
    assert!(d.gesture(|p| move_clips(p, s, &[v], f(5), -3, PlaceMode::Overwrite, false, true)).is_err());
    assert!(d.gesture(|p| { p.clip_mut(s, v)?.dur = Time(-1); Ok(()) }).unwrap_err().to_string().contains("no duration"), "an unsound result is refused");
    assert!(Arc::ptr_eq(&d.snapshot(), &good));
    d.gesture_commit();
    assert_eq!(labels(&d), ["New project", "Move"]);
    assert!(nudge(&d, s, v, 1).is_err(), "no gesture is open");
}
#[test]
fn other_edits_and_undo_end_a_drag_without_losing_anything() {
    let (d, s, v) = doc();
    d.gesture_begin("Move");
    nudge(&d, s, v, 300).unwrap();
    d.edit("Marker", "", |p| add_marker(p, s, Marker { t: f(3), ..Default::default() })).unwrap();
    assert!(nudge(&d, s, v, 5).is_err());
    d.gesture_commit();
    assert_eq!(labels(&d), ["New project", "Move", "Marker"]);
    let q = d.snapshot();
    assert!(q.seq(s).unwrap().markers.len() == 1 && q.seq(s).unwrap().clip(v).unwrap().start == f(300));
    d.gesture_begin("Move 2");
    nudge(&d, s, v, 60).unwrap();
    assert!(d.undo() && *d.snapshot() == *q);
    assert!(nudge(&d, s, v, 5).is_err());
    assert!(d.redo() && d.snapshot().seq(s).unwrap().clip(v).unwrap().start == f(360));
    assert!(d.jump_to(0) && d.undo_label().is_none() && d.redo_label().as_deref() == Some("Move"));
}
#[test]
fn history_is_bounded_and_coalesces() {
    let (d, s, v) = doc();
    let set = |x: f32| d.edit("Opacity", "opacity", move |p| set_param(p, s, v, |q| q.set_f(schemas::clip_video(), "opacity", x))).unwrap();
    for i in 0..20 { set(i as f32); }
    assert_eq!(labels(&d), ["New project", "Opacity"]);
    d.end_gesture();
    set(55.0);
    assert_eq!(labels(&d).len(), 3);
    for i in 0..600 {
        d.gesture_begin("Drag");
        nudge(&d, s, v, i % 2 * 7 + 1).unwrap();
        d.gesture_commit();
    }
    // (core-undo: there is no number of steps that is the most)
    for i in 0..2000 {
        d.edit("Opacity", "", |p| set_param(p, s, v, |q| q.set_f(schemas::clip_video(), "opacity", (i % 90) as f32 + 0.5))).unwrap();
    }
    assert_eq!(labels(&d).len(), 3 + 600 + 2000);
    let mut n = 0;
    while d.undo() { n += 1 }
    assert!(n == 2602 && !d.can_undo(), "{n}");
    while d.redo() { n -= 1 }
    assert_eq!(n, 0);
    while d.undo() {}
    assert!(d.edit("Bad", "", |p| { p.name = "x".into(); bail!("no") as Result<()> }).is_err() && d.snapshot().name != "x");
    let rev = d.revision();
    d.edit("Nothing", "", |_| Ok(())).unwrap();
    assert_eq!(d.revision(), rev, "an edit that changes nothing leaves no entry");
}
/// A key that repeats is one step; what somebody else does with the same key at the same moment is theirs.
#[test]
fn steps_of_two_editors_do_not_merge() {
    let (d, s, v) = doc();
    let set = |who: &str, x: f32| pn_model::acting_as(who, || d.edit("Opacity", "opacity", |p| set_param(p, s, v, |q| q.set_f(schemas::clip_video(), "opacity", x)))).unwrap();
    for (who, x) in [("person", 10.0), ("person", 20.0), ("agent:claude", 30.0), ("agent:claude", 40.0), ("person", 50.0)] {
        set(who, x)
    }
    let h = d.history();
    assert_eq!(h.iter().skip(1).map(|e| e.actor.as_str()).collect::<Vec<_>>(), ["person", "agent:claude", "person"]);
    d.undo();
    d.undo();
    assert_eq!(d.snapshot().seq(s).unwrap().clip(v).unwrap().video.float(schemas::clip_video(), "opacity", Time::ZERO), 20.0);
}
/// Moving in the history can be told what it is expected to move from: refused, and nothing is done, when somebody made a step meanwhile.
#[test]
fn moves_are_refused_when_somebody_was_faster() {
    let (d, s, v) = doc();
    let set = |x: f32| d.edit("Opacity", "", |p| set_param(p, s, v, |q| q.set_f(schemas::clip_video(), "opacity", x))).unwrap();
    for x in [10.0, 20.0, 30.0] {
        set(x);
    }
    let seen = d.revision();
    set(40.0);
    let (state, n) = (d.snapshot(), d.history().len());
    for e in [d.jump_if(Some(seen), 0).map(drop), d.step_if(Some(seen), -1).map(drop), d.step_if(Some(seen), 1).map(drop)] {
        assert!(format!("{:#}", e.unwrap_err()).contains("project changed: expected revision"));
    }
    assert!(Arc::ptr_eq(&d.snapshot(), &state) && d.history().len() == n && d.position().0 == 4, "nothing was done");
    // with the right one, and as far as there are steps
    assert_eq!((d.step_if(Some(d.revision()), -3).unwrap(), d.position().0), (3, 1));
    assert_eq!((d.step_if(Some(d.revision()), -9).unwrap(), d.position().0), (1, 0));
    assert_eq!((d.step_if(None, -1).unwrap(), d.step_if(None, 99).unwrap(), d.position().0), (0, 4, 4));
    assert!(d.jump_if(Some(d.revision()), 2).unwrap() && !d.jump_if(None, 2).unwrap() && !d.jump_if(None, 99).unwrap());
    // one move, one announcement
    let told = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let t = told.clone();
    d.listen(move |_, _| _ = t.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    d.step_if(None, 2).unwrap();
    assert_eq!(told.load(std::sync::atomic::Ordering::Relaxed), 1);
    // at the same time: what the other one does is never passed over
    for k in 0..200 {
        let (a, b) = (d.revision(), d.position().0);
        std::thread::scope(|t| {
            t.spawn(|| d.edit("Other", "", |p| Ok(p.name = format!("n{k}"))).unwrap());
            t.spawn(|| _ = d.jump_if(Some(a), b.saturating_sub(1)));
        });
        assert!(d.history()[d.position().0].label == "Other", "the step of the other one is not the current one");
    }
}
#[test]
fn save_and_open() {
    let dir = std::env::temp_dir().join(format!("pounce-model-test-{}", std::process::id()));
    let (d, s, v) = doc();
    d.edit("Speed", "", |p| set_speed(p, s, v, 2.0, true, false, false, true)).unwrap();
    assert!(d.dirty() && d.save(None).is_err());
    let path = dir.join("a.pounce");
    d.save(Some(&path)).unwrap();
    assert!(!d.dirty());
    let one = std::fs::read(&path).unwrap();
    let e = Document::default();
    e.open(&path).unwrap();
    let mut q = Project::clone(&e.snapshot());
    q.media.values_mut().for_each(|m| Arc::make_mut(m).offline = false);
    assert!(q == *d.snapshot());
    e.save(Some(&path)).unwrap();
    assert!(one == std::fs::read(&path).unwrap(), "same bytes");
    d.undo();
    assert!(d.dirty());
    std::fs::remove_dir_all(&dir).unwrap();
}
#[test]
fn history_is_not_limited_by_size() {
    let doc = Document::default();
    let sid = doc
        .edit("timeline", "", |p| {
            let id = new_sequence(p, "T", R24, 1920, 1080, 1, 1)?;
            let ids: Vec<Id> = (0..5000).map(|_| p.new_id()).collect();
            let t = p.seq(id).unwrap().video[0].id;
            let clips = ids.iter().enumerate().map(|(i, id)| Arc::new(Clip { id: *id, kind: ClipKind::Adjustment, start: f(i as i64 * 10), dur: f(10), ..Default::default() }));
            p.track_mut(id, t)?.clips = clips.collect();
            Ok(id)
        })
        .unwrap();
    // every step moves every clip: nothing is shared between snapshots
    for k in 0..200 {
        doc.edit(&format!("ripple {k}"), "", |p| {
            let t = p.seq(sid).unwrap().video[0].id;
            for c in &mut p.track_mut(sid, t)?.clips {
                Arc::make_mut(c).start += f(1);
            }
            Ok(())
        })
        .unwrap();
    }
    let first = doc.state(1).unwrap();
    let last = doc.snapshot();
    let n = doc.history().len();
    assert_eq!(n, 202, "the first state, the timeline, and every step");
    for _ in 2..n {
        assert!(doc.undo());
    }
    assert!(*doc.snapshot() == *first);
    assert!(doc.undo() && !doc.undo() && doc.snapshot().sequences.is_empty());
    while doc.redo() {}
    assert!(*doc.snapshot() == *last);
    // small edits share almost everything and stay
    let doc = Document::default();
    for k in 0..300 {
        doc.edit(&format!("name {k}"), "", |p| {
            p.name = format!("{k}");
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(doc.history().len(), 301);
}

/// Windows of kinds this version does not know come back from a file as they were.
#[test]
fn unknown_windows_are_kept() {
    let raw = serde_json::json!({"id": 7, "type": "hologram", "name": "H", "depth": {"near": 0.5}, "params": {"spin": {"v": 2}}, "points": [[0.1, 0.2]]});
    let w: Window = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!((w.id, w.kind, w.name.as_str()), (7, WindowType::Unknown, "H"));
    assert_eq!(serde_json::to_value(&w).unwrap(), raw);
    // what can be changed without knowing the kind is written
    let v = serde_json::to_value(Window { id: 9, name: String::new(), disabled: true, ..w.clone() }).unwrap();
    assert!(v["id"] == 9 && v.get("name").is_none() && v["disabled"] == true && v["depth"]["near"] == 0.5 && v["type"] == "hologram", "{v}");
    // through a whole project file
    let outline = Outline { of: OutlineOf::Objects, at: Some([0.25, 0.5]), frame: 12, first: 3, last: 40, size: 960, quad: None, ..Default::default() };
    let mut p = Project::default();
    let ids: Vec<Id> = (0..4).map(|_| p.new_id()).collect();
    let g = Grade { nodes: vec![Node { id: ids[0], windows: vec![Window { id: ids[1], ..w }, Window { id: ids[2], kind: WindowType::Matte, outline: Some(outline.clone()), ..Default::default() }], ..Default::default() }], output: ids[0], ..Default::default() };
    let clip = Clip { id: ids[3], kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND, grade: Some(std::sync::Arc::new(g)), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![std::sync::Arc::new(clip)], ..Default::default() };
    p.add_sequence(Sequence { video: vec![std::sync::Arc::new(t)], ..Default::default() });
    let bytes = pn_model::serialize::project_bytes(&p, None).unwrap();
    let q = pn_model::serialize::project_from_str(&bytes, None).unwrap();
    assert_eq!(pn_model::serialize::project_bytes(&q, None).unwrap(), bytes);
    let n = q.sequences.values().next().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes[0].windows.clone();
    assert!(n[0].kind == WindowType::Unknown && n[0].raw.is_some() && n[1].kind == WindowType::Matte && n[1].outline == Some(outline));
    assert!(pn_model::validate::validate(&q).is_empty());
}

/// Stabilisation is in the project; a file from before that held the path of a cache file there still opens.
#[test]
fn stabilisation_is_saved_with_the_clip() {
    let set = Stabilize { first: 10, last: 99, measured: StabModel::Perspective, readout: StabReadout::Ms(12.5), smooth: 0.5, lock: true, max_zoom: 1.3, adaptive: true, rolling_shutter: false, ..Default::default() };
    let c = Clip { id: 1, stabilization: Some(Box::new(set.clone())), ..Default::default() };
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(serde_json::from_value::<Clip>(v.clone()).unwrap().stabilization, Some(Box::new(set)));
    assert!(serde_json::to_value(Clip::default()).unwrap().get("stabilization").is_none());
    let mut old = v;
    for x in [serde_json::json!("/cache/stabilize/1.pnstab"), serde_json::json!(""), serde_json::Value::Null] {
        old["stabilization"] = x;
        assert_eq!(serde_json::from_value::<Clip>(old.clone()).unwrap().stabilization, None);
    }
}
/// V-6: an edit that is meant for the project that was open then is refused in any other, also in the same file opened again; a Save As is the same.
#[test]
fn an_edit_is_for_the_project_it_was_meant_for() {
    let dir = std::env::temp_dir().join(format!("pn-meant-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = Document::new(Project { name: "film".into(), ..Default::default() });
    let (then, p) = doc.here();
    assert!(then == doc.opened() && p.name == "film");
    let note = |opened: Option<u64>| doc.edit_in(opened, None, "note", "", |p| { p.notes = format!("{}x", p.notes).into(); Ok(()) });
    note(Some(then)).unwrap();
    doc.save(Some(&dir.join("film.pounce"))).unwrap();
    doc.save(Some(&dir.join("other.pounce"))).unwrap();
    note(Some(then)).unwrap();
    doc.undo();
    note(Some(then)).unwrap();
    doc.save(None).unwrap();
    assert!(doc.snapshot_in(Some(then)).is_ok());
    // the same file again
    doc.switch(Ready::read(&dir.join("other.pounce")).unwrap());
    let (before, steps) = (doc.snapshot(), doc.history().len());
    let e = note(Some(then)).unwrap_err();
    let which = format!("'film' in {}", dir.join("other.pounce").display());
    assert!(e.downcast_ref::<pn_model::doc::Elsewhere>().is_some_and(|x| x.now == which), "{e:#}");
    assert!(*doc.snapshot() == *before && doc.history().len() == steps && doc.snapshot_in(Some(then)).is_err());
    // whichever is open
    note(None).unwrap();
    note(Some(doc.opened())).unwrap();
    assert!(doc.opened() > then && doc.snapshot_in(None).is_ok());
    let _ = std::fs::remove_dir_all(dir);
}
/// The number of a project and the project are of one moment, whoever opens another one just then.
#[test]
fn here_is_one_moment() {
    let doc = std::sync::Arc::new(Document::new(Project { name: "1".into(), ..Default::default() }));
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (doc, stop) = (doc.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) || n < 100 {
                    let (opened, p) = doc.here();
                    assert_eq!(p.name, opened.to_string());
                    if let Ok(p) = doc.snapshot_in(Some(opened)) {
                        assert_eq!(p.name, opened.to_string());
                    }
                    n += 1;
                }
                n
            })
        })
        .collect();
    for i in 2..6000u64 {
        doc.reset(Project { name: i.to_string().into(), ..Default::default() });
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for r in readers {
        assert!(r.join().unwrap() >= 100);
    }
}
