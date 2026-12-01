//! Robust statistics. Timing noise is one-sided and heavy-tailed, so nothing here assumes a normal distribution.
use serde::{Deserialize, Serialize};

/// Linear interpolation between order statistics (type 7). `v` must be sorted.
pub fn quantile(v: &[f64], q: f64) -> f64 {
    let Some(last) = v.len().checked_sub(1) else { return f64::NAN };
    let x = q.clamp(0.0, 1.0) * last as f64;
    let i = x.floor() as usize;
    let j = (i + 1).min(last);
    v[i] + (v[j] - v[i]) * (x - i as f64)
}
pub fn sorted(v: &[f64]) -> Vec<f64> {
    let mut s: Vec<f64> = v.iter().copied().filter(|x| x.is_finite()).collect();
    s.sort_by(f64::total_cmp);
    s
}
pub fn median(v: &[f64]) -> f64 {
    quantile(&sorted(v), 0.5)
}
/// Median absolute deviation, scaled to estimate a standard deviation.
pub fn mad(v: &[f64]) -> f64 {
    let m = median(v);
    1.4826 * median(&v.iter().map(|x| (x - m).abs()).collect::<Vec<_>>())
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub n: usize,
    pub min: f64,
    pub p10: f64,
    pub median: f64,
    pub mean: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub mad: f64,
}
impl Summary {
    pub fn of(v: &[f64]) -> Summary {
        let s = sorted(v);
        if s.is_empty() {
            return Summary::default();
        }
        Summary {
            n: s.len(),
            min: s[0],
            p10: quantile(&s, 0.10),
            median: quantile(&s, 0.50),
            mean: s.iter().sum::<f64>() / s.len() as f64,
            p90: quantile(&s, 0.90),
            p95: quantile(&s, 0.95),
            p99: quantile(&s, 0.99),
            max: s[s.len() - 1],
            mad: mad(&s),
        }
    }
    pub fn get(&self, stat: &str) -> Option<f64> {
        Some(match stat {
            "min" => self.min,
            "p10" => self.p10,
            "median" | "p50" => self.median,
            "mean" => self.mean,
            "p90" => self.p90,
            "p95" => self.p95,
            "p99" => self.p99,
            "max" => self.max,
            "mad" => self.mad,
            _ => return None,
        })
    }
}
/// At most `n` values that keep the shape of the distribution (evenly spaced order statistics).
pub fn decimate(v: &[f64], n: usize) -> Vec<f64> {
    let s = sorted(v);
    if s.len() <= n || n < 2 {
        return s;
    }
    (0..n).map(|i| quantile(&s, i as f64 / (n - 1) as f64)).collect()
}

/// Two-sided p-value that two samples come from the same distribution (Mann–Whitney U, normal approximation with tie correction).
pub fn mann_whitney(a: &[f64], b: &[f64]) -> f64 {
    let (n, m) = (a.len() as f64, b.len() as f64);
    if a.len() < 3 || b.len() < 3 {
        return 1.0;
    }
    let mut v: Vec<(f64, bool)> = a.iter().map(|x| (*x, true)).chain(b.iter().map(|x| (*x, false))).collect();
    v.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (mut rank_a, mut ties, mut i) = (0.0, 0.0, 0);
    while i < v.len() {
        let mut j = i;
        while j < v.len() && v[j].0 == v[i].0 {
            j += 1
        }
        let t = (j - i) as f64;
        let rank = (i + j + 1) as f64 / 2.0;
        rank_a += rank * v[i..j].iter().filter(|x| x.1).count() as f64;
        ties += t * t * t - t;
        i = j;
    }
    let u = rank_a - n * (n + 1.0) / 2.0;
    let total = n + m;
    let var = n * m / 12.0 * ((total + 1.0) - ties / (total * (total - 1.0)));
    if var <= 0.0 {
        return 1.0;
    }
    let z = ((u - n * m / 2.0).abs() - 0.5).max(0.0) / var.sqrt();
    2.0 * (1.0 - normal_cdf(z))
}
/// Abramowitz–Stegun 7.1.26, absolute error below 1.5e-7.
fn normal_cdf(z: f64) -> f64 {
    let x = z.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    if z >= 0.0 { 0.5 * (1.0 + y) } else { 0.5 * (1.0 - y) }
}
/// Hodges–Lehmann estimate of how much larger `b` is than `a`: the median of all pairwise differences.
pub fn shift(a: &[f64], b: &[f64]) -> f64 {
    let (a, b) = (decimate(a, 200), decimate(b, 200));
    let mut d: Vec<f64> = a.iter().flat_map(|x| b.iter().map(move |y| y - x)).collect();
    d.sort_by(f64::total_cmp);
    quantile(&d, 0.5)
}
/// Least-squares slope of y over x (memory growth, temperature rise).
pub fn slope(p: &[(f64, f64)]) -> f64 {
    let n = p.len() as f64;
    if n < 2.0 {
        return 0.0;
    }
    let (mx, my) = (p.iter().map(|q| q.0).sum::<f64>() / n, p.iter().map(|q| q.1).sum::<f64>() / n);
    let (sxy, sxx) = p.iter().fold((0.0, 0.0), |(a, b), q| (a + (q.0 - mx) * (q.1 - my), b + (q.0 - mx) * (q.0 - mx)));
    if sxx == 0.0 { 0.0 } else { sxy / sxx }
}

