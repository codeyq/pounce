//! Courses of keyframes that no format has (free curves and paths, eases with a course of their own, what repeats outside of the keyframes): other
//! applications get them frame by frame, and are told so.
mod common;
use common::*;
use pn_base::*;
use pn_interchange::*;
use pn_model::*;
use std::sync::Arc;

#[test]
fn courses_are_written_frame_by_frame() {
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    let mut rng = Rng(7);
    let mut p = Project { default_rate: rate, default_w: 1920, default_h: 1080, ..Default::default() };
    let m = media(&mut p, &mut rng, rate, 0);
    let id = p.add_sequence(Sequence { name: "T".into(), rate, width: 1920, height: 1080, ..Default::default() });
    p.active_sequence = id;
    let sv = schemas::clip_video();
    let sa = schemas::clip_audio();
    let key = |t: i64, v: [f32; 2], i: Interp| Keyframe { interp: i, ease: [0.0; 4], ..Keyframe::vec(f(t), [v[0], v[1], 0.0, 0.0]) };
    let free = |t: i64, v: [f32; 2], i: Interp, h: [[f32; 2]; 2]| Keyframe { ease: curves::EASE_LINEAR, h: h.map(|h| [h[0], h[1], 0.0, 0.0]), ..key(t, v, i) };
    let around = |before, after| Around { before, after };
    // (parameter, keyframes, what is outside of them); the clip shows frames 10 to 110 of its own time
    let cases: Vec<(&str, Vec<Keyframe>, Around)> = vec![
        ("opacity", vec![key(30, [10.0, 0.0], Interp::Bounce), key(60, [90.0, 0.0], Interp::Linear)], Around::STAY),
        ("opacity", vec![key(30, [10.0, 0.0], Interp::Spring), key(60, [80.0, 0.0], Interp::Elastic), key(90, [60.0, 0.0], Interp::Linear)], Around::STAY),
        ("opacity", vec![key(30, [10.0, 0.0], Interp::Linear), key(50, [90.0, 0.0], Interp::Linear)], around(Again::Loop, Again::PingPong)),
        ("rotation", vec![key(30, [0.0, 0.0], Interp::Linear), key(50, [15.0, 0.0], Interp::Linear)], around(Again::Relative, Again::Relative)),
        ("opacity", vec![free(20, [10.0, 0.0], Interp::Spline, [[60.0, 0.0], [20.0, 0.0]]), key(80, [30.0, 0.0], Interp::Linear)], Around::STAY),
        ("position", vec![free(20, [0.0, 0.0], Interp::Path, [[0.0, 200.0], [0.0, 200.0]]), key(80, [300.0, 0.0], Interp::Linear)], Around::STAY),
    ];
    for (param, keys, round) in cases {
        let mut video = ParamSet::default();
        video.set_keys(sv, param, keys.clone()).unwrap();
        video.set_around(sv, param, round).unwrap();
        let mut audio = ParamSet::default();
        if param == "opacity" {
            audio.set_keys(sa, "volume", keys.iter().map(|k| Keyframe { v: [k.v[0] / 10.0 - 12.0, 0.0, 0.0, 0.0], h: k.h.map(|h| h.map(|x| x / 10.0)), ..*k }).collect()).unwrap();
            audio.set_around(sa, "volume", round).unwrap();
        }
        let (a, b, link) = (p.new_id(), p.new_id(), p.new_id());
        let clip = |id: Id| Clip { id, kind: ClipKind::Media, media: m, start: f(50), dur: f(100), src_in: f(1000), key_origin: f(10), link, ..Default::default() };
        let v = Track { id: p.new_id(), clips: vec![Arc::new(Clip { video: video.clone(), ..clip(a) })], ..Default::default() };
        let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(Clip { audio: audio.clone(), ..clip(b) })], ..Default::default() };
        let q = p.seq_mut(id).unwrap();
        (q.video, q.audio) = (vec![Arc::new(v)], vec![Arc::new(t)]);
        for format in [Format::Fcpxml, Format::Xmeml] {
            let (back, seq, out, _) = round_trip(&p, id, format);
            assert!(out.iter().any(|w| w.what.contains("every frame")), "{format:?} {param}: {out:?}");
            let q = back.seq(seq).unwrap();
            let (c, s) = (&q.video[0].clips[0], &q.audio[0].clips[0]);
            // (the one that writes degrees and shares of the picture does so in six digits)
            for n in 0..100 {
                let (want, got) = (video.value(sv, param, f(10 + n)), c.video.value(sv, param, c.local_time(c.start + f(n))));
                assert!((0..2).all(|x| (want[x] - got[x]).abs() < 0.02), "{format:?} {param} frame {n}: {got:?} for {want:?}");
                let (want, got) = (audio.value(sa, "volume", f(10 + n)), s.audio.value(sa, "volume", s.local_time(s.start + f(n))));
                assert!((want[0] - got[0]).abs() < 0.02, "{format:?} volume frame {n}: {got:?} for {want:?}");
            }
            // what stands still needs no keyframes
            let k = c.video.keys(param).unwrap().len();
            assert!(k <= if round.stays() { (keys[keys.len() - 1].t - keys[0].t).0 as usize / f(1).0 as usize + 3 } else { 103 }, "{format:?} {param}: {k}");
        }
    }
    // straight lines are not written out
    let mut video = ParamSet::default();
    video.set_keys(sv, "opacity", vec![key(30, [10.0, 0.0], Interp::Linear), key(60, [90.0, 0.0], Interp::Linear)]).unwrap();
    Arc::make_mut(&mut Arc::make_mut(&mut p.seq_mut(id).unwrap().video[0]).clips[0]).video = video;
    Arc::make_mut(&mut Arc::make_mut(&mut p.seq_mut(id).unwrap().audio[0]).clips[0]).audio = ParamSet::default();
    let (back, seq, out, _) = round_trip(&p, id, Format::Fcpxml);
    assert!(!out.iter().any(|w| w.what.contains("every frame")) && back.seq(seq).unwrap().video[0].clips[0].video.keys("opacity").unwrap().len() == 2, "{out:?}");
}

