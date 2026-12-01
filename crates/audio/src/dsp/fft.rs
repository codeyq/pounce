//! Own FFT: Stockham autosort (radix 4 + one radix 2 pass), split re/im layout so that the butterflies vectorize, generic over f32/f64.
use std::f64::consts::PI;
use std::ops::{Add, AddAssign, Mul, Neg, Sub};

pub trait Real:
    Copy + Send + Sync + Default + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> + Neg<Output = Self> + AddAssign + 'static
{
    fn of(v: f64) -> Self;
    fn f64(self) -> f64;
}
impl Real for f32 {
    fn of(v: f64) -> Self {
        v as f32
    }
    fn f64(self) -> f64 {
        self as f64
    }
}
impl Real for f64 {
    fn of(v: f64) -> Self {
        v
    }
    fn f64(self) -> f64 {
        self
    }
}

struct Pass<T> {
    radix: usize,
    /// Sub-transform length at this pass and stride.
    n: usize,
    s: usize,
    /// cos/sin of w^p, w^2p, w^3p, each `n / radix` long (only w^p for radix 2).
    tw: Vec<[Vec<T>; 2]>,
}
/// Complex FFT of a power-of-two length.
pub struct Fft<T: Real> {
    n: usize,
    passes: Vec<Pass<T>>,
    wre: Vec<T>,
    wim: Vec<T>,
}
impl<T: Real> Fft<T> {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two(), "FFT length must be a power of two");
        let mut passes = vec![];
        let (mut m, mut s) = (n, 1);
        while m > 1 {
            let radix = if m.trailing_zeros() % 2 == 1 { 2 } else { 4 };
            let q = m / radix;
            let tw = (1..radix)
                .map(|k| {
                    let a = |p: usize| -2.0 * PI * ((p * k) % m) as f64 / m as f64;
                    [(0..q).map(|p| T::of(a(p).cos())).collect(), (0..q).map(|p| T::of(a(p).sin())).collect()]
                })
                .collect();
            passes.push(Pass { radix, n: m, s, tw });
            m /= radix;
            s *= radix;
        }
        Fft { n, passes, wre: vec![T::default(); n], wim: vec![T::default(); n] }
    }
    pub fn len(&self) -> usize {
        self.n
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    /// In-place forward transform (e^{-i...}, unscaled).
    pub fn forward(&mut self, re: &mut [T], im: &mut [T]) {
        let n = self.n;
        let (re, im) = (&mut re[..n], &mut im[..n]);
        let (wre, wim) = (&mut self.wre[..], &mut self.wim[..]);
        let mut flip = false;
        for p in &self.passes {
            if flip {
                pass(p, wre, wim, re, im);
            } else {
                pass(p, re, im, wre, wim);
            }
            flip = !flip;
        }
        if flip {
            re.copy_from_slice(wre);
            im.copy_from_slice(wim);
        }
    }
    /// In-place inverse transform, unscaled (multiply by 1/n yourself).
    pub fn inverse(&mut self, re: &mut [T], im: &mut [T]) {
        self.forward(im, re)
    }
}
fn pass<T: Real>(p: &Pass<T>, xr: &[T], xi: &[T], yr: &mut [T], yi: &mut [T]) {
    let (n, s) = (p.n, p.s);
    if p.radix == 2 {
        let m = n / 2;
        let (xr0, xr1) = xr.split_at(m * s);
        let (xi0, xi1) = xi.split_at(m * s);
        for k in 0..m {
            let (wr, wi) = (p.tw[0][0][k], p.tw[0][1][k]);
            let r = k * s..(k + 1) * s;
            let (ar, ai, br, bi) = (&xr0[r.clone()], &xi0[r.clone()], &xr1[r.clone()], &xi1[r]);
            let (y0r, y1r) = yr[2 * k * s..(2 * k + 2) * s].split_at_mut(s);
            let (y0i, y1i) = yi[2 * k * s..(2 * k + 2) * s].split_at_mut(s);
            for q in 0..s {
                let (dr, di) = (ar[q] - br[q], ai[q] - bi[q]);
                y0r[q] = ar[q] + br[q];
                y0i[q] = ai[q] + bi[q];
                y1r[q] = dr * wr - di * wi;
                y1i[q] = dr * wi + di * wr;
            }
        }
        return;
    }
    let m = n / 4;
    let split = |x: &[T]| -> [std::ops::Range<usize>; 4] {
        debug_assert_eq!(x.len(), 4 * m * s);
        std::array::from_fn(|k| k * m * s..(k + 1) * m * s)
    };
    let rg = split(xr);
    let (x0r, x1r, x2r, x3r) = (&xr[rg[0].clone()], &xr[rg[1].clone()], &xr[rg[2].clone()], &xr[rg[3].clone()]);
    let (x0i, x1i, x2i, x3i) = (&xi[rg[0].clone()], &xi[rg[1].clone()], &xi[rg[2].clone()], &xi[rg[3].clone()]);
    let (w1r, w1i, w2r, w2i, w3r, w3i) =
        (&p.tw[0][0][..m], &p.tw[0][1][..m], &p.tw[1][0][..m], &p.tw[1][1][..m], &p.tw[2][0][..m], &p.tw[2][1][..m]);
    if s == 1 {
        let (x0r, x1r, x2r, x3r, x0i, x1i, x2i, x3i) =
            (&x0r[..m], &x1r[..m], &x2r[..m], &x3r[..m], &x0i[..m], &x1i[..m], &x2i[..m], &x3i[..m]);
        for (k, (yr, yi)) in yr.as_chunks_mut::<4>().0.iter_mut().zip(yi.as_chunks_mut::<4>().0).enumerate().take(m) {
            let (apcr, apci, amcr, amci) = (x0r[k] + x2r[k], x0i[k] + x2i[k], x0r[k] - x2r[k], x0i[k] - x2i[k]);
            let (bpdr, bpdi, bmdr, bmdi) = (x1r[k] + x3r[k], x1i[k] + x3i[k], x1r[k] - x3r[k], x1i[k] - x3i[k]);
            // j * (b - d) = (-bmdi, bmdr)
            let (t1r, t1i) = (amcr + bmdi, amci - bmdr);
            let (t2r, t2i) = (apcr - bpdr, apci - bpdi);
            let (t3r, t3i) = (amcr - bmdi, amci + bmdr);
            yr[0] = apcr + bpdr;
            yi[0] = apci + bpdi;
            yr[1] = t1r * w1r[k] - t1i * w1i[k];
            yi[1] = t1r * w1i[k] + t1i * w1r[k];
            yr[2] = t2r * w2r[k] - t2i * w2i[k];
            yi[2] = t2r * w2i[k] + t2i * w2r[k];
            yr[3] = t3r * w3r[k] - t3i * w3i[k];
            yi[3] = t3r * w3i[k] + t3i * w3r[k];
        }
        return;
    }
    for k in 0..m {
        let (a1r, a1i, a2r, a2i, a3r, a3i) = (w1r[k], w1i[k], w2r[k], w2i[k], w3r[k], w3i[k]);
        let r = k * s..(k + 1) * s;
        let (ar, br, cr, dr) = (&x0r[r.clone()], &x1r[r.clone()], &x2r[r.clone()], &x3r[r.clone()]);
        let (ai, bi, ci, di) = (&x0i[r.clone()], &x1i[r.clone()], &x2i[r.clone()], &x3i[r]);
        let (y0r, y) = yr[4 * k * s..(4 * k + 4) * s].split_at_mut(s);
        let (y1r, y) = y.split_at_mut(s);
        let (y2r, y3r) = y.split_at_mut(s);
        let (y0i, y) = yi[4 * k * s..(4 * k + 4) * s].split_at_mut(s);
        let (y1i, y) = y.split_at_mut(s);
        let (y2i, y3i) = y.split_at_mut(s);
        for q in 0..s {
            let (apcr, apci, amcr, amci) = (ar[q] + cr[q], ai[q] + ci[q], ar[q] - cr[q], ai[q] - ci[q]);
            let (bpdr, bpdi, bmdr, bmdi) = (br[q] + dr[q], bi[q] + di[q], br[q] - dr[q], bi[q] - di[q]);
            let (t1r, t1i) = (amcr + bmdi, amci - bmdr);
            let (t2r, t2i) = (apcr - bpdr, apci - bpdi);
            let (t3r, t3i) = (amcr - bmdi, amci + bmdr);
            y0r[q] = apcr + bpdr;
            y0i[q] = apci + bpdi;
            y1r[q] = t1r * a1r - t1i * a1i;
            y1i[q] = t1r * a1i + t1i * a1r;
            y2r[q] = t2r * a2r - t2i * a2i;
            y2i[q] = t2r * a2i + t2i * a2r;
            y3r[q] = t3r * a3r - t3i * a3i;
            y3i[q] = t3r * a3i + t3i * a3r;
        }
    }
}

