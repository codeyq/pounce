//! What a display makes of codes, from readings: a curve for each of its three colours and their sum, and over it what is left between that and what was measured (a spline by
//! all readings: Duchon 1977, the polyharmonic spline |r|³ and a plane; of more readings than that can be done with in a moment, B-splines of finer and finer lattices: Lee, Wolberg and Shin,
//! Scattered data interpolation with multilevel B-splines, IEEE Transactions on Visualization and Computer Graphics 3 (3), 1997); and the way back, from light to the codes that make it.
use super::*;
use crate::Lut;

/// Points a side of the table of what is left.
const N: usize = 33;
/// How much a reading may be off without bending the spline (readings are a little different every time).
const SMOOTH: f64 = 5e-3;
/// As many readings as one spline goes through all of: its sums grow with their third power. (The largest set of Pounce's own has 777.)
const SPLINE: usize = 900;

/// A curve through points: straight where it can be, never down where the points go up (Fritsch and Carlson 1980).
#[derive(Clone, Debug)]
struct Curve {
    x: Vec<f64>,
    y: Vec<f64>,
    m: Vec<f64>,
}
impl Curve {
    fn new(p: &[(f64, f64)]) -> Curve {
        let (x, y): (Vec<f64>, Vec<f64>) = p.iter().copied().unzip();
        let n = x.len();
        let d: Vec<f64> = (0..n - 1).map(|i| (y[i + 1] - y[i]) / (x[i + 1] - x[i])).collect();
        let m = (0..n)
            .map(|i| match i {
                0 => d[0],
                i if i == n - 1 => d[n - 2],
                i if d[i - 1] * d[i] <= 0.0 => 0.0,
                i => {
                    let (a, b) = (x[i] - x[i - 1], x[i + 1] - x[i]);
                    let (w, v) = (2.0 * b + a, b + 2.0 * a);
                    (w + v) / (w / d[i - 1] + v / d[i])
                }
            })
            .collect();
        Curve { x, y, m }
    }
    fn at(&self, v: f64) -> f64 {
        let n = self.x.len();
        let v = v.clamp(self.x[0], self.x[n - 1]);
        let i = self.x.partition_point(|x| *x <= v).clamp(1, n - 1) - 1;
        let h = self.x[i + 1] - self.x[i];
        let t = (v - self.x[i]) / h;
        let (a, b) = (t * t * (3.0 - 2.0 * t), t * (1.0 - t));
        self.y[i] * (1.0 - a) + self.y[i + 1] * a + h * b * (self.m[i] * (1.0 - t) - self.m[i + 1] * t)
    }
}
#[derive(Clone, Debug)]
pub struct Model {
    /// Of codes to the share of a colour's light, as its root of 2.4.
    curves: [Curve; 3],
    /// The light of each colour alone, and of none.
    colours: [Light; 3],
    black: Light,
    /// The light that white has: what roots are counted from.
    white: Light,
    /// N³ points, red the fastest: what is left, in roots.
    left: Vec<[f64; 3]>,
}
/// The knot of the roots of light that curves are made of.
const ROOT: f64 = 2.4;

