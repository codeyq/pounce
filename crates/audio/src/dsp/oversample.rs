//! 4x oversampling for nonlinear stages: linear-phase polyphase FIRs, flat to 22 kHz at 48 kHz, total latency exactly one quantum.
use super::block::{Q, dot};
use super::math::{kaiser, kaiser_beta, sinc};
use std::sync::OnceLock;

/// Oversampling factor.
pub const OS: usize = 4;
const TAPS: usize = Q;
const HALF: usize = TAPS / 2;

struct Tables {
    /// Interpolation phases 1/4, 1/2, 3/4 (phase 0 is the identity).
    up: [[f32; TAPS]; 3],
    /// Decimation FIR.
    down: [f32; OS * TAPS],
}
fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let beta = kaiser_beta(80.0);
        let h = |x: f64| sinc(x) * kaiser(x / HALF as f64, beta);
        let up = std::array::from_fn(|p| {
            let f = (p + 1) as f64 / OS as f64;
            let v: [f64; TAPS] = std::array::from_fn(|k| h(k as f64 - (HALF as f64 - 1.0) - f));
            let s: f64 = v.iter().sum();
            std::array::from_fn(|k| (v[k] / s) as f32)
        });
        let d: [f64; OS * TAPS] = std::array::from_fn(|k| h((k as f64 - (OS * HALF) as f64) / OS as f64));
        let s: f64 = d.iter().sum();
        Tables { up, down: std::array::from_fn(|k| (d[k] / s) as f32) }
    })
}
/// One channel of up + down conversion.
#[derive(Clone)]
pub struct Oversampler {
    x: [f32; TAPS - 1 + Q],
    y: [f32; OS * TAPS + OS * Q],
}
impl Default for Oversampler {
    fn default() -> Self {
        Oversampler { x: [0.0; TAPS - 1 + Q], y: [0.0; OS * TAPS + OS * Q] }
    }
}
impl Oversampler {
    /// Latency of up + down in frames.
    pub const LATENCY: usize = Q;
    pub fn reset(&mut self) {
        *self = Self::default()
    }
    /// Runs `f` on the 4x signal of one quantum, in place.
    pub fn process(&mut self, b: &mut [f32; Q], mut f: impl FnMut(&mut [f32])) {
        let t = tables();
        self.x.copy_within(Q.., 0);
        self.x[TAPS - 1..].copy_from_slice(b);
        self.y.copy_within(OS * Q.., 0);
        let hist = OS * TAPS;
        let out = &mut self.y[hist..];
        for (i, o) in out.as_chunks_mut::<OS>().0.iter_mut().enumerate() {
            let w = &self.x[i..i + TAPS];
            o[0] = w[HALF - 1];
            o[1] = dot(w, &t.up[0]);
            o[2] = dot(w, &t.up[1]);
            o[3] = dot(w, &t.up[2]);
        }
        f(out);
        for (i, v) in b.iter_mut().enumerate() {
            // the 256-tap kernel is centred 128 points before the first oversampled point of this frame: up + down delay exactly Q frames
            let e = hist + OS * i;
            *v = dot(&self.y[e - OS * TAPS..e], &t.down);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    #[test]
    fn transparent_with_one_quantum_latency() {
        for f in [100.0, 5000.0, 12000.0, 19000.0] {
            let mut o = Oversampler::default();
            let x: Vec<f32> = (0..Q * 100).map(|i| ((2.0 * PI * f * i as f64 / 48000.0).sin() * 0.5) as f32).collect();
            let mut y = vec![];
            for c in x.as_chunks::<Q>().0 {
                let mut b = *c;
                o.process(&mut b, |_| {});
                y.extend_from_slice(&b);
            }
            for i in 1000..5000 {
                assert!((y[i + Q] - x[i]).abs() < 4e-4, "{f} Hz: {} {}", y[i + Q], x[i]);
            }
        }
    }
    #[test]
    fn suppresses_aliasing() {
        // cubic distortion of 9 kHz: the 27 kHz product must not fold to 21 kHz
        let mut o = Oversampler::default();
        let mut y = vec![];
        for k in 0..200 {
            let mut b: [f32; Q] = std::array::from_fn(|i| ((2.0 * PI * 9000.0 * (k * Q + i) as f64 / 48000.0).sin() * 0.8) as f32);
            o.process(&mut b, |v| v.iter_mut().for_each(|x| *x = *x - 0.3 * *x * *x * *x));
            y.extend_from_slice(&b);
        }
        let y = &y[2048..2048 + 8192];
        let (mut c, mut s) = (0.0, 0.0);
        for (i, v) in y.iter().enumerate() {
            let p = 2.0 * PI * 21000.0 * i as f64 / 48000.0;
            let w = crate::dsp::math::hann(i, y.len());
            c += *v as f64 * w * p.cos();
            s += *v as f64 * w * p.sin();
        }
        let a = (c * c + s * s).sqrt() * 4.0 / y.len() as f64;
        assert!(20.0 * a.log10() < -75.0, "{}", 20.0 * a.log10());
    }
}
