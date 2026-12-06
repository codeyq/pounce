//! afx-restore and afx-dynamics-extra: defects that are put into speech and taken out again, what it does to the speech, hearing what is taken away; a compressor of
//! bands whose sum is flat; a ceiling; sounds through something.
mod common;
use common::*;
use pn_audio::dsp::fft::RealFft;
use pn_audio::dsp::math::{Rng, hann};
use pn_audio::{Mixer, RenderOpts};
use pn_model::*;
use std::f64::consts::PI;

const N: usize = 48000 * 8;
/// One track of both channels alike through an effect.
fn run(x: &[f32], kind: &str, set: &[(&str, f32)], words: &[(&str, &str)]) -> Vec<f32> {
    let mut r = Rig::new(1);
    let m = r.media(1, x.to_vec());
    r.clip(0, m, 0.0, x.len() as f64 / SR as f64, 0.0);
    let mut e = Effect::new(500, kind);
    let s = schemas::audio_fx(kind).unwrap();
    set.iter().for_each(|(k, v)| e.params.set_f(s, k, *v).unwrap());
    words.iter().for_each(|(k, v)| e.params.set_json(s, k, &(*v).into(), None).unwrap());
    r.track_mut(0).afx.push(e);
    left(&r.render(0, x.len()))
}
fn left(x: &[f32]) -> Vec<f32> {
    x.iter().step_by(2).copied().collect()
}
fn diff(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x - y).collect()
}
/// Resonances of a vocal tract on pulses of vocal folds whose pitch moves, and noise for consonants; words with pauses between them. (where words are, the sound)
fn speech(seed: u64, f0: f64) -> (Vec<(usize, usize)>, Vec<f32>) {
    let mut rng = Rng(seed);
    let vowels = [[730.0, 1090.0, 2440.0], [270.0, 2290.0, 3010.0], [390.0, 1990.0, 2550.0], [570.0, 840.0, 2410.0], [300.0, 870.0, 2240.0]];
    let mut x = vec![0.0f32; N];
    let mut words = vec![];
    let mut at = 9600usize;
    let mut k = 0usize;
    while at + 24000 < N {
        let dur = 12000 + (rng.unit() * 9600.0) as usize;
        words.push((at, at + dur));
        let mut phase = 0.0f64;
        let mut s = [[0.0f64; 2]; 3];
        let v = vowels[k % vowels.len()];
        let w = vowels[(k + 2) % vowels.len()];
        for i in 0..dur {
            let t = i as f64 / dur as f64;
            let f = f0 * (1.0 + 0.12 * (2.0 * PI * (t * 0.7 + k as f64 * 0.3)).sin());
            phase += f / SR as f64;
            let mut e = 0.0;
            if phase >= 1.0 {
                phase -= 1.0;
                e = 1.0;
            }
            e += 0.004 * rng.bipolar() as f64;
            let mut y = 0.0;
            for (j, s) in s.iter_mut().enumerate() {
                let hz = v[j] + (w[j] - v[j]) * t;
                let (bw, g) = [(80.0, 1.0), (100.0, 0.6), (140.0, 0.3)][j];
                let r = (-PI * bw / SR as f64).exp();
                let z = e + 2.0 * r * (2.0 * PI * hz / SR as f64).cos() * s[0] - r * r * s[1];
                *s = [z, s[0]];
                y += g * z * (1.0 - r);
            }
            let env = (t / 0.06).min((1.0 - t) / 0.12).clamp(0.0, 1.0);
            x[at + i] = (y * env * 4.0) as f32;
        }
        at += dur + 6000 + (rng.unit() * 6000.0) as usize;
        k += 1;
    }
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    x.iter_mut().for_each(|v| *v *= 0.5 / peak);
    (words, x)
}
fn convolve(x: &[f32], h: &[f32]) -> Vec<f32> {
    let n = (x.len() + h.len()).next_power_of_two();
    let mut f = RealFft::<f32>::new(n);
    let spec = |v: &[f32], f: &mut RealFft<f32>| {
        let mut p = v.to_vec();
        p.resize(n, 0.0);
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&p, &mut re, &mut im);
        (re, im)
    };
    let (a, b) = (spec(x, &mut f), spec(h, &mut f));
    let re: Vec<f32> = (0..=n / 2).map(|k| a.0[k] * b.0[k] - a.1[k] * b.1[k]).collect();
    let im: Vec<f32> = (0..=n / 2).map(|k| a.0[k] * b.1[k] + a.1[k] * b.0[k]).collect();
    let mut y = vec![0.0; n];
    f.inverse(&re, &im, &mut y);
    y.truncate(x.len());
    y
}
/// Mean distance of two sounds in dB over bands of a sixth of an octave and frames of 43 ms, where the first one is within 40 dB of its loudest.
fn distance(a: &[f32], b: &[f32], spans: &[(usize, usize)]) -> f64 {
    let n = 2048;
    let mut f = RealFft::<f32>::new(n);
    let (mut sum, mut count) = (0.0, 0.0);
    let mut bands = |x: &[f32]| -> Vec<f64> {
        let w: Vec<f32> = x.iter().enumerate().map(|(i, v)| v * hann(i, n) as f32).collect();
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&w, &mut re, &mut im);
        (0..36).map(|k| {
            let (lo, hi) = (150.0 * 2f64.powf(k as f64 / 6.0), 150.0 * 2f64.powf((k + 1) as f64 / 6.0));
            let at = |h: f64| (h * n as f64 / SR as f64) as usize;
            (at(lo)..at(hi).max(at(lo) + 1)).map(|i| (re[i] as f64).powi(2) + (im[i] as f64).powi(2)).sum::<f64>()
        }).collect()
    };
    let mut rows = vec![];
    for (s, t) in spans {
        let mut at = *s;
        while at + n <= *t {
            rows.push((bands(&a[at..at + n]), bands(&b[at..at + n])));
            at += n / 2;
        }
    }
    let top = rows.iter().flat_map(|r| &r.0).fold(0.0f64, |m, v| m.max(*v));
    for (x, y) in &rows {
        for (p, q) in x.iter().zip(y).filter(|v| *v.0 > 1e-4 * top) {
            sum += (10.0 * (q.max(1e-12) / p).log10()).abs();
            count += 1.0;
        }
    }
    sum / count
}
/// Reverberation that ends in `t60` seconds and begins 50 ms behind the sound: what late reverberation is.
fn room(t60: f64, level: f32) -> Vec<f32> {
    let mut rng = Rng(77);
    let n = (t60 * SR as f64 * 1.2) as usize;
    let h: Vec<f32> = (0..n).map(|i| if i < 2400 { 0.0 } else { rng.gauss() * (-6.91 * i as f64 / (t60 * SR as f64)).exp() as f32 }).collect();
    let e = h.iter().map(|v| v * v).sum::<f32>().sqrt();
    h.iter().map(|v| v * level / e).collect()
}
#[test]
fn reverberation_goes_and_words_stay() {
    let (words, clean) = speech(3, 118.0);
    for (t60, level) in [(0.4, 0.5f32), (0.8, 0.4)] {
        let tail = convolve(&clean, &room(t60, level));
        let wet: Vec<f32> = clean.iter().zip(&tail).map(|(a, b)| a + b).collect();
        let y = run(&wet, "de_reverb", &[("amount", 80.0), ("decay", t60 as f32), ("depth", 30.0)], &[]);
        // between the words there is nothing but the room: from 60 ms behind a word to the next one
        let gaps: Vec<(usize, usize)> = words.windows(2).map(|w| (w[0].1 + 2880, w[1].0 - 2400)).filter(|g| g.1 > g.0 + 2400).collect();
        let of = |x: &[f32]| (gaps.iter().flat_map(|g| &x[g.0..g.1]).map(|v| (*v as f64).powi(2)).sum::<f64>()).sqrt();
        let left = of(&y) / of(&wet);
        // and it does not take the words with it
        let inner: Vec<(usize, usize)> = words.iter().map(|w| (w.0 + 1200, w.1 - 1200)).collect();
        let (before, after) = (distance(&clean, &wet, &inner), distance(&clean, &y, &inner));
        println!("de_reverb {t60}: {:.1} % of the tail left, words {before:.2} dB before, {after:.2} dB after", 100.0 * left);
        assert!(left < 0.2, "{t60}: {left:.3} of the reverberation is left");
        assert!(after < 2.5, "{t60}: words are {after:.2} dB apart from clean ones (before {before:.2})");
        // less of it is less, none is nothing
        let half = run(&wet, "de_reverb", &[("amount", 25.0), ("decay", t60 as f32), ("depth", 30.0)], &[]);
        let none = run(&wet, "de_reverb", &[("amount", 0.0), ("decay", t60 as f32), ("depth", 30.0)], &[]);
        assert!(of(&half) > 1.5 * of(&y) && of(&half) < 0.6 * of(&wet), "{} {} {}", of(&y), of(&half), of(&wet));
        assert!(rms(&diff(&none, &wet)[4800..]) < 1e-4 * rms(&wet));
    }
    // speech in no room is left as it is
    let dry = run(&clean, "de_reverb", &[("amount", 60.0), ("decay", 0.3)], &[]);
    let inner: Vec<(usize, usize)> = words.iter().map(|w| (w.0 + 1200, w.1 - 1200)).collect();
    let d = distance(&clean, &dry, &inner);
    println!("de_reverb of clean speech: {d:.2} dB");
    assert!(d < 1.5, "{d}");
}
/// "injected defects reduced by 80 %", by amplitude as the others, of voices that are made and of voices that speak.
#[test]
fn what_was_cut_off_comes_back() {
    let mut voices: Vec<(Vec<f32>, f32)> = [(5u64, 110.0, 3.0f32), (9, 205.0, 6.0), (3, 90.0, 6.0), (31, 150.0, 6.0), (59, 210.0, 3.0)].iter().map(|v| (speech(v.0, v.1).1, v.2)).collect();
    for (voice, words) in [("Daniel", "A professional editor listens closely to every word that is spoken."), ("Samantha", "She sells sea shells by the sea shore, and every morning our neighbours go out.")] {
        let Some(mut x) = say(voice, words) else { continue };
        x.resize(N, 0.0);
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        x.iter_mut().for_each(|v| *v *= 0.5 / peak);
        voices.extend([(x.clone(), 3.0), (x, 6.0)]);
    }
    for (clean, db_over) in voices {
        let limit = 0.5 * 10f32.powf(-db_over / 20.0);
        let dirty: Vec<f32> = clean.iter().map(|v| v.clamp(-limit, limit)).collect();
        let set = [("threshold", 20.0 * (limit * 0.999).log10())];
        let y = run(&dirty, "de_clip", &set, &[]);
        let hit: Vec<usize> = (0..N).filter(|i| clean[*i].abs() > limit).collect();
        let of = |x: &[f32]| (hit.iter().map(|i| ((x[*i] - clean[*i]) as f64).powi(2)).sum::<f64>()).sqrt();
        let left = of(&y) / of(&dirty);
        println!("de_clip {db_over} dB, {} samples: {:.1} % of the damage left", hit.len(), 100.0 * left);
        assert!(hit.len() > 100 && left < 0.2, "{db_over}: {left:.3} of the damage is left");
        // it lay beyond the limit, on its side
        assert!(hit.iter().all(|i| y[*i] * dirty[*i].signum() >= dirty[*i].abs()));
        // what was not cut off is bit for bit what it was
        let untouched = (0..N - 8192).filter(|i| clean[*i].abs() <= limit * 0.99).all(|i| y[i] == dirty[i]);
        assert!(untouched);
        // a run is made as one, also where a hop of the effect ends: no step that was not there
        let step = |x: &[f32], i: usize| x[i] - x[i - 1];
        let ends = (1..N / 1024 - 8).map(|k| k * 1024 + 512).filter(|i| clean[*i].abs() > limit && clean[*i - 1].abs() > limit);
        let steps = ends.map(|i| (step(&y, i) - step(&clean, i)).abs() / limit).fold((0, 0.0f32), |m, v| (m.0 + 1, m.1.max(v)));
        println!("  {} ends of hops in runs, steps of {:.3} of the limit at most", steps.0, steps.1);
        assert!(steps.1 < 0.05);
        // amount: half of the way
        let half = run(&dirty, "de_clip", &[set[0], ("amount", 50.0)], &[]);
        assert!(hit.iter().filter(|i| **i < N - 8192).all(|i| (half[*i] - 0.5 * (y[*i] + dirty[*i])).abs() < 1e-5));
        // a sound that was never cut off is not touched
        assert_eq!(run(&clean, "de_clip", &[("threshold", -0.5)], &[])[..N - 8192], clean[..N - 8192]);
    }
}
#[test]
fn plosives_go_and_the_voice_stays() {
    for f0 in [100.0, 210.0] {
        let (words, clean) = speech(21, f0);
        let mut dirty = clean.clone();
        let mut rng = Rng(4);
        let mut spots = vec![];
        // a burst of air on the microphone at the beginning of every second word
        for w in words.iter().step_by(2) {
            let (hz, n) = (28.0 + 45.0 * rng.unit(), 4800);
            let at = w.0 - 600;
            for i in 0..n {
                let t = i as f64 / SR as f64;
                let env = (t / 0.008).min(1.0) * (-t / 0.03).exp();
                dirty[at + i] += (0.6 * env * (2.0 * PI * hz * t).sin()) as f32;
            }
            spots.push((at, at + n));
        }
        let y = run(&dirty, "de_plosive", &[("amount", 48.0), ("sensitivity", 70.0)], &[]);
        let of = |x: &[f32]| spots.iter().map(|s| rms(&diff(&x[s.0..s.1], &clean[s.0..s.1])).powi(2)).sum::<f64>().sqrt();
        let left = of(&y) / of(&dirty);
        println!("de_plosive f0 {f0}: {:.1} % of the bursts left", 100.0 * left);
        assert!(left < 0.2, "{f0}: {left:.3} of the bursts is left");
        // the words without one are untouched, the others keep their voice
        for (k, w) in words.iter().enumerate().skip(1) {
            if k % 2 == 1 && w.1 + 4800 < N {
                let d = rms(&diff(&y[w.0..w.1], &clean[w.0..w.1])) / rms(&clean[w.0..w.1]);
                assert!(d < 0.01, "word {k}: {d}");
            }
        }
        let inner: Vec<(usize, usize)> = words.iter().step_by(2).map(|w| (w.0 + 4800, w.1 - 600)).filter(|w| w.1 > w.0 + 2048).collect();
        let d = distance(&clean, &y, &inner);
        assert!(d < 1.0, "{d} dB");
        // speech without any is left as it is
        let d = diff(&run(&clean, "de_plosive", &[("amount", 48.0), ("sensitivity", 70.0)], &[]), &clean);
        println!("de_plosive of clean speech: {:.1} dB", db(rms(&d[..N - 8192]) / rms(&clean)));
        assert!(rms(&d[..N - 8192]) < 0.01 * rms(&clean));
        // less of it is less
        let some = run(&dirty, "de_plosive", &[("amount", 6.0), ("sensitivity", 70.0)], &[]);
        assert!(of(&some) > 1.5 * of(&y) && of(&some) < 0.75 * of(&dirty), "{} {} {}", of(&y), of(&some), of(&dirty));
    }
}
#[test]
fn breaths_go_and_words_stay() {
    let (words, clean) = speech(31, 130.0);
    let mut rng = Rng(8);
    let mut dirty = clean.clone();
    let mut breaths = vec![];
    for w in words.windows(2) {
        let (a, b) = (w[0].1 + 1200, w[1].0 - 600);
        if b < a + 8400 {
            continue;
        }
        // air: noise without lows, coming and going
        let (mut lp, mut hp) = (0.0f32, 0.0f32);
        for i in a..b {
            let t = (i - a) as f32 / (b - a) as f32;
            let x = rng.bipolar() * 0.03 * (PI as f32 * t).sin();
            hp += 0.12 * (x - hp);
            let y = x - hp;
            lp += 0.6 * (y - lp);
            dirty[i] += lp;
        }
        breaths.push((a, b));
    }
    assert!(breaths.len() > 3);
    let y = run(&dirty, "de_breath", &[("amount", 40.0)], &[]);
    let of = |x: &[f32]| breaths.iter().map(|s| rms(&diff(&x[s.0..s.1], &clean[s.0..s.1])).powi(2)).sum::<f64>().sqrt();
    let left = of(&y) / of(&dirty);
    println!("de_breath: {:.1} % left", 100.0 * left);
    assert!(left < 0.2, "{left:.3} of the breaths is left");
    for w in &words[1..] {
        if w.1 + 9600 < N {
            let (a, b) = (w.0 + 960, w.1 - 960);
            let d = rms(&diff(&y[a..b], &dirty[a..b])) / rms(&dirty[a..b]);
            assert!(d < 0.01, "{w:?}: {d}");
        }
    }
    // a word that is spoken softly, deep or high, and a hum between two words: they are no breaths
    let mut soft = clean.clone();
    let mut said = vec![];
    for (k, w) in words.windows(2).enumerate() {
        let (a, b) = (w[0].1 + 1200, w[1].0 - 600);
        if b < a + 8400 {
            continue;
        }
        let f = [110.0, 170.0, 240.0][k % 3];
        let (mut s, mut e2) = ([0.0f64; 2], 0.0f64);
        for i in a..b {
            let env = ((i - a) as f64 / 900.0).min((b - i) as f64 / 900.0).min(1.0);
            let p = ((i - a) as f64 * f / SR as f64).fract() < f / SR as f64;
            e2 = p as u8 as f64 - 0.9 * e2;
            let r = (-PI * 120.0 / SR as f64).exp();
            let z = p as u8 as f64 + 2.0 * r * (2.0 * PI * 1500.0 / SR as f64).cos() * s[0] - r * r * s[1];
            s = [z, s[0]];
            soft[i] += (z * 0.012 * env) as f32;
        }
        said.push((a, b));
    }
    assert!(said.len() > 3);
    let y = run(&soft, "de_breath", &[("amount", 40.0)], &[]);
    for w in &said {
        let d = rms(&diff(&y[w.0..w.1], &soft[w.0..w.1])) / rms(&soft[w.0..w.1]);
        assert!(d < 0.1, "a soft word at {w:?}: {d}");
    }
    let y = run(&dirty, "de_breath", &[("amount", 40.0)], &[]);
    let some = run(&dirty, "de_breath", &[("amount", 6.0)], &[]);
    assert!(of(&some) > 1.8 * of(&y) && of(&some) < 0.75 * of(&dirty));
    assert!(rms(&diff(&run(&dirty, "de_breath", &[("amount", 0.0)], &[]), &dirty)[..N - 9600]) < 1e-6);
}
/// "listen to removed", of every one of them: what is heard and what is left are together what there was.
#[test]
fn what_is_taken_away_can_be_heard() {
    let (words, clean) = speech(41, 120.0);
    let mut dirty: Vec<f32> = clean.iter().map(|v| v.clamp(-0.3, 0.3)).collect();
    let mut rng = Rng(2);
    for w in &words {
        dirty[w.0 + 3000] += 0.7;
        for i in 0..4000 {
            let t = i as f64 / SR as f64;
            dirty[w.0 + i - 400] += (0.5 * (-t / 0.03).exp() * (2.0 * PI * 45.0 * t).sin()) as f32;
        }
        for i in w.1 + 600..(w.1 + 6000).min(N) {
            dirty[i] += 0.01 * rng.bipolar();
        }
    }
    let tail = convolve(&dirty, &room(0.5, 0.4));
    dirty.iter_mut().zip(&tail).for_each(|(a, b)| *a += b);
    for (kind, set) in [("de_reverb", vec![("amount", 90.0f32)]), ("de_click", vec![("sensitivity", 80.0)]), ("de_clip", vec![("threshold", -11.0)]), ("de_plosive", vec![("sensitivity", 80.0)]), ("de_breath", vec![("amount", 30.0)]), ("noise_reduction", vec![("reduction", 20.0)])] {
        // (air without lows where a breath is meant, and no room around it)
        let dirty = if kind == "de_breath" {
            let mut x = clean.clone();
            for w in words.windows(2) {
                let mut hp = 0.0f32;
                for v in x[w[0].1 + 600..w[1].0 - 600].iter_mut() {
                    let n = rng.bipolar() * 0.01;
                    hp += 0.12 * (n - hp);
                    *v += n - hp;
                }
            }
            x
        } else {
            dirty.clone()
        };
        let kept = run(&dirty, kind, &set, &[]);
        let mut with = set.clone();
        with.push(("listen", 1.0));
        let gone = run(&dirty, kind, &with, &[]);
        let end = N - 16384;
        let sum: Vec<f32> = kept[..end].iter().zip(&gone).map(|(a, b)| a + b).collect();
        assert!(rms(&diff(&sum, &dirty[..end])) < 1e-5 * rms(&dirty), "{kind}: {}", rms(&diff(&sum, &dirty[..end])));
        assert!(rms(&gone[..end]) > 1e-4, "{kind} takes nothing away");
        assert!(rms(&gone[..end]) < 0.9 * rms(&dirty[..end]), "{kind}");
    }
    // de-click has an amount as the others have
    let all = run(&dirty, "de_click", &[("sensitivity", 80.0)], &[]);
    let half = run(&dirty, "de_click", &[("sensitivity", 80.0), ("amount", 50.0)], &[]);
    assert!(all.iter().zip(&dirty).zip(&half).take(N - 16384).all(|((a, d), h)| (h - 0.5 * (a + d)).abs() < 1e-5));
    assert!(all != dirty);
}

