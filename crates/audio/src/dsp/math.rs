//! Decibels, fast log/exp for dynamics, smoothing coefficients, deterministic noise.
use std::f64::consts::PI;

/// Amplitude from decibels.
#[inline]
pub fn lin(db: f32) -> f32 {
    ((db as f64) * (std::f64::consts::LN_10 / 20.0)).exp() as f32
}
/// Decibels from amplitude; -200 dB floor.
#[inline]
pub fn db(x: f32) -> f32 {
    if x <= 1e-10 { -200.0 } else { 20.0 * x.log10() }
}
/// Fader law: -100 dB and below is silence.
#[inline]
pub fn fader(db: f32) -> f32 {
    if db <= -99.95 { 0.0 } else { lin(db) }
}
/// Power ratio to dB.
#[inline]
pub fn pow_db(p: f64) -> f64 {
    if p <= 1e-20 { -200.0 } else { 10.0 * p.log10() }
}

/// log2 with < 1e-6 absolute error for normal positive x; branch free so that loops vectorize.
#[inline(always)]
pub fn log2_fast(x: f32) -> f32 {
    const SQRT_HALF_BITS: u32 = 0x3f35_04f3;
    let i = x.max(1e-30).to_bits().wrapping_sub(SQRT_HALF_BITS);
    let e = (i as i32) >> 23;
    let m = f32::from_bits((i & 0x007f_ffff) + SQRT_HALF_BITS);
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    let p = 0.142_857_15f32.mul_add(t2, 0.2).mul_add(t2, 0.333_333_34).mul_add(t2, 1.0);
    (2.885_390_1 * t).mul_add(p, e as f32)
}
/// 2^x with < 3e-7 relative error, x clamped to the normal f32 range.
#[inline(always)]
pub fn exp2_fast(x: f32) -> f32 {
    let x = x.clamp(-126.0, 126.0);
    let i = x.round_ties_even();
    let f = x - i;
    let p = 1.540_353e-4f32
        .mul_add(f, 1.333_355_8e-3)
        .mul_add(f, 9.618_129e-3)
        .mul_add(f, 5.550_411e-2)
        .mul_add(f, 2.402_265_1e-1)
        .mul_add(f, 6.931_472e-1)
        .mul_add(f, 1.0);
    p * f32::from_bits(((i as i32 + 127) << 23) as u32)
}
/// Amplitude to dB (fast).
#[inline(always)]
pub fn db_fast(x: f32) -> f32 {
    6.020_6 * log2_fast(x)
}
/// dB to amplitude (fast).
#[inline(always)]
pub fn lin_fast(db: f32) -> f32 {
    exp2_fast(db * 0.166_096_4)
}

/// One-pole smoothing factor `k` for `y += k * (x - y)` run `rate` times per second with time constant `tau` seconds.
pub fn one_pole(tau: f64, rate: f64) -> f64 {
    if tau <= 0.0 { 1.0 } else { -(-1.0 / (tau * rate)).exp_m1() }
}

/// Flushes tiny filter memories (denormal safety without touching the FPU mode).
#[inline(always)]
pub fn flush64(x: &mut f64) {
    if x.abs() < 1e-18 {
        *x = 0.0
    }
}
#[inline(always)]
pub fn flush32(x: &mut f32) {
    if x.abs() < 1e-18 {
        *x = 0.0
    }
}

/// Modified Bessel function of the first kind, order 0.
pub fn bessel_i0(x: f64) -> f64 {
    let (mut s, mut t, q) = (1.0, 1.0, x * x / 4.0);
    for k in 1..80 {
        t *= q / (k * k) as f64;
        s += t;
        if t < s * 1e-17 {
            break;
        }
    }
    s
}
/// Kaiser window beta for a stopband attenuation in dB.
pub fn kaiser_beta(atten: f64) -> f64 {
    if atten > 50.0 {
        0.1102 * (atten - 8.7)
    } else if atten > 21.0 {
        0.5842 * (atten - 21.0).powf(0.4) + 0.07886 * (atten - 21.0)
    } else {
        0.0
    }
}
/// x in -1..1.
pub fn kaiser(x: f64, beta: f64) -> f64 {
    if x.abs() > 1.0 { 0.0 } else { bessel_i0(beta * (1.0 - x * x).sqrt()) / bessel_i0(beta) }
}
pub fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) }
}
/// Periodic Hann window value.
pub fn hann(i: usize, n: usize) -> f64 {
    0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos()
}
pub fn smoothstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Small deterministic generator (SplitMix64) for dither, modulation phases and test signals.
#[derive(Clone, Debug)]
pub struct Rng(pub u64);
impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform in [-1, 1).
    pub fn bipolar(&mut self) -> f32 {
        (self.unit() * 2.0 - 1.0) as f32
    }
    /// Standard normal.
    pub fn gauss(&mut self) -> f32 {
        let (u, v) = (self.unit().max(1e-300), self.unit());
        ((-2.0 * u.ln()).sqrt() * (2.0 * PI * v).cos()) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_log_exp() {
        let mut x = 1e-9f32;
        while x < 1e6 {
            assert!((log2_fast(x) as f64 - (x as f64).log2()).abs() < 4e-6 * (x as f64).log2().abs().max(1.0), "{x}");
            assert!((db_fast(x) - db(x)).abs() < 1e-3 || x < 1e-9);
            x *= 1.0013;
        }
        let mut e = -60.0f32;
        while e < 60.0 {
            let (a, b) = (exp2_fast(e) as f64, (e as f64).exp2());
            assert!((a / b - 1.0).abs() < 3e-7, "{e} {a} {b}");
            e += 0.0137;
        }
        assert_eq!(fader(-100.0), 0.0);
        assert!((lin(-6.0) - 0.501_187_2).abs() < 1e-6);
    }
}
