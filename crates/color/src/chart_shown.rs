//! A chart as a display shows it (color-chart, "at target gamma"): the matrix of the camera's light that a rendering shows nearest to its patches, and on top of it a small
//! table of the codes that are shown, for what no light can do: a rendering takes purity from bright colours, and no light at all is shown as a bright yellow of Rec.709.
use crate::chart::lab;
use crate::*;

/// The light that the matrices of charts work on.
pub const GAMUT: Gamut = Gamut::Rec2020;
/// How a table begins as a look: `builtin:` and this, then its points.
pub const LOOK: &str = "chart/";
/// Points of a table, at most.
pub const MOST: usize = 64;
/// How far a point reaches, in codes: what it does gets less all the way, and farther away from all of them nothing changes.
pub const RANGE: f64 = 0.6;
/// How much a point gives way to its neighbours: two that lie together and go apart do not tear what is between them.
const GIVES: f64 = 0.1;
/// Vertices of the table along each side.
const SIDE: usize = 33;
/// What is left of the space around a colour when it moves is at least this: none comes out on the other side of its neighbours.
const LEAST: f64 = 0.15;

/// Wendland's function of compact support: smooth, 1 in the middle, nothing from 1 on (positive definite in three dimensions).
fn bump(r: f64) -> f64 {
    if r >= 1.0 { 0.0 } else { (1.0 - r).powi(4) * (4.0 * r + 1.0) }
}
fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}
/// Codes that are taken to others: each goes where it is said to, what is nearer to it than `RANGE` goes along, the rest stays, and so do black, white and the purest
/// colours of the display.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// From where to where.
    pub points: Vec<[[f64; 3]; 2]>,
    /// Place, and how far it pulls.
    pulls: Vec<([f64; 3], [f64; 3])>,
    /// How much of the way the points go: all of it, or as far as nothing folds over.
    pub share: f64,
}
impl Table {
    pub fn new(points: Vec<[[f64; 3]; 2]>) -> Table {
        // the corners of what a display shows
        let mut all: Vec<[[f64; 3]; 2]> = (0..8).map(|i| [[i & 1, i >> 1 & 1, i >> 2].map(|v| v as f64); 2]).collect();
        for p in points.iter().take(MOST) {
            if all.iter().all(|a| far(a[0], p[0]) > 0.004) {
                all.push(*p)
            }
        }
        let n = all.len();
        let mut m: Vec<Vec<f64>> = all.iter().map(|a| all.iter().map(|b| bump(far(a[0], b[0]) / RANGE) + if a[0] == b[0] { GIVES } else { 0.0 }).chain((0..3).map(|c| a[1][c] - a[0][c])).collect()).collect();
        let w = eliminated(&mut m, 3).unwrap_or_else(|| vec![vec![0.0; 3]; n]);
        let pulls = all.iter().zip(w).map(|(a, w)| (a[0], [w[0], w[1], w[2]])).collect();
        let mut t = Table { points, pulls, share: 1.0 };
        t.share = t.most();
        t
    }
    pub fn at(&self, p: [f64; 3]) -> [f64; 3] {
        self.pulls.iter().fold(p, |o, (at, w)| {
            let k = self.share * bump(far(p, *at) / RANGE);
            [0, 1, 2].map(|i| o[i] + k * w[i])
        })
    }
    /// As far as all of it can go without folding.
    fn most(&self) -> f64 {
        let slope = |p: [f64; 3]| {
            self.pulls.iter().fold([0.0f64; 9], |mut o, (at, w)| {
                let v = [0, 1, 2].map(|i| p[i] - at[i]);
                let r = far(p, *at) / RANGE;
                // of (1 - r)^4 (4 r + 1): -20 r (1 - r)^3
                let k = if r >= 1.0 { 0.0 } else { -20.0 * (1.0 - r).powi(3) / (RANGE * RANGE) };
                (0..9).for_each(|i| o[i] += k * v[i % 3] * w[i / 3]);
                o
            })
        };
        const M: usize = 13;
        let slopes: Vec<[f64; 9]> = (0..M * M * M).map(|i| slope([i % M, i / M % M, i / M / M].map(|k| k as f64 / (M - 1) as f64))).chain(self.pulls.iter().map(|p| slope(p.0))).collect();
        let folds = |s: f64| {
            slopes.iter().any(|j| {
                let m: [f64; 9] = std::array::from_fn(|i| j[i] * s + (i % 4 == 0) as u8 as f64);
                m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6]) + m[2] * (m[3] * m[7] - m[4] * m[6]) < LEAST
            })
        };
        if !folds(1.0) {
            return 1.0;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..24 {
            let m = (lo + hi) * 0.5;
            if folds(m) { hi = m } else { lo = m }
        }
        lo
    }
    /// The table as a look that a pipeline has: its points themselves, twelve bits a number.
    pub fn look(&self) -> String {
        let text: String = self.points.iter().take(MOST).flatten().flatten().map(|v| format!("{:03x}", (v.clamp(0.0, 1.0) * 4095.0).round() as u32)).collect();
        format!("builtin:{LOOK}{text}")
    }
    /// The table of such a look, by what stands behind `builtin:`. None: it is none.
    pub fn read(name: &str) -> Option<Table> {
        let text = name.strip_prefix(LOOK)?;
        let v: Vec<f64> = (0..text.len() / 3).filter_map(|i| u32::from_str_radix(text.get(3 * i..3 * i + 3)?, 16).ok()).map(|v| v as f64 / 4095.0).collect();
        if v.is_empty() || text.len() % 18 != 0 || v.len() * 3 != text.len() || v.len() > MOST * 6 {
            return None;
        }
        Some(Table::new(v.chunks(6).map(|c| [[c[0], c[1], c[2]], [c[3], c[4], c[5]]]).collect()))
    }
    pub fn lut(&self) -> Lut {
        Lut::from_fn(SIDE, "Color chart", |c| self.at(c.map(f64::from)).map(|v| v.clamp(0.0, 1.0) as f32))
    }
}
/// How light comes onto a display: rendered, or as pictures that were made for one already.
pub enum Way {
    Rendered(DrtParams),
    Converted(Converted),
}
impl From<DrtParams> for Way {
    fn from(p: DrtParams) -> Way {
        Way::Rendered(p)
    }
}
impl Way {
    pub fn out(&self) -> ColorSpace {
        match self {
            Way::Rendered(p) => p.out,
            Way::Converted(c) => c.out,
        }
    }
    pub fn peak(&self) -> f64 {
        match self {
            Way::Rendered(p) => p.peak,
            Way::Converted(c) => c.peak,
        }
    }
    /// 1 = its peak.
    pub fn render(&self, light: [f64; 3]) -> [f64; 3] {
        match self {
            Way::Rendered(p) => p.render(light),
            Way::Converted(c) => c.render(light),
        }
    }
}
/// What a display shows of light, and what it is to show of every patch (its light, 1 = its peak; white is `k` of it).
pub struct Shown {
    pub params: Way,
    pub gamut: Gamut,
    pub k: f64,
    pub want: Vec<[f64; 3]>,
}
impl Shown {
    /// The colour of light of the display.
    fn lab(&self, v: [f64; 3]) -> [f64; 3] {
        lab(self.gamut, D65, v.map(|x| x / self.k))
    }
    pub fn patch(&self, k: usize) -> [f64; 3] {
        self.lab(self.want[k])
    }
    /// The codes that a look works on, of light of the display: its own, and of HDR those of SDR whose white is at the same light. (the second: what of it they leave out)
    fn codes(&self, v: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        if !is_hdr(self.params.out()) {
            return (v.map(|x| self.params.out().tf.encode(x)), [0.0; 3]);
        }
        let l = self.gamut.to(Gamut::Rec709).apply(v.map(|x| x / self.k));
        let held = l.map(|x| x.clamp(0.0, 1.0));
        (held.map(|x| x.powf(1.0 / 2.4)), [0, 1, 2].map(|i| l[i] - held[i]))
    }
    fn light(&self, (c, rest): ([f64; 3], [f64; 3])) -> [f64; 3] {
        if !is_hdr(self.params.out()) {
            return c.map(|x| self.params.out().tf.decode(x));
        }
        let l = [0, 1, 2].map(|i| c[i].max(0.0).powf(2.4) + rest[i]);
        Gamut::Rec709.to(self.gamut).apply(l).map(|x| (x * self.k).max(0.0))
    }
    /// Light of the camera through a matrix and a table, as it is seen.
    pub fn of(&self, m: &Mat3, table: Option<&Table>, light: [f64; 3]) -> [f64; 3] {
        let shown = self.params.render(m.apply(light));
        let Some(t) = table else { return self.lab(shown) };
        let (c, rest) = self.codes(shown);
        self.lab(self.light((t.at(c).map(|x| x.clamp(0.0, 1.0)), rest)))
    }
    /// The matrix whose picture is nearest, from one for the light: least squares of what is seen, greys twice (Levenberg 1944, Marquardt 1963).
    pub fn nearer(&self, seen: &[[f64; 3]], from: &Mat3, grey: impl Fn(usize) -> bool) -> Mat3 {
        let used: Vec<usize> = (0..seen.len()).filter(|k| seen[*k].iter().all(|v| v.is_finite())).collect();
        let off = |x: &[f64; 9]| -> Vec<f64> {
            let mut out = Vec::with_capacity(used.len() * 3);
            for k in &used {
                let (g, w, to) = (self.of(&Mat3(*x), None, seen[*k]), if grey(*k) { 2f64.sqrt() } else { 1.0 }, self.patch(*k));
                out.extend((0..3).map(|c| (g[c] - to[c]) * w))
            }
            out
        };
        Mat3(least(from.0, off))
    }
    /// A matrix with as much light as shows the brightest grey as it is, where a table does the rest. What a curve has brought near to white is taken apart by it, and
    /// nothing that lies above white has to be pressed together.
    pub fn to_white(&self, seen: &[[f64; 3]], m: &Mat3, grey: impl Fn(usize) -> bool) -> Option<Mat3> {
        let luma = self.gamut.luma();
        let y = |v: [f64; 3]| (0..3).map(|i| v[i] * luma[i]).sum::<f64>();
        let k = (0..seen.len()).filter(|k| grey(*k) && seen[*k].iter().all(|v| v.is_finite())).max_by(|a, b| y(self.want[*a]).total_cmp(&y(self.want[*b])))?;
        let mut g = 1.0;
        for _ in 0..12 {
            g *= (y(self.want[k]) / y(self.params.render(m.apply(seen[k]).map(|v| v * g))).max(1e-6)).clamp(0.5, 2.0)
        }
        (0.25..4.0).contains(&g).then(|| Mat3(m.0.map(|v| v * g)))
    }
    /// The table on top of a matrix: the patches that are shown farthest from what they are go there, one after the other, until all are (by `apart`) as near as `enough`.
    pub fn table(&self, seen: &[[f64; 3]], m: &Mat3, enough: f64, apart: impl Fn([f64; 3], [f64; 3]) -> f64) -> Table {
        let used: Vec<usize> = (0..seen.len()).filter(|k| seen[*k].iter().all(|v| v.is_finite())).collect();
        let mut t = Table::new(vec![]);
        let mut has: Vec<usize> = vec![];
        while has.len() < MOST.min(used.len()) {
            let left = used.iter().filter(|k| !has.contains(k)).map(|k| (apart(self.of(m, Some(&t), seen[*k]), self.patch(*k)), *k)).max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, k)) = left.filter(|x| x.0 > enough) else { break };
            has.push(k);
            let points = has.iter().map(|k| [self.codes(self.params.render(m.apply(seen[*k]))).0, self.codes(self.want[*k]).0]).collect();
            t = Table::new(points)
        }
        // points that lie together give way to each other: each is sent as much further as it stays behind
        let far_of = |t: &Table| has.iter().map(|k| apart(self.of(m, Some(t), seen[*k]), self.patch(*k))).fold(0.0, f64::max);
        let mut worst = far_of(&t);
        for _ in 0..12 {
            let points = t.points.iter().zip(&has).map(|(p, k)| {
                let (to, now) = (self.codes(self.want[*k]).0, t.at(p[0]));
                [p[0], [0, 1, 2].map(|i| (p[1][i] + 0.7 * (to[i] - now[i])).clamp(0.0, 1.0))]
            });
            let n = Table::new(points.collect());
            let w = far_of(&n);
            if w >= worst {
                break;
            }
            (t, worst) = (n, w)
        }
        t
    }
}
/// The numbers for which the sum of squares of `off` is least, near those that it begins with.
fn least(mut x: [f64; 9], off: impl Fn(&[f64; 9]) -> Vec<f64>) -> [f64; 9] {
    let sum = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>();
    let mut r = off(&x);
    let mut damp = 1e-2;
    for _ in 0..80 {
        let h = x.iter().map(|v| v.abs()).fold(1e-6, f64::max) * 1e-5;
        let d: Vec<Vec<f64>> = (0..9)
            .map(|i| {
                let mut n = x;
                n[i] += h;
                off(&n).iter().zip(&r).map(|(a, b)| (a - b) / h).collect()
            })
            .collect();
        let mut better = false;
        for _ in 0..8 {
            let mut a: Vec<Vec<f64>> = (0..9)
                .map(|i| {
                    let dot = |b: &[f64]| d[i].iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
                    let mut row: Vec<f64> = d.iter().map(|c| dot(c)).collect();
                    row[i] *= 1.0 + damp;
                    row.push(-dot(&r));
                    row
                })
                .collect();
            let Some(step) = eliminated(&mut a, 1) else { break };
            let mut n = x;
            (0..9).for_each(|i| n[i] += step[i][0]);
            let q = off(&n);
            if sum(&q).is_finite() && sum(&q) < sum(&r) {
                better = sum(&r) - sum(&q) > 1e-9 * sum(&r);
                (x, r) = (n, q);
                damp = (damp * 0.3).max(1e-9);
                break;
            }
            damp *= 4.0
        }
        if !better {
            break;
        }
    }
    x
}
/// The solutions of equations, rows with their right sides.
fn eliminated(a: &mut [Vec<f64>], sides: usize) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    for i in 0..n {
        let p = (i..n).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs()))?;
        a.swap(i, p);
        if a[i][i].abs() < 1e-14 {
            return None;
        }
        let row = a[i].clone();
        for (_, r) in a.iter_mut().enumerate().filter(|(k, _)| *k != i) {
            let f = r[i] / row[i];
            r.iter_mut().zip(&row).skip(i).for_each(|(x, y)| *x -= f * y)
        }
    }
    Some((0..n).map(|i| (0..sides).map(|s| a[i][n + s] / a[i][i]).collect()).collect())
}
/// How much light each patch has against the middle of the chart, by what is seen of them and what they are (`want`, through the matrix `m`): light that gets
/// brighter or darker over the chart evenly (its logarithm is a plane). What the camera does to bright and dark patches (the curve of a phone) is told from it: it goes by how
/// bright they are, not by where. 1 for all where it says nothing.
pub fn light_over(cols: usize, seen: &[[f64; 3]], want: &[[f64; 3]], m: &Mat3) -> Vec<f64> {
    let rows = seen.len().div_ceil(cols.max(1));
    let at = |k: usize| [1.0, (k % cols) as f64 / (cols - 1).max(1) as f64 - 0.5, (k / cols) as f64 / (rows - 1).max(1) as f64 - 0.5];
    let luma = GAMUT.luma();
    let y = |v: [f64; 3]| (0..3).map(|i| v[i] * luma[i]).sum::<f64>();
    let used: Vec<(usize, f64)> = (0..seen.len()).filter(|k| seen[*k].iter().all(|v| v.is_finite())).map(|k| (k, y(m.apply(seen[k])) / y(want[k]))).filter(|x| (0.2..5.0).contains(&x.1)).collect();
    // (around grey, as powers of the logarithm)
    let bright = |k: usize| (y(want[k]).max(1e-4) / 0.2).ln();
    let part = |k: usize, i: usize| if i < 3 { at(k)[i] } else { bright(k).powi(i as i32 - 2) };
    let fit = |n: usize| {
        let mut a: Vec<Vec<f64>> = (0..n).map(|i| (0..=n).map(|j| used.iter().map(|(k, r)| part(*k, i) * if j < n { part(*k, j) } else { r.ln() }).sum()).collect()).collect();
        eliminated(&mut a, 1)
    };
    let Some(x) = fit(5).filter(|_| used.len() >= 12).or_else(|| fit(3)).filter(|_| used.len() >= 8) else { return vec![1.0; seen.len()] };
    // (a chart is no light meter: more than a stop from one side to the other is something else)
    let [u, v] = [x[1][0], x[2][0]].map(|k| k.clamp(-0.7, 0.7));
    (0..seen.len()).map(|k| (u * at(k)[1] + v * at(k)[2]).exp()).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Chart, solve};
    fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
        far(a, b)
    }
    fn shown(of: &Chart, drt: Drt, out: &str) -> Shown {
        let d = space(out);
        let peak = if is_hdr(d) { 1000.0 } else { 100.0 };
        let params = DrtParams::new(drt, GAMUT, d, peak).white(203.0);
        let k = if is_hdr(d) { 203.0 / params.peak } else { 1.0 };
        let m = GAMUT.to(d.gamut);
        Shown { params: params.into(), gamut: d.gamut, k, want: of.light(GAMUT, D65).iter().map(|l| m.apply(*l).map(|x| (x * k).clamp(0.0, 1.0))).collect() }
    }
    const CAMERA: Mat3 = Mat3([0.88, 0.14, -0.02, 0.05, 0.80, 0.10, 0.02, 0.12, 0.62]);
    /// What no matrix does a small table on top of it does, whichever rendering and display; colours between the patches are nearer too, and nothing folds over.
    #[test]
    fn a_table_shows_what_no_matrix_does() {
        let of = Chart::named("colorchecker").unwrap();
        let light = of.light(GAMUT, D65);
        let seen: Vec<_> = light.iter().map(|l| CAMERA.apply(*l)).collect();
        for drt in [Drt::Pounce, Drt::Pounce2, Drt::Filmic, Drt::Aces2, Drt::Hue] {
            for out in ["rec709", "display-p3", "pq"] {
                // (a patch outside of Rec.709 is out of the reach of a look in HDR; this rendering takes it in there)
                if drt == Drt::Filmic && out == "pq" {
                    continue;
                }
                let s = shown(&of, drt, out);
                let m = s.nearer(&seen, &solve(&seen, &light, |k| of.neutral(k)).unwrap(), |k| of.neutral(k));
                let t = s.table(&seen, &m, 1.0, apart);
                let e = |t: Option<&Table>| (0..24).map(|k| apart(s.of(&m, t, seen[k]), s.patch(k))).fold(0.0, f64::max);
                assert!(e(Some(&t)) < 5.5 && e(None) > 1.5 * e(Some(&t)) && t.share > 0.9, "{drt:?} {out}: {} {} {}", e(None), e(Some(&t)), t.share);
                // mixes of the light of two patches
                let (mut with, mut without) = (0.0, 0.0);
                for (i, j) in (0..24).flat_map(|i| (0..i).map(move |j| (i, j))) {
                    let mix: [f64; 3] = std::array::from_fn(|c| 0.5 * (light[i][c] + light[j][c]));
                    let want = s.lab(GAMUT.to(s.gamut).apply(mix).map(|x| (x * s.k).clamp(0.0, 1.0)));
                    with += apart(s.of(&m, Some(&t), CAMERA.apply(mix)), want);
                    without += apart(s.of(&m, None, CAMERA.apply(mix)), want);
                }
                assert!(with < 0.9 * without, "{drt:?} {out}: between the patches {with} {without}");
            }
        }
    }
    /// The purest colours, black and white stay, what is far away stays to the last digit, and the order of what lies between is kept; written as a name it is the same.
    #[test]
    fn a_table_does_nothing_beside_the_chart() {
        let t = Table::new(vec![[[0.7, 0.6, 0.35], [0.75, 0.6, 0.2]], [[0.65, 0.4, 0.3], [0.7, 0.38, 0.2]]]);
        let near = Table::new(vec![[[0.85, 0.8, 0.2], [0.9, 0.8, 0.05]], [[0.9, 0.85, 0.85], [0.8, 0.85, 0.85]], [[0.15, 0.1, 0.1], [0.05, 0.1, 0.1]]]);
        for i in 0..8 {
            let c = [i & 1, i >> 1 & 1, i >> 2].map(|v| v as f64);
            assert!(far(t.at(c), c) < 0.012 && far(near.at(c), c) < 0.02, "{c:?} {:?} {:?}", t.at(c), near.at(c));
        }
        let t2 = Table { pulls: t.pulls[8..].to_vec(), ..t.clone() };
        assert_eq!(t2.at([0.0, 0.1, 0.9]), [0.0, 0.1, 0.9]);
        let row: Vec<f64> = (0..=40).map(|i| t.at([0.7, 0.6, i as f64 / 40.0])[2]).collect();
        assert!(row.windows(2).all(|w| w[1] > w[0]) && t.share == 1.0, "{row:?}");
        let l = t.look();
        let back = Table::read(l.strip_prefix("builtin:").unwrap()).unwrap();
        assert!(crate::looks::exists(&l[8..]) && crate::looks::input(&l[8..]) == Some("rec709") && back.points.len() == 2);
        let (a, b) = (back.lut(), crate::looks::builtin(&l[8..]).unwrap());
        assert_eq!(a.table, b.table);
        for c in [[0.7, 0.6, 0.35], [0.3, 0.5, 0.5], [0.9, 0.8, 0.4]] {
            let (x, y) = (t.at(c), a.sample(c.map(|v| v as f32)));
            assert!((0..3).all(|i| (x[i] - y[i] as f64).abs() < 2e-3), "{c:?}: {x:?} {y:?}");
        }
        for bad in ["chart/", "chart/123", "chart/zzzzzzzzzzzzzzzzzz", "teal"] {
            assert!(Table::read(bad).is_none() && !crate::looks::exists(bad), "{bad}");
        }
        // two that would change places go only so far
        let t = Table::new(vec![[[0.4, 0.5, 0.5], [0.7, 0.5, 0.5]], [[0.6, 0.5, 0.5], [0.3, 0.5, 0.5]]]);
        assert!(t.share < 0.8 && t.at([0.4, 0.5, 0.5])[0] < t.at([0.6, 0.5, 0.5])[0], "{}", t.share);
    }
    /// Light that gets brighter over the chart is told from what the camera does to colours.
    #[test]
    fn uneven_light_is_found() {
        let of = Chart::named("colorchecker").unwrap();
        let light = of.light(GAMUT, D65);
        let over = |k: usize| (0.30 * ((k % 6) as f64 / 5.0 - 0.5) - 0.12 * ((k / 6) as f64 / 3.0 - 0.5)).exp();
        let seen: Vec<[f64; 3]> = light.iter().enumerate().map(|(k, l)| CAMERA.apply(*l).map(|v| v * over(k))).collect();
        let mut even = seen.clone();
        for _ in 0..6 {
            let m = solve(&even, &light, |k| of.neutral(k)).unwrap();
            let g = light_over(6, &even, &light, &m);
            even = even.iter().zip(g).map(|(s, g)| s.map(|v| v / g)).collect();
        }
        let left = (0..24).map(|k| (even[k][1] / CAMERA.apply(light[k])[1]).ln()).fold([f64::MAX, f64::MIN], |a, v| [a[0].min(v), a[1].max(v)]);
        assert!(left[1] - left[0] < 0.01, "{left:?}");
        assert!(light_over(6, &seen[..4], &light[..4], &Mat3::ID).iter().all(|g| *g == 1.0));
    }
}
