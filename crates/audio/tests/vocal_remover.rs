//! The vocal remover: of a stereo song what is in the middle (the voice) goes, what is to one side (a guitar), below the crossover (the bass) or not the same on
//! both sides (a room) stays; kept alone, only the voice is left, with what lies below the crossover (the window: "Below this nothing changes").
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;

fn fx(vocals: &str) -> Effect {
    let mut e = Effect::new(1, "vocal_remover");
    let s = schemas::audio_fx("vocal_remover").unwrap();
    let choice = s.defs[s.find("vocals").unwrap()].choices.iter().position(|c| *c == vocals).unwrap() as f32;
    e.params.set_f(s, "vocals", choice).unwrap();
    e
}
fn through(fx: &Effect, x: &[f32]) -> Vec<f32> {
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
    out
}
/// How strong a frequency is in a channel from 1 to 3 seconds (Goertzel, windowed), as an amplitude.
fn at(x: &[f32], ch: usize, hz: f64) -> f64 {
    let l: Vec<f64> = x.iter().skip(ch).step_by(2).skip(SR as usize).take(2 * SR as usize).map(|v| *v as f64).collect();
    let w = std::f64::consts::TAU * hz / SR as f64;
    let (mut a, mut b) = (0.0, 0.0);
    for (i, v) in l.iter().enumerate() {
        let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / l.len() as f64).cos();
        let s = v * hann + 2.0 * w.cos() * a - b;
        (b, a) = (a, s);
    }
    (a * a + b * b - 2.0 * w.cos() * a * b).sqrt() * 4.0 / l.len() as f64
}
const SECS: f64 = 4.0;
/// A voice in the middle (220 Hz and its overtones), a guitar to the left (330 Hz and two of its overtones, louder left than right), a bass in the middle
/// (82 Hz), and a room that is not the same on both sides.
fn song(voice: bool, guitar: bool, bass: bool) -> Vec<f32> {
    let mut seed = 7u64;
    let mut noise = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as f64 / (1u64 << 31) as f64 - 1.0) as f32
    };
    let t = |i: usize| i as f64 / SR as f64;
    let s = |hz: f64, i: usize| (std::f64::consts::TAU * hz * t(i)).sin();
    (0..(SECS * SR as f64) as usize)
        .flat_map(|i| {
            let v = if voice { 0.2 * s(220.0, i) + 0.12 * s(440.0, i) + 0.08 * s(660.0, i) + 0.05 * s(880.0, i) } else { 0.0 };
            let g = if guitar { 0.15 * s(330.0, i + 17) + 0.07 * s(990.0, i + 5) + 0.05 * s(1650.0, i) } else { 0.0 };
            let b = if bass { 0.25 * s(82.0, i) } else { 0.0 };
            let (rl, rr) = (0.01 * noise(), 0.01 * noise());
            [(v + g + b + rl as f64) as f32, (v + 0.35 * g + b + rr as f64) as f32]
        })
        .collect()
}
fn db(a: f64, b: f64) -> f64 {
    20.0 * (a / b).log10()
}
#[test]
fn the_voice_goes_and_the_rest_stays() {
    let x = song(true, true, true);
    let y = through(&fx("remove"), &x);
    for hz in [220.0, 440.0, 660.0, 880.0] {
        let d = db(at(&y, 0, hz), at(&x, 0, hz));
        println!("voice {hz} Hz: {d:.1} dB");
        assert!(d < -20.0, "the voice at {hz} Hz is down by only {d:.1} dB");
    }
    for (hz, ch) in [(330.0, 0), (990.0, 0), (1650.0, 0), (330.0, 1), (82.0, 0), (82.0, 1)] {
        let d = db(at(&y, ch, hz), at(&x, ch, hz));
        println!("{hz} Hz, channel {ch}: {d:.1} dB");
        assert!(d.abs() < 1.5, "{hz} Hz in channel {ch} changed by {d:.1} dB");
    }
}
#[test]
fn the_voice_kept_alone() {
    let x = song(true, true, true);
    let y = through(&fx("keep"), &x);
    for hz in [220.0, 440.0, 660.0] {
        let d = db(at(&y, 0, hz), at(&x, 0, hz));
        assert!(d.abs() < 1.5, "the voice at {hz} Hz changed by {d:.1} dB");
    }
    for (hz, ch) in [(330.0, 0), (990.0, 0)] {
        let d = db(at(&y, ch, hz), at(&x, ch, hz));
        println!("{hz} Hz, channel {ch}: {d:.1} dB");
        assert!(d < -12.0, "{hz} Hz in channel {ch} is down by only {d:.1} dB");
    }
    // the bass below the crossover is as it was
    for ch in [0, 1] {
        let d = db(at(&y, ch, 82.0), at(&x, ch, 82.0));
        println!("82 Hz, channel {ch}: {d:.1} dB");
        assert!(d.abs() < 1.5, "the bass below the crossover in channel {ch} changed by {d:.1} dB");
    }
}
/// Without a voice the song goes through as it was (the room too, which is not the same on both sides).
#[test]
fn a_song_without_a_voice_is_as_it_was() {
    let x = song(false, true, true);
    let y = through(&fx("remove"), &x);
    let (mut e, mut d) = (0.0f64, 0.0f64);
    for (a, b) in x.iter().zip(&y).skip(2 * SR as usize).take(4 * SR as usize) {
        e += (*a as f64).powi(2);
        d += (*a as f64 - *b as f64).powi(2);
    }
    let off = 10.0 * (d / e).log10();
    println!("difference {off:.1} dB below the song");
    assert!(off < -25.0, "{off:.1} dB");
}