/// Real FFT of even power-of-two length n ↔ n/2 + 1 bins.
pub struct RealFft<T: Real> {
    n: usize,
    half: Fft<T>,
    /// e^{-2πik/n}
    cos: Vec<T>,
    sin: Vec<T>,
    zr: Vec<T>,
    zi: Vec<T>,
}
impl<T: Real> RealFft<T> {
    pub fn new(n: usize) -> Self {
        assert!(n >= 4 && n.is_power_of_two());
        let m = n / 2;
        let a = |k: usize| -2.0 * PI * k as f64 / n as f64;
        RealFft {
            n,
            half: Fft::new(m),
            cos: (0..=m).map(|k| T::of(a(k).cos())).collect(),
            sin: (0..=m).map(|k| T::of(a(k).sin())).collect(),
            zr: vec![T::default(); m],
            zi: vec![T::default(); m],
        }
    }
    pub fn len(&self) -> usize {
        self.n
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }
    /// Unscaled forward transform.
    pub fn forward(&mut self, x: &[T], re: &mut [T], im: &mut [T]) {
        let m = self.n / 2;
        let (x, re, im) = (&x[..self.n], &mut re[..m + 1], &mut im[..m + 1]);
        for ((p, zr), zi) in x.as_chunks::<2>().0.iter().zip(&mut self.zr).zip(&mut self.zi) {
            *zr = p[0];
            *zi = p[1];
        }
        self.half.forward(&mut self.zr, &mut self.zi);
        let h = T::of(0.5);
        for k in 0..=m {
            let (i, j) = (if k == m { 0 } else { k }, if k == 0 { 0 } else { m - k });
            let (ar, ai, br, bi) = (self.zr[i], self.zi[i], self.zr[j], -self.zi[j]);
            let (er, ei) = ((ar + br) * h, (ai + bi) * h);
            // O = -i/2 (a - b)
            let (or, oi) = ((ai - bi) * h, (br - ar) * h);
            let (c, s) = (self.cos[k], self.sin[k]);
            re[k] = er + or * c - oi * s;
            im[k] = ei + or * s + oi * c;
        }
    }
    /// Inverse transform scaled by 1/n (round trip is exact).
    pub fn inverse(&mut self, re: &[T], im: &[T], x: &mut [T]) {
        let m = self.n / 2;
        let (re, im, x) = (&re[..m + 1], &im[..m + 1], &mut x[..self.n]);
        let g = T::of(0.5 / m as f64);
        for k in 0..m {
            let (ar, ai, br, bi) = (re[k], im[k], re[m - k], -im[m - k]);
            let (er, ei) = (ar + br, ai + bi);
            let (dr, di) = (ar - br, ai - bi);
            // O = (a - b) * e^{+2πik/n}; Z = E + iO
            let (c, s) = (self.cos[k], -self.sin[k]);
            let (or, oi) = (dr * c - di * s, dr * s + di * c);
            self.zr[k] = (er - oi) * g;
            self.zi[k] = (ei + or) * g;
        }
        self.half.inverse(&mut self.zr, &mut self.zi);
        for ((p, zr), zi) in x.as_chunks_mut::<2>().0.iter_mut().zip(&self.zr).zip(&self.zi) {
            p[0] = *zr;
            p[1] = *zi;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::math::Rng;
    fn naive(re: &[f64], im: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let n = re.len();
        let (mut or, mut oi) = (vec![0.0; n], vec![0.0; n]);
        for k in 0..n {
            for t in 0..n {
                let a = -2.0 * PI * ((k * t) % n) as f64 / n as f64;
                or[k] += re[t] * a.cos() - im[t] * a.sin();
                oi[k] += re[t] * a.sin() + im[t] * a.cos();
            }
        }
        (or, oi)
    }
    #[test]
    fn complex_matches_dft() {
        let mut rng = Rng(1);
        for lg in 0..=10 {
            let n = 1usize << lg;
            let re: Vec<f64> = (0..n).map(|_| rng.bipolar() as f64).collect();
            let im: Vec<f64> = (0..n).map(|_| rng.bipolar() as f64).collect();
            let (er, ei) = naive(&re, &im);
            let (mut a, mut b) = (re.clone(), im.clone());
            let mut f = Fft::<f64>::new(n);
            f.forward(&mut a, &mut b);
            for k in 0..n {
                assert!((a[k] - er[k]).abs() < 1e-10 * n as f64 && (b[k] - ei[k]).abs() < 1e-10 * n as f64, "n {n} k {k}");
            }
            f.inverse(&mut a, &mut b);
            for k in 0..n {
                assert!((a[k] / n as f64 - re[k]).abs() < 1e-12 && (b[k] / n as f64 - im[k]).abs() < 1e-12);
            }
        }
    }
    #[test]
    fn real_matches_dft_and_round_trips() {
        let mut rng = Rng(2);
        for lg in 2..=15 {
            let n = 1usize << lg;
            let x: Vec<f32> = (0..n).map(|_| rng.bipolar()).collect();
            let mut f = RealFft::<f32>::new(n);
            let (mut re, mut im, mut y) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1], vec![0.0; n]);
            f.forward(&x, &mut re, &mut im);
            if n <= 1024 {
                let (er, ei) = naive(&x.iter().map(|v| *v as f64).collect::<Vec<_>>(), &vec![0.0; n]);
                for k in 0..=n / 2 {
                    assert!((re[k] as f64 - er[k]).abs() < 2e-6 * n as f64 && (im[k] as f64 - ei[k]).abs() < 2e-6 * n as f64);
                }
            }
            // Parseval
            let et: f64 = x.iter().map(|v| *v as f64 * *v as f64).sum();
            let ef: f64 = (0..=n / 2)
                .map(|k| (re[k] as f64).powi(2) + (im[k] as f64).powi(2))
                .enumerate()
                .map(|(k, e)| if k == 0 || k == n / 2 { e } else { 2.0 * e })
                .sum::<f64>()
                / n as f64;
            assert!((et / ef - 1.0).abs() < 1e-5);
            f.inverse(&re, &im, &mut y);
            let err = x.iter().zip(&y).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(err < 2e-6, "n {n} err {err}");
        }
    }
}
