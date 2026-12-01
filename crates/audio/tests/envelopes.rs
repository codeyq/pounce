//! aud-keyframes: what is heard of keyed volume and pan is the formula of the curve, sample by sample: straight, held, eased, with handles, with keys
//! between frames and between samples, on clips, tracks, buses and the main output; the keys of a clip are on its content, those of a track on time.
//! The curves are worked out here again.
mod common;
use common::*;
use pn_base::Time;
use pn_model::*;
use std::f64::consts::{FRAC_PI_4, SQRT_2};
use std::sync::Arc;

const N: usize = 48000 * 4;
const LEVEL: f64 = 0.25;
/// The cubic (0,0), two handles, (1,1) at a share of the time, by halving.
fn bezier(h: [f64; 4], x: f64) -> f64 {
    let f = |a: f64, b: f64, t: f64| 3.0 * (1.0 - t).powi(2) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..80 {
        let m = (lo + hi) * 0.5;
        if f(h[0], h[2], m) < x { lo = m } else { hi = m }
    }
    f(h[1], h[3], (lo + hi) * 0.5)
}
/// Value of some keys (seconds) at a time.
fn value(keys: &[Keyframe], t: f64) -> f64 {
    let s = |k: &Keyframe| k.t.secs();
    if t <= s(&keys[0]) {
        return keys[0].v[0] as f64;
    }
    let Some(i) = keys.windows(2).position(|w| t >= s(&w[0]) && t < s(&w[1])) else { return keys.last().unwrap().v[0] as f64 };
    let (a, b) = (&keys[i], &keys[i + 1]);
    let (x, va, vb) = ((t - s(a)) / (s(b) - s(a)), a.v[0] as f64, b.v[0] as f64);
    match a.interp {
        Interp::Hold => va,
        Interp::Linear => va + (vb - va) * x,
        Interp::Bezier => va + (vb - va) * bezier(a.ease.map(|e| e as f64), x),
        // handles in value units: their times are shares of the segment
        Interp::Spline => {
            let (h0, h1) = (va + a.h[0][0] as f64, vb + a.h[1][0] as f64);
            let (mut lo, mut hi) = (0.0f64, 1.0f64);
            for _ in 0..80 {
                let m = (lo + hi) * 0.5;
                let (x1, x2) = (a.ease[0] as f64, a.ease[2] as f64);
                if 3.0 * (1.0 - m).powi(2) * m * x1 + 3.0 * (1.0 - m) * m * m * x2 + m.powi(3) < x { lo = m } else { hi = m }
            }
            let m = (lo + hi) * 0.5;
            (1.0 - m).powi(3) * va + 3.0 * (1.0 - m).powi(2) * m * h0 + 3.0 * (1.0 - m) * m * m * h1 + m.powi(3) * vb
        }
        Interp::Path | Interp::Bounce | Interp::Elastic | Interp::Spring => unreachable!(),
    }
}
fn gain(v: f64) -> f64 {
    10f64.powf(v / 20.0)
}
fn key(t: f64, v: f32, i: Interp) -> Keyframe {
    Keyframe::new(Time::from_secs(t), v).with(i)
}
/// Keys of every kind; some are between frames (40 ms), some between samples, two are within one frame.
fn curves() -> Vec<(&'static str, Vec<Keyframe>)> {
    let eased = |t: f64, v: f32, e: [f32; 4]| Keyframe { ease: e, ..key(t, v, Interp::Bezier) };
    let spline = |t: f64, v: f32, h: [f32; 2], e: [f32; 4]| Keyframe { ease: e, h: [[h[0], 0.0, 0.0, 0.0], [h[1], 0.0, 0.0, 0.0]], ..key(t, v, Interp::Spline) };
    vec![
        ("straight", vec![key(0.5, -30.0, Interp::Linear), key(2.0, 6.0, Interp::Linear), key(3.5, -12.0, Interp::Linear)]),
        ("between frames", vec![key(0.513_7, 0.0, Interp::Linear), key(0.527_1, -18.0, Interp::Linear), key(1.234_567, -3.0, Interp::Linear), key(3.000_013, -24.0, Interp::Linear)]),
        ("held", vec![key(0.5, -6.0, Interp::Hold), key(1.503_3, -20.0, Interp::Hold), key(2.75, 3.0, Interp::Hold)]),
        ("eased", vec![eased(0.25, -36.0, [0.42, 0.0, 0.58, 1.0]), eased(1.0, 0.0, [0.9, 0.1, 0.1, 0.9]), eased(2.5, -18.0, [0.0, 0.8, 0.2, 1.0]), key(3.7, 2.0, Interp::Linear)]),
        ("handles", vec![spline(0.3, -20.0, [15.0, 4.0], [0.3, 0.0, 0.6, 1.0]), spline(1.8, -6.0, [-9.0, -12.0], [0.5, 0.0, 0.5, 1.0]), key(3.4, -14.0, Interp::Linear)]),
        ("mixed", vec![key(0.2, -10.0, Interp::Hold), eased(0.7, -24.0, [0.2, 0.0, 0.3, 1.0]), key(1.9, 4.0, Interp::Linear), key(2.2, -40.0, Interp::Hold), key(2.211, 0.0, Interp::Linear)]),
    ]
}
#[derive(Copy, Clone, Debug, PartialEq)]
enum On {
    Clip,
    Track,
    Bus,
    Main,
}
/// A constant on a clip from 0.4 s of a file, at 0.2 s of the timeline; `keys` on what is named.
fn rig(on: On, param: &str, keys: &[Keyframe]) -> Rig {
    let mut r = Rig::new(1);
    let m = r.mono(vec![LEVEL as f32; N * 2]);
    let c = r.clip(0, m, 0.2, 3.7, 0.4);
    let set = |p: &mut ParamSet, s: &'static ParamSchema| p.set_keys(s, param, keys.to_vec()).unwrap();
    let st = schemas::track_audio();
    match on {
        On::Clip => r.edit(c, |c| set(&mut c.audio, schemas::clip_audio())),
        On::Track => set(&mut r.track_mut(0).audio, st),
        On::Main => set(&mut r.seq_mut().master, st),
        On::Bus => {
            let mut b = Bus { id: 60, ..Default::default() };
            set(&mut b.audio, st);
            r.seq_mut().buses.push(Arc::new(b));
            r.track_mut(0).feed.out = 60;
        }
    }
    r
}
/// Keys of a clip count on its content: the clip begins at 0.2 s.
fn shift(on: On) -> f64 {
    if on == On::Clip { 0.2 } else { 0.0 }
}
/// Times that a check is made at: all of it, but for what a step may take to get there (1.5 ms around a held key that ends), and the edges of the clip.
fn places(keys: &[Keyframe], by: f64) -> Vec<usize> {
    (48..N / 48)
        .map(|k| k * 48 + 7)
        .filter(|i| {
            let t = *i as f64 / 48000.0;
            let step = keys.windows(2).any(|w| w[0].interp == Interp::Hold && (t - by - w[1].t.secs()).abs() < 0.0025);
            !step && t > 0.21 && t < 3.89
        })
        .collect()
}
#[test]
fn volume_is_its_formula() {
    for on in [On::Clip, On::Track, On::Bus, On::Main] {
        for (name, keys) in curves() {
            let y = left(&rig(on, "volume", &keys).render(0, N));
            let (mut worst, mut corner) = ((0.0f64, 0.0), (0.0f64, 0.0));
            for i in places(&keys, shift(on)) {
                let t = i as f64 / 48000.0;
                let want = value(&keys, t - shift(on));
                let got = db(y[i] as f64 / LEVEL);
                // a key may lie inside of a block of 64 samples: the corner is cut there
                let near = keys.iter().any(|k| (t - shift(on) - k.t.secs()).abs() < 0.0015);
                let w = if near { &mut corner } else { &mut worst };
                if (got - want).abs() > w.0 {
                    *w = ((got - want).abs(), t);
                }
            }
            assert!(worst.0 < 0.05, "{on:?} {name}: {:.3} dB beside the formula at {:.4} s", worst.0, worst.1);
            assert!(corner.0 < 0.5, "{on:?} {name}: {:.3} dB beside the formula at a key, {:.4} s", corner.0, corner.1);
        }
    }
}
#[test]
fn pan_is_its_formula() {
    for on in [On::Clip, On::Track, On::Bus, On::Main] {
        for (name, keys) in curves() {
            // the same curves, from −100 to 100
            let keys: Vec<Keyframe> = keys.iter().map(|k| Keyframe { v: [k.v[0] * 2.0, 0.0, 0.0, 0.0], h: k.h.map(|h| h.map(|x| x * 2.0)), ..*k }).collect();
            let y = rig(on, "pan", &keys).render(0, N);
            for i in places(&keys, shift(on)) {
                let t = i as f64 / 48000.0;
                let p = value(&keys, t - shift(on)).clamp(-100.0, 100.0);
                let th = (p / 100.0 + 1.0) * FRAC_PI_4;
                let (l, r) = (SQRT_2 * th.cos(), SQRT_2 * th.sin());
                assert!((y[i * 2] as f64 / LEVEL - l).abs() < 0.02 && (y[i * 2 + 1] as f64 / LEVEL - r).abs() < 0.02, "{on:?} {name} at {t:.4} s: pan {p:.2}, {} {}", y[i * 2], y[i * 2 + 1]);
            }
        }
    }
}
/// Two keys within one frame, and within a few samples: the step is where they are, to a millisecond, not at the frame; it makes no click.
#[test]
fn keys_between_frames_are_where_they_are() {
    for at in [1.0, 1.013_7, 1.020_001, 1.037_9] {
        for on in [On::Clip, On::Track] {
            let keys = vec![key(0.0, 0.0, Interp::Linear), key(at, 0.0, Interp::Linear), key(at + 0.004, -24.0, Interp::Linear), key(3.0, -24.0, Interp::Linear)];
            let y = left(&rig(on, "volume", &keys).render(0, N));
            // half way down, in dB
            let i = (48000..96000).find(|i| db(y[*i] as f64 / LEVEL) < -12.0).unwrap();
            let want = (at + 0.002 + shift(on)) * 48000.0;
            assert!((i as f64 - want).abs() < 70.0, "{on:?} {at}: it goes down {:.2} ms beside its keys", (i as f64 - want) / 48.0);
            assert!((db(y[want as usize - 400] as f64 / LEVEL)).abs() < 0.02 && (db(y[want as usize + 400] as f64 / LEVEL) + 24.0).abs() < 0.02);
        }
    }
}
/// The keys of a clip go with its content: moved, trimmed, cut in two, slipped; those of a track stay where they are in time.
#[test]
fn keys_stay_on_what_they_are_of() {
    let keys = vec![key(0.5, -30.0, Interp::Linear), key(2.5, 0.0, Interp::Linear)];
    let heard = |r: &Rig, t: f64| db(left(&r.render(0, N))[(t * 48000.0) as usize] as f64 / LEVEL);
    let c = |r: &mut Rig| r.track_mut(0).clips[0].id;
    let mut r = rig(On::Clip, "volume", &keys);
    assert!((heard(&r, 0.2 + 1.5) + 15.0).abs() < 0.1);
    let id = c(&mut r);
    r.edit(id, |c| c.start = Time::from_secs(0.7));
    assert!((heard(&r, 0.7 + 1.5) + 15.0).abs() < 0.1, "moved");
    let s = r.seq;
    edit::trim(&mut r.p, s, id, true, Time::from_secs(0.48), false, false).unwrap();
    assert!((heard(&r, 0.7 + 1.5) + 15.0).abs() < 0.1, "its head trimmed");
    edit::split_clip(&mut r.p, s, id, Time::from_secs(2.0), false).unwrap();
    assert!((heard(&r, 0.7 + 1.1) + 21.0).abs() < 0.1 && (heard(&r, 0.7 + 1.5) + 15.0).abs() < 0.1, "cut in two");
    let mut r = rig(On::Track, "volume", &keys);
    let id = c(&mut r);
    r.edit(id, |c| c.start = Time::from_secs(0.7));
    assert!((heard(&r, 1.5) + 15.0).abs() < 0.1, "a track's stay in time");
}
