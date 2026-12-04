//! What random editing (fuzz.rs) found after many operations: each with the fewest that show it.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::validate::{repair, validate, validate_edit};
use pn_model::*;
use std::sync::Arc;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
fn dissolve(n: i64, align: f32) -> Option<Transition> {
    Some(Transition { kind: "cross_dissolve".into(), dur: f(n), align, ..Default::default() })
}
/// It is written, read again and is the same; nothing was put right and nothing is said.
#[track_caller]
fn opens(p: &Project) {
    assert_eq!(validate(p), Vec::<String>::new());
    let mut q = p.clone();
    repair(&mut q);
    assert!(q == *p, "a repair changed it");
    let bytes = pn_model::serialize::project_bytes(p, None).unwrap();
    let mut back = pn_model::serialize::project_from_str(&bytes, None).unwrap();
    assert_eq!(std::mem::take(&mut Arc::make_mut(&mut back.foreign).notes), Vec::<String>::new());
    back.media.values_mut().for_each(|m| Arc::make_mut(m).offline = false);
    assert!(pn_model::serialize::project_bytes(&back, None).unwrap() == bytes);
    back.foreign = p.foreign.clone();
    assert!(back == *p, "it is another one when it is opened");
}
/// Runs an edit and returns the labels of the tracks that stayed.
fn go<R>(g: &mut Rig, e: impl FnOnce(&mut Project, Id) -> Result<R>) -> (R, Vec<String>) {
    let s = g.s;
    let (r, report) = rippling(RippleOptions::default(), || e(&mut g.p, s)).unwrap();
    opens(&g.p);
    (r, report.stayed.iter().map(|t| g.seq().track_label(*t)).collect())
}

// ------------------------------------------------------------------ transitions
/// A tail reaches over the parts in front of it. One on a part with others behind it was as long as all of them together: the project did not open.
#[test]
fn a_tail_reaches_over_the_parts_before_it_alone() {
    let mut g = Rig::new(R24);
    let a = g.put_v(0, 100, 236, "V1");
    let b = split_clip(&mut g.p, g.s, a, f(19), false).unwrap();
    let c = split_clip(&mut g.p, g.s, b, f(60), false).unwrap();
    for (id, room) in [(a, 19), (b, 60), (c, 136)] {
        let s = g.s;
        let (notes, _) = go(&mut g, |p, _| set_transition(p, s, id, false, dissolve(500, 0.0)));
        assert_eq!(g.c(id).tail.as_ref().map(|t| t.dur), Some(f(room)), "{id}");
        assert!(notes[0].starts_with(&format!("shortened from 500 to {room} frames")), "{notes:?}");
        set_transition(&mut g.p, s, id, false, None).unwrap();
    }
    // with what the transition at the beginning of them all takes
    let s = g.s;
    go(&mut g, |p, _| set_transition(p, s, a, true, dissolve(40, 0.0)));
    go(&mut g, |p, _| set_transition(p, s, c, false, dissolve(500, 0.0)));
    assert_eq!(g.c(c).tail.as_ref().map(|t| t.dur), Some(f(96)));
    // what is behind a tail goes: it stays as long as it was, what is in front of it goes: it is shorter
    set_transition(&mut g.p, s, a, true, None).unwrap();
    set_transition(&mut g.p, s, c, false, None).unwrap();
    go(&mut g, |p, _| set_transition(p, s, b, false, dissolve(50, 0.0)));
    go(&mut g, |p, _| remove_clips(p, s, &[c], false, false));
    assert_eq!(g.c(b).tail.as_ref().map(|t| t.dur), Some(f(50)));
    go(&mut g, |p, _| remove_clips(p, s, &[a], false, false));
    assert_eq!(g.c(b).tail.as_ref().map(|t| t.dur), Some(f(41)));
}
/// The quick look after an edit says what the whole one says, also where a transition is too long for what was changed beside its clip.
#[test]
fn the_quick_look_sees_transitions_that_are_too_long() {
    type Change = fn(&mut Clip);
    let slipped: Change = |c| c.src_in += f(50);
    let (tail, head): (Change, Change) = (|c| c.tail = dissolve(70, 0.0), |c| c.head = dissolve(120, 0.0));
    let none: Change = |_| ();
    // (what the two parts have at first: a head, a tail; which part changes, and how; whether that is wrong)
    let cases = [
        (0, 0, 0, tail, true),
        (0, 0, 0, head, true),
        (0, 0, 1, slipped, false),
        (60, 0, 1, slipped, true),
        (0, 60, 0, slipped, true),
        (60, 60, 0, none, false),
        (6, 5, 1, slipped, false),
    ];
    for (n, (h, t, which, how, wrong)) in cases.into_iter().enumerate() {
        let mut g = Rig::new(R24);
        let s = g.s;
        let a = g.put_v(0, 100, 200, "V1");
        let b = split_clip(&mut g.p, s, a, f(50), false).unwrap();
        if h > 0 {
            set_transition(&mut g.p, s, a, true, dissolve(h, 0.0)).unwrap();
        }
        if t > 0 {
            set_transition(&mut g.p, s, b, false, dissolve(t.min(if h > 0 { 40 } else { t }), 0.0)).unwrap();
        }
        opens(&g.p);
        let mut p = g.p.clone();
        how(p.clip_mut(s, [a, b][which]).unwrap());
        let errors = validate(&p);
        assert_eq!(validate_edit(&g.p, &p), errors, "{n}");
        assert!(wrong != errors.is_empty() && errors.iter().all(|e| e.contains("transition longer than the clip")), "{n}: {errors:?}");
        assert!(wrong || n != 2 && n != 6 || pn_model::validate::surely_sound(&g.p, &p), "{n}: what is short is seen at once");
    }
}
/// A part goes into a compound clip or a composition alone: a transition that goes on in the others is not the same without them. It is said; where it is done
/// all the same the transition is as long as there is room for inside.
#[test]
fn a_transition_over_parts_of_which_some_go_inside() {
    let mut g = Rig::new(R24);
    let before = g.put_v(0, 600, 650, "V1");
    let a = g.put_v(50, 100, 200, "V1");
    let b = split_clip(&mut g.p, g.s, a, f(60), false).unwrap();
    let c = split_clip(&mut g.p, g.s, b, f(140), false).unwrap();
    let s = g.s;
    // dissolves over the first ten frames and thirty of the next part, and over the last ten and twenty in front of them
    set_transition(&mut g.p, s, a, true, dissolve(40, 0.0)).unwrap();
    set_transition(&mut g.p, s, c, false, dissolve(30, 0.0)).unwrap();
    opens(&g.p);
    let says = |p: &Project, ids: &[Id]| make_compound(&mut p.clone(), s, ids, "x").map_err(|e| format!("{e:#}"));
    for ids in [vec![a], vec![b], vec![c], vec![a, c], vec![before, a], vec![b, c]] {
        let e = says(&g.p, &ids).unwrap_err();
        assert!(e.contains("a transition goes on in another part of clip:"), "{ids:?}: {e}");
        for n in 0..2 {
            let mut p = g.p.clone();
            if n == 0 {
                let x = make_compound_with(&mut p, s, &ids, "x", true).unwrap();
                assert!(x.differs.iter().any(|d| d.contains("goes on in another part")));
            } else {
                comp_of_clips_with(&mut p, s, &ids, "x", true).unwrap();
            }
            opens(&p);
        }
    }
    // all of them, or parts that no transition reaches over, go as they are
    for (gone, ids) in [(vec![], vec![before, a, b, c]), (vec![(a, true)], vec![a]), (vec![(a, true), (c, false)], vec![b])] {
        let mut p = g.p.clone();
        for (id, head) in gone {
            set_transition(&mut p, s, id, head, None).unwrap();
        }
        assert!(says(&p, &ids).is_ok(), "{ids:?}: {:?}", says(&p, &ids));
    }
}
/// Subtitles: the same, and what they share with one that stays.
#[test]
fn transitions_of_subtitles_that_go_inside() {
    let mut g = Rig::new(R24);
    let (v, s) = (g.put_v(0, 100, 300, "V1"), g.s);
    let a = add_subtitle(&mut g.p, s, None, f(10), f(20), "one").unwrap();
    let tail = split_clip(&mut g.p, s, a, f(20), false).unwrap();
    set_transition(&mut g.p, s, tail, false, dissolve(19, 0.5)).unwrap();
    opens(&g.p);
    let e = format!("{:#}", make_compound(&mut g.p.clone(), s, &[v, tail], "x").unwrap_err());
    assert!(e.contains("goes on in another part"), "{e}");
    let mut p = g.p.clone();
    let n = make_compound_with(&mut p, s, &[v, tail], "x", true).unwrap();
    opens(&p);
    assert_eq!(p.sequences[&n.timeline].subs[0].clips[0].tail.as_ref().map(|t| t.dur), Some(f(10)));
    make_compound(&mut g.p.clone(), s, &[v, a, tail], "x").unwrap();
    // one that is shared with the next
    let next = add_subtitle(&mut g.p, s, None, f(30), f(20), "two").unwrap();
    set_transition(&mut g.p, s, next, true, dissolve(6, 0.5)).unwrap();
    let e = format!("{:#}", make_compound(&mut g.p.clone(), s, &[v, a, tail], "x").unwrap_err());
    assert!(e.contains(&format!("the transition between clip:{tail} and clip:{next} is cut off")), "{e}");
    make_compound(&mut g.p.clone(), s, &[v, a, tail, next], "x").unwrap();
    // the tail of the first one sleeps beside the next, and goes on sleeping inside
    set_transition(&mut g.p, s, next, true, None).unwrap();
    let mut p = g.p.clone();
    let n = make_compound_with(&mut p, s, &[v, a, tail], "x", false).unwrap();
    assert!(p.sequences[&n.timeline].subs[0].clips[1].tail.as_ref().unwrap().off);
    opens(&p);
}

