//! 4x oversampled true-peak detection (ITU-R BS.1770 Annex 2 method with a longer, flatter interpolator) plus parabolic refinement,
//! which brings the under-read of the 4x grid below 0.04 dB up to 20 kHz.
use super::block::{CH, Q};
use super::math::{kaiser, kaiser_beta, sinc};
use std::sync::OnceLock;

/// Taps per phase; the interpolator spans TAPS/2 samples on each side.
pub const TAPS: usize = 64;
/// Detection delay in samples: the inter-sample interval starting at n is known once n + DELAY has arrived.
pub const DELAY: usize = TAPS / 2;

fn table() -> &'static [[f32; TAPS]; 3] {
    static T: OnceLock<[[f32; TAPS]; 3]> = OnceLock::new();
    T.get_or_init(|| {
        let beta = kaiser_beta(78.0);
        std::array::from_fn(|p| {
            let frac = (p + 1) as f64 / 4.0;
            let h: [f64; TAPS] = std::array::from_fn(|k| {
                let x = (k as f64 - (DELAY as f64 - 1.0)) - frac;
                sinc(x) * kaiser(x / DELAY as f64, beta)
            });
            let s: f64 = h.iter().sum();
            std::array::from_fn(|k| (h[k] / s) as f32)
        })
    })
}
#[inline(always)]
fn fir(h: &[f32; TAPS], x: &[f32; TAPS]) -> f32 {
    let mut a = [0.0f32; 8];
    for g in 0..TAPS / 8 {
        for k in 0..8 {
            a[k] = h[g * 8 + k].mul_add(x[g * 8 + k], a[k]);
        }
    }
    let b: [f32; 4] = std::array::from_fn(|k| a[k] + a[k + 4]);
    (b[0] + b[1]) + (b[2] + b[3])
}
/// Streaming detector for one channel.
#[derive(Clone)]
pub struct TruePeak {
    hist: [f32; TAPS - 1 + Q],
    /// Last three points of the oversampled curve.
    tail: [f32; 2],
}
impl Default for TruePeak {
    fn default() -> Self {
        TruePeak { hist: [0.0; TAPS - 1 + Q], tail: [0.0; 2] }
    }
}
impl TruePeak {
    pub fn reset(&mut self) {
        *self = Self::default()
    }
    /// Keeps the history current without computing anything (the block is known to be far below the threshold of interest).
    pub fn feed_only(&mut self, x: &[f32; Q]) {
        self.hist.copy_within(Q.., 0);
        self.hist[TAPS - 1..].copy_from_slice(x);
        self.tail = [0.0, self.hist[Q + DELAY - 2 + 1]];
    }
    /// |x| of the sample at the start of interval `i` of the last processed quantum (the sample-peak counterpart of `out[i]`).
    #[inline]
    pub fn sample(&self, i: usize) -> f32 {
        self.hist[i + DELAY - 1].abs().max(self.hist[i + DELAY].abs())
    }
    /// Feeds one quantum; `out[i]` receives the largest |x| of the reconstructed signal on the closed interval
    /// [n - DELAY, n - DELAY + 1] where n is the index of this quantum's sample i.
    pub fn process(&mut self, x: &[f32; Q], out: &mut [f32; Q]) {
        self.hist.copy_within(Q.., 0);
        self.hist[TAPS - 1..].copy_from_slice(x);
        let h = table();
        // oversampled curve: 2 points of history, then 4 per sample
        let mut y = [0.0f32; 4 * Q + 2];
        y[..2].copy_from_slice(&self.tail);
        for i in 0..Q {
            let w: &[f32; TAPS] = self.hist[i..i + TAPS].first_chunk().unwrap();
            let o = 2 + 4 * i;
            // window centre sample is w[DELAY - 1]; points at +1/4 +1/2 +3/4 after it, then the sample itself one step later
            y[o] = fir(&h[0], w);
            y[o + 1] = fir(&h[1], w);
            y[o + 2] = fir(&h[2], w);
            y[o + 3] = w[DELAY];
        }
        self.tail = [y[4 * Q], y[4 * Q + 1]];
        // parabola through each triple, |peak| of the middle point
        let mut p = [0.0f32; 4 * Q];
        for i in 0..4 * Q {
            let (a, b, c) = (y[i], y[i + 1], y[i + 2]);
            let m = b.abs();
            let s = if b < 0.0 { -1.0 } else { 1.0 };
            let (l, r) = (a * s, c * s);
            let den = 2.0 * m - l - r;
            let up = if m >= l && m >= r && den > 1e-9 { (l - r) * (l - r) / (8.0 * den) } else { 0.0 };
            p[i] = m + up.min(0.06 * m);
        }
        // p[4i .. 4i+4) are the points: previous sample (or its refinement), +1/4, +1/2, +3/4
        for i in 0..Q {
            let q = &p[4 * i..4 * i + 4];
            out[i] = q[0].max(q[1]).max(q[2]).max(q[3]).max(y[4 * i + 5].abs());
        }
    }
}
/// Stereo running maximum for meters: true peak of everything fed since the last `take`.
#[derive(Clone, Default)]
pub struct TruePeakMeter {
    det: [TruePeak; CH],
    max: [f32; CH],
}
impl TruePeakMeter {
    pub fn reset(&mut self) {
        *self = Self::default()
    }
    pub fn process(&mut self, ch: &[[f32; Q]; CH]) {
        let mut o = [0.0; Q];
        for c in 0..CH {
            self.det[c].process(&ch[c], &mut o);
            self.max[c] = o.iter().fold(self.max[c], |m, x| m.max(*x));
        }
    }
    /// Maximum since the last call (linear).
    pub fn take(&mut self) -> [f32; CH] {
        std::mem::take(&mut self.max)
    }
    pub fn peak(&self) -> [f32; CH] {
        self.max
    }
}

