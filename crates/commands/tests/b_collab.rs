//! Several projects open at the same time and what is taken from one to another; back to what is saved; projects that are only looked at; files that went their own
//! ways and come together.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn picture(f: &Path, c: [f32; 3]) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let i = pn_media::Image { w: 64, h: 36, px: vec![[c[0], c[1], c[2], 1.0]; 64 * 36], color_space: "srgb".into() };
    pn_media::save_image(f, &i, pn_media::ImageFormat::Png8, 1.0).unwrap()
}
const RED: [f32; 3] = [0.8, 0.1, 0.1];
const BLUE: [f32; 3] = [0.1, 0.1, 0.8];
const GREY: [f32; 3] = [0.5, 0.5, 0.5];
fn import(k: &Kit, name: &str, c: [f32; 3]) -> String {
    let f = k.dir.join(name);
    picture(&f, c);
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn project(k: &Kit, name: &str) -> PathBuf {
    let f = k.dir.join(format!("{name}.pounce"));
    k.ok("project", json!({"op": "new", "name": name, "rate": "25", "size": [64, 36], "path": f}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 2, "audio_tracks": 1}));
    f
}
fn put(k: &Kit, m: &str, at: i64, n: i64) -> String {
    k.ok("place", json!({"source": {"media": m, "duration": format!("{n}f")}, "mode": "overwrite", "at": format!("{at}f"), "track": "V1"}))["video"][0].as_str().unwrap().to_string()
}
fn seq(k: &Kit) -> SequenceRef {
    k.p().active().unwrap().clone()
}
fn seen(k: &Kit, s: &SequenceRef, f: i64) -> [i32; 3] {
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(s, s.rate.from_frame(f), &RenderOpts::new(64, 36))).unwrap();
    let p = i.px[(i.w * (i.h / 2) + i.w / 2) as usize];
    [0, 1, 2].map(|c| (p[c] * 255.0).round() as i32)
}
fn lock_of(f: &Path) -> PathBuf {
    let d = f.parent().unwrap();
    let mut v: Vec<PathBuf> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".lock") && p.to_string_lossy().contains(&*f.file_name().unwrap().to_string_lossy())).collect();
    v.pop().unwrap_or_else(|| d.join("none.lock"))
}
fn state(k: &Kit) -> String {
    let i = k.app.engine.doc.position().0;
    k.ok("history", json!({"op": "list", "state": true, "limit": 1000}))["entries"][i]["state"].as_str().unwrap().to_string()
}
fn ids(o: &Value) -> Vec<String> {
    o["projects"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_string()).collect()
}
// ------------------------------------------------------------------ core-multi-project
#[test]
fn several_projects_are_open_and_each_is_as_it_was_left() {
    let k = empty("collab-several");
    let one = project(&k, "One");
    let red = import(&k, "red.png", RED);
    put(&k, &red, 0, 25);
    k.ok("project", json!({"op": "save"}));
    let c = put(&k, &red, 50, 25);
    k.ok("param_set", json!({"target": c, "values": {"opacity": 40}}));
    let (before, here) = (state(&k), k.p());
    // beside it
    let two = k.dir.join("Two.pounce");
    let o = k.ok("project", json!({"op": "new", "name": "Two", "path": two, "beside": true}));
    assert!(o["previous_autosaved_to"].is_null(), "{o}");
    let l = k.ok("project", json!({"op": "opened"}));
    let v = l["projects"].as_array().unwrap();
    assert_eq!((v.len(), &v[0]["name"], &v[0]["active"], &v[1]["name"], &v[1]["unsaved"]), (2, &json!("Two"), &json!(true), &json!("One"), &json!(true)), "{l}");
    k.ok("timeline", json!({"op": "create", "name": "Other", "rate": "25", "size": [64, 36]}));
    let blue = import(&k, "blue.png", BLUE);
    put(&k, &blue, 0, 25);
    let two_state = state(&k);
    // both files are held by this session
    assert!(lock_of(&one).exists() && lock_of(&two).exists(), "both are open here");
    // nothing is read for it: it is there also when its file is not
    let away = k.dir.join("away.pounce");
    std::fs::rename(&one, &away).unwrap();
    let o = k.ok("project", json!({"op": "activate", "id": "One"}));
    std::fs::rename(&away, &one).unwrap();
    assert_eq!((&o["name"], ids(&o).len()), (&json!("One"), 2), "{o}");
    assert_eq!(state(&k), before);
    assert!(k.p().sequences.iter().all(|(i, s)| here.sequences.get(i).is_some_and(|x| Arc::ptr_eq(x, s))), "it was in memory all the time");
    assert!(k.app.engine.doc.dirty());
    // every one has its own history
    k.ok("history", json!({"op": "undo", "count": 2}));
    assert!(!k.app.engine.doc.dirty(), "as it was saved");
    k.ok("project", json!({"op": "activate", "id": two}));
    assert_eq!(state(&k), two_state, "the other one was not undone");
    k.ok("project", json!({"op": "activate", "id": ids(&k.ok("project", json!({"op": "opened"})))[1]}));
    k.ok("history", json!({"op": "redo", "count": 2}));
    assert_eq!(state(&k), before);
    // one that is open is not opened twice, and not written over
    k.ok("project", json!({"op": "activate", "id": "Two"}));
    let o = k.ok("project", json!({"op": "open", "path": one}));
    assert!(state(&k) == before && o["note"].as_str().unwrap().contains("was open here"), "{o}");
    let e = k.no("project", json!({"op": "save_as", "path": two, "overwrite": true}));
    assert!(e.contains("is open here as well") || e.contains("another project"), "{e}");
    let e = k.no("project", json!({"op": "open", "path": two, "discard": true}));
    assert!(e.contains("nothing is discarded"), "{e}");
    // a wrong name
    for x in ["Three", "project:99", "/nowhere/x.pounce"] {
        assert!(k.no("project", json!({"op": "activate", "id": x})).contains("Open: project:"), "{x}");
    }
    assert_eq!(k.ok("project", json!({"op": "activate", "id": one}))["note"], "this project was worked in already");
}
/// At once, however large they are: nothing is read, and nothing is written that was kept before.
#[test]
fn a_large_project_is_there_at_once() {
    let k = empty("collab-large");
    project(&k, "One");
    let red = import(&k, "red.png", RED);
    let big = |k: &Kit| {
        let id: Id = red.rsplit(':').next().unwrap().parse().unwrap();
        k.app.engine.doc.edit("big", "", |p| {
            let s = p.active_sequence;
            let first = p.seq(s).unwrap().video[0].clone();
            let mut l = vec![];
            for i in 0..8000i64 {
                let c = Clip { id: p.new_id(), name: format!("c{i}"), media: id, start: FrameRate::new(25, 1).from_frame(i * 25), dur: Time::SECOND, ..Default::default() };
                l.push(Arc::new(c));
            }
            let t = p.seq_mut(s)?.track_mut(first.id).unwrap();
            t.clips = l;
            Ok(())
        }).unwrap();
    };
    big(&k);
    k.ok("project", json!({"op": "save"}));
    let c = format!("clip:{}", seq(&k).video[0].clips[0].id);
    k.ok("project", json!({"op": "new", "name": "Two", "path": k.dir.join("Two.pounce"), "beside": true}));
    let mut t = vec![];
    for i in 0..6 {
        k.ok("project", json!({"op": "activate", "id": if i % 2 == 0 { "One" } else { "Two" }}));
        // (edited: kept by the one who keeps it, as in a session)
        if i == 2 {
            k.ok("param_set", json!({"target": c, "values": {"opacity": 40}}));
            k.ok("project", json!({"op": "autosave"}));
        }
        let t0 = std::time::Instant::now();
        k.app.engine.doc.open_projects();
        assert!(k.app.engine.doc.is_kept() || !k.app.engine.doc.dirty());
        let id = k.app.engine.doc.open_projects()[1].id;
        k.ok("project", json!({"op": "activate", "id": format!("project:{id}")}));
        t.push(t0.elapsed().as_secs_f64() * 1e3);
        k.ok("project", json!({"op": "activate", "id": if i % 2 == 0 { "One" } else { "Two" }}));
    }
    t.sort_by(f64::total_cmp);
    eprintln!("8000 clips: activated in {:.2} ms (median), {:.2} at most", t[t.len() / 2], t[t.len() - 1]);
    assert!(t[0] < 100.0, "{t:?}");
}
/// A call that began in one project is not done in another one; who comes back finds their own.
#[test]
fn calls_belong_to_the_project_that_they_were_made_for() {
    let k = empty("collab-bound");
    project(&k, "One");
    let here = k.app.here();
    k.ok("project", json!({"op": "new", "name": "Two", "path": k.dir.join("Two.pounce"), "beside": true}));
    let e = k.app.for_project(&here, || k.run("timeline", json!({"op": "create", "name": "late"}))).unwrap_err();
    assert!(format!("{e:#}").contains("not applied"), "{e:#}");
    assert!(k.p().sequences.is_empty());
    k.ok("project", json!({"op": "activate", "id": "One"}));
    k.app.for_project(&here, || k.run("timeline", json!({"op": "create", "name": "late"}))).unwrap();
    assert!(here.is(&k.app.engine.doc) && k.p().sequences.values().any(|s| s.name == "late"));
}
#[test]
fn a_project_that_is_closed_is_let_go_of() {
    let k = empty("collab-closed");
    let one = project(&k, "One");
    let red = import(&k, "red.png", RED);
    put(&k, &red, 0, 25);
    k.ok("project", json!({"op": "save"}));
    let two = k.dir.join("Two.pounce");
    k.ok("project", json!({"op": "new", "name": "Two", "path": two, "beside": true}));
    k.ok("timeline", json!({"op": "create", "name": "B", "rate": "25", "size": [64, 36]}));
    for i in 0..20 {
        put(&k, &import(&k, &format!("b{i}.png"), BLUE), i * 25, 25);
    }
    k.ok("project", json!({"op": "save"}));
    seen(&k, &seq(&k), 5);
    let states: Vec<_> = (0..k.app.engine.doc.history().len()).filter_map(|i| k.app.engine.doc.state(i)).map(|p| Arc::downgrade(&p)).collect();
    let id = ids(&k.ok("project", json!({"op": "opened"})))[0].clone();
    k.ok("project", json!({"op": "activate", "id": "One"}));
    assert!(states.iter().filter(|w| w.upgrade().is_some()).count() > 10, "it is in memory");
    let o = k.ok("project", json!({"op": "close", "id": id}));
    assert!(ids(&o).len() == 1 && o["closed"]["name"] == "Two" && o["previous_autosaved_to"].is_null(), "{o}");
    assert!(!lock_of(&two).exists() && lock_of(&one).exists(), "nobody has it open any more");
    seen(&k, &seq(&k), 5);
    // (whoever still looks at it ends soon)
    let left = || states.iter().filter(|w| w.upgrade().is_some()).count();
    let t0 = std::time::Instant::now();
    while left() > 0 && t0.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(50))
    }
    assert_eq!(left(), 0, "of {} states", states.len());
    // one that has work: kept, and said where
    k.ok("project", json!({"op": "open", "path": two, "beside": true}));
    k.ok("project_settings", json!({"op": "set", "values": {"notes": "unsaved"}}));
    let o = k.ok("project", json!({"op": "close"}));
    let f = PathBuf::from(o["previous_autosaved_to"].as_str().unwrap_or_else(|| panic!("{o}")));
    assert_eq!((serialize::load_project(&f).unwrap().notes.as_str(), &o["name"], &o["path"]), ("unsaved", &json!("One"), &json!(one)));
    // thrown away: not here
    k.ok("project", json!({"op": "open", "path": two, "beside": true}));
    k.ok("project_settings", json!({"op": "set", "values": {"notes": "thrown away"}}));
    let o = k.ok("project", json!({"op": "close", "discard": true}));
    assert!(o["previous_autosaved_to"].is_null() && o["discarded_to"].is_string(), "{o}");
    // the last one: an empty project
    let o = k.ok("project", json!({"op": "close"}));
    assert!(o["path"] == "" && k.p().sequences.is_empty(), "{o}");
}
/// Timelines and media go from one to another: the same times, the same pictures, what is shared once.
#[test]
fn pasted_into_another_project_it_is_the_same() {
    let k = empty("collab-paste");
    project(&k, "One");
    let (red, grey) = (import(&k, "red.png", RED), import(&k, "grey.png", GREY));
    let c = put(&k, &red, 0, 30);
    put(&k, &grey, 40, 25);
    k.ok("grade", json!({"op": "get", "clips": [c]}));
    let x = k.ok("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
    let _ = x;
    let n = seq(&k).video[0].clips[0].grade.as_ref().unwrap().nodes[0].id;
    k.ok("param_set", json!({"target": format!("node:{}/{n}", seq(&k).video[0].clips[0].id), "values": {"gain": [0.5, 0.7, 1.4, 1.0]}}));
    k.ok("param_set", json!({"target": c, "values": {"opacity": {"keys": [{"t": 0, "v": 100}, {"t": 1, "v": 30}]}}}));
    // a compound clip with a graded one inside, and a group of grades
    let d = put(&k, &red, 80, 25);
    k.ok("grade_group", json!({"op": "add", "clips": [d], "name": "Night"}));
    let d = put(&k, &grey, 110, 25);
    k.ok("compound", json!({"op": "create", "clips": [d], "name": "Inner"}));
    let (from, name, p_from) = (seq(&k), "Cut", k.p());
    let want: Vec<[i32; 3]> = [5, 20, 45, 85, 115].map(|f| seen(&k, &from, f)).to_vec();
    k.ok("media_set", json!({"op": "bin_create", "name": "Day 1"}));
    let bin = k.p().bins.iter().find(|b| b.name == "Day 1").unwrap().id;
    k.ok("media_set", json!({"op": "bin_move", "ids": [grey], "bin": format!("bin:{bin}")}));
    let o = k.ok("project", json!({"op": "copy", "ids": [format!("timeline:{}", from.id), format!("bin:{bin}")]}));
    assert_eq!((&o["with_what_it_needs"]["media"], &o["with_what_it_needs"]["timelines"]), (&json!(2), &json!(2)), "{o}");
    k.ok("project", json!({"op": "new", "name": "Two", "path": k.dir.join("Two.pounce"), "beside": true}));
    // (one of them is here already, under another number)
    let other = import(&k, "x.png", BLUE);
    k.ok("media_import", json!({"paths": [k.dir.join("red.png")]}));
    let media = k.p().media.len();
    let o = k.ok("project", json!({"op": "paste"}));
    assert_eq!((o["media_shared"].as_u64(), k.p().media.len()), (Some(1), media + 1), "{o}");
    assert!(k.p().bins.iter().any(|b| b.name == "Day 1" && b.parent == 0));
    let to = k.p().sequences.values().find(|s| s.name == name).unwrap().clone();
    let place = |s: &Sequence| -> Vec<(String, i64, i64, i64)> { s.tracks().flat_map(|t| t.clips.iter().map(|c| (s.track_label(t.id), c.start.0, c.dur.0, c.src_in.0)).collect::<Vec<_>>()).collect() };
    assert_eq!(place(&to), place(&from));
    // (in the numbers that their media have here)
    let (x, others) = edit::in_these_numbers(&k.p(), &p_from, &from, false);
    assert_eq!(others.len(), 2, "the compound clip and the group, which are other things here: {others:?}");
    let d = edit::compare(&x, &to);
    let odd: Vec<_> = d.changes.iter().filter(|c| !c.source).collect();
    assert!(d.changes.len() <= 4 && odd.len() <= 4, "{odd:?}");
    for (f, w) in [5, 20, 45, 85, 115].into_iter().zip(&want) {
        assert_eq!(seen(&k, &to, f), *w, "frame {f}");
    }
    assert!(validate::validate(&k.p()).is_empty());
    assert_eq!(k.p().groups.iter().filter(|g| g.name == "Night").count(), 1);
    k.ok("history", json!({"op": "undo"}));
    assert!(!k.p().sequences.values().any(|s| s.name == name), "one step");
    // clips of a timeline
    k.ok("project", json!({"op": "activate", "id": "One"}));
    let c = format!("clip:{}", seq(&k).video[0].clips[0].id);
    k.ok("edit", json!({"op": "copy", "clips": [c]}));
    k.ok("project", json!({"op": "activate", "id": "Two"}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    k.ok("edit", json!({"op": "paste", "at": "10f"}));
    assert_eq!((seen(&k, &seq(&k), 15), seen(&k, &seq(&k), 30)), (want[0], want[1]));
    let _ = other;
    // nothing of a pool
    let e = k.no("project", json!({"op": "paste"}));
    assert!(e.contains("nothing of a pool"), "{e}");
    for x in ["media:999", "timeline:0", "clip:1", "x"] {
        k.no("project", json!({"op": "copy", "ids": [x]}));
    }
}
/// Mattes that are attached to a medium come along with it, and are those of what it is there.
#[test]
fn mattes_come_along() {
    let k = empty("collab-mattes");
    project(&k, "One");
    let (red, grey) = (import(&k, "red.png", RED), import(&k, "grey.png", GREY));
    k.ok("media_set", json!({"op": "set", "ids": [red], "values": {"mattes": [grey]}}));
    let o = k.ok("project", json!({"op": "copy", "ids": [red]}));
    assert_eq!(o["with_what_it_needs"]["media"], json!(2), "{o}");
    k.ok("project", json!({"op": "new", "name": "Two", "path": k.dir.join("Two.pounce"), "beside": true}));
    (0..3).for_each(|i| drop(import(&k, &format!("x{i}.png"), [0.1 * i as f32, 0.9, 0.2])));
    k.ok("project", json!({"op": "paste"}));
    let p = k.p();
    let of = |n: &str| p.media.values().find(|m| m.name == n).unwrap();
    assert_eq!(of("red.png").mattes.iter().map(|a| a.media).collect::<Vec<_>>(), [of("grey.png").id]);
}
/// A backup of a timeline shows what it showed, also when its numbers were given to other things since.
#[test]
fn a_backup_of_a_timeline_shows_what_it_showed() {
    let k = empty("collab-backup");
    project(&k, "One");
    k.ok("project", json!({"op": "save"}));
    let film = k.p().path.clone();
    let before = std::fs::read(&film).unwrap();
    let red = import(&k, "red.png", RED);
    put(&k, &red, 0, 25);
    let want = seen(&k, &seq(&k), 5);
    let b = k.ok("timeline_backup", json!({"op": "keep"}));
    let f = b["kept"].as_str().unwrap().to_string();
    k.ok("project", json!({"op": "save"}));
    // somebody puts an older copy of the file in its place, and goes on from there
    k.ok("project", json!({"op": "new", "name": "None"}));
    std::fs::write(&film, before).unwrap();
    k.ok("project", json!({"op": "open", "path": film}));
    let blue = import(&k, "blue.png", BLUE);
    put(&k, &blue, 0, 25);
    assert_eq!(blue, red, "its number is given a second time");
    let o = k.ok("timeline_backup", json!({"op": "restore", "path": f}));
    let id: Id = o["timeline"].as_str().unwrap().rsplit(':').next().unwrap().parse().unwrap();
    assert_eq!(seen(&k, &k.p().sequences[&id].clone(), 5), want, "red, and not what has its number now");
    assert!(seen(&k, &seq(&k), 5)[2] > 100 && validate::validate(&k.p()).is_empty());
}
// ------------------------------------------------------------------ edit-stacked
/// A timeline as the source: the clips between its marks, with their grades, effects and levels; as ever where it is placed as one clip.
#[test]
fn clips_of_another_timeline_keep_their_grades() {
    let k = empty("collab-stacked");
    project(&k, "One");
    let red = import(&k, "red.png", RED);
    let (a, b) = (put(&k, &red, 0, 25), put(&k, &red, 25, 25));
    for (c, g) in [(&a, 0.5), (&b, 1.5)] {
        k.ok("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
        let id: Id = c.rsplit(':').next().unwrap().parse().unwrap();
        let n = seq(&k).clip(id).unwrap().grade.as_ref().unwrap().nodes[0].id;
        k.ok("param_set", json!({"target": format!("node:{id}/{n}"), "values": {"gain": [g, g, g, 1.0]}}));
    }
    k.ok("fx", json!({"op": "add", "target": b, "type": "invert"}));
    let from = seq(&k);
    k.ok("timeline", json!({"op": "set_range", "in": "15f", "out": "40f"}));
    let want: Vec<[i32; 3]> = [16, 30].map(|f| seen(&k, &from, f)).to_vec();
    k.ok("timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [64, 36], "video_tracks": 1, "audio_tracks": 1}));
    let t = format!("timeline:{}", from.id);
    let o = k.ok("place", json!({"source": t, "mode": "append"}));
    let s = seq(&k);
    let l: Vec<(i64, i64)> = s.video[0].clips.iter().map(|c| (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.dur))).collect();
    assert_eq!(l, [(0, 10), (10, 15)], "{o}");
    assert_eq!([seen(&k, &s, 1), seen(&k, &s, 15)].to_vec(), want);
    let g = |c: &Clip| c.grade.as_ref().unwrap().nodes[0].params.clone();
    for (x, y) in s.video[0].clips.iter().zip(&from.video[0].clips) {
        assert_eq!((g(x), x.fx.len(), x.media), (g(y), y.fx.len(), y.media));
        assert_ne!(x.id, y.id);
    }
    assert_eq!(k.p().sequences[&from.id].video, from.video, "the source is as it was");
    k.ok("history", json!({"op": "undo"}));
    assert!(seq(&k).video[0].clips.is_empty(), "one step");
    k.ok("place", json!({"source": {"kind": "compound", "timeline": t}, "mode": "append"}));
    assert_eq!((seq(&k).video[0].clips.len(), seq(&k).video[0].clips[0].kind), (1, ClipKind::Compound));
    assert!(k.no("place", json!({"source": format!("timeline:{}", seq(&k).id), "mode": "append"})).len() > 5);
}
// ------------------------------------------------------------------ core-revert-readonly
#[test]
fn back_to_what_is_saved() {
    let k = empty("collab-revert");
    let e = { k.ok("project", json!({"op": "new", "name": "None"})); k.no("project", json!({"op": "revert"})) };
    assert!(e.contains("never saved"), "{e}");
    let f = project(&k, "One");
    let red = import(&k, "red.png", RED);
    put(&k, &red, 0, 25);
    k.ok("project", json!({"op": "save"}));
    let (saved, bytes) = (state(&k), std::fs::read(&f).unwrap());
    for i in 1..4 {
        put(&k, &red, i * 30, 25);
    }
    let edited = state(&k);
    let dry = k.ok("project", json!({"op": "revert", "dry_run": true}));
    assert!(dry["unsaved"] == true && state(&k) == edited, "{dry}");
    let o = k.ok("project", json!({"op": "revert"}));
    assert_eq!((&o["state"], &o["unsaved"]), (&json!(saved), &json!(false)), "{o}");
    assert!(!k.app.engine.doc.dirty() && state(&k) == saved && std::fs::read(&f).unwrap() == bytes);
    // not for good
    k.ok("history", json!({"op": "redo", "count": 3}));
    assert_eq!(state(&k), edited);
    // forward, when more was taken back than was saved
    k.ok("project", json!({"op": "revert"}));
    k.ok("history", json!({"op": "undo"}));
    assert_ne!(state(&k), saved);
    k.ok("project", json!({"op": "revert"}));
    assert_eq!(state(&k), saved);
    // an edit from there, and back
    put(&k, &red, 100, 25);
    assert_eq!(k.ok("project", json!({"op": "revert"}))["state"], saved.as_str());
    // what another program wrote is what is saved
    put(&k, &red, 200, 25);
    let mut v: Value = serde_json::from_slice(&bytes).unwrap();
    v["notes"] = json!("from elsewhere");
    std::fs::write(&f, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let o = k.ok("project", json!({"op": "revert"}));
    assert!(k.p().notes == "from elsewhere" && o["previous_autosaved_to"].is_string() && !k.app.engine.doc.dirty(), "{o}");
    // an older state in its place: the file is as it was
    let versions = k.ok("project", json!({"op": "versions"}));
    if let Some(id) = versions["versions"].as_array().and_then(|v| v.last()).and_then(|v| v["id"].as_str()) {
        k.ok("project", json!({"op": "open", "path": f, "version": id}));
        k.ok("project", json!({"op": "revert"}));
        assert!(k.p().notes == "from elsewhere" && !k.app.engine.doc.dirty());
    }
}
#[test]
fn what_is_only_looked_at_stays_as_it_is() {
    let k = empty("collab-readonly");
    let f = project(&k, "One");
    let red = import(&k, "red.png", RED);
    let c = put(&k, &red, 0, 25);
    k.ok("timeline", json!({"op": "create", "name": "Second", "rate": "25", "size": [64, 36]}));
    let second = seq(&k).id;
    let first = k.p().sequences.keys().next().copied().unwrap();
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{first}")}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "new", "name": "None"}));
    let bytes = std::fs::read(&f).unwrap();
    let o = k.ok("project", json!({"op": "open", "path": f, "readonly": true}));
    assert!(o["read_only"] == true && o["note"].as_str().unwrap().contains("edits are refused"), "{o}");
    assert!(!lock_of(&f).exists(), "it stays for others to open");
    let was = k.p();
    let calls = [
        ("param_set", json!({"target": c, "values": {"opacity": 10}})),
        ("edit", json!({"op": "delete", "clips": [c]})),
        ("timeline", json!({"op": "rename", "name": "x"})),
        ("media_set", json!({"op": "bin_create", "name": "x"})),
        ("project_settings", json!({"op": "set", "values": {"notes": "x"}})),
        ("snapshot", json!({"op": "add", "name": "x"})),
        ("batch", json!({"ops": [{"tool": "param_set", "args": {"target": c, "values": {"opacity": 10}}}]})),
    ];
    for (tool, a) in calls {
        let e = k.no(tool, a);
        assert!(e.contains("read-only") && e.contains("save_as"), "{tool}: {e}");
    }
    k.app.engine.doc.gesture_begin("drag");
    assert!(k.app.engine.doc.gesture(|p| { p.notes = "x".into(); Ok(()) }).is_err());
    k.app.engine.doc.gesture_cancel();
    for op in ["save", "revert"] {
        let e = k.no("project", json!({"op": op}));
        assert!(e.contains("read-only"), "{op}: {e}");
    }
    let e = k.no("project", json!({"op": "save_as", "path": f, "overwrite": true}));
    assert!(e.contains("read-only"), "{e}");
    assert!(*k.p() == *was && std::fs::read(&f).unwrap() == bytes && !k.app.engine.doc.dirty());
    assert_eq!(k.ok("project_get", json!({}))["project"]["read_only"], true);
    // looked at: frames, another timeline to see, which is no change
    seen(&k, &seq(&k), 5);
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{second}")}));
    assert!(seq(&k).id == second && !k.app.engine.doc.dirty() && k.app.engine.doc.history().len() == 1);
    k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{first}")}));
    assert_eq!(*k.p(), *was);
    // a copy can be changed
    let g = k.dir.join("Mine.pounce");
    k.ok("project", json!({"op": "save_as", "path": g}));
    k.ok("param_set", json!({"target": c, "values": {"opacity": 10}}));
    k.ok("project", json!({"op": "save"}));
    assert!(std::fs::read(&f).unwrap() == bytes && lock_of(&g).exists());
    assert!(k.ok("project_get", json!({}))["project"]["read_only"].is_null());
    // beside another one, and back
    k.ok("project", json!({"op": "open", "path": f, "readonly": true, "beside": true}));
    assert_eq!(k.ok("project", json!({"op": "opened"}))["projects"][0]["read_only"], true);
    k.no("param_set", json!({"target": c, "values": {"opacity": 10}}));
    k.ok("project", json!({"op": "activate", "id": g}));
    k.ok("param_set", json!({"target": c, "values": {"opacity": 20}}));
}
#[test]
fn locked_with_a_key() {
    pn_model::sealed::keep_keys_here();
    let k = empty("collab-sealed");
    let f = project(&k, "Secret film");
    let red = import(&k, "red.png", RED);
    put(&k, &red, 0, 25);
    k.ok("project", json!({"op": "save"}));
    let plain = std::fs::read_to_string(&f).unwrap();
    assert!(plain.contains("red.png"));
    let was = state(&k);
    let person = Ctx { actor: "person", ..Ctx::none() };
    let dry = k.ok("project", json!({"op": "seal", "dry_run": true}));
    assert!(dry["would_be"] == true && std::fs::read_to_string(&f).unwrap() == plain, "{dry}");
    let o = k.run_as(&person, "project", json!({"op": "seal"})).unwrap();
    let code = o["recovery"].as_str().unwrap().to_string();
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(!text.contains("red.png") && !text.contains("Secret") && o["locked_too"].as_u64() >= Some(1) && o["plain_states"].is_null(), "{o}");
    assert!(state(&k) == was && !k.app.engine.doc.dirty());
    // an agent is not told the code
    assert!(k.ok("project", json!({"op": "seal"}))["recovery"].is_null());
    // worked on: its states and its unsaved work are sealed too, undo is as ever
    put(&k, &red, 50, 25);
    let a = k.ok("project", json!({"op": "autosave"}));
    assert!(!std::fs::read_to_string(a["autosaved"].as_str().unwrap()).unwrap().contains("red.png"));
    k.ok("project", json!({"op": "save"}));
    put(&k, &red, 100, 25);
    k.ok("project", json!({"op": "save"}));
    let v = k.ok("project", json!({"op": "versions"}));
    let newest = v["versions"][0]["path"].as_str().unwrap();
    assert!(!std::fs::read_to_string(newest).unwrap().contains("red.png"), "{v}");
    k.ok("history", json!({"op": "undo"}));
    let edited = state(&k);
    k.ok("project", json!({"op": "save"}));
    // opened again
    k.ok("project", json!({"op": "new", "name": "x"}));
    k.ok("project", json!({"op": "open", "path": f}));
    assert_eq!(state(&k), edited);
    k.ok("project", json!({"op": "open", "path": f, "version": v["versions"][0]["id"]}));
    // a copy is sealed as well
    k.ok("project", json!({"op": "open", "path": f, "discard": true}));
    k.ok("project", json!({"op": "save_copy", "path": k.dir.join("copy.pounce")}));
    assert!(pn_model::sealed::is(&k.dir.join("copy.pounce")));
    // on another Mac
    k.ok("project", json!({"op": "new", "name": "y"}));
    pn_model::sealed::forget_keys();
    let e = k.no("project", json!({"op": "open", "path": f}));
    assert!(e.contains("locked") && e.contains("recovery"), "{e}");
    assert!(k.no("project", json!({"op": "open", "path": f, "recovery": "wrong"})).contains("no recovery code"));
    let bytes = std::fs::read(&f).unwrap();
    k.ok("project", json!({"op": "open", "path": f, "recovery": code}));
    assert!(state(&k) == edited && std::fs::read(&f).unwrap() == bytes);
    // as ever again
    // (taken off by the person: an agent needs the right, b_mend15 who_takes_the_lock_off)
    assert_eq!(k.run_as(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "seal", "on": false})).unwrap()["sealed"], false);
    assert!(std::fs::read_to_string(&f).unwrap().contains("red.png"));
    assert_eq!(k.ok("project", json!({"op": "seal", "on": false}))["note"], "it was not locked");
}
// ------------------------------------------------------------------ collab-merge
#[test]
fn files_that_went_their_ways_come_together() {
    let k = empty("collab-merge");
    let f = project(&k, "One");
    let red = import(&k, "red.png", RED);
    let (c, d) = (put(&k, &red, 0, 25), put(&k, &red, 50, 25));
    k.ok("project", json!({"op": "save"}));
    let (base, b) = (k.dir.join("base.pounce"), k.dir.join("b.pounce"));
    std::fs::copy(&f, &base).unwrap();
    std::fs::copy(&f, &b).unwrap();
    // there
    k.ok("project", json!({"op": "open", "path": b}));
    let blue = import(&k, "blue.png", BLUE);
    put(&k, &blue, 100, 25);
    k.ok("param_set", json!({"target": c, "values": {"opacity": 20, "rotation": 5}}));
    k.ok("edit", json!({"op": "rename", "clips": [d], "name": "theirs"}));
    k.ok("snapshot", json!({"op": "add", "name": "there"}));
    k.ok("project", json!({"op": "save"}));
    // here
    k.ok("project", json!({"op": "open", "path": f}));
    let grey = import(&k, "grey.png", GREY);
    put(&k, &grey, 200, 25);
    k.ok("param_set", json!({"target": c, "values": {"opacity": 70}}));
    k.ok("snapshot", json!({"op": "add", "name": "here"}));
    let was = state(&k);
    let o = k.ok("project", json!({"op": "merge", "base": base, "b": b}));
    assert!(o["merged"] == false && o["conflicts"].as_array().unwrap().len() == 1, "{o}");
    let key = o["conflicts"][0]["key"].as_str().unwrap().to_string();
    assert!(key.starts_with(&format!("{c}.")) && key.contains("opacity"), "{key}");
    assert_eq!(state(&k), was, "nothing was changed");
    for x in [json!({key.clone(): "b", "clip:99999": "a"}), json!({"clip:99999": "a"})] {
        let e = k.no("project", json!({"op": "merge", "base": base, "b": b, "prefer": "a", "resolve": x}));
        assert!(e.contains("nothing conflicts at clip:99999"), "{e}");
    }
    assert_eq!(state(&k), was, "nothing was changed");
    // rehearsed
    let o = k.ok("project", json!({"op": "merge", "base": base, "b": b, "prefer": "a", "dry_run": true}));
    assert!(o["merged"] == true && o["dry_run"] == true && state(&k) == was, "{o}");
    let o = k.ok("project", json!({"op": "merge", "base": base, "b": b, "resolve": {key.clone(): "b"}}));
    assert_eq!((&o["merged"], &o["settled"][0]["key"], &o["settled"][0]["taken"]), (&json!(true), &json!(key), &json!("b")), "{o}");
    let s = seq(&k);
    let x = s.video[0].clips.clone();
    assert_eq!(x.iter().map(|c| s.rate.to_frame_round(c.start)).collect::<Vec<_>>(), [0, 50, 100, 200]);
    assert_eq!((x[1].name.as_str(), x[0].video.float(schemas::clip_video(), "opacity", Time::ZERO), x[0].video.float(schemas::clip_video(), "rotation", Time::ZERO)), ("theirs", 20.0, 5.0));
    let (g, h) = (seen(&k, &s, 105), seen(&k, &s, 205));
    assert!(g[2] > 150 && g[0] < 90 && (h[0] - h[2]).abs() < 5, "{g:?} {h:?}");
    let mut names: Vec<String> = k.p().snapshots.iter().map(|s| s.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["here", "there"]);
    for n in &names {
        k.ok("diff", json!({"op": "compare", "a": format!("snapshot:{n}")}));
    }
    assert_eq!(k.p().uuid, serialize::load_project(&f).unwrap().uuid);
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(state(&k), was, "one step");
    // two files, in either order, into a third
    k.ok("project", json!({"op": "save"}));
    let (ab, ba) = (k.dir.join("ab.pounce"), k.dir.join("ba.pounce"));
    k.ok("project", json!({"op": "merge", "base": base, "a": f, "b": b, "prefer": "a", "path": ab}));
    k.ok("project", json!({"op": "merge", "base": base, "a": b, "b": f, "prefer": "b", "path": ba}));
    let (p, q) = (serialize::load_project(&ab).unwrap(), serialize::load_project(&ba).unwrap());
    let what = |p: &Project| { let s = p.active().unwrap(); s.video[0].clips.iter().map(|c| (c.name.clone(), c.start, c.video.clone(), p.media[&c.media].name.clone())).collect::<Vec<_>>() };
    assert_eq!(what(&p), what(&q));
    let e = k.no("project", json!({"op": "merge", "base": base, "a": f, "b": b, "prefer": "a", "path": ab}));
    assert!(e.contains("exists"), "{e}");
    // wrong words
    for a in [json!({"op": "merge", "b": b}), json!({"op": "merge", "base": base}), json!({"op": "merge", "base": base, "b": b, "path": ab}), json!({"op": "merge", "base": base, "b": b, "resolve": {"x": "c"}}), json!({"op": "merge", "base": base, "b": k.dir.join("none.pounce")})] {
        k.no("project", a);
    }
    // no common state
    let other = project(&k, "Other");
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "open", "path": f}));
    let e = k.no("project", json!({"op": "merge", "base": other, "b": b, "prefer": "a"}));
    assert!(e.contains("does not come from that common state"), "{e}");
}

