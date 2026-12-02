//! Every insert effect through the mixer: neutrality, latency compensation, determinism, and what each one is for.
mod common;
use common::*;
use pn_audio::dsp::fft::RealFft;
use pn_audio::dsp::math::{Rng, hann};
use pn_audio::fx;
use pn_base::Time;
use pn_model::*;
use std::f64::consts::PI;

/// Stereo source through one track effect.
struct FxRig(Rig);
impl FxRig {
    fn new(x: Vec<f32>, kind: &str, set: &[(&str, f32)]) -> FxRig {
        let mut r = Rig::new(1);
        let n = x.len() as f64 / 96000.0;
        let m = r.media(2, x);
        r.clip(0, m, 0.0, n, 0.0);
        let mut e = Effect::new(500, kind);
        let s = schemas::audio_fx(kind).unwrap();
        for (k, v) in set {
            e.params.set_f(s, k, *v).unwrap();
        }
        r.track_mut(0).afx.push(e);
        FxRig(r)
    }
    fn choice(mut self, id: &str, v: &str) -> FxRig {
        let e = &mut self.0.track_mut(0).afx[0];
        let s = schemas::audio_fx(&e.kind).unwrap();
        e.params.set_json(s, id, &v.into(), None).unwrap();
        self
    }
    fn run(&self, frames: usize) -> Vec<f32> {
        self.0.render(0, frames)
    }
}
fn stereo(x: &[f32]) -> Vec<f32> {
    x.iter().flat_map(|v| [*v, *v]).collect()
}
fn amp(x: &[f32], f: f64) -> f64 {
    let (mut c, mut s) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let p = 2.0 * PI * f * i as f64 / 48000.0;
        let w = hann(i, x.len());
        c += *v as f64 * w * p.cos();
        s += *v as f64 * w * p.sin();
    }
    (c * c + s * s).sqrt() * 4.0 / x.len() as f64
}
fn response(x: &[f32], y: &[f32], f: f64) -> f64 {
    db(amp(y, f) / amp(x, f))
}

#[test]
fn every_effect_of_the_schema_is_implemented() {
    for s in schemas::AUDIO_FX {
        assert!(fx::supported(s.id), "{} has a schema but no implementation", s.id);
    }
    for k in fx::KINDS {
        assert!(schemas::audio_fx(k).is_some(), "{k} has no schema");
    }
}

#[test]
fn defaults_are_finite_deterministic_and_compensated() {
    let x = music(3, 48000 * 3);
    for s in schemas::AUDIO_FX {
        let r = FxRig::new(x.clone(), s.id, &[]);
        let a = r.run(96000);
        assert!(a.iter().all(|v| v.is_finite()) && peak(&a) < 4.0 && rms(&a) > 1e-3, "{}", s.id);
        let b = r.0.render_blocks(0, 96000, &[512, 77, 2048, 64]);
        assert_eq!(max_diff(&a, &b), 0.0, "{} depends on block size", s.id);
        // the envelope stays on time: cross-correlation of the energy contour with the input peaks at zero lag
        // (what is heard through something is another part of the sound: `sounds_come_through_something` of restore.rs looks at its time)
        if !matches!(s.id, "reverb" | "delay" | "chorus" | "heard_through") {
            let env = |v: &[f32]| v.chunks(128).map(rms).collect::<Vec<_>>();
            let (p, q) = (env(&x[..96000 * 2]), env(&a));
            let score = |lag: i64| (200..1200i64).map(|i| p[i as usize] * q[(i + lag) as usize]).sum::<f64>();
            let best = (-40..=40).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap();
            assert!(best.abs() <= 3, "{}: {best} x 1.3 ms late", s.id);
        }
    }
}

