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
