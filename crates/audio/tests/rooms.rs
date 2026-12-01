//! afx-reverb: the algorithmic reverb dies away in the time that is set (RT60 within 5 %), in every space; the convolution is the convolution: against a
//! sum that is worked out here, for responses of every length and shape, at their place to the sample; its file is read at the rate of the mix, waited for
//! by renders, and named when it cannot be read.
mod common;
use common::*;
use pn_audio::dsp::math::Rng;
use pn_audio::fx::FxChain;
use pn_audio::ir::{self, Response};
use pn_audio::{Mixer, RenderOpts};
use pn_audio::{dsp::Block, dsp::Q};
use pn_base::Time;
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("pn-rooms-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d.canonicalize().unwrap())
}
fn wav(f: &Path, rate: u32, ch: u32, x: &[f32]) {
    pn_audio::offline::write_wav(f, rate, ch, 32, x).unwrap();
}
fn fx(kind: &str, set: &[(&str, f32)], ir: &Path) -> Effect {
    let mut e = Effect::new(1, kind);
    for (k, v) in set {
        e.params.set_f(schemas::audio_fx(kind).unwrap(), k, *v).unwrap();
    }
    if kind == ir::KIND {
        e.params.set_text("ir", &ir.to_string_lossy());
    }
    e
}
/// Interleaved stereo through a chain, in time with the input.
fn through(e: &Effect, x: &[f32], rate: u32) -> Vec<f32> {
    let _kept = ir::get(e.params.text("ir"), rate);
    if !e.params.text("ir").is_empty() {
        _kept.wait();
    }
    let mut c = FxChain::new(std::slice::from_ref(e), rate as f64);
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
fn random(seed: u64, n: usize, level: f32) -> Vec<f32> {
    let mut r = Rng(seed);
    (0..n).map(|_| r.gauss() * level).collect()
}
const ALL: [(&str, f32); 7] = [("mix", 100.0), ("normalize", 0.0), ("predelay", 0.0), ("length", 100.0), ("low_cut", 20.0), ("high_cut", 20000.0), ("width", 100.0)];
fn with(set: &[(&'static str, f32)]) -> Vec<(&'static str, f32)> {
    ALL.iter().map(|(k, v)| set.iter().find(|s| s.0 == *k).copied().unwrap_or((k, *v))).collect()
}
/// The sum, written out: y[n] = Σ h[k] x[n − k], for each way from a side to a side.
fn sum(x: &[f32], h: &[f32], ch: usize) -> Vec<f32> {
    let (n, m) = (x.len() / 2, h.len() / ch);
    let mut y = vec![0f64; n * 2];
    let routes: &[(usize, usize, usize)] = match ch {
        1 => &[(0, 0, 0), (1, 1, 0)],
        2 => &[(0, 0, 0), (1, 1, 1)],
        _ => &[(0, 0, 0), (0, 1, 1), (1, 0, 2), (1, 1, 3)],
    };
    for (from, to, c) in routes {
        for k in 0..m {
            let g = h[k * ch + c] as f64;
            if g != 0.0 {
                for i in k..n {
                    y[i * 2 + to] += g * x[(i - k) * 2 + from] as f64;
                }
            }
        }
    }
    y.into_iter().map(|v| v as f32).collect()
}
/// Against the sum: one channel, two, four; a sample, less than a quantum, around the size of a partition, many partitions.
#[test]
fn a_convolution_is_the_sum() {
    let d = dir("sum");
    let x = random(1, 12_000 * 2, 0.1);
    for ch in [1usize, 2, 4] {
        for n in [1usize, 2, 63, 64, 65, 1023, 1024, 1025, 2048, 2500, 7000] {
            let h: Vec<f32> = random(n as u64 + ch as u64 * 7, n * ch, 0.05).iter().enumerate().map(|(i, v)| v * (-((i / ch) as f32) / 2000.0).exp()).collect();
            let f = d.0.join(format!("{ch}-{n}.wav"));
            wav(&f, 48000, ch as u32, &h);
            let y = through(&fx(ir::KIND, &with(&[]), &f), &x, 48000);
            let want = sum(&x, &h, ch);
            let off = y.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            assert!(off < 2e-6, "{ch} channels, {n} frames: {off} beside the sum");
        }
    }
    // a response that is a sample of one is the input itself
    let f = d.0.join("one.wav");
    wav(&f, 48000, 1, &[1.0, 0.0, 0.0]);
    assert!(max_diff(&through(&fx(ir::KIND, &with(&[]), &f), &x, 48000), &x) < 1e-6);
    // and one late by a hundred samples is the input a hundred samples late
    let mut h = vec![0f32; 101];
    h[100] = 1.0;
    let f = d.0.join("late.wav");
    wav(&f, 48000, 1, &h);
    let y = through(&fx(ir::KIND, &with(&[]), &f), &x, 48000);
    assert!(max_diff(&y[200..], &x[..x.len() - 200]) < 1e-6 && peak(&y[..200]) < 1e-6);
}
/// Its settings: how much of it, how late to the sample, how wide, its filters, its length, its loudness.
#[test]
fn settings_do_what_they_say() {
    let d = dir("set");
    let x = random(2, 24_000 * 2, 0.1);
    let h: Vec<f32> = random(9, 9_600 * 2, 0.1).iter().enumerate().map(|(i, v)| v * (-((i / 2) as f32) / 2500.0).exp()).collect();
    let f = d.0.join("room.wav");
    wav(&f, 48000, 2, &h);
    let run = |set: &[(&'static str, f32)]| through(&fx(ir::KIND, &with(set), &f), &x, 48000);
    let wet = run(&[]);
    assert_eq!(run(&[("mix", 0.0)]), x, "none of it is the input, bit for bit");
    // up to a half of it, the input at full level
    for (mix, dry, w) in [(25.0f32, 1.0f32, 0.5f32), (50.0, 1.0, 1.0), (75.0, 0.5, 1.0)] {
        let y = run(&[("mix", mix)]);
        let want: Vec<f32> = x.iter().zip(&wet).map(|(a, b)| a * dry + b * w).collect();
        assert!(max_diff(&y, &want) < 2e-6, "{mix} %");
    }
    let y = run(&[("predelay", 20.0)]);
    assert!(max_diff(&y[960 * 2..], &wet[..wet.len() - 960 * 2]) < 1e-6 && peak(&y[..960 * 2]) < 1e-6, "20 ms are 960 samples");
    let y = run(&[("width", 0.0)]);
    assert!(y.chunks(2).zip(wet.chunks(2)).all(|(a, b)| (a[0] - a[1]).abs() < 1e-6 && (a[0] - (b[0] + b[1]) * 0.5).abs() < 1e-6), "mono");
    let y = run(&[("width", 200.0)]);
    assert!(y.chunks(2).zip(wet.chunks(2)).all(|(a, b)| (a[0] - (1.5 * b[0] - 0.5 * b[1])).abs() < 2e-6));
    // filters of what comes back, against themselves open
    let band = |y: &[f32], hz: f64| {
        let (mut c, mut s) = (0.0, 0.0);
        for i in 0..24_000 {
            let w = std::f64::consts::TAU * hz * i as f64 / 48000.0;
            c += y[i * 2] as f64 * w.cos();
            s += y[i * 2] as f64 * w.sin();
        }
        (c * c + s * s).sqrt()
    };
    let around = |y: &[f32], hz: f64| (0..40).map(|k| band(y, hz * (0.97 + 0.0015 * k as f64)).powi(2)).sum::<f64>().sqrt();
    let gain = |y: &[f32], hz: f64| db(around(y, hz) / around(&wet, hz));
    let y = run(&[("low_cut", 500.0)]);
    assert!((gain(&y, 125.0) + 12.3).abs() < 1.0 && (gain(&y, 500.0) + 3.0).abs() < 0.8 && gain(&y, 5000.0).abs() < 0.3, "{} {} {}", gain(&y, 125.0), gain(&y, 500.0), gain(&y, 5000.0));
    let y = run(&[("high_cut", 2000.0)]);
    assert!(gain(&y, 200.0).abs() < 0.3 && (gain(&y, 2000.0) + 3.0).abs() < 0.8 && (gain(&y, 8000.0) + 24.0).abs() < 2.5, "{} {} {}", gain(&y, 200.0), gain(&y, 2000.0), gain(&y, 8000.0));
    // as loud as it was: noise through it has the level of the noise
    let y = run(&[("normalize", 1.0)]);
    let d1 = db(rms(&y[9_600 * 2..]) / rms(&x[9_600 * 2..]));
    assert!(d1.abs() < 1.0 && db(rms(&wet[9_600 * 2..]) / rms(&x[9_600 * 2..])) > 5.0, "{d1:.2} dB");
    // half as long: it has died away by sixty decibels more at its end, and is what it was at its beginning
    let mut one = vec![0f32; 24_000 * 2];
    (one[0], one[1]) = (1.0, 1.0);
    let tail = |set: &[(&'static str, f32)]| through(&fx(ir::KIND, &with(set), &f), &one, 48000);
    let (a, b) = (tail(&[]), tail(&[("length", 50.0)]));
    let at = |y: &[f32], t: usize| db(rms(&y[t * 2..(t + 1024) * 2]));
    assert!((at(&a, 0) - at(&b, 0)).abs() < 0.2 && (at(&a, 8192) - at(&b, 8192) - 60.0 * 8.0 / 10.0).abs() < 1.0, "{} {}", at(&a, 8192), at(&b, 8192));
}
/// The file: at its own rate it is as long as it was; a timeline seeks into the middle of a room; a render waits for it and has it from its first sample;
/// without one the effect is not there.
#[test]
fn a_render_has_the_room_from_its_first_sample() {
    let d = dir("render");
    let mut h = vec![0f32; 44_100];
    (h[0], h[22_050], h[44_099]) = (0.5, 0.25, 0.125);
    let f = d.0.join("clicks.wav");
    wav(&f, 44100, 1, &h);
    let make = |path: &Path, set: &[(&'static str, f32)]| {
        let mut r = Rig::new(1);
        let mut x = vec![0f32; 48000 * 4];
        x[4800] = 1.0;
        let m = r.mono(x);
        r.clip(0, m, 0.0, 4.0, 0.0);
        r.track_mut(0).afx.push(fx(ir::KIND, &with(set), path));
        r
    };
    let y = left(&make(&f, &[]).render(0, 48000 * 4));
    // half a second and a second later, whatever the rate of the file; resampled, a click is a little wider
    for (t, want) in [(0.0, 0.5f32), (0.5, 0.25), (44_099.0 / 44_100.0, 0.125)] {
        let at = 4800 + (t * 48000.0f64).round() as usize;
        let sum: f32 = y[at - 40..at + 40].iter().sum();
        assert!((sum - want * 48.0 / 44.1 * if t == 0.0 { 1.0 } else { 1.0 }).abs() < want * 0.12, "{t} s: {sum}, not {want}");
        let top = (at - 40..at + 40).max_by(|a, b| y[*a].abs().total_cmp(&y[*b].abs())).unwrap();
        assert!(top.abs_diff(at) <= 1, "{t} s: {} samples off", top as i64 - at as i64);
    }
    // from the middle: what rang before it rings on
    let mid = left(&make(&f, &[]).render(4800 + 10_000, 48000));
    assert!(max_diff(&mid, &y[14_800..14_800 + 48000]) < 1e-5, "{}", max_diff(&mid, &y[14_800..14_800 + 48000]));
    // nothing chosen: nothing there, at any mix, and nothing wrong
    let r = make(Path::new(""), &[("mix", 40.0)]);
    let y = left(&r.render(0, 48000));
    assert!(y[4800] == 1.0 && y.iter().filter(|v| **v != 0.0).count() == 1);
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    m.render(&p, &s, 0, &mut vec![0f32; 9600 * 2], &r.assets, &RenderOpts::offline());
    assert_eq!(m.take_fault(), None);
    // a file that is not there, is none, is too long: a render says which and why
    let (text, long) = (d.0.join("words.wav"), d.0.join("long.wav"));
    std::fs::write(&text, "no sound").unwrap();
    wav(&long, 8000, 1, &vec![0.1; 8000 * 21]);
    for (path, why) in [(d.0.join("gone.wav"), "gone.wav"), (text, "words.wav"), (long, "at most 20 seconds")] {
        let r = make(&path, &[]);
        let (p, s) = r.snap();
        let mut m = Mixer::new(SR);
        let mut y = vec![0f32; 48000 * 2];
        m.render(&p, &s, 0, &mut y, &r.assets, &RenderOpts::offline());
        let e = m.take_fault().unwrap_or_else(|| panic!("{} went through", path.display()));
        assert!(e.contains(why), "{e}");
    }
    // while it plays, what cannot be read leaves the sound dry
    let r = make(&d.0.join("gone.wav"), &[("mix", 40.0)]);
    let (p, s) = r.snap();
    let mut m = Mixer::new(SR);
    let mut y = vec![0f32; 9600 * 2];
    m.render(&p, &s, 0, &mut y, &r.assets, &RenderOpts { offline: false, ..RenderOpts::default() });
    assert_eq!(y[9600], 1.0);
}
/// Another room takes the place of the one that sounds, while it sounds; none takes it away.
#[test]
fn another_room_takes_its_place() {
    let d = dir("other");
    let (a, b) = (d.0.join("a.wav"), d.0.join("b.wav"));
    wav(&a, 48000, 1, &[0.5]);
    wav(&b, 48000, 1, &[0.25]);
    let mut r = Rig::new(1);
    let m = r.mono(vec![0.5; 48000 * 4]);
    r.clip(0, m, 0.0, 4.0, 0.0);
    r.track_mut(0).afx.push(fx(ir::KIND, &with(&[]), &a));
    let mut mix = Mixer::new(SR);
    let mut level = |r: &Rig, at: i64| {
        let (p, s) = r.snap();
        let mut y = vec![0f32; 9600];
        mix.render(&p, &s, at, &mut y, &r.assets, &RenderOpts::offline());
        y[9000]
    };
    assert!((level(&r, 24000) - 0.25).abs() < 1e-4);
    r.track_mut(0).afx[0].params.set_text("ir", &b.to_string_lossy());
    assert!((level(&r, 28800) - 0.125).abs() < 1e-4);
    r.track_mut(0).afx[0].params.set_text("ir", "");
    assert!(level(&r, 33600).abs() < 1e-4);
}
/// A render waits for every response that sounds: of clips, tracks, buses, the main output, in timelines inside; not for one that is off.
#[test]
fn what_sounds_is_waited_for() {
    let room = |n: &str| vec![fx(ir::KIND, &with(&[]), Path::new(n))];
    let mut off = room("off.wav");
    off[0].enabled = false;
    let mut p = Project { next_id: 100, ..Default::default() };
    let inside = Track { id: 1, kind: TrackKind::Audio, afx: room("inside.wav"), ..Default::default() };
    p.add_sequence(Sequence { id: 2, audio: vec![Arc::new(inside)], master_fx: room("inside main.wav"), ..Default::default() });
    let clips = vec![
        Arc::new(Clip { id: 3, dur: Time::SECOND, afx: room("clip.wav"), ..Default::default() }),
        Arc::new(Clip { id: 4, kind: ClipKind::Compound, sequence: 2, start: Time::SECOND, dur: Time::SECOND, ..Default::default() }),
    ];
    let t = Track { id: 5, kind: TrackKind::Audio, clips, afx: room("track.wav"), ..Default::default() };
    let bus = Bus { id: 6, afx: [room("bus.wav"), off].concat(), ..Default::default() };
    let q = Sequence { id: 7, audio: vec![Arc::new(t)], buses: vec![Arc::new(bus)], master_fx: [room("main.wav"), room("track.wav"), room("")].concat(), ..Default::default() };
    let mut v = ir::used(&p, &q);
    v.sort();
    assert_eq!(v, ["bus.wav", "clip.wav", "inside main.wav", "inside.wav", "main.wav", "track.wav"]);
}
/// What is the same is read once and shared; who has it keeps it.
#[test]
fn a_response_is_read_once() {
    let d = dir("once");
    let f = d.0.join("a.wav");
    wav(&f, 48000, 1, &random(3, 5000, 0.1));
    let path = f.to_string_lossy().to_string();
    let (a, b) = (ir::get(&path, 48000), ir::get(&path, 48000));
    assert!(std::sync::Arc::ptr_eq(&a, &b) && !std::sync::Arc::ptr_eq(&a, &ir::get(&path, 96000)));
    a.wait();
    assert!(a.get().unwrap().is_ok());
    // another file under the same name is another response
    wav(&f, 48000, 1, &random(4, 6000, 0.1));
    assert!(!std::sync::Arc::ptr_eq(&a, &ir::get(&path, 48000)));
    // silence at its end is not a part of it
    let mut h = random(5, 1500, 0.1);
    h.resize(90_000, 0.0);
    let r = Response::new(&h, 1).unwrap();
    assert_eq!((r.frames, r.parts), (1500, 2));
}
/// An octave around a frequency, twice over (a resonance, worked out here).
fn octave(x: &[f32], hz: f64) -> Vec<f64> {
    let mut y: Vec<f64> = x.iter().map(|v| *v as f64).collect();
    let (w, q) = (std::f64::consts::TAU * hz / 48000.0, std::f64::consts::SQRT_2);
    let al = w.sin() / (2.0 * q);
    let (b, a0, a1, a2) = (al, 1.0 + al, -2.0 * w.cos(), 1.0 - al);
    for _ in 0..2 {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in &mut y {
            let o = (b * *v - b * x2 - a1 * y1 - a2 * y2) / a0;
            (x2, x1, y2, y1) = (x1, *v, y1, o);
            *v = o;
        }
    }
    y
}
/// The algorithmic reverb: the time in which it falls by sixty decibels (from the slope of its energy, Schroeder, in the octaves of 500 and 1000 Hz, as
/// rooms are measured) is the one that is set.
#[test]
fn a_reverb_dies_away_in_its_time() {
    let mut bad = 0;
    for space in ["room", "chamber", "hall", "plate", "cathedral", "spring"] {
        for decay in [0.6f32, 1.6, 3.0, 6.0] {
            let mut e = fx("reverb", &[("mix", 100.0), ("decay", decay), ("predelay", 0.0), ("damping", 20000.0), ("low_cut", 20.0), ("high_cut", 20000.0), ("early", 0.0)], Path::new(""));
            e.params.set_json(schemas::audio_fx("reverb").unwrap(), "space", &space.into(), None).unwrap();
            let n = (48000.0 * (decay * 1.3 + 0.5)) as usize;
            let mut x = vec![0f32; n * 2];
            for (i, v) in random(8, 960, 0.3).into_iter().enumerate() {
                (x[i * 2], x[i * 2 + 1]) = (v, v);
            }
            let y = through(&e, &x, 48000);
            let mut all = vec![];
            for hz in [500.0, 1000.0] {
                let (l, r) = (octave(&left(&y), hz), octave(&right(&y), hz));
                // energy from each time on
                let mut rest: Vec<f64> = l.iter().zip(&r).map(|(a, b)| a * a + b * b).collect();
                for i in (0..n - 1).rev() {
                    rest[i] += rest[i + 1];
                }
                let when = |d: f64| rest.iter().position(|e| 10.0 * (e / rest[0]).log10() < -d).unwrap() as f64 / 48000.0;
                // the slope between −5 and −35 dB (T30)
                all.push((when(35.0) - when(5.0)) * 2.0);
            }
            let t = (all[0] + all[1]) * 0.5;
            println!("{space} {decay}: {t:.3} ({:.1} %)", (t / decay as f64 - 1.0) * 100.0);
            bad += ((t / decay as f64 - 1.0).abs() >= 0.05) as usize;
        }
    }
    assert_eq!(bad, 0);
}