#[test]
fn neutral_settings_null() {
    let x = music(4, 48000 * 3);
    for (kind, set, limit) in [
        ("eq", &[("eq1_type", 0.0), ("eq6_type", 0.0)][..], 0.0f32),
        ("compressor", &[("ratio", 1.0)], 2e-6),
        ("compressor", &[("mix", 0.0)], 2e-6),
        ("gate", &[("threshold", -90.0), ("range", 0.0)], 1e-6),
        ("limiter", &[("ceiling", 0.0)], 0.0),
        ("de_esser", &[("threshold", 0.0)], 1e-4),
        ("reverb", &[("mix", 0.0)], 0.0),
        ("delay", &[("mix", 0.0)], 0.0),
        ("noise_reduction", &[("reduction", 0.0)], 3e-6),
        ("noise_reduction", &[("mix", 0.0)], 0.0),
        ("filter", &[("mix", 0.0)], 0.0),
        ("pitch_shift", &[("mix", 0.0)], 0.0),
        ("chorus", &[("mix", 0.0)], 0.0),
        ("flanger", &[("mix", 0.0)], 0.0),
        ("distortion", &[("mix", 0.0)], 0.0),
        ("de_hum", &[("reduction", 0.0)], 1e-6),
        ("leveler", &[("mix", 0.0)], 0.0),
        ("leveler", &[("max_gain", 0.0), ("max_cut", 0.0)], 1e-6),
        ("voice_enhance", &[("mix", 0.0)], 0.0),
        ("stereo_tool", &[], 1e-6),
        ("vocal_channel", &[("hpf_on", 0.0), ("eq_on", 0.0), ("comp_on", 0.0), ("deess_on", 0.0)], 1e-6),
        ("de_click", &[("amount", 0.0)], 0.0),
        ("de_reverb", &[("amount", 0.0)], 3e-6),
        ("de_clip", &[("amount", 0.0), ("threshold", -20.0)], 0.0),
        ("de_plosive", &[("amount", 0.0)], 3e-6),
        ("de_breath", &[("amount", 0.0)], 0.0),
        ("soft_clip", &[("mix", 0.0)], 0.0),
        ("heard_through", &[("mix", 0.0)], 0.0),
        ("match_eq", &[], 0.0),
        ("room_tone", &[], 0.0),
    ] {
        let y = FxRig::new(x.clone(), kind, set).run(96000);
        let d = max_diff(&x[..192000], &y);
        assert!(d <= limit, "{kind} {set:?}: differs by {d}");
    }
}

#[test]
fn eq_and_filter_responses() {
    let x = noise(1, 0.05, 48000 * 3);
    let y =
        left(&FxRig::new(stereo(&x), "eq", &[("eq1_type", 0.0), ("eq6_type", 0.0), ("eq3_gain", 9.0), ("eq3_freq", 1000.0)]).run(144000));
    let (a, b) = (amp(&y[24000..120000], 1000.0), amp(&x[24000..120000], 1000.0));
    assert!((db(a / b) - 9.0).abs() < 0.3, "{}", db(a / b));
    for (slope, want) in [("12", 12.0), ("24", 24.0), ("48", 48.0)] {
        let tone = |f: f64| -> f64 {
            let x = sine(f, 0.5, 96000);
            let y =
                left(&FxRig::new(stereo(&x), "filter", &[("freq", 2000.0)]).choice("slope", slope).choice("type", "high_pass").run(96000));
            response(&x[48000..], &y[48000..], f)
        };
        // one octave well below the corner
        let d = tone(500.0) - tone(250.0);
        assert!((d - want).abs() < 1.0, "{slope}: {d:.1} dB/oct");
        assert!(tone(8000.0).abs() < 0.5);
    }
    let x = sine(1000.0, 0.5, 96000);
    let notch = left(&FxRig::new(stereo(&x), "filter", &[("freq", 1000.0), ("q", 4.0)]).choice("type", "notch").run(96000));
    assert!(peak(&notch[48000..]) < 1e-3);
}