/// Keyframes of the axes by themselves, which no format has: the place of every frame, and the note says it. What other programs have by itself (the sides of a crop, one after
/// the other) comes in with its own times and ways, and one that stands still takes nothing from the others.
#[test]
fn axes_by_themselves_go_out_frame_by_frame_and_come_in_as_they_are() {
    let rate = FrameRate::new(25, 1);
    let f = |n: i64| rate.from_frame(n);
    let mut rng = Rng(7);
    let mut p = Project { default_rate: rate, default_w: 1920, default_h: 1080, ..Default::default() };
    let m = media(&mut p, &mut rng, rate, 0);
    let id = p.add_sequence(Sequence { name: "T".into(), rate, width: 1920, height: 1080, ..Default::default() });
    p.active_sequence = id;
    let sv = schemas::clip_video();
    let key = |t: i64, v: f32, ease: Option<[f32; 4]>| Keyframe { interp: if ease.is_some() { Interp::Bezier } else { Interp::Linear }, ease: ease.unwrap_or(EASE_DEFAULT), ..Keyframe::new(f(t), v) };
    let mut video = ParamSet::default();
    for (param, k) in [("position", 1.0), ("zoom", 0.01), ("crop", 0.2), ("anchor", 0.1)] {
        let n = sv.def(param).unwrap().ty.comps();
        video.set_keys(sv, param, (0..3).map(|i| Keyframe::vec(f(20 + 30 * i), [(60.0 + i as f32 * 40.0) * k, (90.0 - i as f32 * 20.0) * k, 80.0 * k, (50.0 + (i % 2) as f32 * 30.0) * k]).with(Interp::Linear)).collect()).unwrap();
        video.separate(sv, param).unwrap();
        video
            .change_keys(sv, param, |c, l| {
                let mut l = l.to_vec();
                match c.unwrap() {
                    0 => (l[0].interp, l[0].ease) = (Interp::Bezier, [0.9, 0.0, 0.1, 1.0]),
                    1 => (l[1].t, l[2].t) = (f(47), f(93)),
                    _ => drop(l.remove(1)),
                }
                Ok(l)
            })
            .unwrap();
        assert!(video.split(param) && n >= 2);
    }
    let clip = Clip { id: p.new_id(), kind: ClipKind::Media, media: m, start: f(50), dur: f(100), src_in: f(1000), key_origin: f(10), video: video.clone(), ..Default::default() };
    let v = Track { id: p.new_id(), clips: vec![Arc::new(clip)], ..Default::default() };
    p.seq_mut(id).unwrap().video = vec![Arc::new(v)];
    for format in [Format::Fcpxml, Format::Xmeml] {
        let (back, seq, out, _) = round_trip(&p, id, format);
        assert!(out.iter().any(|w| w.what.contains("single axes")), "{format:?}: {out:?}");
        let c = &back.seq(seq).unwrap().video[0].clips[0];
        let mut seen = 0;
        for param in ["position", "zoom", "crop"] {
            for n in 0..100 {
                let (want, got) = (video.value(sv, param, f(10 + n)), c.video.value(sv, param, c.local_time(c.start + f(n))));
                let (d, uneven) = (sv.def(param).unwrap().ty.comps(), format == Format::Xmeml && param == "zoom");
                // (that format has one number for the size of a picture)
                assert!((0..if uneven { 1 } else { d }).all(|x| (want[x] - got[x]).abs() < 0.03), "{format:?} {param} frame {n}: {got:?} for {want:?}");
                seen += 1
            }
        }
        assert_eq!(seen, 300);
    }
    // one list of the same keyframes has no note
    let mut whole = ParamSet::default();
    whole.set_keys(sv, "position", (0..3).map(|i| Keyframe::vec(f(20 + 30 * i), [i as f32, 9.0, 0.0, 0.0])).collect()).unwrap();
    let mut q = p.clone();
    Arc::make_mut(&mut Arc::make_mut(&mut q.seq_mut(id).unwrap().video[0]).clips[0]).video = whole.clone();
    let (_, _, out, _) = round_trip(&q, id, Format::Fcpxml);
    assert!(!out.iter().any(|w| w.what.contains("axes")), "{out:?}");
    // coming in: each by itself
    let lists: Vec<Vec<Keyframe>> = vec![vec![key(20, 10.0, Some([0.42, 0.0, 1.0, 1.0])), key(60, 50.0, None)], vec![key(30, 5.0, None), key(80, 25.0, None)], vec![], vec![key(20, 7.0, None)]];
    let want = |t: Time| -> [f32; 4] { std::array::from_fn(|c| if lists[c].is_empty() { 3.0 } else { pn_model::eval_keys(&lists[c], t, false)[0] }) };
    let mut s = ParamSet::default();
    for (c, l) in lists.iter().enumerate() {
        if l.is_empty() { s.put_axis_still(sv, "crop", c, 3.0).unwrap() } else { s.put_axis_list(sv, "crop", c, l.clone()).unwrap() }
    }
    assert!(s.split("crop"));
    for n in 0..120 {
        assert_eq!(s.value(sv, "crop", f(n)), want(f(n)), "frame {n}");
    }
    // the same times and ways for all that move: one list, as the files of Pounce itself have it
    let mut s = ParamSet::default();
    for c in 0..4 {
        let l: Vec<Keyframe> = lists[0].iter().map(|k| Keyframe { v: [k.v[0] + c as f32, 0.0, 0.0, 0.0], ..*k }).collect();
        if c == 2 { s.put_axis_still(sv, "crop", c, 3.0).unwrap() } else { s.put_axis_list(sv, "crop", c, l).unwrap() }
    }
    let k = s.keys("crop").unwrap();
    assert!(!s.split("crop") && k.len() == 2 && k[0].interp == Interp::Bezier && k[0].v == [10.0, 11.0, 3.0, 13.0] && k[1].v == [50.0, 51.0, 3.0, 53.0], "{k:?}");
}
/// A crop in a file of another program whose sides have keyframes at times of their own, the others standing: every side does what the file says.
#[test]
fn sides_of_a_crop_come_in_with_their_own_keyframes() {
    let k = |t: i64, v: f64| format!(r#"<keyframe time="{t}/25s" value="{v}"/>"#);
    let side = |n: &str, v: &str, keys: &str| if keys.is_empty() { format!(r#"<param name="{n}" value="{v}"/>"#) } else { format!(r#"<param name="{n}"><keyframeAnimation>{keys}</keyframeAnimation></param>"#) };
    let text = format!(
        r#"<?xml version="1.0"?><!DOCTYPE fcpxml><fcpxml version="1.10"><resources><format id="r1" frameDuration="1/25s" width="1920" height="1080"/><asset id="a1" name="A" uid="X" start="0s" duration="100s" hasVideo="1" format="r1"><media-rep kind="original-media" src="file:///Volumes/M/A.mov"/></asset></resources><library><event name="E"><project name="P"><sequence format="r1" duration="4s"><spine><asset-clip ref="a1" offset="0s" name="A" start="0s" duration="4s"><adjust-crop mode="trim"><trim-rect>{}{}{}{}</trim-rect></adjust-crop></asset-clip></spine></sequence></project></event></library></fcpxml>"#,
        side("left", "", &(k(10, 0.0) + &k(60, 20.0))),
        side("top", "", &(k(30, 5.0) + &k(90, 10.0))),
        side("right", "4", ""),
        side("bottom", "6", "")
    );
    let mut p = Project::default();
    let r = import(&mut p, text.as_bytes(), "fcpxml", &ImportOptions::default()).unwrap();
    let q = p.seq(r.sequences[0]).unwrap();
    let (sv, c) = (schemas::clip_video(), q.video.iter().flat_map(|t| &t.clips).next().unwrap().clone());
    let at = |n: i64| c.video.value(sv, "crop", c.local_time(c.start + q.rate.from_frame(n)));
    // left, right, top, bottom, in shares of what they are at their keyframes
    let full = at(99);
    let share = |n: i64, a: i64, b: i64| ((n - a) as f32 / (b - a) as f32).clamp(0.0, 1.0);
    assert!(full[0] > 10.0 && full[1] > 1.0 && full[2] > 10.0 && full[3] > 10.0, "{full:?}");
    for n in 0..100 {
        let (v, l) = (at(n), full[0] * share(n, 10, 60));
        let t = full[2] * (0.5 + 0.5 * share(n, 30, 90));
        assert!((v[0] - l).abs() < 0.05 && (v[2] - t).abs() < 0.05 && v[1] == full[1] && v[3] == full[3], "frame {n}: {v:?} instead of {l}, {t} of {full:?}");
    }
}
