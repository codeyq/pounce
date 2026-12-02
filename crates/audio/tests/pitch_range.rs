//! aud-timestretch: pitch over the whole of ±24 semitones, as a clip's own pitch and as the effect, alone and together with every speed from a
//! quarter to four times: in tune within 5 cents, as loud, on time, with its transients where they were; formants stay where they are when that is
//! asked for. Frequencies and places are worked out here.
mod common;
use common::*;
use pn_audio::dsp::fft::RealFft;
use pn_audio::dsp::math::{Rng, hann};
use pn_model::*;
use std::f64::consts::PI;

#[derive(Copy, Clone, Debug, PartialEq)]
enum By {
    /// The clip's own pitch.
    Clip,
    /// The effect, with and without keeping formants.
    Fx(bool),
}
fn rig(x: Vec<f32>, speed: f64, st: f32, by: By, secs: f64) -> Rig {
    let mut r = Rig::new(1);
    let m = r.mono(x);
    let c = r.clip(0, m, 0.0, secs, 0.0);
    r.edit(c, |c| c.speed = speed);
    match by {
        By::Clip => r.clip_audio(c, &[("pitch", st)]),
        By::Fx(formant) => {
            let mut e = Effect::new(500, "pitch_shift");
            let s = schemas::audio_fx("pitch_shift").unwrap();
            e.params.set_f(s, "semitones", st).unwrap();
            e.params.set_f(s, "formant", formant as i32 as f32).unwrap();
            r.edit(c, |c| c.afx.push(e));
        }
    }
    r
}
fn tone(f: f64, secs: usize) -> Vec<f32> {
    (0..48000 * secs).map(|i| ((2.0 * PI * f * i as f64 / 48000.0).sin() * 0.4) as f32).collect()
}
fn ratio(st: f32) -> f64 {
    2f64.powf(st as f64 / 12.0)
}
#[track_caller]
fn in_tune(y: &[f32], want: f64, cents: f64, level: f64, what: &str) {
    let (f, a) = dominant(&y[y.len() - 65536..]);
    let off = 1200.0 * (f / want).log2();
    assert!(off.abs() <= cents, "{what}: {f:.2} Hz, {off:.2} cents beside {want:.2}");
    assert!(db(a / 0.4).abs() < level, "{what}: level {:.2} dB", db(a / 0.4));
}
/// Every semitone, and places between them: the tone is where 2^(n/12) puts it, and as loud.
#[test]
fn every_pitch_is_in_tune() {
    let all: Vec<f32> = (-24..=24).map(|n| n as f32).chain([-23.95, -11.37, -0.25, 0.1, 6.66, 23.95]).filter(|s| *s != 0.0).collect();
    for by in [By::Clip, By::Fx(false)] {
        for st in &all {
            let y = left(&rig(tone(1000.0, 5), 1.0, *st, by, 3.0).render(0, 48000 * 3));
            in_tune(&y, 1000.0 * ratio(*st), 2.0, 0.6, &format!("{by:?} {st} st"));
        }
    }
    // low and high tones at both ends, as far as they are heard
    for (st, f) in [(-24.0, 440.0), (-24.0, 12000.0), (24.0, 80.0), (24.0, 2900.0)] {
        for by in [By::Clip, By::Fx(false)] {
            let y = left(&rig(tone(f, 5), 1.0, st, by, 3.0).render(0, 48000 * 3));
            in_tune(&y, f * ratio(st), 5.0, 1.0, &format!("{by:?} {f} Hz {st} st"));
        }
    }
}
/// Speed and pitch have nothing to do with each other: at any speed the tone is where the pitch puts it, at any pitch what happens at t is heard at
/// t / speed.
#[test]
fn speed_and_pitch_are_independent() {
    for v in [0.25, 0.5, 0.8, 1.3, 2.0, 4.0] {
        for st in [-24.0f32, -7.0, 7.0, 24.0] {
            for by in [By::Clip, By::Fx(false)] {
                let y = left(&rig(tone(700.0, 14), v, st, by, 3.0).render(0, 48000 * 3));
                in_tune(&y, 700.0 * ratio(st), 5.0, 1.0, &format!("{by:?} {st} st at {v}x"));
            }
        }
        // without keeping the pitch the speed moves it, and the clip's own pitch goes on top
        let mut r = rig(tone(700.0, 14), v, 5.0, By::Clip, 3.0);
        let c = r.seq_mut().audio[0].clips[0].id;
        r.edit(c, |c| c.preserve_pitch = false);
        let y = left(&r.render(0, 48000 * 3));
        in_tune(&y, 700.0 * v * ratio(5.0), 5.0, 1.0, &format!("not preserved at {v}x"));
    }
}
/// Bursts of noise on a quiet tone: the beginning of each is heard within 3 ms of its place, next to nothing of it before, and it is over in the time
/// that its own pitch gives it (it is so much longer or shorter as its pitch is lower or higher) and 6 ms. The effect, which hears the sound as it comes,
/// smears more (8 ms longer, and a fiftieth of it lies before) and is held to that within an octave.
#[test]
fn transients_stay_where_they_are() {
    let n = 48000 * 14;
    let mut x: Vec<f32> = (0..n).map(|i| ((2.0 * PI * 330.0 * i as f64 / 48000.0).sin() * 0.02) as f32).collect();
    let mut g = Rng(3);
    let on: Vec<usize> = (1..26).map(|k| k * 24000 + (k * 311) % 700).collect();
    for p in &on {
        for i in 0..2400 {
            x[p + i] += g.gauss() * 0.3 * (-(i as f32) / 300.0).exp();
        }
    }
    for by in [By::Clip, By::Fx(false)] {
        for st in [-24.0f32, -12.0, -5.0, 5.0, 12.0, 24.0] {
            if by != By::Clip && st.abs() > 12.0 {
                continue;
            }
            for v in [0.5, 1.0, 2.0] {
                let y = left(&rig(x.clone(), v, st, by, 3.2).render(0, 153600));
                let mut seen = 0;
                for p in &on {
                    let t = (*p as f64 / v) as usize;
                    if t < 4000 || t + 6000 > y.len() {
                        continue;
                    }
                    seen += 1;
                    let what = format!("{by:?} {st} st at {v}x");
                    let (off, before, own, more) = if by == By::Clip { (144, -20.0, 9.4 / ratio(st), 6.0) } else { (144, -17.0, 9.4, 8.0) };
                    let e = |j: usize| rms(&y[j..j + 48]);
                    let best = (t - 1200..t + 1200).step_by(8).max_by(|a, b| (e(*a) / (e(*a - 48) + 0.02)).total_cmp(&(e(*b) / (e(*b - 48) + 0.02)))).unwrap();
                    assert!((best as i64 - t as i64).abs() <= off, "{what}: the onset is {} samples off", best as i64 - t as i64);
                    // energy of the burst: before it, and how long it takes until all but a twentieth of it has gone
                    let hp = |a: usize, b: usize| y[a..b].windows(2).map(|w| ((w[1] - w[0]) as f64).powi(2)).sum::<f64>();
                    let (pre, all) = (hp(t - 1200, t - 240), hp(t - 240, t + 4800));
                    assert!(10.0 * (pre / all).log10() < before, "{what}: {:.1} dB before it", 10.0 * (pre / all).log10());
                    let end = (0..4800).step_by(48).find(|k| hp(t - 240, t + k) > 0.95 * all).unwrap() as f64 / 48.0;
                    // (nineteen parts of twenty of a burst are over in 9.4 ms of its own time)
                    assert!(end <= own + more, "{what}: it takes {end:.1} ms, and has {:.1}", own + more);
                }
                assert!(seen >= 3);
            }
        }
    }
}
/// The effect two octaves away smears a burst, but not to one side: the middle of its energy is where it was.
#[test]
fn the_effect_is_on_time_at_its_ends() {
    let n = 48000 * 6;
    let x: Vec<f32> = (0..n).map(|i| if (i / 24000) % 4 == 2 { ((2.0 * PI * 900.0 * i as f64 / 48000.0).sin() * 0.4) as f32 } else { 0.0 }).collect();
    for st in [-24.0f32, -18.0, 18.0, 24.0] {
        let y = left(&rig(x.clone(), 1.0, st, By::Fx(false), 5.0).render(0, 48000 * 5));
        for k in 0..2 {
            // a burst from 1.0 to 1.5 s, the next one two seconds later
            let (a, b) = (48000 * (2 * k) + 24000, 48000 * (2 * k) + 96000);
            let (e, m) = (a..b).fold((0.0, 0.0), |s, i| (s.0 + (y[i] as f64).powi(2), s.1 + (y[i] as f64).powi(2) * i as f64));
            let off = m / e - (48000.0 * (2 * k) as f64 + 60000.0);
            // (two octaves down its frames do not overlap any more)
            assert!(off.abs() < if st < -20.0 { 700.0 } else { 100.0 }, "{st}: its middle is {off:.0} samples off");
        }
    }
}
/// Speech, noise and music at the ends of everything, backwards, with the pitch on the move, at other rates: it goes on without a hole, about as loud
/// within a few decibels, nowhere out of bounds.
#[test]
fn nothing_breaks_at_the_ends() {
    // syllables of a buzz: what is spliced rather than transformed
    let mut ph = 0.0f64;
    let talk: Vec<f32> = (0..48000 * 14)
        .map(|i| {
            let t = i as f64 / 48000.0;
            ph += 110.0 * (1.0 + 0.15 * (2.0 * PI * 0.7 * t).sin()) / 48000.0;
            let on = (t * 3.0).fract() < 0.7;
            if on { ((ph.fract() - 0.5) * 0.4 + (ph * 2.0 * PI * 9.0).sin() * 0.1) as f32 } else { 0.0 }
        })
        .collect();
    let sources = [("talk", talk), ("noise", noise(5, 0.25, 48000 * 14)), ("music", left(&music(3, 48000 * 14)))];
    for (name, x) in &sources {
        let loud = rms(&x[..48000 * 3]);
        for by in [By::Clip, By::Fx(false), By::Fx(true)] {
            for v in [0.25, 1.0, 4.0] {
                for st in [-24.0f32, 24.0] {
                    for back in [false, true] {
                        let mut r = rig(x.clone(), v, st, by, 3.0);
                        let c = r.seq_mut().audio[0].clips[0].id;
                        if back {
                            r.edit(c, |c| c.reverse = true);
                        }
                        let y = left(&r.render(0, 48000 * 3));
                        let what = format!("{name} {by:?} {st} st at {v}x, backwards {back}");
                        assert!(y.iter().all(|s| s.is_finite()) && peak(&y) < 2.5, "{what}: {}", peak(&y));
                        // (two octaves up, what was above 5.5 kHz is gone: noise loses most of itself)
                        let d = db(rms(&y[9600..]) / loud);
                        assert!((-14.0..8.0).contains(&d), "{what}: {d:.1} dB");
                        assert!(y[9600..].chunks(24000).all(|c| rms(c) > loud * 0.05), "{what}: a hole");
                    }
                }
            }
        }
    }
    // the pitch moves from one end to the other, at every speed, and the speed with it
    for by in [By::Clip, By::Fx(true)] {
        for v in [0.25, 1.0, 4.0] {
            for rate in [44100, 48000, 96000] {
                // (twice as many samples: the same ones are read at every rate)
                let mut r = rig([&sources[2].1[..], &sources[2].1[..]].concat(), v, 0.0, by, 3.0);
                let c = r.seq_mut().audio[0].clips[0].id;
                let keys = |p: &mut ParamSet, s: &ParamSchema, id: &str| {
                    for (t, x) in [(0.0, -24.0f32), (1.0, 24.0), (1.1, -24.0), (2.0, 24.0), (3.0, 0.0)] {
                        p.set(s, id, [x, 0.0, 0.0, 0.0], Some(pn_base::Time::from_secs(t))).unwrap();
                    }
                };
                r.edit(c, |c| match by {
                    By::Clip => keys(&mut c.audio, schemas::clip_audio(), "pitch"),
                    By::Fx(_) => keys(&mut c.afx[0].params, schemas::audio_fx("pitch_shift").unwrap(), "semitones"),
                });
                let (p, s) = r.snap();
                let mut m = pn_audio::Mixer::new(rate);
                let mut y = vec![0f32; rate as usize * 6];
                m.render(&p, &s, 0, &mut y, &r.assets, &Rig::opts());
                assert!(y.iter().all(|s| s.is_finite()) && peak(&y) < 2.0, "{by:?} at {v}x, {rate} Hz: {}", peak(&y));
                assert!(y.chunks(rate as usize).all(|c| rms(c) > 0.005), "{by:?} at {v}x, {rate} Hz: a hole");
            }
        }
    }
}
/// What keeps its formants is as loud as what does not, within half a decibel: sines (which have none, and stay as they are), and tones with many partials
/// and with few, low and high, at every rate; and no moment of it is a decibel off. (The envelope was taken for the partials themselves where they are
/// farther apart than 300 Hz: a sine an octave up lost 25 dB, a tone of 440 Hz up to 18, and one of 220 Hz gained 8.)
#[test]
fn keeping_formants_costs_no_loudness() {
    let through = |x: &[f32], rate: f64, st: f32, keep: bool| -> Vec<f32> {
        let mut e = Effect::new(1, "pitch_shift");
        let s = schemas::audio_fx("pitch_shift").unwrap();
        e.params.set_f(s, "semitones", st).unwrap();
        e.params.set_f(s, "formant", keep as u8 as f32).unwrap();
        let mut c = pn_audio::fx::FxChain::new(&[e], rate);
        let late = c.latency();
        c.reset(0, pn_base::Time::ZERO);
        let (mut out, mut i) = (vec![], 0usize);
        while out.len() < x.len() + late {
            let mut b = pn_audio::dsp::Block::ZERO;
            for k in 0..pn_audio::dsp::Q {
                let v = x.get(i + k).copied().unwrap_or(0.0);
                (b.ch[0][k], b.ch[1][k]) = (v, v);
            }
            c.process(&mut b, i as i64 - late as i64, pn_base::Time::ZERO);
            out.extend_from_slice(&b.ch[0]);
            i += pn_audio::dsp::Q;
        }
        out.drain(..late);
        out.truncate(x.len());
        out
    };
    let tone = |rate: f64, f0: f64, amp: &dyn Fn(usize) -> f64| -> Vec<f32> {
        (0..(rate * 1.2) as usize).map(|i| (1..60).take_while(|h| *h as f64 * f0 < 18000.0).map(|h| amp(h) * (2.0 * PI * f0 * h as f64 * i as f64 / rate).sin()).sum::<f64>() as f32 * 0.2).collect()
    };
    let sine = |h: usize| (h == 1) as u8 as f64;
    let saw = |h: usize| 1.0 / h as f64;
    let flute = |h: usize| [0.0, 1.0, 0.1, 0.03].get(h).copied().unwrap_or(0.0);
    let mut worst = 0.0f64;
    for (name, amp, rates) in [("sine", &sine as &dyn Fn(usize) -> f64, &[44100.0, 48000.0, 96000.0][..]), ("saw", &saw, &[48000.0]), ("flute", &flute, &[48000.0])] {
        for rate in rates {
            for f0 in [200.0, 440.0, 1000.0, 4000.0] {
                let x = tone(*rate, f0, amp);
                for st in [-24.0f32, -12.0, -7.0, -3.0, -1.0, 1.0, 3.0, 5.0, 12.0, 24.0] {
                    // (of partials of which only the first is left to be heard nothing is held)
                    if name != "sine" && f0 * ratio(st) > 8000.0 {
                        continue;
                    }
                    let (on, off) = (through(&x, *rate, st, true), through(&x, *rate, st, false));
                    let part = |y: &[f32]| y[(rate * 0.4) as usize..(rate * 1.1) as usize].to_vec();
                    let (a, b) = (part(&on), part(&off));
                    let what = format!("{name} {f0} Hz {st} st at {rate}");
                    let d = db(rms(&a) / rms(&b));
                    worst = worst.max(d.abs());
                    assert!(d.abs() <= 0.5, "{what}: {d:.2} dB");
                    // (over 30 ms, and six periods of what comes out)
                    let hop = (rate * 0.03).max(6.0 * rate / (f0 * ratio(st))) as usize;
                    for (p, q) in a.chunks_exact(hop).zip(b.chunks_exact(hop)) {
                        let d = db(rms(p) / rms(q));
                        assert!(d.abs() <= 1.0, "{what}: {d:.2} dB for a moment");
                    }
                    // a sine is the same sound with or without
                    if name == "sine" {
                        assert!(null_db(&b, &a) < -90.0, "{what}: {:.1}", null_db(&b, &a));
                        assert!(db(peak(&a) as f64 / 0.2).abs() < 0.5, "{what}: peak {:.2} dB", db(peak(&a) as f64 / 0.2));
                    }
                }
            }
        }
    }
    println!("at most {worst:.3} dB");
    // a sine behind a tone with partials: nothing of the envelope of that is left on it
    let mut x = tone(48000.0, 300.0, &saw);
    x.truncate(40000);
    x.extend(&tone(48000.0, 1000.0, &sine));
    let (on, off) = (through(&x, 48000.0, 5.0, true), through(&x, 48000.0, 5.0, false));
    assert!(null_db(&off[60000..90000], &on[60000..90000]) < -90.0, "{:.1}", null_db(&off[60000..90000], &on[60000..90000]));
    // partials lie on their envelope and not between them: a saw whose formants are kept is a saw (each partial 1 / h of the first), high ones too
    for f0 in [220.0, 440.0, 660.0, 880.0] {
        let x = tone(48000.0, f0, &saw);
        for st in [-5.0f32, -3.0, 3.0, 5.0] {
            let y = through(&x, 48000.0, st, true);
            let amp = |f: f64| {
                let p = &y[16000..48768];
                let (mut a, mut b) = (0.0f64, 0.0f64);
                for (i, v) in p.iter().enumerate() {
                    let h = hann(i, p.len());
                    a += *v as f64 * h * (2.0 * PI * f * i as f64 / 48000.0).cos();
                    b += *v as f64 * h * (2.0 * PI * f * i as f64 / 48000.0).sin();
                }
                a.hypot(b)
            };
            let f1 = f0 * ratio(st);
            for h in 2..=6 {
                let d = db(amp(f1 * h as f64) / amp(f1) * h as f64);
                assert!(d.abs() < 4.0, "{f0} Hz {st} st: partial {h} is {d:.1} dB off");
            }
        }
    }
}
/// The resonance of a high voice stays too: 440 Hz pulses through 1.5 kHz.
#[test]
fn formants_of_high_voices_stay() {
    let mut z = [0.0f64; 2];
    let r = (-PI * 150.0 / 48000.0f64).exp();
    let x: Vec<f32> = (0..48000 * 5)
        .map(|i| {
            let p = 440.0 / 48000.0;
            let ex = if ((i + 1) as f64 * p).floor() > (i as f64 * p).floor() { 1.0 } else { 0.0 };
            let y = ex + 2.0 * r * (2.0 * PI * 1500.0 / 48000.0).cos() * z[0] - r * r * z[1];
            z = [y, z[0]];
            (y * 0.1) as f32
        })
        .collect();
    // what of it lies above the resonance: it goes up with the pitch, and stays when formants are kept
    let centre = |v: &[f32], lo: f64, hi: f64| {
        let n = 32768;
        let mut f = RealFft::<f32>::new(n);
        let w: Vec<f32> = (0..n).map(|i| v[v.len() - n + i] * hann(i, n) as f32).collect();
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&w, &mut re, &mut im);
        let bin = |hz: f64| (hz * 32768.0 / 48000.0) as usize;
        let (a, b) = (bin(lo)..bin(hi)).map(|k| (k, (re[k] as f64).hypot(im[k] as f64))).fold((0.0, 0.0), |m, (k, e)| (m.0 + e * k as f64, m.1 + e));
        a / b * 48000.0 / 32768.0
    };
    let c0 = centre(&x, 200.0, 5000.0);
    for st in [-5.0f32, 5.0, 7.0] {
        let run = |keep: bool| left(&rig(x.clone(), 1.0, st, By::Fx(keep), 3.0).render(0, 48000 * 3));
        let (on, off) = (centre(&run(true), 200.0, 5000.0), centre(&run(false), 200.0, 5000.0));
        println!("{st}: {c0:.0} kept {on:.0} not kept {off:.0}");
        assert!((on / c0 - 1.0).abs() < 0.12 && (off / c0 - 1.0).abs() > 1.6 * (on / c0 - 1.0).abs(), "{st}: {c0:.0}, kept {on:.0}, not kept {off:.0}");
    }
}
/// A pulse train through a resonance: with formants kept the resonance stays, without it goes with the pitch; the pitch is the same either way.
#[test]
fn formants_stay_when_asked() {
    let mut z = [0.0f64; 2];
    let r = (-PI * 120.0 / 48000.0f64).exp();
    let x: Vec<f32> = (0..48000 * 5)
        .map(|i| {
            let ex = if i % 400 == 0 { 1.0 } else { 0.0 };
            let y = ex + 2.0 * r * (2.0 * PI * 1000.0 / 48000.0).cos() * z[0] - r * r * z[1];
            z = [y, z[0]];
            (y * 0.1) as f32
        })
        .collect();
    let spectrum = |v: &[f32]| -> Vec<f64> {
        let n = 32768;
        let mut f = RealFft::<f32>::new(n);
        let w: Vec<f32> = (0..n).map(|i| v[v.len() - n + i] * hann(i, n) as f32).collect();
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&w, &mut re, &mut im);
        (0..n / 2).map(|k| (re[k] as f64).powi(2) + (im[k] as f64).powi(2)).collect()
    };
    let bin = |hz: f64| (hz * 32768.0 / 48000.0) as usize;
    let centre = |s: &[f64], lo: f64, hi: f64| {
        let (a, b) = (bin(lo)..bin(hi)).fold((0.0, 0.0), |m, k| (m.0 + s[k] * k as f64, m.1 + s[k]));
        a / b * 48000.0 / 32768.0
    };
    // the harmonics are 120 Hz apart, times the ratio: the first strong one below 1.4 times the base
    let pitch = |s: &[f64], want: f64| {
        let k = (bin(want * 0.8)..bin(want * 1.2)).max_by(|a, b| s[*a].total_cmp(&s[*b])).unwrap();
        k as f64 * 48000.0 / 32768.0
    };
    let c0 = centre(&spectrum(&x), 400.0, 2500.0);
    for st in [-12.0f32, -5.0, 5.0, 12.0] {
        let k = ratio(st);
        let run = |keep: bool| left(&rig(x.clone(), 1.0, st, By::Fx(keep), 3.0).render(0, 48000 * 3));
        let (on, off) = (spectrum(&run(true)), spectrum(&run(false)));
        let (a, b) = (centre(&on, 400.0, 2500.0), centre(&off, 400.0 * k, 2500.0 * k));
        assert!((a / c0 - 1.0).abs() < 0.15, "{st}: kept, {c0:.0} -> {a:.0} Hz");
        assert!((b / c0 / k - 1.0).abs() < 0.12, "{st}: not kept, {c0:.0} -> {b:.0} Hz");
        for s in [&on, &off] {
            let f = pitch(s, 120.0 * k * 8.0);
            // (the eighth harmonic, near the resonance)
            assert!((f / (120.0 * k) - (f / (120.0 * k)).round()).abs() < 0.03, "{st}: {f:.1} Hz is no harmonic of {:.1}", 120.0 * k);
        }
    }
}
/// Clips up to the fastest that there are (100 times), with and without their pitch, with another one, backwards, and ramps that go there and back: up to 16
/// times they are in tune and as loud, above that silent, and nothing ever fails. (One of 40 times took the mixer with it.)
#[test]
fn the_fastest_clips() {
    let steady = tone(440.0, 330);
    let mut struck = steady.clone();
    // (attacks are what a stretcher looks out for)
    struck.chunks_mut(48000).for_each(|c| c[..4800].iter_mut().for_each(|s| *s *= 0.2));
    for v in [8.0, 16.0, 20.0, 40.0, 100.0] {
        for (preserve, pitch, reverse) in [(true, 0.0f32, false), (true, 5.0, false), (true, 0.0, true), (true, -5.0, true), (false, 0.0, false), (false, 7.0, false), (false, 0.0, true)] {
            for attacks in [false, true] {
                let x = if attacks { &struck } else { &steady }[..(48000.0 * (3.2 * v + 4.0)) as usize].to_vec();
                let mut r = rig(x, v, pitch, By::Clip, 3.0);
                let c = r.seq_mut().audio[0].clips[0].id;
                r.edit(c, |c| (c.preserve_pitch, c.reverse) = (preserve, reverse));
                let y = left(&r.render(0, 48000 * 3));
                let what = format!("{v}x, preserve {preserve}, pitch {pitch}, reverse {reverse}, attacks {attacks}");
                assert!(y.iter().all(|s| s.is_finite()) && peak(&y) <= 0.7, "{what}: {}", peak(&y));
                let part = &y[24000..140000];
                // (a lower pitch is more to do for the stretcher, a higher one less)
                let own = v / ratio(pitch);
                if preserve && own <= 16.0 {
                    let (f, _) = dominant(&part[..65536]);
                    assert!(attacks || (1200.0 * (f / (440.0 * ratio(pitch))).log2()).abs() < 2.0 && rms(part) > 0.27, "{what}: {f:.2} Hz, {:.3}", rms(part));
                    assert!(rms(part) > 0.15, "{what}: {:.3}", rms(part));
                } else if preserve && own > 17.0 || !preserve && pitch != 0.0 && v * ratio(pitch) > 32.0 {
                    // from its first sample on: there is no tick at its head
                    assert_eq!(peak(&y), 0.0, "{what}");
                    // nor where playing begins in the middle of it
                    for at in [4800i64, 30_011] {
                        assert_eq!(peak(&r.render(at, 9600)), 0.0, "{what}, from {at}");
                    }
                }
            }
        }
    }
    // one second as it is, a second in which it comes to a hundred times, one at that, and back
    for preserve in [true, false] {
        let mut r = rig(tone(440.0, 300), 1.0, 0.0, By::Clip, 6.0);
        let c = r.seq_mut().audio[0].clips[0].id;
        let at = pn_base::Time::from_secs;
        let points = [(0.0, 0.0), (1.0, 1.0), (1.5, 6.0), (2.0, 40.0), (3.0, 140.0), (3.5, 180.0), (4.0, 185.0), (6.0, 187.0)];
        r.edit(c, |c| {
            c.preserve_pitch = preserve;
            c.remap = points.iter().map(|p| RemapPoint { t: at(p.0), src: at(p.1), interp: Interp::Linear, ..Default::default() }).collect();
        });
        let y = left(&r.render(0, 48000 * 6));
        assert!(y.iter().all(|s| s.is_finite()) && peak(&y) < 0.7, "{preserve}: {}", peak(&y));
        let quiet = &y[(2.2 * 48000.0) as usize..(2.9 * 48000.0) as usize];
        assert!(peak(quiet) < 1e-6, "{preserve}: {}", peak(quiet));
        for (a, b) in [(0.2, 0.9), (4.6, 5.9)] {
            let (f, a0) = dominant(&y[(a * 48000.0) as usize..(b * 48000.0) as usize]);
            assert!((f - 440.0).abs() < 1.3 && db(a0 / 0.4).abs() < 1.0, "{preserve}, {a}: {f:.2} Hz {a0:.3}");
        }
    }
}
/// A clip that stands still for the ear (a hundredth of its speed and less) is silent from its first sample on, with its pitch kept and without.
#[test]
fn the_slowest_clips_have_no_head() {
    for preserve in [true, false] {
        for v in [0.005, 0.009] {
            let mut r = rig(tone(440.0, 4), v, 0.0, By::Clip, 3.0);
            let c = r.seq_mut().audio[0].clips[0].id;
            r.edit(c, |c| c.preserve_pitch = preserve);
            for (at, n) in [(0i64, 48000 * 3), (30_011, 9600)] {
                assert_eq!(peak(&r.render(at, n)), 0.0, "{v}x, preserve {preserve}, from {at}");
            }
        }
    }
}
/// The range of both is ±24, and what lies outside of it is put to its end.
#[test]
fn the_range_is_two_octaves() {
    for (s, id) in [(schemas::clip_audio(), "pitch"), (schemas::audio_fx("pitch_shift").unwrap(), "semitones")] {
        let d = s.def(id).unwrap();
        assert_eq!((d.min, d.max), (-24.0, 24.0), "{id}");
        let mut p = ParamSet::default();
        p.set_f(s, id, 30.0).unwrap();
        assert_eq!(p.float(s, id, pn_base::Time::ZERO), 24.0, "{id}");
    }
}