/// Reference-grade (slow) true peak: 16x oversampling with a long sinc, for tests and offline analysis checks.
pub fn true_peak_reference(x: &[f32]) -> f32 {
    const OS: usize = 16;
    const HALF: i64 = 64;
    let beta = kaiser_beta(110.0);
    let h: Vec<Vec<f64>> = (0..OS)
        .map(|p| {
            let f = p as f64 / OS as f64;
            let v: Vec<f64> = (-HALF + 1..=HALF).map(|k| sinc(k as f64 - f) * kaiser((k as f64 - f) / HALF as f64, beta)).collect();
            let s: f64 = v.iter().sum();
            v.into_iter().map(|x| x / s).collect()
        })
        .collect();
    let lim = x.iter().fold(0.0f32, |m, v| m.max(v.abs())) * 0.6;
    let mut max = 0.0f64;
    for n in 0..x.len() as i64 {
        // only neighbourhoods of large samples can hold the peak
        if x[n as usize].abs() < lim && x.get(n as usize + 1).is_none_or(|v| v.abs() < lim) {
            continue;
        }
        for hp in &h {
            let mut s = 0.0;
            for (k, c) in (-HALF + 1..=HALF).zip(hp) {
                if let Some(v) = usize::try_from(n + k).ok().and_then(|i| x.get(i)) {
                    s += *v as f64 * c;
                }
            }
            max = max.max(s.abs());
        }
    }
    max as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    fn measure(x: &[f32]) -> f32 {
        let mut m = TruePeakMeter::default();
        for c in x.chunks(Q) {
            let mut b = [[0.0; Q]; CH];
            b[0][..c.len()].copy_from_slice(c);
            m.process(&b);
        }
        m.process(&[[0.0; Q]; CH]);
        m.peak()[0]
    }
    #[test]
    fn sines_at_worst_case_phases() {
        for f in [997.0, 4000.0, 8000.0, 12000.0, 15000.0, 18000.0, 20000.0] {
            for k in 0..16 {
                let ph = k as f64 / 16.0 * PI / 2.0;
                let x: Vec<f32> = (0..4800)
                    .map(|n| {
                        // fade to keep the edges from ringing
                        let w = (n.min(4799 - n) as f64 / 480.0).min(1.0);
                        ((2.0 * PI * f * n as f64 / 48000.0 + ph).sin() * (0.5 - 0.5 * (PI * w).cos()) * 0.5) as f32
                    })
                    .collect();
                let e = 20.0 * (measure(&x) / 0.5).log10();
                assert!(e.abs() < 0.06, "{f} Hz phase {k}: {e} dB");
            }
        }
    }
    #[test]
    fn agrees_with_reference_on_noise() {
        let mut r = crate::dsp::math::Rng(7);
        // band limited to ~18 kHz noise
        let mut lp = [
            crate::dsp::biquad::Biquad::new(crate::dsp::biquad::rbj::lowpass(48000.0, 15000.0, 0.54)),
            crate::dsp::biquad::Biquad::new(crate::dsp::biquad::rbj::lowpass(48000.0, 15000.0, 1.3)),
        ];
        let x: Vec<f32> = (0..20000)
            .map(|_| {
                let v = r.gauss() as f64 * 0.1;
                let y = lp[0].tick1(v);
                lp[1].tick1(y) as f32
            })
            .collect();
        let (a, b) = (measure(&x), true_peak_reference(&x));
        assert!((20.0 * (a / b).log10()).abs() < 0.08, "{a} {b}");
    }
}
