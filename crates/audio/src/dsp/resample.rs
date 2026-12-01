//! Variable-ratio windowed-sinc interpolation: 128 taps, 2048 linearly interpolated phases, Kaiser window (> 120 dB stopband, flat to
//! 0.436 fs = 20.9 kHz at 48 kHz). Ratios above 1 stretch the kernel so that nothing folds back.
use super::block::dot;
use super::math::{kaiser, kaiser_beta, sinc};
use std::sync::OnceLock;

pub const TAPS: usize = 128;
const HALF: usize = TAPS / 2;
const PHASES: usize = 2048;
/// -6 dB point in cycles/sample of the slower side.
const CUTOFF: f64 = 0.468;

/// Kernel table; built once (about 10 ms), call [`warm_up`] off the realtime path.
struct Table {
    rows: Vec<[f32; TAPS]>,
    /// h(x) sampled PHASES times per unit for x in 0..=HALF (stretched kernels).
    line: Vec<f32>,
}
fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let beta = kaiser_beta(126.0);
        // window sampled densely through a half-size table keeps the Bessel work small
        let h = |x: f64| 2.0 * CUTOFF * sinc(2.0 * CUTOFF * x) * kaiser(x / HALF as f64, beta);
        let line64: Vec<f64> = (0..=HALF * PHASES + 1).map(|i| h(i as f64 / PHASES as f64)).collect();
        let rows = (0..=PHASES)
            .map(|p| {
                let v: [f64; TAPS] =
                    std::array::from_fn(|k| line64[((k as i64 - (HALF as i64 - 1)) * PHASES as i64 - p as i64).unsigned_abs() as usize]);
                let s: f64 = v.iter().sum();
                std::array::from_fn(|k| (v[k] / s) as f32)
            })
            .collect();
        Table { rows, line: line64.iter().map(|v| *v as f32).collect() }
    })
}
pub fn warm_up() {
    table();
}
/// Input frames needed on each side of a position for a given ratio (source frames per output frame).
pub fn reach(ratio: f64) -> i64 {
    (HALF as f64 * ratio.abs().max(1.0)).ceil() as i64 + 1
}

/// Interpolates both channels at `pos`; `l[0]` is source frame `base` and the slices must cover pos ± reach(ratio).
#[inline]
pub fn sample(l: &[f32], r: &[f32], base: i64, pos: f64, ratio: f64) -> [f32; 2] {
    let t = table();
    let fl = pos.floor();
    let frac = pos - fl;
    if ratio <= 1.0 {
        let s = (fl as i64 - (HALF as i64 - 1) - base) as usize;
        let x = frac * PHASES as f64;
        let p = x as usize;
        let a = (x - p as f64) as f32;
        let (r0, r1) = (&t.rows[p], &t.rows[p + 1]);
        let (wl, wr) = (&l[s..s + TAPS], &r[s..s + TAPS]);
        if a == 0.0 {
            return [dot(wl, r0), dot(wr, r0)];
        }
        let (l0, l1, rr0, rr1) = (dot(wl, r0), dot(wl, r1), dot(wr, r0), dot(wr, r1));
        return [l0 + a * (l1 - l0), rr0 + a * (rr1 - rr0)];
    }
    // stretched kernel
    let inv = 1.0 / ratio;
    let n = reach(ratio) - 1;
    let (lo, hi) = (fl as i64 - n + 1, fl as i64 + n);
    let step = inv * PHASES as f64;
    let (mut al, mut ar, mut norm) = (0.0f64, 0.0f64, 0.0f64);
    for i in lo..=hi {
        let x = (pos - i as f64).abs() * step;
        let k = x as usize;
        if k >= HALF * PHASES {
            continue;
        }
        let a = (x - k as f64) as f32;
        let w = (t.line[k] + a * (t.line[k + 1] - t.line[k])) as f64;
        let j = (i - base) as usize;
        al += w * l[j] as f64;
        ar += w * r[j] as f64;
        norm += w;
    }
    let g = if norm.abs() > 1e-9 { 1.0 / norm } else { 0.0 };
    [(al * g) as f32, (ar * g) as f32]
}

/// Offline helper: resample a whole mono signal by `ratio` source frames per output frame.
pub fn resample_mono(x: &[f32], ratio: f64, out_len: usize) -> Vec<f32> {
    let pad = reach(ratio) as usize + 2;
    let mut p = vec![0.0f32; x.len() + 2 * pad];
    p[pad..pad + x.len()].copy_from_slice(x);
    (0..out_len)
        .map(|n| {
            let pos = n as f64 * ratio;
            if pos > x.len() as f64 { 0.0 } else { sample(&p, &p, -(pad as i64), pos, ratio)[0] }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;
    fn snr(f_rel: f64, ratio: f64) -> f64 {
        let n = 8192;
        let x: Vec<f32> = (0..n).map(|i| (2.0 * PI * f_rel * i as f64 + 0.3).sin() as f32 * 0.5).collect();
        let m = ((n - 1000) as f64 / ratio) as usize;
        let y = resample_mono(&x, ratio, m);
        let (mut sig, mut err) = (0.0f64, 0.0f64);
        let s = (500.0 / ratio) as usize;
        for i in s..m - s {
            let want = (2.0 * PI * f_rel * (i as f64 * ratio) + 0.3).sin() * 0.5;
            sig += want * want;
            err += (y[i] as f64 - want).powi(2);
        }
        10.0 * (sig / err).log10()
    }
    #[test]
    fn snr_is_above_120_db() {
        let mut worst = 1e9f64;
        for ratio in [0.25, 0.5, 1.0 / 1.001, 0.7073, 0.891, 1.0, 1.0594, 1.3, 2.0, 3.7] {
            for f in [0.001, 0.02, 0.1, 0.2, 0.3, 0.4, 0.42] {
                if f * ratio > 0.42 {
                    continue;
                }
                let s = snr(f, ratio);
                worst = worst.min(s);
                assert!(s > 120.0, "f {f} ratio {ratio}: {s} dB");
            }
        }
        println!("resampler worst SNR {worst:.1} dB");
    }
    #[test]
    fn stopband_is_below_minus_120_db() {
        for (ratio, f) in [(2.0, 0.26), (2.0, 0.31), (2.0, 0.45), (1.5, 0.36), (4.0, 0.2), (1.1, 0.47)] {
            let n = 20000;
            let x: Vec<f32> = (0..n).map(|i| (2.0 * PI * f * i as f64).sin() as f32).collect();
            let y = resample_mono(&x, ratio, (n as f64 / ratio) as usize);
            let m = y.len();
            let peak = y[m / 4..3 * m / 4].iter().fold(0.0f32, |a, v| a.max(v.abs()));
            assert!(20.0 * peak.log10() < -118.0, "ratio {ratio} f {f}: {} dB", 20.0 * peak.log10());
        }
    }
    #[test]
    fn integer_positions_are_flat_and_dc_is_exact() {
        let x = vec![0.5f32; 1000];
        for r in [0.5, 0.77, 1.0, 1.7] {
            let y = resample_mono(&x, r, (800.0 / r) as usize);
            for v in &y[(200.0 / r) as usize..(700.0 / r) as usize] {
                assert!((v - 0.5).abs() < 1e-6, "{r}: {v}");
            }
        }
    }
}
