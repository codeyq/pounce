//! aud-warp-markers: what a marker holds is heard at its moment, whichever way it is stretched; a marker that was not moved changes nothing.
mod common;
use common::*;
use pn_model::edit::warp;
use pn_model::*;
use pn_base::*;

/// Clicks with a little ring every half second, over a quiet tone.
fn clicks(n: usize) -> Vec<f32> {
    let mut x: Vec<f32> = (0..n).map(|i| ((i as f64 * 220.0 / SR as f64 * std::f64::consts::TAU).sin() * 0.02) as f32).collect();
    for k in 1.. {
        let at = k * 24000;
        if at + 2000 > n {
            break;
        }
        for i in 0..1500 {
            let t = i as f64 / SR as f64;
            x[at + i] += ((-t / 0.004).exp() * (t * 1900.0 * std::f64::consts::TAU).cos() * 0.7) as f32;
        }
    }
    x
}
/// Syllables: pulses of 130 Hz through a resonance, and noise between them, as consonants are.
fn voice(n: usize) -> Vec<f32> {
    let mut s = [0.0f64; 2];
    let mut rng = pn_audio::dsp::math::Rng(6);
    let r = (-std::f64::consts::PI * 90.0 / SR as f64).exp();
    (0..n)
        .map(|i| {
            let into = i % 16000;
            let said = (into as f64 / 1500.0).min((12000.0 - into as f64) / 1500.0).clamp(0.0, 1.0);
            let e = if i % 369 == 0 { 1.0 } else { 0.0 };
            let z = e + 2.0 * r * (std::f64::consts::TAU * 700.0 / SR as f64).cos() * s[0] - r * r * s[1];
            s = [z, s[0]];
            (z * 0.03 * said + rng.bipolar() as f64 * 0.12 * (1.0 - said)) as f32
        })
        .collect()
}
/// Where the clicks are: the sample of the steepest rise in level around each.
fn onsets(x: &[f32]) -> Vec<i64> {
    let e: Vec<f32> = x.chunks(32).map(|c| c.iter().map(|v| v * v).sum::<f32>() / 32.0).collect();
    let mut v = vec![];
    let mut k = 4;
    while k + 4 < e.len() {
        let before = e[k - 4..k].iter().copied().fold(0.0, f32::max);
        if e[k] > 0.02 && e[k] > 8.0 * before {
            // to the sample
            let at = k * 32;
            let first = (at.saturating_sub(64)..at + 64).find(|i| x[*i].abs() > 0.25).unwrap_or(at);
            v.push(first as i64);
            k += 200;
        } else {
            k += 1;
        }
    }
    v
}
fn rig(x: Vec<f32>) -> (Rig, Id) {
    let mut r = Rig::new(1);
    let m = r.mono(x);
    let c = r.clip(0, m, 0.0, 4.0, 0.0);
    (r, c)
}
fn left(x: &[f32]) -> Vec<f32> {
    x.iter().step_by(2).copied().collect()
}
const N: usize = SR as usize * 4;
/// "warp map exact at markers": where a marker was put, what it holds is heard to within a millisecond, in every mode, and what is between two is stretched evenly.
#[test]
fn what_a_marker_holds_is_heard_there() {
    for mode in ["auto", "voice", "general"] {
        let (mut r, c) = rig(clicks(N));
        let seq = r.seq;
        let before = left(&r.render(0, N));
        // the clicks are at 0.5, 1, 1.5 ... s; these two are put elsewhere
        for t in [1.0, 2.5] {
            warp::add(&mut r.p, seq, c, Time::from_secs(t)).unwrap();
        }
        // markers that were not moved: the same sound, bit for bit
        assert_eq!(left(&r.render(0, N)), before, "{mode}");
        warp::shift(&mut r.p, seq, c, Time::from_secs(1.0), Time::from_secs(1.3)).unwrap();
        warp::shift(&mut r.p, seq, c, Time::from_secs(2.5), Time::from_secs(2.2)).unwrap();
        r.edit(c, |c| c.audio.set_json(schemas::clip_audio(), "stretch", &mode.into(), None).unwrap());
        let k = r.p.seq(seq).unwrap().clip(c).unwrap().clone();
        let y = left(&r.render(0, N));
        let found = onsets(&y);
        // where every click should be: the map turned round
        let mut want = vec![];
        for s in 1..8 {
            let src = Time::from_secs(0.5 * s as f64);
            let (mut a, mut b) = (0i64, N as i64);
            while b - a > 1 {
                let m = (a + b) / 2;
                if k.source_time(Time::from_scale(m, SR as i64)) <= src { a = m } else { b = m }
            }
            want.push(a);
        }
        assert!((want[1] - 62400).abs() <= 1 && (want[4] - 105600).abs() <= 1, "{want:?}");
        for (i, w) in want.iter().enumerate() {
            let near = found.iter().map(|f| (f - w).abs()).min().unwrap_or(i64::MAX);
            // a marker within a millisecond, what lies between them within two
            let most = if i == 1 || i == 4 { 48 } else { 96 };
            assert!(near <= most, "{mode}: click {} at {w}: {near} samples off; {found:?}", i + 1);
        }
        // and the pitch is what it was
        assert!((found.len() as i64 - want.len() as i64).abs() <= 1, "{mode}: {found:?}");
    }
}
/// The two modes are two ways: a voice comes out of "voice" with its pulses whole, and the modes sound different; "auto" takes the one that suits.
#[test]
fn modes_are_two_ways() {
    let render = |x: &[f32], mode: &str| {
        let (mut r, c) = rig(x.to_vec());
        let seq = r.seq;
        warp::add(&mut r.p, seq, c, Time::from_secs(2.0)).unwrap();
        warp::shift(&mut r.p, seq, c, Time::from_secs(2.0), Time::from_secs(2.6)).unwrap();
        r.edit(c, |c| c.audio.set_json(schemas::clip_audio(), "stretch", &mode.into(), None).unwrap());
        left(&r.render(0, N))
    };
    let v = voice(N);
    let (auto, splice, smear) = (render(&v, "auto"), render(&v, "voice"), render(&v, "general"));
    assert!(splice != smear, "the two modes are one");
    assert!(auto == splice, "a voice is not spliced by itself");
    // pitch: the pulses come every 369 samples in both
    for y in [&splice, &smear] {
        let x = &y[24000..72000];
        let ac = |lag: usize| x[lag..].iter().zip(x).map(|(a, b)| (a * b) as f64).sum::<f64>();
        let best = (300..450).max_by(|a, b| ac(*a).total_cmp(&ac(*b))).unwrap();
        assert!((best as i64 - 369).abs() <= 3, "{best}");
    }
    // the crest of a spliced voice is that of the voice
    let crest = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs())) as f64 / rms(x);
    assert!((crest(&splice[24000..72000]) / crest(&v[24000..72000]) - 1.0).abs() < 0.15, "{} {}", crest(&splice[24000..72000]), crest(&v[24000..72000]));
    // music goes the other way
    let m = left(&music(5, N));
    assert!(render(&m, "auto") == render(&m, "general"));
}