#[test]
fn compressor_detectors_agree_on_tones() {
    let x = sine(1000.0, 0.5, 96000);
    let level = |det: &str| {
        let y = left(
            &FxRig::new(stereo(&x), "compressor", &[("threshold", -20.0), ("ratio", 4.0), ("knee", 0.0)])
                .choice("detector", det)
                .run(96000),
        );
        db(amp(&y[48000..], 1000.0))
    };
    // -6 dBFS is 14 dB over the threshold: 4:1 leaves 3.5 dB of it
    let want = -20.0 + (20.0 - 6.02) / 4.0;
    for d in ["peak", "rms"] {
        assert!((level(d) - want).abs() < 0.5, "{d}: {}", level(d));
    }
}

#[test]
fn limiter_holds_its_ceiling_at_any_lookahead() {
    let x: Vec<f32> = music(6, 48000 * 2).iter().map(|v| v * 3.0).collect();
    for look in [0.0, 1.0, 3.0, 20.0] {
        let y = FxRig::new(x.clone(), "limiter", &[("ceiling", -3.0), ("gain", 6.0), ("lookahead", look)]).run(90000);
        assert!(db(peak(&y) as f64) <= -3.0 + 0.01, "{look}: {}", db(peak(&y) as f64));
    }
}

#[test]
fn de_esser_tames_sibilance_only() {
    for (f, amount) in [(6500.0, true), (800.0, false)] {
        let x = sine(f, 0.3, 96000);
        let y = left(&FxRig::new(stereo(&x), "de_esser", &[("threshold", -40.0), ("range", 12.0)]).run(96000));
        let g = response(&x[48000..], &y[48000..], f);
        if amount { assert!((g + 12.0).abs() < 1.0, "{f}: {g}") } else { assert!(g > -1.0, "{f}: {g}") }
    }
    // listen plays the band
    let x = sine(800.0, 0.3, 48000);
    let y = left(&FxRig::new(stereo(&x), "de_esser", &[("listen", 1.0)]).run(48000));
    assert!(response(&x[24000..], &y[24000..], 800.0) < -15.0);
}

#[test]
fn delay_echoes_and_reverb_tail() {
    let mut x = vec![0.0f32; 96000];
    x[4800] = 0.8;
    let y =
        FxRig::new(stereo(&x), "delay", &[("time", 250.0), ("feedback", 50.0), ("mix", 50.0), ("low_cut", 20.0), ("high_cut", 20000.0)])
            .run(96000);
    let l = left(&y);
    assert!((l[4800] - 0.8).abs() < 1e-6, "dry at full level up to 50 %");
    let near = |t: usize| l[t - 4..t + 8].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let (a, b) = (near(4800 + 12000), near(4800 + 24000));
    assert!(a > 0.4 && (b / a - 0.5).abs() < 0.15, "{a} {b}");
    let y = FxRig::new(stereo(&x), "delay", &[("time", 250.0), ("feedback", 60.0), ("mix", 100.0), ("ping_pong", 1.0)]).run(96000);
    let (l, r) = (left(&y), right(&y));
    let e = |v: &[f32], t: usize| rms(&v[t..t + 200]);
    assert!(e(&l, 16790) > 20.0 * e(&r, 16790) && e(&r, 28790) > 20.0 * e(&l, 28790), "alternates");
    for space in ["room", "chamber", "hall", "plate", "cathedral", "spring"] {
        let y = left(&FxRig::new(stereo(&x), "reverb", &[("mix", 100.0), ("decay", 1.5)]).choice("space", space).run(96000));
        let (early, late) = (rms(&y[9600..14400]), rms(&y[60000..64800]));
        assert!(early > 1e-4 && late < early * 0.2 && late > early * 1e-4, "{space}: {early} {late}");
    }
}

