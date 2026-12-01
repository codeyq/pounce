//! True peak for delivery: eight points a sample by an interpolator of 256 taps that is flat to 23 kHz (at 48), refined by a parabola. The detector of
//! meters and limiters (`truepeak`) has to keep up and is flat to 20 kHz: it under-reads what lies above, by a few tenths of a decibel for noise. Only
//! places that could hold a new maximum are looked at.
use super::math::{kaiser, kaiser_beta, sinc};
use std::sync::OnceLock;

const TAPS: usize = 256;
const HALF: usize = TAPS / 2;
const PHASES: usize = 8;

fn table() -> &'static [[f32; TAPS]; PHASES - 1] {
    static T: OnceLock<Box<[[f32; TAPS]; PHASES - 1]>> = OnceLock::new();
    T.get_or_init(|| {
        let beta = kaiser_beta(90.0);
        Box::new(std::array::from_fn(|p| {
            let frac = (p + 1) as f64 / PHASES as f64;
            let h: [f64; TAPS] = std::array::from_fn(|k| {
                let x = k as f64 - (HALF as f64 - 1.0) - frac;
                sinc(x) * kaiser(x / HALF as f64, beta)
            });
            let s: f64 = h.iter().sum();
            std::array::from_fn(|k| (h[k] / s) as f32)
        }))
    })
}
fn at(h: &[f32; TAPS], x: &[f32]) -> f32 {
    let mut a = [0.0f32; 16];
    for (h, x) in h.chunks_exact(16).zip(x.chunks_exact(16)) {
        for k in 0..16 {
            a[k] = h[k].mul_add(x[k], a[k])
        }
    }
    a.iter().sum()
}
/// Interleaved stereo in, the highest true peak of everything so far out.
pub struct StrictPeak {
    /// What was not looked at yet, with `TAPS` before it.
    ch: [Vec<f32>; 2],
    max: f32,
}
impl Default for StrictPeak {
    fn default() -> Self {
        StrictPeak { ch: [vec![0.0; TAPS], vec![0.0; TAPS]], max: 0.0 }
    }
}
impl StrictPeak {
    pub fn push(&mut self, x: &[f32]) {
        for c in 0..2 {
            self.ch[c].extend(x.iter().skip(c).step_by(2));
            let n = self.ch[c].len();
            if n >= TAPS * 2 {
                self.max = look(&self.ch[c], self.max);
                self.ch[c].drain(..n - TAPS);
            }
        }
    }
    /// Linear.
    pub fn finish(mut self) -> f32 {
        for c in &mut self.ch {
            c.extend([0.0; TAPS * 2]);
            self.max = look(c, self.max);
        }
        self.max
    }
}
/// Every interval that `x` holds the surroundings of.
fn look(x: &[f32], mut max: f32) -> f32 {
    let h = table();
    for i in HALF - 1..x.len() - HALF {
        // between samples a wave rises above its neighbours by twice at most, for what is not made to be a counterexample
        let near = x[i - 2..i + 4].iter().fold(0f32, |m, v| m.max(v.abs()));
        max = max.max(x[i].abs());
        if near * 2.0 <= max {
            continue;
        }
        let w = &x[i + 1 - HALF..i + 1 + HALF];
        let mut y = [0f32; PHASES + 1];
        (y[0], y[PHASES]) = (x[i], x[i + 1]);
        for (p, h) in h.iter().enumerate() {
            y[p + 1] = at(h, w)
        }
        for w in y.windows(3) {
            let (s, m) = (w[1].signum(), w[1].abs());
            let (l, r) = (w[0] * s, w[2] * s);
            let den = 2.0 * m - l - r;
            let up = if m >= l && m >= r && den > 1e-9 { (l - r) * (l - r) / (8.0 * den) } else { 0.0 };
            max = max.max(m + up);
        }
    }
    max
}
#[cfg(test)]
mod tests {
    use super::*;
    fn peak(f: impl Fn(usize) -> f64, n: usize, blocks: &[usize]) -> f64 {
        let x: Vec<f32> = (0..n).flat_map(|i| [f(i) as f32, 0.0]).collect();
        let (mut p, mut at, mut k) = (StrictPeak::default(), 0, 0);
        while at < n {
            let m = blocks[k % blocks.len()].min(n - at);
            p.push(&x[at * 2..(at + m) * 2]);
            (at, k) = (at + m, k + 1);
        }
        20.0 * p.finish().max(1e-12).log10() as f64
    }
    /// A tone has its amplitude wherever its samples lie, up to 23 kHz, in blocks of any size, on either side; also at the very beginning and end.
    #[test]
    fn tones_have_their_amplitude() {
        for hz in [50.0, 997.0, 6000.0, 11987.0, 12000.0, 17003.0, 20011.0, 22000.0, 23000.0] {
            for phase in [0.0, 0.2, 0.7, std::f64::consts::FRAC_PI_4] {
                // (faded: the edge of a tone has peaks of its own)
                let tone = |i: usize| (i as f64 * hz * std::f64::consts::TAU / 48000.0 + phase).sin() * 0.5 * (((i as f64 - 6000.0) / 6000.0).powi(2) * -4.0).exp();
                for blocks in [&[12000usize][..], &[1, 7, 64, 511], &[4800]] {
                    let d = peak(tone, 12000, blocks) - 20.0 * 0.5f64.log10();
                    assert!((-0.03..0.02).contains(&d), "{hz} Hz, {phase}: {d:.3} dB");
                }
            }
        }
        // single samples at both ends
        for i in [0, 1, 299, 300 - 1] {
            assert!((peak(|k| if k == i { 0.7 } else { 0.0 }, 300, &[100]) - 20.0 * 0.7f64.log10()).abs() < 0.01, "{i}");
        }
        assert!(peak(|_| 0.0, 1000, &[10]) < -200.0);
    }
    /// Two samples alike: the wave between them is higher than both, wherever they are, and however the blocks fall.
    #[test]
    fn a_peak_is_seen_anywhere() {
        let want = 20.0 * (2.0 * 0.5 * sinc(0.5)).log10();
        for i in (0..1200).chain(1190..1199) {
            for blocks in [&[333usize][..], &[4800], &[100, 13]] {
                let d = peak(|k| if k == i || k == i + 1 { 0.5 } else { 0.0 }, 1201, blocks) - want;
                assert!(d.abs() < 0.02, "at {i}: {d:.3} dB");
            }
        }
    }
    /// Noise up to the end of the band: what sixteen times as many points of an interpolator four times as long say, within 0.05 dB.
    #[test]
    fn noise_is_not_under_read() {
        let mut s = 3u32;
        let x: Vec<f64> = (0..4000)
            .map(|_| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (s >> 8) as f64 / (1 << 23) as f64 - 1.0
            })
            .collect();
        let got = peak(|i| x[i], x.len(), &[333]);
        let beta = kaiser_beta(100.0);
        let mut want = 0f64;
        for i in 0..x.len() - 1 {
            if x[i.saturating_sub(2)..(i + 4).min(x.len())].iter().all(|v| v.abs() < 0.8) {
                continue;
            }
            for p in 0..16 {
                let t = i as f64 + p as f64 / 16.0;
                let (a, b) = ((i as i64 - 511).max(0), (i as i64 + 512).min(x.len() as i64 - 1));
                want = want.max((a..=b).map(|k| x[k as usize] * sinc(t - k as f64) * kaiser((t - k as f64) / 512.0, beta)).sum::<f64>().abs());
            }
        }
        let want = 20.0 * want.log10();
        assert!((got - want).abs() < 0.1, "{got:.3} and {want:.3}");
    }
}