/// One part is given a copy of the timeline that it shows: it is no part of the others any more.
#[test]
fn a_part_that_shows_a_copy_of_its_timeline() {
    let mut g = Rig::new(R24);
    let (v, s) = (g.put_v(0, 100, 200, "V1"), g.s);
    let (inner, a) = make_compound(&mut g.p, s, &[v], "in").unwrap();
    let b = split_clip(&mut g.p, s, a, f(10), false).unwrap();
    set_transition(&mut g.p, s, a, true, dissolve(60, 0.0)).unwrap();
    set_transition(&mut g.p, s, b, false, dissolve(95, 0.0)).unwrap();
    opens(&g.p);
    assert_eq!((g.c(a).head.as_ref().unwrap().dur, g.c(b).tail.as_ref().unwrap().dur), (f(60), f(40)));
    let (made, _) = go(&mut g, |p, s| split_nested(p, s, &[b], ""));
    assert!(made.clips.len() == 1 && g.c(b).sequence != inner && g.c(a).sequence == inner);
    assert_eq!((g.c(a).head.as_ref().unwrap().dur, g.c(b).tail.as_ref().unwrap().dur), (f(10), f(40)));
}

// ------------------------------------------------------------------ fades
/// Of a fade that a cut fell into as much is shown as there is room for. Where the other one is taken away or is shorter, there is more: the edit was refused
/// ("fades fit into their clip") until it was.
#[test]
fn what_one_fade_gives_up_the_rest_of_the_other_takes() {
    let mut p = Project::default();
    let m = footage(&mut p, R24, 1000, 1);
    let s = new_sequence(&mut p, "T", R24, 1920, 1080, 1, 1).unwrap();
    place(&mut p, s, &SourceSpec { want_audio: false, ..range(m, R24, 100, 136) }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let a = p.sequences[&s].video[0].clips[0].id;
    let d = Document::new(p);
    let clip = |d: &Document, id: Id| d.snapshot().sequences[&s].clip(id).unwrap().clone();
    d.edit("fades", "", |p| { p.clip_mut(s, a)?.set_fade_in(f(14)); p.clip_mut(s, a)?.set_fade_out(f(5)); Ok(()) }).unwrap();
    d.edit("cut", "", |p| split_clip(p, s, a, f(11), false).map(drop)).unwrap();
    let b = d.snapshot().sequences[&s].video[0].clips[1].id;
    assert_eq!((clip(&d, b).fade_in, clip(&d, b).fade_out), (f(3), f(5)));
    d.edit("trim", "", |p| trim(p, s, b, false, f(-19), false, false).map(drop)).unwrap();
    // six frames are left: the fade-out has five of them
    let x = clip(&d, b);
    assert_eq!((x.dur, x.fade_in, x.fade_in_part, x.fade_out), (f(6), f(1), Beyond { before: f(11), after: f(2) }, f(5)));
    let before = pn_model::serialize::project_bytes(&d.snapshot(), None).unwrap();
    for (out, want, after) in [(0, 3, 0), (4, 2, 1), (2, 3, 0)] {
        d.edit("fade out", "", |p| { p.clip_mut(s, b)?.set_fade_out(f(out)); Ok(()) }).unwrap();
        let x = clip(&d, b);
        assert_eq!((x.fade_in, x.fade_in_part, x.fade_out), (f(want), Beyond { before: f(11), after: f(after) }, f(out)));
        opens(&d.snapshot());
        assert!(d.undo() && pn_model::serialize::project_bytes(&d.snapshot(), None).unwrap() == before);
    }
    // the other way round: the rest of a fade-out, and a fade-in that takes of its room and gives it back
    d.edit("fades", "", |p| { p.clip_mut(s, a)?.set_fade_in(Time::ZERO); p.clip_mut(s, a)?.set_fade_out(f(9)); Ok(()) }).unwrap();
    d.edit("cut", "", |p| split_clip(p, s, a, f(8), false).map(drop)).unwrap();
    let r = d.snapshot().sequences[&s].video[0].clips[1].id;
    assert_eq!((clip(&d, r).fade_out, clip(&d, r).fade_out_part), (f(3), Beyond { before: f(6), after: Time::ZERO }));
    for (rise, want) in [(1, 2), (2, 1), (0, 3)] {
        d.edit("fade in", "", |p| { p.clip_mut(s, r)?.set_fade_in(f(rise)); Ok(()) }).unwrap();
        let x = clip(&d, r);
        assert_eq!((x.fade_in, x.fade_out, x.fade_out_part.before), (f(rise), f(want), f(9 - want)), "{rise}");
        opens(&d.snapshot());
    }
}

// ------------------------------------------------------------------ parameters
/// A part with a value is joined with one that has keyframes: what is animated has no value besides. It had one until it was opened again.
#[test]
fn a_value_that_was_joined_with_keyframes_is_gone() {
    let mut g = Rig::new(R24);
    let a = g.put_v(0, 100, 200, "V1");
    let o = schemas::clip_video();
    g.p.clip_mut(g.s, a).unwrap().video.set_f(o, "opacity", 60.0).unwrap();
    let s = g.s;
    let b = split_clip(&mut g.p, s, a, f(40), false).unwrap();
    // (the same picture: it stands at 60 until the second keyframe)
    for (t, v) in [(40, 60.0), (70, 60.0), (90, 20.0)] {
        set_param(&mut g.p, s, b, |c| c.add_key(o, "opacity", Keyframe::new(f(t), v))).unwrap();
    }
    go(&mut g, |p, _| join_through(p, s, a));
    let v = g.c(a).video.find("opacity").unwrap().clone();
    assert_eq!((g.track("V1").clips.len(), v.keys.unwrap().len(), v.v), (1, 3, [0.0; 4]));
}

// ------------------------------------------------------------------ a move by insert
/// V1: x [0,10) and y [10,22); the sound of y is on A1. x goes a frame later: it falls into y, which has come nearer.
fn xy() -> (Rig, Id, (Id, Id)) {
    let mut g = Rig::new(R24);
    let x = g.put_v(0, 0, 10, "V1");
    let y = g.put(10, 300, 312);
    (g, x, y)
}
fn later(g: &mut Rig, x: Id) -> Vec<String> {
    go(g, |p, s| move_clips(p, s, &[x], f(1), 0, PlaceMode::Insert, false, true)).1
}
/// G-97 (a): the partner that came along is cut at the same place, on any track that is open; the right parts stay linked.
#[test]
fn a_move_by_insert_cuts_the_partners_that_came_along() {
    for lock in [true, false] {
        let (mut g, x, y) = xy();
        g.tm("A1").sync_lock = lock;
        assert_eq!(later(&mut g, x), Vec::<String>::new(), "{lock}");
        g.is("V1 0-1@300 1-11@0 11-22@301 | A1 0-1@300 11-22@301");
        let link = |t: &str, at: i64| g.track(t).at(f(at)).unwrap().1.link;
        assert!(link("V1", 0) == link("A1", 0) && link("V1", 15) == link("A1", 15) && link("V1", 0) != link("V1", 15) && link("A1", 15) != 0);
        assert_eq!((g.c(y.0).dur, g.c(y.1).dur), (f(1), f(1)));
    }
}
/// (b, c): where a track has no room to come along, the insert does not fall into it: it stays as it is, clip by clip, and is named. What lay at the place of the
/// insert there, linked to nothing of it, was cut, and everything behind it went later by the whole length.
#[test]
fn a_move_by_insert_leaves_tracks_that_cannot_come_along() {
    let (mut g, x, _) = xy();
    g.put_a(0, 600, 610, "A1");
    g.put_a(45, 700, 760, "A1");
    let was = g.track("A1").clips.clone();
    assert_eq!(later(&mut g, x), ["A1"]);
    g.is("V1 0-1@300 1-11@0 11-22@301 | A1 0-10@600 10-22@300 45-105@700");
    let now = &g.track("A1").clips;
    assert!(now.len() == 3 && now.iter().zip(&was).all(|(n, o)| (n.id, n.start, n.dur, n.src_in) == (o.id, o.start, o.dur, o.src_in)));
    // nor does the partner on a track without sync lock
    let (mut g, x, _) = xy();
    g.put_a(4, 600, 606, "A1");
    g.tm("A1").sync_lock = false;
    assert_eq!(later(&mut g, x), ["A1"]);
    g.is("V1 0-1@300 1-11@0 11-22@301 | A1 4-10@600 10-22@300");
}
/// (d) A picture over the time that closes stays; where its sound goes on both sides of it, it is named.
#[test]
fn a_move_by_insert_names_a_picture_that_spans_what_closes() {
    let mut g = Rig::new(R24);
    let a = g.put(0, 300, 400);
    let x = g.put_a(60, 700, 710, "A1");
    assert_eq!(g.show(), "V1 0-100@300 | A1 0-60@300 60-70@700 70-100@370");
    // seven frames earlier: it falls into the first part of the sound, and the picture is cut there
    let stayed = go(&mut g, |p, s| move_clips(p, s, &[x], f(-7), 0, PlaceMode::Insert, false, true)).1;
    g.is("V1 0-53@300 63-110@353 | A1 0-53@300 53-63@700 63-70@353 70-100@370");
    assert!(stayed.contains(&"V1".to_string()) && g.c(a.0).end() == f(53), "{stayed:?}");
}
/// Sound that lies between two frames leaves no whole frame when it is taken out: the insert falls where it falls, and on the edit between two clips it falls
/// into none of them. Their picture was cut.
#[test]
fn a_move_by_insert_of_less_than_a_frame() {
    let mut g = Rig::new(R24);
    let a = g.put(0, 300, 316);
    let s = g.s;
    let mut cut = |g: &mut Rig, id: Id, at: i64| split_clip(&mut g.p, s, id, f(at), false).unwrap();
    let b = cut(&mut g, a.1, 4);
    let c = cut(&mut g, b, 5);
    let d = cut(&mut g, c, 12);
    remove_clips(&mut g.p, s, &[a.1, d], false, false).unwrap();
    let x = g.put_a(2, 700, 701, "A1");
    g.p.clip_mut(s, x).unwrap().start += Time(f(1).0 * 2 / 3);
    assert!([b, c].iter().all(|id| g.c(*id).link == g.c(a.0).link && g.c(a.0).link != 0));
    // three frames later: at frame 5, where the two meet
    let (_, stayed) = go(&mut g, |p, _| move_clips(p, s, &[x], f(3), 0, PlaceMode::Insert, false, true));
    assert_eq!((g.track("V1").clips.len(), g.c(a.0).dur, g.c(b).dur, g.c(c).dur), (1, f(16), f(1), f(7)), "{}", g.show());
    assert_eq!((g.c(x).start, stayed), (f(5) + Time(f(1).0 * 2 / 3), vec!["V1".to_string()]));
}
/// (c) A freeze opens time on the tracks of the linked partners; what lies there and is linked to nothing of it is not cut.
#[test]
fn a_freeze_does_not_cut_what_is_not_linked() {
    let mut g = Rig::new(R24);
    let a = g.put(0, 300, 340);
    let s = g.s;
    split_clip(&mut g.p, s, a.1, f(10), false).unwrap();
    let rest = g.track("A1").clips[1].id;
    remove_clips(&mut g.p, s, &[rest], false, false).unwrap();
    let x = g.put_a(12, 700, 730, "A1");
    let was = g.c(x).clone();
    go(&mut g, |p, _| insert_freeze(p, s, a.0, f(20), f(8)));
    g.is("V1 0-20@300 20-28@320f 28-48@320 | A1 0-10@300 12-42@700");
    assert!(Arc::ptr_eq(&was, g.c(x)));
}

// ------------------------------------------------------------------ captions
/// Captions stay with what they say when their sound runs otherwise, and lie on frames, also where the sound does not.
#[test]
fn captions_of_sound_between_frames_lie_on_frames() {
    let mut g = Rig::new(R24);
    let a = g.put_a(0, 300, 320, "A1");
    let s = g.s;
    g.p.clip_mut(s, a).unwrap().start += Time(f(1).0 * 9 / 10);
    let t = add_subtitle(&mut g.p, s, None, f(0), f(11), "one").unwrap();
    link_captions(&mut g.p, s, &[(t, a)]).unwrap();
    for speed in [0.7, 1.0, 0.33, 2.0] {
        let mut h = Rig { p: g.p.clone(), ..Rig::new(R24) };
        go(&mut h, |p, s| set_speed(p, s, a, speed, false, true, false, true));
    }
    // a ramp keeps the part of a frame: captions that are pushed together at its end are still on frames
    let on = g.tid("S1");
    for t in [11, 14, 17] {
        let t = add_subtitle(&mut g.p, s, Some(on), f(t), f(3), "more").unwrap();
        link_captions(&mut g.p, s, &[(t, a)]).unwrap();
    }
    for n in [4, 5, 9] {
        let mut h = Rig { p: g.p.clone(), ..Rig::new(R24) };
        let at = g.c(a).key_origin;
        let pts = [(0, 300), (n, 320)].map(|(t, src)| RemapPoint { t: at + f(t), src: f(src), ..Default::default() });
        go(&mut h, |p, s| set_remap(p, s, a, pts.to_vec(), true));
        assert!(h.c(a).end().0 % f(1).0 != 0 && h.track("S1").clips.len() == 4);
    }
}
/// (b, h) What is linked to nothing ends where a linked caption comes to lie, and nowhere else: it was shortened to make room for one that is linked to nothing too.
#[test]
fn captions_end_for_linked_ones_alone() {
    let mut g = Rig::new(R24);
    let (a, b) = (g.put(0, 100, 51 + 100), g.put(51, 400, 500));
    let s = g.s;
    let sub = |g: &mut Rig, at: i64, n: i64| add_subtitle(&mut g.p, s, None, f(at), f(n), "x").unwrap();
    // one over the edit, one behind it, and one that says what the second clip says
    let (x, y, z) = (sub(&mut g, 0, 55), sub(&mut g, 55, 40), sub(&mut g, 95, 10));
    link_captions(&mut g.p, s, &[(z, b.1)]).unwrap();
    let (_, stayed) = go(&mut g, |p, _| trim(p, s, a.0, false, f(-3), true, true));
    let at = |id: Id| (R24.to_frame(g.c(id).start), R24.to_frame(g.c(id).end()));
    // the linked one goes with its clip, the one in front of it ends there, the first stays as it was
    assert_eq!((at(b.0), at(x), at(y), at(z)), ((48, 148), (0, 55), (55, 92), (92, 102)), "{stayed:?}");
    assert_eq!(stayed, ["S1"]);
}
/// A caption goes with the sound that it lies over: where that has no room it stays too, whatever the picture does.
#[test]
fn a_caption_stays_with_sound_that_stays() {
    let mut g = Rig::new(R24);
    let (a, b) = (g.put_v(0, 100, 150, "V1"), g.put(50, 300, 350));
    let s = g.s;
    let wall = g.put_a(100, 700, 720, "A1");
    g.tm("A1").sync_lock = false;
    let z = add_subtitle(&mut g.p, s, None, f(60), f(20), "x").unwrap();
    link_captions(&mut g.p, s, &[(z, b.1)]).unwrap();
    // the picture goes seven frames later, its sound would run into what stands behind it
    let (_, stayed) = go(&mut g, |p, _| trim(p, s, a, false, f(7), true, true));
    assert_eq!((g.c(b.0).start, g.c(b.1).start, g.c(wall).start, g.c(z).start), (f(57), f(50), f(100), f(60)));
    assert!(stayed.contains(&"A1".to_string()), "{stayed:?}");
    // where it has room it goes, on a track without sync lock too, and the caption with it
    let mut g = Rig::new(R24);
    let (a, b) = (g.put_v(0, 100, 150, "V1"), g.put(50, 300, 350));
    g.tm("A1").sync_lock = false;
    let z = add_subtitle(&mut g.p, g.s, None, f(60), f(20), "x").unwrap();
    g.tm("S1").sync_lock = false;
    link_captions(&mut g.p, g.s, &[(z, b.1)]).unwrap();
    go(&mut g, |p, s| trim(p, s, a, false, f(7), true, true));
    assert_eq!((g.c(b.0).start, g.c(b.1).start, g.c(z).start), (f(57), f(57), f(67)));
}
/// A caption of two clips belongs to the one that it lies over: where the other one is taken out, it stays whole with this one.
#[test]
fn a_caption_of_two_clips_stays_with_the_one_that_it_lies_over() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let a = g.put_v(41, 100, 106, "V1");
    let behind = g.put_v(198, 300, 336, "V1");
    // (it has no room to go)
    g.put_v(2, 400, 408, "V2");
    let b = g.put_v(53, 100, 108, "V2");
    let z = add_subtitle(&mut g.p, s, None, f(47), f(16), "x").unwrap();
    link(&mut g.p, s, &[a, b, z]).unwrap();
    let v1 = g.tid("V1");
    go(&mut g, |p, s| extract(p, s, Time::ZERO, f(51), &[v1]));
    assert_eq!((g.c(behind).start, g.c(b).start), (f(147), f(53)));
    assert_eq!((g.c(z).start, g.c(z).dur), (f(47), f(16)));
    // taken out with it, it goes as ever
    let v2 = g.tid("V2");
    go(&mut g, |p, s| extract(p, s, f(53), f(61), &[v2]));
    assert!(g.seq().clip(b).is_none() && g.seq().clip(z).is_none_or(|z| z.dur < f(16)));
}
/// Two cuts close at once. What is linked to what goes on an edited track goes as far as that does, which has no room for both; what stays is named, not what
/// goes.
#[test]
fn partners_go_as_far_as_the_edited_clip() {
    for late in [0, 5] {
        let mut g = Rig::new(R24);
        let s = g.s;
        let (a, _) = (g.put_v(0, 100, 150, "V1"), g.put_v(50, 300, 500, "V1"));
        let (_, _, d) = (g.put_v(40, 700, 720, "V2"), g.put_v(60, 600, 640, "V2"), g.put_v(150, 500, 550, "V2"));
        g.tm("A2").sync_lock = false;
        let (e, e1) = g.put_on(200, 800, 860, "V2", "A2");
        trim(&mut g.p, s, e1, true, f(late), false, false).unwrap();
        let (_, stayed) = go(&mut g, |p, _| trim_set(p, s, &[(a, false), (d, false)], TrimBy::Ripple, f(-10), true));
        // V2 closes its own ten frames alone
        assert_eq!((g.c(e).start, g.c(e1).start, stayed), (f(190), f(190 + late), vec!["V2".to_string()]));
    }
    let mut g = Rig::new(R24);
    let a = g.put_v(0, 100, 150, "V1");
    let (b, _) = g.put(50, 300, 500);
    g.tm("A1").sync_lock = false;
    g.put_a(20, 700, 730, "A1");
    let d = g.put_v(100, 600, 700, "V2");
    let (_, stayed) = go(&mut g, |p, s| trim_set(p, s, &[(a, false), (d, false)], TrimBy::Ripple, f(-10), true));
    assert_eq!((g.c(b).start, stayed), (f(40), vec!["A1".to_string()]));
}
/// What begins in front of the timeline loses that part: it is said, and nothing else is made of the one that goes to another track.
#[test]
fn captions_that_were_carried() {
    let mut g = Rig::new(R24);
    let (_, b) = g.put(3, 100, 150);
    let s = g.s;
    let z = add_subtitle(&mut g.p, s, None, f(0), f(20), "x").unwrap();
    link_captions(&mut g.p, s, &[(z, b)]).unwrap();
    let (_, report) = rippling(RippleOptions::default(), || move_clips(&mut g.p, s, &[b], f(-3), 0, PlaceMode::Overwrite, false, true)).unwrap();
    assert_eq!((g.c(z).start, g.c(z).dur, report.shortened), (f(0), f(17), vec![z]));
    // one of a frame that a carried one comes to lie on goes to the track beside, and is the same object
    let mut g = Rig::new(R24);
    let (_, b) = g.put(100, 100, 150);
    let one = add_subtitle(&mut g.p, g.s, None, f(0), f(1), "y").unwrap();
    let z = add_subtitle(&mut g.p, g.s, None, f(10), f(1), "x").unwrap();
    link_captions(&mut g.p, g.s, &[(z, b)]).unwrap();
    let was = g.c(one).clone();
    let s = g.s;
    go(&mut g, |p, _| move_clips(p, s, &[b], f(-39), 0, PlaceMode::Insert, false, true));
    assert!(Arc::ptr_eq(&was, g.c(one)) && g.track("S2").clips.len() == 1 && g.c(z).start.0 == 0, "{}", g.show());
}
/// A ripple that keeps sync cuts pictures at frames, also where the sound that is trimmed begins or ends between two.
#[test]
fn a_ripple_in_sync_of_sound_between_frames() {
    for head in [true, false] {
        for d in [-5, 5] {
            for to in [true, false] {
                let mut g = Rig::new(R24);
                let a = g.put_a(20, 300, 340, "A1");
                let (bed, later) = (g.put_v(0, 100, 100 + 100, "V1"), g.put_v(120, 700, 720, "V2"));
                let sub = add_subtitle(&mut g.p, g.s, None, f(10), f(60), "x").unwrap();
                let s = g.s;
                g.p.clip_mut(s, a).unwrap().start += Time(f(1).0 / 3);
                let at = f(if head { 20 } else { 60 } + d);
                go(&mut g, |p, _| if to { trim_to_in_sync(p, s, &[a], at, head, true).map(drop) } else { trim_in_sync(p, s, a, head, f(d), true).map(drop) });
                // what is behind it went by whole frames, and as much on every track
                let by = g.c(later).start - f(120);
                assert!(by.0 != 0 && by.0 % f(1).0 == 0 && g.track("V1").end() - f(100) == by && g.track("S1").end() - f(70) == by, "{head} {d} {to}: {by:?} {}", g.show());
                assert!(g.c(bed).start == Time::ZERO && g.c(sub).start == f(10));
            }
        }
    }
}
/// A caption that is linked to itself is linked to nothing.
#[test]
fn a_caption_is_no_group_with_itself() {
    let mut g = Rig::new(R24);
    let z = add_subtitle(&mut g.p, g.s, None, f(0), f(20), "x").unwrap();
    go(&mut g, |p, s| link_captions(p, s, &[(z, z)]));
    assert_eq!(g.c(z).link, 0);
}
/// Captions that are trimmed by themselves stop where pictures would: the cut of two of them, named by one side, went past the other one and in front of the
/// timeline.
#[test]
fn captions_by_themselves_stop_where_pictures_do() {
    for by in [TrimBy::Roll, TrimBy::Edge, TrimBy::Over, TrimBy::Ripple] {
        for head in [true, false] {
            for d in [-115, 115] {
                let went = |text: bool, with: bool| {
                    let mut g = Rig::new(R24);
                    let s = g.s;
                    let (a, b) = match text {
                        true => [(0, 27), (27, 51)].map(|(t, n)| add_subtitle(&mut g.p, s, None, f(t), f(n), "x").unwrap()).into(),
                        false => (g.put_v(0, 500, 527, "V1"), g.put_v(27, 300, 351, "V1")),
                    };
                    // (a picture is trimmed with it, far from both)
                    let far = g.put_v(400, 500, 900, "V2");
                    let list: Vec<(Id, bool)> = [(if head { b } else { a }, head)].into_iter().chain(with.then_some((far, head))).collect();
                    go(&mut g, |p, _| trim_set(p, s, &list, by, f(d), true)).0.by
                };
                for with in [false, true] {
                    assert_eq!(went(true, with), went(false, with), "{by:?} {head} {d} {with}");
                }
            }
        }
    }
    // a partner on another caption track counts
    let mut g = Rig::new(R24);
    let s = g.s;
    let on = [0, 1].map(|_| add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap());
    let mut sub = |t: usize, at: i64, n: i64| add_subtitle(&mut g.p, s, Some(on[t]), f(at), f(n), "x").unwrap();
    let (x, y, _) = (sub(0, 0, 20), sub(1, 0, 20), sub(1, 25, 5));
    link(&mut g.p, s, &[x, y]).unwrap();
    assert_eq!(go(&mut g, |p, _| trim_set(p, s, &[(x, false)], TrimBy::Edge, f(50), true)).0.by, f(5));
    assert_eq!((g.c(x).dur, g.c(y).dur), (f(25), f(25)));
}
/// Sounds that last parts of a frame change places: what is linked to them and what lies beside them stays on frames.
#[test]
fn sounds_between_frames_that_are_swapped() {
    let mut g = Rig::new(R24);
    let (a, b) = (g.put(0, 100, 120), g.put(20, 300, 330));
    let s = g.s;
    g.tm("V1").sync_lock = false;
    let third = Time(f(1).0 / 3);
    // the edit of the sounds lies a third of a frame behind that of the pictures
    nudge_sound(&mut g.p, s, &[a.1], third, SoundBy::Move).ok();
    for (id, d) in [(a.1, third), (b.1, third)] {
        if id == a.1 { g.p.clip_mut(s, id).unwrap().dur = f(20) + d } else { let c = g.p.clip_mut(s, id).unwrap(); (c.start, c.dur, c.src_in) = (f(20) + d, c.dur - d, c.src_in + d) }
    }
    g.p.clip_mut(s, a.1).unwrap().start = Time::ZERO;
    g.put_v(3, 700, 705, "V2");
    g.put_v(27, 800, 805, "V2");
    opens(&g.p);
    go(&mut g, |p, _| swap_clips(p, s, a.1, b.1, true));
    assert_eq!((g.c(b.1).start, g.c(a.1).start, g.c(b.0).start, g.c(a.0).start), (Time::ZERO, f(30) - third, Time::ZERO, f(30)), "{}", g.show());
}
/// A ramp that would need what was not recorded is not slipped there.
#[test]
fn a_ramp_is_not_slipped_out_of_its_media() {
    for (by, fine) in [(-900, false), (-400, true), (-10, true), (10, true), (400, false)] {
        let mut g = Rig::new(R24);
        let (id, s) = (g.put_v(100, 400, 440, "V1"), g.s);
        let at = g.c(id).key_origin;
        let pts = [(0, 100), (20, 140), (40, 200)].map(|(t, src)| RemapPoint { t: at + f(t), src: f(src), ..Default::default() });
        set_remap(&mut g.p, s, id, pts.to_vec(), false).unwrap();
        let was = g.p.clone();
        let r = align_clips(&mut g.p, s, &[(id, f(100 + by))], true);
        let (lo, hi) = g.c(id).source_range();
        assert!(r.is_ok() == fine && (fine || g.p == was) && lo.0 >= 0 && hi <= f(1001), "{by}: {r:?} {lo:?} {hi:?}");
        opens(&g.p);
    }
}
/// Clips that run back are brought into sync by the part of a frame that is left like others.
#[test]
fn clips_that_run_back_are_brought_into_sync() {
    for (reverse, frames) in [(false, 30), (true, 30), (false, 1000), (true, 1000)] {
        for part in [1, 2, -1, -2] {
            for sound in [false, true] {
                let mut g = Rig::new(R24);
                let s = g.s;
                // the whole recording, so that a shift either way needs what is not there
                let id = if sound { g.put_a(40, 0, frames, "A1") } else { g.put_v(40, 0, frames, "V1") };
                set_speed(&mut g.p, s, id, 1.0, reverse, false, false, false).unwrap();
                let to = f(60) + Time(f(1).0 * part / 5);
                let was = g.c(id).clone();
                go(&mut g, |p, _| align_clips(p, s, &[(id, to)], false));
                let c = g.c(id);
                let by = to - was.start;
                // what it shows at a time it showed so much earlier, within what is recorded
                let end = g.p.media[&g.m].info.duration;
                let (lo, hi) = c.source_range();
                assert!(lo.0 >= 0 && hi <= end + Time(64), "{reverse} {part} {sound}: {lo:?} {hi:?}");
                let at = c.start + c.dur / 2;
                assert!((c.source_time(at) - was.source_time(at - by)).abs() <= Time(2), "{reverse} {part} {sound}");
            }
        }
    }
}
/// A caption on a locked track keeps its link, and so do both parts of its clip: one of them was linked to nothing but itself.
#[test]
fn a_cut_beside_a_caption_on_a_locked_track() {
    let mut g = Rig::new(R24);
    let (a, s) = (g.put_a(0, 300, 320, "A1"), g.s);
    let z = add_subtitle(&mut g.p, s, None, f(100), f(20), "x").unwrap();
    link_captions(&mut g.p, s, &[(z, a)]).unwrap();
    let link = g.c(a).link;
    g.tm("S1").locked = true;
    let (b, _) = go(&mut g, |p, _| split_clip(p, s, a, f(10), false));
    assert!([a, b, z].iter().all(|c| g.c(*c).link == link) && link != 0);
    // open, it belongs to the part behind the cut
    g.tm("S1").locked = false;
    let (c, _) = go(&mut g, |p, _| split_clip(p, s, b, f(15), false));
    assert!(g.c(z).link == g.c(c).link && g.c(z).link != link && g.c(a).link == link && g.c(b).link == link);
}
/// A clip on a locked track keeps its link when its partner goes; when the track is opened it is linked to nothing.
#[test]
fn a_track_that_is_opened_has_no_links_of_one() {
    let mut g = Rig::new(R24);
    let (a, b, s) = (g.put(0, 300, 320), g.put(30, 300, 320), g.s);
    let a1 = g.tid("A1");
    lock_track(&mut g.p, s, a1, true).unwrap();
    remove_clips(&mut g.p, s, &[a.0], false, false).unwrap();
    assert!(g.c(a.1).link != 0);
    opens(&g.p);
    let v1 = g.track("V1").clone();
    go(&mut g, |p, _| lock_track(p, s, a1, false));
    assert!(g.c(a.1).link == 0 && g.c(b.1).link == g.c(b.0).link && g.c(b.1).link != 0 && Arc::ptr_eq(&v1, g.track("V1")));
}
/// Captions that are linked to captions alone belong to no clip: no time that closes elsewhere cuts them (their own track follows, or it does not).
#[test]
fn captions_of_captions_are_not_cut() {
    let mut g = Rig::new(R24);
    let (a, s) = (g.put_v(0, 100, 300, "V1"), g.s);
    let x = add_subtitle(&mut g.p, s, None, f(30), f(100), "x").unwrap();
    let y = add_subtitle(&mut g.p, s, None, f(130), f(20), "y").unwrap();
    link(&mut g.p, s, &[x, y]).unwrap();
    let was = g.c(x).clone();
    let v1 = g.tid("V1");
    go(&mut g, |p, _| extract(p, s, f(60), f(80), &[v1]));
    assert!(*was == **g.c(x) && g.c(a).dur == f(60), "{}", g.show());
}
/// (h) Time closes for a caption where it closes for its clip: where that stays, on a track that does not follow or has no room, the caption stays whole. One
/// that lies over none of its clips goes as its track does, by where it begins.
#[test]
fn captions_of_clips_that_stay_lose_nothing() {
    for (sync, wall, stays) in [(false, false, true), (true, true, true), (true, false, false)] {
        let mut g = Rig::new(R24);
        let (front, a, s) = (g.put_v(0, 800, 820, "V1"), g.put_v(20, 120, 200, "V1"), g.s);
        let b = g.put_a(100, 300, 360, "A1");
        if wall {
            g.put_a(60, 700, 740, "A1");
        }
        g.tm("A1").sync_lock = sync;
        let far = g.put_v(300, 500, 540, "V2");
        let on = [0, 1, 2].map(|_| add_track(&mut g.p, s, TrackKind::Subtitle, None, "").unwrap());
        g.tm("S3").sync_lock = false;
        let mut sub = |t: usize, at: i64, n: i64, of: Id| {
            let id = add_subtitle(&mut g.p, s, Some(on[t]), f(at), f(n), "x").unwrap();
            link_captions(&mut g.p, s, &[(id, of)]).unwrap();
            id
        };
        // the last one lies over none of its clips either, and its track does not follow
        let (z, long, behind) = (sub(0, 85, 40, b), sub(1, 70, 110, far), sub(2, 90, 20, front));
        // closes 88 to 100
        let (_, stayed) = go(&mut g, |p, _| trim(p, s, a, false, f(-12), true, true));
        let at = |id: Id| (R24.to_frame(g.c(id).start), R24.to_frame(g.c(id).end()));
        let want = if stays { ((100, 160), (85, 125)) } else { ((88, 148), (85, 113)) };
        assert_eq!((at(b), at(z)), want, "{sync} {wall} {stayed:?}");
        assert_eq!((at(long), g.c(long).key_origin, at(far), at(behind)), ((70, 168), Time::ZERO, (288, 328), (90, 110)), "{sync} {wall}");
    }
}
/// The captions of an edited clip lie on a track with those of others: where these stay, so do their captions.
#[test]
fn captions_beside_an_edited_one_go_with_their_clips() {
    let mut g = Rig::new(R24);
    let (a, s) = (g.put_v(20, 100, 140, "V1"), g.s);
    let b = g.put_v(100, 300, 360, "V2");
    let x = add_subtitle(&mut g.p, s, None, f(20), f(30), "x").unwrap();
    let y = add_subtitle(&mut g.p, s, None, f(110), f(30), "y").unwrap();
    link_captions(&mut g.p, s, &[(x, a), (y, b)]).unwrap();
    // the head of the first one goes two frames earlier, and its caption with it; nothing else follows
    rippling(RippleOptions { tracks: RippleTracks::Only(vec![]) }, || trim(&mut g.p, s, a, true, f(-2), true, true)).unwrap();
    opens(&g.p);
    let at = |id: Id| (R24.to_frame(g.c(id).start), R24.to_frame(g.c(id).end()));
    assert_eq!((at(a), at(x), at(b), at(y)), ((20, 62), (20, 52), (100, 160), (110, 140)));
}
/// A move by insert cuts the caption over what it falls into; those behind it go with their clips, also where a clip does not follow.
#[test]
fn a_move_by_insert_under_captions() {
    let mut g = Rig::new(R24);
    let x = g.put_v(0, 0, 10, "V1");
    let (y, s) = (g.put_v(10, 300, 340, "V1"), g.s);
    let far = g.put_v(100, 500, 540, "V2");
    g.tm("V2").sync_lock = false;
    let sub = |g: &mut Rig, at: i64, n: i64, of: Id| {
        let id = add_subtitle(&mut g.p, s, None, f(at), f(n), "x").unwrap();
        link_captions(&mut g.p, s, &[(id, of)]).unwrap();
        id
    };
    let (over, last) = (sub(&mut g, 15, 30, y), sub(&mut g, 105, 20, far));
    // ten frames later: into y, ten frames of which are in front of it then
    let (_, _) = go(&mut g, |p, _| move_clips(p, s, &[x], f(10), 0, PlaceMode::Insert, false, true));
    g.is("V1 0-10@300 10-20@0 20-50@310 | V2 100-140@500 | S1 5-10 20-45 105-125");
    assert!(g.c(over).start == f(5) && g.c(last).start == f(105));
    let link = |t: &str, at: i64| g.track(t).at(f(at)).unwrap().1.link;
    assert!(link("S1", 6) == link("V1", 0) && link("S1", 30) == link("V1", 30) && link("V1", 0) != link("V1", 30));
}
/// What is pasted has the place that opens for it, whatever the captions there belong to.
#[test]
fn captions_make_room_for_captions_that_are_pasted() {
    let mut g = Rig::new(R24);
    let (a, b, s) = (g.put_v(0, 100, 120, "V1"), g.put_v(30, 300, 360, "V2"), g.s);
    let x = add_subtitle(&mut g.p, s, None, f(0), f(20), "x").unwrap();
    let y = add_subtitle(&mut g.p, s, None, f(40), f(20), "y").unwrap();
    link_captions(&mut g.p, s, &[(x, a), (y, b)]).unwrap();
    let load = copy_clips(&g.p, s, &[a, x]).unwrap();
    let (_, report) = rippling(RippleOptions { tracks: RippleTracks::Only(vec![]) }, || paste_clips(&mut g.p, s, &load, f(35), PlaceMode::Insert, 0)).unwrap();
    opens(&g.p);
    // (it is not over its clip any more, and that is said)
    assert_eq!((g.c(y).start, g.c(b).start, g.track("S1").clips.len(), report.stayed), (f(60), f(30), 3, vec![g.tid("S1")]));
}
/// Timelines that compositions show lie inside of each other too: a compound clip or a composition that would be too deep is refused, not made and then not shown.
#[test]
fn compositions_count_among_what_lies_inside() {
    // compound clips and compositions in turn, the one or the other first, and compositions alone
    for way in 0..3 {
        let mut g = Rig::new(R24);
        let s = g.s;
        let mut made = 0;
        for k in 0..20 {
            let mut ids: Vec<Id> = g.track("V1").clips.iter().map(|c| c.id).collect();
            if ids.is_empty() {
                ids.push(g.put_v(0, 100, 150, "V1"));
            }
            ids.push(g.put_v(0, 300 + k, 350 + k, "V2"));
            let was = g.p.clone();
            let r = if way < 2 && k % 2 == way { make_compound_with(&mut g.p, s, &ids, "x", true).map(drop) } else { comp_of_clips_with(&mut g.p, s, &ids, "x", true).map(drop) };
            if let Err(e) = r {
                assert!(g.p == was && format!("{e:#}").contains("deep at most"), "{e:#}");
                break;
            }
            made = k;
            if g.track("V1").clips.is_empty() {
                let c = g.track("V2").clips[0].id;
                move_clips(&mut g.p, s, &[c], Time::ZERO, -1, PlaceMode::Overwrite, false, false).unwrap();
            }
            opens(&g.p);
        }
        assert!((6..15).contains(&made), "{made}");
    }
}
