//! A table of few points that is as near to what it stands for as such a table can be (color-lut-export): not what lies at its points, but what its tetrahedra
//! are nearest to everywhere; and where its points lie, when a curve may stand in front of it.
use crate::Mat3;

type V = [f64; 3];
fn at(n: usize, i: [usize; 3]) -> usize {
    i[2] * n * n + i[1] * n + i[0]
}
/// The four points a colour is read from and their shares (as `Lut::sample`).
fn corners(n: usize, c: [f32; 3]) -> [(u32, f32); 4] {
    let m = (n - 1) as f32;
    let p = c.map(|x| x.clamp(0.0, 1.0) * m);
    let i: [usize; 3] = std::array::from_fn(|k| (p[k] as usize).min(n - 2));
    let f: [f32; 3] = std::array::from_fn(|k| p[k] - i[k] as f32);
    let mut o = [0usize, 1, 2];
    o.sort_by(|a, b| f[*b].total_cmp(&f[*a]));
    let mut q = i;
    let mut out = [(at(n, q) as u32, 1.0 - f[o[0]]); 4];
    for k in 0..3 {
        q[o[k]] += 1;
        out[k + 1] = (at(n, q) as u32, if k < 2 { f[o[k]] - f[o[k + 1]] } else { f[o[2]] });
    }
    out
}
fn read(t: &[V], w: &[(u32, f32); 4]) -> V {
    let mut s = [0.0; 3];
    for (j, w) in w {
        (0..3).for_each(|k| s[k] += t[*j as usize][k] * *w as f64)
    }
    s
}
/// A code as it is seen, roughly even (Oklab of Rec.709 at gamma 2.4): what a difference counts for.
pub fn seen(c: V) -> V {
    const CONES: Mat3 = Mat3([0.4122214708, 0.5363325363, 0.0514459929, 0.2119034982, 0.6806995451, 0.1073969566, 0.0883024619, 0.2817188376, 0.6299787005]);
    let l = CONES.apply(c.map(|v| v.clamp(0.0, 1.0).powf(2.4))).map(f64::cbrt);
    [0.2104542553 * l[0] + 0.7936177850 * l[1] - 0.0040720468 * l[2], 1.9779984951 * l[0] - 2.4285922050 * l[1] + 0.4505937099 * l[2], 0.0259040371 * l[0] + 0.7827717662 * l[1] - 0.8086757660 * l[2]]
}
fn apart(a: V, b: V) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}
/// A table of n points a side that is nearest to `want` at `codes` (through the curves, if there are any), beginning with `start`. `display`: a difference counts as
/// it is seen; else as the codes are. What is far off counts more from round to round.
pub fn fit(n: usize, start: &[[f32; 3]], codes: &[[f32; 3]], want: &[[f32; 3]], display: bool) -> Vec<[f32; 3]> {
    const ROUNDS: usize = 4;
    const STEPS: usize = 10;
    const HOLD: f64 = 1e-3;
    let shares: Vec<[(u32, f32); 4]> = codes.iter().map(|c| corners(n, *c)).collect();
    let want: Vec<V> = want.iter().map(|v| v.map(|x| x as f64)).collect();
    let first: Vec<V> = start.iter().map(|v| v.map(|x| x as f64)).collect();
    let mut x = first.clone();
    let mut weight = vec![1.0f64; codes.len()];
    let dot = |a: &[V], b: &[V]| -> V { a.iter().zip(b).fold([0.0; 3], |s, (a, b)| std::array::from_fn(|k| s[k] + a[k] * b[k])) };
    for round in 0..ROUNDS {
        // conjugate gradients on the normal equations, every channel by itself
        let times = |v: &[V]| -> Vec<V> {
            let mut o: Vec<V> = v.iter().map(|q| q.map(|y| y * HOLD)).collect();
            for (w, g) in shares.iter().zip(&weight) {
                let s = read(v, w);
                for (j, w) in w {
                    (0..3).for_each(|k| o[*j as usize][k] += s[k] * *w as f64 * g)
                }
            }
            o
        };
        let mut r: Vec<V> = first.iter().map(|q| q.map(|y| y * HOLD)).collect();
        for ((w, d), g) in shares.iter().zip(&want).zip(&weight) {
            for (j, w) in w {
                (0..3).for_each(|k| r[*j as usize][k] += d[k] * *w as f64 * g)
            }
        }
        let ax = times(&x);
        r.iter_mut().zip(&ax).for_each(|(r, a)| (0..3).for_each(|k| r[k] -= a[k]));
        let mut p = r.clone();
        let mut rr = dot(&r, &r);
        for _ in 0..STEPS {
            let ap = times(&p);
            let pap = dot(&p, &ap);
            let step: V = std::array::from_fn(|k| if pap[k] > 0.0 { rr[k] / pap[k] } else { 0.0 });
            for i in 0..x.len() {
                (0..3).for_each(|k| {
                    x[i][k] += step[k] * p[i][k];
                    r[i][k] -= step[k] * ap[i][k]
                })
            }
            let new = dot(&r, &r);
            for i in 0..p.len() {
                (0..3).for_each(|k| p[i][k] = r[i][k] + if rr[k] > 0.0 { new[k] / rr[k] } else { 0.0 } * p[i][k])
            }
            rr = new;
        }
        if round + 1 == ROUNDS {
            break;
        }
        let off: Vec<(f64, f64)> = shares
            .iter()
            .zip(&want)
            .map(|(w, d)| {
                let g = read(&x, w);
                (if display { apart(seen(g), seen(*d)) } else { apart(g, *d) }, apart(g, *d))
            })
            .collect();
        let top = off.iter().map(|e| e.0).fold(1e-9, f64::max);
        for (w, e) in weight.iter_mut().zip(&off) {
            let counts = if e.1 > 1e-7 { (e.0 / e.1).min(20.0).powi(2) } else { 1.0 };
            *w = (*w * (counts * (e.0 / top).max(0.02).powi(2)).max(1e-12)).sqrt();
        }
        let all = weight.iter().sum::<f64>() / weight.len().max(1) as f64;
        weight.iter_mut().for_each(|w| *w /= all.max(1e-12));
    }
    x.into_iter().map(|v| v.map(|y| y as f32)).collect()
}
/// Where the points of a table lie best: a rising curve for each channel, from a table of m points a side, more of them where what comes out bends most.
pub fn curves(m: usize, table: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let lab: Vec<V> = table.iter().map(|c| seen(c.map(|v| v as f64))).collect();
    let mut out = vec![[0f32; 3]; m];
    for axis in 0..3 {
        let mut d = vec![0f64; m];
        for b in 0..m {
            for g in 0..m {
                for r in 0..m {
                    let q = [r, g, b];
                    if q[axis] == 0 || q[axis] == m - 1 {
                        continue;
                    }
                    let (mut p, mut n) = (q, q);
                    p[axis] -= 1;
                    n[axis] += 1;
                    let (x, y, z) = (lab[at(m, p)], lab[at(m, q)], lab[at(m, n)]);
                    d[q[axis]] += (0..3).map(|k| (x[k] - 2.0 * y[k] + z[k]).powi(2)).sum::<f64>();
                }
            }
        }
        let mut d: Vec<f64> = d.iter().map(|x| (x / (m * m) as f64).powf(0.25)).collect();
        (d[0], d[m - 1]) = (d[1], d[m - 2]);
        let mean = d.iter().sum::<f64>() / m as f64 + 1e-12;
        // (no place without points: a fifth of them evenly)
        let d: Vec<f64> = d.iter().map(|x| 0.8 * x / mean + 0.2).collect();
        let smooth: Vec<f64> = (0..m)
            .map(|i| {
                let near = i.saturating_sub(2)..(i + 3).min(m);
                let n = near.len() as f64;
                near.map(|j| d[j]).sum::<f64>() / n
            })
            .collect();
        let mut sum = vec![0.0; m];
        (1..m).for_each(|i| sum[i] = sum[i - 1] + 0.5 * (smooth[i] + smooth[i - 1]));
        (0..m).for_each(|i| out[i][axis] = (sum[i] / sum[m - 1]) as f32)
    }
    out
}
/// What a curve makes of a code, and the code that it makes this of.
pub fn bent(curve: &[[f32; 3]], k: usize, x: f32) -> f32 {
    let p = x.clamp(0.0, 1.0) * (curve.len() - 1) as f32;
    let i = (p as usize).min(curve.len() - 2);
    curve[i][k] + (curve[i + 1][k] - curve[i][k]) * (p - i as f32)
}
pub fn straight(curve: &[[f32; 3]], k: usize, y: f32) -> f32 {
    let i = curve.partition_point(|c| c[k] <= y).clamp(1, curve.len() - 1);
    let (a, b) = (curve[i - 1][k], curve[i][k]);
    (i as f32 - 1.0 + (y - a) / (b - a).max(1e-12)) / (curve.len() - 1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lut;
    fn f(c: [f32; 3]) -> [f32; 3] {
        let l = c.map(|v| (v as f64 * 6.0).exp() - 1.0);
        let t = |x: f64| (x / (x + 20.0) * 1.05).powf(1.0 / 2.4) as f32;
        [t(0.9 * l[0] + 0.1 * l[1]), t(0.05 * l[0] + 0.95 * l[1]), t(0.1 * l[1] + 0.9 * l[2])]
    }
    fn lattice(m: usize) -> Vec<[f32; 3]> {
        Lut::from_fn(m, "", |c| c).table
    }
    /// The same points and the same reading: a table that was fitted is nearer, in the mean and at its worst; what a table can be exactly it is.
    #[test]
    fn a_fitted_table_is_nearer_than_a_sampled_one() {
        let codes = lattice(33);
        let want: Vec<_> = codes.iter().map(|c| f(*c)).collect();
        for n in [9, 17] {
            let sampled = Lut::from_fn(n, "", f);
            let fitted = Lut { table: fit(n, &sampled.table, &codes, &want, true), ..sampled.clone() };
            let off = |l: &Lut| {
                let mut e: Vec<f64> = (0..20000u32).map(|i| [0, 1, 2].map(|k| (i.wrapping_mul(2654435761).wrapping_add(0x9e3779b9u32.wrapping_mul(k)).wrapping_mul(1664525) >> 8) as f32 / 16777216.0)).map(|c| apart(seen(l.sample(c).map(|v| v as f64)), seen(f(c).map(|v| v as f64)))).collect();
                e.sort_by(f64::total_cmp);
                (e.iter().sum::<f64>() / e.len() as f64, e[e.len() * 99 / 100])
            };
            let (a, b) = (off(&sampled), off(&fitted));
            assert!(b.0 < a.0 * 0.8 && b.1 < a.1 * 0.9, "{n}: {a:?} {b:?}");
        }
        // an affine map is one
        let g = |c: [f32; 3]| [0.1 + 0.5 * c[0], 0.9 - 0.3 * c[1], 0.2 * c[0] + 0.6 * c[2]];
        let l = Lut::from_fn(5, "", g);
        let t = fit(5, &l.table, &codes, &codes.iter().map(|c| g(*c)).collect::<Vec<_>>(), false);
        assert!(t.iter().zip(&l.table).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5)));
    }
    #[test]
    fn curves_rise_and_go_back() {
        let m = 33;
        let t: Vec<_> = lattice(m).iter().map(|c| f(*c)).collect();
        let c = curves(m, &t);
        for k in 0..3 {
            assert!(c[0][k] == 0.0 && (c[m - 1][k] - 1.0).abs() < 1e-6 && c.windows(2).all(|w| w[1][k] > w[0][k]));
            for i in 0..=200 {
                let x = i as f32 / 200.0;
                assert!((straight(&c, k, bent(&c, k, x)) - x).abs() < 1e-4);
            }
        }
    }
}
