//! What is said of the sound of clips that are very fast or very slow is what is rendered (G5 of V-6, round 16).
mod common;
use common::*;
use pn_audio::heard;
use pn_base::{FrameRate, Time};
use pn_model::{Interp, RemapPoint};

fn tone(secs: f64) -> Vec<f32> {
    (0..(48000.0 * secs) as usize).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48000.0).sin() * 0.4).collect()
}
#[test]
fn what_is_said_to_be_silent_is_silent() {
    let long = tone(170.0);
    let mut seen = [0, 0, 0];
    for v in [0.011, 0.015, 0.02, 0.021, 0.04, 0.06, 0.5, 1.0, 8.0, 16.0, 16.5, 17.0, 20.0, 40.0, 100.0] {
        for preserve in [true, false] {
            for (st, reverse) in [(0.0f32, false), (0.0, true), (7.0, false), (-12.0, false), (12.0, true)] {
                {
                    let mut r = Rig::new(1);
                    let m = r.mono(long[..(48000.0 * (1.6 * v + 4.0)) as usize].to_vec());
                    let c = r.clip(0, m, 0.0, 1.5, 0.0);
                    r.edit(c, |c| (c.speed, c.preserve_pitch, c.reverse) = (v, preserve, reverse));
                    if st != 0.0 {
                        r.clip_audio(c, &[("pitch", st)])
                    }
                    let y = left(&r.render(0, 72000));
                    let part = &y[24000..66000];
                    let what = format!("{v} times, preserve {preserve}, {st} st, reverse {reverse}: peak {:.4}", peak(part));
                    let l = heard::level(v, preserve, st);
                    if l <= 0.0 {
                        assert!(peak(part) < 1e-6, "{what}");
                        seen[0] += 1;
                    } else {
                        // (a tone that is resampled may leave what can be heard, or what the filter lets through: there it is as good as nothing, but not silent)
                        let kept = preserve || 440.0 * v < 18000.0 && 440.0 * v > 10.0;
                        assert!(!kept || peak(part) > 0.02 * l as f32, "{what}, {l}");
                        seen[1 + (l < 1.0) as usize] += 1;
                    }
                    // (one that is slowed down and resampled is as loud as is said)
                    if !preserve && st == 0.0 && v < 0.1 {
                        assert!((peak(part) as f64 / 0.4 - l).abs() < 0.12, "{what}, {l}");
                    }
                    let p = r.p.seq(r.seq).unwrap().audio[0].clips[0].clone();
                    let parts = heard::parts(&p, FrameRate::new(25, 1));
                    assert_eq!(parts.len(), (l < 1.0) as usize, "{what}: {parts:?}");
                    if let Some(x) = parts.first() {
                        assert!(x.silent == (l <= 0.0) && x.from == Time::ZERO && x.to == Time::from_secs(1.5) && (x.speed - v).abs() < 1e-9, "{what}: {x:?}");
                        assert_eq!(x.instead.is_some(), preserve && heard::level(v, false, st) > 0.0, "{what}");
                    }
                }
            }
        }
    }
    assert!(seen.iter().all(|n| *n > 15), "{seen:?}");
}
/// One second as it is, then up to a hundred times, and back; a part that stands is nothing to miss.
#[test]
fn the_part_of_a_ramp_is_the_part_that_is_silent() {
    let mut r = Rig::new(1);
    let m = r.mono(tone(300.0));
    let c = r.clip(0, m, 0.0, 8.0, 0.0);
    let at = Time::from_secs;
    let points = [(0.0, 0.0), (1.0, 1.0), (2.0, 101.0), (3.0, 102.0), (4.0, 102.0), (5.0, 103.0), (6.0, 103.015), (7.0, 104.0), (8.0, 105.0)];
    r.edit(c, |c| c.remap = points.iter().map(|p| RemapPoint { t: at(p.0), src: at(p.1), interp: Interp::Linear, ..Default::default() }).collect());
    let y = left(&r.render(0, 48000 * 8));
    let k = r.p.seq(r.seq).unwrap().audio[0].clips[0].clone();
    let parts = heard::parts(&k, FrameRate::new(25, 1));
    let silent: Vec<_> = parts.iter().filter(|p| p.silent).collect();
    assert_eq!(silent.len(), 2, "{parts:?}");
    assert!((silent[0].from.secs() - 1.0).abs() < 0.05 && (silent[0].to.secs() - 2.0).abs() < 0.05 && silent[0].speed > 99.0 && silent[0].instead.is_some_and(|o| (o - 6.64).abs() < 0.1), "{parts:?}");
    assert!((silent[1].from.secs() - 5.0).abs() < 0.05 && (silent[1].to.secs() - 6.0).abs() < 0.05 && silent[1].speed < 0.016 && silent[1].instead.is_some_and(|o| o < -5.0), "{parts:?}");
    for (a, b, quiet) in [(0.2, 0.9, false), (1.2, 1.9, true), (2.2, 2.9, false), (4.3, 4.9, false), (5.2, 5.9, true), (6.3, 6.9, false), (7.2, 7.9, false)] {
        let p = peak(&y[(a * 48000.0) as usize..(b * 48000.0) as usize]);
        assert_eq!(p < 1e-6, quiet, "{a} to {b}: {p}");
    }
    r.edit(c, |c| c.preserve_pitch = false);
    let k = r.p.seq(r.seq).unwrap().audio[0].clips[0].clone();
    assert!(heard::parts(&k, FrameRate::new(25, 1)).iter().all(|p| !p.silent), "{:?}", heard::parts(&k, FrameRate::new(25, 1)));
    // a frozen clip has no sound
    r.edit(c, |c| (c.freeze, c.remap) = (true, vec![]));
    let k = r.p.seq(r.seq).unwrap().audio[0].clips[0].clone();
    assert!(heard::parts(&k, FrameRate::new(25, 1)).is_empty());
}