impl Model {
    pub fn fit(r: &[Reading]) -> Result<Model> {
        let none = lacks(r);
        ensure!(none.is_empty(), "the readings do not say what the display does: {} is missing (white, black, and at least three steps of red, green and blue each)", none.join(", "));
        // one reading of each colour
        let mut all: Vec<Reading> = vec![];
        if r.len() <= SPLINE {
            for x in r {
                if !all.iter().any(|y| near(x.code, y.code, SAME)) {
                    all.push(Reading { code: x.code, light: mean(r, x.code).unwrap_or(x.light) })
                }
            }
        } else {
            // (the same, without holding each against every other one: those of one small box)
            let mut boxes: std::collections::BTreeMap<[i64; 3], (Reading, f64)> = Default::default();
            for x in r {
                let b = boxes.entry(x.code.map(|c| (c / (2.0 * SAME)).round() as i64)).or_insert((Reading { code: x.code, light: [0.0; 3] }, 0.0));
                (0..3).for_each(|i| b.0.light[i] += x.light[i]);
                b.1 += 1.0
            }
            all.extend(boxes.into_values().map(|(x, n)| Reading { code: x.code, light: x.light.map(|l| l / n) }))
        }
        let at = |c: [f64; 3]| mean(&all, c).unwrap_or_default();
        let (black, white) = (at([0.0; 3]), at([1.0; 3]));
        ensure!(white[1] > 0.5 && white.iter().all(|x| *x > 0.0) && white[1] > black[1] * 2.0, "white is measured as {:.2} cd/m² and black as {:.2}: is the probe on the patch?", white[1], black[1]);
        let colours: [Light; 3] = std::array::from_fn(|k| {
            let l = at(std::array::from_fn(|i| if i == k { 1.0 } else { 0.0 }));
            std::array::from_fn(|i| l[i] - black[i])
        });
        let m = Mat3([colours[0][0], colours[1][0], colours[2][0], colours[0][1], colours[1][1], colours[2][1], colours[0][2], colours[1][2], colours[2][2]]);
        ensure!(m.inverse().0.iter().all(|x| x.is_finite() && x.abs() < 1e6) && colours.iter().all(|c| c[1] > 0.0), "red, green and blue are measured as the same colour: is the probe on the patch?");
        let curves = std::array::from_fn(|k| {
            let c = colours[k];
            let of = |l: Light| (0..3).map(|i| (l[i] - black[i]) * c[i]).sum::<f64>() / c.iter().map(|x| x * x).sum::<f64>();
            let mut p: Vec<(f64, f64)> = all.iter().filter(|x| (0..3).all(|i| (x.code[i] > 0.0) == (i == k))).map(|x| (x.code[k], of(x.light).max(0.0).powf(1.0 / ROOT))).collect();
            p.push((0.0, 0.0));
            p.sort_by(|a, b| a.0.total_cmp(&b.0));
            // (readings that go down are a probe's chance)
            let mut top = 0.0f64;
            p.iter_mut().for_each(|x| {
                top = top.max(x.1);
                x.1 = top
            });
            Curve::new(&p)
        });
        let mut o = Model { curves, colours, black, white, left: vec![] };
        let left: Vec<[f64; 3]> = all
            .iter()
            .map(|x| {
                let (a, b) = (o.roots(x.light), o.roots(o.sum(x.code)));
                std::array::from_fn(|i| a[i] - b[i])
            })
            .collect();
        let codes: Vec<[f64; 3]> = all.iter().map(|x| x.code).collect();
        if codes.len() > SPLINE {
            o.left = lattices(&codes, &left);
            return Ok(o);
        }
        let w = spline(&codes, &left).context("the readings cannot be made into a model of the display")?;
        let g = |i: usize| i as f64 / (N - 1) as f64;
        o.left = (0..N * N * N)
            .map(|i| {
                let p = [g(i % N), g(i / N % N), g(i / N / N)];
                let mut v = [0.0; 3];
                for (c, w) in codes.iter().zip(&w) {
                    let r = distance(p, *c).powi(3);
                    (0..3).for_each(|k| v[k] += w[k] * r)
                }
                let n = codes.len();
                std::array::from_fn(|k| v[k] + w[n][k] + (0..3).map(|i| w[n + 1 + i][k] * p[i]).sum::<f64>())
            })
            .collect();
        Ok(o)
    }
    fn roots(&self, l: Light) -> [f64; 3] {
        std::array::from_fn(|i| f(l[i].max(0.0) / self.white[i]))
    }
    /// The three colours together.
    fn sum(&self, c: [f64; 3]) -> Light {
        let t: [f64; 3] = std::array::from_fn(|k| self.curves[k].at(c[k]).max(0.0).powf(ROOT));
        std::array::from_fn(|i| self.black[i] + (0..3).map(|k| t[k] * self.colours[k][i]).sum::<f64>())
    }
    fn left(&self, c: [f64; 3]) -> [f64; 3] {
        let p = c.map(|x| x.clamp(0.0, 1.0) * (N - 1) as f64);
        let i = p.map(|x| (x as usize).min(N - 2));
        let t: [f64; 3] = std::array::from_fn(|k| p[k] - i[k] as f64);
        let mut v = [0.0; 3];
        for m in 0..8 {
            let on = |k: usize| m >> k & 1;
            let w: f64 = (0..3).map(|k| if on(k) == 1 { t[k] } else { 1.0 - t[k] }).product();
            let q = self.left[(i[2] + on(2)) * N * N + (i[1] + on(1)) * N + i[0] + on(0)];
            (0..3).for_each(|k| v[k] += w * q[k])
        }
        v
    }
    /// What the display makes of a code, as CIE L*a*b* against its own white.
    fn seen(&self, c: [f64; 3]) -> [f64; 3] {
        let (a, b) = (self.roots(self.sum(c)), self.left(c));
        lab_of(std::array::from_fn(|i| a[i] + b[i]))
    }
    /// The light of a code.
    pub fn light(&self, c: [f64; 3]) -> Light {
        let (a, b) = (self.roots(self.sum(c)), self.left(c));
        std::array::from_fn(|i| {
            let v = a[i] + b[i];
            let t = v * v * v;
            self.white[i] * if t > 216.0 / 24389.0 { t } else { ((116.0 * v - 16.0) * 27.0 / 24389.0).max(0.0) }
        })
    }
    /// The code whose light is the nearest (in CIE L*a*b*), and how far it is (CIE 1976). `from`: where it is looked for.
    pub fn code(&self, l: Light, from: [f64; 3]) -> ([f64; 3], f64) {
        let want = lab(l, self.white);
        let miss = |c: [f64; 3]| {
            let s = self.seen(c);
            let e: [f64; 3] = std::array::from_fn(|i| s[i] - want[i]);
            (e, e.iter().map(|x| x * x).sum::<f64>())
        };
        let mut x = from.map(|v| v.clamp(0.0, 1.0));
        let (mut e, mut err) = miss(x);
        let mut damp = 1e-3;
        for _ in 0..40 {
            if err < 1e-8 {
                break;
            }
            // (Levenberg and Marquardt, inside of the cube)
            const H: f64 = 1e-3;
            let j: [[f64; 3]; 3] = std::array::from_fn(|k| {
                let (mut a, mut b) = (x, x);
                a[k] = (x[k] - H).max(0.0);
                b[k] = (x[k] + H).min(1.0);
                let (p, q) = (self.seen(a), self.seen(b));
                std::array::from_fn(|i| (q[i] - p[i]) / (b[k] - a[k]))
            });
            let g: [f64; 3] = std::array::from_fn(|k| (0..3).map(|i| j[k][i] * e[i]).sum());
            let stuck: [bool; 3] = std::array::from_fn(|k| x[k] <= 0.0 && g[k] > 0.0 || x[k] >= 1.0 && g[k] < 0.0);
            let mut a = [0.0; 9];
            for p in 0..3 {
                for q in 0..3 {
                    a[p * 3 + q] = match stuck[p] || stuck[q] {
                        true => (p == q) as u8 as f64,
                        false => (0..3).map(|i| j[p][i] * j[q][i]).sum::<f64>() + if p == q { damp * (1.0 + j[p].iter().map(|v| v * v).sum::<f64>()) } else { 0.0 },
                    }
                }
            }
            let d = Mat3(a).inverse().apply(std::array::from_fn(|k| if stuck[k] { 0.0 } else { -g[k] }));
            if !d.iter().all(|v| v.is_finite()) {
                break;
            }
            let y: [f64; 3] = std::array::from_fn(|k| (x[k] + d[k]).clamp(0.0, 1.0));
            let (e2, err2) = miss(y);
            if err2 < err {
                let still = near(x, y, 1e-7);
                (x, e, err) = (y, e2, err2);
                damp = (damp / 5.0).max(1e-9);
                if still {
                    break;
                }
            } else {
                damp *= 6.0;
                if damp > 1e6 {
                    break;
                }
            }
        }
        (x, err.sqrt())
    }
    /// The code of a light as the three colours alone have it: where the search begins.
    fn start(&self, l: Light) -> [f64; 3] {
        let c = &self.colours;
        let m = Mat3([c[0][0], c[1][0], c[2][0], c[0][1], c[1][1], c[2][1], c[0][2], c[1][2], c[2][2]]);
        let t = m.inverse().apply(std::array::from_fn(|i| l[i] - self.black[i]));
        std::array::from_fn(|k| {
            let want = t[k].max(0.0).powf(1.0 / ROOT);
            let (mut a, mut b) = (0.0, 1.0);
            for _ in 0..24 {
                let m = (a + b) / 2.0;
                if self.curves[k].at(m) < want { a = m } else { b = m }
            }
            (a + b) / 2.0
        })
    }
    pub fn black(&self) -> Light {
        self.black
    }
    /// The most light, in cd/m², that the display has for this white.
    pub fn most(&self, white: Xy) -> f64 {
        let w = white_xyz(white);
        let there = |y: f64| {
            let l = w.map(|x| x * y);
            self.code(l, self.start(l)).1 < 0.02
        };
        let (mut a, mut b) = (0.0, self.white[1] * 1.2);
        for _ in 0..24 {
            let m = (a + b) / 2.0;
            if there(m) { a = m } else { b = m }
        }
        a
    }
    /// The codes that make the display what it should be for a code.
    pub fn corrected(&self, t: &Target, code: [f64; 3]) -> ([f64; 3], f64) {
        // (black is the display's own, which no code makes darker)
        if code == [0.0; 3] && t.black == self.black {
            return (code, 0.0);
        }
        let l = t.light(code);
        self.code(l, self.start(l))
    }
    /// The same of every code, as a LUT of `n` points a side.
    pub fn lut(&self, t: &Target, n: usize, title: &str) -> Lut {
        Lut::from_fn(n, title, |c| self.corrected(t, c.map(f64::from)).0.map(|x| x as f32))
    }
}
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
/// The cubic B-spline at a place between 0 and 1 of a lattice of `m` parts: the first of the four points that count there, and how much each does.
fn basis(p: f64, m: usize) -> (usize, [f64; 4]) {
    let x = p.clamp(0.0, 1.0) * m as f64;
    let i = (x as usize).min(m - 1);
    let t = x - i as f64;
    (i, [(1.0 - t).powi(3) / 6.0, (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0, (-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) / 6.0, t * t * t / 6.0])
}
/// Values at points as a table of N³ points (as `Model::left`): a coarse lattice of B-splines, then what is left of it by one of twice as many parts, and so on, up to about as many parts as
/// there are readings a side; that one three times, which brings it onto them. It takes as long as there are readings.
fn lattices(at: &[[f64; 3]], v: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let most = (at.len() as f64).cbrt() as usize;
    let mut parts: Vec<usize> = [2, 4, 8, 16].into_iter().filter(|m| *m == 2 || *m <= most).collect();
    let last = parts[parts.len() - 1];
    parts.extend([last, last]);
    let (mut rest, mut out) = (v.to_vec(), vec![[0.0; 3]; N * N * N]);
    for m in parts {
        let k = m + 3;
        let on: Vec<[(usize, [f64; 4]); 3]> = at.iter().map(|p| p.map(|x| basis(x, m))).collect();
        let around = |b: &[(usize, [f64; 4]); 3], f: &mut dyn FnMut(usize, f64)| {
            for z in 0..4 {
                for y in 0..4 {
                    let (w, i) = (b[2].1[z] * b[1].1[y], ((b[2].0 + z) * k + b[1].0 + y) * k + b[0].0);
                    (0..4).for_each(|x| f(i + x, w * b[0].1[x]))
                }
            }
        };
        let mut sum = vec![([0.0; 3], 0.0f64); k * k * k];
        for (b, d) in on.iter().zip(&rest) {
            let all: f64 = b.iter().map(|x| x.1.iter().map(|w| w * w).sum::<f64>()).product();
            around(b, &mut |i, w| {
                let (s, q) = (&mut sum[i], w * w);
                (0..3).for_each(|c| s.0[c] += q * w * d[c] / all);
                s.1 += q
            })
        }
        let lattice: Vec<[f64; 3]> = sum.into_iter().map(|(s, n)| if n > 0.0 { s.map(|x| x / n) } else { [0.0; 3] }).collect();
        for (b, d) in on.iter().zip(&mut rest) {
            around(b, &mut |i, w| (0..3).for_each(|c| d[c] -= w * lattice[i][c]))
        }
        // the table: along one side after the other
        let side: Vec<(usize, [f64; 4])> = (0..N).map(|i| basis(i as f64 / (N - 1) as f64, m)).collect();
        let along = |from: &[[f64; 3]], apart: usize, (outer, inner): (usize, usize)| {
            // `outer` blocks of `apart` lines of k points become blocks of N
            let mut to = vec![[0.0; 3]; outer * N * inner];
            for o in 0..outer {
                for (n, (i, w)) in side.iter().enumerate() {
                    for x in 0..inner {
                        let t = &mut to[(o * N + n) * inner + x];
                        for q in 0..4 {
                            let f = from[(o * apart + i + q) * inner + x];
                            (0..3).for_each(|c| t[c] += w[q] * f[c])
                        }
                    }
                }
            }
            to
        };
        let x = along(&lattice, k, (k * k, 1));
        let y = along(&x, k, (k, N));
        let z = along(&y, k, (1, N * N));
        out.iter_mut().zip(z).for_each(|(a, b)| (0..3).for_each(|c| a[c] += b[c]))
    }
    out
}
/// Weights of the spline through values at points, and behind them a plane: four rows.
fn spline(at: &[[f64; 3]], v: &[[f64; 3]]) -> Option<Vec<[f64; 3]>> {
    let n = at.len();
    let m = n + 4;
    // rows of the equations, with the three values behind them
    let w = m + 3;
    let mut a = vec![0.0; m * w];
    for i in 0..n {
        for k in 0..n {
            a[i * w + k] = distance(at[i], at[k]).powi(3)
        }
        a[i * w + i] = SMOOTH;
        let plane = [1.0, at[i][0], at[i][1], at[i][2]];
        for k in 0..4 {
            a[i * w + n + k] = plane[k];
            a[(n + k) * w + i] = plane[k]
        }
        a[i * w + m..i * w + w].copy_from_slice(&v[i])
    }
    for c in 0..m {
        let p = (c..m).max_by(|x, y| a[x * w + c].abs().total_cmp(&a[y * w + c].abs()))?;
        if a[p * w + c].abs() < 1e-12 {
            return None;
        }
        if p != c {
            let (top, low) = a.split_at_mut(p * w);
            top[c * w..c * w + w].swap_with_slice(&mut low[..w])
        }
        let (top, low) = a.split_at_mut((c + 1) * w);
        let row = &top[c * w..];
        for r in low.chunks_mut(w) {
            let k = r[c] / row[c];
            if k != 0.0 {
                r[c..].iter_mut().zip(&row[c..]).for_each(|(x, y)| *x -= k * y)
            }
        }
    }
    let mut x = vec![[0.0; 3]; m];
    for i in (0..m).rev() {
        x[i] = std::array::from_fn(|k| (a[i * w + m + k] - (i + 1..m).map(|j| a[i * w + j] * x[j][k]).sum::<f64>()) / a[i * w + i])
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Both ways come to the same display, as far as it was measured: the light of codes between the readings, against the display itself.
    #[test]
    fn many_readings_are_as_good_as_few() {
        let d = Simulated { gamma: [2.15, 2.25, 2.3], white: (0.297, 0.311), primaries: [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)], black: [0.05, 0.05, 0.07], bent: -0.12, mixed: 0.02, peak: 143.0, ..Default::default() };
        let worst = |m: &Model| {
            let w = d.light([1.0; 3]);
            let at = |i: usize| [(i * 7 % 23) as f64 / 22.0, (i * 5 % 19) as f64 / 18.0, (i * 3 % 29) as f64 / 28.0];
            (0..2000).map(|i| crate::difference::de2000(lab(m.light(at(i)), w), lab(d.light(at(i)), w))).fold(0.0, f64::max)
        };
        for n in [11usize, 17] {
            let g = |i: usize| i as f64 / (n - 1) as f64;
            let r: Vec<Reading> = (0..n * n * n).map(|i| [g(i % n), g(i / n % n), g(i / n / n)]).map(|c| Reading { code: c, light: d.light(c) }).collect();
            assert!(r.len() > SPLINE);
            let off = worst(&Model::fit(&r).unwrap());
            println!("{} readings: {off:.3}", r.len());
            assert!(off < 0.7, "{n}: {off}");
        }
        let few: Vec<Reading> = patches("fine").iter().map(|p| Reading { code: p.code, light: d.light(p.code) }).collect();
        println!("{} readings: {:.3}", few.len(), worst(&Model::fit(&few).unwrap()));
    }
}
