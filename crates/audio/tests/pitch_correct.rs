//! Pitch correction: a note that is off comes to the nearest one of its scale, a voice that wavers about a note is held on it, slowly when it is asked to
//! be slow, not at all with no amount; silence stays silence.
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;

fn fx(key: &str, scale: &str, speed: f32, amount: f32) -> Effect {
    let mut e = Effect::new(1, "pitch_correct");
    let s = schemas::audio_fx("pitch_correct").unwrap();
    let choice = |id: &str, v: &str| s.defs[s.find(id).unwrap()].choices.iter().position(|c| *c == v).unwrap() as f32;
    e.params.set_f(s, "tonic", choice("tonic", key)).unwrap();
    e.params.set_f(s, "scale", choice("scale", scale)).unwrap();
    e.params.set_f(s, "speed", speed).unwrap();
    e.params.set_f(s, "amount", amount).unwrap();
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
/// A tone whose frequency (Hz) at each second is given, stereo.
fn tone(secs: f64, hz: impl Fn(f64) -> f64) -> Vec<f32> {
    let mut phase = 0.0f64;
    (0..(secs * SR as f64) as usize)
        .flat_map(|i| {
            phase += std::f64::consts::TAU * hz(i as f64 / SR as f64) / SR as f64;
            let v = 0.4 * phase.sin() as f32;
            [v, v]
        })
        .collect()
}
/// The frequency of the left channel from `a` to `b` seconds: whole periods between the first and the last crossing upwards.
fn hz(x: &[f32], a: f64, b: f64) -> f64 {
    let l: Vec<f32> = x.iter().step_by(2).copied().collect();
    let up: Vec<f64> = ((a * SR as f64) as usize + 1..(b * SR as f64) as usize)
        .filter(|i| l[i - 1] < 0.0 && l[*i] >= 0.0)
        .map(|i| (i - 1) as f64 + (-l[i - 1] / (l[i] - l[i - 1])) as f64)
        .collect();
    (up.len() - 1) as f64 * SR as f64 / (up[up.len() - 1] - up[0])
}
fn note(midi: f64) -> f64 {
    440.0 * 2f64.powf((midi - 69.0) / 12.0)
}
#[test]
fn a_note_that_is_off_comes_to_its_scale() {
    // A3 and 30 cents: A3 in any key that has it
    let x = tone(2.0, |_| note(57.3));
    let y = through(&fx("c", "chromatic", 0.0, 100.0), &x);
    let got = hz(&y, 0.5, 1.5);
    println!("chromatic: {got:.2} Hz of {:.2}, {:.2} wanted", hz(&x, 0.5, 1.5), note(57.0));
    assert!((got / note(57.0) - 1.0).abs() < 0.004, "{got} Hz");
    // B flat 3 and 10 cents, in C major (no B flat): B3 is nearer than A3
    let x = tone(2.0, |_| note(58.1));
    let got = hz(&through(&fx("c", "major", 0.0, 100.0), &x), 0.5, 1.5);
    println!("C major: {got:.2} Hz, {:.2} wanted", note(59.0));
    assert!((got / note(59.0) - 1.0).abs() < 0.004, "{got} Hz");
    // in F major B flat is a note of it: it stays (10 cents are taken away)
    let got = hz(&through(&fx("f", "major", 0.0, 100.0), &x), 0.5, 1.5);
    println!("F major: {got:.2} Hz, {:.2} wanted", note(58.0));
    assert!((got / note(58.0) - 1.0).abs() < 0.004, "{got} Hz");
    // no amount: as it was
    let got = hz(&through(&fx("c", "major", 0.0, 0.0), &x), 0.5, 1.5);
    assert!((got / note(58.1) - 1.0).abs() < 0.004, "{got} Hz");
}
#[test]
fn a_wavering_voice_is_held_on_its_note() {
    // G3 with a vibrato of 40 cents five times a second
    let x = tone(3.0, |t| note(55.0 + 0.4 * (std::f64::consts::TAU * 5.0 * t).sin()));
    let spread = |y: &[f32]| {
        let v: Vec<f64> = (0..20).map(|i| hz(y, 0.5 + i as f64 * 0.1, 0.6 + i as f64 * 0.1)).collect();
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        (mean, (v.iter().map(|f| (f - mean).powi(2)).sum::<f64>() / v.len() as f64).sqrt())
    };
    let (_, before) = spread(&x);
    let (mean, hard) = spread(&through(&fx("c", "chromatic", 0.0, 100.0), &x));
    let (_, slow) = spread(&through(&fx("c", "chromatic", 300.0, 100.0), &x));
    println!("spread {before:.2} Hz; held at once {hard:.2} Hz about {mean:.2}; slowly {slow:.2} Hz");
    assert!((mean / note(55.0) - 1.0).abs() < 0.004, "{mean} Hz");
    assert!(hard < before * 0.2, "held at once: {hard} of {before}");
    // slowly it lets a voice waver as it does
    assert!(slow > hard * 5.0, "slowly: {slow}, at once {hard}, before {before}");
}
#[test]
fn slowly_is_slow() {
    // A3 and 30 cents from the first moment, at a speed of 300 ms: at first nearly as sung, then on A3
    let x = tone(2.0, |_| note(57.3));
    let y = through(&fx("c", "chromatic", 300.0, 100.0), &x);
    let (first, later) = (hz(&y, 0.0, 0.1), hz(&y, 1.5, 1.9));
    println!("slowly: {first:.2} Hz at first, {later:.2} Hz later; sung {:.2}, note {:.2}", note(57.3), note(57.0));
    assert!((first - note(57.3)).abs() < (first - note(57.0)).abs(), "{first} Hz at first");
    assert!((later / note(57.0) - 1.0).abs() < 0.004, "{later} Hz later");
}
#[test]
fn silence_stays_silence() {
    let x = vec![0.0f32; SR as usize * 2];
    let y = through(&fx("c", "major", 0.0, 100.0), &x);
    assert!(y.iter().all(|v| v.abs() < 1e-6));
}
