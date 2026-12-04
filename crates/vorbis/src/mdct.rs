//! The inverse transform (4.3.7): y[n] = sum of X[k] cos(2 pi / N (n + 1/2 + N/4) (k + 1/2)), k below N/2, by a DCT of type IV and a complex Fourier transform of a
//! quarter of its length.
use std::f64::consts::PI;

type C = (f32, f32);
fn mul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}
pub struct Mdct {
    /// Lines of a spectrum: N/2.
    m: usize,
    twist: Vec<C>,
    roots: Vec<C>,
    t: Vec<C>,
    u: Vec<f32>,
}
impl Mdct {
    /// `n`: samples of a block, a power of two from 64 on.
    pub fn new(n: usize) -> Mdct {
        let m = n / 2;
        let at = |a: f64| (a.cos() as f32, a.sin() as f32);
        Mdct {
            m,
            twist: (0..m / 2).map(|k| at(-PI * (8 * k + 1) as f64 / (8 * m) as f64)).collect(),
            roots: (0..m / 4).map(|k| at(-2.0 * PI * k as f64 / (m / 2) as f64)).collect(),
            t: vec![(0.0, 0.0); m / 2],
            u: vec![0.0; m],
        }
    }
    fn fourier(&mut self) {
        let (t, n) = (&mut self.t, self.m / 2);
        let bits = n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                t.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            let step = n / (2 * half);
            for part in t.chunks_exact_mut(2 * half) {
                let (a, b) = part.split_at_mut(half);
                for (k, (a, b)) in a.iter_mut().zip(b).enumerate() {
                    let x = mul(*b, self.roots[k * step]);
                    (*a, *b) = ((a.0 + x.0, a.1 + x.1), (a.0 - x.0, a.1 - x.1));
                }
            }
            half *= 2;
        }
    }
    /// `x`: N/2 lines; `y`: N samples.
    pub fn inverse(&mut self, x: &[f32], y: &mut [f32]) {
        let m = self.m;
        for k in 0..m / 2 {
            self.t[k] = mul((x[2 * k], x[m - 1 - 2 * k]), self.twist[k]);
        }
        self.fourier();
        for k in 0..m / 2 {
            let c = mul(self.t[k], self.twist[k]);
            (self.u[2 * k], self.u[m - 1 - 2 * k]) = (c.0, -c.1);
        }
        let (u, h) = (&self.u, m / 2);
        for n in 0..h {
            y[n] = u[n + h];
            y[3 * h + n] = -u[n];
        }
        for n in 0..m {
            y[h + n] = -u[m - 1 - n];
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn as_the_formula_says() {
        for n in [64usize, 128, 256, 2048] {
            let x: Vec<f32> = (0..n / 2).map(|k| ((k * 7919 + 13) % 101) as f32 / 50.0 - 1.0).collect();
            let mut y = vec![0.0; n];
            Mdct::new(n).inverse(&x, &mut y);
            for i in (0..n).step_by(n / 64) {
                let w: f64 = x.iter().enumerate().map(|(k, v)| *v as f64 * (2.0 * PI / n as f64 * (i as f64 + 0.5 + n as f64 / 4.0) * (k as f64 + 0.5)).cos()).sum();
                assert!((w - y[i] as f64).abs() < 2e-3, "{n} {i}: {w} {}", y[i]);
            }
        }
    }
}