#[test]
fn noise_reduction_lowers_the_floor_and_keeps_the_signal() {
    // a pulsed tone in white noise
    let n = 48000 * 6;
    let tone: Vec<f32> =
        (0..n).map(|i| if (i / 24000) % 2 == 1 { ((2.0 * PI * 700.0 * i as f64 / 48000.0).sin() * 0.3) as f32 } else { 0.0 }).collect();
    let nz = noise(3, 0.01, n);
    let x: Vec<f32> = tone.iter().zip(&nz).map(|(a, b)| a + b).collect();
    for adaptive in [1.0, 0.0] {
        let y = left(&FxRig::new(stereo(&x), "noise_reduction", &[("reduction", 18.0), ("adaptive", adaptive)]).run(n));
        // pauses and tones of the second half
        let (pa, pb) = (rms(&y[4 * 48000 + 6000..4 * 48000 + 20000]), rms(&x[4 * 48000 + 6000..4 * 48000 + 20000]));
        let red = db(pa / pb);
        assert!((-21.0..-13.0).contains(&red), "adaptive {adaptive}: floor changed by {red:.1} dB");
        let s = 4 * 48000 + 24000 + 4000..4 * 48000 + 24000 + 20000;
        let keep = db(amp(&y[s.clone()], 700.0) / amp(&x[s], 700.0));
        assert!(keep.abs() < 0.5, "tone changed by {keep:.2} dB");
    }
    // a learned profile does it too, and listen plays only what is removed
    let prof = fx::learn_noise_profile(&stereo(&nz[..96000]), SR).unwrap();
    assert!((prof.at(1000.0) - prof.at(8000.0)).abs() < 2.0, "white noise profile is flat");
    assert_eq!(
        fx::NoiseProfile::from_text(&prof.to_text()).unwrap().db.map(f32::round),
        prof.db.map(|d| ((d + 170.0) * 1.5).round() / 1.5 - 170.0).map(f32::round)
    );
    let mut r = FxRig::new(stereo(&x), "noise_reduction", &[("reduction", 18.0), ("adaptive", 0.0)]);
    r.0.track_mut(0).afx[0].params.set_text("profile", &prof.to_text());
    let y = left(&r.run(n));
    let red = db(rms(&y[4 * 48000 + 6000..4 * 48000 + 20000]) / rms(&x[4 * 48000 + 6000..4 * 48000 + 20000]));
    assert!((-21.0..-13.0).contains(&red), "learned: {red:.1} dB");
    let y = left(&FxRig::new(stereo(&x), "noise_reduction", &[("reduction", 18.0), ("listen", 1.0)]).run(n));
    assert!(db(amp(&y[220000..236000], 700.0) / 0.3) < -25.0, "tone is not in the removed part");
}

#[test]
fn de_hum_removes_hum_even_when_it_drifts() {
    let n = 48000 * 8;
    for (hz, track, limit) in [(50.0, 0.0, -30.0), (50.2, 1.0, -22.0)] {
        let x: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / 48000.0;
                ((1..=5).map(|h| (2.0 * PI * hz * h as f64 * t).sin() * 0.05 / h as f64).sum::<f64>() + (2.0 * PI * 1013.0 * t).sin() * 0.1)
                    as f32
            })
            .collect();
        let y = left(&FxRig::new(stereo(&x), "de_hum", &[("track", track), ("harmonics", 8.0)]).run(n));
        let (a, b) = (&x[n - 96000..], &y[n - 96000..]);
        for h in 1..=5 {
            let g = response(a, b, hz * h as f64);
            assert!(g < limit, "{hz} Hz harmonic {h}: {g:.1} dB");
        }
        assert!(response(a, b, 1013.0).abs() < 0.3);
    }
}

