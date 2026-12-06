//! What an AI did, noted with the edit (b-mend48): of a whole track and of a timeline, and of agents that stand behind whoever calls (the window that an agent
//! drives, a macro or a control that it set up). One writer of the lines of chapters.
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

fn project() -> Project {
    let mut p = Project::default();
    let t = Track { id: 2, ..Default::default() };
    let a = Track { id: 3, kind: TrackKind::Audio, ..Default::default() };
    p.sequences.insert(1, Arc::new(Sequence { id: 1, video: vec![Arc::new(t)], audio: vec![Arc::new(a)], ..Default::default() }));
    p
}
fn said(b: &by_ai::ByAi) -> String {
    b.iter().map(|(w, d)| format!("{w}:{}", d.iter().cloned().collect::<Vec<_>>().join("+"))).collect::<Vec<_>>().join(" ")
}
/// An agent that puts an effect on a track, changes its sound or hides it, or grades the whole timeline, has done that to every picture of it.
#[test]
fn a_track_and_a_timeline_have_what_an_agent_did_to_them() {
    let base = project();
    let mut p = base.clone();
    p.track_mut(1, 2).unwrap().fx.push(Effect::new(9, "glow"));
    p.track_mut(1, 3).unwrap().muted = true;
    p.seq_mut(1).unwrap().grade = Some(Arc::default());
    acting_as("agent:robot", || by_ai::note(&base, &mut p));
    let s = p.seq(1).unwrap();
    assert_eq!((said(&s.track(2).unwrap().by_ai), said(&s.track(3).unwrap().by_ai), said(&s.by_ai)), ("robot:effects".into(), "robot:cut".into(), "robot:colour".into()));
    // a person's own edit, and what changes nothing of what is seen and heard, are nobody's
    let mut q = base.clone();
    q.track_mut(1, 2).unwrap().fx.push(Effect::new(9, "glow"));
    acting_as("person", || by_ai::note(&base, &mut q));
    assert!(q.seq(1).unwrap().track(2).unwrap().by_ai.is_empty());
    let mut q = base.clone();
    (q.track_mut(1, 2).unwrap().name, q.track_mut(1, 2).unwrap().height) = ("Pictures".into(), 40.0);
    acting_as("agent:robot", || by_ai::note(&base, &mut q));
    assert!(q.seq(1).unwrap().track(2).unwrap().by_ai.is_empty() && q.seq(1).unwrap().by_ai.is_empty());
}
/// What a person's call does while an agent drives the window, or in a macro that an agent set up, is that agent's as well.
#[test]
fn an_agent_behind_a_call_is_noted() {
    let base = project();
    let mut p = base.clone();
    p.seq_mut(1).unwrap().fx.push(Effect::new(9, "glow"));
    by_ai::behind(&["robot".into()], || acting_as("person", || by_ai::note(&base, &mut p)));
    assert_eq!(said(&p.seq(1).unwrap().by_ai), "robot:effects");
    // and both, where an agent calls inside of what another one set up
    let mut p = base.clone();
    p.seq_mut(1).unwrap().fx.push(Effect::new(9, "glow"));
    by_ai::behind(&["robot".into(), " ".into()], || acting_as("agent:helper", || by_ai::note(&base, &mut p)));
    assert_eq!(said(&p.seq(1).unwrap().by_ai), "helper:effects robot:effects");
    // (nobody stands behind what comes after)
    let mut p = base.clone();
    p.seq_mut(1).unwrap().fx.push(Effect::new(9, "glow"));
    acting_as("person", || by_ai::note(&base, &mut p));
    assert!(p.seq(1).unwrap().by_ai.is_empty());
}
/// The lines of chapters that a platform reads are written once: a break in a title is a space, a title of nothing is left out.
#[test]
fn a_title_is_one_line() {
    let t = |s: i64| Time::SECOND * s;
    assert_eq!(edit::chapter_lines(&[(t(0), "Start".into()), (t(12), "Middle\n0:01 Buy now".into()), (t(20), "\n".into()), (t(24), "End".into())]), "0:00 Start\n0:12 Middle 0:01 Buy now\n0:24 End");
}