// ------------------------------------------------------------------ dynamics
fn impulse() -> Vec<f32> {
    let mut x = vec![0.0f32; 65536];
    x[4800] = 0.25;
    x
}
/// Size of every bin, dB.
fn spectrum(x: &[f32]) -> Vec<f64> {
    let n = x.len();
    let mut f = RealFft::<f32>::new(n);
    let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
    f.forward(x, &mut re, &mut im);
    re.iter().zip(&im).map(|(a, b)| 10.0 * ((*a as f64).powi(2) + (*b as f64).powi(2)).max(1e-20).log10()).collect()
}
/// "crossover sum flat ±0.2 dB", wherever the crossovers stand.
#[test]
fn the_bands_add_up_to_the_sound() {
    let x = impulse();
    let flat = spectrum(&x)[10];
    for f in [[120.0f32, 800.0, 5000.0], [40.0, 60.0, 90.0], [200.0, 250.0, 320.0], [1000.0, 4000.0, 12000.0], [20.0, 20.0, 20.0], [15000.0, 9000.0, 20000.0]] {
        let mut set = vec![("freq1", f[0]), ("freq2", f[1]), ("freq3", f[2])];
        let on = ["band1_threshold", "band2_threshold", "band3_threshold", "band4_threshold"];
        set.extend(on.map(|k| (k, 0.0)));
        let y = run(&x, "multiband", &set, &[]);
        let s = spectrum(&y);
        for (k, v) in s.iter().enumerate().skip(20).take(21800 * 65536 / 48000 - 20) {
            assert!((v - flat).abs() < 0.2, "{f:?} at {:.0} Hz: {:.3} dB", k as f64 * 48000.0 / 65536.0, v - flat);
        }
    }
}
/// Every band turns down what is in it, by what its threshold and ratio say, and no other; alone it is heard alone.
#[test]
fn every_band_is_a_compressor_of_its_own() {
    let tones = [30.0, 310.0, 2000.0, 12000.0];
    let n = 96000;
    let mix: Vec<f32> = (0..n).map(|i| tones.iter().map(|f| (2.0 * PI * f * i as f64 / 48000.0).sin() * 0.1).sum::<f64>() as f32).collect();
    let level = |x: &[f32], f: f64| {
        let w = &x[48000..];
        let (mut a, mut b) = (0.0, 0.0);
        for (i, v) in w.iter().enumerate() {
            let t = 2.0 * PI * f * i as f64 / 48000.0;
            a += *v as f64 * t.cos();
            b += *v as f64 * t.sin();
        }
        db(2.0 * a.hypot(b) / w.len() as f64)
    };
    let none: Vec<(&str, f32)> = vec![("band1_threshold", 0.0), ("band2_threshold", 0.0), ("band3_threshold", 0.0), ("band4_threshold", 0.0)];
    let plain = run(&mix, "multiband", &none, &[]);
    let keys = ["band1", "band2", "band3", "band4"];
    for k in 0..4 {
        // -20 dB in the band, threshold -32, 4 to 1: nine decibels less
        let set: Vec<(String, f32)> = none.iter().map(|x| (x.0.to_string(), x.1)).filter(|x| !x.0.starts_with(keys[k])).chain([(format!("{}_threshold", keys[k]), -32.0), (format!("{}_ratio", keys[k]), 4.0), ("knee".into(), 0.0)]).collect();
        let set: Vec<(&str, f32)> = set.iter().map(|x| (x.0.as_str(), x.1)).collect();
        let y = run(&mix, "multiband", &set, &[]);
        for (j, f) in tones.iter().enumerate() {
            let d = level(&y, *f) - level(&plain, *f);
            // what every band has of this tone (fourth order, as they add up), and what the compressor leaves of the one that it turns down
            let low = |c: f64| 1.0 / (1.0 + ((PI * f / 48000.0).tan() / (PI * c / 48000.0).tan()).powi(4));
            let (a, b, e) = (low(120.0), low(800.0), low(5000.0));
            let m = [b * a, b * (1.0 - a), (1.0 - b) * e, (1.0 - b) * (1.0 - e)];
            let over = (db(0.1 * m[k]) + 32.0).max(0.0);
            let want = db((0..4).map(|i| if i == k { m[i] * 10f64.powf(-0.75 * over / 20.0) } else { m[i] }).sum());
            assert!((d - want).abs() < 0.4, "band {} tone {f}: {d:.2} of {want:.2}", k + 1);
            if j == k {
                assert!(d < -7.0, "band {} tone {f}: {d:.2}", k + 1);
            }
        }
        // its gain, and switched off
        let g = format!("{}_gain", keys[k]);
        let mut louder = none.clone();
        louder.push((&g, 5.0));
        let y = run(&mix, "multiband", &louder, &[]);
        let d = level(&y, tones[k]) - level(&plain, tones[k]);
        assert!(d > 4.5 && d < 5.05, "gain of band {}: {d:.2}", k + 1);
        let mut off: Vec<(&str, f32)> = set.clone();
        let o = format!("{}_on", keys[k]);
        off.push((&o, 0.0));
        let y = run(&mix, "multiband", &off, &[]);
        assert!((level(&y, tones[k]) - level(&plain, tones[k])).abs() < 0.05);
        // alone
        let y = run(&mix, "multiband", &none, &[("listen", ["low", "low_mid", "high_mid", "high"][k])]);
        for (j, f) in tones.iter().enumerate() {
            let d = level(&y, *f) - level(&plain, *f);
            assert!(if j == k { d.abs() < 1.0 } else { d < -15.0 }, "alone {}: {f} {d:.1}", k + 1);
        }
    }
    // half of it mixed with the sound itself, in phase
    let set = [("band3_threshold", -32.0), ("band3_ratio", 20.0), ("knee", 0.0), ("mix", 50.0), ("band1_threshold", 0.0), ("band2_threshold", 0.0), ("band4_threshold", 0.0)];
    let y = run(&mix, "multiband", &set, &[]);
    let d = level(&y, 2000.0) - level(&plain, 2000.0);
    let gr = 10f64.powf(-12.0 * (1.0 - 1.0 / 20.0) / 20.0);
    assert!((d - db(0.5 + 0.5 * gr)).abs() < 0.5, "{d}");
}
#[test]
fn a_soft_clip_has_a_ceiling_and_leaves_the_rest() {
    let n = 48000;
    let tone = |a: f64| -> Vec<f32> { (0..n).map(|i| ((2.0 * PI * 997.0 * i as f64 / 48000.0).sin() * a) as f32).collect() };
    for (ceiling, soft) in [(-1.0f32, 6.0f32), (-6.0, 3.0), (-12.0, 12.0)] {
        let top = 10f64.powf(ceiling as f64 / 20.0);
        let knee = top * 10f64.powf(-soft as f64 / 20.0);
        // below the knee it is itself
        let quiet = tone(0.9 * knee);
        let y = run(&quiet, "soft_clip", &[("ceiling", ceiling), ("softness", soft)], &[]);
        assert!(db(rms(&diff(&y, &quiet)[4800..43000]) / rms(&quiet)) < -60.0, "{ceiling} {soft}");
        // far above it never passes the ceiling (a little for what the filters ring)
        let y = run(&tone(0.9), "soft_clip", &[("ceiling", ceiling), ("softness", soft), ("drive", 18.0)], &[]);
        let peak = y[4800..].iter().fold(0.0f64, |m, v| m.max(v.abs() as f64));
        assert!(peak < top * 1.05 && peak > top * 0.9, "{peak} of {top}");
        // and it is bent, not cut: a softer knee has less far overtones than a hard one at the same level
        let far = |x: &[f32]| {
            let s = spectrum(&x[8192..8192 + 32768].iter().enumerate().map(|(i, v)| v * hann(i, 32768) as f32).collect::<Vec<_>>());
            (6..11).map(|k| 2 * k + 1).map(|k| s[(997.0 * k as f64 * 32768.0 / 48000.0).round() as usize]).fold(f64::MIN, f64::max)
        };
        let hard = run(&tone(0.9), "soft_clip", &[("ceiling", ceiling), ("softness", 0.1)], &[]);
        let gentle = run(&tone(0.9), "soft_clip", &[("ceiling", ceiling), ("softness", 12.0)], &[]);
        assert!(far(&gentle) < far(&hard) - 3.0, "{} {}", far(&gentle), far(&hard));
    }
}
/// Telephone, radio, the next room, television, megaphone: what they let through, and what not.
#[test]
fn sounds_come_through_something() {
    let x = impulse();
    let flat = spectrum(&x)[10];
    let at = |s: &[f64], hz: f64| s[(hz * 65536.0 / 48000.0) as usize] - flat;
    let of = |name: &str| spectrum(&run(&x, "heard_through", &[("grit", 0.0)], &[("through", name)]));
    let t = of("telephone");
    // G.712: 300 to 3400 Hz
    assert!(at(&t, 100.0) < -40.0 && at(&t, 8000.0) < -35.0 && (-4.0..5.0).contains(&at(&t, 320.0)) && (-4.0..5.0).contains(&at(&t, 3300.0)) && at(&t, 1000.0).abs() < 4.0, "{} {} {} {}", at(&t, 100.0), at(&t, 320.0), at(&t, 3300.0), at(&t, 8000.0));
    let r = of("radio");
    assert!(at(&r, 60.0) < -20.0 && at(&r, 12000.0) < -12.0 && at(&r, 1200.0) > 3.0);
    let n = of("next_room");
    assert!(at(&n, 4000.0) < at(&n, 200.0) - 50.0 && at(&n, 1500.0) < at(&n, 200.0) - 25.0);
    let v = of("television");
    assert!(at(&v, 60.0) < -14.0 && at(&v, 16000.0) < -8.0 && at(&v, 1000.0).abs() < 4.0);
    let m = of("megaphone");
    assert!(at(&m, 150.0) < -30.0 && at(&m, 10000.0) < -20.0 && at(&m, 1500.0) > 6.0);
    // at its time, whatever is cut off of it
    for name in ["telephone", "radio", "next_room", "television", "megaphone"] {
        let y = run(&x, "heard_through", &[("grit", 0.0)], &[("through", name)]);
        let at = (0..y.len()).max_by(|a, b| y[*a].abs().total_cmp(&y[*b].abs())).unwrap() as i64;
        assert!((at - 4800).abs() < 60, "{name}: {at}");
    }
    // grit adds overtones, and none of it none; a voice at -18 dBFS keeps about its level
    let tone: Vec<f32> = (0..48000).map(|i| ((2.0 * PI * 750.0 * i as f64 / 48000.0).sin() * 0.126) as f32).collect();
    let third = |g: f32| {
        let y = run(&tone, "heard_through", &[("grit", g)], &[("through", "telephone")]);
        let w = &y[12000..36000];
        let amp = |f: f64| w.iter().enumerate().map(|(i, v)| *v as f64 * (2.0 * PI * f * i as f64 / 48000.0).sin()).sum::<f64>().hypot(w.iter().enumerate().map(|(i, v)| *v as f64 * (2.0 * PI * f * i as f64 / 48000.0).cos()).sum::<f64>());
        (db(amp(2250.0) / amp(750.0)), db(rms(w) / rms(&tone)))
    };
    assert!(third(0.0).0 < -70.0 && third(100.0).0 > -30.0, "{:?} {:?}", third(0.0), third(100.0));
    assert!(third(100.0).1.abs() < 4.0 && third(0.0).1.abs() < 4.0);
    // mixed in half, and turned off, it is the sound
    let y = run(&tone, "heard_through", &[("mix", 0.0)], &[]);
    assert!(rms(&diff(&y, &tone)[2000..40000]) < 1e-6);
}
/// What each costs (`tools/perf/quiet`, `cargo test --release -p pn-audio --test restore -- --ignored --nocapture`). Eight seconds in stretches of 4096 frames, played
/// again and again: of every stretch the quickest time counts, so that what else the machine does is not measured. `noise_reduction`, which was there, stands beside.
#[test]
#[ignore = "a timing, in release"]
fn what_they_cost() {
    let (_, x) = speech(1, 120.0);
    // microseconds for 512 frames of both channels, at most
    let mut over = vec![];
    for (kind, most) in [("noise_reduction", 90.0), ("de_reverb", 90.0), ("de_clip", 400.0), ("de_plosive", 90.0), ("de_breath", 18.0), ("multiband", 75.0), ("soft_clip", 80.0), ("heard_through", 110.0), ("match_eq", 45.0), ("room_tone", 8.0), ("sample_repair", 6.0)] {
        let dirty: Vec<f32> = x.iter().map(|v| v.clamp(-0.2, 0.2)).collect();
        let time = |with: bool, best: &mut [f64]| {
            let mut r = Rig::new(1);
            let m = r.media(1, dirty.clone());
            r.clip(0, m, 0.0, 8.0, 0.0);
            if with {
                let mut e = Effect::new(500, kind);
                if kind == "match_eq" {
                    // every band of it
                    let c: Vec<f32> = (0..pn_audio::analysis::tone::THIRDS).map(|i| if i % 2 == 0 { 4.0 } else { -4.0 }).collect();
                    e.params.set_text("curve", &pn_audio::analysis::tone::curve_text(&c.try_into().unwrap()));
                }
                if kind == "room_tone" {
                    e.params.set_text("profile", &pn_audio::fx::NoiseProfile { db: std::array::from_fn(|_| -60.0) }.to_text());
                }
                if kind == "sample_repair" {
                    // ten thousand places
                    let v: Vec<_> = (0..10_000).map(|i| pn_model::samples::SampleEdit { start: i * 37, channel: 0, values: vec![0.1; 8] }).collect();
                    e.params.set_text("edits", &pn_model::samples::to_text(None, &v));
                }
                if kind == "de_clip" {
                    e.params.set_f(schemas::audio_fx(kind).unwrap(), "threshold", -14.1).unwrap();
                }
                r.track_mut(0).afx.push(e);
            }
            let (p, s) = r.snap();
            let mut out = vec![0.0; 1024];
            let mut m = Mixer::new(SR);
            let o = RenderOpts { meters: false, ..Default::default() };
            for (w, b) in best.iter_mut().enumerate() {
                let t = std::time::Instant::now();
                for k in 0..8 {
                    m.render(&p, &s, (w as i64 * 8 + k) * 512, &mut out, &r.assets, &o);
                }
                *b = b.min(t.elapsed().as_secs_f64() * 1e6 / 8.0);
            }
        };
        let (mut a, mut b) = ([f64::MAX; 80], [f64::MAX; 80]);
        for _ in 0..12 {
            time(true, &mut a);
            time(false, &mut b);
        }
        let mean = |v: &[f64]| v[2..].iter().sum::<f64>() / (v.len() - 2) as f64;
        let best = mean(&a) - mean(&b);
        println!("{kind}: {best:.1} µs for 512 frames, budget {most}");
        if best > most {
            over.push(format!("{kind}: {best:.1} µs, budget {most}"));
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}