#[test]
fn de_click_repairs_clicks_and_leaves_clean_audio_alone() {
    let clean = left(&music(8, 48000 * 4));
    let y = left(&FxRig::new(stereo(&clean), "de_click", &[]).run(180000));
    let untouched = clean[..180000].iter().zip(&y).filter(|(a, b)| a == b).count() as f64 / 180000.0;
    assert!(untouched > 0.995, "{untouched}");
    let tone: Vec<f32> = (0..48000 * 4)
        .map(|i| ((2.0 * PI * 261.6 * i as f64 / 48000.0).sin() * 0.2 + (2.0 * PI * 659.0 * i as f64 / 48000.0).sin() * 0.1) as f32)
        .collect();
    let mut dirty = tone.clone();
    let mut r = Rng(5);
    let mut spots = vec![];
    for k in 0..40 {
        let at = 9000 + k * 4000 + (r.unit() * 1000.0) as usize;
        let w = 1 + (r.unit() * 30.0) as usize;
        for i in 0..w {
            dirty[at + i] += r.bipolar() * 0.8;
        }
        spots.push(at);
    }
    let y = left(&FxRig::new(stereo(&dirty), "de_click", &[("sensitivity", 60.0)]).run(180000));
    let err = |v: &[f32]| {
        spots
            .iter()
            .filter(|s| **s + 64 < 180000)
            .map(|s| rms(&v[*s - 4..*s + 60].iter().zip(&tone[*s - 4..*s + 60]).map(|(a, b)| a - b).collect::<Vec<_>>()))
            .sum::<f64>()
    };
    let g = db(err(&y) / err(&dirty));
    assert!(g < -25.0, "clicks reduced by {g:.1} dB");
}

#[test]
fn leveler_evens_out_loudness() {
    let n = 48000 * 24;
    let voice: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f64 / 48000.0;
            let lv = if t < 8.0 {
                0.02
            } else if t < 16.0 {
                0.2
            } else {
                0.06
            };
            ((2.0 * PI * 220.0 * t).sin() + (2.0 * PI * 1300.0 * t).sin() * 0.5) as f32
                * lv
                * (0.6 + 0.4 * (2.0 * PI * 3.0 * t).sin() as f32)
        })
        .collect();
    let y = FxRig::new(stereo(&voice), "leveler", &[("target", -20.0), ("max_gain", 24.0), ("max_cut", 24.0), ("speed", 60.0)]).run(n);
    let lufs = |a: usize, b: usize| {
        let mut l = pn_audio::loudness::Loudness::stereo(48000.0);
        l.push_interleaved(&y[a * 96000..b * 96000]);
        l.stats().integrated
    };
    for (a, b) in [(5, 8), (12, 16), (20, 24)] {
        assert!((lufs(a, b) + 20.0).abs() < 2.0, "{a}..{b} s: {} LUFS", lufs(a, b));
    }
}

#[test]
fn pitch_shift_in_tune_with_and_without_formants() {
    for st in [-7.0f32, 5.0, 12.0] {
        let x = sine(400.0, 0.3, 48000 * 4);
        let y = left(&FxRig::new(stereo(&x), "pitch_shift", &[("semitones", st), ("formant", 0.0)]).run(48000 * 4));
        let (f, a) = dominant(&y[72000..72000 + 65536]);
        let cents = 1200.0 * (f / (400.0 * 2f64.powf(st as f64 / 12.0))).log2();
        assert!(cents.abs() < 2.0, "{st}: {cents}");
        assert!(db(a / 0.3).abs() < 1.0, "{st}: {a}");
    }
    // a 120 Hz pulse train through a 1 kHz formant, up five semitones
    let mut z = [0.0f64; 2];
    let r = (-PI * 120.0 / 48000.0f64).exp();
    let x: Vec<f32> = (0..48000 * 4)
        .map(|i| {
            let ex = if i % 400 == 0 { 1.0 } else { 0.0 };
            let y = ex + 2.0 * r * (2.0 * PI * 1000.0 / 48000.0).cos() * z[0] - r * r * z[1];
            z = [y, z[0]];
            (y * 0.1) as f32
        })
        .collect();
    let centroid = |v: &[f32]| {
        let n = 16384;
        let mut f = RealFft::<f32>::new(n);
        let w: Vec<f32> = (0..n).map(|i| v[96000 + i] * hann(i, n) as f32).collect();
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&w, &mut re, &mut im);
        let (mut a, mut b) = (0.0, 0.0);
        for k in (400 * n / 48000)..(2500 * n / 48000) {
            let e = (re[k] as f64).powi(2) + (im[k] as f64).powi(2);
            a += e * k as f64 * 48000.0 / n as f64;
            b += e;
        }
        a / b
    };
    let c0 = centroid(&x);
    let on = centroid(&left(&FxRig::new(stereo(&x), "pitch_shift", &[("semitones", 5.0), ("formant", 1.0)]).run(48000 * 4)));
    let off = centroid(&left(&FxRig::new(stereo(&x), "pitch_shift", &[("semitones", 5.0), ("formant", 0.0)]).run(48000 * 4)));
    assert!((on / c0 - 1.0).abs() < 0.12, "formant kept: {c0:.0} -> {on:.0} Hz");
    assert!(off / c0 > 1.22, "formant moves with the pitch: {c0:.0} -> {off:.0} Hz");
}

