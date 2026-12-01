//! A project that was repaired when it was opened is not what its file holds: it counts as changed until it is saved, and says why.
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-mended-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A saved project with one clip of a second.
fn saved(d: &Path) -> PathBuf {
    let doc = Document::new(Project { uuid: "abc".into(), ..Default::default() });
    doc.edit("x", "", |p| {
        let s = edit::new_sequence(p, "Main", FrameRate::new(25, 1), 640, 360, 1, 1)?;
        let q = p.sequences[&s].video[0].id;
        let id = p.next_id;
        p.next_id += 1;
        let c = Clip { id, kind: ClipKind::Adjustment, name: "look".into(), dur: Time::SECOND, ..Default::default() };
        p.track_mut(s, q)?.clips.push(c.into());
        p.active_sequence = s;
        Ok(())
    })
    .unwrap();
    doc.save(Some(&d.join("a.pounce"))).unwrap()
}
fn damage(f: &Path, change: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
    let q = v["sequences"].as_object().unwrap().keys().next().unwrap().clone();
    change(&mut v["sequences"][q.as_str()]["video"][0]["clips"][0]);
    std::fs::write(f, v.to_string()).unwrap();
}

#[test]
fn repaired_counts_as_changed_until_it_is_saved() {
    let d = dir("saved");
    let f = saved(&d);
    let doc = Document::default();
    doc.open(&f).unwrap();
    assert!(!doc.dirty() && doc.untouched().is_none() && doc.snapshot().foreign.repairs().is_empty());
    damage(&f, |c| c["speed"] = json!(0.0));
    let bytes = std::fs::read(&f).unwrap();
    doc.open(&f).unwrap();
    assert!(doc.dirty() && doc.untouched() == Some(Unsaved::Repaired), "it is not what the file holds");
    assert_eq!(doc.snapshot().foreign.repaired(), 1);
    assert_eq!(doc.autosave().unwrap(), None, "the same file is repaired again: there is nothing to keep");
    assert_eq!(std::fs::read(&f).unwrap(), bytes, "opening writes nothing");
    // changed, and taken back: the reason is the same as before
    doc.edit("name", "", |p| {
        p.notes = "x".into();
        Ok(())
    })
    .unwrap();
    assert!(doc.dirty() && doc.untouched().is_none());
    doc.undo();
    assert!(doc.dirty() && doc.untouched() == Some(Unsaved::Repaired));
    doc.save(None).unwrap();
    assert!(!doc.dirty() && doc.untouched().is_none());
    assert_eq!(doc.snapshot().foreign.repaired(), 1, "what was repaired can still be read");
    assert_eq!(std::fs::read(d.join(".a.pounce.saves/1.pounce")).unwrap(), bytes, "the file as it was is kept");
    doc.open(&f).unwrap();
    assert!(!doc.dirty() && doc.snapshot().foreign.notes.is_empty());
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn what_has_no_effect_is_no_repair() {
    let d = dir("remark");
    let f = saved(&d);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["something_new"] = json!(1);
    std::fs::write(&f, v.to_string()).unwrap();
    let doc = Document::default();
    doc.open(&f).unwrap();
    let p = doc.snapshot();
    assert!(p.foreign.notes.len() == 1 && p.foreign.repairs().is_empty() && !doc.dirty(), "{:?}", p.foreign.notes);
    // both: what was repaired stands first
    damage(&f, |c| (c["speed"], c["video"]) = (json!(0.0), json!({"rotation": 1e20})));
    doc.open(&f).unwrap();
    let p = doc.snapshot();
    assert_eq!((p.foreign.notes.len(), p.foreign.repairs().len(), p.foreign.repaired()), (3, 2, 2), "{:?}", p.foreign.notes);
    assert!(p.foreign.notes[2].contains("something_new") && doc.untouched() == Some(Unsaved::Repaired));
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn what_is_not_named_is_counted() {
    let d = dir("many");
    let f = saved(&d);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    let q = v["sequences"].as_object().unwrap().keys().next().unwrap().clone();
    let list = v["sequences"][q.as_str()]["video"][0]["clips"].as_array_mut().unwrap();
    let one = list[0].clone();
    for i in 1..50 {
        let mut c = one.clone();
        (c["id"], c["start"], c["speed"]) = (json!(100 + i), json!(Time::SECOND.0 * i), json!(0.0));
        list.push(c);
    }
    v["next_id"] = json!(1000);
    std::fs::write(&f, v.to_string()).unwrap();
    let p = serialize::load_project(&f).unwrap();
    assert!(p.foreign.repaired() == 49 && p.foreign.repairs().len() == 13, "{:?}", p.foreign.notes);
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn an_older_state_opens_in_the_place_of_the_file() {
    let d = dir("older");
    let f = saved(&d);
    let doc = Document::default();
    doc.open(&f).unwrap();
    doc.edit("name", "", |p| {
        p.notes = "later".into();
        Ok(())
    })
    .unwrap();
    doc.save(None).unwrap();
    std::fs::write(&f, "{\"format\": \"pounce\", \"version\": 1, \"next_id\": \"many\"}").unwrap();
    let bad = std::fs::read(&f).unwrap();
    assert!(Ready::read(&f).is_err());
    doc.switch(Ready::older(&f, &d.join(".a.pounce.saves/1.pounce")).unwrap());
    let p = doc.snapshot();
    assert!(p.path == f.to_string_lossy() && p.notes.is_empty() && p.sequences.len() == 1);
    assert!(doc.dirty() && doc.untouched() == Some(Unsaved::Older), "it is not what the file holds");
    assert_eq!(std::fs::read(&f).unwrap(), bad);
    // an autosave has a place of its own
    let kept = doc.autosave().unwrap().expect("kept");
    assert!(kept.starts_with(support_dir().join("Autosave")) && std::fs::read(&f).unwrap() == bad);
    std::fs::remove_file(kept).unwrap();
    // changed and taken back, it is the older state again
    doc.edit("name", "", |p| {
        p.notes = "x".into();
        Ok(())
    })
    .unwrap();
    assert!(doc.dirty() && doc.untouched().is_none() && doc.opened_unsaved() == Some(Unsaved::Older));
    doc.undo();
    assert!(doc.dirty() && doc.untouched() == Some(Unsaved::Older));
    doc.save(None).unwrap();
    assert_eq!(doc.opened_unsaved(), None);
    assert!(!doc.dirty() && std::fs::read(d.join(".a.pounce.saves/1.pounce")).unwrap() == bad, "what was refused is kept");
    let _ = std::fs::remove_dir_all(d);
}
