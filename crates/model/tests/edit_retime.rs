//! Speed, freeze frames, ramps, transitions, and the exactness of `source_time`.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;

fn f(n: i64) -> Time { R24.from_frame(n) }
const SPEEDS: [(f64, i64, i64); 9] = [(1.0, 1, 1), (2.0, 2, 1), (0.5, 1, 2), (3.0, 3, 1), (1.0 / 3.0, 1, 3), (2.0 / 3.0, 2, 3), (1.5, 3, 2), (0.1, 1, 10), (0.33, 33, 100)];

#[test]
fn source_time_is_exact_for_rational_speeds() {
    for r in RATES {
        for (speed, p, q) in SPEEDS {
            for start in [0, 1, 1001, 999_983] {
                let n = 3000;
                let mut c = Clip { start: r.from_frame(start), dur: r.from_frame(n), src_in: r.from_frame(77), speed, ..Default::default() };
                for k in 0..n {
                    let shown = r.to_frame(c.source_time(c.start + r.from_frame(k)));
                    assert_eq!(shown, 77 + (k * p).div_euclid(q), "{r} x{speed} frame {k}");
                }
                c.reverse = true;
                for k in 0..n {
                    // the instant just before (n - k) * p / q
                    let shown = r.to_frame(c.source_time(c.start + r.from_frame(k)));
                    assert_eq!(shown, 77 + ((n - k) * p + q - 1).div_euclid(q) - 1, "{r} x{speed} reversed frame {k}");
                }
            }
        }
    }
}
#[test]
fn fitted_speeds_start_and_end_on_the_right_frame() {
    // speeds from fit-to-fill are rational with large denominators
    for r in RATES {
        for (frames, dur) in [(7, 3), (1001, 997), (500, 1237), (13, 600), (8, 5), (12_345, 6_789)] {
            for reverse in [false, true] {
                let speed = r.from_frame(frames).0 as f64 / r.from_frame(dur).0 as f64;
                let c = Clip { start: r.from_frame(77), dur: r.from_frame(dur), src_in: r.from_frame(40), speed, reverse, ..Default::default() };
                let at = |k: i64| r.to_frame(c.source_time(c.start + r.from_frame(k)));
                for k in 0..dur {
                    let want = if reverse { 40 + ((dur - k) * frames + dur - 1).div_euclid(dur) - 1 } else { 40 + (k * frames).div_euclid(dur) };
                    assert_eq!(at(k), want, "{r} {frames}/{dur} reverse {reverse} frame {k}");
                }
            }
        }
    }
}
#[test]
fn speed_one_shows_every_frame_once_in_both_directions() {
    for r in RATES {
        for reverse in [false, true] {
            let c = Clip { start: r.from_frame(123_457), dur: r.from_frame(2000), src_in: r.from_frame(5), reverse, ..Default::default() };
            let shown: Vec<i64> = (0..2000).map(|k| r.to_frame(c.source_time(c.start + r.from_frame(k)))).collect();
            assert!(shown.windows(2).all(|w| w[1] - w[0] == if reverse { -1 } else { 1 }), "{r}");
            assert_eq!((shown.iter().min(), shown.iter().max()), (Some(&5), Some(&2004)));
        }
    }
}
#[test]
fn ramps_run_backwards_without_repeating_frames() {
    let p = |t, s| RemapPoint { t: f(t), src: f(s), interp: Interp::Linear, ..Default::default() };
    let mut c = Clip { dur: f(200), remap: vec![p(0, 100), p(100, 0), p(200, 100)], ..Default::default() };
    let shown = |c: &Clip| (0..200).map(|k| R24.to_frame(c.source_time(f(k)))).collect::<Vec<_>>();
    let want: Vec<i64> = (0..100).rev().chain(0..100).collect();
    assert_eq!(shown(&c), want);
    assert_eq!(c.source_range(), (f(0), f(100)));
    (c.key_origin, c.dur) = (f(20), f(50));
    assert_eq!(c.source_range(), (f(30), f(80)), "only the used part counts");
    c.remap = vec![p(0, 0), p(100, 50), p(200, 250)];
    (c.key_origin, c.dur) = (Time::ZERO, f(200));
    let v = shown(&c);
    assert_eq!((v[10], v[99], v[100], v[150]), (5, 49, 50, 150));
}
#[test]
fn splitting_never_moves_content() {
    for r in RATES {
        for (speed, p, q) in SPEEDS {
            for reverse in [false, true] {
                let mut g = Rig::new(r);
                let m = footage(&mut g.p, r, 100_000, 0);
                let (s, n) = (g.s, 600);
                let mut src = SourceSpec { media: m, src_in: Some(r.from_frame(40_000)), speed: if reverse { -speed } else { speed }, ..Default::default() };
                src.src_out = Some(r.from_frame(40_000 + n * p / q + 2));
                let v = place(&mut g.p, s, &src, PlaceMode::Overwrite, Time::ZERO, None, None, Some(r.from_frame(n))).unwrap().video[0];
                let shown = |g: &Rig| -> Vec<i64> { (0..n).map(|k| r.to_frame(g.track("V1").at(r.from_frame(k)).unwrap().1.source_time(r.from_frame(k)))).collect() };
                let before = shown(&g);
                for k in [7, 8, 9, 31, 100, 101, 350, 355, 599] {
                    split(&mut g.p, s, r.from_frame(k), &[], true).unwrap();
                    assert!(shown(&g) == before, "{r} x{speed} {reverse}: cut at {k}");
                }
                for _ in 0..9 { join_through(&mut g.p, s, v).unwrap() }
                assert!(shown(&g) == before, "{r} x{speed} {reverse}: joined");
                g.ok();
            }
        }
    }
}
// ------------------------------------------------------------------ speed
#[test]
fn speed_changes_duration() {
    for (speed, want) in [(2.0, "V1 0-50@0x2 200-300@500 | A1 0-50@0x2 200-300@500"), (0.5, "V1 0-200@0x0.5 200-300@500 | A1 0-200@0x0.5 200-300@500"), (3.0, "V1 0-33@0x3 200-300@500 | A1 0-33@0x3 200-300@500")] {
        let mut g = Rig::new(R24);
        let (v, _) = g.put(0, 0, 100);
        g.put(200, 500, 600);
        set_speed(&mut g.p, g.s, v, speed, false, false, false, true).unwrap();
        g.is(want);
    }
}
#[test]
fn slowing_down_needs_room_or_ripple() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 100);
    g.put(100, 500, 600);
    let (s, music) = (g.s, g.put_a(0, 0, 200, "A2"));
    let e = set_speed(&mut g.p, s, v, 0.5, false, false, false, true).unwrap_err().to_string();
    assert!(e.contains("would need 200 frames but only 100 are free"), "{e}");
    set_speed(&mut g.p, s, v, 0.5, false, true, false, true).unwrap();
    g.is("V1 0-200@0x0.5 200-300@500 | A1 0-200@0x0.5 200-300@500 | A2 0-200@0");
    set_speed(&mut g.p, s, v, 1.0, false, true, false, true).unwrap();
    g.is("V1 0-100@0 100-200@500 | A1 0-100@0 100-200@500 | A2 0-200@0");
    set_speed(&mut g.p, s, v, 2.0, false, true, false, true).unwrap();
    g.is("V1 0-50@0x2 50-150@500 | A1 0-50@0x2 50-150@500 | A2 0-200@0");
    assert_eq!(g.c(music).end(), f(200));
}
#[test]
fn keep_duration_uses_more_or_less_source() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    g.put(100, 500, 600);
    let s = g.s;
    set_speed(&mut g.p, s, v, 2.0, false, false, true, true).unwrap();
    g.is("V1 0-100@100x2 100-200@500 | A1 0-100@100x2 100-200@500");
    let e = set_speed(&mut g.p, s, v, 10.0, false, false, true, true).unwrap_err().to_string();
    assert!(e.contains("not enough media") && e.contains("at most 9"), "{e}");
    set_speed(&mut g.p, s, v, 1.0, false, false, true, true).unwrap();
    g.is("V1 0-100@100 100-200@500 | A1 0-100@100 100-200@500");
    for bad in [0.0, -1.0, 1e-9, 1e9, f64::NAN] {
        assert!(set_speed(&mut g.p, s, v, bad, false, false, true, true).is_err());
    }
}
#[test]
fn reverse_plays_the_same_range_backwards() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    let s = g.s;
    set_speed(&mut g.p, s, v, 1.0, true, false, false, true).unwrap();
    g.is("V1 0-100@199r | A1 0-100@199r");
    assert_eq!(R24.to_frame(g.c(v).source_time(f(99))), 100);
    // trims keep their content
    trim(&mut g.p, s, v, true, f(10), false, true).unwrap();
    trim(&mut g.p, s, v, false, f(-20), false, true).unwrap();
    g.is("V1 10-80@189r | A1 10-80@189r");
    assert_eq!((g.c(v).src_in, handle_head(&g.p, g.c(v)), handle_tail(&g.p, g.c(v))), (f(120), f(810), f(120)));
    set_speed(&mut g.p, s, v, 1.0, false, false, false, true).unwrap();
    g.is("V1 10-80@120 | A1 10-80@120");
}
#[test]
fn speed_keeps_keys_and_markers_on_content() {
    let key = |g: &mut Rig, v: Id, n: i64| { let s = g.s; g.p.clip_mut(s, v).unwrap().video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(n), n as f32)).unwrap() };
    let times = |g: &Rig, v: Id| g.c(v).video.keys("opacity").unwrap().iter().map(|k| (R24.to_frame(k.t), k.v[0] as i64)).collect::<Vec<_>>();
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 0, 100);
    let s = g.s;
    key(&mut g, v, 20);
    key(&mut g, v, 60);
    g.p.clip_mut(s, v).unwrap().markers = vec![Marker { id: 1, t: f(40), dur: f(10), ..Default::default() }];
    set_speed(&mut g.p, s, v, 2.0, false, false, false, true).unwrap();
    assert_eq!(times(&g, v), [(10, 20), (30, 60)]);
    assert_eq!((g.c(v).markers[0].t, g.c(v).markers[0].dur), (f(20), f(5)));
    set_speed(&mut g.p, s, v, 1.0, true, false, false, true).unwrap();
    assert_eq!(times(&g, v), [(40, 60), (80, 20)], "mirrored");
    assert_eq!((g.c(v).markers[0].t, g.c(v).markers[0].dur), (f(50), f(10)));
    set_speed(&mut g.p, s, v, 1.0, false, false, false, true).unwrap();
    assert_eq!(times(&g, v), [(20, 20), (60, 60)]);
    assert_eq!((g.c(v).markers[0].t, g.c(v).markers[0].dur), (f(40), f(10)));
    set_speed(&mut g.p, s, v, 0.5, false, false, true, true).unwrap();
    assert_eq!(times(&g, v), [(40, 20), (120, 60)], "keys outside the clip stay on their content");
}
#[test]
fn retiming_a_split_edit_keeps_sync() {
    for (speed, reverse) in [(2.0, false), (0.5, false), (1.0, true), (2.0, true)] {
        let mut g = Rig::new(R24);
        let (v, a) = g.put(300, 400, 500);
        let s = g.s;
        // sound starts 10 frames earlier and ends 20 later than the picture
        trim(&mut g.p, s, a, true, f(-10), false, false).unwrap();
        trim(&mut g.p, s, a, false, f(20), false, false).unwrap();
        let before = (g.c(v).clone(), g.c(a).clone());
        set_speed(&mut g.p, s, v, speed, reverse, false, false, true).unwrap();
        g.ok();
        let (v, a) = (g.c(v), g.c(a));
        assert_eq!((v.start, v.source_range()), (f(300), before.0.source_range()));
        for t in (0..v.dur.0).step_by(f(1).0 as usize).map(|t| v.start + Time(t)) {
            assert_eq!(v.source_time(t), a.source_time(t), "x{speed} reverse {reverse}");
        }
        assert_eq!(a.source_range(), before.1.source_range());
        // and it can be retimed back exactly
        let (vid, aid) = (v.id, a.id);
        set_speed(&mut g.p, s, vid, 1.0, false, false, false, true).unwrap();
        assert_eq!((g.c(vid).as_ref(), g.c(aid).as_ref()), (before.0.as_ref(), before.1.as_ref()), "x{speed} reverse {reverse}");
    }
}
#[test]
fn speed_is_only_for_footage() {
    let mut g = Rig::new(R24);
    let (s, photo) = (g.s, still(&mut g.p));
    let x = place(&mut g.p, s, &media(photo), PlaceMode::Append, Time::ZERO, None, None, None).unwrap().video[0];
    assert!(set_speed(&mut g.p, s, x, 2.0, false, false, false, true).unwrap_err().to_string().contains("not footage"));
    assert!(set_freeze(&mut g.p, s, x, Time::ZERO).is_err() && set_remap(&mut g.p, s, x, vec![], false).is_err());
}
// ------------------------------------------------------------------ freeze & ramps
#[test]
fn freeze_frames() {
    let mut g = Rig::new(R24);
    let (v, a) = g.put(0, 100, 200);
    let s = g.s;
    assert!(set_freeze(&mut g.p, s, v, f(100)).is_err() && set_freeze(&mut g.p, s, a, f(10)).is_err());
    set_freeze(&mut g.p, s, v, f(30)).unwrap();
    g.is("V1 0-100@130f | A1 0-100@100");
    assert_eq!((handle_head(&g.p, g.c(v)), handle_tail(&g.p, g.c(v))), (Time::MAX, Time::MAX));
    trim(&mut g.p, s, v, false, f(2000), false, false).unwrap();
    g.is("V1 0-2100@130f | A1 0-100@100");
    assert_eq!(slip(&mut g.p, s, v, f(5), false).unwrap(), f(5));
    let e = set_speed(&mut g.p, s, v, 1.0, false, false, false, true).unwrap_err().to_string();
    assert!(e.contains("not enough media"), "{e}");
    trim(&mut g.p, s, v, false, f(-2000), false, false).unwrap();
    let frozen = g.p.clone();
    set_speed(&mut g.p, s, v, 1.0, false, false, false, false).unwrap();
    g.is("V1 0-100@135 | A1 0-100@100");
    g.p = frozen;
    set_speed(&mut g.p, s, v, 1.0, false, false, false, true).unwrap();
    g.is("V1 0-100@100 | A1 0-100@100");
    // retiming the sound: the frozen picture stays frozen and follows
    set_freeze(&mut g.p, s, v, f(30)).unwrap();
    set_speed(&mut g.p, s, a, 2.0, false, false, false, true).unwrap();
    g.is("V1 0-50@130f | A1 0-50@100x2");
}
#[test]
fn insert_freeze_splits_and_ripples() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    g.put(100, 500, 600);
    let s = g.s;
    g.p.clip_mut(s, v).unwrap().video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(0), 0.0)).unwrap();
    g.p.clip_mut(s, v).unwrap().video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(100), 100.0)).unwrap();
    let x = insert_freeze(&mut g.p, s, v, f(40), f(12)).unwrap();
    g.is("V1 0-40@100 40-52@140f 52-112@140 112-212@500 | A1 0-40@100 52-112@140 112-212@500");
    assert_eq!(g.c(x).video.float(schemas::clip_video(), "opacity", f(999)), 40.0, "animated values hold");
    assert!(!g.c(x).video.animated("opacity") && g.c(x).link == 0);
    // at the very end: holds the last frame
    let last = g.track("V1").clips[3].id;
    insert_freeze(&mut g.p, s, last, f(212), f(10)).unwrap();
    assert!(g.show().starts_with("V1 0-40@100 40-52@140f 52-112@140 112-212@500 212-222@599f |"), "{}", g.show());
    assert!(insert_freeze(&mut g.p, s, last, f(400), f(10)).is_err() && insert_freeze(&mut g.p, s, last, f(150), Time::ZERO).is_err());
    g.ok();
}
#[test]
fn speed_ramps() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    g.put(100, 500, 600);
    let s = g.s;
    let p = |t, s| RemapPoint { t: f(t), src: f(s), interp: Interp::Linear, ..Default::default() };
    assert!(set_remap(&mut g.p, s, v, vec![p(0, 100)], false).is_err());
    assert!(set_remap(&mut g.p, s, v, vec![p(0, 100), p(0, 120)], false).is_err());
    assert!(set_remap(&mut g.p, s, v, vec![p(0, 100), p(50, 5000)], false).unwrap_err().to_string().contains("outside the media"));
    assert!(set_remap(&mut g.p, s, v, vec![p(0, 900), p(10, 1000)], false).unwrap_err().to_string().contains("runs out"));
    set_remap(&mut g.p, s, v, vec![p(80, 300), p(0, 100), p(40, 120)], true).unwrap();
    g.is("V1 0-80@100 80-180@500 | A1 0-80@100 80-180@500");
    let shown = |g: &Rig| (0..80).map(|k| { let t = f(k); R24.to_frame(g.track("V1").at(t).unwrap().1.source_time(t)) }).collect::<Vec<_>>();
    let before = shown(&g);
    assert_eq!((before[20], before[40], before[60]), (110, 120, 210));
    split(&mut g.p, s, f(33), &[], true).unwrap();
    split(&mut g.p, s, f(57), &[], true).unwrap();
    assert_eq!(shown(&g), before, "cuts keep the ramp");
    g.ok();
    join_through(&mut g.p, s, v).unwrap();
    join_through(&mut g.p, s, v).unwrap();
    assert_eq!(shown(&g), before);
    // the ramp extrapolates at normal speed: handles know it
    assert_eq!((handle_head(&g.p, g.c(v)), handle_tail(&g.p, g.c(v))), (f(100), f(700)));
    slip(&mut g.p, s, v, f(10), false).unwrap();
    assert_eq!(shown(&g)[..60], before[10..70], "slipping slides along the ramp");
    set_remap(&mut g.p, s, v, vec![], false).unwrap();
    assert_eq!(R24.to_frame(g.c(v).source_time(f(0))), 105);
    g.ok();
}
#[test]
fn a_ramp_with_a_length_of_its_own() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(0, 100, 200);
    g.put(100, 500, 600);
    let s = g.s;
    let p = |t, s| RemapPoint { t: f(t), src: f(s), interp: Interp::Linear, ..Default::default() };
    let pts = || vec![p(0, 100), p(40, 120), p(80, 160)];
    // without a ripple what follows stays, and there has to be room
    set_remap_len(&mut g.p, s, v, pts(), false, Some(f(90))).unwrap();
    g.is("V1 0-90@100 100-200@500 | A1 0-100@100 100-200@500");
    let e = set_remap_len(&mut g.p, s, v, pts(), false, Some(f(106))).unwrap_err().to_string();
    assert!(e.contains("only 100 are free"), "{e}");
    g.is("V1 0-90@100 100-200@500 | A1 0-100@100 100-200@500");
    set_remap_len(&mut g.p, s, v, pts(), false, Some(f(100))).unwrap();
    assert!(set_remap_len(&mut g.p, s, v, pts(), false, Some(Time::ZERO)).is_err());
    // with one what follows moves by the difference of the lengths, not to the last point
    set_remap_len(&mut g.p, s, v, pts(), true, Some(f(94))).unwrap();
    g.is("V1 0-94@100 94-194@500 | A1 0-94@100 94-194@500");
    g.ok();
}
#[test]
fn a_ramp_that_makes_the_clip_longer_ripples() {
    // QA: the clip was written with its new length first, so opening the time behind it divided it
    for r in [FrameRate::new(25, 1), R24, FrameRate::new(30000, 1001)] {
        let mut g = Rig::new(r);
        let (v, a) = g.put(0, 200, 300);
        g.put(100, 500, 550);
        let bed = g.put_a(0, 0, 200, "A2");
        let s = g.s;
        let p = |t, src| RemapPoint { t: r.from_frame(t), src: r.from_frame(src), interp: Interp::Linear, ..Default::default() };
        let (long, short) = (vec![p(0, 200), p(125, 325)], vec![p(0, 200), p(75, 275)]);
        set_remap(&mut g.p, s, v, long, true).unwrap();
        g.is("V1 0-125@200 125-175@500 | A1 0-100@200 125-175@500 | A2 0-200@0");
        assert_eq!((g.c(v).dur, g.c(a).dur, g.c(bed).dur), (g.f(125), g.f(100), g.f(200)));
        // and back: sound that has silence behind it ends where the picture does
        set_remap(&mut g.p, s, v, short, true).unwrap();
        g.is("V1 0-75@200 75-125@500 | A1 0-75@200 75-125@500 | A2 0-200@0");
        set_remap(&mut g.p, s, v, vec![p(0, 200), p(75, 260)], true).unwrap();
        g.is("V1 0-75@200 75-125@500 | A1 0-75@200 75-125@500 | A2 0-200@0");
    }
}
#[test]
fn sound_that_ends_early_is_no_edit_point() {
    // found by fuzzing: a short sound far before the picture's end pulled the edit point with it, markers went below zero
    for (to, want) in [
        (30, "V1 0-30@200 30-80@500 | A1 0-10@200 12-27@700 30-80@500"),
        (140, "V1 0-140@200 140-190@500 | A1 0-10@200 12-27@700 140-190@500"),
    ] {
        let mut g = Rig::new(R24);
        let (v, a) = g.put(0, 200, 300);
        g.put(100, 500, 550);
        let s = g.s;
        trim(&mut g.p, s, a, false, f(-90), false, false).unwrap();
        g.put_a(12, 700, 715, "A1");
        add_marker(&mut g.p, s, Marker { t: f(5), ..Default::default() }).unwrap();
        add_marker(&mut g.p, s, Marker { t: f(120), ..Default::default() }).unwrap();
        let pts = vec![RemapPoint { t: f(0), src: f(200), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(to), src: f(200 + to), interp: Interp::Linear, ..Default::default() }];
        set_remap(&mut g.p, s, v, pts, true).unwrap();
        g.is(want);
        let marks: Vec<i64> = g.seq().markers.iter().map(|m| R24.to_frame(m.t)).collect();
        assert_eq!(marks, [5, 120 + to - 100]);
    }
}
#[test]
fn a_ramp_respects_split_edits() {
    // the next sound begins 20 frames under the picture (J), or this one runs 20 frames under the next picture (L)
    for (by, longer, shorter) in [
        (-20, "V1 0-125@200 125-175@500 | A1 0-80@200 105-175@480", "V1 0-70@200 70-120@500 | A1 0-50@200 50-120@480"),
        (20, "V1 0-125@200 125-175@500 | A1 0-120@200 145-175@520", "V1 0-70@200 70-120@500 | A1 0-90@200 90-120@520"),
    ] {
        for (to, want) in [(125, longer), (70, shorter)] {
            let mut g = Rig::new(R24);
            let (v, a) = g.put(0, 200, 300);
            let (w, b) = g.put(100, 500, 550);
            let s = g.s;
            let (first, second) = if by < 0 { ((a, false), (b, true)) } else { ((b, true), (a, false)) };
            for (clip, head) in [first, second] {
                trim(&mut g.p, s, clip, head, f(by), false, false).unwrap();
            }
            let pts = vec![RemapPoint { t: f(0), src: f(200), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(to), src: f(200 + to), interp: Interp::Linear, ..Default::default() }];
            set_remap(&mut g.p, s, v, pts, true).unwrap();
            g.is(want);
            assert_eq!(g.c(w).link, g.c(b).link);
            assert_eq!(g.seq().tracks().map(|t| t.clips.len()).sum::<usize>(), 4, "nothing was divided");
        }
    }
}
#[test]
fn trimming_a_ramp_keeps_content() {
    let mut g = Rig::new(R24);
    let (v, _) = g.put(100, 100, 200);
    let s = g.s;
    let p = |t, s| RemapPoint { t: f(t), src: f(s), interp: Interp::Bezier, ..Default::default() };
    set_remap(&mut g.p, s, v, vec![p(0, 100), p(50, 130), p(100, 400)], false).unwrap();
    let at = |g: &Rig, n: i64| g.c(v).source_time(f(n));
    let before: Vec<Time> = (120..180).map(|n| at(&g, n)).collect();
    trim(&mut g.p, s, v, true, f(20), false, false).unwrap();
    trim(&mut g.p, s, v, false, f(-20), false, false).unwrap();
    assert_eq!((120..180).map(|n| at(&g, n)).collect::<Vec<_>>(), before);
    assert_eq!(g.c(v).src_in, g.c(v).source_range().0);
    assert_eq!(trim(&mut g.p, s, v, true, f(-5000), false, false).unwrap(), f(-120), "head handle: 20 of ramp + 100 at normal speed");
    g.ok();
}
// ------------------------------------------------------------------ transitions
#[test]
fn transitions_report_what_is_missing() {
    let mut g = Rig::new(R24);
    let (a, b, c) = (g.put(0, 0, 1000), g.put(1000, 0, 10), g.put(1010, 500, 600));
    let s = g.s;
    let t = |n: i64| Some(Transition { dur: f(n), ..Default::default() });
    let notes = set_transition(&mut g.p, s, b.0, true, t(40)).unwrap();
    assert_eq!(notes.len(), 3, "{notes:?}");
    assert!(notes[0].contains("shortened from 40 to 20 frames"), "{notes:?}");
    assert!(notes[1].contains("0 of 10 frames of media after") && notes[2].contains("0 of 10 frames of media before"), "{notes:?}");
    // the neighbour's transition leaves no room: both stay inside B
    let notes = set_transition(&mut g.p, s, c.0, true, t(10)).unwrap();
    assert!(notes.iter().any(|n| n.contains("shortened")), "{notes:?}");
    g.ok();
    set_transition(&mut g.p, s, b.0, true, None).unwrap();
    assert!(set_transition(&mut g.p, s, c.0, true, t(10)).unwrap().is_empty());
    assert_eq!(g.c(c.0).head.as_ref().unwrap().dur, f(10));
    assert_eq!(set_transition(&mut g.p, s, b.0, false, t(4)).unwrap().len(), 1, "tail next to a clip does not play");
    for (clip, kind) in [(a.0, "audio_fade"), (a.1, "cross_dissolve"), (a.0, "nope")] {
        let e = set_transition(&mut g.p, s, clip, true, Some(Transition { kind: kind.into(), ..Default::default() })).unwrap_err().to_string();
        assert!(e.contains("Valid: "), "{e}");
    }
    set_transition(&mut g.p, s, a.1, false, Some(Transition { kind: "audio_fade".into(), dur: f(12), ..Default::default() })).unwrap();
    assert!(set_transition(&mut g.p, s, a.0, true, Some(Transition { align: 3.0, ..Default::default() })).is_err());
    g.ok();
}
#[test]
fn transitions_follow_their_clip() {
    let mut g = Rig::new(R24);
    let (a, b) = (g.put(0, 100, 200), g.put(100, 500, 600));
    let s = g.s;
    set_transition(&mut g.p, s, b.0, true, Some(Transition { dur: f(20), ..Default::default() })).unwrap();
    // something new between them: the transition now blends from it
    let (src, t) = (range(g.m, R24, 700, 730), f(100));
    place(&mut g.p, s, &src, PlaceMode::Insert, t, None, None, None).unwrap();
    assert_eq!(g.c(b.0).head.as_ref().unwrap().dur, f(20));
    // the left neighbour shrinks: clamped
    let mid = g.track("V1").clips[1].id;
    trim(&mut g.p, s, mid, true, f(26), false, true).unwrap();
    assert_eq!(g.c(b.0).head.as_ref().unwrap().dur, f(8));
    let right = split(&mut g.p, s, f(140), &[], true).unwrap();
    assert!(g.c(b.0).head.is_some() && right.iter().all(|r| g.c(*r).head.is_none()));
    remove_clips(&mut g.p, s, &[b.0], true, true).unwrap();
    assert!(g.seq().tracks().flat_map(|t| &t.clips).all(|c| c.head.is_none()));
    let _ = a;
    g.ok();
}
/// A cut through a clip leaves the transitions of both of its ends where they are, as they are: the one before on the first part, the one behind on the last; at
/// the cut there is none, on either side, and those of the neighbours stay theirs. Cut inside of one, it goes on in the next part.
#[test]
fn a_split_keeps_the_transitions_of_both_ends() {
    for at in [&[130][..], &[130, 170], &[170, 130], &[104], &[196]] {
        let mut g = Rig::new(R24);
        let (_, b, c) = (g.put(0, 100, 200), g.put(100, 500, 600), g.put(200, 900, 1000));
        let s = g.s;
        let t = |n: i64, kind: &str| Some(Transition { dur: f(n), kind: kind.into(), align: 0.5, ..Default::default() });
        set_transition(&mut g.p, s, b.0, true, t(20, "cross_dissolve")).unwrap();
        set_transition(&mut g.p, s, c.0, true, t(16, "wipe")).unwrap();
        // one that ends on nothing: the tail of the last clip
        set_transition(&mut g.p, s, c.0, false, t(12, "dip_to_color")).unwrap();
        let before: Vec<_> = [b.0, c.0].iter().map(|i| (g.c(*i).head.clone(), g.c(*i).tail.clone())).collect();
        assert!(before[0].0.is_some() && before[1].0.is_some() && before[1].1.is_some());
        for x in at {
            split(&mut g.p, s, f(*x), &[], true).unwrap();
        }
        let inside = at[0] == 104 || at[0] == 196;
        if inside {
            // four frames are left of the side that was cut: the same transition, also over the part behind (or in front of) the cut
            let (i, n) = if at[0] == 104 { (b.0, 0) } else { (c.0, 1) };
            let (now, was) = (g.c(i).head.clone().unwrap(), before[n].0.clone().unwrap());
            assert_eq!(now, was, "{at:?}");
            let others = if n == 0 { g.c(c.0).head.clone() } else { g.c(b.0).head.clone() };
            assert_eq!(others, before[1 - n].0, "{at:?}: the other end");
            assert!(g.track("V1").clips.iter().all(|k| [b.0, c.0].contains(&k.id) || k.head.is_none()), "{at:?}");
            g.ok();
            continue;
        }
        let parts: Vec<ClipRef> = g.track("V1").clips.iter().filter(|k| k.start >= f(100) && k.end() <= f(200)).cloned().collect();
        assert_eq!(parts.len(), at.len() + 1);
        for (i, k) in parts.iter().enumerate() {
            assert_eq!(k.head, if i == 0 { before[0].0.clone() } else { None }, "{at:?}: part {i}");
            assert_eq!(k.tail, None, "{at:?}: part {i}");
        }
        assert_eq!((g.c(c.0).head.clone(), g.c(c.0).tail.clone()), before[1], "{at:?}: the neighbour");
        // the last clip of the track: its tail goes with its last part
        let right = split(&mut g.p, s, f(250), &[], true).unwrap();
        let last = right.iter().map(|r| g.c(*r)).find(|k| g.track("V1").clips.iter().any(|x| x.id == k.id)).unwrap();
        assert_eq!((last.head.clone(), last.tail.clone()), (None, before[1].1.clone()), "{at:?}: the tail");
        assert_eq!((g.c(c.0).head.clone(), g.c(c.0).tail.clone()), (before[1].0.clone(), None), "{at:?}: the head");
        // put together again they are whole
        g.ok();
        for k in parts[..parts.len() - 1].iter() {
            join_through(&mut g.p, s, parts[0].id).unwrap();
            let _ = k;
        }
        join_through(&mut g.p, s, c.0).unwrap();
        assert_eq!([b.0, c.0].iter().map(|i| (g.c(*i).head.clone(), g.c(*i).tail.clone())).collect::<Vec<_>>(), before, "{at:?}: joined");
        g.ok();
    }
}
