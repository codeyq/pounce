//! Snapshots share what an edit did not touch, and `changes_since` says what it did (the fuzz checks it against brute force).
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
fn clips(p: &Project, s: Id) -> Vec<ClipRef> {
    p.sequences[&s].tracks().flat_map(|t| t.clips.clone()).collect()
}
/// Ten linked pairs on V1 and A1.
fn doc() -> (Arc<Document>, Id, Vec<(Id, Id)>) {
    let mut g = Rig::new(R24);
    let ids = (0..10).map(|k| g.put(k * 50, k * 60, k * 60 + 50)).collect();
    (Arc::new(Document::new(g.p)), g.s, ids)
}
/// Runs a change of the document; the clips that are other objects now, and what `changes_since` says.
fn after(d: &Document, s: Id, f: impl FnOnce(&Document)) -> (Vec<Id>, ClipChanges) {
    let old = d.snapshot();
    f(d);
    let new = d.snapshot();
    let before = clips(&old, s);
    let replaced = clips(&new, s).into_iter().filter(|c| !before.iter().any(|o| Arc::ptr_eq(o, c))).map(|c| c.id).collect();
    (replaced, new.sequences[&s].changes_since(&old.sequences[&s]))
}

#[test]
fn an_edit_replaces_the_clips_it_changes_and_no_others() {
    let (d, s, x) = doc();
    let v = x[4].0;
    let one = |r: (Vec<Id>, ClipChanges), id: Id| {
        assert_eq!((r.0, r.1), (vec![id], ClipChanges { changed: vec![id], ..Default::default() }));
    };
    let vs = schemas::clip_video();
    one(after(&d, s, |d| d.edit("a", "", |p| set_param(p, s, v, |x| x.set_f(vs, "opacity", 50.0))).unwrap()), v);
    one(after(&d, s, |d| d.edit("b", "", |p| p.clip_mut(s, v).map(|c| c.label = LabelColor::Pink)).unwrap()), v);
    one(
        after(&d, s, |d| {
            d.edit("c", "", |p| {
                mutate_grade(p, s, v, |g| {
                    g.nodes[0].label = "x".into();
                    Ok(())
                })
            })
            .unwrap()
        }),
        v,
    );
    // a drag, and every step of it
    d.gesture_begin("drag");
    for k in 0..3 {
        one(after(&d, s, |d| d.gesture(|p| set_param(p, s, v, |x| x.set_f(vs, "opacity", 10.0 + k as f32))).unwrap()), v);
    }
    d.gesture_commit();
    // undo and redo bring the objects back that were there
    let was = clips(&d.snapshot(), s);
    let r = after(&d, s, |d| assert!(d.undo()));
    assert_eq!((r.0, r.1.changed), (vec![v], vec![v]));
    d.redo();
    assert!(clips(&d.snapshot(), s).iter().zip(&was).all(|(a, b)| Arc::ptr_eq(a, b)));
    // what is no edit of a clip leaves them alone: saving, names, media, groups, the timeline's own grade, other timelines
    let dir = std::env::temp_dir().join(format!("pounce-changes-{}", std::process::id()));
    let quiet: Vec<Box<dyn Fn(&Document)>> = vec![
        Box::new(|d| drop(d.save(Some(&dir.join("a.pounce"))).unwrap())),
        Box::new(|d| drop(d.save(Some(&dir.join("b.pounce"))).unwrap())),
        Box::new(|d| _ = d.refresh_offline()),
        Box::new(|d| {
            d.edit("n", "", |p| {
                p.name = "x".into();
                Ok(())
            })
            .unwrap()
        }),
        Box::new(|d| {
            d.edit("m", "", |p| {
                let m = *p.media.keys().next().unwrap();
                p.media_mut(m).map(|m| m.notes = "x".into())
            })
            .unwrap()
        }),
        Box::new(|d| {
            d.edit("g", "", |p| {
                let g = default_grade(p);
                p.seq_mut(s).map(|q| q.grade = Some(Arc::new(g)))
            })
            .unwrap()
        }),
        Box::new(|d| _ = d.edit("t", "", |p| new_sequence(p, "", R24, 1920, 1080, 1, 1)).unwrap()),
    ];
    for (k, q) in quiet.iter().enumerate() {
        assert_eq!(after(&d, s, |d| q(d)), (vec![], ClipChanges::default()), "{k}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
#[test]
fn moves_cuts_and_tracks() {
    let (d, s, x) = doc();
    // a ripple changes what it moves
    let r = after(&d, s, |d| _ = d.edit("r", "", |p| trim(p, s, x[7].0, false, f(-10), true, true)).unwrap());
    let mut want: Vec<Id> = x[7..].iter().flat_map(|p| [p.0, p.1]).collect();
    let mut got = r.1.changed.clone();
    want.sort();
    got.sort();
    assert_eq!((got, r.1.added.len(), r.1.removed.len(), r.1.tracks), (want, 0, 0, false));
    // a cut changes the left part and adds the right one
    let r = after(&d, s, |d| _ = d.edit("c", "", |p| split_clip(p, s, x[1].0, f(60), true)).unwrap());
    assert_eq!((r.1.changed.len(), r.1.added.len(), r.1.removed.len()), (2, 2, 0));
    let r = after(&d, s, |d| d.edit("x", "", |p| remove_clips(p, s, &[x[0].0], false, true)).unwrap());
    let mut gone = vec![x[0].0, x[0].1];
    gone.sort();
    assert_eq!((r.1.changed.len(), r.1.added.len(), r.1.removed), (0, 0, gone));
    // another track: the clip is the same but lies elsewhere
    let r = after(&d, s, |d| {
        drop(d.edit("u", "", |p| move_clips(p, s, &[x[2].0], Time::ZERO, 1, PlaceMode::Overwrite, false, false)).unwrap())
    });
    assert_eq!(r.1.changed, [x[2].0]);
    // tracks: labels may read differently, clips do not change
    let r = after(&d, s, |d| _ = d.edit("t", "", |p| add_track(p, s, TrackKind::Video, Some(0), "")).unwrap());
    assert_eq!((r.0.len(), r.1), (0, ClipChanges { tracks: true, ..Default::default() }));
    let top = d.snapshot().sequences[&s].video[0].id;
    let r = after(&d, s, |d| d.edit("t", "", |p| move_track(p, s, top, 1)).unwrap());
    assert_eq!((r.0.len(), r.1), (0, ClipChanges { tracks: true, ..Default::default() }));
    // everything at once, from far apart
    let (first, last) = (d.state(0).unwrap(), d.snapshot());
    let c = first.sequences[&s].changes_since(&last.sequences[&s]);
    assert!(c.added.len() == 2 && c.removed.len() == 2 && c.tracks && !c.is_empty());
}
