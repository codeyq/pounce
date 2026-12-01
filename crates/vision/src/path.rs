//! Smooth paths under constraints: the sum of absolute first, second and third differences is minimized, which gives segments that stand still,
//! move evenly or accelerate evenly (what a tripod, a dolly or a fluid head would do), while linear bounds always hold.
//!
//! Solved by iteratively reweighted least squares with a logarithmic barrier; every iteration is one banded Cholesky factorization, so the cost
//! grows linearly with the number of frames.
use pn_base::*;
use rayon::prelude::*;

/// A linear expression: sum(coef * x[index]) + constant.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub terms: Vec<(u32, f64)>,
    pub constant: f64,
}
impl Row {
    pub fn new(terms: &[(usize, f64)]) -> Row {
        Row { terms: terms.iter().map(|t| (t.0 as u32, t.1)).collect(), constant: 0.0 }
    }
    /// Merges repeated indices.
    fn compact(&mut self) {
        self.terms.sort_by_key(|t| t.0);
        let mut out: Vec<(u32, f64)> = Vec::with_capacity(self.terms.len());
        for t in &self.terms {
            match out.last_mut() {
                Some(l) if l.0 == t.0 => l.1 += t.1,
                _ => out.push(*t),
            }
        }
        out.retain(|t| t.1 != 0.0);
        self.terms = out;
    }
}
#[derive(Clone, Debug, Default)]
pub struct Problem {
    pub n: usize,
    /// weight * |row|
    pub smooth: Vec<(Row, f64)>,
    /// lo <= row <= hi
    pub bounds: Vec<(Row, f64, f64)>,
    /// weight / 2 * (x[i] - target)^2
    pub pull: Vec<(usize, f64, f64)>,
    /// What counts as a small difference (about a pixel), in the units of x.
    pub unit: f64,
}

