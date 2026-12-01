//! Compound clips, multicam, clipboard.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time { R24.from_frame(n) }
fn abc() -> (Rig, [(Id, Id); 3]) {
    let mut g = Rig::new(R24);
    let ids = [g.put(0, 100, 200), g.put(100, 300, 350), g.put(150, 600, 700)];
    (g, ids)
}

#[test]
fn compound_and_back() {
    let (mut g, [_, b, c]) = abc();
    let s = g.s;
    g.put_v(120, 900, 960, "V2");
    let top = g.track("V2").clips[0].id;
    let before = g.show();
    let (inner, clip) = make_compound(&mut g.p, s, &[b.0, b.1, c.0, c.1, top], "Scene").unwrap();
    g.is("V1 0-100@100 100-250@0 | A1 0-100@100 100-250@0");
    assert_eq!(show(&g.p, inner), "V1 0-50@300 50-150@600 | V2 20-80@900 | A1 0-50@300 50-150@600");
    let q = g.c(clip);
    assert_eq!((q.kind, q.name.as_str(), q.sequence), (ClipKind::Compound, "Scene", inner));
    assert_eq!(expand_linked(g.seq(), &[clip]).len(), 2);
    assert_eq!(handle_tail(&g.p, q), Time::ZERO);
    // part of it: trimmed compound clips decompose into what is visible
    trim(&mut g.p, s, clip, true, f(30), false, true).unwrap();
    trim(&mut g.p, s, clip, false, f(-90), false, true).unwrap();
    g.is("V1 0-100@100 130-160@30 | A1 0-100@100 130-160@30");
    decompose(&mut g.p, s, clip).unwrap();
    g.is("V1 0-100@100 130-150@330 150-160@600 | V2 130-160@910 | A1 0-100@100 130-150@330 150-160@600");
    // everything
    let (mut g, [_, b, c]) = abc();
    g.put_v(120, 900, 960, "V2");
    let top = g.track("V2").clips[0].id;
    let (_, clip) = make_compound(&mut g.p, s, &[b.0, b.1, c.0, c.1, top], "").unwrap();
    decompose(&mut g.p, s, clip).unwrap();
    g.is(&before);
    assert!(decompose(&mut g.p, s, b.0).is_err());
}
#[test]
fn compound_never_destroys_what_lies_between() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    let (_, v) = make_compound(&mut g.p, s, &[a.0, c.0], "x").unwrap();
    g.is("V1 100-150@300 | V2 0-250@0 | A1 0-100@100 100-150@300 150-250@600");
    assert_eq!(g.c(a.1).link, 0);
    g.p.clip_mut(s, v).unwrap().video.set_f(schemas::clip_video(), "opacity", 50.0).unwrap();
    assert!(decompose(&mut g.p, s, v).unwrap_err().to_string().contains("would be lost"));
    let _ = (b, v);
    // sound only
    let (q, v) = make_compound(&mut g.p, s, &[a.1], "sound").unwrap();
    assert_eq!((v, show(&g.p, q).as_str()), (0, "A1 0-100@100"));
    g.ok();
    let t = add_subtitle(&mut g.p, s, None, f(0), f(10), "x").unwrap();
    // subtitles alone, over all that is there
    let n = make_compound_with(&mut g.p, s, &[t], "", false).unwrap();
    assert_eq!((n.audio, show(&g.p, n.timeline).as_str()), (0, "S1 0-10"));
    assert_eq!(g.seq().track_label(g.seq().find(n.video).unwrap().0.id), "V3", "over V2");
    decompose(&mut g.p, s, n.video).unwrap();
    assert_eq!(g.seq().subs[0].clips.len(), 1);
    g.ok();
}
#[test]
fn decompose_keeps_the_stacking_order() {
    let mut g = Rig::new(R24);
    let s = g.s;
    let (a, b) = (g.put_v(0, 0, 100, "V1"), g.put_v(0, 200, 300, "V2"));
    let (_, v) = make_compound(&mut g.p, s, &[a, b], "").unwrap();
    g.put_v(20, 500, 520, "V2");
    g.is("V1 0-100@0 | V2 20-40@500");
    decompose(&mut g.p, s, v).unwrap();
    g.is("V1 0-100@0 | V2 0-100@200 | V3 20-40@500");
}
#[test]
fn a_timeline_cannot_contain_itself() {
    let (mut g, [a, _, _]) = abc();
    let s = g.s;
    let (inner, _) = make_compound(&mut g.p, s, &[a.0], "x").unwrap();
    let src = |q: Id| SourceSpec { kind: ClipKind::Compound, sequence: q, ..Default::default() };
    for (into, q) in [(s, s), (inner, s), (inner, inner)] {
        assert!(place(&mut g.p, into, &src(q), PlaceMode::Append, Time::ZERO, None, None, None).unwrap_err().to_string().contains("contain itself"));
    }
    g.p.uuid = "home".into();
    let copied = copy_clips(&g.p, s, &[g.track("V1").clips[0].id]).unwrap();
    assert!(paste_clips(&mut g.p, inner, &copied, f(500), PlaceMode::Overwrite, 0).unwrap_err().to_string().contains("contain itself"));
    let empty = new_sequence(&mut g.p, "e", R24, 1920, 1080, 1, 1).unwrap();
    assert!(place(&mut g.p, s, &src(empty), PlaceMode::Append, Time::ZERO, None, None, None).unwrap_err().to_string().contains("empty"));
    g.ok();
}
#[test]
fn multicam() {
    let mut g = Rig::new(R24);
    let (m1, m2, m3) = (footage(&mut g.p, R24, 500, 1), footage(&mut g.p, FrameRate::new(30000, 1001), 900, 2), song(&mut g.p, 30.0));
    let off = [Time::from_secs(10.0), Time::from_secs(8.51), Time::from_secs(9.0)];
    let mc = make_multicam(&mut g.p, &[m1, m2, m3], &off, "", R24).unwrap();
    let q = g.p.sequences[&mc].clone();
    assert!(q.multicam && q.video.len() == 3 && q.audio.len() == 3 && q.video[2].clips.is_empty());
    for (i, o) in off.iter().enumerate() {
        for c in q.video[i].clips.iter().chain(&q.audio[i].clips) {
            // content is exactly where the clock says
            assert_eq!(c.source_time(c.start), c.start - (*o - off[1]));
            assert_eq!(R24.snap(c.start), c.start);
        }
    }
    let s = g.s;
    let x = place(&mut g.p, s, &SourceSpec { kind: ClipKind::Multicam, sequence: mc, ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let v = x.video[0];
    switch_angle(&mut g.p, s, v, f(100), 1, true).unwrap();
    switch_angle(&mut g.p, s, v, f(0), 2, true).unwrap();
    let t = g.track("V1").clips.clone();
    assert_eq!((t.len(), t[0].angle, t[1].angle, t[1].start), (2, 2, 1, f(100)));
    let a = g.track("A1").clips.clone();
    assert!(a.len() == 2 && a[1].angle == 0 && a[1].link == t[1].link, "the sound is cut along but keeps its angle");
    switch_angle(&mut g.p, s, t[1].id, f(0), 0, false).unwrap();
    assert!(switch_angle(&mut g.p, s, v, f(0), 3, false).is_err() && switch_angle(&mut g.p, s, v, f(500), 1, true).is_err());
    // angles follow their track
    let first = q.video[0].id;
    move_track(&mut g.p, mc, first, 2).unwrap();
    let angles = |g: &Rig| g.track("V1").clips.iter().map(|c| c.angle).collect::<Vec<_>>();
    assert_eq!(angles(&g), [1, 2]);
    remove_track(&mut g.p, mc, first).unwrap();
    assert_eq!(angles(&g), [1, 1]);
    g.ok();
    assert!(make_multicam(&mut g.p, &[m1], &[], "", R24).is_err() && make_multicam(&mut g.p, &[], &[], "", R24).is_err());
}
// ------------------------------------------------------------------ clipboard
#[test]
fn copy_and_paste_keep_the_layout() {
    let (mut g, [a, b, _]) = abc();
    let s = g.s;
    let payload = copy_clips(&g.p, s, &[a.0, a.1, b.0, b.1]).unwrap();
    assert_eq!(payload["pounce"], "clips");
    let ids = paste_clips(&mut g.p, s, &payload, f(300), PlaceMode::Overwrite, 0).unwrap();
    g.is("V1 0-100@100 100-150@300 150-250@600 300-400@100 400-450@300 | A1 0-100@100 100-150@300 150-250@600 300-400@100 400-450@300");
    assert_eq!(ids.len(), 4);
    assert!(g.c(ids[0]).link == g.c(ids[2]).link && g.c(ids[0]).link != g.c(a.0).link && g.c(ids[0]).link != 0);
    paste_clips(&mut g.p, s, &payload, f(50), PlaceMode::Insert, 0).unwrap();
    g.ok();
    assert!(g.show().starts_with("V1 0-50@100 50-150@100 150-200@300 200-250@150 250-300@300 300-400@600"), "{}", g.show());
    let (mut g, _) = abc();
    paste_clips(&mut g.p, s, &payload, f(60), PlaceMode::PlaceOnTop, 0).unwrap();
    g.is("V1 0-100@100 100-150@300 150-250@600 | V2 60-160@100 160-210@300 | A1 0-100@100 100-150@300 150-250@600 | A2 60-160@100 160-210@300");
    let (mut g, _) = abc();
    paste_clips(&mut g.p, s, &payload, f(0), PlaceMode::Append, 0).unwrap();
    assert!(g.show().contains("250-350@100 350-400@300 |"));
    paste_clips(&mut g.p, s, &payload, f(0), PlaceMode::Overwrite, 3).unwrap();
    assert!(g.show().contains("V4 0-100@100 100-150@300") && g.show().contains("A4 0-100@100"));
    for (p, mode, d) in [(&payload, PlaceMode::Overwrite, -1), (&payload, PlaceMode::Replace, 0), (&serde_json::json!({"x": 1}), PlaceMode::Overwrite, 0)] {
        let before = g.p.clone();
        assert!(paste_clips(&mut g.p, s, p, f(0), mode, d).is_err());
        assert!(before == g.p);
    }
    g.tm("V1").locked = true;
    assert!(paste_clips(&mut g.p, s, &payload, f(0), PlaceMode::Overwrite, 0).is_err() && copy_clips(&g.p, s, &[1, 2, 3]).is_err());
    g.ok();
}
#[test]
fn paste_into_another_project() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    g.p.uuid = "one".into();
    let (_, v) = make_compound(&mut g.p, s, &[b.0, b.1], "Nested").unwrap();
    let sound = g.track("A1").clips[1].id;
    mutate_grade(&mut g.p, s, a.0, |x| { x.name = "look".into(); Ok(()) }).unwrap();
    let payload = copy_clips(&g.p, s, &[a.0, a.1, v, sound, c.0]).unwrap();
    let text = payload.to_string();
    let payload: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut q = Project { uuid: "two".into(), ..Default::default() };
    q.next_id = 500;
    let t = new_sequence(&mut q, "other", FrameRate::new(30000, 1001), 1920, 1080, 1, 1).unwrap();
    for _ in 0..2 { paste_clips(&mut q, t, &payload, Time::ZERO, PlaceMode::Append, 0).unwrap(); }
    assert!(pn_model::validate::validate(&q).is_empty(), "{:?}", pn_model::validate::validate(&q));
    assert_eq!((q.media.len(), q.sequences.len()), (1, 3), "media is recognised, each paste brings its own nested timeline");
    let n = q.sequences.values().find(|s| s.name == "Nested").unwrap();
    assert_eq!(n.tracks().flat_map(|t| &t.clips).filter(|c| q.media.contains_key(&c.media)).count(), 2);
    assert_eq!(q.sequences[&t].video[0].clips[0].grade.as_ref().unwrap().name, "look");
    // back home everything is reused
    let n = (g.p.media.len(), g.p.sequences.len());
    paste_clips(&mut g.p, s, &payload, f(900), PlaceMode::Overwrite, 0).unwrap();
    assert_eq!((g.p.media.len(), g.p.sequences.len()), n);
    g.ok();
}
#[test]
fn damaged_payloads_are_rejected() {
    let (mut g, [a, _, _]) = abc();
    let s = g.s;
    let good = copy_clips(&g.p, s, &[a.0]).unwrap();
    for (key, v) in [("dur", serde_json::json!(-5)), ("media", serde_json::json!(4711)), ("speed", serde_json::json!(-3.0)), ("start", serde_json::json!(i64::MAX - 5)), ("src_in", serde_json::json!(-1_000_000_000_000i64)), ("fade_in", serde_json::json!(-7))] {
        let mut bad = good.clone();
        bad["clips"][0]["clip"][key] = v;
        let before = g.p.clone();
        assert!(paste_clips(&mut g.p, s, &bad, f(900), PlaceMode::Overwrite, 0).is_err(), "{key} was accepted");
        assert!(before == g.p, "{key}");
    }
    let mut bad = good.clone();
    bad["clips"] = serde_json::json!([]);
    assert!(paste_clips(&mut g.p, s, &bad, f(900), PlaceMode::Overwrite, 0).is_err());
    paste_clips(&mut g.p, s, &good, f(900), PlaceMode::Overwrite, 0).unwrap();
    g.ok();
}
#[test]
fn attributes() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    let cv = schemas::clip_video();
    {
        let x = g.p.clip_mut(s, a.0).unwrap();
        x.video.set_f(cv, "opacity", 40.0).unwrap();
        x.video.add_key(cv, "rotation", Keyframe::new(f(5), 10.0)).unwrap();
        x.fx.push(Effect::new(700_001, "glow"));
        x.speed = 2.0;
        g.p.clip_mut(s, a.1).unwrap().audio.set_f(schemas::clip_audio(), "volume", -6.0).unwrap();
        g.p.next_id = 800_000;
    }
    mutate_grade(&mut g.p, s, a.0, |x| {
        x.name = "look".into();
        x.pipeline.look = "builtin:x".into();
        let mut w = Window { id: 700_003, ..Default::default() };
        w.params.add_key(schemas::window(), "softness", Keyframe::new(f(9), 0.5))?;
        let mut n = Node { id: 700_002, windows: vec![w], ..Default::default() };
        n.params.add_key(schemas::node(), "exposure", Keyframe::new(f(7), 1.0))?;
        (x.nodes, x.output) = (vec![n], 700_002);
        Ok(())
    }).unwrap();
    g.p.clip_mut(s, b.0).unwrap().key_origin = f(50);
    let payload = copy_clips(&g.p, s, &[a.0, a.1]).unwrap();
    let all = PasteAttrs { grade: true, transform: true, fx: true, audio: true, afx: true, speed: true, pipeline: false, title_style: true };
    for _ in 0..2 { paste_attributes(&mut g.p, s, &payload, &[b.0, b.1], &all).unwrap(); }
    let (x, y) = (g.c(b.0), g.c(b.1));
    assert_eq!((x.video.float(cv, "opacity", Time::ZERO), x.fx.len(), x.speed, x.dur, y.speed), (40.0, 1, 2.0, f(50), 1.0));
    assert_eq!(x.video.keys("rotation").unwrap()[0].t, f(55), "keys keep their distance from the head");
    assert!(x.fx[0].id != 700_001 && x.grade.as_ref().unwrap().name == "look" && x.grade.as_ref().unwrap().pipeline.look.is_empty());
    let n = &x.grade.as_ref().unwrap().nodes[0];
    assert_eq!((n.params.keys("exposure").unwrap()[0].t, n.windows[0].params.keys("softness").unwrap()[0].t), (f(57), f(59)), "those of nodes and windows too");
    assert_eq!(y.audio.float(schemas::clip_audio(), "volume", Time::ZERO), -6.0);
    paste_attributes(&mut g.p, s, &payload, &[c.0], &PasteAttrs { pipeline: true, ..Default::default() }).unwrap();
    assert!(g.c(c.0).grade.as_ref().unwrap().pipeline.look == "builtin:x" && g.c(c.0).video.is_empty());
    let sound = copy_clips(&g.p, s, &[a.1]).unwrap();
    assert!(paste_attributes(&mut g.p, s, &sound, &[c.0], &all).unwrap_err().to_string().contains("no video"));
    g.ok();
}

