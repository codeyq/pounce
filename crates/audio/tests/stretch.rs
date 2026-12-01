//! Pitch-preserving stretch and pitch shift, measured through the mixer.
mod common;
use common::*;
use pn_audio::dsp::fft::RealFft;
use pn_audio::dsp::math::{Rng, hann};
use pn_base::Time;
use std::f64::consts::PI;

const SPEEDS: [f64; 8] = [0.25, 0.5, 0.8, 0.96, 1.04, 1.25, 2.0, 4.0];

fn stretch_rig(x: Vec<f32>, channels: u32, speed: f64, secs: f64) -> Rig {
    let mut r = Rig::new(1);
    let m = r.media(channels, x);
    let c = r.clip(0, m, 0.0, secs, 0.0);
    r.edit(c, |c| c.speed = speed);
    r
}
/// A voice-like source: glottal pulses with gliding pitch through formants, with pauses and noisy consonants.
fn voice(frames: usize) -> Vec<f32> {
    let mut ph = 0.0f64;
    let mut z = [[0.0f64; 2]; 4];
    let mut rng = Rng(4);
    (0..frames)
        .map(|i| {
            let t = i as f64 / 48000.0;
            let syl = (t * 3.3).fract();
            let voiced = syl > 0.25 && syl < 0.85 && (t * 0.45).fract() < 0.8;
            let f = 125.0 * (1.0 + 0.2 * (2.0 * PI * 0.6 * t).sin());
            ph += f / 48000.0;
            let pulse = if ph >= 1.0 {
                ph -= 1.0;
                1.0
            } else {
                0.0
            };
            let ex = if voiced { pulse } else { 0.0 };
            let mut o = 0.0;
            for (k, (fc, bw)) in [(650.0, 80.0), (1200.0, 100.0), (2500.0, 140.0), (3500.0, 200.0)].iter().enumerate() {
                let r = (-PI * bw / 48000.0f64).exp();
                let y = ex + 2.0 * r * (2.0 * PI * fc / 48000.0).cos() * z[k][0] - r * r * z[k][1];
                z[k][1] = z[k][0];
                z[k][0] = y;
                o += y * [1.0, 0.6, 0.35, 0.2][k];
            }
            let hiss = if syl < 0.12 && (t * 0.45).fract() < 0.8 { rng.gauss() as f64 * 0.05 } else { 0.0 };
            (o * 0.2 + hiss) as f32
        })
        .collect()
}
fn mel(x: &[f32], c: i64) -> Vec<f64> {
    let n = 2048;
    let mut f = RealFft::<f32>::new(n);
    let seg: Vec<f32> =
        (0..n as i64).map(|i| x.get((c - n as i64 / 2 + i).max(0) as usize).copied().unwrap_or(0.0) * hann(i as usize, n) as f32).collect();
    let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
    f.forward(&seg, &mut re, &mut im);
    let mel = |hz: f64| 1127.0 * (1.0 + hz / 700.0).ln();
    let mut b = vec![1e-4; 40];
    for k in 1..n / 2 {
        let m = mel(k as f64 * 48000.0 / n as f64) / mel(16000.0) * 40.0;
        if m < 40.0 {
            b[m as usize] += (re[k] as f64).powi(2) + (im[k] as f64).powi(2);
        }
    }
    b.iter().map(|e| 10.0 * e.log10()).collect()
}
fn mel_distance(src: &[f32], y: &[f32], speed: f64) -> f64 {
    let (mut d, mut n) = (0.0, 0.0);
    for t in (9600..y.len() as i64 - 9600).step_by(1200) {
        let a = mel(src, (t as f64 * speed) as i64);
        d += (-4..=4).map(|k| mel(y, t + k * 240).iter().zip(&a).map(|(p, q)| (p - q).abs()).sum::<f64>() / 40.0).fold(f64::MAX, f64::min);
        n += 1.0;
    }
    d / n
}

