//! What a plan asks for: every frame the renderer will look at, the right ones at any frame rate.
mod common;
use common::*;
use parking_lot::Mutex;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use std::collections::HashSet;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(24, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn media(p: &mut Project, edit: impl Fn(&mut VideoStream)) -> Id {
    let mut v = VideoStream {
        width: 64,
        height: 64,
        coded_w: 64,
        coded_h: 64,
        par: 1.0,
        rate: R,
        frames: 2400,
        duration: f(2400),
        bit_depth: 10,
        chroma: 444,
        ..Default::default()
    };
    edit(&mut v);
    let info = MediaInfo { video: vec![v], duration: f(2400), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
    p.add_media(MediaItem { name: "/m".into(), path: "/m".into(), info, ..Default::default() })
}
fn timeline(p: &mut Project, c: Clip) -> Id {
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { width: 64, height: 64, rate: R, video: vec![Arc::new(t)], ..Default::default() })
}
fn clip(p: &mut Project, media: Id, n: i64) -> Clip {
    Clip { id: p.new_id(), media, dur: f(n), src_in: f(100), ..Default::default() }
}
fn temporal(p: &mut Project, kind: &str) -> Effect {
    let mut e = Effect::new(p.new_id(), kind);
    let s = schemas::video_fx(kind).unwrap();
    e.params.set_f(s, "frames", 2.0).unwrap();
    for k in ["t_luma", "t_chroma"] {
        let _ = e.params.set_f(s, k, 80.0);
    }
    e
}
fn plan(p: &Project, s: Id, n: i64) -> Plan {
    let p = Arc::new(p.clone());
    let s = p.seq(s).unwrap().clone();
    Plan::build(&p, &s, f(n), &opts(64, 64))
}
/// Rendering asks for nothing that the plan did not announce.
fn announced(plan: &Plan, frame: &FrameRef) {
    let all: HashSet<(String, i64, i32)> = plan.all_needs().iter().map(|n| (n.path.clone(), n.t.0, n.step)).collect();
    assert_eq!(all.len(), plan.all_needs().len(), "each frame once");
    let asked = Mutex::new(HashSet::new());
    render_plan(plan, &|n: &Need| {
        asked.lock().insert((n.path.clone(), n.t.0, n.step));
        Some(frame.clone())
    });
    let asked = asked.into_inner();
    assert!(!asked.is_empty() && asked.is_subset(&all), "asked for {:?} of {}", asked.difference(&all).collect::<Vec<_>>(), all.len());
}

#[test]
fn every_frame_is_announced() {
    let grey = frame_rgba(&Pic::flat(64, 64, [0.4, 0.4, 0.4, 1.0]));
    for kind in ["noise_reduction", "flicker_removal"] {
        let mut p = Project::default();
        let m = media(&mut p, |_| {});
        let inner = clip(&mut p, m, 100);
        let inner = timeline(&mut p, inner);
        // a compound with a temporal effect, alone, nested once more and in a transition
        let fx = temporal(&mut p, kind);
        let c = Clip { kind: ClipKind::Compound, sequence: inner, media: 0, src_in: Time::ZERO, fx: vec![fx], ..clip(&mut p, 0, 60) };
        let s = timeline(&mut p, c.clone());
        announced(&plan(&p, s, 10), &grey);
        let outer = Clip {
            kind: ClipKind::Compound,
            sequence: s,
            media: 0,
            src_in: Time::ZERO,
            fx: vec![temporal(&mut p, kind)],
            ..clip(&mut p, 0, 60)
        };
        let o = timeline(&mut p, outer);
        announced(&plan(&p, o, 10), &grey);
        let faded = Clip { head: Some(Transition { dur: f(20), ..Default::default() }), ..c };
        let o = timeline(&mut p, faded);
        announced(&plan(&p, o, 10), &grey);
    }
    // blending, interlaced and temporal noise reduction of nodes
    for retime in [RetimeMode::Nearest, RetimeMode::Blend, RetimeMode::OpticalFlow] {
        for interlaced in [false, true] {
            let mut p = Project::default();
            let m = media(&mut p, |v| v.interlaced = interlaced);
            let n = Node {
                id: p.new_id(),
                kind: NodeType::Fx,
                fx: "noise_reduction".into(),
                params: temporal(&mut p, "noise_reduction").params,
                ..Default::default()
            };
            let grade = Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
            let c = Clip { retime, speed: 0.4, grade, ..clip(&mut p, m, 100) };
            let s = timeline(&mut p, c);
            announced(&plan(&p, s, 11), &grey);
        }
    }
}
/// Frames of 1/30 s whose average rate says otherwise: what is blended follows from when the frames are shown.
#[test]
fn blending_follows_the_frames_own_times() {
    let pts = |i: i64| Time::from_secs(i as f64 / 30.0);
    let flat: Vec<FrameRef> = (0..130)
        .map(|i| {
            let v = (i % 2) as f32;
            frame_rgba_at(&Pic::flat(64, 64, [v, v, v, 1.0]), i, pts(i))
        })
        .collect();
    let at = |n: &Need| {
        let i = (0..flat.len()).rev().find(|i| pts(*i as i64) <= n.t).unwrap_or(0);
        flat.get((i as i64 + n.step as i64).clamp(0, 129) as usize).cloned()
    };
    for mix in [0.0f64, 0.25, 0.5, 0.75] {
        let mut p = Project::default();
        let m = media(&mut p, |v| (v.vfr, v.rate, v.alpha) = (true, FrameRate::new(2983, 100), false));
        let c = Clip { retime: RetimeMode::Blend, src_in: Time::from_secs((100.0 + mix) / 30.0 + 1e-7), ..clip(&mut p, m, 100) };
        let s = timeline(&mut p, c);
        let pl = plan(&p, s, 0);
        let Item::Layer(l) = &pl.items[0] else { panic!() };
        assert!(matches!(l.content, Content::Frame { blend: Some(_), .. }));
        assert_eq!(pl.needs.iter().map(|n| n.step).collect::<Vec<_>>(), [0, 1]);
        // light mixes: frame 100 is black, 101 white
        let v = render_plan(&pl, &at).at(32, 32)[0];
        let want = (mix as f32).powf(1.0 / 2.4);
        assert!((v - want).abs() < 4e-3, "mix {mix}: {v} want {want}");
    }
    // constant rates need one frame where one is enough
    let mut p = Project::default();
    let m = media(&mut p, |_| {});
    let c = Clip { retime: RetimeMode::Blend, ..clip(&mut p, m, 100) };
    let s = timeline(&mut p, c);
    assert_eq!(plan(&p, s, 5).needs.len(), 1);
    assert!((f(100) + f(3) - Need { step: 3, ..plan(&p, s, 0).needs[0].clone() }.about()).0.abs() <= 3);
}
/// Slow motion played backwards mixes with the frame it is going to, the earlier one: it is the mirror of the same clip played forwards.
#[test]
fn reversed_slow_motion_mirrors_forward() {
    const N: i64 = 40;
    // light grows with the frame number: a mix tells which frames it is of
    let pts = |i: i64| f(i);
    let frames: Vec<FrameRef> = (0..N)
        .map(|i| {
            let v = (0.01 + i as f32 * 0.02).powf(1.0 / 2.4);
            frame_rgba_at(&Pic::flat(64, 64, [v, v, v, 1.0]), i, pts(i))
        })
        .collect();
    for vfr in [false, true] {
        for speed in [0.5, 0.25, 0.4] {
            let place = |reverse: bool, k: i64| {
                let mut p = Project::default();
                let m = media(&mut p, |v| (v.frames, v.duration, v.vfr) = (N, f(N), vfr));
                p.media_mut(m).unwrap().info.duration = f(N);
                // frames 10 to 30
                let dur = Time((f(20).0 as f64 / speed).round() as i64);
                let c = Clip { retime: RetimeMode::Blend, speed, reverse, src_in: f(10), dur, ..clip(&mut p, m, 1) };
                let s = timeline(&mut p, c);
                let pl = plan(&p, s, k);
                let at = |n: &Need| frames.get((R.to_frame(n.t) + n.step as i64).clamp(0, N - 1) as usize).cloned();
                announced(&pl, &frames[0]);
                let v = render_plan(&pl, &at).at(32, 32)[0] as f64;
                (v.powf(2.4) - 0.01) / 0.02
            };
            let count = (20.0 / speed).round() as i64;
            for k in 1..count {
                let (a, b) = (place(false, k), place(true, count - k));
                assert!((a - (10.0 + k as f64 * speed)).abs() < 0.06, "{speed} forwards frame {k}: {a}");
                // the first instant of a mirrored frame is the end of the original one
                assert!((a - b - 1.0).abs() < 0.1, "{speed} vfr {vfr}: {a} at {k} forwards, {b} at the mirrored moment");
            }
        }
    }
}
