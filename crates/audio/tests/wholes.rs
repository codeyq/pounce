//! V-6, N1 and N3: a compound clip sounds like what it was made of, and so does what comes out of it again. Random timelines with the settings of
//! their tracks; what cannot be kept is refused with its reason.
mod common;
use common::*;
use pn_audio::dsp::math::Rng;
use pn_base::{FrameRate, Id, Time};
use pn_model::edit::*;
use pn_model::*;
use std::collections::BTreeMap;
use std::sync::Arc;

const FRAMES: i64 = 140;
struct Gen(Rng);
impl Gen {
    fn n(&mut self, n: usize) -> usize {
        (self.0.unit() * n as f64) as usize % n.max(1)
    }
    fn chance(&mut self, p: f64) -> bool {
        self.0.unit() < p
    }
}
/// How far the settings of the tracks go.
#[derive(Copy, Clone, PartialEq)]
enum Strips {
    /// Gain, pan, width, phase, mute, solo.
    Plain,
    /// Equaliser, dynamics, ducking, effects.
    Memory,
}
fn timeline(seed: u64, rate: FrameRate, strips: Strips) -> Rig {
    let mut g = Gen(Rng(seed * 7919 + 3));
    let n = 2 + g.n(3);
    let mut r = Rig::new(n);
    {
        let s = r.seq_mut();
        s.rate = rate;
        s.width = 64;
        s.height = 64;
    }
    let f = |n: i64| rate.from_frame(n);
    let media: Vec<Id> = (0..3)
        .map(|k| {
            let data = if k == 1 { noise(seed + k, 0.2, SR as usize * 9) } else { music(seed * 3 + k, SR as usize * 9) };
            r.media(if k == 1 { 1 } else { 2 }, data)
        })
        .collect();
    for t in 0..n {
        let mut at = g.n(12) as i64;
        while at < FRAMES - 10 {
            let len = (8 + g.n(40) as i64).min(FRAMES - at);
            let id = r.p.new_id();
            let mut c = Clip { id, media: media[g.n(3)], start: f(at), dur: f(len), src_in: f(20 + g.n(40) as i64), ..Default::default() };
            let s = schemas::clip_audio();
            if g.chance(0.3) {
                c.audio.set_f(s, "volume", -(g.n(10) as f32)).unwrap()
            }
            if g.chance(0.2) {
                c.audio.set_f(s, "pan", g.n(100) as f32 - 50.0).unwrap()
            }
            if g.chance(0.2) {
                c.fade_in = f(1 + g.n(4) as i64)
            }
            if g.chance(0.2) {
                c.fade_out = f(1 + g.n(4) as i64)
            }
            c.enabled = !g.chance(0.08);
            if g.chance(0.1) {
                c.speed = [0.5, 2.0][g.n(2)];
                c.preserve_pitch = false
            }
            let tr = Transition { kind: "audio_fade".into(), dur: f((2 + g.n(6) as i64).min(len / 3).max(2)), align: [0.0, 0.5, 1.0][g.n(3)], off: g.chance(0.15), ..Default::default() };
            if g.chance(0.4) {
                let room = r.track_mut(t).clips.last().filter(|p| p.end() == c.start).map_or(Time::MAX, |p| p.dur.mul_f64(0.3));
                c.head = Some(tr.clone()).filter(|h| h.dur <= room)
            }
            if g.chance(0.2) {
                c.tail = Some(tr)
            }
            r.track_mut(t).clips.push(Arc::new(c));
            at += len + if g.chance(0.6) { 0 } else { g.n(20) as i64 };
        }
        let mut set: Vec<(&str, f32)> = vec![];
        if g.chance(0.5) {
            set.push(("volume", -(g.n(18) as f32)))
        }
        if g.chance(0.3) {
            set.push(("pan", g.n(100) as f32 - 50.0))
        }
        if g.chance(0.2) {
            set.push(("width", g.n(200) as f32))
        }
        if g.chance(0.1) {
            set.push(("phase", 1.0))
        }
        if strips == Strips::Memory {
            if g.chance(0.3) {
                set.extend([("eq_on", 1.0), ("eq2_gain", 6.0)])
            }
            if g.chance(0.3) {
                set.extend([("comp_on", 1.0), ("comp_threshold", -24.0), ("comp_ratio", 4.0)])
            }
            if g.chance(0.1) {
                set.push(("lim_on", 1.0))
            }
            if g.chance(0.35) {
                set.extend([("duck_on", 1.0), ("duck_source", ((t + 1) % n) as f32), ("duck_release", 200.0)])
            }
            if g.chance(0.15) {
                let e = Effect::new(r.p.new_id(), ["reverb", "stereo_tool", "filter"][g.n(3)]);
                r.track_mut(t).afx.push(e)
            }
        }
        r.strip(t, &set);
        if g.chance(0.25) {
            let s = schemas::track_audio();
            let v = &mut r.track_mut(t).audio;
            v.set_keys(s, "volume", vec![Keyframe::new(f(10), -10.0), Keyframe::new(f(70), 0.0), Keyframe::new(f(120), -20.0)]).unwrap()
        }
        r.track_mut(t).muted = g.chance(0.2);
        r.track_mut(t).solo = g.chance(0.12);
    }
    // a picture that some of the sound is linked to
    let v = r.p.new_id();
    let t = Track { id: v, kind: TrackKind::Video, name: "V1".into(), ..Default::default() };
    r.seq_mut().video.push(Arc::new(t));
    for i in 0..r.seq_mut().audio[0].clips.len() {
        let (id, link) = (r.p.new_id(), r.p.new_id());
        let c = &r.seq_mut().audio[0].clips[i];
        let x = Clip { id, link, kind: ClipKind::Generator, generator: "solid".into(), start: c.start, dur: c.dur, ..Default::default() };
        Arc::make_mut(&mut r.track_mut(0).clips[i]).link = link;
        Arc::make_mut(&mut r.seq_mut().video[0]).clips.push(Arc::new(x));
    }
    r
}
fn selection(g: &mut Gen, s: &Sequence) -> (&'static str, Vec<Id>) {
    let all = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect::<Vec<_>>();
    match g.n(5) {
        0 => ("all", all(s)),
        1 => {
            let keep: Vec<bool> = s.audio.iter().map(|_| g.chance(0.6)).collect();
            let v: Vec<Id> = s.audio.iter().zip(&keep).filter(|x| *x.1).flat_map(|x| &x.0.clips).map(|c| c.id).collect();
            ("some tracks", if v.is_empty() { all(s) } else { v })
        }
        2 => {
            let (a, b) = (g.n(60) as i64, 70 + g.n(70) as i64);
            let (a, b) = (s.rate.from_frame(a), s.rate.from_frame(b));
            let v: Vec<Id> = s.tracks().flat_map(|t| &t.clips).filter(|c| c.start < b && c.end() > a).map(|c| c.id).collect();
            ("a range", if v.is_empty() { all(s) } else { v })
        }
        3 => {
            let t = &s.audio[g.n(s.audio.len())];
            let v: Vec<Id> = t.clips.iter().filter(|_| g.chance(0.5)).map(|c| c.id).collect();
            ("part of a track", if v.is_empty() { all(s) } else { v })
        }
        _ => {
            let v: Vec<Id> = s.tracks().flat_map(|t| &t.clips).filter(|_| g.chance(0.4)).map(|c| c.id).collect();
            ("here and there", if v.is_empty() { all(s) } else { v })
        }
    }
}
/// All that is rendered: to the end of the timeline.
fn mix(r: &Rig, end: Time) -> Vec<f32> {
    assert_eq!(r.p.seq(1).unwrap().duration(), end);
    r.render(0, end.to_scale(SR as i64) as usize)
}
/// Loudest difference, dBFS, away from the anti-click ramps at the cuts (1 ms) where a sound is divided.
fn difference(r: &Rig, a: &[f32], b: &[f32], near: &[Time]) -> (f64, String) {
    let near: Vec<i64> = near.iter().map(|t| t.to_scale(SR as i64)).collect();
    let d = a.iter().zip(b).enumerate().filter(|(i, _)| !near.iter().any(|n| (*n - (*i / 2) as i64).abs() < 120)).fold((0.0f32, 0), |m, (i, (a, b))| if (a - b).abs() > m.0 { ((a - b).abs(), i / 2) } else { m });
    let s = r.p.seq(1).unwrap();
    let at = Time::from_scale(d.1 as i64, SR as i64);
    let fr = |t: Time| t.0 as f64 / s.rate.frame_dur().0 as f64;
    let here = s.tracks().flat_map(|t| &t.clips).filter(|c| c.start <= at && c.end() >= at).map(|c| format!("{} {}-{}", c.id, fr(c.start), fr(c.end()))).collect::<Vec<_>>().join(", ");
    (db(d.0 as f64), format!("at frame {:.2} ({here})", fr(at)))
}
/// With SHOW=1 SEED=n: what the case is.
fn show(was: &Project, now: &Project, inner: Id) {
    if std::env::var_os("SHOW").is_none() {
        return;
    }
    let rate = was.seq(1).unwrap().rate;
    let fr = |t: Time| t.0 as f64 / rate.frame_dur().0 as f64;
    for (n, s) in [("before", was.seq(1).unwrap()), ("after", now.seq(1).unwrap()), ("inside", now.seq(inner).unwrap())] {
        for t in &s.audio {
            let set: Vec<_> = t.audio.iter().map(|v| (v.id.to_string(), v.v[0], v.keys.as_ref().map(|k| k.iter().map(|k| fr(k.t)).collect::<Vec<_>>()))).collect();
            println!("{n} {} m{} s{} {set:?} {:?}", t.name, t.muted as u8, t.solo as u8, t.afx.iter().map(|f| &f.kind).collect::<Vec<_>>());
            for c in &t.clips {
                let (h, e) = (c.head.as_ref().map(|h| (fr(h.dur), h.align, h.off)), c.tail.as_ref().map(|h| (fr(h.dur), h.off)));
                println!("    {}{} {}-{} @{} {h:?} {e:?} {} {} x{}", c.id, if c.enabled { "" } else { " off" }, fr(c.start), fr(c.end()), fr(c.src_in), fr(c.fade_in), fr(c.fade_out), c.speed);
            }
        }
    }
}
fn run(strips: Strips, seeds: std::ops::Range<u64>, limit: f64) {
    let rates = [FrameRate::new(25, 1), FrameRate::new(24, 1), FrameRate::new(30000, 1001), FrameRate::new(60000, 1001)];
    let mut n: BTreeMap<&str, usize> = BTreeMap::new();
    let mut why: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad: Vec<String> = vec![];
    let one = std::env::var("SEED").ok().and_then(|s| s.parse::<u64>().ok());
    for seed in seeds.filter(|s| one.is_none_or(|o| o == *s)) {
        let rate = rates[seed as usize % 4];
        let mut r = timeline(seed, rate, strips);
        let end = r.p.seq(1).unwrap().duration();
        let before = mix(&r, end);
        let mut g = Gen(Rng(seed + 99));
        let (what, sel) = selection(&mut g, r.p.seq(1).unwrap());
        assert!(validate::validate(&r.p).is_empty(), "seed {seed}");
        let label = |r: &Rig| r.p.seq(1).unwrap().audio.iter().map(|t| format!("{}{}{}{}:{}", t.name, if t.muted { "m" } else { "" }, if t.solo { "s" } else { "" }, if duck::on(t) { "d" } else { "" }, t.clips.len())).collect::<Vec<_>>().join(" ");
        let was = r.p.clone();
        let x = match make_compound_with(&mut r.p, 1, &sel, "C", false) {
            Ok(x) => x,
            Err(e) => {
                let e = e.to_string();
                assert!(e.contains("look or sound different"), "seed {seed}: {e}");
                assert!(r.p == was);
                *n.entry("refused").or_default() += 1;
                let digits = |w: &str| w.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
                *why.entry(digits(e.split(": ").nth(1).unwrap().split(';').next().unwrap())).or_default() += 1;
                // it can be had all the same
                make_compound_with(&mut r.p, 1, &sel, "C", true).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
                let f = validate::validate(&r.p);
                assert!(f.is_empty(), "seed {seed}: {f:?}");
                continue;
            }
        };
        *n.entry("made").or_default() += 1;
        let f = validate::validate(&r.p);
        assert!(f.is_empty(), "seed {seed}: {f:?}");
        let clip = if x.audio != 0 { x.audio } else { x.video };
        let c = r.p.seq(1).unwrap().clip(clip).unwrap().clone();
        let near = [c.start, c.end()];
        let (d, at) = difference(&r, &before, &mix(&r, end), &near);
        if d > limit {
            show(&was, &r.p, x.timeline);
            bad.push(format!("seed {seed} {rate:?} {what}: {d:.1} dB {at} [{}] inside [{}] before [{}]", label(&r), r.p.seq(x.timeline).unwrap().audio.len(), was.seq(1).unwrap().audio.len()));
            continue;
        }
        let made = r.p.clone();
        match decompose(&mut r.p, 1, clip) {
            Ok(()) => {
                *n.entry("and back").or_default() += 1;
                let (d, at) = difference(&r, &before, &mix(&r, end), &near);
                let f = validate::validate(&r.p);
                assert!(f.is_empty(), "seed {seed}: {f:?}");
                if d > limit {
                    show(&was, &r.p, x.timeline);
                    bad.push(format!("seed {seed} {rate:?} {what} and back: {d:.1} dB {at} [{}]", label(&r)));
                }
            }
            Err(e) => {
                assert!(r.p == made);
                *n.entry("not back").or_default() += 1;
                *why.entry(format!("back: {}", e.to_string().chars().filter(|c| !c.is_ascii_digit()).collect::<String>())).or_default() += 1;
            }
        }
    }
    println!("{n:?}\n{}", why.iter().map(|x| format!("{:4} {}", x.1, x.0)).collect::<Vec<_>>().join("\n"));
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
    assert!(n["made"] > n["refused"] / 2, "{n:?}");
    assert!(n["and back"] * 10 > n["made"] * 7, "{n:?}");
}
#[test]
fn a_compound_clip_sounds_the_same() {
    run(Strips::Plain, 0..160, -70.0);
}
#[test]
fn with_dynamics_ducking_and_effects_too() {
    run(Strips::Memory, 1000..1100, -46.0);
}
/// What rings on after the last sound inside is heard: the sound of the compound clip is longer.
#[test]
fn what_rings_on_is_heard() {
    let mut r = Rig::new(3);
    let m = r.media(2, music(5, SR as usize * 9));
    r.clip(0, m, 0.0, 8.0, 0.0);
    let (a, b) = (r.clip(1, m, 0.0, 2.0, 1.0), r.clip(2, m, 0.4, 1.6, 2.0));
    r.strip(2, &[("volume", -4.0)]);
    let e = Effect::new(r.p.new_id(), "reverb");
    r.track_mut(1).afx.push(e);
    let end = r.p.seq(1).unwrap().duration();
    let before = mix(&r, end);
    let x = make_compound_with(&mut r.p, 1, &[a, b], "C", false).unwrap();
    let c = r.p.seq(1).unwrap().clip(x.audio).unwrap().clone();
    assert!(c.end() > Time::SECOND * 3, "{:?}", c.end());
    let (d, at) = difference(&r, &before, &mix(&r, end), &[c.start, c.end()]);
    assert!(d < -60.0, "{d:.1} dB {at}");
    decompose(&mut r.p, 1, x.audio).unwrap();
    let (d, at) = difference(&r, &before, &mix(&r, end), &[]);
    assert!(d < -60.0, "{d:.1} dB {at}");
}