/// A clip that is in a group takes the group along; where one of that name has another look, or none, it is another group: what is pasted looks as it did.
#[test]
fn a_group_of_another_look_is_another_group() {
    let look = |e: f32| {
        let mut n = Node { id: 1, ..Default::default() };
        n.params.set_f(schemas::node(), "exposure", e).unwrap();
        std::sync::Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() })
    };
    for (pre, post) in [(Some(1.0), None), (None, Some(-1.0)), (Some(1.0), Some(-1.0))] {
        for (name, there_pre, there_post, same) in [("Day", pre, post, true), ("Day", None, None, false), ("Day", pre.map(|e| e * 2.0), post, pre.is_none()), ("Day", post, pre, false), ("Night", pre, post, false)] {
            let (mut g, [a, ..]) = abc();
            let s = g.s;
            g.p.next_id = 900_000;
            g.p.groups.push(GradeGroup { id: 800_000, name: "Day".into(), pre: pre.map(look), post: post.map(look), ..Default::default() });
            g.p.clip_mut(s, a.0).unwrap().group = 800_000;
            let payload = copy_clips(&g.p, s, &[a.0]).unwrap();
            let (mut h, _) = abc();
            (h.p.uuid, h.p.next_id) = ("another".into(), 900_000);
            h.p.groups.push(GradeGroup { id: 810_000, name: name.into(), pre: there_pre.map(look), post: there_post.map(look), ..Default::default() });
            let s = h.s;
            let new = paste_clips(&mut h.p, s, &payload, f(400), PlaceMode::Overwrite, 0).unwrap();
            let c = new.iter().map(|i| h.c(*i)).find(|c| c.group != 0).unwrap();
            assert_eq!(c.group == 810_000, same, "{pre:?} {post:?} into {name} {there_pre:?} {there_post:?}");
            let e = |g: &Option<std::sync::Arc<Grade>>| g.as_ref().map(|g| g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO));
            let x = h.p.groups.iter().find(|x| x.id == c.group).unwrap();
            assert_eq!((e(&x.pre), e(&x.post), x.name.as_str()), (pre, post, "Day"));
        }
    }
}
// ------------------------------------------------------------------ V-6, N3: what lies beside
fn solid(g: &mut Rig, track: &str, at: i64, n: i64) -> Id {
    let (id, t) = (g.p.new_id(), g.tid(track));
    let c = Clip { id, kind: ClipKind::Generator, generator: "solid".into(), start: f(at), dur: f(n), ..Default::default() };
    let t = g.p.track_mut(g.s, t).unwrap();
    let i = t.clips.partition_point(|x| x.start < c.start);
    t.clips.insert(i, std::sync::Arc::new(c));
    id
}
fn dissolve(n: i64) -> Option<Transition> {
    Some(Transition { dur: f(n), align: 0.0, ..Default::default() })
}
/// A transition from nothing stays one: where the compound clip would lie beside another clip it stays inside.
#[test]
fn a_transition_from_nothing_does_not_get_a_neighbour() {
    let mut g = Rig::new(R24);
    let s = g.s;
    g.put_v(0, 0, 10, "V2");
    let first = g.track("V2").clips[0].id;
    remove_clips(&mut g.p, s, &[first], false, false).unwrap();
    solid(&mut g, "V1", 0, 50);
    let (low, x) = (solid(&mut g, "V1", 60, 40), solid(&mut g, "V2", 50, 40));
    g.p.clip_mut(s, x).unwrap().head = dissolve(6);
    let n = make_compound_with(&mut g.p, s, &[low, x], "C", false).unwrap();
    let (t, i, c) = g.seq().find(n.video).map(|(t, i, c)| (t.clone(), i, c.clone())).unwrap();
    assert!(c.head.is_none() || t.adjacent_prev(i).is_none(), "{}", g.show());
    let inner = g.p.seq(n.timeline).unwrap();
    assert!(c.head.is_some() != inner.video[1].clips[0].head.is_some());
    g.ok();
}
/// And one of a clip beside it: it does not come out of the compound clip.
#[test]
fn a_transition_beside_it_does_not_get_a_neighbour() {
    let mut g = Rig::new(R24);
    let s = g.s;
    g.put_v(0, 0, 10, "V2");
    let first = g.track("V2").clips[0].id;
    remove_clips(&mut g.p, s, &[first], false, false).unwrap();
    let (low, x) = (solid(&mut g, "V1", 50, 30), solid(&mut g, "V2", 60, 40));
    let next = solid(&mut g, "V1", 100, 50);
    g.p.clip_mut(s, next).unwrap().head = dissolve(6);
    let n = make_compound_with(&mut g.p, s, &[low, x], "C", false).unwrap();
    let (t, i, _) = g.seq().find(next).unwrap();
    assert!(t.adjacent_prev(i).is_none() && n.differs.is_empty(), "{}", g.show());
    g.ok();
}
