//! A harmony: the voices sing the notes of the key above or below the voice, in tune where the voice is not quite; nothing where nothing is sung.
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;

fn fx(key: &str, scale: &str, harmony: &str) -> Effect {
    let mut e = Effect::new(1, "harmony");
    let s = schemas::audio_fx("harmony").unwrap();
    let choice = |id: &str, v: &str| s.defs[s.find(id).unwrap()].choices.iter().position(|c| *c == v).unwrap() as f32;
    e.params.set_f(s, "tonic", choice("tonic", key)).unwrap();
    e.params.set_f(s, "scale", choice("scale", scale)).unwrap();
    e.params.set_f(s, "harmony", choice("harmony", harmony)).unwrap();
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
fn note(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}
fn tone(secs: f64, hz: f64) -> Vec<f32> {
    (0..(secs * SR as f64) as usize).flat_map(|i| { let v = 0.4 * (std::f64::consts::TAU * hz * i as f64 / SR as f64).sin() as f32; [v, v] }).collect()
}
/// How strong a frequency is in the left channel from 0.5 to 1.5 seconds (Goertzel), as an amplitude.
fn at(x: &[f32], hz: f64) -> f64 {
    let l: Vec<f64> = x.iter().step_by(2).skip(SR as usize / 2).take(SR as usize).map(|v| *v as f64).collect();
    let w = std::f64::consts::TAU * hz / SR as f64;
    let (mut a, mut b) = (0.0, 0.0);
    for (i, v) in l.iter().enumerate() {
        // (a window, so that neighbours a semitone away do not leak in)
        let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / l.len() as f64).cos();
        let s = v * hann + 2.0 * w.cos() * a - b;
        (b, a) = (a, s);
    }
    (a * a + b * b - 2.0 * w.cos() * a * b).sqrt() * 4.0 / l.len() as f64
}
#[test]
fn the_voices_sing_the_notes_of_the_key() {
    // A3 in C major: a third above is C4 (three semitones), a fifth above E4, a fifth below D3; chromatic: C sharp 4 above, F3 below (four semitones
    // each way), and a fifth below D3 (seven)
    let x = tone(2.0, note(57.0));
    for (scale, harmony, want, not) in [
        ("major", "third_up", 60.0, 61.0),
        ("chromatic", "third_up", 61.0, 60.0),
        ("chromatic", "third_down", 53.0, 54.0),
        ("major", "fifth_up", 64.0, 63.0),
        ("major", "fifth_down", 50.0, 49.0),
        ("chromatic", "fifth_down", 50.0, 51.0),
        ("major", "octave_down", 45.0, 44.0),
    ] {
        let y = through(&fx("c", scale, harmony), &x);
        let (voice, harm, wrong) = (at(&y, note(57.0)), at(&y, note(want)), at(&y, note(not)));
        println!("{scale} {harmony}: voice {voice:.3}, harmony {harm:.3} at {:.1} Hz, {wrong:.3} at {:.1} Hz", note(want), note(not));
        assert!(voice > 0.3, "{scale} {harmony}: the voice is there ({voice})");
        assert!(harm > 0.15 && harm > 8.0 * wrong, "{scale} {harmony}: {harm} at the note, {wrong} beside it");
    }
    // both voices
    let y = through(&fx("c", "major", "third_fifth_up"), &x);
    assert!(at(&y, note(60.0)) > 0.15 && at(&y, note(64.0)) > 0.15);
}
#[test]
fn a_voice_that_is_off_has_harmonies_in_tune() {
    // A3 and 30 cents: the third above is still C4 itself
    let x = tone(2.0, note(57.3));
    let y = through(&fx("c", "major", "third_up"), &x);
    let (on, off) = (at(&y, note(60.0)), at(&y, note(60.3)));
    println!("off by 30 cents: C4 {on:.3}, C4 and 30 cents {off:.3}");
    assert!(on > off * 1.5, "{on} at C4, {off} 30 cents above");
}
#[test]
fn nothing_sung_is_nothing_added() {
    let x = vec![0.0f32; SR as usize * 2];
    assert!(through(&fx("c", "major", "third_up"), &x).iter().all(|v| v.abs() < 1e-6));
}
