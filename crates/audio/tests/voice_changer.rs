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