/// Rows one after the other in memory.
struct Rows {
    start: Vec<usize>,
    at: Vec<u32>,
    coef: Vec<f64>,
    constant: Vec<f64>,
}
/// Rows worked on at once. Sums are made per part and then in order, so the result does not depend on how many threads there are.
const PART: usize = 4096;
impl Rows {
    fn new<'a>(rows: impl Iterator<Item = &'a Row>) -> Rows {
        let mut o = Rows { start: vec![0], at: vec![], coef: vec![], constant: vec![] };
        for r in rows {
            o.at.extend(r.terms.iter().map(|t| t.0));
            o.coef.extend(r.terms.iter().map(|t| t.1));
            o.constant.push(r.constant);
            o.start.push(o.at.len());
        }
        o
    }
    fn len(&self) -> usize {
        self.constant.len()
    }
    fn terms(&self, r: usize) -> (&[u32], &[f64]) {
        let k = self.start[r]..self.start[r + 1];
        (&self.at[k.clone()], &self.coef[k])
    }
    fn dot(&self, r: usize, x: &[f64]) -> f64 {
        let (at, c) = self.terms(r);
        at.iter().zip(c).map(|(i, c)| x[*i as usize] * c).sum()
    }
    fn values(&self, x: &[f64]) -> Vec<f64> {
        let mut o = vec![0.0; self.len()];
        o.par_chunks_mut(PART).enumerate().for_each(|(p, o)| {
            for (k, o) in o.iter_mut().enumerate() {
                let r = p * PART + k;
                *o = self.dot(r, x) + self.constant[r]
            }
        });
        o
    }
    /// Differences `values` makes of a change of x.
    fn changes(&self, d: &[f64]) -> Vec<f64> {
        let mut o = vec![0.0; self.len()];
        o.par_chunks_mut(PART).enumerate().for_each(|(p, o)| o.iter_mut().enumerate().for_each(|(k, o)| *o = self.dot(p * PART + k, d)));
        o
    }
    /// Adds sum(weight r r') to the matrix and sum(slope r) to the gradient; `f`: weight and slope of a row.
    fn gather(&self, h: &mut Band, g: &mut [f64], f: impl Fn(usize) -> (f64, f64) + Sync) {
        let w = h.bw + 1;
        let parts: Vec<(usize, Vec<f64>, Vec<f64>)> = (0..self.len().div_ceil(PART))
            .into_par_iter()
            .map(|p| {
                let rows = p * PART..((p + 1) * PART).min(self.len());
                let at = &self.at[self.start[rows.start]..self.start[rows.end]];
                let (lo, hi) = (at.iter().min().map_or(0, |v| *v as usize), at.iter().max().map_or(0, |v| *v as usize + 1));
                let (mut a, mut g) = (vec![0.0; (hi - lo) * w], vec![0.0; hi - lo]);
                for r in rows {
                    let (weight, slope) = f(r);
                    let (at, c) = self.terms(r);
                    for (k, (i, ci)) in at.iter().zip(c).enumerate() {
                        let i = *i as usize;
                        g[i - lo] += slope * ci;
                        let row = &mut a[(i - lo) * w..(i - lo + 1) * w];
                        let q = weight * ci;
                        for (j, cj) in at[..=k].iter().zip(c) {
                            row[w - 1 + *j as usize - i] += q * cj
                        }
                    }
                }
                (lo, a, g)
            })
            .collect();
        for (lo, a, part) in parts {
            h.a[lo * w..lo * w + a.len()].iter_mut().zip(a).for_each(|(o, v)| *o += v);
            g[lo..lo + part.len()].iter_mut().zip(part).for_each(|(o, v)| *o += v);
        }
    }
}
/// Sum in parts, added in order.
fn sum(n: usize, f: impl Fn(usize) -> f64 + Sync) -> f64 {
    let parts: Vec<f64> = (0..n.div_ceil(PART)).into_par_iter().map(|p| (p * PART..((p + 1) * PART).min(n)).map(&f).sum()).collect();
    parts.iter().sum()
}
/// Lower band of a symmetric matrix: row i holds columns i - bw ..= i.
struct Band {
    n: usize,
    bw: usize,
    a: Vec<f64>,
}
impl Band {
    fn new(n: usize, bw: usize) -> Band {
        Band { n, bw, a: vec![0.0; n * (bw + 1)] }
    }
    fn diagonal(&mut self, i: usize) -> &mut f64 {
        &mut self.a[i * (self.bw + 1) + self.bw]
    }
    /// Factor in place; false when not positive definite.
    fn factor(&mut self) -> bool {
        let (bw, w) = (self.bw, self.bw + 1);
        for i in 0..self.n {
            let first = i.saturating_sub(bw);
            let (done, rest) = self.a.split_at_mut(i * w);
            // row i, from column i - bw on
            let row = &mut rest[..w];
            for j in first..i {
                let above = &done[j * w..(j + 1) * w];
                // columns both rows have: from i - bw on, the one above starts bw further left
                let shift = i - j;
                let n = j - first;
                let s: f64 = row[w - 1 + first - i..][..n].iter().zip(&above[w - 1 + first - j..][..n]).map(|(a, b)| a * b).sum();
                let c = w - 1 - shift;
                row[c] = (row[c] - s) / above[w - 1];
            }
            let s: f64 = row[..w - 1].iter().map(|v| v * v).sum();
            let d = row[w - 1] - s;
            if !(d > 0.0 && d.is_finite()) {
                return false;
            }
            row[w - 1] = d.sqrt();
        }
        true
    }
    fn solve(&self, b: &mut [f64]) {
        let w = self.bw + 1;
        for i in 0..self.n {
            let first = i.saturating_sub(self.bw);
            let row = &self.a[i * w..(i + 1) * w];
            let s: f64 = row[w - 1 + first - i..w - 1].iter().zip(&b[first..i]).map(|(a, b)| a * b).sum();
            b[i] = (b[i] - s) / row[w - 1];
        }
        for i in (0..self.n).rev() {
            let first = i.saturating_sub(self.bw);
            let row = &self.a[i * w..(i + 1) * w];
            let v = b[i] / row[w - 1];
            b[i] = v;
            b[first..i].iter_mut().zip(&row[w - 1 + first - i..w - 1]).for_each(|(b, a)| *b -= a * v);
        }
    }
}