#[test]
fn distortion_adds_harmonics_and_keeps_level() {
    for t in ["soft", "tube", "tape", "hard", "foldback", "bitcrush"] {
        let x = sine(500.0, 0.25, 96000);
        let drive = if t == "bitcrush" { 36.0 } else { 18.0 };
        let y = left(&FxRig::new(stereo(&x), "distortion", &[("drive", drive), ("tone", 20000.0)]).choice("type", t).run(96000));
        let tail = &y[48000..];
        let harm = (2..8).map(|h| amp(tail, 500.0 * h as f64)).fold(0.0, f64::max) / amp(tail, 500.0);
        assert!(harm > if t == "bitcrush" { 0.01 } else { 0.03 }, "{t}: {harm}");
        assert!(db(amp(tail, 500.0) / 0.25).abs() < 8.0, "{t}");
        assert!(tail.iter().map(|v| *v as f64).sum::<f64>().abs() / (tail.len() as f64) < 1e-3, "{t}: no DC");
    }
}

#[test]
fn stereo_tool_modes() {
    let mut x = vec![0.0; 96000 * 2];
    for i in 0..96000 {
        x[2 * i] = (0.3 * (2.0 * PI * 400.0 * i as f64 / 48000.0).sin()) as f32;
        x[2 * i + 1] = (0.1 * (2.0 * PI * 900.0 * i as f64 / 48000.0).sin()) as f32;
    }
    let run = |m: &str, set: &[(&str, f32)]| {
        let y = FxRig::new(x.clone(), "stereo_tool", set).choice("mode", m).run(48000);
        (left(&y)[10000..10000 + 24000].to_vec(), right(&y)[10000..10000 + 24000].to_vec())
    };
    let near = |v: f64, w: f64| (v - w).abs() < 0.004;
    let (l, r) = run("swap", &[]);
    assert!(near(amp(&l, 900.0), 0.1) && near(amp(&r, 400.0), 0.3) && near(amp(&l, 400.0), 0.0));
    let (l, r) = run("mono", &[]);
    assert!(near(amp(&l, 400.0), 0.15) && near(amp(&r, 900.0), 0.05) && max_diff(&l, &r) < 1e-6);
    let (l, r) = run("right", &[]);
    assert!(near(amp(&l, 900.0), 0.1) && near(amp(&l, 400.0), 0.0) && max_diff(&l, &r) < 1e-6);
    let (l, _) = run("side", &[]);
    assert!(near(amp(&l, 400.0), 0.15));
    let (_, r) = run("stereo", &[("delay", 10.0)]);
    assert!(
        (r[480] - {
            let p = 2.0 * PI * 900.0 * 10000.0 / 48000.0;
            (0.1 * p.sin()) as f32
        })
        .abs()
            < 1e-3,
        "right channel 10 ms late"
    );
    let (l, r) = run("stereo", &[("width", 0.0)]);
    assert!(max_diff(&l, &r) < 1e-6);
    // the bass becomes mono, the treble stays wide
    let wide: Vec<f32> = (0..96000)
        .flat_map(|i| {
            let t = i as f64 / 48000.0;
            let s = (2.0 * PI * 60.0 * t).sin() * 0.2 + (2.0 * PI * 2000.0 * t).sin() * 0.2;
            [s as f32, -s as f32]
        })
        .collect();
    let y = left(&FxRig::new(wide, "stereo_tool", &[("bass_mono", 200.0)]).run(96000));
    assert!(amp(&y[48000..], 60.0) < 0.01 && amp(&y[48000..], 2000.0) > 0.18);
}

