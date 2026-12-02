//! States of a project share what an edit does not touch: the media of a long film are not copied with every step of undo, and nothing that two states share
//! is compared.
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

fn film(media: usize) -> (Project, Id, Id) {
    let mut p = Project::default();
    for i in 0..media {
        let id = p.new_id();
        p.media.insert(id, Arc::new(MediaItem { id, name: format!("m{i}"), path: format!("/nowhere/m{i}.mov"), ..Default::default() }));
    }
    let m = *p.media.keys().next().unwrap();
    let clip = Clip { id: p.new_id(), media: m, dur: Time::SECOND, name: "one".into(), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(clip.clone())], ..Default::default() };
    let seq = p.add_sequence(Sequence { video: vec![Arc::new(t)], ..Default::default() });
    (p, seq, clip.id)
}
#[test]
fn an_edit_of_a_clip_does_not_copy_the_media() {
    let (p, seq, clip) = film(300);
    let d = Document::new(p);
    let before = d.snapshot();
    d.edit("rename", "", |p| {
        p.clip_mut(seq, clip).context("no clip")?.name = "two".into();
        Ok(())
    })
    .unwrap();
    let after = d.snapshot();
    assert!(after.media.same(&before.media), "the table of media was copied");
    // one of them is changed: a table of its own, the others are the same objects
    let id = *after.media.keys().nth(7).unwrap();
    d.edit("note", "", |p| {
        p.media_mut(id)?.name = "x".into();
        Ok(())
    })
    .unwrap();
    let changed = d.snapshot();
    assert!(!changed.media.same(&after.media) && after.media[&id].name == "m7");
    assert_eq!(changed.media.iter().zip(after.media.values()).filter(|(x, o)| !Arc::ptr_eq(x.1, o)).count(), 1);
    d.undo();
    assert!(d.snapshot().media[&id].name == "m7");
    d.redo();
    assert_eq!(d.snapshot().media[&id].name, "x");
}
/// A step that does nothing is found without looking into the timeline: what is one object is equal (a number that is none would not be equal to itself).
#[test]
fn what_is_one_object_is_not_looked_into() {
    let c = Arc::new(Clip { speed: f64::NAN, ..Default::default() });
    assert!(c == c.clone() && *c != Clip::clone(&c));
    let t = Arc::new(Track { clips: vec![c.clone()], ..Default::default() });
    assert!(t == t.clone());
    // another track of the same clips: the clips are one object
    assert!(*t == Track::clone(&t));
    let s = Arc::new(Sequence { video: vec![t], start_tc: Time(5), ..Default::default() });
    assert!(*s == Sequence::clone(&s));
}
/// The names of parameters are one object for all that have them, whether they were read or set.
#[test]
fn names_of_parameters_are_shared() {
    let sc = schemas::clip_video();
    let mut a = ParamSet::default();
    a.set(sc, "opacity", [0.5; 4], None).unwrap();
    let b: ParamSet = serde_json::from_str(r#"{"opacity": 0.25, "of_a_later_version": 3}"#).unwrap();
    let id = |s: &ParamSet, n: &str| s.iter().find(|v| &*v.id == n).unwrap().id.clone();
    assert!(Arc::ptr_eq(&id(&a, "opacity"), &id(&b, "opacity")));
    assert_eq!(&*id(&b, "of_a_later_version"), "of_a_later_version");
    assert_eq!(serde_json::to_string(&b).unwrap(), r#"{"of_a_later_version":3,"opacity":0.25}"#);
}
/// A project that was read holds no more room than it needs: a grade of one node has room for four while it is read.
#[test]
fn what_is_read_fits() {
    let (mut p, seq, clip) = film(1);
    let (n, e, m) = (p.new_id(), p.new_id(), p.new_id());
    let c = p.clip_mut(seq, clip).unwrap();
    let mut node = Node { id: n, inputs: vec![0], ..Default::default() };
    node.params.set(schemas::node(), "exposure", [0.5, 0.0, 0.0, 0.0], None).unwrap();
    c.grade = Some(Arc::new(Grade { nodes: vec![node], output: n, ..Default::default() }));
    c.fx.push(Effect::new(e, "invert"));
    c.markers.push(Marker { id: m, t: Time::SECOND / 2, ..Default::default() });
    for (k, x) in [("opacity", 0.5), ("rotation", 3.0), ("zoom", 1.5)] {
        c.video.set(schemas::clip_video(), k, [x, x, 0.0, 0.0], None).unwrap()
    }
    let text = serialize::project_bytes(&p, None).unwrap();
    let p = serialize::project_from_str(&text, None).unwrap();
    let t = &p.sequences[&seq].video[0];
    let c = &t.clips[0];
    let g = c.grade.as_ref().unwrap();
    assert_eq!((c.fx.capacity(), c.markers.capacity(), g.nodes.capacity(), c.video.iter().count()), (1, 1, 1, 3));
    assert_eq!((c.video.iter().count(), c.fx[0].kind.as_str(), g.nodes[0].params.iter().count()), (3, "invert", 1));
    assert_eq!(serialize::project_bytes(&p, None).unwrap(), text);
}