/// What is not there is said, and nothing comes of it.
#[test]
fn what_is_not_there_is_refused() {
    let k = empty("b-collab-nothing");
    let f = project(&k, "One");
    let m = import(&k, "red.png", RED);
    k.ok("project", json!({"op": "save"}));
    let was = state(&k);
    for (a, word) in [
        (json!({"op": "activate", "id": "99"}), "99"),
        (json!({"op": "activate", "id": "nix"}), "nix"),
        (json!({"op": "close", "id": "nix"}), "nix"),
        (json!({"op": "activate"}), "id"),
        (json!({"op": "copy", "ids": ["media:99999"]}), "99999"),
        (json!({"op": "copy", "ids": [m, "timeline:99999"]}), "99999"),
        (json!({"op": "copy", "ids": []}), "ids"),
        (json!({"op": "paste"}), "clipboard"),
        (json!({"op": "merge", "base": f, "b": "/nix/nix.pounce"}), "nix.pounce"),
        (json!({"op": "merge", "base": f, "a": "/nix/nix.pounce", "b": f, "path": k.dir.join("x.pounce")}), "nix.pounce"),
    ] {
        let e = k.no("project", a.clone());
        assert!(e.contains(word), "{a}: {e}");
    }
    k.ok("project", json!({"op": "copy", "ids": [m]}));
    for b in ["bin:99999", "nix"] {
        let e = k.no("project", json!({"op": "paste", "bin": b}));
        assert!(e.contains(b.trim_start_matches("bin:")), "{e}");
    }
    assert!(state(&k) == was && !k.dir.join("x.pounce").exists() && !k.app.engine.doc.dirty());
}
