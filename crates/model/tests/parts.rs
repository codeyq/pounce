//! What a cut leaves of a fade, of an animation and of a transition; what trims on purpose do with it; how it is written.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::*;
use serde_json::json;

fn f(n: i64) -> Time {
    R24.from_frame(n)
}
/// Fades of a clip in frames: shown, before it, behind it.
fn fades(g: &Rig, id: Id) -> [(i64, i64, i64); 2] {
    let c = g.c(id);
    let n = |t: Time| R24.to_frame_round(t);
    [(n(c.fade_in), n(c.fade_in_part.before), n(c.fade_in_part.after)), (n(c.fade_out), n(c.fade_out_part.before), n(c.fade_out_part.after))]
}
/// One clip of frames 50 to 150, source 300 to 400, with fades of 40 and 30 frames.
fn one() -> (Rig, Id) {
    let mut g = Rig::new(R24);
    let id = g.put_v(50, 300, 400, "V1");
    let s = g.s;
    let c = g.p.clip_mut(s, id).unwrap();
    (c.fade_in, c.fade_out) = (f(40), f(30));
    (g, id)
}
fn cut(g: &mut Rig, at: i64) -> Id {
    let s = g.s;
    split(&mut g.p, s, f(at), &[], true).unwrap()[0]
}
#[test]
fn a_cut_leaves_both_their_part() {
    let (mut g, l) = one();
    let r = cut(&mut g, 60);
    assert_eq!((fades(&g, l), fades(&g, r)), ([(10, 0, 30), (0, 0, 0)], [(30, 10, 0), (30, 0, 0)]));
    let r2 = cut(&mut g, 135);
    assert_eq!((fades(&g, r), fades(&g, r2)), ([(30, 10, 0), (15, 0, 15)], [(0, 0, 0), (15, 15, 0)]));
    // a cut in a part
    let m = cut(&mut g, 70);
    assert_eq!((fades(&g, r), fades(&g, m)), ([(10, 10, 20), (0, 0, 0)], [(20, 20, 0), (15, 0, 15)]));
    g.ok();
    // joined it is what it was
    let s = g.s;
    for x in [l, l, l] {
        join_through(&mut g.p, s, x).unwrap();
    }
    g.ok();
    let (o, _) = one();
    assert_eq!(g.c(l), o.c(l));
    assert_eq!(g.track("V1").clips.len(), 1);
}
#[test]
fn a_trim_on_purpose_keeps_a_whole_fade_at_its_edge_and_a_part_at_its_content() {
    let s = |g: &Rig| g.s;
    // the beginning of a whole fade goes with the edge; what is not there any more is behind it
    let (mut g, l) = one();
    let r = cut(&mut g, 60);
    let q = s(&g);
    trim(&mut g.p, q, l, true, f(4), false, false).unwrap();
    assert_eq!(fades(&g, l)[0], (6, 0, 34));
    trim(&mut g.p, q, l, true, f(-4), false, false).unwrap();
    assert_eq!(fades(&g, l)[0], (10, 0, 30));
    // of a part the content decides: later is later in the fade, earlier is earlier in it, before its beginning it is whole
    trim(&mut g.p, q, r, true, f(5), false, false).unwrap();
    assert_eq!(fades(&g, r)[0], (25, 15, 0));
    trim(&mut g.p, q, r, true, f(40), false, false).unwrap();
    assert_eq!(fades(&g, r)[0], (0, 0, 0));
    let (mut g, l) = one();
    let r = cut(&mut g, 60);
    remove_clips(&mut g.p, q, &[l], false, true).unwrap();
    trim(&mut g.p, q, r, true, f(-6), false, false).unwrap();
    assert_eq!(fades(&g, r)[0], (36, 4, 0));
    trim(&mut g.p, q, r, true, f(-14), false, false).unwrap();
    assert_eq!((fades(&g, r)[0], g.c(r).start), ((40, 0, 0), f(40)));
    // the left part, made longer, shows on
    let (mut g, l) = one();
    let r = cut(&mut g, 60);
    remove_clips(&mut g.p, q, &[r], false, true).unwrap();
    trim(&mut g.p, q, l, false, f(20), false, false).unwrap();
    assert_eq!(fades(&g, l)[0], (30, 0, 10));
    trim(&mut g.p, q, l, false, f(20), false, false).unwrap();
    assert_eq!(fades(&g, l)[0], (40, 0, 0));
    // a fade-out in the same way, from the other side
    let (mut g, l) = one();
    let r = cut(&mut g, 135);
    remove_clips(&mut g.p, q, &[r], false, true).unwrap();
    trim(&mut g.p, q, l, false, f(-5), false, false).unwrap();
    assert_eq!(fades(&g, l)[1], (10, 0, 20));
    trim(&mut g.p, q, l, false, f(30), false, false).unwrap();
    assert_eq!(fades(&g, l)[1], (30, 0, 0));
    g.ok();
}
#[test]
fn what_carves_leaves_what_it_does_not_reach() {
    let (mut g, l) = one();
    let s = g.s;
    lift(&mut g.p, s, f(60), f(130), &[]).unwrap();
    let r = g.track("V1").clips[1].id;
    assert_eq!((fades(&g, l), fades(&g, r)), ([(10, 0, 30), (0, 0, 0)], [(0, 0, 0), (20, 10, 0)]));
    g.is("V1 50-60@300 130-150@380");
    // an overwrite of the beginning and of the end
    let (mut g, l) = one();
    let s = g.s;
    let m = g.m;
    for (a, n) in [(40, 20), (140, 20)] {
        place(&mut g.p, s, &SourceSpec { want_audio: false, ..range(m, R24, 0, n) }, PlaceMode::Overwrite, f(a), None, None, None).unwrap();
    }
    assert_eq!(fades(&g, l), [(30, 10, 0), (20, 0, 10)]);
    g.ok();
}
/// A transition that a cut falls into goes on in the next part. What the parts are not any more is not looked at: without the second part the
/// first one has as much of it as it is long.
#[test]
fn a_transition_reaches_over_the_parts_of_a_clip() {
    let mut g = Rig::new(R24);
    let (a, b) = (g.put_v(0, 300, 400, "V1"), g.put_v(100, 600, 700, "V1"));
    let s = g.s;
    g.p.clip_mut(s, b).unwrap().head = Some(Transition { kind: "cross_dissolve".into(), dur: f(40), align: 0.5, ..Default::default() });
    g.p.clip_mut(s, b).unwrap().tail = Some(Transition { kind: "cross_dissolve".into(), dur: f(30), ..Default::default() });
    g.ok();
    let (a2, b2, b3) = (cut(&mut g, 90), cut(&mut g, 110), cut(&mut g, 190));
    g.ok();
    let head = |g: &Rig, c: Id| g.c(c).head.as_ref().map(|h| R24.to_frame(h.dur));
    let tail = |g: &Rig, c: Id| g.c(c).tail.as_ref().map(|h| R24.to_frame(h.dur));
    assert_eq!((head(&g, b), head(&g, a2), head(&g, b2)), (Some(40), None, None));
    assert_eq!((tail(&g, b), tail(&g, b3)), (None, Some(30)));
    // what is asked for over the parts is measured over all of them: 100 frames, of which the head has 20
    let mut h = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    set_transition(&mut h.p, s, b3, false, Some(Transition { kind: "cross_dissolve".into(), dur: f(90), ..Default::default() })).unwrap();
    assert_eq!(tail(&h, b3), Some(80));
    h.ok();
    // joined again
    let mut h = Rig { p: g.p.clone(), s: g.s, m: g.m, r: g.r };
    for l in [a, b, b] {
        join_through(&mut h.p, s, l).unwrap();
    }
    assert_eq!((head(&h, b), tail(&h, b), h.track("V1").clips.len()), (Some(40), Some(30), 2));
    // one of the parts goes
    remove_clips(&mut g.p, s, &[b2], false, true).unwrap();
    assert_eq!((head(&g, b), tail(&g, b3)), (Some(20), Some(10)));
    g.ok();
}
#[test]
fn the_life_of_a_title_goes_on() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let src = SourceSpec { kind: ClipKind::Title, src_in: Some(f(0)), src_out: Some(f(100)), ..Default::default() };
    let id = place(&mut g.p, s, &src, PlaceMode::Overwrite, f(50), None, None, None).unwrap().video[0];
    let life = |g: &Rig, c: Id| (R24.to_frame(g.c(c).life.before), R24.to_frame(g.c(c).life.after));
    let r = cut(&mut g, 80);
    assert_eq!((life(&g, id), life(&g, r)), ((0, 70), (30, 0)));
    let m = cut(&mut g, 100);
    assert_eq!((life(&g, r), life(&g, m)), ((30, 50), (50, 0)));
    // the end that is trimmed on purpose is the end; the other parts keep theirs
    trim(&mut g.p, s, m, false, f(10), false, false).unwrap();
    assert_eq!((life(&g, m), g.c(m).life_run()), ((50, 0), (f(50), f(110))));
    // into it and out of it again
    trim(&mut g.p, s, m, true, f(10), false, false).unwrap();
    assert_eq!(life(&g, m), (60, 0));
    trim(&mut g.p, s, m, true, f(-10), false, false).unwrap();
    assert_eq!(life(&g, m), (50, 0));
    // a part whose end was trimmed on purpose is not the rest of the other one any more
    assert!(join_through(&mut g.p, s, r).is_err());
    trim(&mut g.p, s, m, false, f(-10), false, false).unwrap();
    join_through(&mut g.p, s, r).unwrap();
    assert_eq!((life(&g, r), g.c(r).dur), ((30, 0), f(70)));
    // a plain picture has none
    let v = g.put_v(300, 0, 50, "V1");
    let w = cut(&mut g, 320);
    assert_eq!((life(&g, v), life(&g, w)), ((0, 0), (0, 0)));
    g.ok();
}
#[test]
fn it_is_written_where_it_is_and_nowhere_else() {
    let (mut g, l) = one();
    let text = project_bytes(&g.p, None).unwrap();
    assert!(["fade_in_part", "fade_out_part", "life"].iter().all(|w| !text.contains(&format!("\"{w}\""))));
    cut(&mut g, 60);
    let text = project_bytes(&g.p, None).unwrap();
    let q = project_from_str(&text, None).unwrap();
    assert!(q.sequences == g.p.sequences && text.matches("\"fade_in_part\"").count() == 2 && !text.contains("\"fade_out_part\""), "{text}");
    // what does not fit is mended and said
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let path = |v: &mut serde_json::Value, id: Id| -> Option<serde_json::Value> {
        fn find(v: &mut serde_json::Value, id: Id) -> Option<&mut serde_json::Value> {
            if v.get("id").is_some_and(|x| *x == json!(id)) && v.get("fade_in").is_some() {
                return Some(v);
            }
            match v {
                serde_json::Value::Object(o) => o.values_mut().find_map(|x| find(x, id)),
                serde_json::Value::Array(l) => l.iter_mut().find_map(|x| find(x, id)),
                _ => None,
            }
        }
        let c = find(v, id)?;
        c["fade_in_part"]["before"] = json!(-5);
        c["fade_in_part"]["after"] = json!(i64::MAX);
        Some(c.clone())
    };
    assert!(path(&mut v, l).is_some());
    let p = project_from_str(&v.to_string(), None).unwrap();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    assert!(p.foreign.repairs().iter().any(|n| n.contains("fades")), "{:?}", p.foreign.repairs());
}
/// Cut again and again, and trimmed on the way: no fade is longer than its clip, and none grows.
#[test]
fn parts_never_grow_out_of_their_clip() {
    let (mut g, _) = one();
    let s = g.s;
    for k in 0..40i64 {
        let t = 51 + (k * 37) % 98;
        let _ = split(&mut g.p, s, f(t), &[], true);
        if k % 5 == 4 {
            let n = g.track("V1").clips.len();
            let c = g.track("V1").clips[(k as usize * 3) % n].clone();
            let _ = trim(&mut g.p, s, c.id, k % 2 == 0, f(k % 7 - 3), k % 3 == 0, false);
        }
        g.ok();
        for c in &g.track("V1").clips {
            assert!(c.fade_in + c.fade_out <= c.dur && c.fade_in_run().1 <= f(40) && c.fade_out_run().1 <= f(30), "{k}: {c:?}");
        }
    }
}
/// What is shorter than a frame of the timeline that it is pasted into, and has another clip behind it, is refused with that reason.
#[test]
fn clips_that_are_shorter_than_a_frame_there_are_named() {
    let mut g = Rig::new(FrameRate::new(25, 1));
    let ids: Vec<Id> = (0..3).map(|k| g.put_v(k, 100 + k * 50, 101 + k * 50, "V1")).collect();
    let load = copy_clips(&g.p, g.s, &ids).unwrap();
    let slow = new_sequence(&mut g.p, "slow", FrameRate::new(25, 2), 1920, 1080, 2, 2).unwrap();
    let was = g.p.clone();
    let e = paste_clips(&mut g.p, slow, &load, Time::ZERO, PlaceMode::Overwrite, 0).unwrap_err().to_string();
    assert!(e.contains("shorter than a frame of this timeline (0.080000 s at 12.5 frames a second)") && !e.contains("damaged"), "{e}");
    assert!(g.p == was);
    // one alone is as long as a frame there
    let one = copy_clips(&g.p, g.s, &ids[..1]).unwrap();
    let made = paste_clips(&mut g.p, slow, &one, Time::ZERO, PlaceMode::Overwrite, 0).unwrap();
    assert_eq!(g.p.sequences[&slow].clip(made[0]).unwrap().dur, FrameRate::new(25, 2).frame_dur());
    // what is damaged is said to be
    let mut bad = load.clone();
    bad["clips"][1]["clip"]["start"] = bad["clips"][0]["clip"]["start"].clone();
    assert!(paste_clips(&mut g.p, slow, &bad, Time::ZERO, PlaceMode::Overwrite, 0).unwrap_err().to_string().contains("damaged clipboard: overlapping"));
}
/// What counts in the length of a clip counts in that of the whole: fitted templates and expressions.
#[test]
fn templates_and_expressions_count_in_the_whole() {
    use pn_model::links;
    let mut g = Rig::new(R24);
    let s = g.s;
    let (comp, id) = (g.p.new_id(), g.p.new_id());
    let t = Comp { id: comp, duration: f(200), intro: f(30), outro: f(20), ..Default::default() };
    g.p.comps.insert(comp, std::sync::Arc::new(t));
    g.tm("V1").clips.push(std::sync::Arc::new(Clip { id, kind: ClipKind::Comp, comp, start: f(10), dur: f(100), ..Default::default() }));
    let whole = g.c(id).clone();
    let r = cut(&mut g, 60);
    for n in 10..110 {
        let c = if n < 60 { g.c(id) } else { g.c(r) };
        assert_eq!(links::comp_clock(&g.p, c, f(n)), links::comp_clock(&g.p, &whole, f(n)), "{n}");
    }
    let v = g.put_v(300, 0, 100, "V1");
    let set = &mut g.p.clip_mut(s, v).unwrap().video;
    set.set_link(schemas::clip_video(), "opacity", "duration * 10 + time").unwrap();
    let at = |g: &Rig, c: Id, n: i64| links::resolved(&g.p, g.seq(), g.c(c), f(n)).unwrap().0.video.float(schemas::clip_video(), "opacity", g.c(c).local_time(f(n)));
    let was: Vec<f32> = (300..400).map(|n| at(&g, v, n)).collect();
    assert!((was[0] - 100.0 / 24.0 * 10.0).abs() < 1.0, "{}", was[0]);
    let w = cut(&mut g, 340);
    let now: Vec<f32> = (300..400).map(|n| at(&g, if n < 340 { v } else { w }, n)).collect();
    assert_eq!(was, now);
}
/// What comes out of a part of a compound clip has no transition of an edge that is not in there, also none that is off.
#[test]
fn a_part_of_a_compound_holds_what_is_in_it() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let (a, b) = (g.put_v(0, 300, 400, "V1"), g.put_v(100, 600, 700, "V1"));
    g.p.clip_mut(s, b).unwrap().head = Some(Transition { kind: "cross_dissolve".into(), dur: f(20), off: true, ..Default::default() });
    g.p.clip_mut(s, b).unwrap().fade_out = f(60);
    let (_, c) = make_compound(&mut g.p, s, &[a, b], "c").unwrap();
    let right = cut(&mut g, 150);
    decompose(&mut g.p, s, right).unwrap();
    let x = g.track("V1").clips[1].clone();
    assert!((x.start, x.head.is_none(), x.kind) == (f(150), true, ClipKind::Media), "{x:?}");
    assert_eq!(fades(&g, x.id)[1], (50, 10, 0));
    // the left part has it
    decompose(&mut g.p, s, c).unwrap();
    assert!(g.track("V1").clips.iter().any(|x| x.start == f(100) && x.head.as_ref().is_some_and(|h| h.off && h.dur == f(20))));
    g.ok();
}