/// `start` must satisfy every bound strictly.
pub fn solve(p: Problem, start: Vec<f64>) -> Result<Vec<f64>> {
    // once into the pool, not for every sum
    rayon::scope(|_| solve_here(p, start))
}
fn solve_here(mut p: Problem, start: Vec<f64>) -> Result<Vec<f64>> {
    ensure!(start.len() == p.n, "path: start has the wrong length");
    p.smooth.iter_mut().for_each(|r| r.0.compact());
    p.bounds.iter_mut().for_each(|r| r.0.compact());
    let mut bw = 1;
    for r in p.smooth.iter().map(|r| &r.0).chain(p.bounds.iter().map(|b| &b.0)) {
        if let (Some(a), Some(b)) = (r.terms.first(), r.terms.last()) {
            ensure!((b.0 as usize) < p.n, "path: index out of range");
            bw = bw.max((b.0 - a.0) as usize);
        }
    }
    let smooth = Rows::new(p.smooth.iter().map(|r| &r.0));
    let bounds = Rows::new(p.bounds.iter().map(|r| &r.0));
    let weight: Vec<f64> = p.smooth.iter().map(|r| r.1).collect();
    let range: Vec<(f64, f64)> = p.bounds.iter().map(|r| (r.1, r.2)).collect();
    let mut x = start;
    // every row is kept as its value at x, so a step along d costs no more than x + k d
    let (mut sv, mut bv) = (smooth.values(&x), bounds.values(&x));
    for (v, (lo, hi)) in bv.iter().zip(&range) {
        ensure!(v > lo && v < hi, "path: the starting point violates a bound ({lo} < {v} < {hi})");
    }
    const STAGES: usize = 11;
    let (e0, e1) = (p.unit * 40.0, p.unit * 0.02);
    let scale = weight.iter().copied().fold(0.0, f64::max).max(1e-9) * p.unit;
    let (t0, t1) = (scale * 2.0, scale * 1e-4);
    // what keeps free directions (a constant offset nobody constrains) in place
    let ridge = scale / (p.unit * p.unit) * 1e-9;
    let mut h = Band::new(p.n, bw);
    for stage in 0..STAGES {
        let k = stage as f64 / (STAGES - 1) as f64;
        let (eps, tau) = (e0 * (e1 / e0).powf(k), t0 * (t1 / t0).powf(k));
        let near = |v: f64| (v * v + eps * eps).sqrt();
        let cost = |x: &[f64], sv: &[f64], bv: &[f64]| -> f64 {
            let outside = bv.par_iter().zip(&range).with_min_len(PART).any(|(v, (lo, hi))| v <= lo || v >= hi);
            if outside {
                return f64::INFINITY;
            }
            sum(sv.len(), |r| weight[r] * near(sv[r]))
                + p.pull.iter().map(|(i, t, w)| 0.5 * w * (x[*i] - t).powi(2)).sum::<f64>()
                // a product of two, not two logarithms
                - tau * sum(bv.len(), |r| ((bv[r] - range[r].0) * (range[r].1 - bv[r])).ln())
        };
        let mut here = cost(&x, &sv, &bv);
        for _ in 0..12 {
            h.a.fill(0.0);
            let mut g = vec![0.0; p.n];
            smooth.gather(&mut h, &mut g, |r| {
                let q = weight[r] / near(sv[r]);
                (q, -q * sv[r])
            });
            bounds.gather(&mut h, &mut g, |r| {
                let (a, b) = (1.0 / (bv[r] - range[r].0), 1.0 / (range[r].1 - bv[r]));
                (tau * (a * a + b * b), tau * (a - b))
            });
            for (i, t, w) in &p.pull {
                *h.diagonal(*i) += w;
                g[*i] -= w * (x[*i] - t);
            }
            (0..p.n).for_each(|i| *h.diagonal(i) += ridge);
            let slope = g.clone();
            ensure!(h.factor(), "path: the system is singular");
            h.solve(&mut g);
            let d = g;
            let (sd, bd) = (smooth.changes(&d), bounds.changes(&d));
            // as far as the bounds allow
            let mut reach = 1.0f64;
            for ((v, dv), (lo, hi)) in bv.iter().zip(&bd).zip(&range) {
                if *dv > 0.0 {
                    reach = reach.min(0.97 * (hi - v) / dv);
                } else if *dv < 0.0 {
                    reach = reach.min(0.97 * (lo - v) / dv);
                }
            }
            let gain: f64 = slope.iter().zip(&d).map(|(a, b)| a * b).sum();
            let mut k = reach;
            let mut moved = false;
            let along =
                |v: &[f64], d: &[f64], k: f64| -> Vec<f64> { v.par_iter().zip(d).with_min_len(PART).map(|(v, d)| v + k * d).collect() };
            for _ in 0..14 {
                let y = (along(&x, &d, k), along(&sv, &sd, k), along(&bv, &bd, k));
                let f = cost(&y.0, &y.1, &y.2);
                if f <= here - 1e-4 * k * gain {
                    let size = d.iter().map(|v| v.abs()).fold(0.0, f64::max) * k;
                    let better = here - f;
                    (x, sv, bv) = y;
                    here = f;
                    moved = size > p.unit * 1e-3 && better > here.abs() * 1e-10;
                    break;
                }
                k *= 0.5;
            }
            if !moved {
                break;
            }
        }
        // rounding of many steps does not add up
        (sv, bv) = (smooth.values(&x), bounds.values(&x));
    }
    Ok(x)
}

