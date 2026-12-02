//! Spectra for displays: instantaneous analyzer, averaged spectrum, spectrogram.
use crate::dsp::fft::RealFft;
use crate::dsp::math::hann;

/// Power spectrum analyzer of one FFT size (Hann, calibrated so that a full-scale sine reads 0 dB).
pub struct Analyzer {
    n: usize,
    rate: u32,
    fft: RealFft<f32>,
    win: Vec<f32>,
    buf: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
}
impl Analyzer {
    pub fn new(n: usize, rate: u32) -> Analyzer {
        Analyzer {
            n,
            rate,
            fft: RealFft::new(n),
            win: (0..n).map(|i| hann(i, n) as f32).collect(),
            buf: vec![0.0; n],
            re: vec![0.0; n / 2 + 1],
            im: vec![0.0; n / 2 + 1],
        }
    }
    pub fn size(&self) -> usize {
        self.n
    }
    pub fn bin_hz(&self) -> f64 {
        self.rate as f64 / self.n as f64
    }
    /// Linear power per bin of the last `n` samples of `x` (shorter input is padded with silence at the front).
    pub fn power(&mut self, x: &[f32], out: &mut Vec<f32>) {
        let n = self.n;
        let x = &x[x.len().saturating_sub(n)..];
        let pad = n - x.len();
        self.buf[..pad].fill(0.0);
        for (i, v) in x.iter().enumerate() {
            self.buf[pad + i] = v * self.win[pad + i];
        }
        self.fft.forward(&self.buf, &mut self.re, &mut self.im);
        let g = 4.0 / n as f32;
        out.clear();
        out.extend(self.re.iter().zip(&self.im).map(|(a, b)| (a * a + b * b) * g * g));
    }
    /// Peak-per-band in dB on `bands` logarithmic bands between `lo` and `hi` Hz; bands narrower than a bin are interpolated.
    pub fn log_bands(&mut self, x: &[f32], bands: usize, lo: f64, hi: f64) -> Vec<f32> {
        let mut p = vec![];
        self.power(x, &mut p);
        let bin = self.bin_hz();
        let edge = |b: f64| lo * (hi / lo).powf(b / bands as f64);
        (0..bands)
            .map(|b| {
                let (a, z) = (edge(b as f64) / bin, edge(b as f64 + 1.0) / bin);
                let v = if z - a < 1.0 {
                    let c = (0.5 * (a + z)).min((p.len() - 2) as f64);
                    let i = c as usize;
                    p[i] + (p[i + 1] - p[i]) * (c - i as f64) as f32
                } else {
                    p[(a.round() as usize).min(p.len() - 1)..(z.round() as usize + 1).min(p.len())].iter().fold(0.0f32, |m, v| m.max(*v))
                };
                10.0 * v.max(1e-15).log10()
            })
            .collect()
    }
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct Spectrogram {
    pub frames: usize,
    pub bands: usize,
    /// Samples between frames.
    pub hop: usize,
    /// Centre frequency of every band.
    pub hz: Vec<f32>,
    /// Row-major, frames x bands, in dB.
    pub db: Vec<f32>,
}
/// `x` mono.
pub fn spectrogram(x: &[f32], rate: u32, n: usize, hop: usize, bands: usize, lo: f64, hi: f64) -> Spectrogram {
    let mut a = Analyzer::new(n, rate);
    let frames = if x.is_empty() { 0 } else { (x.len() - 1) / hop + 1 };
    let mut db = Vec::with_capacity(frames * bands);
    let half = n / 2;
    let mut seg = vec![0.0f32; n];
    for f in 0..frames {
        // centred frames
        let c = (f * hop) as i64 - half as i64;
        for (i, s) in seg.iter_mut().enumerate() {
            *s = usize::try_from(c + i as i64).ok().and_then(|k| x.get(k)).copied().unwrap_or(0.0);
        }
        db.extend(a.log_bands(&seg, bands, lo, hi));
    }
    Spectrogram { frames, bands, hop, hz: (0..bands).map(|b| (lo * (hi / lo).powf((b as f64 + 0.5) / bands as f64)) as f32).collect(), db }
}
/// Long-term average spectrum in dB per bin (Welch, 50 % overlap).
pub fn average_spectrum(x: &[f32], rate: u32, n: usize) -> Vec<f32> {
    let mut a = Analyzer::new(n, rate);
    let mut acc = vec![0.0f64; n / 2 + 1];
    let (mut p, mut k) = (vec![], 0.0);
    let mut at = 0;
    while at + n <= x.len() {
        a.power(&x[at..at + n], &mut p);
        for (s, v) in acc.iter_mut().zip(&p) {
            *s += *v as f64;
        }
        k += 1.0;
        at += n / 2;
    }
    acc.iter().map(|s| (10.0 * (s / f64::max(k, 1.0)).max(1e-15).log10()) as f32).collect()
}

/// Correlation of two channels and their levels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Phase {
    /// -1 to 1; 0 where one of them is silent.
    pub correlation: f64,
    /// Mean squares of left, right, middle and side ((L + R) / 2, (L - R) / 2).
    pub power: [f64; 4],
}
/// Sums of two channels, piece by piece.
#[derive(Clone, Copy, Debug, Default)]
pub struct PhaseSum {
    ll: f64,
    rr: f64,
    lr: f64,
    n: f64,
}
impl PhaseSum {
    pub fn push(&mut self, f: [f32; 2]) {
        let (l, r) = (f[0] as f64, f[1] as f64);
        self.ll += l * l;
        self.rr += r * r;
        self.lr += l * r;
        self.n += 1.0;
    }
    pub fn add(&mut self, o: &PhaseSum) {
        (self.ll, self.rr, self.lr, self.n) = (self.ll + o.ll, self.rr + o.rr, self.lr + o.lr, self.n + o.n);
    }
    pub fn phase(&self) -> Phase {
        let n = self.n.max(1.0);
        let m = (self.ll * self.rr).sqrt();
        // (-100 dBFS of either: there is nothing to compare)
        let there = self.ll.min(self.rr) / n > 1e-10;
        Phase { correlation: if there { (self.lr / m).clamp(-1.0, 1.0) } else { 0.0 }, power: [self.ll / n, self.rr / n, 0.25 * (self.ll + self.rr + 2.0 * self.lr) / n, 0.25 * (self.ll + self.rr - 2.0 * self.lr) / n] }
    }
}
/// The colour (sRGB) of a level from 0 to 1 in a spectrogram: black, blue, red, yellow, white.
pub fn heat(k: f32) -> [f32; 4] {
    const C: [[f32; 3]; 6] = [[0.0, 0.0, 0.02], [0.07, 0.06, 0.32], [0.45, 0.08, 0.42], [0.86, 0.27, 0.22], [0.98, 0.72, 0.24], [1.0, 1.0, 0.94]];
    let x = k.clamp(0.0, 1.0) * 5.0;
    let i = (x as usize).min(4);
    let f = x - i as f32;
    let v: [f32; 3] = std::array::from_fn(|c| C[i][c] + (C[i + 1][c] - C[i][c]) * f);
    [v[0], v[1], v[2], 1.0]
}
/// Where a frame stands in a goniometer: x from left (-1) to right (1), y up; a sound that is the same on both sides is a line straight up, one on the left alone
/// leans to the left by 45 degrees.
pub fn goniometer(f: [f32; 2]) -> [f32; 2] {
    let k = std::f32::consts::FRAC_1_SQRT_2;
    [(f[1] - f[0]) * k, (f[0] + f[1]) * k]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    #[test]
    fn calibrated_and_located() {
        let x: Vec<f32> = (0..48000).map(|i| ((2.0 * PI * 1500.0 * i as f64 / 48000.0).sin() * 0.5) as f32).collect();
        let avg = average_spectrum(&x, 48000, 4096);
        let k = avg.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
        assert_eq!(k.0, 128);
        assert!((k.1 + 6.02).abs() < 0.05);
        let s = spectrogram(&x, 48000, 2048, 480, 64, 30.0, 20000.0);
        assert_eq!((s.frames, s.db.len()), (100, 6400));
        let row = &s.db[50 * 64..51 * 64];
        let b = row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert!((s.hz[b] / 1500.0).ln().abs() < 0.12, "{}", s.hz[b]);
    }
}
