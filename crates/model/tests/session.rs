//! The file a document belongs to: never part of undo, drags or the project itself. Memory of the history.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use std::path::PathBuf;
use std::sync::Arc;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pounce-session-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn doc() -> (Document, Id, Id) {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 100);
    (Document::new(g.p), g.s, v)
}
fn drag(d: &Document, s: Id, v: Id, x: f32) {
    d.gesture(|p| p.clip_mut(s, v)?.video.set_f(schemas::clip_video(), "opacity", x)).unwrap();
}

#[test]
fn saving_during_a_drag_keeps_the_file() {
    let dir = dir("drag");
    let (d, s, v) = doc();
    d.gesture_begin("Drag");
    drag(&d, s, v, 50.0);
    d.save(Some(&dir.join("gesture.pounce"))).unwrap();
    drag(&d, s, v, 40.0);
    d.gesture_commit();
    assert_eq!(
        (d.path(), d.snapshot().path.clone()),
        (Some(dir.join("gesture.pounce")), dir.join("gesture.pounce").to_string_lossy().into_owned())
    );
    assert_eq!(d.save(None).unwrap(), dir.join("gesture.pounce"));
    // Save As during a drag: from then on the new file, also after the drag is cancelled
    for cancel in [false, true] {
        d.save(Some(&dir.join("A.pounce"))).unwrap();
        d.gesture_begin("Drag");
        drag(&d, s, v, 30.0);
        d.save(Some(&dir.join("B.pounce"))).unwrap();
        drag(&d, s, v, 20.0);
        if cancel {
            d.gesture_cancel()
        } else {
            d.gesture_commit()
        }
        assert_eq!(d.save(None).unwrap(), dir.join("B.pounce"));
    }
    // a drag that comes back to where it began leaves no step, also when it was saved in between
    let n = d.history().len();
    d.gesture_begin("Drag");
    drag(&d, s, v, 77.0);
    d.save(Some(&dir.join("C.pounce"))).unwrap();
    let now = d.gesture_base().unwrap().sequences[&s].clip(v).unwrap().video.float(schemas::clip_video(), "opacity", Time::ZERO);
    drag(&d, s, v, now);
    d.gesture_commit();
    assert_eq!(d.history().len(), n);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn undo_past_the_first_save_keeps_name_and_file() {
    let dir = dir("undo");
    let (d, s, v) = doc();
    d.edit("x", "", |p| p.clip_mut(s, v).map(|c| c.name = "y".into())).unwrap();
    d.save(Some(&dir.join("Film.pounce"))).unwrap();
    assert!(d.snapshot().name == "Film" && !d.dirty());
    d.undo();
    assert_eq!((d.snapshot().name.as_str(), d.path()), ("Film", Some(dir.join("Film.pounce"))));
    assert!(d.dirty());
    d.redo();
    assert!(!d.dirty() && d.snapshot().name == "Film");
    // a name somebody gave is not a name from the file
    d.edit("Rename", "", |p| {
        p.name = "My Film".into();
        Ok(())
    })
    .unwrap();
    d.save(Some(&dir.join("Other.pounce"))).unwrap();
    assert_eq!(d.snapshot().name, "My Film");
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_copy_is_another_project() {
    let dir = dir("copy");
    let (d, s, v) = doc();
    let first = d.uuid();
    assert!(first.len() == 32 && d.snapshot().uuid == first);
    d.save(Some(&dir.join("A.pounce"))).unwrap();
    d.save(None).unwrap();
    d.save(Some(&dir.join("sub/../A.pounce"))).unwrap_or_default();
    d.save(Some(&dir.join("A.pounce"))).unwrap();
    assert_eq!(d.uuid(), first, "the first save and saves to the same file keep it");
    d.save(Some(&dir.join("B.pounce"))).unwrap();
    assert!(d.uuid() != first && !d.dirty());
    d.edit("x", "", |p| p.clip_mut(s, v).map(|c| c.name = "y".into())).unwrap();
    d.undo();
    let file = |n: &str| serialize::load_project(&dir.join(n)).unwrap().uuid;
    assert_eq!((file("A.pounce"), file("B.pounce"), d.snapshot().uuid.clone()), (first, d.uuid(), d.uuid()));
    // an edit cannot change what the document owns
    d.edit("x", "", |p| {
        (p.path, p.uuid) = ("/elsewhere".into(), "x".into());
        p.clip_mut(s, v).map(|c| c.name = "z".into())
    })
    .unwrap();
    assert!(d.path() == Some(dir.join("B.pounce")) && d.snapshot().uuid == d.uuid() && d.snapshot().path.ends_with("B.pounce"));
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_damaged_uuid_stays_out_of_file_names() {
    for bad in ["aééééé", "../../../x", "a/b", "", "u"] {
        let mut g = Rig::new(R24);
        let (v, _) = g.put(0, 0, 100);
        g.p.uuid = bad.into();
        let text = serialize::project_bytes(&g.p, None).unwrap();
        let read = serialize::project_from_str(&text, None).unwrap().uuid;
        assert!(safe_uuid(&read) || bad.is_empty() && read.is_empty(), "{bad}");
        let d = Document::new(g.p);
        assert!(safe_uuid(&d.uuid()) && d.snapshot().uuid == d.uuid());
        d.edit("x", "", |p| p.clip_mut(g.s, v).map(|c| c.name = "y".into())).unwrap();
        let path = d.autosave().unwrap().unwrap();
        assert!(path.parent().unwrap().ends_with("Autosave"));
        std::fs::remove_file(path).unwrap();
    }
}
#[test]
fn the_newest_state_is_on_disk_after_saves_at_once() {
    let dir = dir("race");
    let file = dir.join("race.pounce");
    for round in 0..12 {
        let mut p = Project::default();
        (0..60).for_each(|i| {
            p.add_media(MediaItem { name: format!("m{i}"), path: format!("/m/{i}"), ..Default::default() });
        });
        let d = Arc::new(Document::new(p));
        d.save(Some(&file)).unwrap();
        let ts: Vec<_> = (0..4)
            .map(|k| {
                let d = d.clone();
                std::thread::spawn(move || {
                    d.edit("e", "", |p| {
                        p.name = format!("round {round} edit {k}");
                        Ok(())
                    })
                    .unwrap();
                    d.save(None).unwrap();
                })
            })
            .collect();
        ts.into_iter().for_each(|t| t.join().unwrap());
        assert!(!d.dirty() && serialize::load_project(&file).unwrap().name == d.snapshot().name);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn offline_follows_the_disk() {
    let dir = dir("offline");
    let file = dir.join("a.mov");
    std::fs::write(&file, "x").unwrap();
    let mut g = Rig::new(R24);
    g.p.media_mut(g.m).unwrap().path = file.to_string_lossy().into_owned();
    let d = Document::new(g.p);
    let off = |d: &Document| d.snapshot().media[&g.m].offline;
    assert!(!d.refresh_offline() && !off(&d));
    std::fs::remove_file(&file).unwrap();
    let (rev, seen) = (d.revision(), d.changes());
    assert!(d.refresh_offline() && off(&d) && d.changes() > seen && d.revision() == rev && !d.refresh_offline());
    assert!(!d.dirty() && !d.can_undo(), "not an edit");
    d.edit("x", "", |p| p.media_mut(g.m).map(|m| m.notes = "y".into())).unwrap();
    assert!(off(&d));
    std::fs::write(&file, "x").unwrap();
    assert!(d.refresh_offline() && !off(&d));
    d.undo();
    assert!(!off(&d), "undo does not bring an old mark back");
    // relinking clears the mark at once, and undoing it looks at the old file's mark
    d.edit("Relink", "", |p| p.media_mut(g.m).map(|m| (m.path, m.offline) = ("/nowhere/b.mov".into(), true))).unwrap();
    assert!(off(&d));
    d.undo();
    assert!(!off(&d));
    d.redo();
    assert!(off(&d));
    std::fs::remove_dir_all(dir).unwrap();
}
/// The small copy of a recording: missing it does not stand for it, which is said once; back it does.
#[test]
fn a_proxy_that_is_missing() {
    let dir = dir("proxy");
    let (file, small) = (dir.join("a.mov"), dir.join("a.LRF"));
    std::fs::write(&file, "x").unwrap();
    std::fs::write(&small, "x").unwrap();
    let mut g = Rig::new(R24);
    {
        let m = g.p.media_mut(g.m).unwrap();
        (m.path, m.proxy_path) = (file.to_string_lossy().into_owned(), small.to_string_lossy().into_owned());
    }
    let d = Document::new(g.p);
    let uses = |d: &Document| d.snapshot().media[&g.m].proxy() == small.to_string_lossy();
    let gone = |d: &Document| d.snapshot().media[&g.m].proxy_gone;
    assert!(!d.refresh_offline() && uses(&d) && d.proxy_news().is_empty());
    std::fs::remove_file(&small).unwrap();
    let (rev, seen) = (d.revision(), d.changes());
    assert!(d.refresh_offline() && !uses(&d) && gone(&d) && d.changes() > seen && d.revision() == rev && !d.refresh_offline());
    assert!(!d.dirty() && !d.can_undo(), "not an edit");
    assert!(!d.snapshot().media[&g.m].offline && !d.snapshot().media[&g.m].proxy_of_another());
    assert_eq!((d.proxy_news().len(), d.proxy_news().len()), (1, 0), "said once");
    d.edit("x", "", |p| p.media_mut(g.m).map(|m| m.notes = "y".into())).unwrap();
    assert!(gone(&d) && !uses(&d));
    // another one, and again the one that is missing
    let other = dir.join("b.LRF");
    std::fs::write(&other, "x").unwrap();
    d.edit("attach", "", |p| p.media_mut(g.m).map(|m| m.proxy_path = other.to_string_lossy().into_owned())).unwrap();
    assert!(!gone(&d) && d.snapshot().media[&g.m].proxy() == other.to_string_lossy());
    d.undo();
    assert!(gone(&d) && !d.refresh_offline() && d.proxy_news().is_empty());
    std::fs::write(&small, "x").unwrap();
    assert!(d.refresh_offline() && uses(&d) && !gone(&d) && d.proxy_news().is_empty());
    d.undo();
    assert!(uses(&d), "undo does not bring an old mark back");
    // it goes again, and is back before anybody was told
    std::fs::remove_file(&small).unwrap();
    assert!(d.refresh_offline());
    std::fs::write(&small, "x").unwrap();
    assert!(d.refresh_offline() && d.proxy_news().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn drags_count_as_what_they_hold() {
    let mut g = Rig::new(R24);
    let (s, m) = (g.s, g.m);
    let id = g.tid("V1");
    g.p.next_id = 100_000;
    {
        let t = g.p.track_mut(s, id).unwrap();
        t.clips = (0..5000i64)
            .map(|i| {
                Arc::new(Clip {
                    id: 10_000 + i as u64,
                    media: m,
                    start: f(i * 10),
                    dur: f(10),
                    src_in: f(i % 900),
                    name: "x".into(),
                    ..Default::default()
                })
            })
            .collect();
    }
    let ripple = move |p: &mut Project, n: i64| -> Result<()> {
        p.track_mut(s, id)?.clips.iter_mut().for_each(|c| Arc::make_mut(c).start += f(n));
        Ok(())
    };
    // (what is put away is not counted there)
    let held = |d: &Document| d.undo_room().window_bytes as f64;
    let all = UndoLimits { window: usize::MAX / 8, ..Default::default() };
    let a = Document::new(g.p.clone());
    a.set_undo_limits(all);
    for k in 0..120 {
        a.edit("ripple", "", |p| ripple(p, 1 + k % 2)).unwrap();
    }
    let b = Document::new(g.p.clone());
    b.set_undo_limits(all);
    for k in 0..120 {
        b.gesture_begin("drag");
        for j in 0..2 {
            b.gesture(|p| ripple(p, 1 + k % 2 + j)).unwrap();
        }
        b.gesture_commit();
    }
    assert_eq!((a.history().len(), b.history().len()), (121, 121));
    let (a, b) = (held(&a), held(&b));
    assert!(a > 120.0 * 5000.0 * 1000.0 && (b / a - 1.0).abs() < 0.02, "{a} after edits, {b} after drags");
    // graded clips weigh more
    let graded = |nodes: u64| {
        let mut p = g.p.clone();
        for (i, c) in p.track_mut(s, id).unwrap().clips.iter_mut().enumerate().take(1000) {
            let nodes: Vec<Node> = (0..nodes).map(|n| Node { id: 20_000 + i as u64 * 40 + n, ..Default::default() }).collect();
            Arc::make_mut(c).grade = Some(Arc::new(Grade { nodes, ..Default::default() }));
        }
        let d = Document::new(p);
        d.set_undo_limits(all);
        for k in 0..150 {
            d.edit("look", "", |p| {
                p.track_mut(s, id)?
                    .clips
                    .iter_mut()
                    .take(1000)
                    .for_each(|c| Arc::make_mut(Arc::make_mut(c).grade.as_mut().unwrap()).nodes[0].label = format!("{k}"));
                Ok(())
            })
            .unwrap();
        }
        held(&d)
    };
    let (light, heavy) = (graded(1), graded(12));
    assert!(heavy > 1.5 * light, "{heavy} bytes of heavy grades, {light} of light ones");
}
#[test]
fn only_states_of_the_project_have_a_revision() {
    let dir = dir("revision");
    let (d, s, v) = doc();
    let calls = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (c, n) = (calls.clone(), || calls.load(std::sync::atomic::Ordering::Relaxed));
    d.listen(move |_, _| {
        c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    let name = |x: &'static str| move |p: &mut Project| p.clip_mut(s, v).map(|c| c.name = x.into());
    d.edit("x", "", name("a")).unwrap();
    let (rev, seen, calls) = (d.revision(), d.changes(), n());
    // an agent read the project; then it is saved, saved again (autosave), and its media goes away
    d.save(Some(&dir.join("Film.pounce"))).unwrap();
    assert_eq!((d.revision(), n(), d.snapshot().name.as_str()), (rev, calls + 1, "Film"), "a new file and name are announced");
    d.save(None).unwrap();
    assert!(d.revision() == rev && d.changes() > seen && n() == calls + 1 && !d.dirty());
    assert!(d.refresh_offline() && d.revision() == rev && n() == calls + 2);
    d.save(Some(&dir.join("Copy.pounce"))).unwrap();
    assert_eq!(d.edit_if(Some(rev), "agent", "", name("b")).unwrap().1, rev + 1);
    assert!(d.edit_if(Some(rev), "agent", "", name("c")).is_err());
    // an autosave is no save
    d.autosave().unwrap();
    assert!(d.revision() == rev + 1 && d.dirty());
    for step in [Document::undo, Document::redo] {
        let (r, c) = (d.revision(), d.changes());
        assert!(step(&d) && d.revision() == r + 1 && d.changes() > c);
    }
    // another project is something else than another name
    let o = d.opened();
    d.save(Some(&dir.join("Third.pounce"))).unwrap();
    assert_eq!(d.opened(), o);
    d.reset(Project::default());
    assert_eq!(d.opened(), o + 1);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn every_state_of_a_step_has_a_version() {
    let (d, s, v) = doc();
    let last = |d: &Document| {
        let h = d.history();
        (h[h.len() - 1].serial, h[h.len() - 1].version)
    };
    let nudge = |x: &'static str| d.edit("nudge", "nudge", |p| p.clip_mut(s, v).map(|c| c.name = x.into())).unwrap();
    nudge("a");
    let a = last(&d);
    nudge("b");
    let b = last(&d);
    assert!(a.0 == b.0 && a.1 != b.1 && d.history().len() == 2);
    d.gesture_begin("drag");
    drag(&d, s, v, 10.0);
    let a = last(&d);
    drag(&d, s, v, 20.0);
    let b = last(&d);
    d.gesture_commit();
    assert!(a.0 == b.0 && a.1 != b.1 && last(&d) == b);
    // looking at a step does not change it
    d.undo();
    d.redo();
    assert_eq!(last(&d), b);
}
#[test]
fn a_look_at_the_disk_does_not_undo_what_an_edit_said() {
    // a volume that answers slowly: the edit comes while the scan is under way
    let mut g = Rig::new(R24);
    g.p.media_mut(g.m).unwrap().path = "/nowhere/a.mov".into();
    let dir = dir("scan");
    let there = dir.join("b.mov");
    std::fs::write(&there, "x").unwrap();
    let d = Arc::new(Document::new(g.p));
    let off = |d: &Document| d.snapshot().media[&g.m].offline;
    d.refresh_offline();
    assert!(off(&d));
    // many looks while edits relink to and fro: after each edit the mark is what the edit said
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (e, st) = (d.clone(), stop.clone());
    let t = std::thread::spawn(move || {
        while !st.load(std::sync::atomic::Ordering::Relaxed) {
            e.refresh_offline();
        }
    });
    for k in 0..300 {
        let gone = k % 2 == 0;
        let path = if gone { format!("/nowhere/{k}.mov") } else { there.to_string_lossy().into_owned() };
        d.edit("Relink", "", |p| p.media_mut(g.m).map(|m| (m.path, m.offline) = (path.clone(), gone))).unwrap();
        for _ in 0..3 {
            assert_eq!(off(&d), gone, "{k}");
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    t.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn a_project_can_be_called_untitled() {
    let dir = dir("untitled");
    let (d, _, _) = doc();
    d.save(Some(&dir.join("Film.pounce"))).unwrap();
    assert_eq!(d.snapshot().name, "Film");
    d.edit("Rename", "", |p| {
        p.name = "Untitled".into();
        Ok(())
    })
    .unwrap();
    d.save(None).unwrap();
    assert_eq!((d.snapshot().name.as_str(), d.undo_label().as_deref()), ("Untitled", Some("Rename")));
    d.undo();
    assert_eq!(d.snapshot().name, "Film");
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn copies_of_a_project_have_their_own_autosave() {
    let dir = dir("autosave");
    let (d, s, v) = doc();
    d.save(Some(&dir.join("A.pounce"))).unwrap();
    assert_eq!(d.history()[0].label, "New project");
    std::fs::copy(dir.join("A.pounce"), dir.join("B.pounce")).unwrap();
    let b = Document::default();
    b.open(&dir.join("B.pounce")).unwrap();
    assert!(b.uuid() == d.uuid() && b.history()[0].label == "Open");
    let kept: Vec<PathBuf> = [&d, &b]
        .into_iter()
        .map(|d| {
            d.edit("x", "", |p| p.clip_mut(s, v).map(|c| c.name = "y".into())).unwrap();
            d.autosave().unwrap().unwrap()
        })
        .collect();
    assert_ne!(kept[0], kept[1]);
    kept.iter().for_each(|k| std::fs::remove_file(k).unwrap());
    std::fs::remove_dir_all(dir).unwrap();
}
