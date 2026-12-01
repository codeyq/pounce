//! Designed sound effects.
use super::dsp::*;
use crate::math::*;

pub const NAMES: [&str; 8] = ["whoosh", "whoosh_fast", "riser", "impact", "shutter", "click", "beep", "notification"];
pub fn make(name: &str, seed: u64) -> Buf {
    let mut rng = Rng::new(seed ^ 0x5F);
    let mut b = match name {
        "whoosh" | "whoosh_fast" => {
            let len = if name == "whoosh" { 1.1 } else { 0.45 };
            let mut b = Buf::secs(len as f64 + 0.6);
            let mut f = [Svf::default(); 2];
            for i in 0..(len * SR) as usize { let u = i as f32 / (len * SR); let e = (u.powf(1.7) * (1.0 - u).powf(0.9) * 4.2).min(1.0); let fc = 250.0 + 5200.0 * (u * std::f32::consts::PI).sin().powf(1.4); let n = rng.f() * 2.0 - 1.0; let v = f[0].bp(n, fc, 1.1) * 1.4 + f[1].lp(n, 220.0, 0.7) * 0.5; b.pan(i, v * e * 0.8, -0.9 + 1.8 * u) }
            let w = reverb(&b, 1.1, 6500.0, 0.0, 0.8, seed);
            b.mix(&w, 0.35);
            b
        }
        "riser" => {
            let len = 4.0f32;
            let mut b = Buf::secs(4.2);
            let mut f = [Svf::default(); 2];
            let mut ph = [0f32; 3];
            for i in 0..(len * SR) as usize { let u = i as f32 / (len * SR); let n = rng.f() * 2.0 - 1.0; let nz = f[0].bp(n, 300.0 * 22f32.powf(u), 1.4) * 0.8; let mut t = 0.0; for (k, p) in ph.iter_mut().enumerate() { let fr = midi(45.0 + 24.0 * u * u) * (1.0 + 0.006 * (k as f32 - 1.0)); *p = (*p + fr / SR).fract(); t += saw(*p, fr / SR) } let t = f[1].lp(t, 300.0 + 6000.0 * u * u, 0.9) * 0.16; let trem = 0.75 + 0.25 * (TAU * (4.0 + 12.0 * u) * i as f32 / SR).sin(); let e = u.powf(1.6); b.add(i, (nz + t) * e * trem * 0.6, (nz * 0.9 + t * 1.05) * e * trem * 0.6) }
            let w = reverb(&b, 2.2, 7000.0, 0.01, 1.2, seed);
            b.mix(&w, 0.3);
            b
        }
        "impact" => {
            let mut b = Buf::secs(4.0);
            let mut f = [Svf::default(); 2];
            let mut ph = 0f32;
            for i in 0..(2.5 * SR) as usize { let t = i as f32 / SR; let fr = 38.0 + 90.0 * (-t / 0.045).exp(); ph += fr / SR; let body = (ph * TAU).sin() * (-t / 0.75).exp(); let n = rng.f() * 2.0 - 1.0; let crack = f[0].lp(n, 300.0 + 6000.0 * (-t / 0.05).exp(), 0.7) * (-t / 0.16).exp(); let sub = (TAU * 31.0 * t).sin() * (-t / 1.1).exp() * 0.4; let v = (body * 1.1 + crack * 0.8 + sub) * 1.2; let v = v.tanh(); b.add(i, v * 0.8, v * 0.8) }
            let w = reverb(&b, 3.6, 3200.0, 0.015, 1.5, seed);
            b.mix(&w, 0.5);
            b
        }
        "shutter" => {
            let mut b = Buf::secs(0.5);
            let mut f = Svf::default();
            for (t0, a, fc) in [(0.0f32, 1.0f32, 3200.0f32), (0.012, 0.5, 5200.0), (0.085, 0.9, 2600.0), (0.097, 0.45, 4600.0)] { for i in 0..1400 { let u = i as f32 / SR; let n = rng.f() * 2.0 - 1.0; b.pan(((t0 + u) * SR) as usize, (f.bp(n, fc, 1.6) * (-u / 0.004).exp() + (TAU * 190.0 * u).sin() * (-u / 0.010).exp() * 0.25) * a, 0.05) } }
            let w = reverb(&b, 0.3, 6000.0, 0.0, 0.35, seed);
            b.mix(&w, 0.2);
            b
        }
        "click" => { let mut b = Buf::secs(0.12); for i in 0..600 { let u = i as f32 / SR; b.pan(i, ((TAU * 2300.0 * u).sin() * 0.6 + rng.f() * 0.3) * (-u / 0.0018).exp(), 0.0) } b }
        "notification" => { let mut b = Buf::secs(1.6); for (t0, n) in [(0.0f32, 88.0f32), (0.13, 93.0)] { let f = midi(n); for i in 0..(1.2 * SR) as usize { let t = i as f32 / SR; let v = ((TAU * f * t).sin() + 0.35 * (TAU * f * 2.76 * t).sin() * (-t / 0.10).exp()) * (-t / 0.32).exp() * (t / 0.002).min(1.0); b.pan(((t0 + t) * SR) as usize, v * 0.4, 0.0) } } let w = reverb(&b, 1.4, 8000.0, 0.01, 0.8, seed); b.mix(&w, 0.25); b }
        _ => { let mut b = Buf::secs(1.0); b.map(|i, _, _| { let t = i as f32 / SR; let e = (t / 0.005).min(1.0).min(((1.0 - t) / 0.005).max(0.0)); let v = (TAU * 1000.0 * t).sin() * e * db(-18.0); (v, v) }); return b }
    };
    let p = b.peak().max(1e-6);
    b.gain(db(-3.0) / p);
    b.fade(0.0005, 0.02);
    b
}
