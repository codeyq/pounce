//! Second-order sections: transposed direct form II in f64, stereo, with analog-matched designs that do not cramp near Nyquist
//! (Vicanek 2016 for bell/low/high pass; magnitude-matched shelves) next to the classic RBJ cookbook set.
use super::block::{Block, CH, Q};
use super::math::{flush64, smoothstep};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}
impl Default for Coefs {
    fn default() -> Self {
        Coefs::ID
    }
}
impl Coefs {
    pub const ID: Coefs = Coefs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
    pub fn gain(g: f64) -> Coefs {
        Coefs { b0: g, ..Coefs::ID }
    }
    pub fn is_identity(&self) -> bool {
        *self == Coefs::ID
    }
    fn norm(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Coefs {
        Coefs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }
    pub fn lerp(&self, o: &Coefs, t: f64) -> Coefs {
        let l = |a: f64, b: f64| a + (b - a) * t;
        Coefs { b0: l(self.b0, o.b0), b1: l(self.b1, o.b1), b2: l(self.b2, o.b2), a1: l(self.a1, o.a1), a2: l(self.a2, o.a2) }
    }
    pub fn scaled(self, g: f64) -> Coefs {
        Coefs { b0: self.b0 * g, b1: self.b1 * g, b2: self.b2 * g, ..self }
    }
    /// 1 / H(z), valid when the numerator is minimum phase.
    pub fn inverse(&self) -> Coefs {
        Coefs { b0: 1.0 / self.b0, b1: self.a1 / self.b0, b2: self.a2 / self.b0, a1: self.b1 / self.b0, a2: self.b2 / self.b0 }
    }
    pub fn stable(&self) -> bool {
        [self.b0, self.b1, self.b2, self.a1, self.a2].iter().all(|v| v.is_finite()) && self.a2.abs() < 1.0 && self.a1.abs() < 1.0 + self.a2
    }
    /// Complex response at radian frequency w.
    pub fn response(&self, w: f64) -> (f64, f64) {
        let (c1, s1, c2, s2) = (w.cos(), -w.sin(), (2.0 * w).cos(), -(2.0 * w).sin());
        let (nr, ni) = (self.b0 + self.b1 * c1 + self.b2 * c2, self.b1 * s1 + self.b2 * s2);
        let (dr, di) = (1.0 + self.a1 * c1 + self.a2 * c2, self.a1 * s1 + self.a2 * s2);
        let d = dr * dr + di * di;
        ((nr * dr + ni * di) / d, (ni * dr - nr * di) / d)
    }
    pub fn mag_db(&self, freq: f64, rate: f64) -> f64 {
        let (r, i) = self.response(2.0 * PI * freq / rate);
        10.0 * (r * r + i * i).max(1e-30).log10()
    }
}

fn w0(rate: f64, freq: f64) -> f64 {
    (2.0 * PI * freq / rate).clamp(1e-5, 0.98 * PI)
}
/// Impulse-invariant denominator of 1 + s/(Q w) + (s/w)^2.
fn poles(w: f64, q: f64) -> (f64, f64) {
    let d = 1.0 / (2.0 * q);
    let e = (-d * w).exp();
    let a1 = if d <= 1.0 { -2.0 * e * ((1.0 - d * d).sqrt() * w).cos() } else { -2.0 * e * ((d * d - 1.0).sqrt() * w).cosh() };
    (a1, (-2.0 * d * w).exp())
}
/// Numerator with prescribed |H|^2 at DC, Nyquist and wm over the denominator (1, a1, a2); minimum phase.
fn match3(a1: f64, a2: f64, h0: f64, hn: f64, wm: f64, hm: f64) -> Coefs {
    let (a0q, a1q, a2q) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let p1 = (wm / 2.0).sin().powi(2);
    let p0 = 1.0 - p1;
    let p2 = 4.0 * p0 * p1;
    let d = a0q * p0 + a1q * p1 + a2q * p2;
    let (b0q, b1q) = (h0 * a0q, hn * a1q);
    let b2q = (hm * d - b0q * p0 - b1q * p1) / p2;
    from_squares(b0q, b1q, b2q, a1, a2)
}
fn from_squares(b0q: f64, b1q: f64, b2q: f64, a1: f64, a2: f64) -> Coefs {
    let (s0, s1) = (b0q.max(0.0).sqrt(), b1q.max(0.0).sqrt());
    let w = 0.5 * (s0 + s1);
    let b0 = 0.5 * (w + (w * w + b2q).max(0.0).sqrt());
    Coefs { b0, b1: 0.5 * (s0 - s1), b2: if b0.abs() > 1e-300 { -b2q / (4.0 * b0) } else { 0.0 }, a1, a2 }
}

/// Analog-matched second order low pass.
pub fn lowpass(rate: f64, freq: f64, q: f64) -> Coefs {
    let w = w0(rate, freq);
    let (a1, a2) = poles(w, q);
    let (a0q, a1q, a2q) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let p1 = (w / 2.0).sin().powi(2);
    let p0 = 1.0 - p1;
    let r1 = (a0q * p0 + a1q * p1 + a2q * 4.0 * p0 * p1) * q * q;
    let b0q = a0q;
    let b1q = ((r1 - b0q * p0) / p1).max(0.0);
    let b0 = 0.5 * (b0q.sqrt() + b1q.sqrt());
    Coefs { b0, b1: b0q.sqrt() - b0, b2: 0.0, a1, a2 }
}
/// Analog-matched second order high pass.
pub fn highpass(rate: f64, freq: f64, q: f64) -> Coefs {
    let w = w0(rate, freq);
    let (a1, a2) = poles(w, q);
    let p1 = (w / 2.0).sin().powi(2);
    let p0 = 1.0 - p1;
    let d = (1.0 + a1 + a2).powi(2) * p0 + (1.0 - a1 + a2).powi(2) * p1 - 4.0 * a2 * 4.0 * p0 * p1;
    let b0 = q * d.max(0.0).sqrt() / (4.0 * p1);
    Coefs { b0, b1: -2.0 * b0, b2: b0, a1, a2 }
}
/// Analog-matched band pass, unity gain at the centre.
pub fn bandpass(rate: f64, freq: f64, q: f64) -> Coefs {
    let w = w0(rate, freq);
    let (a1, a2) = poles(w, q);
    let (a0q, a1q, a2q) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let p1 = (w / 2.0).sin().powi(2);
    let p0 = 1.0 - p1;
    let r1 = a0q * p0 + a1q * p1 + a2q * 4.0 * p0 * p1;
    let r2 = -a0q + a1q + 4.0 * (p0 - p1) * a2q;
    let b2q = (r1 - r2 * p1) / (4.0 * p1 * p1);
    let b1q = (r2 + 4.0 * (p1 - p0) * b2q).max(0.0);
    let b1 = -0.5 * b1q.sqrt();
    let b0 = 0.5 * ((b2q + b1 * b1).max(0.0).sqrt() - b1);
    Coefs { b0, b1, b2: -b0 - b1, a1, a2 }
}
/// Analog-matched bell, RBJ bandwidth convention (constant Q between boost and cut).
pub fn bell(rate: f64, freq: f64, q: f64, gain_db: f64) -> Coefs {
    if gain_db.abs() < 1e-6 {
        return Coefs::ID;
    }
    if gain_db < 0.0 {
        return bell(rate, freq, q, -gain_db).inverse();
    }
    let a = 10f64.powf(gain_db / 40.0);
    let g2 = a.powi(4);
    let w = w0(rate, freq);
    let (a1, a2) = poles(w, q * a);
    let (a0q, a1q, a2q) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let p1 = (w / 2.0).sin().powi(2);
    let p0 = 1.0 - p1;
    let r1 = (a0q * p0 + a1q * p1 + a2q * 4.0 * p0 * p1) * g2;
    let r2 = (-a0q + a1q + 4.0 * (p0 - p1) * a2q) * g2;
    let b2q = (r1 - r2 * p1 - a0q) / (4.0 * p1 * p1);
    let b1q = r2 + a0q + 4.0 * (p1 - p0) * b2q;
    let c = from_squares(a0q, b1q, b2q, a1, a2);
    if b1q >= 0.0 && c.stable() && c.inverse().stable() { c } else { rbj::bell(rate, freq, q, gain_db) }
}
/// Analog-matched high shelf (RBJ analog prototype with Q; +/-G/2 dB at `freq`).
pub fn high_shelf(rate: f64, freq: f64, q: f64, gain_db: f64) -> Coefs {
    if gain_db.abs() < 1e-6 {
        return Coefs::ID;
    }
    if gain_db > 0.0 {
        return high_shelf(rate, freq, q, -gain_db).inverse();
    }
    let a = 10f64.powf(gain_db / 40.0);
    let w = 2.0 * PI * (freq / rate).clamp(1e-6, 0.49);
    let (wp, wz) = (a.sqrt() * w, w / a.sqrt());
    let (a1, a2) = poles(wp.min(3.0), q);
    let h2 = |x: f64| {
        let x2 = (x / w).powi(2);
        a * a * ((1.0 - a * x2).powi(2) + a / (q * q) * x2) / ((a - x2).powi(2) + a / (q * q) * x2)
    };
    let wm = w.min(0.7 * PI);
    let m = match3(a1, a2, 1.0, h2(PI), wm, h2(wm));
    // resonant shelves: place the zeros by matched-Z instead, the dip must sit where the analog one does
    let t = smoothstep(((q - 0.8) / 0.5) as f32) as f64 * (1.0 - smoothstep(((wz - 0.75 * PI) / (0.2 * PI)) as f32) as f64);
    let mut c = m;
    if t > 0.0 {
        let (b1, b2) = poles(wz.min(3.1), q);
        let s = (1.0 + a1 + a2) / (1.0 + b1 + b2);
        c = m.lerp(&Coefs { b0: s, b1: b1 * s, b2: b2 * s, a1, a2 }, t);
    }
    if c.stable() && c.inverse().stable() { c } else { rbj::high_shelf(rate, freq, q, gain_db) }
}
pub fn low_shelf(rate: f64, freq: f64, q: f64, gain_db: f64) -> Coefs {
    if gain_db.abs() < 1e-6 { Coefs::ID } else { high_shelf(rate, freq, q, -gain_db).scaled(10f64.powf(gain_db / 20.0)) }
}
pub fn notch(rate: f64, freq: f64, q: f64) -> Coefs {
    let w = w0(rate, freq);
    let (a1, a2) = poles(w, q);
    let c = -2.0 * w.cos();
    let g = (1.0 + a1 + a2) / (2.0 + c);
    Coefs { b0: g, b1: c * g, b2: g, a1, a2 }
}
/// Second order all pass.
pub fn allpass(rate: f64, freq: f64, q: f64) -> Coefs {
    rbj::allpass(rate, freq, q)
}
/// One pole low pass (6 dB/oct) matched at DC and Nyquist.
pub fn lowpass1(rate: f64, freq: f64) -> Coefs {
    let w = w0(rate, freq);
    let p = (-w).exp();
    let hn = 1.0 / (1.0 + (PI / w).powi(2)).sqrt();
    let (sum, diff) = (1.0 - p, (1.0 + p) * hn);
    Coefs { b0: 0.5 * (sum + diff), b1: 0.5 * (sum - diff), b2: 0.0, a1: -p, a2: 0.0 }
}
/// One pole high pass (6 dB/oct) matched at Nyquist.
pub fn highpass1(rate: f64, freq: f64) -> Coefs {
    let w = w0(rate, freq);
    let p = (-w).exp();
    let hn = (PI / w) / (1.0 + (PI / w).powi(2)).sqrt();
    let b0 = 0.5 * (1.0 + p) * hn;
    Coefs { b0, b1: -b0, b2: 0.0, a1: -p, a2: 0.0 }
}
/// Bilinear-transform cookbook filters (exact power-complementary crossovers, reference for tests).
pub mod rbj {
    use super::*;
    fn pre(rate: f64, freq: f64, q: f64) -> (f64, f64) {
        let w = w0(rate, freq);
        (w.cos(), w.sin() / (2.0 * q))
    }
    pub fn lowpass(rate: f64, freq: f64, q: f64) -> Coefs {
        let (c, al) = pre(rate, freq, q);
        Coefs::norm((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al)
    }
    pub fn highpass(rate: f64, freq: f64, q: f64) -> Coefs {
        let (c, al) = pre(rate, freq, q);
        Coefs::norm((1.0 + c) / 2.0, -1.0 - c, (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al)
    }
    pub fn bandpass(rate: f64, freq: f64, q: f64) -> Coefs {
        let (c, al) = pre(rate, freq, q);
        Coefs::norm(al, 0.0, -al, 1.0 + al, -2.0 * c, 1.0 - al)
    }
    pub fn allpass(rate: f64, freq: f64, q: f64) -> Coefs {
        let (c, al) = pre(rate, freq, q);
        Coefs::norm(1.0 - al, -2.0 * c, 1.0 + al, 1.0 + al, -2.0 * c, 1.0 - al)
    }
    pub fn bell(rate: f64, freq: f64, q: f64, gain_db: f64) -> Coefs {
        let (c, al) = pre(rate, freq, q);
        let a = 10f64.powf(gain_db / 40.0);
        Coefs::norm(1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a)
    }
    pub fn high_shelf(rate: f64, freq: f64, q: f64, gain_db: f64) -> Coefs {
        let (c, al) = pre(rate, freq, q);
        let a = 10f64.powf(gain_db / 40.0);
        let s = 2.0 * a.sqrt() * al;
        Coefs::norm(
            a * ((a + 1.0) + (a - 1.0) * c + s),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
            a * ((a + 1.0) + (a - 1.0) * c - s),
            (a + 1.0) - (a - 1.0) * c + s,
            2.0 * ((a - 1.0) - (a + 1.0) * c),
            (a + 1.0) - (a - 1.0) * c - s,
        )
    }
}

/// Stereo TDF-II section.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    pub c: Coefs,
    s1: [f64; CH],
    s2: [f64; CH],
}
impl Default for Biquad {
    fn default() -> Self {
        Biquad::new(Coefs::ID)
    }
}
impl Biquad {
    pub fn new(c: Coefs) -> Self {
        Biquad { c, s1: [0.0; CH], s2: [0.0; CH] }
    }
    pub fn reset(&mut self) {
        self.s1 = [0.0; CH];
        self.s2 = [0.0; CH];
    }
    #[inline(always)]
    pub fn tick(&mut self, x: [f64; CH]) -> [f64; CH] {
        let c = &self.c;
        let mut y = [0.0; CH];
        for k in 0..CH {
            y[k] = c.b0.mul_add(x[k], self.s1[k]);
            self.s1[k] = c.b1.mul_add(x[k], (-c.a1).mul_add(y[k], self.s2[k]));
            self.s2[k] = c.b2.mul_add(x[k], -c.a2 * y[k]);
        }
        y
    }
    /// Single channel use (channel 0 state).
    #[inline(always)]
    pub fn tick1(&mut self, x: f64) -> f64 {
        let c = &self.c;
        let y = c.b0.mul_add(x, self.s1[0]);
        self.s1[0] = c.b1.mul_add(x, (-c.a1).mul_add(y, self.s2[0]));
        self.s2[0] = c.b2.mul_add(x, -c.a2 * y);
        y
    }
    pub fn settle(&mut self) {
        for k in 0..CH {
            flush64(&mut self.s1[k]);
            flush64(&mut self.s2[k]);
        }
    }
    pub fn process(&mut self, b: &mut Block) {
        cascade(std::slice::from_mut(self), b)
    }
    /// Runs with coefficients moving linearly from the current ones to `to` over the quantum.
    pub fn process_to(&mut self, to: Coefs, b: &mut Block) {
        if to == self.c {
            return self.process(b);
        }
        let k = 1.0 / Q as f64;
        let from = self.c;
        let [l, r] = &mut b.ch;
        for i in 0..Q {
            self.c = from.lerp(&to, (i + 1) as f64 * k);
            let y = self.tick([l[i] as f64, r[i] as f64]);
            l[i] = y[0] as f32;
            r[i] = y[1] as f32;
        }
        self.c = to;
        self.settle();
    }
}
fn run<const N: usize>(f: &mut [Biquad], b: &mut Block) {
    let Some(f) = f.first_chunk_mut::<N>() else { return };
    let mut v: [Biquad; N] = *f;
    let [l, r] = &mut b.ch;
    for i in 0..Q {
        let mut x = [l[i] as f64, r[i] as f64];
        for q in v.iter_mut() {
            x = q.tick(x);
        }
        l[i] = x[0] as f32;
        r[i] = x[1] as f32;
    }
    for q in v.iter_mut() {
        q.settle();
    }
    *f = v;
}
/// Serial cascade; sections are interleaved per sample, which hides the recursion latency.
pub fn cascade(f: &mut [Biquad], b: &mut Block) {
    let mut f = f;
    while !f.is_empty() {
        let n = f.len().min(6);
        let (head, tail) = f.split_at_mut(n);
        match n {
            1 => run::<1>(head, b),
            2 => run::<2>(head, b),
            3 => run::<3>(head, b),
            4 => run::<4>(head, b),
            5 => run::<5>(head, b),
            _ => run::<6>(head, b),
        }
        f = tail;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SR: f64 = 48000.0;
    fn freqs() -> impl Iterator<Item = f64> {
        (0..400).map(|i| 20.0 * (1000f64).powf(i as f64 / 399.0))
    }
    fn analog(f: f64, f0: f64, q: f64, num: [f64; 3], den: [f64; 3]) -> f64 {
        let _ = q;
        let x = f / f0;
        let m = |p: [f64; 3]| (p[0] - p[2] * x * x).powi(2) + (p[1] * x).powi(2);
        10.0 * (m(num) / m(den)).log10()
    }
    fn max_err(c: &Coefs, limit: f64, f: impl Fn(f64) -> f64) -> f64 {
        freqs().filter(|x| *x <= limit).map(|x| (c.mag_db(x, SR) - f(x)).abs()).fold(0.0, f64::max)
    }
    #[test]
    fn bells_follow_the_analog_prototype_to_20k() {
        for f0 in [30.0, 400.0, 2500.0, 8000.0, 12000.0, 16000.0] {
            for q in [0.5, 1.0, 4.0] {
                for g in [-18.0, -6.0, 3.0, 12.0, 18.0] {
                    let a = 10f64.powf(g / 40.0);
                    let c = bell(SR, f0, q, g);
                    assert!(c.stable());
                    let e = max_err(&c, 20000.0, |f| analog(f, f0, q, [1.0, a / q, 1.0], [1.0, 1.0 / (a * q), 1.0]));
                    assert!(e < 0.8, "bell {f0} q{q} g{g}: {e}");
                    assert!((c.mag_db(f0, SR) - g).abs() < 1e-6, "peak gain");
                }
            }
        }
    }
    #[test]
    fn shelves_follow_the_analog_prototype_to_20k() {
        for f0 in [60.0, 120.0, 1000.0, 8000.0, 12000.0, 16000.0] {
            for q in [0.5, 0.71, 1.0] {
                for g in [-12.0, -3.0, 6.0, 12.0] {
                    let a = 10f64.powf(g / 40.0);
                    let sa = a.sqrt() / q;
                    let h = high_shelf(SR, f0, q, g);
                    let e = max_err(&h, 20000.0, |f| analog(f, f0, q, [1.0, sa, a], [a, sa, 1.0]) + 20.0 * a.log10());
                    assert!(h.stable() && e < 0.5, "high shelf {f0} q{q} g{g}: {e}");
                    let l = low_shelf(SR, f0, q, g);
                    let e = max_err(&l, 20000.0, |f| analog(f, f0, q, [a, sa, 1.0], [1.0, sa, a]) + 20.0 * a.log10());
                    assert!(l.stable() && e < 0.5, "low shelf {f0} q{q} g{g}: {e}");
                    assert!((l.mag_db(1e-3, SR) - g).abs() < 1e-3);
                }
            }
        }
    }
    #[test]
    fn cuts_match_the_analog_prototype() {
        for f0 in [20.0, 40.0, 300.0, 5000.0] {
            for q in [0.5, std::f64::consts::FRAC_1_SQRT_2, 2.0] {
                let e = max_err(&highpass(SR, f0, q), 20000.0, |f| analog(f, f0, q, [0.0, 0.0, 1.0], [1.0, 1.0 / q, 1.0]));
                assert!(e < 0.35, "hp {f0} {q}: {e}");
            }
        }
        for f0 in [200.0, 5000.0, 12000.0, 18000.0] {
            for q in [0.5, std::f64::consts::FRAC_1_SQRT_2, 2.0] {
                let e = max_err(&lowpass(SR, f0, q), 16000.0, |f| analog(f, f0, q, [1.0, 0.0, 0.0], [1.0, 1.0 / q, 1.0]));
                assert!(e < 1.0, "lp {f0} {q}: {e}");
            }
        }
        for f0 in [100.0, 1000.0, 8000.0] {
            let e = max_err(&lowpass1(SR, f0), 20000.0, |f| -10.0 * (1.0 + (f / f0).powi(2)).log10());
            assert!(e < 1.0, "lp1 {f0}: {e}");
            let e = max_err(&highpass1(SR, f0), 20000.0, |f| -10.0 * (1.0 + (f0 / f).powi(2)).log10());
            assert!(e < 0.6, "hp1 {f0}: {e}");
        }
    }
    #[test]
    fn processing_matches_the_transfer_function() {
        let c = bell(SR, 1000.0, 2.0, 9.0);
        for f in [100.0, 1000.0, 3000.0, 10000.0] {
            let mut q = [Biquad::new(c), Biquad::new(lowpass(SR, 6000.0, 0.7))];
            let mut peak = 0.0f32;
            for blk in 0..400 {
                let mut b = Block::ZERO;
                for i in 0..Q {
                    let s = (2.0 * PI * f * (blk * Q + i) as f64 / SR).sin() as f32;
                    b.ch = [
                        {
                            let mut c = b.ch[0];
                            c[i] = s;
                            c
                        },
                        {
                            let mut c = b.ch[1];
                            c[i] = -s;
                            c
                        },
                    ];
                }
                cascade(&mut q, &mut b);
                if blk > 300 {
                    peak = peak.max(b.peak_max());
                }
            }
            let want = c.mag_db(f, SR) + lowpass(SR, 6000.0, 0.7).mag_db(f, SR);
            assert!((20.0 * peak.log10() as f64 - want).abs() < 0.12, "{f}: {} vs {want}", 20.0 * peak.log10());
        }
    }
    #[test]
    fn gain_sweeps_are_click_free() {
        // a 100 Hz tone through a low shelf gliding by 24 dB in 13 ms: no sample step beyond what the louder tone itself has
        let mut q = Biquad::default();
        let (mut last, mut step, mut g) = (0.0f32, 0.0f32, 0.0f64);
        for blk in 0..600 {
            let mut b = Block::ZERO;
            for i in 0..Q {
                let s = (2.0 * PI * 100.0 * (blk * Q + i) as f64 / SR).sin() as f32 * 0.2;
                b.ch[0][i] = s;
                b.ch[1][i] = s;
            }
            let to = if blk % 100 < 50 { -12.0 } else { 12.0 };
            g += (to - g) * 0.1;
            q.process_to(low_shelf(SR, 500.0, 0.71, g), &mut b);
            for i in 0..Q {
                step = step.max((b.ch[0][i] - last).abs());
                last = b.ch[0][i];
            }
        }
        assert!(step < 0.2 * 4.0 * 2.0 * PI as f32 * 100.0 / 48000.0 * 1.3, "step {step}");
    }
}
