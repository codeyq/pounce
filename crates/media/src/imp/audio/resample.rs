//! High-quality sample-rate conversion: zero-phase polyphase windowed sinc (Kaiser, better than 120 dB stop band, flat to 0.907 of the lower
//! Nyquist frequency). Output frame n is the signal at exactly time n / out_rate. Deterministic, streaming, safe code.

/// Kernel half width in input samples when the output rate is not lower than the input rate.
const HALF: usize = 80;
const BETA: f64 = 12.27;
/// Transition band centre as a fraction of the lower Nyquist frequency.
const CUTOFF: f64 = 0.9535;
/// Ratios with more phases than this use an interpolated table.
const MAX_PHASES: u64 = 2048;

fn bessel_i0(x: f64) -> f64 {
    let (mut s, mut t, mut k) = (1.0, 1.0, 1.0);
    while t > s * 1e-17 {
        t *= (x / (2.0 * k)).powi(2);
        s += t;
        k += 1.0
    }
    s
}
fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}
pub struct Resampler {
    /// Output / input = l / m in lowest terms.
    l: u64,
    m: u64,
    channels: usize,
    taps: usize,
    phases: u64,
    /// (phases + 1) × taps coefficients.
    table: Vec<f32>,
    /// Per channel: samples from input index `base` on.
    hist: Vec<Vec<f32>>,
    base: i64,
    /// Input frames received, output frames produced.
    fed: i64,
    made: i64,
}
impl Resampler {
    /// None when no conversion is needed.
    pub fn new(from: u32, to: u32, channels: usize) -> Option<Resampler> {
        if from == to {
            return None;
        }
        let g = gcd(from as u64, to as u64);
        let (l, m) = (to as u64 / g, from as u64 / g);
        let phases = if l <= MAX_PHASES { l } else { 512 };
        // when going down in rate the kernel widens with the ratio
        let stretch = (m as f64 / l as f64).max(1.0);
        let half = (HALF as f64 * stretch).ceil() as usize;
        // whole SIMD lanes
        let taps = (half * 2).next_multiple_of(16);
        let half = taps / 2;
        let fc = CUTOFF / stretch;
        let norm = bessel_i0(BETA);
        let mut table = Vec::with_capacity((phases as usize + 1) * taps);
        for p in 0..=phases {
            let frac = p as f64 / phases as f64;
            let row: Vec<f64> = (0..taps)
                .map(|k| {
                    // distance from the output instant to input sample k of the window
                    let d = k as f64 - (half as f64 - 1.0) - frac;
                    let w = d / half as f64;
                    if w.abs() >= 1.0 {
                        return 0.0;
                    }
                    let x = std::f64::consts::PI * d * fc;
                    let sinc = if x.abs() < 1e-12 { 1.0 } else { x.sin() / x };
                    sinc * bessel_i0(BETA * (1.0 - w * w).sqrt()) / norm
                })
                .collect();
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|v| (v / sum) as f32))
        }
        // the window of the first output starts before the first input sample
        let lead = half - 1;
        Some(Resampler {
            l,
            m,
            channels,
            taps,
            phases,
            table,
            hist: vec![vec![0.0; lead]; channels],
            base: -(lead as i64),
            fed: 0,
            made: 0,
        })
    }
    /// Output frames for a given number of input frames.
    pub fn output_len(&self, input: i64) -> i64 {
        ((input as i128 * self.l as i128 + self.m as i128 - 1) / self.m as i128) as i64
    }
    /// Feed interleaved frames; appends every output frame that is already determined.
    pub fn push(&mut self, x: &[f32], out: &mut Vec<f32>) {
        for (c, h) in self.hist.iter_mut().enumerate() {
            h.extend(x.iter().skip(c).step_by(self.channels))
        }
        self.fed += (x.len() / self.channels) as i64;
        let end = self.base + self.hist[0].len() as i64;
        self.run(end, i64::MAX, out)
    }
    /// The input is over: produce the remaining frames (silence follows the last sample).
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let limit = self.output_len(self.fed);
        for h in &mut self.hist {
            h.extend(std::iter::repeat_n(0.0, self.taps))
        }
        let end = self.base + self.hist[0].len() as i64;
        self.run(end, limit, out)
    }
    fn run(&mut self, end: i64, limit: i64, out: &mut Vec<f32>) {
        let half = (self.taps / 2) as i64;
        let first = out.len();
        let mut n = self.made;
        // frames whose whole window has arrived: floor(n*m/l) + half < end
        while n < limit {
            let pos = n as i128 * self.m as i128;
            let i = (pos / self.l as i128) as i64;
            if i + half >= end {
                break;
            }
            let rem = (pos % self.l as i128) as u64;
            let (p, f) = if self.phases == self.l {
                (rem as usize, 0.0)
            } else {
                let q = rem as f64 * self.phases as f64 / self.l as f64;
                (q as usize, (q - q.floor()) as f32)
            };
            let row = &self.table[p * self.taps..(p + 1) * self.taps];
            let at = (i - (half - 1) - self.base) as usize;
            for h in &self.hist {
                let x = &h[at..at + self.taps];
                let mut v = dot(x, row);
                if f > 0.0 {
                    let next = &self.table[(p + 1) * self.taps..(p + 2) * self.taps];
                    v += (dot(x, next) - v) * f
                }
                out.push(v)
            }
            n += 1
        }
        debug_assert!((out.len() - first).is_multiple_of(self.channels));
        self.made = n;
        // forget input that no later output needs
        let keep = (n as i128 * self.m as i128 / self.l as i128) as i64 - (half - 1);
        let drop = (keep - self.base).clamp(0, self.hist[0].len() as i64) as usize;
        if drop > 4096 {
            for h in &mut self.hist {
                h.drain(..drop);
            }
            self.base += drop as i64
        }
    }
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut s = [0f32; 16];
    for (x, y) in a.as_chunks::<16>().0.iter().zip(b.as_chunks::<16>().0) {
        for i in 0..16 {
            s[i] = x[i].mul_add(y[i], s[i])
        }
    }
    // pairwise, so that rounding does not depend on the vector width
    let q: [f32; 4] = std::array::from_fn(|i| (s[i] + s[i + 4]) + (s[i + 8] + s[i + 12]));
    (q[0] + q[1]) + (q[2] + q[3])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn convert(x: &[f32], ch: usize, from: u32, to: u32, chunk: usize) -> Vec<f32> {
        let mut r = Resampler::new(from, to, ch).unwrap();
        let mut out = vec![];
        for c in x.chunks(chunk * ch) {
            r.push(c, &mut out)
        }
        r.finish(&mut out);
        assert_eq!(out.len() as i64, r.output_len((x.len() / ch) as i64) * ch as i64);
        out
    }
    /// Level of everything that is not the given sine, in dB below it.
    fn purity(y: &[f32], f: f64, rate: f64) -> f64 {
        // ignore the ends, where the signal is switched on and off
        let y = &y[2000..y.len() - 2000];
        let w = 2. * std::f64::consts::PI * f / rate;
        // least-squares fit of a sine and a cosine
        let (mut ss, mut cc, mut sc, mut ys, mut yc) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for (i, v) in y.iter().enumerate() {
            let (a, b) = (w * i as f64).sin_cos();
            ss += a * a;
            cc += b * b;
            sc += a * b;
            ys += *v as f64 * a;
            yc += *v as f64 * b
        }
        let det = ss * cc - sc * sc;
        let (s, c) = ((ys * cc - yc * sc) / det, (yc * ss - ys * sc) / det);
        let e: f64 =
            y.iter().enumerate().map(|(i, v)| (*v as f64 - s * (w * i as f64).sin() - c * (w * i as f64).cos()).powi(2)).sum::<f64>()
                / y.len() as f64;
        10. * ((s * s + c * c) / 2. / e.max(1e-30)).log10()
    }
    #[test]
    fn sines_stay_pure_and_in_place() {
        for (from, to) in [
            (44100u32, 48000u32),
            (48000, 44100),
            (96000, 48000),
            (48000, 96000),
            (192000, 48000),
            (32000, 48000),
            (44056, 48000),
            (8000, 48000),
            (47952, 48000),
            (48000, 47952),
        ] {
            let nyq = from.min(to) as f64 / 2.;
            for f in [nyq * 0.02, nyq * 0.4, nyq * 0.9] {
                let n = from as usize / 2 + 8000;
                let w = 2. * std::f64::consts::PI * f / from as f64;
                let x: Vec<f32> = (0..n).map(|i| ((w * i as f64).sin() * 0.5) as f32).collect();
                let y = convert(&x, 1, from, to, 1000);
                let q = purity(&y, f, to as f64);
                assert!(q > 100., "{from}->{to} {f:.0} Hz: {q:.1} dB");
                // exact timing: compare with the ideal signal, sample by sample
                let w = 2. * std::f64::consts::PI * f / to as f64;
                let worst = (2000..y.len() - 2000).map(|i| (y[i] as f64 - (w * i as f64).sin() * 0.5).abs()).fold(0., f64::max);
                assert!(worst < 2e-5, "{from}->{to} {f:.0} Hz: {worst}");
            }
            // out of band: nothing may alias back
            let f = nyq * 1.1;
            if f < from as f64 * 0.49 {
                let w = 2. * std::f64::consts::PI * f / from as f64;
                let x: Vec<f32> = (0..from as usize).map(|i| (w * i as f64).sin() as f32).collect();
                let y = convert(&x, 1, from, to, 777);
                let peak = y[4000..y.len() - 4000].iter().fold(0f32, |m, v| m.max(v.abs()));
                assert!(peak < 3e-6, "{from}->{to}: alias {peak}");
            }
        }
    }
    #[test]
    fn chunking_and_channels_do_not_matter() {
        let x: Vec<f32> = (0..20000).map(|i| ((i * 7919 % 1000) as f32 / 500. - 1.) * 0.5).collect();
        let a = convert(&x, 2, 44100, 48000, 10000);
        for chunk in [1, 13, 999] {
            assert_eq!(convert(&x, 2, 44100, 48000, chunk), a)
        }
        let left: Vec<f32> = x.iter().step_by(2).copied().collect();
        assert_eq!(convert(&left, 1, 44100, 48000, 100), a.iter().step_by(2).copied().collect::<Vec<_>>());
        assert!(convert(&[1.0; 3], 1, 44100, 48000, 1).len() == 4 && convert(&[], 2, 44100, 48000, 1).is_empty());
        assert!(Resampler::new(48000, 48000, 2).is_none());
    }
    #[test]
    fn constant_stays_constant() {
        let y = convert(&vec![0.25; 20000], 1, 48000, 44100, 512);
        assert!(y[500..y.len() - 500].iter().all(|v| (v - 0.25).abs() < 1e-6));
    }
}
