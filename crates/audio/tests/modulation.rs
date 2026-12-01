//! Delay with note lengths, phaser, tremolo, vibrato: taps to the sample, rates to a per cent, latency.
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;

fn fx(kind: &str, set: &[(&str, f32)]) -> Effect {
    let mut e = Effect::new(1, kind);
    for (k, v) in set {
        e.params.set_f(schemas::audio_fx(kind).unwrap(), k, *v).unwrap();
    }
    e
}
/// Interleaved stereo through a chain, in time with the input.
fn through(fx: &Effect, x: &[f32]) -> Vec<f32> {
    let mut c = FxChain::new(std::slice::from_ref(fx), SR as f64);
    let late = c.latency();
    c.reset(0, Time::ZERO);
    let mut out = vec![];
    let mut i = 0;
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
fn stereo(x: &[f32]) -> Vec<f32> {
    x.iter().flat_map(|v| [*v, *v]).collect()
}
#[test]
fn echoes_come_to_the_sample_by_time_and_by_note() {
    let n = 48000 * 3;
    let mut x = vec![0.0f32; n];
    x[100] = 1.0;
    let wide = [("low_cut", 20.0), ("high_cut", 20000.0), ("feedback", 50.0), ("mix", 100.0)];
    for (set, frames) in [
        (vec![("time", 250.0)], 12000usize),
        (vec![("time", 10.0)], 480),
        (vec![("sync", 5.0), ("tempo", 120.0)], 24000),
        (vec![("sync", 8.0), ("tempo", 90.0)], 16000),
        // dotted eighth at 100: 450 ms; quarter triplet at 120: 333.3 ms
        (vec![("sync", 9.0), ("tempo", 100.0)], 21600),
        (vec![("sync", 7.0), ("tempo", 120.0)], 16000),
    ] {
        let all: Vec<(&str, f32)> = wide.iter().copied().chain(set.clone()).collect();
        let y = left(&through(&fx("delay", &all), &stereo(&x)));
        for k in 1..=2 {
            let at = 100 + k * frames;
            let near = &y[at - 200..at + 200];
            let peak = near.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0;
            assert!(peak.abs_diff(200) <= 1, "{set:?} echo {k} at {}", peak as i64 - 200);
        }
    }
}
/// Rate (Hz) at which an envelope swings, by its strongest component.
fn rate_of(env: &[f32], sr: f64) -> f64 {
    let mean = env.iter().sum::<f32>() / env.len() as f32;
    let mut best = (0.0, 0.0);
    let mut f = 0.2;
    while f < 25.0 {
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for (i, v) in env.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * f * i as f64 / sr;
            let h = pn_audio::dsp::math::hann(i, env.len());
            a += (*v - mean) as f64 * w.cos() * h;
            b += (*v - mean) as f64 * w.sin() * h;
        }
        let m = a * a + b * b;
        if m > best.0 {
            best = (m, f);
        }
        f += 0.002;
    }
    best.1
}
fn envelope(x: &[f32]) -> Vec<f32> {
    x.chunks(480).map(|c| rms(c) as f32).collect()
}
#[test]
fn tremolo_has_its_rate_depth_and_shape() {
    let x = stereo(&sine(1000.0, 0.5, 48000 * 12));
    for (rate, shape) in [(1.3f32, 0.0), (5.0, 0.0), (7.7, 1.0), (4.0, 2.0)] {
        let y = through(&fx("tremolo", &[("rate", rate), ("depth", 100.0), ("shape", shape)]), &x);
        let e = envelope(&left(&y));
        let r = rate_of(&e, 100.0);
        assert!((r / rate as f64 - 1.0).abs() < 0.01, "{rate} {shape}: {r}");
        let (lo, hi) = e[10..].iter().fold((f32::MAX, 0.0f32), |m, v| (m.0.min(*v), m.1.max(*v)));
        assert!(lo < 0.06 && (hi - 0.3535).abs() < 0.02, "{lo} {hi}");
        // a pure function of the timeline: it starts anywhere alike
        let d = roughness(&left(&y));
        assert!(d < 0.06, "{shape}: {d}");
    }
    let y = through(&fx("tremolo", &[("rate", 2.0), ("depth", 50.0)]), &x);
    let e = envelope(&left(&y));
    let lo = e[10..].iter().fold(f32::MAX, |m, v| m.min(*v));
    assert!((lo / 0.3535 - 0.5).abs() < 0.03, "{lo}");
    // the sides against each other
    let y = through(&fx("tremolo", &[("rate", 2.0), ("depth", 100.0), ("phase", 180.0)]), &x);
    let (l, r) = (envelope(&left(&y)), envelope(&right(&y)));
    let sum: Vec<f32> = l.iter().zip(&r).map(|(a, b)| a + b).collect();
    assert!(sum[10..].iter().all(|v| (v - 0.3535).abs() < 0.02));
    assert_eq!(max_diff(&x, &through(&fx("tremolo", &[("depth", 0.0)]), &x)), 0.0);
}
#[test]
fn vibrato_moves_the_pitch_by_its_cents_and_is_in_time() {
    let n = 48000 * 6;
    let x = stereo(&sine(1000.0, 0.4, n));
    for (rate, cents) in [(5.0f32, 30.0f32), (2.0, 80.0), (8.0, 10.0)] {
        let y = left(&through(&fx("vibrato", &[("rate", rate), ("depth", cents)]), &x));
        // momentary frequency from the zero crossings
        let mut cross = vec![];
        for i in 48000..n - 4800 {
            if y[i] <= 0.0 && y[i + 1] > 0.0 {
                cross.push(i as f64 - y[i] as f64 / (y[i + 1] - y[i]) as f64);
            }
        }
        let f: Vec<f32> = cross.windows(9).map(|w| (48000.0 * 8.0 / (w[8] - w[0])) as f32).collect();
        let (lo, hi) = f.iter().fold((f32::MAX, 0.0f32), |m, v| (m.0.min(*v), m.1.max(*v)));
        let got = 1200.0 * (hi as f64 / 1000.0).log2();
        assert!((got / cents as f64 - 1.0).abs() < 0.08, "{rate} {cents}: {got} ({lo} {hi})");
        let r = rate_of(&f, 1000.0);
        assert!((r / rate as f64 - 1.0).abs() < 0.01, "{rate}: {r}");
    }
    // without depth it is the input, to the sample
    let m = stereo_noise(3, 0.2, 48000);
    let y = through(&fx("vibrato", &[("depth", 0.0)]), &m);
    assert!(max_diff(&m[..90000], &y[..90000]) < 1e-6);
}
#[test]
fn phaser_sweeps_notches_at_its_rate() {
    let n = 48000 * 10;
    let x = stereo(&noise(4, 0.2, n));
    let y = through(&fx("phaser", &[("rate", 0.8), ("depth", 2.0), ("feedback", 0.0), ("mix", 50.0)]), &x);
    assert!(y.iter().all(|v| v.is_finite()) && peak(&y) < 2.0);
    // the level in a narrow band swings with the sweep
    let mut a = 0.0f64;
    let mut z = [0.0f64; 2];
    let band: Vec<f32> = left(&y)
        .iter()
        .map(|v| {
            let w = 2.0 * std::f64::consts::PI * 900.0 / 48000.0;
            let r = 0.995;
            let o = *v as f64 + 2.0 * r * w.cos() * z[0] - r * r * z[1];
            z = [o, z[0]];
            a = o;
            o as f32
        })
        .collect();
    let env: Vec<f32> = band.chunks(960).map(|c| rms(c) as f32).collect();
    let r = rate_of(&env[25..], 50.0);
    // a band is crossed twice per turn
    assert!((r / 1.6 - 1.0).abs() < 0.04 || (r / 0.8 - 1.0).abs() < 0.04, "{r}");
    // dry at 0 %, all-pass at 100 %: the level stays
    assert_eq!(max_diff(&x, &through(&fx("phaser", &[("mix", 0.0)]), &x)), 0.0);
    let y = through(&fx("phaser", &[("mix", 100.0), ("feedback", 0.0)]), &x);
    assert!(db(rms(&y[96000..]) / rms(&x[96000..])).abs() < 0.2);
}
