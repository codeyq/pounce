//! The voice changer: higher and lower by the semitones of its kind, a robot that beats, and the same latency whatever is chosen.
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;

fn fx(style: &str) -> Effect {
    let mut e = Effect::new(1, "voice_changer");
    let s = schemas::audio_fx("voice_changer").unwrap();
    let i = s.defs[0].choices.iter().position(|c| *c == style).unwrap();
    e.params.set_f(s, "style", i as f32).unwrap();
    e
}
fn through(fx: &Effect, x: &[f32]) -> (Vec<f32>, usize) {
    let mut c = FxChain::new(std::slice::from_ref(fx), SR as f64);
    let late = c.latency();
    c.reset(0, Time::ZERO);
    let (mut out, mut i) = (vec![], 0);
    while out.len() < x.len() + 2 * late {
        let mut b = Block::ZERO;
        for k in 0..Q {
            for ch in 0..2 {
                b.ch[ch][k] = x.get(2 * (i + k) + ch).copied().unwrap_or(0.0);
            }
        }
        c.process(&mut b, i as i64 - late as i64, Time::ZERO);
        let mut o = [0.0f32; 2 * Q];
        b.interleave(&mut o);
        out.extend(o);
        i += Q;
    }
    out.drain(..2 * late);
    out.truncate(x.len());
    (out, late)
}
/// Crossings of zero upwards a second, of the left channel, in the middle second.
fn pitch(x: &[f32]) -> f64 {
    let l: Vec<f32> = x.iter().step_by(2).copied().collect();
    let (a, b) = (SR as usize / 2, SR as usize * 3 / 2);
    (a..b).filter(|i| l[*i - 1] < 0.0 && l[*i] >= 0.0).count() as f64
}
#[test]
fn voices_of_other_kinds() {
    let n = SR as usize * 2;
    let x: Vec<f32> = (0..n).flat_map(|i| { let v = 0.4 * (std::f64::consts::TAU * 220.0 * i as f64 / SR as f64).sin() as f32; [v, v] }).collect();
    let mut late = vec![];
    for (style, semitones) in [("child", 5.0), ("deep", -5.0), ("monster", -9.0), ("cartoon", 9.0)] {
        let (y, l) = through(&fx(style), &x);
        late.push(l);
        let want = 220.0 * 2f64.powf(semitones / 12.0);
        let got = pitch(&y);
        println!("{style}: {got} Hz, {want:.1} wanted");
        assert!((got / want - 1.0).abs() < 0.03, "{style}: {got} Hz, {want:.1} wanted");
    }
    // a robot beats some 36 times a second: its loudness in pieces of 2 ms goes up and down
    let (y, l) = through(&fx("robot"), &x);
    late.push(l);
    let piece = SR as usize / 500;
    let loud: Vec<f32> = y.chunks(2 * piece).skip(200).take(400).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
    let (lo, hi) = (loud.iter().cloned().fold(f32::MAX, f32::min), loud.iter().cloned().fold(0f32, f32::max));
    println!("robot: {lo:.3} to {hi:.3}");
    assert!(hi > 0.1 && lo < hi * 0.3, "it beats: {lo} {hi}");
    assert!(late.windows(2).all(|w| w[0] == w[1]), "one latency: {late:?}");
}
/// The latency it says is the one there is, whatever kind is chosen: a voice rich in overtones that wavers comes out of each kind where it comes out of
/// a pitch shift of the same semitones (with the latency that one says), not later nor earlier. (A voice so high that what a kind filters below turns
/// its phase little.)
#[test]
fn every_kind_is_as_late_as_it_says() {
    let n = SR as usize * 2;
    let tau = std::f64::consts::TAU;
    let mut ph = 0.0f64;
    let x: Vec<f32> = (0..n)
        .flat_map(|i| {
            let t = i as f64 / SR as f64;
            ph += 330.0 * (1.0 + 0.02 * (tau * 3.0 * t).sin()) / SR as f64;
            let v = (0.3 * (1..=8).map(|k| (tau * k as f64 * ph).sin() / k as f64).sum::<f64>()) as f32;
            [v, v]
        })
        .collect();
    let mut bad = vec![];
    for (style, semitones, formant) in [("child", 5.0, 0.0), ("deep", -5.0, 1.0), ("robot", 0.0, 1.0), ("monster", -9.0, 0.0), ("cartoon", 9.0, 0.0)] {
        let (y, _) = through(&fx(style), &x);
        let mut e = Effect::new(2, "pitch_shift");
        let s = schemas::audio_fx("pitch_shift").unwrap();
        e.params.set_f(s, "semitones", semitones).unwrap();
        e.params.set_f(s, "formant", formant).unwrap();
        let (z, _) = through(&e, &x);
        let (a, b): (Vec<f32>, Vec<f32>) = (y.iter().step_by(2).copied().collect(), z.iter().step_by(2).copied().collect());
        let c = |l: i64| (30000..80000).map(|i| b[i] as f64 * a[(i as i64 + l) as usize] as f64).sum::<f64>();
        let lag = (-100i64..=100).max_by(|p, q| c(*p).total_cmp(&c(*q))).unwrap();
        println!("{style}: {lag} samples after a pitch shift of {semitones} semitones");
        if lag.abs() > 16 {
            bad.push(format!("{style}: {lag} samples"));
        }
    }
    assert!(bad.is_empty(), "not as late as it says: {bad:?}");
}
/// A kind keyframed (cartoon, then child from 1 s): before the change it is as high as a cartoon, after it as high as a child, at once, and it is never
/// quiet between (pieces of 5 ms).
#[test]
fn a_kind_keyframed_is_heard_at_once() {
    let n = SR as usize * 2;
    let x: Vec<f32> = (0..n).flat_map(|i| { let v = 0.4 * (std::f64::consts::TAU * 220.0 * i as f64 / SR as f64).sin() as f32; [v, v] }).collect();
    let mut e = fx("cartoon");
    let s = schemas::audio_fx("voice_changer").unwrap();
    let child = s.defs[0].choices.iter().position(|c| *c == "child").unwrap() as f32;
    e.params.set_keys(s, "style", vec![Keyframe::new(Time::ZERO, 4.0), Keyframe::new(Time::from_secs(1.0), child)]).unwrap();
    let (y, _) = through(&e, &x);
    let l: Vec<f32> = y.iter().step_by(2).copied().collect();
    let ups = |a: usize, b: usize| (a..b).filter(|i| l[*i - 1] < 0.0 && l[*i] >= 0.0).count() as f64 * SR as f64 / (b - a) as f64;
    let (before, after) = (ups(12000, 46000), ups(50000, 84000));
    let (cartoon, kid) = (220.0 * 2f64.powf(9.0 / 12.0), 220.0 * 2f64.powf(5.0 / 12.0));
    let quiet = l[24000..72000].chunks(240).filter(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt() < 0.05).count();
    println!("before {before:.1} Hz ({cartoon:.1}), after {after:.1} Hz ({kid:.1}); {quiet} quiet pieces of 5 ms");
    assert!((before / cartoon - 1.0).abs() < 0.03 && (after / kid - 1.0).abs() < 0.03, "before {before:.1} Hz, after {after:.1} Hz");
    assert_eq!(quiet, 0, "quiet around the change");
}
