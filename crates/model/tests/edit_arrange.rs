//! Removing, moving, cutting, joining, ranges and gaps.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::sync::Arc;

/// V1+A1: A [0,100) B [100,150) C [150,250); source frames 0, 300, 600.
fn abc() -> (Rig, [(Id, Id); 3]) {
    let mut g = Rig::new(R24);
    let ids = [g.put(0, 0, 100), g.put(100, 300, 350), g.put(150, 600, 700)];
    (g, ids)
}
const ABC: &str = "V1 0-100@0 100-150@300 150-250@600 | A1 0-100@0 100-150@300 150-250@600";

// ------------------------------------------------------------------ remove
#[test]
fn delete_leaves_a_gap_or_ripples() {
    let (mut g, [_, b, _]) = abc();
    let s = g.s;
    remove_clips(&mut g.p, s, &[b.0], false, true).unwrap();
    g.is("V1 0-100@0 150-250@600 | A1 0-100@0 150-250@600");
    let (mut g, [_, b, _]) = abc();
    remove_clips(&mut g.p, g.s, &[b.0], true, true).unwrap();
    g.is("V1 0-100@0 100-200@600 | A1 0-100@0 100-200@600");
    let (mut g, [a, _, c]) = abc();
    remove_clips(&mut g.p, g.s, &[a.0, c.0], true, true).unwrap();
    g.is("V1 0-50@300 | A1 0-50@300");
}
#[test]
fn deleting_one_half_of_a_pair_unlinks_the_other() {
    let (mut g, [_, b, _]) = abc();
    let s = g.s;
    remove_clips(&mut g.p, s, &[b.1], false, false).unwrap();
    g.is("V1 0-100@0 100-150@300 150-250@600 | A1 0-100@0 150-250@600");
    assert_eq!(g.c(b.0).link, 0);
    g.tm("V1").locked = true;
    assert!(remove_clips(&mut g.p, s, &[b.0], false, true).unwrap_err().to_string().contains("locked"));
    assert!(remove_clips(&mut g.p, s, &[424242], false, true).unwrap_err().to_string().contains("no clip with id 424242"));
}
#[test]
fn ripple_delete_moves_what_begins_later() {
    let (mut g, [_, b, _]) = abc();
    g.put_v(120, 900, 920, "V2"); // inside the removed time
    g.put_v(180, 950, 980, "V2"); // behind it
    let (music, s) = (g.put_a(0, 0, 250, "A2"), g.s);
    add_marker(&mut g.p, s, Marker { t: R24.from_frame(125), ..Default::default() }).unwrap();
    add_marker(&mut g.p, s, Marker { t: R24.from_frame(90), dur: R24.from_frame(100), ..Default::default() }).unwrap();
    remove_clips(&mut g.p, s, &[b.0], true, true).unwrap();
    g.is("V1 0-100@0 100-200@600 | V2 120-140@900 180-210@950 | A1 0-100@0 100-200@600 | A2 0-250@0");
    assert_eq!(g.c(music).end(), g.f(250));
    let marks: Vec<(i64, i64)> = g.seq().markers.iter().map(|m| (R24.to_frame(m.t), R24.to_frame(m.dur))).collect();
    assert_eq!(marks, [(90, 50), (100, 0)]);
    // without sync lock the other tracks stay
    let (mut g, [_, b, _]) = abc();
    g.put_a(0, 0, 250, "A2");
    g.tm("A2").sync_lock = false;
    remove_clips(&mut g.p, g.s, &[b.0], true, true).unwrap();
    g.is("V1 0-100@0 100-200@600 | A1 0-100@0 100-200@600 | A2 0-250@0");
}
#[test]
fn ripple_delete_of_a_split_edit_never_eats_its_neighbours() {
    let (mut g, [a, _, _]) = abc();
    let s = g.s;
    // L-cut: A's sound runs 20 frames under B's picture
    let sound = g.track("A1").clips[1].id;
    trim(&mut g.p, s, sound, true, R24.from_frame(20), false, false).unwrap();
    trim(&mut g.p, s, a.1, false, R24.from_frame(20), false, false).unwrap();
    g.is("V1 0-100@0 100-150@300 150-250@600 | A1 0-120@0 120-150@320 150-250@600");
    remove_clips(&mut g.p, s, &[a.0], true, true).unwrap();
    g.is("V1 0-50@300 50-150@600 | A1 20-50@320 50-150@600");
}
#[test]
fn timelines_have_a_limit() {
    let (mut g, [a, _, _]) = abc();
    let s = g.s;
    let e = move_clips(&mut g.p, s, &[a.0], Time::SECOND * 3_700_000, 0, PlaceMode::Overwrite, false, true).unwrap_err().to_string();
    assert!(e.contains("the limit is 1000:00:00"), "{e}");
    assert!(move_clips(&mut g.p, s, &[a.0], Time::MAX, 0, PlaceMode::Overwrite, false, true).is_err());
    assert!(insert_gap(&mut g.p, s, Time::ZERO, Time::MAX).is_err());
    g.ok();
}
// ------------------------------------------------------------------ move
#[test]
fn moving_overwrites() {
    let (mut g, [a, b, _]) = abc();
    let s = g.s;
    let moved = move_clips(&mut g.p, s, &[a.0], R24.from_frame(80), 0, PlaceMode::Overwrite, false, true).unwrap();
    assert_eq!(moved, [a.0, a.1]);
    g.is("V1 80-180@0 180-250@630 | A1 80-180@0 180-250@630");
    assert!(g.seq().clip(b.0).is_none());
    // clamped at the left edge
    move_clips(&mut g.p, s, &[a.0], R24.from_frame(-500), 0, PlaceMode::Overwrite, false, true).unwrap();
    g.is("V1 0-100@0 180-250@630 | A1 0-100@0 180-250@630");
}
#[test]
fn moving_up_creates_tracks_and_leaves_sound_where_it_is() {
    let (mut g, [_, b, _]) = abc();
    let s = g.s;
    move_clips(&mut g.p, s, &[b.0], Time::ZERO, 2, PlaceMode::Overwrite, false, true).unwrap();
    g.is("V1 0-100@0 150-250@600 | V3 100-150@300 | A1 0-100@0 100-150@300 150-250@600");
    move_clips(&mut g.p, s, &[b.0, b.1], R24.from_frame(10), -1, PlaceMode::Overwrite, false, true).unwrap_err();
    move_clips(&mut g.p, s, &[b.0, b.1], R24.from_frame(10), 1, PlaceMode::Overwrite, false, true).unwrap();
    g.is("V1 0-100@0 150-250@600 | V4 110-160@300 | A1 0-100@0 150-250@600 | A2 110-160@300");
    g.tm("V3").locked = true;
    assert!(move_clips(&mut g.p, s, &[b.0], Time::ZERO, -1, PlaceMode::Overwrite, false, false).unwrap_err().to_string().contains("V3 is locked"));
}
#[test]
fn copying_leaves_originals_and_links_the_copies() {
    let (mut g, [a, _, _]) = abc();
    let s = g.s;
    let x = move_clips(&mut g.p, s, &[a.0], R24.from_frame(300), 0, PlaceMode::Overwrite, true, true).unwrap();
    g.is("V1 0-100@0 100-150@300 150-250@600 300-400@0 | A1 0-100@0 100-150@300 150-250@600 300-400@0");
    assert!(x.len() == 2 && x[0] != a.0 && g.c(x[0]).link == g.c(x[1]).link && g.c(x[0]).link != g.c(a.0).link);
    // a copy that overlaps its own original
    let (mut g, [a, _, _]) = abc();
    move_clips(&mut g.p, g.s, &[a.0], R24.from_frame(30), 0, PlaceMode::Overwrite, true, true).unwrap();
    g.is("V1 0-30@0 30-130@0 130-150@330 150-250@600 | A1 0-30@0 30-130@0 130-150@330 150-250@600");
}
#[test]
fn reorder_with_insert() {
    for (who, dt, want) in [
        (0, 50, "V1 0-50@300 50-150@0 150-250@600 | A1 0-50@300 50-150@0 150-250@600"),
        (0, 150, "V1 0-50@300 50-150@600 150-250@0 | A1 0-50@300 50-150@600 150-250@0"),
        (2, -150, "V1 0-100@600 100-200@0 200-250@300 | A1 0-100@600 100-200@0 200-250@300"),
        (1, 0, ABC),
        // into the middle of a clip: it is split
        (2, -100, "V1 0-50@0 50-150@600 150-200@50 200-250@300 | A1 0-50@0 50-150@600 150-200@50 200-250@300"),
    ] {
        let (mut g, ids) = abc();
        move_clips(&mut g.p, g.s, &[ids[who].0], R24.from_frame(dt), 0, PlaceMode::Insert, false, true).unwrap();
        g.is(want);
    }
}
#[test]
fn reorder_carries_sync_locked_tracks_along() {
    let (mut g, [a, _, _]) = abc();
    let title = g.put_v(20, 900, 940, "V2"); // over A
    let later = g.put_v(110, 950, 960, "V2"); // over B
    let s = g.s;
    add_marker(&mut g.p, s, Marker { t: R24.from_frame(30), ..Default::default() }).unwrap();
    move_clips(&mut g.p, s, &[a.0], R24.from_frame(50), 0, PlaceMode::Insert, false, true).unwrap();
    g.is("V1 0-50@300 50-150@0 150-250@600 | V2 10-20@950 70-110@900 | A1 0-50@300 50-150@0 150-250@600");
    assert_eq!((g.c(title).start, g.c(later).start), (g.f(70), g.f(10)));
    assert_eq!(g.seq().markers[0].t, g.f(80));
}
#[test]
fn insert_copy_ripples() {
    let (mut g, [_, b, _]) = abc();
    move_clips(&mut g.p, g.s, &[b.0], R24.from_frame(-50), 0, PlaceMode::Insert, true, true).unwrap();
    g.is("V1 0-50@0 50-100@300 100-150@50 150-200@300 200-300@600 | A1 0-50@0 50-100@300 100-150@50 150-200@300 200-300@600");
}
// ------------------------------------------------------------------ split & join
#[test]
fn split_everything_at_the_playhead() {
    for r in RATES {
        let mut g = Rig::new(r);
        let (v, a) = g.put(0, 0, 100);
        g.put_v(20, 500, 600, "V2");
        g.tm("V2").locked = true;
        let (s, t) = (g.s, g.f(30));
        let right = split(&mut g.p, s, t, &[], true).unwrap();
        assert_eq!(right.len(), 2);
        g.is("V1 0-30@0 30-100@30 | V2 20-120@500 | A1 0-30@0 30-100@30");
        assert_eq!(g.c(right[0]).link, g.c(right[1]).link);
        assert!(g.c(v).link == g.c(a).link && g.c(v).link != g.c(right[0]).link);
        assert!(split(&mut g.p, s, t, &[], true).unwrap().is_empty());
        let v2 = g.tid("V2");
        assert!(split(&mut g.p, s, t, &[v2], true).is_err());
        // a time inside a frame cuts at the nearest frame
        split(&mut g.p, s, g.r.from_frame(50) + Time(1000), &[], true).unwrap();
        g.is("V1 0-30@0 30-50@30 50-100@50 | V2 20-120@500 | A1 0-30@0 30-50@30 50-100@50");
    }
}
#[test]
fn split_one_track_takes_linked_partners_along() {
    let (mut g, [a, _, _]) = abc();
    let (s, v1) = (g.s, g.tid("V1"));
    assert_eq!(split(&mut g.p, s, R24.from_frame(40), &[v1], true).unwrap().len(), 2);
    g.is("V1 0-40@0 40-100@40 100-150@300 150-250@600 | A1 0-40@0 40-100@40 100-150@300 150-250@600");
    // picture only: all three parts stay one link
    let (mut g2, [a2, _, _]) = abc();
    let r = split_clip(&mut g2.p, g2.s, a2.0, R24.from_frame(40), false).unwrap();
    assert!(g2.c(r).link == g2.c(a2.1).link && g2.c(r).link == g2.c(a2.0).link && g2.c(r).link != 0);
    assert!(split_clip(&mut g.p, s, a.0, R24.from_frame(40), true).unwrap_err().to_string().contains("not inside"));
}
#[test]
fn split_edit_cut_behind_the_picture_leaves_the_sound_tail_alone() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 0, 100);
    let s = g.s;
    trim(&mut g.p, s, a, false, R24.from_frame(20), false, false).unwrap();
    let r = split(&mut g.p, s, R24.from_frame(110), &[], true).unwrap();
    assert_eq!((r.len(), g.c(r[0]).link), (1, 0));
    assert!(g.c(v).link == g.c(a).link && g.c(v).link != 0);
}
#[test]
fn join_is_the_inverse_of_split() {
    let speeds = [(1.0, false), (2.0, false), (0.5, false), (1.0, true), (3.0, true), (1.0 / 3.0, false), (0.33, true)];
    for r in RATES {
        for (speed, reverse) in speeds {
            let mut g = Rig::new(r);
            let (v, a) = g.put(0, 200, 290);
            let s = g.s;
            set_speed(&mut g.p, s, v, speed, reverse, false, false, true).unwrap_or(());
            let c = g.p.clip_mut(s, v).unwrap();
            c.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(Time::ZERO, 10.0)).unwrap();
            c.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(Time::SECOND, 90.0)).unwrap();
            (c.fade_in, c.fade_out) = (r.from_frame(3), r.from_frame(4));
            c.tail = Some(Transition { dur: r.from_frame(8), ..Default::default() });
            c.markers = vec![Marker { id: 900_001, t: r.from_frame(2), ..Default::default() }, Marker { id: 900_002, t: r.from_frame(12), ..Default::default() }];
            g.p.next_id = 1_000_000;
            let before = (g.seq().video.clone(), g.seq().audio.clone());
            for n in [5, 9, 15] {
                split(&mut g.p, s, r.from_frame(n), &[], true).unwrap();
                g.ok();
            }
            assert_eq!(g.track("V1").clips.len(), 4);
            for _ in 0..3 {
                join_through(&mut g.p, s, v).unwrap();
                g.ok();
            }
            assert!(before == (g.seq().video.clone(), g.seq().audio.clone()), "{r} x{speed} reverse {reverse}\n{}", g.show());
            let _ = a;
        }
    }
}
/// What was set on one part of a cut clip alone, in keyframes, goes into the joined clip: on every frame it is what the part was.
#[test]
fn joined_clips_have_the_keyframes_of_both_parts() {
    let f = |n| R24.from_frame(n);
    let key = |n: i64, v: f32| Keyframe::new(f(n), v);
    // (the sets of a clip that can have keyframes, each with one parameter)
    type Of = (&'static str, &'static ParamSchema, &'static str, fn(&mut Clip) -> &mut ParamSet);
    let sets: [Of; 6] = [
        ("picture", schemas::clip_video(), "opacity", |c| &mut c.video),
        ("sound", schemas::clip_audio(), "volume", |c| &mut c.audio),
        ("effect", schemas::video_fx("gaussian_blur").unwrap(), "radius", |c| &mut c.fx[0].params),
        ("mask", schemas::window(), "opacity", |c| &mut c.fx[0].mask_params),
        ("node", schemas::node(), "saturation", |c| &mut Arc::make_mut(c.grade.as_mut().unwrap()).nodes[0].params),
        ("window", schemas::window(), "opacity", |c| &mut Arc::make_mut(c.grade.as_mut().unwrap()).nodes[0].windows[0].params),
    ];
    for (name, schema, id, of) in sets {
        for (seam, fits) in [(50.0, true), (60.0, false)] {
            let mut g = Rig::new(R24);
            let (v, _) = g.put(0, 200, 260);
            let s = g.s;
            let n = g.p.new_id();
            let c = g.p.clip_mut(s, v).unwrap();
            c.fx = vec![Effect::new(n, "gaussian_blur")];
            c.grade = Some(Arc::new(Grade { nodes: vec![Node { id: n, windows: vec![Window { id: n, ..Default::default() }], ..Default::default() }], output: n, ..Default::default() }));
            c.fade_out = f(5);
            let right = split_clip(&mut g.p, s, v, f(30), true).unwrap();
            let d = &schema.defs[schema.find(id).unwrap()];
            // (the parameters have their own ranges; what is asked is inside all of them)
            let to = |x: f32| d.min + (d.max - d.min) * x / 100.0;
            let put = |p: &mut Project, clip: Id, k: &[(i64, f32)]| {
                let set = of(p.clip_mut(s, clip).unwrap());
                k.iter().for_each(|(t, x)| set.add_key(schema, id, key(*t, to(*x))).unwrap())
            };
            put(&mut g.p, v, &[(0, 10.0), (10, 50.0)]);
            put(&mut g.p, right, &[(30, seam), (40, 90.0)]);
            g.p.next_id = 1_000_000;
            g.p.clip_mut(s, v).unwrap().markers = vec![Marker { id: 900_001, t: f(2), ..Default::default() }];
            g.p.clip_mut(s, right).unwrap().markers = vec![Marker { id: 900_002, t: f(41), ..Default::default() }];
            let value = |p: &Project, clip: Id, n: i64| of(&mut p.seq(s).unwrap().clip(clip).unwrap().as_ref().clone()).value(schema, id, f(n))[0];
            let was: Vec<f32> = (0..60).map(|n| value(&g.p, if n < 30 { v } else { right }, n)).collect();
            assert!(was[0] != was[20] && was[20] != was[45], "{name}: {was:?}");
            let before = g.p.clone();
            let r = join_through(&mut g.p, s, v);
            if !fits {
                assert!(r.unwrap_err().to_string().contains("different settings"), "{name}: a step no keyframes make");
                assert!(g.p == before);
                continue;
            }
            r.unwrap_or_else(|e| panic!("{name}: {e}"));
            g.ok();
            for n in 0..60 {
                assert!((value(&g.p, v, n) - was[n as usize]).abs() <= 1e-3 * (d.max - d.min), "{name}, frame {n}: {} was {}", value(&g.p, v, n), was[n as usize]);
            }
            let c = g.p.seq(s).unwrap().clip(v).unwrap().clone();
            assert_eq!((c.dur, c.fade_out), (f(60), f(5)));
            assert_eq!(c.markers.iter().map(|m| (m.id, m.t)).collect::<Vec<_>>(), [(900_001, f(2)), (900_002, f(41))]);
            assert_eq!(of(&mut c.as_ref().clone()).keys(id).unwrap().iter().map(|k| k.t).collect::<Vec<_>>(), [f(0), f(10), f(30), f(40)], "{name}");
        }
    }
    // a keyframe on the left part behind the cut, and one on the right part before it, are of the other part: what they did there goes on, or nothing is done
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 200, 260);
    let s = g.s;
    let o = schemas::clip_video();
    let c = g.p.clip_mut(s, v).unwrap();
    c.video.add_key(o, "opacity", key(0, 0.0)).unwrap();
    c.video.add_key(o, "opacity", key(59, 100.0)).unwrap();
    let right = split_clip(&mut g.p, s, v, f(30), true).unwrap();
    g.p.clip_mut(s, right).unwrap().video.add_key(o, "opacity", key(50, 20.0)).unwrap();
    assert!(join_through(&mut g.p, s, v).unwrap_err().to_string().contains("different settings"), "the left part went on to a keyframe that the right one ends before");
    // a step between two frames that only the sound would hear as a ramp
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 200, 260);
    let s = g.s;
    split_clip(&mut g.p, s, v, f(30), true).unwrap();
    let late = g.track("A1").clips[1].id;
    for (clip, k) in [(a, [(0, -20.0), (29, -10.0)]), (late, [(30, 0.0), (40, 3.0)])] {
        k.iter().for_each(|(t, x)| g.p.clip_mut(s, clip).unwrap().audio.add_key(schemas::clip_audio(), "volume", key(*t, *x)).unwrap());
    }
    assert!(join_through(&mut g.p, s, a).unwrap_err().to_string().contains("different settings"));
    // a name that differs is a setting
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 200, 260);
    let s = g.s;
    split_clip(&mut g.p, s, v, f(30), true).unwrap();
    g.p.clip_mut(s, v).unwrap().name = "other".into();
    assert!(join_through(&mut g.p, s, v).unwrap_err().to_string().contains("different settings"));
}
#[test]
fn join_refuses_what_is_not_continuous() {
    let (mut g, [a, b, c]) = abc();
    let s = g.s;
    assert!(join_through(&mut g.p, s, a.0).unwrap_err().to_string().contains("not continuous"));
    assert!(join_through(&mut g.p, s, c.0).unwrap_err().to_string().contains("nothing directly follows"));
    split_clip(&mut g.p, s, b.0, R24.from_frame(120), true).unwrap();
    g.p.clip_mut(s, b.0).unwrap().video.set_f(schemas::clip_video(), "opacity", 50.0).unwrap();
    assert!(join_through(&mut g.p, s, b.0).unwrap_err().to_string().contains("different settings"));
    g.p.clip_mut(s, b.0).unwrap().video = Default::default();
    set_transition_raw(&mut g, b.0);
    assert!(join_through(&mut g.p, s, b.0).unwrap_err().to_string().contains("transition"));
}
fn set_transition_raw(g: &mut Rig, left: Id) {
    let (t, i, _) = g.seq().find(left).unwrap();
    let right = t.clips[i + 1].id;
    let s = g.s;
    g.p.clip_mut(s, right).unwrap().head = Some(Transition { dur: R24.from_frame(4), ..Default::default() });
}
// ------------------------------------------------------------------ ranges & gaps
#[test]
fn lift_and_extract() {
    let (mut g, _) = abc();
    let (s, f) = (g.s, |n| R24.from_frame(n));
    lift(&mut g.p, s, f(80), f(120), &[]).unwrap();
    g.is("V1 0-80@0 120-150@320 150-250@600 | A1 0-80@0 120-150@320 150-250@600");
    let (mut g, _) = abc();
    extract(&mut g.p, s, f(80), f(120), &[]).unwrap();
    g.is("V1 0-80@0 80-110@320 110-210@600 | A1 0-80@0 80-110@320 110-210@600");
    let (mut g, _) = abc();
    let v1 = g.tid("V1");
    lift(&mut g.p, s, f(80), f(120), &[v1]).unwrap();
    g.is("V1 0-80@0 120-150@320 150-250@600 | A1 0-100@0 100-150@300 150-250@600");
    assert!(lift(&mut g.p, s, f(80), f(80), &[]).is_err() && extract(&mut g.p, s, f(-5), f(80), &[]).is_err());
    // middle of one clip: the parts on both sides get their own links
    let (mut g, _) = abc();
    lift(&mut g.p, s, f(20), f(30), &[]).unwrap();
    let (v, a) = (g.track("V1").clips.clone(), g.track("A1").clips.clone());
    assert!(v[0].link == a[0].link && v[1].link == a[1].link && v[0].link != v[1].link);
}
#[test]
fn gaps_close_without_destroying_anything() {
    let (mut g, [a, b, _]) = abc();
    let (s, v1, f) = (g.s, g.tid("V1"), |n| R24.from_frame(n));
    remove_clips(&mut g.p, s, &[a.0, b.0], false, true).unwrap();
    g.is("V1 150-250@600 | A1 150-250@600");
    g.put(60, 800, 810);
    assert!(close_gap(&mut g.p, s, v1, f(65)).unwrap_err().to_string().contains("no gap"));
    assert!(close_gap(&mut g.p, s, v1, f(900)).is_err());
    close_gap(&mut g.p, s, v1, f(100)).unwrap();
    g.is("V1 60-70@800 70-170@600 | A1 60-70@800 70-170@600");
    let music = g.put_a(0, 0, 100, "A2");
    let before = g.p.clone();
    close_gap(&mut g.p, s, v1, f(0)).unwrap();
    g.is("V1 0-10@800 10-110@600 | A1 0-10@800 10-110@600 | A2 0-100@0");
    g.p = before;
    remove_clips(&mut g.p, s, &[music], false, false).unwrap();
    assert_eq!(close_all_gaps(&mut g.p, s, v1).unwrap(), 1);
    g.is("V1 0-10@800 10-110@600 | A1 0-10@800 10-110@600");
    assert_eq!(close_all_gaps(&mut g.p, s, v1).unwrap(), 0);
    insert_gap(&mut g.p, s, f(10), f(25)).unwrap();
    g.is("V1 0-10@800 35-135@600 | A1 0-10@800 35-135@600");
    // nothing is cut: what spans the place stays
    insert_gap(&mut g.p, s, f(50), f(25)).unwrap();
    g.is("V1 0-10@800 35-135@600 | A1 0-10@800 35-135@600");
    assert!(insert_gap(&mut g.p, s, f(50), Time::ZERO).is_err());
}
#[test]
fn links_and_enabled() {
    let (mut g, [a, b, _]) = abc();
    let s = g.s;
    link(&mut g.p, s, &[a.0, b.0]).unwrap();
    assert_eq!(expand_linked(g.seq(), &[a.1]), [a.1, a.0, b.0, b.1]);
    unlink(&mut g.p, s, &[a.0, b.0, b.1]).unwrap();
    assert!([a.0, a.1, b.0, b.1].iter().all(|c| g.c(*c).link == 0));
    assert!(link(&mut g.p, s, &[a.0]).is_err());
    set_enabled(&mut g.p, s, &[a.0, a.1], false).unwrap();
    assert!(!g.c(a.0).enabled && !g.c(a.1).enabled);
    g.ok();
}
#[test]
fn queries() {
    let (mut g, [a, b, c]) = abc();
    let (s, f) = (g.s, |n| R24.from_frame(n));
    add_marker(&mut g.p, s, Marker { t: f(120), dur: f(5), ..Default::default() }).unwrap();
    assert_eq!(edit_points(g.seq()), [0, 100, 120, 125, 150, 250].map(f));
    assert_eq!((next_edit(g.seq(), f(100), 1), next_edit(g.seq(), f(100), -1), next_edit(g.seq(), f(250), 1), next_edit(g.seq(), f(0), -1)), (f(120), f(0), f(250), f(0)));
    assert_eq!(clips_in_range(g.seq(), f(99), f(101), Some(TrackKind::Video)), [a.0, b.0]);
    assert_eq!(clips_in_range(g.seq(), f(150), f(151), None), [c.0, c.1]);
    assert_eq!((handle_head(&g.p, g.c(b.0)), handle_tail(&g.p, g.c(b.0))), (f(300), f(650)));
}
#[test]
fn markers_and_subtitles() {
    let (mut g, _) = abc();
    let (s, f) = (g.s, |n| R24.from_frame(n));
    let m = add_marker(&mut g.p, s, Marker { t: f(50), name: "x".into(), ..Default::default() }).unwrap();
    add_marker(&mut g.p, s, Marker { t: f(10), ..Default::default() }).unwrap();
    update_marker(&mut g.p, s, Marker { id: m, t: f(5) + Time(77), name: "y".into(), ..Default::default() }).unwrap();
    assert_eq!((g.seq().markers[0].id, g.seq().markers[0].t, g.seq().markers[0].name.as_str()), (m, f(5), "y"));
    remove_marker(&mut g.p, s, m).unwrap();
    assert!(remove_marker(&mut g.p, s, m).is_err() && update_marker(&mut g.p, s, Marker { id: m, ..Default::default() }).is_err() && add_marker(&mut g.p, s, Marker { t: f(-1), ..Default::default() }).is_err());
    let a = add_subtitle(&mut g.p, s, None, f(0), f(50), "你好\nworld").unwrap();
    let b = add_subtitle(&mut g.p, s, None, f(40), f(20), "b").unwrap();
    assert_eq!((g.c(a).dur, g.c(b).start, g.c(a).name.as_str(), g.c(a).gen_params.text("text")), (f(40), f(40), "你好", "你好\nworld"));
    assert_eq!(g.seq().subs.len(), 1);
    let v1 = g.tid("V1");
    assert!(add_subtitle(&mut g.p, s, Some(v1), f(0), f(50), "x").is_err());
    g.ok();
}
/// What every frame of every track shows or plays: clip, media and the frame of it. Cuts inside of something that runs on do not count.
fn played(g: &Rig) -> Vec<(String, Vec<Option<(Id, i64, f64)>>)> {
    let s = g.seq();
    let len = s.rate.to_frame_round(s.duration());
    let at = |t: &Track, n: i64| {
        let x = s.rate.from_frame(n);
        t.clips.iter().find(|c| c.start <= x && x < c.end()).map(|c| (c.media, R24.to_frame_round(c.source_time(x)), c.speed))
    };
    s.tracks().map(|t| (s.track_label(t.id), (0..len).map(|n| at(t, n)).collect())).collect()
}
/// What is lifted or extracted is on the clipboard, with the gaps in it: pasted over or in again at the same place everything is as it was.
#[test]
fn what_is_lifted_or_extracted_is_pasted_back() {
    let ranges = [(80, 120), (20, 30), (100, 150), (0, 250), (110, 300), (140, 160), (149, 151)];
    for close in [false, true] {
        for (a, b) in ranges {
            for which in [&[][..], &["V1"], &["V1", "A1"], &["A1"]] {
                let (mut g, _) = abc();
                // a gap, and something over the second part
                let (s, f) = (g.s, |n| R24.from_frame(n));
                g.put_v(130, 700, 720, "V2");
                let hole = g.track("V1").clips[1].id;
                remove_clips(&mut g.p, s, &[hole], false, true).unwrap();
                let tracks: Vec<Id> = which.iter().map(|l| g.tid(l)).collect();
                // closing a part of the tracks moves them against each other: that is not taken back by a paste
                if close && !which.is_empty() {
                    continue;
                }
                let (before, end) = (played(&g), g.seq().duration());
                let b = b.min(R24.to_frame_round(end));
                let Some(held) = copy_range(&g.p, s, f(a), f(b), &tracks).unwrap() else {
                    // nothing lies there: nothing is taken
                    lift(&mut g.p, s, f(a), f(b), &tracks).unwrap();
                    assert_eq!((played(&g), (a, b)), (before, (100, 150)));
                    continue;
                };
                if close { extract(&mut g.p, s, f(a), f(b), &tracks).unwrap() } else { lift(&mut g.p, s, f(a), f(b), &tracks).unwrap() }
                g.ok();
                if b < R24.to_frame_round(end) {
                    assert_eq!(g.seq().duration(), if close { end - f(b - a) } else { end }, "{a} {b}: shorter by the range, or as long as before");
                }
                assert!(played(&g) != before, "{a} {b} {which:?}: something was taken");
                let mode = if close { PlaceMode::Insert } else { PlaceMode::Overwrite };
                paste_clips(&mut g.p, s, &held, f(a), mode, 0).unwrap();
                g.ok();
                assert_eq!(played(&g), before, "{} {a} {b} {which:?}: {}", if close { "extract" } else { "lift" }, g.show());
            }
        }
    }
    // the parts at the edges have all that the clips have, and are linked among themselves only
    let (mut g, [a, _, _]) = abc();
    let (s, f) = (g.s, |n| R24.from_frame(n));
    mutate_grade(&mut g.p, s, a.0, |x| { x.name = "look".into(); Ok(()) }).unwrap();
    let held = copy_range(&g.p, s, f(20), f(30), &[]).unwrap().unwrap();
    let ids = paste_clips(&mut g.p, s, &held, f(500), PlaceMode::Overwrite, 0).unwrap();
    assert_eq!(ids.len(), 2);
    assert!(g.c(ids[0]).grade.as_ref().is_some_and(|x| x.name == "look") && g.c(ids[0]).link == g.c(ids[1]).link && g.c(ids[0]).link != g.c(a.0).link);
    // nothing lies there, or on these tracks
    let before = g.p.clone();
    let v2 = g.tid("V2");
    assert!(copy_range(&g.p, s, f(300), f(400), &[]).unwrap().is_none() && copy_range(&g.p, s, f(0), f(50), &[v2]).unwrap().is_none());
    assert!(before == g.p && copy_range(&g.p, s, f(50), f(50), &[]).is_err());
}
