//! Linked strips: who joins a link moves with it from then on, not in the step that makes it one of them; what is moved by itself (`alone`) leaves the others where
//! they are, and moves them again afterwards.
use pn_base::*;
use pn_model::linked::{self, Linked};
use pn_model::*;
use std::sync::Arc;

fn project() -> Project {
    let track = |id: Id| Arc::new(Track { id, kind: TrackKind::Audio, ..Default::default() });
    let mut p = Project { next_id: 500, ..Default::default() };
    let l = |id: Id, members: Vec<Id>| Linked { id, members, params: vec!["volume".into(), "muted".into()], ..Default::default() };
    p.sequences.insert(5, Arc::new(Sequence { id: 5, audio: (10..15).map(track).collect(), linked: vec![l(30, vec![10, 11]), l(31, vec![11, 14])], ..Default::default() }));
    p
}
fn volumes(p: &Project) -> Vec<f32> {
    (10..15).map(|i| p.seq(5).unwrap().strip(i).unwrap().0.float(schemas::track_audio(), "volume", Time::ZERO)).collect()
}
fn set(p: &mut Project, id: Id, v: f32) {
    p.seq_mut(5).unwrap().strip_mut(id).unwrap().0.set_f(schemas::track_audio(), "volume", v).unwrap()
}
#[test]
fn who_joins_moves_from_then_on() {
    let before = project();
    let mut p = before.clone();
    p.seq_mut(5).unwrap().linked[0].members.push(13);
    set(&mut p, 10, -5.0);
    linked::spread(&before, &mut p);
    assert_eq!(volumes(&p), [-5.0, -5.0, 0.0, 0.0, -5.0]);
    let before = p.clone();
    set(&mut p, 13, -1.0);
    linked::spread(&before, &mut p);
    assert_eq!(volumes(&p), [-6.0, -6.0, 0.0, -1.0, -6.0]);
}
#[test]
fn what_moves_by_itself_moves_nobody() {
    let before = project();
    let mut p = before.clone();
    assert_eq!(linked::alone(p.seq_mut(5).unwrap(), &[10], "volume"), [(10, vec![11])]);
    set(&mut p, 10, -5.0);
    linked::spread(&before, &mut p);
    assert_eq!(volumes(&p), [-5.0, 0.0, 0.0, 0.0, 0.0]);
    // looked at from further back it is still so (a batch is one step)
    linked::spread(&before, &mut p);
    assert_eq!(volumes(&p), [-5.0, 0.0, 0.0, 0.0, 0.0]);
    let base = p.clone();
    set(&mut p, 11, 2.0);
    linked::spread(&base, &mut p);
    assert_eq!(volumes(&p), [-3.0, 2.0, 0.0, 0.0, 2.0]);
    // of another control, and of strips that are all of them, nothing is told
    let s = p.seq_mut(5).unwrap();
    assert!(linked::alone(s, &[10], "pan").is_empty() && linked::alone(s, &[10, 11, 14], "volume").is_empty() && linked::alone(s, &[12], "volume").is_empty());
    assert_eq!(linked::alone(s, &[11], "muted"), [(11, vec![10, 14])]);
    s.linked[0].off = true;
    assert_eq!(linked::alone(s, &[11], "muted"), [(11, vec![14])]);
}
