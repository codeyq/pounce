//! aud-eq: the equaliser of a clip (four of its bands) and of a track (six) against the analog prototypes that its bands stand for, computed here and
//! nowhere in the product: what a sweep through the mixer measures is within a tenth of a decibel of them.
mod common;
use common::*;
use pn_base::Time;
use pn_model::*;
use std::f64::consts::PI;

#[derive(Copy, Clone, Debug)]
struct Band {
    kind: &'static str,
    freq: f64,
    gain: f64,
    q: f64,
}
/// |H(jf)| of the prototype, dB (Audio EQ Cookbook, before any transform).
fn theory(b: &Band, f: f64) -> f64 {
    let x = f / b.freq;
    let a = 10f64.powf(b.gain / 40.0);
    // complex numbers as (re, im), s = j x
    let abs2 = |re: f64, im: f64| re * re + im * im;
    let (num, den) = match b.kind {
        "bell" => (abs2(1.0 - x * x, x * a / b.q), abs2(1.0 - x * x, x / (a * b.q))),
        "low_shelf" => (a * a * abs2(a - x * x, a.sqrt() / b.q * x), abs2(1.0 - a * x * x, a.sqrt() / b.q * x)),
        "high_shelf" => (a * a * abs2(1.0 - a * x * x, a.sqrt() / b.q * x), abs2(a - x * x, a.sqrt() / b.q * x)),
        "notch" => (abs2(1.0 - x * x, 0.0), abs2(1.0 - x * x, x / b.q)),
        // 12 dB an octave
        "low_cut" => (x.powi(4), abs2(1.0 - x * x, x / b.q)),
        "high_cut" => (1.0, abs2(1.0 - x * x, x / b.q)),
        _ => (1.0, 1.0),
    };
    10.0 * (num / den).max(1e-30).log10()
}
/// Logarithmic sweep points, 25 Hz to 12 kHz.
fn points() -> Vec<f64> {
    (0..90).map(|i| 25.0 * 480f64.powf(i as f64 / 89.0)).collect()
}
/// Response of a rig to an impulse at `at`, dB at `f`.
fn measured(r: &Rig, at: usize, n: usize) -> Vec<f64> {
    let y = left(&r.render(0, at + n));
    let h = &y[at..];
    points()
        .iter()
        .map(|f| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, v) in h.iter().enumerate() {
                let p = 2.0 * PI * f * i as f64 / SR as f64;
                re += *v as f64 * p.cos();
                im -= *v as f64 * p.sin();
            }
            10.0 * ((re * re + im * im) / 0.25).max(1e-30).log10()
        })
        .collect()
}
const AT: usize = 9600;
fn impulse() -> (Rig, pn_base::Id, usize) {
    let n = 1 << 17;
    let mut r = Rig::new(1);
    let mut x = vec![0f32; n * 2];
    (x[AT * 2], x[AT * 2 + 1]) = (0.5, 0.5);
    let m = r.media(2, x);
    let c = r.clip(0, m, 0.0, n as f64 / SR as f64, 0.0);
    (r, c, n - AT - 4800)
}
fn params(ps: &mut ParamSet, s: &'static ParamSchema, bands: &[Band]) {
    for i in 1..=6 {
        ps.set_json(s, &format!("eq{i}_type"), &"off".into(), None).unwrap();
    }
    for (i, b) in bands.iter().enumerate() {
        let k = |w: &str| format!("eq{}_{w}", i + 1);
        ps.set_json(s, &k("type"), &b.kind.into(), None).unwrap();
        for (w, v) in [("freq", b.freq), ("gain", b.gain), ("q", b.q)] {
            ps.set(s, &k(w), [v as f32; 4], None).unwrap();
        }
    }
}
/// A clip with the equaliser as its effect.
fn clip(bands: &[Band]) -> Vec<f64> {
    let (mut r, c, n) = impulse();
    let mut e = Effect::new(500, "eq");
    params(&mut e.params, schemas::audio_fx("eq").unwrap(), bands);
    r.edit(c, |c| c.afx.push(e));
    measured(&r, AT, n)
}
fn track(bands: &[Band]) -> Vec<f64> {
    let (mut r, _, n) = impulse();
    let t = r.track_mut(0);
    params(&mut t.audio, schemas::track_audio(), bands);
    t.audio.set_f(schemas::track_audio(), "eq_on", 1.0).unwrap();
    measured(&r, AT, n)
}
fn near(got: &[f64], bands: &[Band], most: f64, what: &str) {
    for (f, g) in points().into_iter().zip(got) {
        let want: f64 = bands.iter().map(|b| theory(b, f)).sum();
        // (what is 40 dB down is down)
        if want > -40.0 {
            assert!((g - want).abs() <= most, "{what}: {f:.0} Hz: {g:.3} dB, the theory says {want:.3}");
        }
    }
}
/// Every type by itself, at the ends of its ranges too, on a clip and on a track.
#[test]
fn every_type_of_band_is_its_prototype() {
    for kind in ["bell", "low_shelf", "high_shelf", "notch", "low_cut", "high_cut"] {
        for freq in [60.0, 250.0, 1000.0, 4000.0] {
            for (gain, q) in [(6.0, 0.71), (-6.0, 0.71), (12.0, 1.0), (-18.0, 2.0), (3.0, 0.4), (9.0, 4.0)] {
                // (a shelf with a resonance is not what shelves are for; a cut has no gain)
                if kind.ends_with("shelf") && q > 1.0 || kind.ends_with("cut") && gain != 6.0 && gain != -6.0 {
                    continue;
                }
                let gain = if kind.ends_with("cut") || kind == "notch" { 0.0 } else { gain };
                let b = [Band { kind, freq, gain, q }];
                near(&clip(&b), &b, 0.1, &format!("clip {b:?}"));
            }
        }
    }
    for b in [Band { kind: "bell", freq: 700.0, gain: 7.0, q: 1.4 }, Band { kind: "low_shelf", freq: 120.0, gain: -9.0, q: 0.71 }, Band { kind: "high_shelf", freq: 5000.0, gain: 4.0, q: 0.71 }, Band { kind: "low_cut", freq: 80.0, gain: 0.0, q: 0.71 }] {
        near(&track(&[b]), &[b], 0.1, &format!("track {b:?}"));
    }
}
/// Four bands of a clip and six of a track together: the sum of them, in whatever order they are.
#[test]
fn bands_add_up() {
    let four = [
        Band { kind: "low_cut", freq: 70.0, gain: 0.0, q: 0.71 },
        Band { kind: "bell", freq: 300.0, gain: -8.0, q: 1.2 },
        Band { kind: "bell", freq: 2500.0, gain: 5.5, q: 0.9 },
        Band { kind: "high_shelf", freq: 6000.0, gain: 6.0, q: 0.71 },
    ];
    near(&clip(&four), &four, 0.1, "four bands");
    let mut back = four;
    back.reverse();
    near(&clip(&back), &four, 0.1, "four bands the other way round");
    let six = [four[0], Band { kind: "low_shelf", freq: 150.0, gain: 4.0, q: 0.71 }, four[1], Band { kind: "notch", freq: 1000.0, gain: 0.0, q: 5.0 }, four[2], four[3]];
    near(&track(&six), &six, 0.1, "six bands");
    near(&clip(&six), &six, 0.1, "six bands of a clip");
    // off, and all bands off, is the sound as it was
    assert!(clip(&[]).iter().all(|g| g.abs() < 1e-5));
    let (r, _, n) = impulse();
    assert!(measured(&r, AT, n).iter().all(|g| g.abs() < 1e-5));
}
/// A band that moves is where its keyframes say at the moment it is heard (the sample of the clip, not of the timeline).
#[test]
fn a_band_that_moves_is_in_place() {
    let n = SR as usize * 4;
    let mut r = Rig::new(1);
    let m = r.mono(sine(1000.0, 0.25, n));
    // the clip begins at one second, in the middle of its media
    let c = r.clip(0, m, 1.0, 2.0, 1.0);
    let mut e = Effect::new(500, "eq");
    let s = schemas::audio_fx("eq").unwrap();
    params(&mut e.params, s, &[Band { kind: "bell", freq: 1000.0, gain: 0.0, q: 1.0 }]);
    e.params.set_keys(s, "eq1_gain", vec![Keyframe::new(Time::ZERO, -12.0), Keyframe::new(Time::from_secs(2.0), 12.0)]).unwrap();
    r.edit(c, |c| c.afx.push(e));
    let y = left(&r.render(0, n));
    for t in [0.25f64, 0.5, 1.0, 1.5, 1.75] {
        let at = ((1.0 + t) * SR as f64) as usize;
        let got = db(rms(&y[at - 480..at + 480]) / 0.25 * std::f64::consts::SQRT_2);
        assert!((got - (-12.0 + 12.0 * t)).abs() < 0.25, "{t} s: {got}");
    }
}
