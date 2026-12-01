//! Original music: an arranger plus a small software studio (pads, bass, plucks, felt piano, lead, drums, effects, reverb, delay, master bus).
use super::dsp::*;
use super::sfx;
use crate::math::*;
use serde::Serialize;

#[derive(Clone, Debug)]
pub struct Spec { pub mood: String, pub bpm: f32, pub secs: f32, pub seed: u64 }
#[derive(Clone, Debug, Serialize)]
pub struct Info { pub mood: String, pub bpm: f32, pub key: String, pub seconds: f64, pub beats: usize, pub first_beat: f64, pub beat_seconds: f64, pub bars: usize, pub sections: Vec<(String, f64)>, pub lufs: f64, pub true_peak_db: f32 }

struct Mood { key: f32, minor: bool, name: &'static str, prog: &'static [[i32; 4]], arp: f32, four: bool, taiko: bool, piano: f32, drums: f32, lead: f32, pad: f32, swing: f32, bright: f32 }
fn mood(m: &str) -> Mood {
    match m {
        // degrees are semitones from the tonic of each chord root; third and colour notes are chosen by the voicer
        "electronic" => Mood { key: 45.0, minor: true, name: "A minor", prog: &[[0, 8, 3, 10], [0, 8, 5, 10]], arp: 1.0, four: true, taiko: false, piano: 0.5, drums: 1.0, lead: 0.8, pad: 0.8, swing: 0.0, bright: 1.1 },
        "calm" => Mood { key: 41.0, minor: false, name: "F major", prog: &[[0, 9, 5, 7], [0, 4, 5, 5]], arp: 0.35, four: false, taiko: false, piano: 1.2, drums: 0.0, lead: 0.5, pad: 1.0, swing: 0.0, bright: 0.7 },
        "travel" => Mood { key: 43.0, minor: false, name: "G major", prog: &[[0, 7, 9, 5], [9, 5, 0, 7]], arp: 0.9, four: true, taiko: false, piano: 0.9, drums: 0.8, lead: 0.7, pad: 0.8, swing: 0.06, bright: 1.0 },
        _ => Mood { key: 38.0, minor: true, name: "D minor", prog: &[[0, 8, 3, 10], [0, 5, 8, 7]], arp: 0.7, four: false, taiko: true, piano: 0.8, drums: 0.9, lead: 0.8, pad: 1.1, swing: 0.0, bright: 0.9 },
    }
}
/// Diatonic chord tones above a root (semitones from tonic), as midi numbers.
fn chord(m: &Mood, root: i32) -> [f32; 5] {
    let scale: &[i32] = if m.minor { &[0, 2, 3, 5, 7, 8, 10] } else { &[0, 2, 4, 5, 7, 9, 11] };
    let k = scale.iter().position(|s| *s == root.rem_euclid(12)).unwrap_or(0);
    let deg = |i: usize| m.key + (scale[(k + i) % 7] + 12 * ((k + i) / 7) as i32) as f32;
    [deg(0), deg(2), deg(4), deg(6), deg(8)]
}
struct Sect { name: &'static str, bars: usize, pad: f32, bass: u32, arp: f32, piano: f32, drums: u32, lead: f32 }
fn arrange(bars: usize, m: &Mood) -> Vec<Sect> {
    let mut left = bars;
    let mut take = |f: f32, min: usize| { let n = (((bars as f32 * f) / 4.0).round() as usize * 4).max(min).min(left); left -= n; n };
    let (i, a, b, c, d) = (take(0.14, 4), take(0.22, 4), take(0.12, 4), take(0.24, 4), take(0.10, 4));
    let e = left;
    let _ = m;
    [
        Sect { name: "intro", bars: i, pad: 0.55, bass: 0, arp: 0.0, piano: 1.0, drums: 0, lead: 0.0 },
        Sect { name: "theme", bars: a, pad: 0.8, bass: 1, arp: 0.6, piano: 0.7, drums: 1, lead: 0.5 },
        Sect { name: "build", bars: b, pad: 0.9, bass: 1, arp: 0.9, piano: 0.2, drums: 2, lead: 0.0 },
        Sect { name: "drop", bars: c, pad: 1.0, bass: 2, arp: 1.0, piano: 0.4, drums: 3, lead: 1.0 },
        Sect { name: "break", bars: d, pad: 0.7, bass: 0, arp: 0.25, piano: 1.0, drums: 0, lead: 0.6 },
        Sect { name: "finale", bars: e, pad: 1.0, bass: 2, arp: 1.0, piano: 0.6, drums: 3, lead: 1.0 },
    ].into_iter().filter(|s| s.bars > 0).collect()
}
fn pad_note(b: &mut Buf, t0: f32, hold: f32, n: f32, amp: f32, cut: f32, rng: &mut Rng) {
    let f = midi(n);
    let mut v: Vec<(f32, f32, f32)> = (0..6).map(|k| (rng.f(), f * 2f32.powf((k as f32 - 2.5) * 0.045 / 12.0 * 2.0 + rng.range(-0.02, 0.02) / 12.0), -1.0 + 0.4 * k as f32)).collect();
    let mut fl = [Svf::default(); 2];
    let (s0, len) = ((t0 * SR) as usize, ((hold + 2.4) * SR) as usize);
    let lfo = rng.f() * 9.0;
    for i in 0..len {
        if s0 + i >= b.len() { break }
        let t = i as f32 / SR;
        let e = adsr(t, hold, 0.55, 1.5, 0.8, 0.75);
        let (mut l, mut r) = (0.0, 0.0);
        for (p, fr, pan) in v.iter_mut() { let dt = *fr / SR; *p = (*p + dt).fract(); let s = saw(*p, dt); l += s * (1.0 - *pan).sqrt(); r += s * (1.0 + *pan).sqrt() }
        let c = cut * (0.75 + 0.35 * wobble(t * 0.35 + lfo, 5)) * (0.6 + 0.4 * e);
        b.add(s0 + i, fl[0].lp(l, c, 0.75) * e * amp * 0.040, fl[1].lp(r, c, 0.75) * e * amp * 0.040);
    }
}
fn bass_note(b: &mut Buf, t0: f32, hold: f32, n: f32, amp: f32, drive: f32) {
    let f = midi(n);
    let (mut p, mut p2) = (0f32, 0f32);
    let mut fl = Svf::default();
    let s0 = (t0 * SR) as usize;
    for i in 0..((hold + 0.25) * SR) as usize { let t = i as f32 / SR; let e = adsr(t, hold, 0.006, 0.25, 0.7, 0.06); p = (p + f / SR).fract(); p2 = (p2 + f * 1.004 / SR).fract(); let sub = (p * TAU).sin(); let g = fl.lp(saw(p, f / SR) + saw(p2, f * 1.004 / SR), 90.0 + drive * 900.0 * (0.25 + 0.75 * (-t / 0.14).exp()), 0.9); let v = ((sub * 0.9 + g * 0.35) * 1.3).tanh() * e * amp * 0.30; b.add(s0 + i, v, v) }
}
fn pluck(b: &mut Buf, t0: f32, n: f32, amp: f32, pan: f32, bright: f32, rng: &mut Rng) {
    let f = midi(n);
    let s0 = (t0 * SR) as usize;
    let (mut p, mut q) = (0f32, 0f32);
    let det = 1.0 + rng.range(-0.0012, 0.0012);
    for i in 0..(0.9 * SR) as usize { let t = i as f32 / SR; q += f * 2.0 * det / SR; p += f / SR; let idx = (2.4 * bright * (-t / 0.07).exp() + 0.25) * (0.5 + 0.5 * amp); let e = (t / 0.0015).min(1.0) * (-t / 0.22).exp(); let v = ((p * TAU + idx * (q * TAU).sin()).sin() * 0.8 + (p * 0.5 * TAU).sin() * 0.25) * e * amp * 0.16; b.pan(s0 + i, v, pan) }
}
fn felt(b: &mut Buf, t0: f32, n: f32, amp: f32, rng: &mut Rng) {
    let f = midi(n);
    let s0 = (t0 * SR) as usize;
    let pan = ((n - 64.0) / 30.0).clamp(-0.5, 0.5);
    let len = 3.2f32;
    let mut lp = OnePole::default();
    let ph: Vec<f32> = (0..7).map(|_| rng.f() * TAU).collect();
    for i in 0..(len * SR) as usize {
        let t = i as f32 / SR;
        let mut v = 0.0;
        for k in 1..=7 { let kf = k as f32; let fr = f * kf * (1.0 + 0.00035 * kf * kf).sqrt(); if fr > 9000.0 { break } v += (TAU * fr * t + ph[k - 1]).sin() * (1.0 / kf.powf(1.55)) * (-t / (2.0 / kf.powf(0.75)) / (440.0 / f).powf(0.35)).exp() }
        let th = lp.lp(rng.f() * 2.0 - 1.0, 900.0) * (-t / 0.012).exp() * 0.35;
        b.pan(s0 + i, (v * (t / 0.006).min(1.0) + th) * amp * 0.16 * ((len - t) / 0.3).clamp(0.0, 1.0), pan);
    }
}
fn lead_note(b: &mut Buf, t0: f32, hold: f32, n: f32, from: f32, amp: f32) {
    let s0 = (t0 * SR) as usize;
    let mut p = [0f32; 3];
    let mut fl = Svf::default();
    for i in 0..((hold + 0.6) * SR) as usize { let t = i as f32 / SR; let g = n + (from - n) * (-t / 0.035).exp(); let vib = (t / 0.5).min(1.0) * 0.14 * (TAU * 5.1 * t).sin(); let f = midi(g + vib); let mut v = 0.0; for (k, q) in p.iter_mut().enumerate() { *q = (*q + f * (1.0 + 0.003 * (k as f32 - 1.0)) / SR).fract(); let tri = 4.0 * (*q - 0.5).abs() - 1.0; v += tri } let e = adsr(t, hold, 0.05, 0.5, 0.75, 0.18); let v = fl.lp(v, 1600.0 + 1400.0 * e, 0.8) * e * amp * 0.07; b.add(s0 + i, v, v) }
}
fn kick(b: &mut Buf, t0: f32, amp: f32) { let s0 = (t0 * SR) as usize; let mut p = 0f32; for i in 0..(0.42 * SR) as usize { let t = i as f32 / SR; let f = 46.0 + 130.0 * (-t / 0.024).exp(); p += f / SR; let v = ((p * TAU).sin() * 1.5).tanh() * (-t / 0.15).exp() + (TAU * 2600.0 * t).sin() * (-t / 0.0016).exp() * 0.22; b.add(s0 + i, v * amp * 0.62, v * amp * 0.62) } }
fn snare(b: &mut Buf, t0: f32, amp: f32, rng: &mut Rng) { let s0 = (t0 * SR) as usize; let mut f = [Svf::default(); 2]; for i in 0..(0.35 * SR) as usize { let t = i as f32 / SR; let n = rng.f() * 2.0 - 1.0; let clap = ((t * 95.0).fract() * -6.0).exp() * if t < 0.03 { 1.0 } else { 0.0 } + (-t / 0.09).exp() * if t >= 0.03 { 1.0 } else { 0.0 }; let v = f[0].bp(n, 1900.0, 0.7) * clap * 0.9 + f[1].hp(n, 5200.0, 0.7) * (-t / 0.05).exp() * 0.18 + (TAU * 185.0 * t).sin() * (-t / 0.05).exp() * 0.35; b.pan(s0 + i, v * amp * 0.36, 0.05) } }
fn hat(b: &mut Buf, t0: f32, amp: f32, open: bool, pan: f32, rng: &mut Rng) { let s0 = (t0 * SR) as usize; let mut f = [Svf::default(); 2]; let d = if open { 0.13 } else { 0.028 }; for i in 0..(d * 5.0 * SR) as usize { let t = i as f32 / SR; let n = rng.f() * 2.0 - 1.0; let m = ((TAU * 5127.0 * t).sin() * (TAU * 7411.0 * t).sin()) * 0.4; let x = f[0].hp(n + m, 7200.0, 0.8); let v = f[1].lp(x, 15000.0, 0.7) * (-t / d).exp(); b.pan(s0 + i, v * amp * 0.11, pan) } }
fn taiko(b: &mut Buf, t0: f32, amp: f32, tune: f32, pan: f32, rng: &mut Rng) { let s0 = (t0 * SR) as usize; let mut p = 0f32; let mut f = Svf::default(); for i in 0..(0.9 * SR) as usize { let t = i as f32 / SR; let fr = tune * (1.0 + 0.55 * (-t / 0.03).exp()); p += fr / SR; let n = rng.f() * 2.0 - 1.0; let v = ((p * TAU).sin() + 0.4 * (p * 1.59 * TAU).sin() * (-t / 0.12).exp()) * (-t / 0.28).exp() + f.lp(n, 1100.0, 0.8) * (-t / 0.035).exp() * 0.8; b.pan(s0 + i, (v * 1.2).tanh() * amp * 0.5, pan) } }

/// Render a track; the first beat is at t = 0 and beats are exactly 60/bpm apart.
pub fn render(s: &Spec) -> (Buf, Info) {
    let m = mood(&s.mood);
    let spb = 60.0 / s.bpm;
    let bar = spb * 4.0;
    let bars = ((s.secs / bar).round() as usize).max(8);
    let secs = bars as f64 * bar as f64 + 3.0;
    let mut rng = Rng::new(s.seed ^ 0x3051C);
    let sects = arrange(bars, &m);
    let n = (secs * SR as f64) as usize;
    let mk = || Buf::new(n);
    let (mut pad, mut bass, mut arp, mut keys, mut lead, mut drums, mut fx) = (mk(), mk(), mk(), mk(), mk(), mk(), mk());
    let mut kicks: Vec<f32> = vec![];
    let mut b0 = 0usize;
    let mut sections = vec![];
    let prog = m.prog[rng.below(m.prog.len() as u32) as usize];
    // arpeggio pattern and a melodic motif, fixed for the whole piece
    let pat: Vec<usize> = (0..16).map(|k| [0, 2, 4, 3, 1, 2, 4, 2][(k + rng.below(2) as usize) % 8]).collect();
    let motif: Vec<(f32, f32, usize)> = { let mut v = vec![]; let mut t = 0.0; while t < 8.0 { let d = [0.5f32, 1.0, 1.0, 1.5, 2.0][rng.below(5) as usize].min(8.0 - t); if rng.f() < 0.82 { v.push((t, d, rng.below(5) as usize)) } t += d } v };
    for (si, sc) in sects.iter().enumerate() {
        let t_sec = b0 as f32 * bar;
        sections.push((sc.name.to_string(), t_sec as f64));
        for q in 0..sc.bars {
            let t0 = (b0 + q) as f32 * bar;
            let ch = chord(&m, prog[(b0 + q) % 4]);
            let last = q + 1 == sc.bars;
            let prog_in = q as f32 / sc.bars.max(1) as f32;
            let cut = (420.0 + 1500.0 * sc.pad * if sc.name == "build" { 0.4 + 1.4 * prog_in } else { 1.0 }) * m.bright;
            for (k, off) in [(0usize, 12.0f32), (1, 12.0), (2, 12.0), (3, 12.0), (4, 0.0)] { pad_note(&mut pad, t0, bar * 0.98, ch[k] + off, sc.pad * m.pad * if k == 4 { 0.7 } else { 1.0 }, cut, &mut rng) }
            match sc.bass {
                1 => bass_note(&mut bass, t0, bar * 0.95, ch[0] - 12.0 + if ch[0] < 43.0 { 12.0 } else { 0.0 }, 0.8, 0.15),
                2 => for e in 0..8 { let r = if e % 2 == 0 && m.four { 0.35 } else { 1.0 }; bass_note(&mut bass, t0 + e as f32 * spb * 0.5, spb * 0.42, ch[0] - 12.0 + if ch[0] < 43.0 { 12.0 } else { 0.0 } + if e == 7 && q % 2 == 1 { 12.0 } else { 0.0 }, r, 0.75) },
                _ => {}
            }
            if sc.arp * m.arp > 0.02 { for e in 0..16 { let sw = if e % 2 == 1 { m.swing * spb * 0.25 } else { 0.0 }; let acc = if e % 4 == 0 { 1.0 } else { 0.62 + 0.25 * rng.f() }; if rng.f() < 0.92 { pluck(&mut arp, t0 + e as f32 * spb * 0.25 + sw, ch[pat[e]] + 24.0 + if (e / 8 + q) % 2 == 1 && e % 8 > 5 { 12.0 } else { 0.0 }, sc.arp * m.arp * acc * if sc.name == "build" { 0.5 + 0.5 * prog_in } else { 1.0 }, -0.5 + (e % 4) as f32 * 0.33, m.bright * (0.6 + 0.6 * sc.arp), &mut rng) } } }
            if sc.piano * m.piano > 0.02 {
                let a = sc.piano * m.piano;
                for (k, d) in [(0usize, 0.0f32), (2, 0.010), (3, 0.022)] { felt(&mut keys, t0 + d, ch[k] + 12.0, a * 0.65, &mut rng) }
                for e in [1.5f32, 2.5, 3.0] { if rng.f() < 0.7 { felt(&mut keys, t0 + e * spb, ch[1 + rng.below(4) as usize] + 24.0, a * rng.range(0.45, 0.8), &mut rng) } }
            }
            if sc.lead * m.lead > 0.02 && q % 2 == 0 && q + 1 < sc.bars {
                let mut prev = ch[2] + 24.0;
                for (t, d, k) in &motif { let c2 = chord(&m, prog[(b0 + q + (*t / 4.0) as usize) % 4]); let note = c2[*k] + if c2[*k] > 60.0 { 12.0 } else { 24.0 }; lead_note(&mut lead, t0 + t * spb, d * spb * 0.9, note, prev, sc.lead * m.lead * 0.9); prev = note }
            }
            // drums
            if m.drums > 0.0 && sc.drums > 0 {
                for b in 0..4 {
                    let t = t0 + b as f32 * spb;
                    let heavy = sc.drums == 3;
                    let k_on = match sc.drums { 1 => b == 0 || (b == 2 && !m.taiko), 2 => true, _ => m.four || b == 0 || b == 2 };
                    if k_on && !(sc.name == "build" && last && b == 3) { kick(&mut drums, t, m.drums * if heavy { 1.0 } else { 0.75 }); kicks.push(t) }
                    if b % 2 == 1 && sc.drums != 2 { snare(&mut drums, t, m.drums * if heavy { 1.0 } else { 0.6 }, &mut rng) }
                    for e in 0..4 { let a = match (sc.drums, e) { (1, 2) => 0.7, (2, 2) => 0.8, (3, 0) => 0.45, (3, 2) => 1.0, (3, _) => 0.5, _ => 0.0 }; if a > 0.0 { let sw = if e % 2 == 1 { m.swing * spb * 0.25 } else { 0.0 }; hat(&mut drums, t + e as f32 * spb * 0.25 + sw, a * m.drums * rng.range(0.75, 1.0), e == 2 && heavy && b % 2 == 1, 0.25, &mut rng) } }
                    if m.taiko { let hits: &[(f32, f32)] = if heavy { &[(0.0, 1.0), (0.75, 0.55), (0.5, 0.35)] } else { &[(0.0, 0.7)] }; for (o, a) in hits { if rng.f() < 0.85 { taiko(&mut drums, t + o * spb, a * m.drums * if b == 0 { 1.0 } else { 0.6 }, if b % 2 == 0 { 62.0 } else { 84.0 }, rng.range(-0.35, 0.35), &mut rng) } } }
                }
                if sc.name == "build" && q + 2 >= sc.bars { let div = if last { 8 } else { 4 }; for e in 0..div * 2 { snare(&mut drums, t0 + e as f32 * bar / (div * 2) as f32, 0.25 + 0.5 * (e as f32 / (div * 2) as f32) * if last { 1.2 } else { 0.7 }, &mut rng) } }
            }
        }
        // transitions
        if matches!(sc.name, "drop" | "finale") { let im = sfx::make("impact", s.seed + si as u64); place(&mut fx, &im, t_sec, 0.55); let r = sfx::make("riser", s.seed + 9); place(&mut fx, &r, t_sec - 4.0, 0.30) }
        if si > 0 { let w = sfx::make("whoosh", s.seed + 31 + si as u64); place(&mut fx, &w, t_sec - 0.75, 0.20) }
        b0 += sc.bars;
    }
    // side-chain from the kick
    let mut duck = vec![1f32; n];
    for k in &kicks { let s0 = (*k * SR) as usize; for i in 0..(0.32 * SR) as usize { if s0 + i < n { let u = i as f32 / (0.32 * SR); let g = 1.0 - (1.0 - u).powf(1.6) * 0.62 * m.drums.min(1.0); duck[s0 + i] = duck[s0 + i].min(g) } } }
    for b in [&mut pad, &mut bass, &mut arp] { b.map(|i, l, r| (l * duck[i], r * duck[i])) }
    let echo = ping_pong(&arp, spb * 0.75, 0.42, 300.0, 4200.0);
    let echo2 = ping_pong(&lead, spb * 1.5, 0.38, 350.0, 3600.0);
    let mut send = Buf::new(n);
    for (b, g) in [(&pad, 0.30), (&arp, 0.35), (&echo, 0.35), (&keys, 0.45), (&lead, 0.45), (&drums, 0.06), (&echo2, 0.3)] { send.mix(b, g) }
    let wet = reverb(&send, 3.4, 5200.0, 0.028, 1.35, s.seed);
    let mut mix = Buf::new(n);
    for (b, g) in [(&pad, 1.0f32), (&bass, 0.85), (&arp, 0.95), (&echo, 0.42), (&keys, 1.05), (&lead, 1.0), (&echo2, 0.35), (&drums, 1.0), (&fx, 1.0), (&wet, 0.95)] { mix.mix(b, g) }
    // bus: low cut, gentle high shelf, glue compression, tape-like saturation
    let mut hp = [Svf::default(); 2];
    let mut sh = [OnePole::default(); 2];
    let mut env = 0f32;
    mix.map(|_, l, r| {
        let (l, r) = (hp[0].hp(l, 28.0, 0.7), hp[1].hp(r, 28.0, 0.7));
        let (l, r) = (l + 0.18 * (l - sh[0].lp(l, 6500.0)), r + 0.18 * (r - sh[1].lp(r, 6500.0)));
        let p = l.abs().max(r.abs());
        let c = if p > env { 0.0035 } else { 0.00008 };
        env += (p - env) * c;
        let over = (env / 0.28).max(1.0);
        let g = over.powf(-0.42);
        ((l * g * 1.25).tanh() / 1.1, (r * g * 1.25).tanh() / 1.1)
    });
    mix.fade(0.002, 2.6);
    let (l, tp) = master(&mut mix, -14.0, -1.0);
    let info = Info { mood: s.mood.clone(), bpm: s.bpm, key: m.name.into(), seconds: mix.len() as f64 / SR as f64, beats: bars * 4, first_beat: 0.0, beat_seconds: spb as f64, bars, sections, lufs: l, true_peak_db: tp };
    (mix, info)
}
fn place(b: &mut Buf, s: &Buf, t: f32, g: f32) { let o = (t * SR) as i64; for i in 0..s.len() { let k = o + i as i64; if k >= 0 { b.add(k as usize, s.l[i] * g, s.r[i] * g) } } }