/// Repeatable pseudo random numbers (xorshift64*).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    /// Uniform in 0..n.
    pub fn below(&mut self, n: u64) -> u64 {
        ((self.u64() as u128 * n.max(1) as u128) >> 64) as u64
    }
    pub fn f64(&mut self) -> f64 {
        (self.u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn noise(seed: u64, n: usize, base: f64, spread: f64) -> Vec<f64> {
        let mut r = Rng::new(seed);
        // one-sided, heavy tail: what timings look like
        (0..n).map(|_| base + spread * -(1.0 - r.f64()).ln()).collect()
    }
    #[test]
    fn quantiles() {
        let v = [1.0, 2.0, 3.0, 4.0, 100.0];
        assert_eq!((median(&v), quantile(&v, 0.0), quantile(&v, 1.0), quantile(&v, 0.25)), (3.0, 1.0, 100.0, 2.0));
        assert!((mad(&v) - 1.4826).abs() < 1e-9);
        assert!(quantile(&[], 0.5).is_nan());
        let s = Summary::of(&v);
        assert_eq!((s.n, s.max, s.get("p50")), (5, 100.0, Some(3.0)));
    }
    #[test]
    fn decimation_keeps_the_shape() {
        let v = noise(1, 5000, 10.0, 2.0);
        let d = decimate(&v, 100);
        assert_eq!(d.len(), 100);
        assert!((median(&d) - median(&v)).abs() < 0.05);
        assert_eq!((d[0], d[99]), (Summary::of(&v).min, Summary::of(&v).max));
    }
    #[test]
    fn same_distribution_is_not_significant() {
        let bad = (0..200).filter(|i| mann_whitney(&noise(i * 2 + 1, 60, 10.0, 1.0), &noise(i * 2 + 2, 60, 10.0, 1.0)) < 0.01).count();
        assert!(bad <= 8, "{bad} false alarms in 200");
    }
    #[test]
    fn real_change_is_found() {
        let (a, b) = (noise(5, 80, 10.0, 0.5), noise(6, 80, 10.6, 0.5));
        assert!(mann_whitney(&a, &b) < 1e-4);
        assert!((shift(&a, &b) - 0.6).abs() < 0.2, "{}", shift(&a, &b));
        // one huge outlier does not move the estimate
        let mut c = a.clone();
        c[0] = 1e6;
        assert!(shift(&a, &c).abs() < 0.1 && mann_whitney(&a, &c) > 0.05);
    }
    #[test]
    fn ties() {
        assert_eq!(mann_whitney(&[5.0; 20], &[5.0; 20]), 1.0);
        assert!(mann_whitney(&[5.0; 20], &[6.0; 20]) < 1e-6);
    }
    #[test]
    fn slopes() {
        let p: Vec<(f64, f64)> = (0..10).map(|i| (i as f64, 3.0 + 2.0 * i as f64)).collect();
        assert!((slope(&p) - 2.0).abs() < 1e-12);
    }
}