/// Weights of the first, second and third difference.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Smoothness {
    pub still: f64,
    pub even: f64,
    pub eased: f64,
}
impl Smoothness {
    /// Cinematic default: prefers standing still, then even moves, with gentle starts and stops.
    pub const CINEMATIC: Smoothness = Smoothness { still: 10.0, even: 10.0, eased: 100.0 };
    pub const LOCKED: Smoothness = Smoothness { still: 100.0, even: 1.0, eased: 1.0 };
}
/// One-dimensional path through `lo[i] < x[i] < hi[i]`, weakly drawn to `target`.
pub fn corridor(lo: &[f64], hi: &[f64], target: &[f64], attract: f64, s: Smoothness, unit: f64) -> Result<Vec<f64>> {
    let n = lo.len();
    ensure!(hi.len() == n && target.len() == n, "path: lengths differ");
    let mut p = Problem { n, unit, ..Default::default() };
    for i in 0..n {
        if i + 1 < n {
            p.smooth.push((Row::new(&[(i + 1, 1.0), (i, -1.0)]), s.still));
        }
        if i + 2 < n {
            p.smooth.push((Row::new(&[(i + 2, 1.0), (i + 1, -2.0), (i, 1.0)]), s.even));
        }
        if i + 3 < n {
            p.smooth.push((Row::new(&[(i + 3, 1.0), (i + 2, -3.0), (i + 1, 3.0), (i, -1.0)]), s.eased));
        }
        p.bounds.push((Row::new(&[(i, 1.0)]), lo[i], hi[i]));
        if attract > 0.0 {
            p.pull.push((i, target[i], attract));
        }
    }
    let start = (0..n).map(|i| target[i].clamp(lo[i] + (hi[i] - lo[i]) * 0.02, hi[i] - (hi[i] - lo[i]) * 0.02)).collect();
    solve(p, start)
}
/// Gaussian weights for -r..=r, normalized.
pub fn gaussian(sigma: f64) -> Vec<f64> {
    let r = (sigma * 3.0).ceil().max(1.0) as i64;
    let w: Vec<f64> = (-r..=r).map(|i| (-0.5 * (i as f64 / sigma.max(1e-6)).powi(2)).exp()).collect();
    let s: f64 = w.iter().sum();
    w.into_iter().map(|v| v / s).collect()
}
/// Median over 2 r + 1 values: follows steps exactly, ignores what comes and goes within the window.
pub fn running_median(v: &[f64], r: usize) -> Vec<f64> {
    (0..v.len())
        .map(|i| {
            let mut w = v[i.saturating_sub(r)..(i + r + 1).min(v.len())].to_vec();
            let m = w.len() / 2;
            *w.select_nth_unstable_by(m, f64::total_cmp).1
        })
        .collect()
}
/// Smooth curve that never exceeds `v`: the running minimum over 2 r + 1 frames, averaged over the same span.
pub fn lower_envelope(v: &[f64], r: usize) -> Vec<f64> {
    let n = v.len();
    let at = |i: usize, f: &dyn Fn(usize) -> f64, sum: bool| {
        let (a, b) = (i.saturating_sub(r), (i + r).min(n - 1));
        if sum { (a..=b).map(f).sum::<f64>() / (b - a + 1) as f64 } else { (a..=b).map(f).fold(f64::MAX, f64::min) }
    };
    let low: Vec<f64> = (0..n).map(|i| at(i, &|k| v[k], false)).collect();
    (0..n).map(|i| at(i, &|k| low[k], true)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::Rng;
    #[test]
    fn banded_solver_matches_a_dense_one() {
        let mut r = Rng::new(4);
        let (n, bw) = (40, 5);
        let mut b = Band::new(n, bw);
        let mut dense = vec![vec![0.0; n]; n];
        for _ in 0..200 {
            let i = r.below(n - bw);
            let row = Row::new(&(0..=bw).map(|k| (i + k, r.normal())).collect::<Vec<_>>());
            Rows::new([&row].into_iter()).gather(&mut b, &mut vec![0.0; n], |_| (1.0, 0.0));
            for (p, a) in &row.terms {
                for (q, c) in &row.terms {
                    dense[*p as usize][*q as usize] += a * c;
                }
            }
        }
        for i in 0..n {
            *b.diagonal(i) += 0.1;
            dense[i][i] += 0.1;
        }
        let want: Vec<f64> = (0..n).map(|_| r.normal()).collect();
        let mut rhs: Vec<f64> = (0..n).map(|i| (0..n).map(|j| dense[i][j] * want[j]).sum()).collect();
        assert!(b.factor());
        b.solve(&mut rhs);
        assert!(rhs.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-8));
    }
    #[test]
    fn a_wide_corridor_gives_a_tripod_and_a_moving_one_a_smooth_pan() {
        let mut r = Rng::new(9);
        let n = 300;
        let shake: Vec<f64> = (0..n).map(|_| r.normal() * 0.004).collect();
        let (lo, hi): (Vec<f64>, Vec<f64>) = (0..n).map(|i| (shake[i] - 0.05, shake[i] + 0.05)).unzip();
        let x = corridor(&lo, &hi, &shake, 0.0, Smoothness::CINEMATIC, 5e-4).unwrap();
        let span = x.iter().cloned().fold(f64::MIN, f64::max) - x.iter().cloned().fold(f64::MAX, f64::min);
        assert!(span < 2e-4, "a camera that could stand still moved by {span}");
        // an intended pan with shake: the result is a smooth pan inside the corridor
        let base: Vec<f64> = (0..n).map(|i| if i < 100 { 0.0 } else { (i as f64 - 100.0) * 0.004 }).collect();
        let (lo, hi): (Vec<f64>, Vec<f64>) = (0..n).map(|i| (base[i] + shake[i] - 0.05, base[i] + shake[i] + 0.05)).unzip();
        let x = corridor(&lo, &hi, &base, 0.0, Smoothness::CINEMATIC, 5e-4).unwrap();
        assert!((0..n).all(|i| x[i] > lo[i] && x[i] < hi[i]));
        let jerk = |v: &[f64]| v.windows(4).map(|w| (w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).abs()).sum::<f64>();
        let raw: Vec<f64> = (0..n).map(|i| base[i] + shake[i]).collect();
        assert!(jerk(&x) < jerk(&raw) * 1e-3, "{} {}", jerk(&x), jerk(&raw));
    }
    #[test]
    fn bounds_hold_and_bad_starts_are_refused() {
        let p =
            Problem { n: 1, unit: 1e-3, bounds: vec![(Row::new(&[(0, 1.0)]), 0.0, 1.0)], pull: vec![(0, 5.0, 1.0)], ..Default::default() };
        assert!(solve(p.clone(), vec![2.0]).is_err());
        let x = solve(p, vec![0.5]).unwrap();
        assert!(x[0] > 0.9 && x[0] < 1.0, "{x:?}");
    }
    #[test]
    fn ten_thousand_frames_are_quick() {
        let n = 10_000;
        let (lo, hi): (Vec<f64>, Vec<f64>) = (0..n)
            .map(|i| {
                let c = (i as f64 * 0.003).sin();
                (c - 0.06, c + 0.06)
            })
            .unzip();
        let t: Vec<f64> = lo.iter().zip(&hi).map(|(a, b)| (a + b) * 0.5).collect();
        let start = std::time::Instant::now();
        let x = corridor(&lo, &hi, &t, 0.0, Smoothness::CINEMATIC, 5e-4).unwrap();
        assert!((0..n).all(|i| x[i] > lo[i] && x[i] < hi[i]));
        assert!(start.elapsed().as_secs_f64() < 20.0, "{:?}", start.elapsed());
    }
    #[test]
    fn envelopes_never_exceed_the_signal() {
        let mut r = Rng::new(2);
        let v: Vec<f64> = (0..200).map(|_| r.unit()).collect();
        let e = lower_envelope(&v, 7);
        assert!(e.iter().zip(&v).all(|(e, v)| *e <= v + 1e-12));
        assert!((gaussian(3.0).iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }
}
