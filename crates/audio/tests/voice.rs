//! Speech: voice isolation (8 dB by Apple's unit, 5 dB by our own method), noise reduction, de-esser, leveler, measured against the clean voice.
mod common;
use common::*;
use pn_audio::fx::FxChain;
use pn_audio::{au, dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;
use std::sync::OnceLock;

/// About fifteen seconds of speech by the system's synthesiser (48 kHz mono); None where it is not there.
fn speech() -> Option<&'static Vec<f32>> {
    static S: OnceLock<Option<Vec<f32>>> = OnceLock::new();
    S.get_or_init(|| {
        let f = std::env::temp_dir().join(format!("pn-say-{}.wav", std::process::id()));
        let words = "The quick brown fox jumps over the lazy dog. She sells sea shells by the sea shore. A professional editor listens closely to every word that is spoken. This is the sixth sentence of the test.";
        let ok = std::process::Command::new("/usr/bin/say").args(["--data-format=LEF32@48000", "-o"]).arg(&f).arg(words).status().is_ok_and(|s| s.success());
        let b = std::fs::read(&f).ok().filter(|_| ok)?;
        let _ = std::fs::remove_file(&f);
        let d = b.windows(4).position(|w| w == b"data")? + 8;
        let mut x: Vec<f32> = b[d..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        let r = rms(&x);
        x.iter_mut().for_each(|v| *v *= 0.06 / r as f32);
        (x.len() > 48000 * 6).then_some(x)
    })
    .as_ref()
}
/// Mono through a chain, in time with the input.
fn through(fx: &[Effect], x: &[f32]) -> Vec<f32> {
    let mut c = FxChain::new(fx, SR as f64);
    let late = c.latency();
    c.reset(0, Time::ZERO);
    let mut out = vec![];
    let mut i = 0;
    while out.len() < x.len() + late {
        let mut b = Block::ZERO;
        for k in 0..Q {
            let v = x.get(i + k).copied().unwrap_or(0.0);
            b.ch[0][k] = v;
            b.ch[1][k] = v;
        }
        c.process(&mut b, i as i64 - late as i64, Time::ZERO);
        out.extend_from_slice(&b.ch[0]);
        i += Q;
    }
    out.drain(..late);
    out.truncate(x.len());
    out
}
fn fx(kind: &str, set: &[(&str, f32)]) -> Effect {
    let mut e = Effect::new(1, kind);
    for (k, v) in set {
        e.params.set_f(schemas::audio_fx(kind).unwrap(), k, *v).unwrap();
    }
    e
}
/// Scale-invariant signal to distortion ratio in dB.
fn si_sdr(clean: &[f32], y: &[f32]) -> f64 {
    let (mut cy, mut cc) = (0.0f64, 1e-12f64);
    for (c, y) in clean.iter().zip(y) {
        cy += *c as f64 * *y as f64;
        cc += *c as f64 * *c as f64;
    }
    let a = cy / cc;
    let (mut s, mut n) = (1e-12f64, 1e-12f64);
    for (c, y) in clean.iter().zip(y) {
        let t = a * *c as f64;
        s += t * t;
        n += (*y as f64 - t).powi(2);
    }
    10.0 * (s / n).log10()
}
/// Noise like that of a room with a fan: falling with frequency.
fn room(seed: u64, n: usize) -> Vec<f32> {
    let w = noise(seed, 1.0, n);
    let mut s = 0.0f32;
    let mut x: Vec<f32> = w.iter().map(|v| { s += 0.08 * (v - s); s + 0.05 * v }).collect();
    let r = rms(&x) as f32;
    x.iter_mut().for_each(|v| *v /= r);
    x
}
#[test]
fn voice_isolation_gains_eight_decibels_in_a_noisy_room() {
    let Some(v) = speech() else { return eprintln!("no synthesiser here") };
    au::set_helper(env!("CARGO_BIN_EXE_pounce-au-host").into(), &[]);
    let level = rms(v) as f32;
    let n: Vec<f32> = room(5, v.len()).iter().map(|x| x * level).collect();
    let mix: Vec<f32> = v.iter().zip(&n).map(|(a, b)| a + b).collect();
    let skip = 48000;
    let before = si_sdr(&v[skip..], &mix[skip..]);
    assert!(before.abs() < 0.6, "0 dB: {before}");
    for (method, name) in [(0.0, "auto"), (2.0, "spectral")] {
        let e = fx("voice_isolation", &[("method", method)]);
        println!("{name}: {:?}", pn_audio::fx::voice::method(&e.params));
        let t = std::time::Instant::now();
        let y = through(&[e], &mix);
        let gain = si_sdr(&v[skip..], &y[skip..]) - before;
        println!("{name}: SI-SDR {before:.1} + {gain:.1} dB, {:.1} x real time", v.len() as f64 / 48000.0 / t.elapsed().as_secs_f64());
        assert!(gain >= if method == 2.0 { 5.0 } else { 8.0 }, "{name}: {gain}");
        // clean speech is left alone
        let y = through(&[fx("voice_isolation", &[("method", method)])], v);
        let d = si_sdr(&v[skip..], &y[skip..]);
        println!("{name}: clean speech {d:.1} dB, level {:.2} dB", db(rms(&y) / rms(v)));
        assert!(d > 8.0 && db(rms(&y) / rms(v)).abs() < 2.0, "{name}: {d}");
        // an amount of zero is the sound as it was, in time
        let y = through(&[fx("voice_isolation", &[("method", method), ("amount", 0.0)])], &mix);
        assert!(null_db(&mix[9600..], &y[9600..]) < -100.0);
    }
}
/// The amount is a share: what is heard at every one of them is so much of the isolated voice and the rest of the sound as it was, at every place of the knob
/// (a switch, a threshold, or a share that follows another curve is none of it), on both methods.
#[test]
fn the_amount_of_voice_isolation_is_a_share() {
    let Some(v) = speech() else { return eprintln!("no synthesiser here") };
    au::set_helper(env!("CARGO_BIN_EXE_pounce-au-host").into(), &[]);
    let level = rms(v) as f32;
    let mix: Vec<f32> = v.iter().zip(room(7, v.len())).map(|(a, b)| a + b * level).collect();
    // the first second is the unit that warms up and the filters that settle
    let (from, to) = (48000, v.len() - 4800);
    for (method, name) in [(0.0, "auto"), (2.0, "spectral")] {
        // the unit of Apple answers two runs of one sound half a percent of it apart (-45 dB, seen: its model runs wherever it wants to), our own
        // method to the bit; what tells one amount from the next is wider for the first
        let apple = pn_audio::fx::voice::method(&fx("voice_isolation", &[("method", method)]).params) == pn_audio::fx::voice::Method::Apple;
        let (most, step, least) = if apple { (-40.0, 10.0, -38.0) } else { (-100.0, 3.0, -50.0) };
        let at = |amount: f32| through(&[fx("voice_isolation", &[("method", method), ("amount", amount)])], &mix);
        let wet = at(100.0);
        // all of it is all of it: of noise alone a trace is left, less than three of a hundred of it would leave
        let n: Vec<f32> = room(9, 48000 * 6).iter().map(|x| x * level).collect();
        let left = db(rms(&through(&[fx("voice_isolation", &[("method", method)])], &n)[96000..280000]) / rms(&n[96000..280000]));
        assert!(left < if apple { -45.0 } else { -17.4 }, "{name}: of noise alone {left} dB are left");
        let apart = null_db(&mix[from..to], &wet[from..to]);
        assert!(apart > -12.0, "{name}: what is taken away is not small: {apart}");
        let share = |a: f32| -> Vec<f32> { mix.iter().zip(&wet).map(|(d, w)| d + (w - d) * a).collect() };
        let mut gain = si_sdr(&v[from..to], &mix[from..to]);
        for amount in [3.0f32, 10.0, 25.0, 50.0, 75.0, 90.0, 97.0] {
            let y = at(amount);
            let n = null_db(&share(amount / 100.0)[from..to], &y[from..to]);
            assert!(n < most, "{name}: at {amount} it is not {amount} of 100 of it: {n}");
            // a few of a hundred more or less are not it
            for other in [amount - step, amount + step] {
                let n = null_db(&share(other / 100.0)[from..to], &y[from..to]);
                assert!(n > least, "{name}: {amount} and {other} are not to be told apart: {n}");
            }
            // more of it is more of it: clearer up to three quarters (above that a trace of the dry sound hides what the method leaves behind)
            let g = si_sdr(&v[from..to], &y[from..to]);
            assert!(amount > 75.0 || g > gain, "{name}: {amount} does not take more away than the one below it: {g} after {gain}");
            gain = g;
        }
        // one that moves goes through all of them: a share of the moment, with the curve of the keys
        let mut e = fx("voice_isolation", &[("method", method)]);
        let s = schemas::audio_fx("voice_isolation").unwrap();
        e.params.set_keys(s, "amount", vec![Keyframe::new(Time::from_secs(2.0), 0.0), Keyframe::new(Time::from_secs(4.0), 100.0)]).unwrap();
        let y = through(&[e], &mix);
        let want: Vec<f32> = mix.iter().zip(&wet).enumerate().map(|(i, (d, w))| d + (w - d) * ((i as f32 / SR as f32 - 2.0) / 2.0).clamp(0.0, 1.0)).collect();
        for (a, b) in [(48000, 96000), (96000, 144000), (144000, 192000), (192000, 280000)] {
            let n = null_db(&want[a..b], &y[a..b]);
            assert!(n < -38.0, "{name}: {a} to {b} of one that moves: {n}");
        }
    }
}
/// `aud-voice-isolation`, "realtime on clips and tracks": both methods, on a clip and on a track, are worked out faster than they are heard, also on a machine
/// that is busy with other things (it is many times as fast on one that is not: the numbers are printed).
#[test]
fn voice_isolation_keeps_up() {
    let Some(v) = speech() else { return eprintln!("no synthesiser here") };
    au::set_helper(env!("CARGO_BIN_EXE_pounce-au-host").into(), &[]);
    let level = rms(v) as f32;
    let one: Vec<f32> = v.iter().zip(room(9, v.len())).map(|(a, b)| a + b * level).collect();
    // twenty seconds at least
    let mix: Vec<f32> = one.iter().copied().cycle().take(one.len().max(48000 * 20)).collect();
    let secs = mix.len() as f64 / SR as f64;
    for (method, name) in [(0.0, "auto"), (2.0, "spectral")] {
        for on_track in [false, true] {
            let mut r = Rig::new(1);
            let m = r.mono(mix.clone());
            let c = r.clip(0, m, 0.0, secs, 0.0);
            let e = fx("voice_isolation", &[("method", method)]);
            if on_track { r.track_mut(0).afx.push(e) } else { r.edit(c, |c| c.afx.push(e)) }
            let t = std::time::Instant::now();
            let y = r.render(0, mix.len());
            let times = secs / t.elapsed().as_secs_f64();
            println!("{name} on a {}: {times:.1} x real time", if on_track { "track" } else { "clip" });
            let l: Vec<f32> = y.iter().step_by(2).copied().collect();
            assert!(null_db(&mix[48000..], &l[48000..]) > -40.0, "{name}: nothing was done");
            assert!(times > 1.0, "{name} on a {}: {times:.2} x real time", if on_track { "track" } else { "clip" });
        }
    }
}
/// The amount of an effect on a clip and on a track is the same share as in a chain of its own, whatever stands in the clip.
#[test]
fn the_amount_is_the_same_on_clips_and_tracks() {
    let Some(v) = speech() else { return eprintln!("no synthesiser here") };
    let level = rms(v) as f32;
    let mix: Vec<f32> = v.iter().zip(room(8, v.len())).map(|(a, b)| a + b * level).collect();
    let (from, to) = (48000, v.len() - 48000);
    for amount in [25.0f32, 60.0] {
        let set = |a: f32| fx("voice_isolation", &[("method", 2.0), ("amount", a)]);
        let want: Vec<f32> = through(&[set(amount)], &mix);
        for on_track in [false, true] {
            let mut r = Rig::new(1);
            let m = r.mono(mix.clone());
            let c = r.clip(0, m, 0.0, v.len() as f64 / SR as f64, 0.0);
            let e = set(amount);
            if on_track { r.track_mut(0).afx.push(e) } else { r.edit(c, |c| c.afx.push(e)) }
            let y = r.render(0, v.len());
            let l: Vec<f32> = y.iter().step_by(2).copied().collect();
            let n = null_db(&want[from..to], &l[from..to]);
            let raw = null_db(&mix[from..to], &l[from..to]);
            assert!(n < -60.0 && raw > -20.0, "{amount} on a {}: {n}, against the sound without it {raw}", if on_track { "track" } else { "clip" });
            // turned while it plays: from all of it to this much, and it is this much from there on
            let mut e = set(100.0);
            if on_track { r.track_mut(0).afx = vec![e.clone()] } else { r.edit(c, |c| c.afx = vec![e.clone()]) }
            let o = Rig::opts();
            let (mut m, mut out, half) = (pn_audio::Mixer::new(SR), vec![0.0f32; v.len() * 2], v.len() / 2 / Q * Q);
            let (p, s) = r.snap();
            m.render(&p, &s, 0, &mut out[..2 * half], &r.assets, &o);
            e.params.set_f(schemas::audio_fx("voice_isolation").unwrap(), "amount", amount).unwrap();
            if on_track { r.track_mut(0).afx = vec![e] } else { r.edit(c, |c| c.afx = vec![e]) }
            let (p, s) = r.snap();
            m.set_project(&p, &s, &o);
            m.render(&p, &s, half as i64, &mut out[2 * half..], &r.assets, &o);
            let l: Vec<f32> = out.iter().step_by(2).copied().collect();
            let all = null_db(&through(&[set(100.0)], &mix)[from..half], &l[from..half]);
            let n = null_db(&want[half + 24000..to], &l[half + 24000..to]);
            assert!(all < -60.0 && n < -60.0, "{amount} on a {}, turned: {all}, {n}", if on_track { "track" } else { "clip" });
        }
    }
}
#[test]
fn noise_falls_by_fifteen_decibels_and_speech_by_less_than_one() {
    let Some(v) = speech() else { return };
    // thirty decibels below the voice; two seconds of it alone in front
    let quiet = 48000 * 2;
    let level = rms(v);
    let n: Vec<f32> = room(6, v.len() + quiet).iter().map(|x| x * level as f32 * 0.0316).collect();
    let mut clean = vec![0.0f32; quiet];
    clean.extend_from_slice(v);
    let mix: Vec<f32> = clean.iter().zip(&n).map(|(a, b)| a + b).collect();
    let mut e = fx("noise_reduction", &[("reduction", 18.0), ("adaptive", 0.0)]);
    let stereo: Vec<f32> = mix[..quiet].iter().flat_map(|x| [*x, *x]).collect();
    let p = pn_audio::fx::learn_noise_profile(&stereo, SR).unwrap();
    e.params.set_text("profile", &p.to_text());
    for (name, e) in [("learned", e), ("adaptive", fx("noise_reduction", &[("reduction", 24.0)]))] {
        let y = through(&[e], &mix);
        let floor = db(rms(&y[48000..quiet - 4800]) / rms(&mix[48000..quiet - 4800]));
        // where the voice is: frames at least 10 dB above its mean
        let (mut a, mut b) = (0.0, 0.0);
        for k in (quiet..mix.len() - 4800).step_by(4800) {
            if rms(&clean[k..k + 4800]) > level {
                a += rms(&clean[k..k + 4800]).powi(2);
                b += rms(&y[k..k + 4800]).powi(2);
            }
        }
        let loss = 10.0 * (b / a).log10();
        println!("{name}: floor {floor:.1} dB, speech {loss:.2} dB");
        assert!(floor <= -15.0 && loss.abs() <= 1.0, "{name}: {floor} {loss}");
    }
}
#[test]
fn hum_of_both_mains_is_taken_out() {
    let n = 48000 * 8;
    for (base, f0) in [(0.0, 50.0), (1.0, 60.0)] {
        let hum: Vec<f32> = (0..n).map(|i| (1..=6).map(|h| (2.0 * std::f64::consts::PI * f0 * h as f64 * i as f64 / 48000.0).sin() * 0.05 / h as f64).sum::<f64>() as f32).collect();
        let y = through(&[fx("de_hum", &[("base", base)])], &hum);
        let d = db(rms(&y[n / 2..]) / rms(&hum[n / 2..]));
        assert!(d < -30.0, "{f0}: {d}");
        // what lies between the harmonics stays
        let t = sine(f0 * 2.5 + 400.0, 0.1, n);
        let y = through(&[fx("de_hum", &[("base", base)])], &t);
        assert!(db(rms(&y[n / 2..]) / rms(&t[n / 2..])).abs() < 0.3);
    }
}
/// afx-noise: every harmonic by itself, of both mains: those that are asked for go by what is asked for, the next one and what lies between stay; the width
/// is that of the Q.
#[test]
fn every_harmonic_of_the_hum_is_a_notch() {
    let n = 48000 * 6;
    let at = |e: &Effect, hz: f64| {
        let x = sine(hz, 0.1, n);
        db(rms(&through(std::slice::from_ref(e), &x)[n / 2..]) / rms(&x[n / 2..]))
    };
    for (base, f0) in [(0.0, 50.0), (1.0, 60.0)] {
        let e = fx("de_hum", &[("base", base), ("harmonics", 5.0), ("reduction", 24.0), ("track", 0.0)]);
        for h in 1..=8 {
            let d = at(&e, f0 * h as f64);
            if h <= 5 {
                assert!((d + 24.0).abs() < 1.0, "{f0} x {h}: {d:.2}");
            } else {
                assert!(d.abs() < 0.2, "{f0} x {h} is none of five: {d:.2}");
            }
            assert!(at(&e, f0 * (h as f64 + 0.5)).abs() < 0.5, "between {h} and {}", h + 1);
        }
        // the other mains are none
        assert!(at(&e, if f0 == 50.0 { 60.0 } else { 50.0 }) > -1.5);
        // all sixteen
        let e = fx("de_hum", &[("base", base), ("harmonics", 16.0), ("reduction", 40.0), ("track", 0.0)]);
        for h in [1, 7, 12, 16] {
            assert!(at(&e, f0 * h as f64) < -36.0, "{f0} x {h}");
        }
        // a wide notch reaches further than a narrow one: half of it, in dB, a quarter of f / Q away
        let off = |q: f32, hz: f64| at(&fx("de_hum", &[("base", base), ("harmonics", 1.0), ("reduction", 30.0), ("q", q), ("track", 0.0)]), hz);
        let (wide, narrow) = (off(5.0, f0 + 2.0), off(60.0, f0 + 2.0));
        assert!(wide < -10.0 && narrow > -6.0, "{f0}: {wide:.1} {narrow:.1}");
    }
    // a hum that drifts is followed when it is asked for
    let drift = |t: f64| 50.0 + 0.35 * (t / 8.0).min(1.0);
    let (mut p, mut x) = (0.0f64, vec![]);
    for i in 0..48000 * 12 {
        p += std::f64::consts::TAU * drift(i as f64 / 48000.0) / 48000.0;
        x.push((p.sin() * 0.05 + (2.0 * p).sin() * 0.03 + (3.0 * p).sin() * 0.02) as f32)
    }
    let left = |track: f32| db(rms(&through(&[fx("de_hum", &[("track", track), ("q", 60.0)])], &x)[48000 * 9..]) / rms(&x[48000 * 9..]));
    let (on, off) = (left(1.0), left(0.0));
    assert!(on < -25.0 && off > on + 10.0, "{on:.1} {off:.1}");
}
/// Hum under a voice: it goes, and the voice stays within a decibel; the spectral reducer and the notches one behind the other too.
#[test]
fn hum_under_a_voice() {
    let Some(v) = speech() else { return };
    let quiet = 48000 * 3;
    let level = rms(v);
    let mut clean = vec![0.0f32; quiet];
    clean.extend_from_slice(v);
    let hum: Vec<f32> = (0..clean.len()).map(|i| (1..=6).map(|h| (std::f64::consts::TAU * 50.0 * h as f64 * i as f64 / 48000.0 + h as f64).sin() * level * 0.2 / h as f64).sum::<f64>() as f32).collect();
    let fan: Vec<f32> = room(8, clean.len()).iter().map(|x| x * level as f32 * 0.02).collect();
    let mix = |with: &[f32]| clean.iter().zip(with).map(|(a, b)| a + b).collect::<Vec<f32>>();
    let loss = |y: &[f32], of: &[f32]| {
        let (mut a, mut b) = (0.0, 0.0);
        for k in (quiet..of.len() - 4800).step_by(4800).filter(|k| rms(&of[*k..*k + 4800]) > level) {
            a += rms(&of[k..k + 4800]).powi(2);
            b += rms(&y[k..k + 4800]).powi(2);
        }
        10.0 * (b / a).log10()
    };
    let floor = |y: &[f32], x: &[f32]| db(rms(&y[96000..quiet - 4800]) / rms(&x[96000..quiet - 4800]));
    let x = mix(&hum);
    let e = fx("de_hum", &[("harmonics", 8.0)]);
    let y = through(&[e.clone()], &x);
    assert!(floor(&y, &x) < -25.0 && loss(&y, &clean).abs() <= 1.0, "{:.1} dB of hum, voice {:.2} dB", floor(&y, &x), loss(&y, &clean));
    let both: Vec<f32> = hum.iter().zip(&fan).map(|(a, b)| a + b).collect();
    let x = mix(&both);
    let y = through(&[e, Effect { id: 2, ..fx("noise_reduction", &[("reduction", 24.0)]) }], &x);
    assert!(floor(&y, &x) < -25.0 && loss(&y, &clean).abs() <= 1.0, "{:.1} dB of hum and fan, voice {:.2} dB", floor(&y, &x), loss(&y, &clean));
}
/// The knobs of the reducer: more is more, listening is what is taken away (and with what is left it is the sound that came), none is none.
#[test]
fn the_knobs_of_noise_reduction() {
    let Some(v) = speech() else { return };
    let quiet = 48000 * 2;
    let level = rms(v) as f32;
    let mut clean = vec![0.0f32; quiet];
    clean.extend_from_slice(v);
    let x: Vec<f32> = clean.iter().zip(room(6, clean.len())).map(|(a, n)| a + n * level * 0.0316).collect();
    let run = |set: &[(&str, f32)]| through(&[fx("noise_reduction", set)], &x);
    let floor = |y: &[f32]| db(rms(&y[48000..quiet - 4800]) / rms(&x[48000..quiet - 4800]));
    let all: Vec<f64> = [0.0, 6.0, 12.0, 24.0, 40.0].iter().map(|r| floor(&run(&[("reduction", *r)]))).collect();
    assert!(all[0].abs() < 0.1 && all.windows(2).all(|w| w[1] < w[0] - 0.3) && all[3] <= -15.0, "{all:.1?}");
    for (r, f) in [(6.0, all[1]), (12.0, all[2])] {
        assert!((f + r).abs() < 2.5, "{r} dB asked for: {f:.1}");
    }
    // less sensitive: less of it is noise
    let s: Vec<f64> = [0.0, 50.0, 100.0].iter().map(|r| floor(&run(&[("reduction", 30.0), ("sensitivity", *r)]))).collect();
    assert!(s[0] > s[1] + 1.0 && s[1] > s[2] + 0.5, "{s:.1?}");
    // smoother: what is left is less of single peaks here and there (musical noise): the kurtosis of the power at a place of the spectrum
    let peaky = |y: &[f32]| {
        let mut all = vec![];
        for f in (0..40).map(|k| 400.0 + 187.5 * k as f64) {
            let p: Vec<f64> = y[24000..quiet - 4800].chunks_exact(1024).map(|c| {
                let (mut a, mut b) = (0.0f64, 0.0f64);
                for (i, v) in c.iter().enumerate() {
                    let w = std::f64::consts::TAU * f * i as f64 / 48000.0;
                    let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / 1024.0).cos();
                    a += *v as f64 * h * w.cos();
                    b += *v as f64 * h * w.sin();
                }
                a * a + b * b
            }).collect();
            let m = p.iter().sum::<f64>() / p.len() as f64;
            all.push(p.iter().map(|v| v * v).sum::<f64>() / p.len() as f64 / (m * m))
        }
        all.iter().sum::<f64>() / all.len() as f64
    };
    let (came, hard, soft) = (peaky(&x), peaky(&run(&[("reduction", 30.0), ("smoothing", 0.0)])), peaky(&run(&[("reduction", 30.0), ("smoothing", 100.0)])));
    assert!(hard > came && soft < hard - 0.5 * (hard - came), "{came:.2} {hard:.2} {soft:.2}");
    // listening
    let (y, heard) = (run(&[("reduction", 24.0)]), run(&[("reduction", 24.0), ("listen", 1.0)]));
    let sum: Vec<f32> = y.iter().zip(&heard).map(|(a, b)| a + b).collect();
    assert!(null_db(&x[9600..], &sum[9600..]) < -80.0, "{}", null_db(&x[9600..], &sum[9600..]));
    assert!(floor(&heard).abs() < 1.5 && si_sdr(&clean[quiet..], &heard[quiet..]) < -3.0, "what is listened to is the noise");
    // mixed in half
    let half = run(&[("reduction", 24.0), ("mix", 50.0)]);
    let want: Vec<f32> = y.iter().zip(&x).map(|(a, b)| 0.5 * (a + b)).collect();
    assert!(null_db(&want[9600..], &half[9600..]) < -60.0, "{}", null_db(&want[9600..], &half[9600..]));
}
#[test]
fn the_de_esser_works_on_sibilance_and_on_nothing_else() {
    let n = 48000 * 2;
    let tone = |f: f64, e: &Effect, amp: f64| {
        let x = sine(f, amp, n);
        db(rms(&through(std::slice::from_ref(e), &x)[24000..]) / rms(&x[24000..]))
    };
    // a loud s at 6.5 kHz is reduced by what the curve says: 4:1 above the threshold, 9 dB at most
    let e = fx("de_esser", &[("threshold", -30.0), ("range", 24.0)]);
    for over in [6.0, 12.0, 18.0] {
        let g = tone(6500.0, &e, 10f64.powf((-30.0 + over) / 20.0));
        assert!((g + 0.75 * over).abs() < 1.0, "{over} dB over: {g}");
    }
    let e = fx("de_esser", &[("threshold", -30.0), ("range", 9.0)]);
    assert!((tone(6500.0, &e, 0.5) + 9.0).abs() < 0.5);
    // while it works on the s, other bands keep their level
    for f in [100.0, 500.0, 1000.0, 2000.0] {
        let s = sine(6500.0, 0.2, n);
        let t = sine(f, 0.1, n);
        let x: Vec<f32> = s.iter().zip(&t).map(|(a, b)| a + b).collect();
        let y = through(std::slice::from_ref(&e), &x);
        let amp = |x: &[f32]| {
            let (mut a, mut b) = (0.0f64, 0.0f64);
            for (i, v) in x[24000..72000].iter().enumerate() {
                let w = 2.0 * std::f64::consts::PI * f * i as f64 / 48000.0;
                a += *v as f64 * w.cos();
                b += *v as f64 * w.sin();
            }
            (a * a + b * b).sqrt()
        };
        let d = db(amp(&y) / amp(&x));
        assert!(d.abs() < 0.3, "{f} Hz: {d}");
    }
    // relative: the same on a whisper and a shout
    let e = fx("de_esser", &[("threshold", -6.0), ("range", 24.0), ("detect", 1.0)]);
    let (loud, soft) = (tone(6500.0, &e, 0.5), tone(6500.0, &e, 0.02));
    assert!((loud - soft).abs() < 0.3 && loud < -3.0, "{loud} {soft}");
    let e = fx("de_esser", &[("threshold", -30.0), ("range", 24.0)]);
    assert!(tone(6500.0, &e, 0.02).abs() < 0.2);
    // listening hears the band
    let e = fx("de_esser", &[("listen", 1.0)]);
    assert!(tone(6500.0, &e, 0.01).abs() < 0.5 && tone(500.0, &e, 0.1) < -20.0);
}
#[test]
fn the_leveler_evens_speech_and_does_not_lift_silence() {
    let Some(v) = speech() else { return };
    // the same words at four distances from the microphone, a pause with room noise between them
    let mut x: Vec<f32> = vec![];
    for g in [0.0, -14.0, -5.0, -18.0] {
        let k = 10f32.powf(g / 20.0);
        x.extend(v.iter().map(|s| s * k));
        x.extend(noise(9, 0.0004, 48000 * 2));
    }
    let y = through(&[fx("leveler", &[("target", -23.0), ("max_gain", 18.0), ("max_cut", 18.0), ("speed", 70.0), ("floor", -50.0)])], &x);
    // short-term loudness of the words, every second
    let levels = |x: &[f32]| -> Vec<f64> {
        let part = v.len() + 96000;
        (0..4).flat_map(|p| { let a = p * part + 48000 * 2; (a..a + v.len() - 48000 * 5).step_by(24000).map(|k| db(rms(&x[k..k + 48000 * 3]))).collect::<Vec<_>>() }).collect()
    };
    let var = |l: &[f64]| { let m = l.iter().sum::<f64>() / l.len() as f64; l.iter().map(|v| (v - m).powi(2)).sum::<f64>() / l.len() as f64 };
    let (a, b) = (var(&levels(&x)), var(&levels(&y)));
    println!("variance {a:.1} -> {b:.1}");
    assert!(b <= 0.4 * a, "{a} {b}");
    // pauses: the gain is held, it does not climb
    let part = v.len() + 96000;
    for p in 0..4 {
        let at = p * part + v.len();
        let (early, late) = (db(rms(&y[at + 24000..at + 36000]) / rms(&x[at + 24000..at + 36000])), db(rms(&y[at + 80000..at + 92000]) / rms(&x[at + 80000..at + 92000])));
        assert!(late - early < 0.5, "{p}: {early} {late}");
    }
}

