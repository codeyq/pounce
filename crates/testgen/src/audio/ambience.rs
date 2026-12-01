//! Location sound: wind, sea, birds, city, rain, car, insects, forest, waterfall, room tone.
use super::dsp::*;
use crate::math::*;

struct St { n: [Pink; 2], f: [[Svf; 4]; 2] }
impl St { fn new() -> St { St { n: [Pink::default(), Pink::default()], f: [[Svf::default(); 4]; 2] } } }
/// Stereo band of noise: `f` gives (centre Hz, q, gain) per sample and channel.
fn noise_bed(b: &mut Buf, seed: u64, g: f32, f: impl Fn(f32, usize) -> (f32, f32, f32)) {
    let mut s = St::new();
    let mut r = [Rng::new(seed), Rng::new(seed ^ 0xABCD)];
    for i in 0..b.len() {
        let t = i as f32 / SR;
        let mut o = [0f32; 2];
        for c in 0..2 { let x = s.n[c].next(&mut r[c]); let (fc, q, a) = f(t, c); o[c] = s.f[c][0].bp(x, fc, q) * a * g }
        b.add(i, o[0], o[1]);
    }
}
fn low_bed(b: &mut Buf, seed: u64, g: f32, f: impl Fn(f32, usize) -> (f32, f32)) {
    let mut s = St::new();
    let mut r = [Rng::new(seed), Rng::new(seed ^ 0x1234)];
    for i in 0..b.len() {
        let t = i as f32 / SR;
        let mut o = [0f32; 2];
        for c in 0..2 { let x = s.n[c].next(&mut r[c]); let (fc, a) = f(t, c); let y = s.f[c][0].lp(x, fc, 0.7); o[c] = s.f[c][1].lp(y, fc, 0.7) * a * g }
        b.add(i, o[0], o[1]);
    }
}
fn high_bed(b: &mut Buf, seed: u64, g: f32, hz: f32, f: impl Fn(f32, usize) -> f32) {
    let mut s = St::new();
    let mut r = [Rng::new(seed), Rng::new(seed ^ 0x77)];
    for i in 0..b.len() { let t = i as f32 / SR; let mut o = [0f32; 2]; for c in 0..2 { let x = r[c].f() * 2.0 - 1.0; o[c] = s.f[c][0].hp(x, hz, 0.7) * f(t, c) * g } b.add(i, o[0], o[1]) }
}
pub fn wind(b: &mut Buf, seed: u32, g: f32) {
    let gust = move |t: f32| (0.55 + 0.5 * wobble_fbm(t * 0.22, seed)).clamp(0.08, 1.2);
    low_bed(b, seed as u64, 1.6 * g, move |t, c| (180.0 + 160.0 * gust(t + c as f32 * 0.13), gust(t) * gust(t)));
    noise_bed(b, seed as u64 + 1, 0.9 * g, move |t, c| { let u = gust(t + 0.2 * c as f32); (320.0 + 420.0 * u, 1.6, u * u) });
    noise_bed(b, seed as u64 + 2, 0.22 * g, move |t, c| { let u = gust(t * 1.3 + 5.0 + 0.1 * c as f32); (900.0 + 900.0 * u, 5.0, u * u * u) });
}
fn sea(b: &mut Buf, seed: u32, g: f32) {
    let secs = b.len() as f32 / SR;
    let mut rng = Rng::new(seed as u64);
    low_bed(b, seed as u64, 0.9 * g, |t, c| (120.0, 0.8 + 0.4 * wobble(t * 0.3 + c as f32, seed)));
    noise_bed(b, seed as u64 + 9, 0.35 * g, |t, c| (700.0, 0.5, 0.7 + 0.4 * wobble(t * 0.25 + c as f32 * 0.3, seed ^ 3)));
    let mut t0 = -3.0;
    while t0 < secs {
        let (amp, pan, len) = (rng.range(0.5, 1.0), rng.range(-0.6, 0.6), rng.range(5.0, 8.0));
        let mut f = [Svf::default(); 2];
        let mut r = Rng::new(rng.u64());
        let n = (len * SR) as usize;
        for i in 0..n {
            let t = i as f32 / SR;
            let u = t / len;
            let env = if u < 0.30 { (u / 0.30).powf(2.2) } else { (-(u - 0.30) * 5.2).exp() };
            let fc = if u < 0.30 { 300.0 + 2200.0 * (u / 0.30).powi(2) } else { 2500.0 + 1800.0 * (-(u - 0.30) * 6.0).exp() };
            let x = f[0].lp(r.f() * 2.0 - 1.0, fc, 0.6);
            let x = x - 0.0 * f[1].lp(x, 80.0, 0.7);
            let k = (t0 * SR) as i64 + i as i64;
            if k >= 0 { b.pan(k as usize, x * env * amp * 0.28 * g, pan * (1.0 - u)) }
        }
        t0 += rng.range(3.2, 5.5);
    }
}
fn birds(b: &mut Buf, seed: u32, g: f32, density: f32) {
    let secs = b.len() as f32 / SR;
    let mut rng = Rng::new(seed as u64 ^ 0xB1BD);
    let mut dry = Buf::new(b.len());
    let mut t0 = rng.range(0.2, 1.0);
    while t0 < secs {
        let (f0, pan, amp, kind) = (rng.range(2300.0, 5200.0), rng.range(-0.9, 0.9), rng.range(0.15, 1.0).powi(2), rng.below(3));
        let notes = 2 + rng.below(6);
        let mut t = t0;
        for k in 0..notes {
            let d = rng.range(0.04, 0.13);
            let (a, c) = match kind { 0 => (1.0 + rng.range(-0.1, 0.35), rng.range(-0.3, 0.3)), 1 => (if k % 2 == 0 { 1.0 } else { 1.28 }, 0.05), _ => (1.0 + 0.06 * k as f32, -0.25) };
            let mut ph = 0.0f32;
            for i in 0..(d * SR) as usize { let u = i as f32 / (d * SR); let trill = if kind == 2 { 1.0 + 0.05 * (u * d * TAU * 34.0).sin() } else { 1.0 }; let f = f0 * a * (1.0 + c * u) * trill; ph += f / SR; let e = (u * std::f32::consts::PI).sin().powf(0.7); dry.pan((t * SR) as usize + i, ((ph * TAU).sin() + 0.18 * (ph * 2.0 * TAU).sin()) * e * amp * 0.06 * g, pan) }
            t += d + rng.range(0.02, 0.09);
        }
        t0 = t + rng.range(0.4, 2.4) / density;
    }
    let wet = reverb(&dry, 2.2, 5200.0, 0.02, 1.2, seed as u64);
    b.mix(&dry, 0.8);
    b.mix(&wet, 0.5);
}
fn crickets(b: &mut Buf, seed: u32, g: f32) {
    let mut rng = Rng::new(seed as u64 ^ 0xC1C);
    for _ in 0..9 {
        let (f, rate, pan, amp, ph) = (rng.range(3600.0, 5200.0), rng.range(1.6, 3.1), rng.range(-1.0, 1.0), rng.range(0.1, 1.0).powi(2), rng.f());
        for i in 0..b.len() { let t = i as f32 / SR; let u = (t * rate + ph).fract(); let burst = if u < 0.42 { ((u / 0.42 * 4.0).fract() * std::f32::consts::PI).sin().max(0.0) } else { 0.0 }; if burst > 0.0 { let v = (TAU * f * t).sin() * burst * amp * 0.020 * g * (0.8 + 0.3 * wobble(t * 0.2 + ph * 9.0, seed)); b.pan(i, v, pan) } }
    }
}
fn rain(b: &mut Buf, seed: u32, g: f32) {
    high_bed(b, seed as u64 + 40, 0.05 * g, 1800.0, |t, c| 0.8 + 0.2 * wobble(t * 0.4 + c as f32, seed));
    let mut rng = Rng::new(seed as u64 ^ 0x4A1);
    let n = (b.len() as f32 / SR * 130.0) as usize;
    for _ in 0..n { let at = (rng.f() * b.len() as f32) as usize; let (f, a, p) = (rng.range(1500.0, 7000.0), rng.f().powi(4) * 0.10 * g, rng.range(-1.0, 1.0)); let d = rng.range(60.0, 260.0); for i in 0..(d * 5.0) as usize { b.pan(at + i, (TAU * f * i as f32 / SR).sin() * a * (-(i as f32) / d).exp(), p) } }
}
/// Vehicle pass-bys.
fn traffic(b: &mut Buf, seed: u32, g: f32, every: f32, wet: bool) {
    let secs = b.len() as f32 / SR;
    let mut rng = Rng::new(seed as u64 ^ 0x7F);
    let mut t0 = rng.range(-2.0, 1.0);
    while t0 < secs {
        let (len, dir, amp) = (rng.range(3.0, 5.5), if rng.f() < 0.5 { -1.0 } else { 1.0 }, rng.range(0.4, 1.0));
        let mut f = [Svf::default(); 3];
        let mut r = Rng::new(rng.u64());
        let mut p = Pink::default();
        for i in 0..(len * SR) as usize {
            let u = i as f32 / (len * SR);
            let x = (u - 0.5) * 2.0;
            let d = (x * x * 14.0 + 1.0).sqrt();
            let env = 1.0 / (d * d).powf(0.7) * (u * std::f32::consts::PI).sin().min(1.0);
            let n = p.next(&mut r);
            let dop = 1.0 - 0.12 * x / d * 2.0;
            let tone = f[0].bp(n, 260.0 * dop, 0.8) * 1.3 + f[1].lp(n, 110.0, 0.8) * 0.8 + f[2].bp(n, if wet { 2600.0 } else { 1100.0 } * dop, 0.6) * if wet { 0.9 } else { 0.35 };
            let k = (t0 * SR) as i64 + i as i64;
            if k >= 0 { b.pan(k as usize, tone * env * amp * 0.5 * g, x * dir * 0.9) }
        }
        t0 += rng.range(0.6, 1.4) * every;
    }
}
fn steps(b: &mut Buf, seed: u32, g: f32, rate: f32, kind: u32) {
    let secs = b.len() as f32 / SR;
    let mut rng = Rng::new(seed as u64 ^ 0x57E9);
    let mut t = 0.3;
    let mut left = true;
    while t < secs {
        let a = rng.range(0.7, 1.0) * g;
        let mut f = [Svf::default(); 2];
        let (fc, q, tail) = match kind { 0 => (rng.range(900.0, 1500.0), 0.7, 0.07), 1 => (rng.range(2200.0, 3400.0), 0.6, 0.11), _ => (rng.range(400.0, 700.0), 0.8, 0.09) };
        for (dt, k) in [(0.0f32, 1.0f32), (0.085, 0.6)] {
            for i in 0..(tail * 4.0 * SR) as usize { let u = i as f32 / SR; let n = rng.f() * 2.0 - 1.0; let e = (u / 0.004).min(1.0) * (-u / tail).exp(); let v = f[0].bp(n, fc, q) * e + (TAU * 75.0 * u).sin() * (-u / 0.02).exp() * 0.35; b.pan(((t + dt) * SR) as usize + i, v * a * k * 0.14, if left { -0.15 } else { 0.15 }) }
        }
        left = !left;
        t += rate * rng.range(0.96, 1.05);
    }
}
fn car(b: &mut Buf, seed: u32, g: f32) {
    low_bed(b, seed as u64, 2.2 * g, |t, c| (140.0, 0.9 + 0.2 * wobble(t * 0.8 + c as f32, seed)));
    noise_bed(b, seed as u64 + 3, 0.5 * g, |t, c| (850.0 + 120.0 * wobble(t * 0.5, seed), 0.6, 0.8 + 0.2 * wobble(t * 1.7 + c as f32 * 3.0, seed ^ 7)));
    let mut ph = 0.0f32;
    for i in 0..b.len() { let t = i as f32 / SR; let f = 74.0 * (1.0 + 0.012 * wobble(t * 0.35, seed ^ 5)); ph += f / SR; let v = ((ph * TAU).sin() * 0.5 + (ph * 2.0 * TAU).sin() * 0.3 + (ph * 3.0 * TAU + 1.0).sin() * 0.14) * 0.035 * g; b.add(i, v, v * 0.96) }
    let mut t = 0.4;
    while t < b.len() as f32 / SR { for (dt, a) in [(0.0, 1.0), (0.10, 0.8)] { for i in 0..4000 { let u = i as f32 / SR; b.pan(((t + dt) * SR) as usize + i, (TAU * 62.0 * u).sin() * (-u / 0.03).exp() * 0.10 * a * g, 0.0) } } t += 1.67 }
}
pub fn clap(b: &mut Buf, at: f32, g: f32) {
    let mut rng = Rng::new(77);
    let mut f = Svf::default();
    let mut dry = Buf::new(b.len());
    for (dt, a) in [(0.0f32, 0.7f32), (0.0007, 1.0)] { for i in 0..2400 { let u = i as f32 / SR; let n = rng.f() * 2.0 - 1.0; let v = f.bp(n, 1650.0, 0.9) * (-u / 0.006).exp() + n * (-u / 0.0012).exp() * 0.8; dry.pan(((at + dt) * SR) as usize + i, v * a * g, 0.0) } }
    let wet = reverb(&dry, 0.45, 5000.0, 0.004, 0.45, 5);
    b.mix(&dry, 1.0);
    b.mix(&wet, 0.35);
}
/// Ambience by scene tag. A sync clap is added for "room".
pub fn ambience(kind: &str, secs: f64, seed: u32) -> Buf {
    let mut b = Buf::secs(secs);
    match kind {
        "ocean" => { sea(&mut b, seed, 1.0); wind(&mut b, seed + 1, 0.35) }
        "birds" => { wind(&mut b, seed, 0.18); birds(&mut b, seed, 0.8, 0.7); low_bed(&mut b, seed as u64, 0.15, |_, _| (90.0, 1.0)) }
        "forest" => { high_bed(&mut b, seed as u64, 0.020, 2600.0, |t, c| (0.6 + 0.5 * wobble_fbm(t * 0.3 + c as f32 * 0.4, seed)).max(0.1)); wind(&mut b, seed + 2, 0.16); birds(&mut b, seed + 4, 1.0, 1.3); steps(&mut b, seed, 0.5, 0.62, 1) }
        "city" => { low_bed(&mut b, seed as u64, 0.8, |t, c| (220.0, 0.9 + 0.15 * wobble(t * 0.3 + c as f32, seed))); noise_bed(&mut b, seed as u64 + 5, 0.16, |_, _| (1000.0, 0.4, 1.0)); traffic(&mut b, seed, 0.9, 3.2, true); rain(&mut b, seed, 1.0); steps(&mut b, seed + 3, 0.6, 0.55, 0) }
        "car" => { car(&mut b, seed, 0.9); traffic(&mut b, seed + 8, 0.35, 2.6, false) }
        "night" => { crickets(&mut b, seed, 1.0); wind(&mut b, seed, 0.14); noise_bed(&mut b, seed as u64, 0.10, |t, c| (520.0, 0.8, (0.5 + 0.7 * wobble(t * 0.55 + c as f32 * 0.5, seed)).max(0.0))) }
        "water" => { noise_bed(&mut b, seed as u64, 1.3, |t, c| (650.0, 0.35, 1.0 + 0.10 * wobble(t * 0.9 + c as f32 * 2.0, seed))); low_bed(&mut b, seed as u64 + 1, 1.4, |t, c| (160.0, 1.0 + 0.2 * wobble(t * 0.7 + c as f32, seed))); high_bed(&mut b, seed as u64 + 2, 0.06, 2200.0, |_, _| 1.0); birds(&mut b, seed, 0.35, 0.4) }
        "village" => { birds(&mut b, seed, 0.9, 1.0); noise_bed(&mut b, seed as u64, 0.22, |t, c| (1500.0 + 300.0 * wobble(t * 3.0 + c as f32, seed), 1.2, 0.7 + 0.3 * wobble(t * 5.0 + c as f32 * 7.0, seed ^ 2))); wind(&mut b, seed + 5, 0.12); crickets(&mut b, seed + 6, 0.35) }
        "wind" => wind(&mut b, seed, 0.9),
        _ => {
            low_bed(&mut b, seed as u64, 0.05, |_, _| (300.0, 1.0));
            for i in 0..b.len() { let t = i as f32 / SR; let v = ((TAU * 50.0 * t).sin() * 0.6 + (TAU * 100.0 * t).sin() * 0.3 + (TAU * 150.0 * t).sin() * 0.15) * db(-66.0); b.add(i, v, v) }
            if secs > 2.0 { clap(&mut b, 1.0, 0.55) }
        }
    }
    // camera pre-amp: gentle low cut and a safe ceiling
    let mut hp = [OnePole::default(); 2];
    b.map(|_, l, r| (l - hp[0].lp(l, 45.0), r - hp[1].lp(r, 45.0)));
    let p = b.peak();
    if p > 0.5 { b.gain(0.5 / p) }
    b.fade(0.02, 0.02);
    b
}
