//! Strips that are linked and changed in one step: who joins a link in the step in which it is changed is not moved, nor who was given a value of its own, nor what the
//! link did not mean before.
use pn_base::*;
use pn_model::linked::{Linked, USUAL, spread};
use pn_model::*;
use std::sync::Arc;

fn project() -> Project {
    let track = |id: Id| Arc::new(Track { id, kind: TrackKind::Audio, ..Default::default() });
    let mut p = Project { next_id: 500, ..Default::default() };
    let linked = vec![Linked { id: 30, name: "l".into(), members: vec![10, 11], params: USUAL.map(String::from).to_vec(), ..Default::default() }];
    p.sequences.insert(5, Arc::new(Sequence { id: 5, audio: (10..14).map(track).collect(), linked, ..Default::default() }));
    p
}
fn set(p: &mut Project, id: Id, k: &str, v: f32) {
    p.seq_mut(5).unwrap().strip_mut(id).unwrap().0.set_f(schemas::track_audio(), k, v).unwrap()
}
fn all(p: &Project, k: &str) -> [f32; 4] {
    [10, 11, 12, 13].map(|id| p.seq(5).unwrap().strip(id).unwrap().0.float(schemas::track_audio(), k, Time::ZERO))
}
#[test]
fn who_joins_is_not_moved() {
    let base = project();
    let mut p = base.clone();
    // one step: the fader and the pan of the first, a third strip and a parameter for the link, a value of its own for the second
    set(&mut p, 10, "volume", -6.0);
    set(&mut p, 10, "pan", 0.5);
    p.seq_mut(5).unwrap().track_mut(10).unwrap().muted = true;
    let l = &mut p.seq_mut(5).unwrap().linked[0];
    l.members.push(12);
    l.params.push("pan".into());
    assert!(spread(&base, &mut p).is_empty());
    assert_eq!(all(&p, "volume"), [-6.0, -6.0, 0.0, 0.0]);
    assert_eq!(all(&p, "pan"), [0.5, 0.0, 0.0, 0.0]);
    let s = p.seq(5).unwrap();
    assert_eq!([0, 1, 2, 3].map(|i| s.audio[i].muted), [true, true, false, false]);
    // from the next step on it is moved, and so is what the link means now
    let base = p.clone();
    set(&mut p, 12, "volume", 3.0);
    set(&mut p, 11, "pan", -0.25);
    spread(&base, &mut p);
    assert_eq!(all(&p, "volume"), [-3.0, -3.0, 3.0, 0.0]);
    assert_eq!(all(&p, "pan"), [0.25, -0.25, -0.25, 0.0]);
    // who was given a value in the same step keeps it, also where it is the one that joins
    let base = p.clone();
    set(&mut p, 10, "volume", -10.0);
    set(&mut p, 13, "volume", -20.0);
    p.seq_mut(5).unwrap().linked[0].members.push(13);
    spread(&base, &mut p);
    assert_eq!(all(&p, "volume"), [-10.0, -10.0, -4.0, -20.0]);
    // and who leaves it is left alone
    let base = p.clone();
    set(&mut p, 10, "volume", 0.0);
    p.seq_mut(5).unwrap().linked[0].members.retain(|m| *m != 11);
    spread(&base, &mut p);
    assert_eq!(all(&p, "volume"), [0.0, -10.0, 6.0, -10.0]);
}