#[test]
fn tones_keep_pitch_level_and_purity() {
    for v in SPEEDS {
        let x: Vec<f32> = (0..48000 * 14).map(|i| ((2.0 * PI * 440.3 * i as f64 / 48000.0).sin() * 0.5) as f32).collect();
        let y = left(&stretch_rig(x, 1, v, 3.0).render(0, 144000));
        let mid = &y[24000..24000 + 65536];
        let (f, a) = dominant(mid);
        assert!((f - 440.3).abs() < 0.2, "{v}: {f} Hz");
        assert!(db(a / 0.5).abs() < 0.25, "{v}: level {a}");
        // residual after removing the best sine, per 4096 window
        let mut worst = 1e9f64;
        for c in mid.as_chunks::<4096>().0 {
            let (mut cc, mut ss) = (0.0, 0.0);
            for (i, s) in c.iter().enumerate() {
                let p = 2.0 * PI * 440.3 * i as f64 / 48000.0;
                let w = hann(i, 4096);
                cc += *s as f64 * w * p.cos();
                ss += *s as f64 * w * p.sin();
            }
            let (cc, ss) = (cc * 4.0 / 4096.0, ss * 4.0 / 4096.0);
            let (mut e, mut r) = (0.0, 0.0);
            for (i, s) in c.iter().enumerate() {
                let p = 2.0 * PI * 440.3 * i as f64 / 48000.0;
                let w = hann(i, 4096);
                e += (*s as f64 * w).powi(2);
                r += ((*s as f64 - cc * p.cos() - ss * p.sin()) * w).powi(2);
            }
            worst = worst.min(10.0 * (e / r).log10());
        }
        assert!(worst > 32.0, "{v}: SNR {worst:.1} dB");
    }
}

#[test]
fn onsets_stay_on_time_without_pre_echo() {
    for v in SPEEDS {
        let n = 48000 * 14;
        let mut x: Vec<f32> = (0..n).map(|i| ((2.0 * PI * 330.0 * i as f64 / 48000.0).sin() * 0.02) as f32).collect();
        let mut r = Rng(3);
        let on: Vec<usize> = (1..26).map(|k| k * 24000 + (k * 311) % 700).collect();
        for p in &on {
            for i in 0..2400 {
                x[p + i] += r.gauss() * 0.3 * (-(i as f32) / 300.0).exp();
            }
        }
        let y = left(&stretch_rig(x, 1, v, 3.2).render(0, 153600));
        let mut seen = 0;
        for p in on {
            let t = (p as f64 / v) as usize;
            if t < 4000 || t + 6000 > y.len() {
                continue;
            }
            seen += 1;
            let e = |j: usize| rms(&y[j..j + 48]);
            let best = (t - 1200..t + 1200)
                .step_by(8)
                .max_by(|a, b| (e(*a) / (e(*a - 48) + 0.02)).total_cmp(&(e(*b) / (e(*b - 48) + 0.02))))
                .unwrap();
            assert!((best as i64 - t as i64).abs() < 200, "{v}: onset off by {} samples", best as i64 - t as i64);
            let hp = |a: usize, b: usize| {
                let d: Vec<f32> = y[a..b].windows(2).map(|w| w[1] - w[0]).collect();
                rms(&d)
            };
            let pre = db(hp(t - 1000, t - 100) / hp(t, t + 480));
            assert!(pre < -30.0, "{v}: pre-echo {pre:.1} dB");
        }
        assert!(seen >= 1, "{v}");
    }
}

#[test]
fn length_is_exact_for_long_clips() {
    // silence except for a click just before the end: no drift may build up over a minute
    for v in [0.5, 0.973, 1.1, 1.5] {
        let out = 60.0;
        let n = (out * v * 48000.0) as usize + 48000;
        let mut x = vec![0.0f32; n];
        let mut r = Rng(9);
        for (k, s) in x.iter_mut().enumerate() {
            *s = r.gauss() * 0.003 + ((2.0 * PI * 200.0 * k as f64 / 48000.0).sin() * 0.05) as f32;
        }
        let at = ((out - 0.5) * v * 48000.0) as usize;
        for i in 0..1000 {
            x[at + i] += r.gauss() * 0.5 * (-(i as f32) / 200.0).exp();
        }
        let rig = stretch_rig(x, 1, v, out);
        let start = 48000 * 59;
        let y = left(&rig.render(start, 48000));
        let pk = y.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0 as i64 + start;
        let want = (at as f64 / v) as i64;
        assert!((pk - want).abs() < 700, "{v}: click at {pk}, expected {want}");
    }
}

#[test]
fn voice_keeps_its_spectrum_and_shape() {
    let src = voice(48000 * 24);
    for (v, lim) in [(0.5, 1.3), (0.8, 1.0), (0.96, 0.9), (1.04, 0.9), (1.25, 2.1), (1.5, 2.8), (2.0, 4.0)] {
        let y = left(&stretch_rig(src.clone(), 1, v, 8.0).render(0, 48000 * 8));
        let d = mel_distance(&src, &y, v);
        assert!(d < lim, "{v}: log-mel distance {d:.2} dB");
        assert!(db(rms(&y) / rms(&src[..(48000.0 * 8.0 * v) as usize])).abs() < 1.0);
    }
    let m = left(&music(5, 48000 * 24));
    for (v, lim) in [(0.5, 2.0), (0.8, 1.2), (1.25, 1.5), (2.0, 2.5)] {
        let y = left(&stretch_rig(m.clone(), 1, v, 6.0).render(0, 48000 * 6));
        let d = mel_distance(&m, &y, v);
        assert!(d < lim, "music {v}: log-mel distance {d:.2} dB");
    }
}