#[test]
fn toggling_and_turning_knobs_does_not_click() {
    // every parameter of every effect jumps to both ends while a tone plays; nothing may step
    let x = stereo(&sine(110.0, 0.3, 48000 * 30));
    for s in schemas::AUDIO_FX {
        let o = pn_audio::RenderOpts::default();
        let mut r = FxRig::new(x.clone(), s.id, &[]).0;
        let mut m = pn_audio::Mixer::new(SR);
        let mut out = vec![];
        let mut k = 0i64;
        let mut play = |r: &Rig, blocks: usize, out: &mut Vec<f32>| {
            let (p, q) = r.snap();
            for _ in 0..blocks {
                let mut b = vec![0.0; 1024];
                m.render(&p, &q, k * 512, &mut b, &r.assets, &o);
                k += 1;
                out.extend(left(&b));
            }
        };
        play(&r, 100, &mut out);
        let start = out.len();
        for d in s.defs {
            // gain-like jumps only: modes and times that legitimately rearrange the signal are covered elsewhere
            if d.ty != ParamType::Float
                || !matches!(d.unit, "dB" | "%")
                || matches!(s.id, "distortion" | "reverb" | "flanger" | "delay" | "de_click")
            {
                continue;
            }
            for v in [d.smin, d.smax, d.def[0]] {
                r.track_mut(0).afx[0].params.set(s, d.id, [v, 0., 0., 0.], None).unwrap();
                play(&r, 30, &mut out);
            }
        }
        // enabling and disabling crossfades two chains
        for on in [false, true] {
            r.track_mut(0).afx[0].enabled = on;
            play(&r, 60, &mut out);
        }
        let y = &out[start..];
        assert!(y.iter().all(|v| v.is_finite()), "{}", s.id);
        if !matches!(s.id, "distortion" | "chorus" | "flanger" | "pitch_shift" | "reverb" | "delay") {
            let q = roughness(y);
            // up to +24 dB of gain scales the tone's own curvature
            assert!(q < 0.02, "{}: {:?}", s.id, roughest(y));
        }
    }
}

#[test]
fn clip_effects_run_through_the_same_chain() {
    let x = stereo(&sine(1000.0, 0.3, 48000 * 2));
    let mut r = Rig::new(1);
    let m = r.media(2, x.clone());
    let c = r.clip(0, m, 0.25, 1.0, 0.5);
    r.edit(c, |c| {
        let mut e = Effect::new(9, "eq");
        e.params.set_f(schemas::audio_fx("eq").unwrap(), "eq3_gain", -12.0).unwrap();
        e.params.set_f(schemas::audio_fx("eq").unwrap(), "eq3_freq", 1000.0).unwrap();
        c.afx = vec![e, Effect::new(10, "limiter")];
    });
    let y = left(&r.render(0, 72000));
    assert!(peak(&y[..11990]) < 1e-3 && peak(&y[60100..]) < 1e-3, "nothing outside the clip");
    let g = db(amp(&y[24000..48000], 1000.0) / 0.3);
    assert!((g + 12.0).abs() < 0.2, "{g}");
    let _ = Time::ZERO;
}