/// A sound of the kit as mono, 48 kHz; None where the kit is not.
fn kit(name: &str) -> Option<Vec<f32>> {
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Audio").join(name);
    let b = std::fs::read(f).ok()?;
    let le = |i: usize, n: usize| b[i..i + n].iter().rev().fold(0u32, |v, x| v << 8 | *x as u32);
    let (mut i, mut ch, mut bits) = (12, 1, 16);
    while i + 8 < b.len() {
        let (id, n) = (&b[i..i + 4], le(i + 4, 4) as usize);
        if id == b"fmt " {
            (ch, bits) = (le(i + 10, 2) as usize, le(i + 22, 2) as usize);
            assert_eq!(le(i + 12, 4), 48000, "{name}")
        }
        if id == b"data" {
            let w = bits / 8;
            let v = |j: usize| ((le(i + 8 + j * w, w) << (32 - bits)) as i32) as f32 / 2147483648.0;
            return Some((0..n.min(b.len() - i - 8) / w / ch).map(|k| (0..ch).map(|c| v(k * ch + c)).sum::<f32>() / ch as f32).collect());
        }
        i += 8 + n + n % 2
    }
    None
}
/// The sentences of a narration: where it is loud, parted by 0.4 s of nothing.
fn sentences(v: &[f32]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for (i, c) in v.chunks(480).enumerate().filter(|(_, c)| peak(c) > 3e-3) {
        match out.last_mut() {
            Some(l) if i * 480 - l.1 < 19200 => l.1 = i * 480 + c.len(),
            _ => out.push((i * 480, i * 480 + c.len())),
        }
    }
    out
}
/// afx-noise on the narrations of the kit (English and Chinese) in the sound of places, 20 and 30 dB below them: what is steady goes by 15 dB, with a
/// profile learnt from two seconds of it or without, and the voice by less than 0.3 dB; what comes and goes (wind and waves) goes by as much where nobody has
/// learnt it. Where things happen (birds, crickets, a village) that is no noise: there only the voice is asked for.
#[test]
fn narration_in_the_noise_of_places() {
    let quiet = 48000 * 2;
    for (name, voice) in [("en", "narration-en.wav"), ("zh", "narration-zh.wav")] {
        let Some(v) = kit(voice) else { return eprintln!("the kit is not here: not measured") };
        let mut clean = vec![0.0f32; quiet];
        clean.extend_from_slice(&v);
        let loud: Vec<bool> = clean.chunks(4800).map(|c| rms(c) > 0.3 * rms(&v)).collect();
        let still: Vec<bool> = clean.chunks(4800).map(|c| peak(c) < 1e-3).collect();
        assert!(loud.iter().filter(|x| **x).count() > 50 && still.iter().filter(|x| **x).count() > 30, "{name}");
        // (place, floor when learnt, floor when found out; 0 = not asked for)
        for (place, learnt, found) in [("room", 15.0, 15.0), ("car", 15.0, 15.0), ("city", 15.0, 15.0), ("water", 15.0, 15.0), ("wind", 10.0, 15.0), ("ocean", 10.0, 15.0), ("night", 0.0, 0.0), ("forest", 0.0, 0.0), ("village", 0.0, 0.0), ("birds", 0.0, 0.0)] {
            let n = kit(&format!("ambience-{place}.wav")).unwrap();
            let n: Vec<f32> = n.iter().cycle().take(clean.len()).copied().collect();
            for snr in [20.0, 30.0] {
                let g = (rms(&v) / rms(&n) * 10f64.powf(-snr / 20.0)) as f32;
                let mix: Vec<f32> = clean.iter().zip(&n).map(|(a, b)| a + b * g).collect();
                let mut learned = fx("noise_reduction", &[("reduction", 18.0), ("adaptive", 0.0)]);
                let stereo: Vec<f32> = mix[..quiet].iter().flat_map(|x| [*x, *x]).collect();
                learned.params.set_text("profile", &pn_audio::fx::learn_noise_profile(&stereo, SR).unwrap().to_text());
                for (what, e, least) in [("learnt", learned, learnt), ("found", fx("noise_reduction", &[("reduction", 24.0)]), found)] {
                    let y = through(&[e], &mix);
                    let sum = |on: &[bool], x: &[f32], from: usize| -> f64 { x.chunks(4800).zip(on).enumerate().filter(|(i, (_, o))| **o && *i >= from).map(|(_, (c, _))| rms(c).powi(2)).sum::<f64>() };
                    let floor = 10.0 * (sum(&still, &y, 12) / sum(&still, &mix, 12)).log10();
                    // (what is the voice in what comes out: the rest of it does not count for it)
                    let (sy, ss) = y.iter().zip(&clean).fold((0.0, 0.0), |a, (y, c)| (a.0 + *y as f64 * *c as f64, a.1 + (*c as f64).powi(2)));
                    let voice = db(sy / ss);
                    let level = 10.0 * (sum(&loud, &y, 20) / sum(&loud, &clean, 20)).log10();
                    let at = format!("{name} in {place} at {snr} dB, {what}: floor {floor:.1} dB, voice {voice:.2}, its level {level:.2}");
                    assert!(floor <= -least && floor < 0.5, "{at}");
                    assert!(voice.abs() < 0.3 && level.abs() < 0.3, "{at}");
                }
            }
        }
    }
}
/// aud-speech-leveler on the narrations of the kit: sentences said at very different levels in a room and in a car come together by 60 % of their variance
/// and more, and what is between them is not raised.
#[test]
fn narration_at_many_levels() {
    for (name, voice) in [("en", "narration-en.wav"), ("zh", "narration-zh.wav")] {
        let Some(v) = kit(voice) else { return eprintln!("the kit is not here: not measured") };
        let said = sentences(&v);
        assert!(said.len() >= 4, "{name}: {said:?}");
        let mut clean = v.clone();
        for (i, s) in said.iter().enumerate() {
            let g = 10f32.powf([-2.0, -15.0, -6.0, -17.0, 0.0, -10.0][i % 6] / 20.0);
            clean[s.0..s.1].iter_mut().for_each(|x| *x *= g);
        }
        for (place, below) in [("room", 60.0), ("car", 56.0)] {
            let n = kit(&format!("ambience-{place}.wav")).unwrap();
            let g = (10f64.powf(-below / 20.0) / rms(&n)) as f32;
            let x: Vec<f32> = clean.iter().zip(n.iter().cycle()).map(|(a, b)| a + b * g).collect();
            let set = [("target", -22.0), ("max_gain", 18.0), ("max_cut", 18.0), ("speed", 80.0), ("floor", 12.0 - below as f32), ("speech", 1.0)];
            let y = through(&[fx("leveler", &set)], &x);
            let of = |x: &[f32]| said.iter().map(|s| db(rms(&x[s.0 + 24000..s.1]))).collect::<Vec<_>>();
            let var = |l: &[f64]| { let m = l.iter().sum::<f64>() / l.len() as f64; l.iter().map(|v| (v - m).powi(2)).sum::<f64>() / l.len() as f64 };
            let (a, b) = (var(&of(&x)), var(&of(&y)));
            println!("{name} in {place}: variance {a:.1} -> {b:.1}");
            assert!(b <= 0.4 * a, "{name} in {place}: {a:.1} to {b:.1}: {:?}", of(&y));
            // (where nobody talks, below the floor, and 0.2 s away from everything that is above it: the room creaks)
            let floor = 12.0 - below;
            let loud: Vec<bool> = x.chunks(2400).map(|c| db(rms(c)) > floor).collect();
            let talks = |k: usize| said.iter().any(|s| k * 2400 + 2400 + 9600 > s.0 && k * 2400 < s.1 + 9600);
            let still = |k: usize| !talks(k) && !loud[k.saturating_sub(4)..(k + 5).min(loud.len())].contains(&true);
            let mut n = 0;
            for k in (20..x.len() / 2400).filter(|k| still(*k)) {
                let d = db(rms(&y[k * 2400..][..2400]) / rms(&x[k * 2400..][..2400]));
                assert!(d <= 0.5, "{name} in {place}: at {:.2} s nothing is said, and it is raised by {d:.1} dB", k as f64 * 0.05);
                n += 1
            }
            assert!(n > 20, "{name} in {place}: {n}");
        }
    }
}
/// aud-stems: dialogue and the rest, by the system's unit, of voices over music and over places (both made here): each 6 dB and more as `audio_process separate`
/// parts them, and together they are the sound.
#[test]
fn dialogue_and_the_rest_reach_six_decibels() {
    au::set_helper(env!("CARGO_BIN_EXE_pounce-au-host").into(), &[]);
    let e = fx("voice_isolation", &[("method", 0.0)]);
    if pn_audio::fx::voice::method(&e.params) != pn_audio::fx::voice::Method::Apple {
        return eprintln!("the sound isolation of the system is not here");
    }
    let words = "A professional editor listens closely to every word that is spoken. She sells sea shells by the sea shore. This is the third sentence of the test, and it is a long one.";
    for voice in ["Daniel", "Samantha"] {
        let Some(v) = say(voice, words) else { return eprintln!("no synthesiser here") };
        for bed in ["music-calm-72bpm.wav", "music-travel-104bpm.wav", "ambience-city.wav", "ambience-ocean.wav"] {
            let Some(b) = kit(bed) else { return eprintln!("no kit here") };
            let len = v.len().min(b.len());
            let g = (rms(&v[..len]) / rms(&b[..len])) as f32;
            let b: Vec<f32> = b[..len].iter().map(|x| x * g).collect();
            let mix: Vec<f32> = v.iter().zip(&b).map(|(a, b)| a + b).collect();
            let y = through(&[e.clone()], &mix);
            let rest: Vec<f32> = mix.iter().zip(&y).map(|(m, y)| m - y).collect();
            let s = 48000..len - 4800;
            let (a, c) = (si_sdr(&v[s.clone()], &y[s.clone()]), si_sdr(&b[s.clone()], &rest[s]));
            println!("{voice} over {bed}: dialogue {a:.1} dB, the rest {c:.1} dB");
            assert!(a > 6.0 && c > 6.0);
        }
    }
}