#[test]
fn seeking_and_block_sizes_give_the_same_stretch() {
    let src = voice(48000 * 24);
    let mus = music(5, 48000 * 24);
    for (x, ch) in [(src, 1u32), (mus, 2)] {
        for v in [0.7, 1.3] {
            let r = stretch_rig(x.clone(), ch, v, 12.0);
            let full = r.render(0, 48000 * 10);
            let blk = r.render_blocks(0, 48000 * 3, &[512, 77, 4096]);
            assert_eq!(max_diff(&full[..48000 * 6], &blk), 0.0);
            for at in [10000usize, 96123, 300000] {
                let y = r.render_opts(at as i64, 24000, &pn_audio::RenderOpts::default());
                let d = null_db(&full[at * 2..(at + 24000) * 2], &y);
                assert!(d < -100.0, "{ch} ch, {v}, seek {at}: {d:.1} dB");
            }
        }
    }
}

#[test]
fn blade_cuts_in_stretched_clips_are_inaudible() {
    let mus = music(5, 48000 * 24);
    for speed in [0.75, 1.21] {
        let whole = stretch_rig(mus.clone(), 2, speed, 6.0);
        let a = whole.render(0, 48000 * 6);
        let mut r = Rig::new(1);
        let m = r.media(2, mus.clone());
        let c = r.clip(0, m, 0.0, 2.4, 0.0);
        r.edit(c, |c| c.speed = speed);
        let d = r.clip(0, m, 2.4, 3.6, 2.4 * speed);
        r.edit(d, |c| {
            c.speed = speed;
            c.key_origin = Time::from_secs(2.4);
        });
        let b = r.render(0, 48000 * 6);
        assert!(max_diff(&a, &b) < 1e-6, "{speed}: {}", max_diff(&a, &b));
    }
}

#[test]
fn pitch_shift_is_in_tune_and_keeps_time() {
    for st in [-12.0f32, -7.0, -0.5, 0.5, 4.0, 12.0] {
        let x: Vec<f32> = (0..48000 * 6).map(|i| ((2.0 * PI * 500.0 * i as f64 / 48000.0).sin() * 0.4) as f32).collect();
        let mut r = Rig::new(1);
        let m = r.mono(x);
        let c = r.clip(0, m, 0.0, 4.0, 0.0);
        r.clip_audio(c, &[("pitch", st)]);
        let y = left(&r.render(0, 48000 * 4));
        let (f, a) = dominant(&y[48000..48000 + 65536]);
        let cents = 1200.0 * (f / (500.0 * 2f64.powf(st as f64 / 12.0))).log2();
        assert!(cents.abs() < 1.0, "{st}: {cents} cents");
        assert!(db(a / 0.4).abs() < 0.3, "{st}: {a}");
    }
}

#[test]
fn stereo_image_is_preserved() {
    // hard-left tone, hard-right tone, and an anti-phase one
    let n = 48000 * 8;
    let mut x = vec![0.0f32; n * 2];
    for i in 0..n {
        let t = i as f64 / 48000.0;
        let (a, b, c) = ((2.0 * PI * 300.0 * t).sin() * 0.2, (2.0 * PI * 720.0 * t).sin() * 0.2, (2.0 * PI * 1500.0 * t).sin() * 0.1);
        x[2 * i] = (a + c) as f32;
        x[2 * i + 1] = (b - c) as f32;
    }
    for v in [0.6, 1.7] {
        let y = stretch_rig(x.clone(), 2, v, 3.0).render(0, 144000);
        let (l, r) = (left(&y), right(&y));
        let amp = |s: &[f32], f: f64| {
            let s = &s[48000..96000];
            let (mut c, mut q) = (0.0, 0.0);
            for (i, v) in s.iter().enumerate() {
                let p = 2.0 * PI * f * i as f64 / 48000.0;
                let w = hann(i, s.len());
                c += *v as f64 * w * p.cos();
                q += *v as f64 * w * p.sin();
            }
            (c * 4.0 / s.len() as f64, q * 4.0 / s.len() as f64)
        };
        let m = |c: (f64, f64)| c.0.hypot(c.1);
        assert!(db(m(amp(&r, 300.0)) / m(amp(&l, 300.0))) < -50.0 && db(m(amp(&l, 720.0)) / m(amp(&r, 720.0))) < -50.0, "{v}: crosstalk");
        let (p, q) = (amp(&l, 1500.0), amp(&r, 1500.0));
        assert!((p.0 + q.0).hypot(p.1 + q.1) < 0.02 * m(p), "{v}: anti-phase stays anti-phase");
    }
}
