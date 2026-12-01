//! Robust plane-motion fitting: which motion explains a set of point pairs, and which pairs do not belong to it.
use crate::geom::*;
use serde::{Deserialize, Serialize};

/// Deterministic generator (PCG-like); every random decision in this crate is seeded with a constant.
#[derive(Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        let x = self.0;
        (((x >> 18) ^ x) >> 27) as u32
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() as u64 * n as u64) >> 32) as usize
    }
    /// 0..1
    pub fn unit(&mut self) -> f64 {
        self.next() as f64 / 4_294_967_296.0
    }
    /// Standard normal.
    pub fn normal(&mut self) -> f64 {
        (-2.0 * (1.0 - self.unit()).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }
}

/// Solves A x = b for a symmetric positive definite A (destroyed). False when A is singular.
pub fn cholesky<const N: usize>(a: &mut [[f64; N]; N], b: &mut [f64; N]) -> bool {
    for j in 0..N {
        let mut d = a[j][j];
        for k in 0..j {
            d -= a[j][k] * a[j][k];
        }
        if d <= 1e-14 * a[j][j].abs().max(1e-30) || !d.is_finite() {
            return false;
        }
        let d = d.sqrt();
        a[j][j] = d;
        for i in j + 1..N {
            let mut s = a[i][j];
            for k in 0..j {
                s -= a[i][k] * a[j][k];
            }
            a[i][j] = s / d;
        }
    }
    for i in 0..N {
        for k in 0..i {
            b[i] -= a[i][k] * b[k];
        }
        b[i] /= a[i][i];
    }
    for i in (0..N).rev() {
        for k in i + 1..N {
            b[i] -= a[k][i] * b[k];
        }
        b[i] /= a[i][i];
    }
    true
}
/// Solves A x = b by elimination with partial pivoting.
fn gauss<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> Option<[f64; N]> {
    for c in 0..N {
        let p = (c..N).max_by(|i, j| a[*i][c].abs().total_cmp(&a[*j][c].abs()))?;
        if a[p][c].abs() < 1e-10 {
            return None;
        }
        a.swap(p, c);
        b.swap(p, c);
        for r in c + 1..N {
            let k = a[r][c] / a[c][c];
            for j in c..N {
                a[r][j] -= k * a[c][j];
            }
            b[r] -= k * b[c];
        }
    }
    for c in (0..N).rev() {
        for j in c + 1..N {
            b[c] -= a[c][j] * b[j];
        }
        b[c] /= a[c][c];
    }
    Some(b)
}

/// Which motions may be explained. Disabled parts stay exactly neutral.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dof {
    pub pan: bool,
    pub tilt: bool,
    pub zoom: bool,
    pub rotate: bool,
    pub shear: bool,
    pub perspective: bool,
}
impl Dof {
    pub const TRANSLATION: Dof = Dof { pan: true, tilt: true, zoom: false, rotate: false, shear: false, perspective: false };
    pub const SIMILARITY: Dof = Dof { zoom: true, rotate: true, ..Dof::TRANSLATION };
    pub const AFFINE: Dof = Dof { shear: true, ..Dof::SIMILARITY };
    pub const PERSPECTIVE: Dof = Dof { perspective: true, ..Dof::AFFINE };
    fn active(&self) -> [bool; 8] {
        [self.pan, self.tilt, self.zoom, self.rotate, self.shear, self.shear, self.perspective, self.perspective]
    }
    pub fn count(&self) -> usize {
        self.active().iter().filter(|a| **a).count()
    }
    /// Point pairs a minimal solution needs.
    fn minimal(&self) -> usize {
        if self.perspective {
            4
        } else if self.shear {
            3
        } else if self.zoom || self.rotate {
            2
        } else {
            1
        }
    }
    fn project(&self, p: Pose) -> Pose {
        Pose {
            pos: [if self.pan { p.pos[0] } else { 0.0 }, if self.tilt { p.pos[1] } else { 0.0 }],
            scale: if self.zoom { p.scale } else { 1.0 },
            rotation: if self.rotate { p.rotation } else { 0.0 },
            shear: if self.shear { p.shear } else { [0.0; 2] },
            persp: if self.perspective { p.persp } else { [0.0; 2] },
        }
    }
}
impl Default for Dof {
    fn default() -> Self {
        Dof::SIMILARITY
    }
}

/// Point `a` moved to `b` (pixels); `w` scales its influence.
#[derive(Copy, Clone, Debug)]
pub struct Pair {
    pub a: P2,
    pub b: P2,
    pub w: f64,
}
impl Pair {
    pub fn new(a: P2, b: P2) -> Pair {
        Pair { a, b, w: 1.0 }
    }
}

/// Exact solution through a minimal set, None when degenerate.
fn minimal(s: &[Pair]) -> Option<Mat3> {
    let m = match s {
        [p] => translation([p.b[0] - p.a[0], p.b[1] - p.a[1]]),
        [p, q] => {
            let (d, e) = ([q.a[0] - p.a[0], q.a[1] - p.a[1]], [q.b[0] - p.b[0], q.b[1] - p.b[1]]);
            let n = d[0] * d[0] + d[1] * d[1];
            if n < 1e-6 {
                return None;
            }
            let (a, b) = ((d[0] * e[0] + d[1] * e[1]) / n, (d[0] * e[1] - d[1] * e[0]) / n);
            similarity(a, b, [p.b[0] - a * p.a[0] + b * p.a[1], p.b[1] - b * p.a[0] - a * p.a[1]])
        }
        [p, q, r] => {
            let rows = [p, q, r].map(|v| [v.a[0], v.a[1], 1.0]);
            let (x, y) = (gauss(rows, [p.b[0], q.b[0], r.b[0]])?, gauss(rows, [p.b[1], q.b[1], r.b[1]])?);
            Mat3([x[0], x[1], x[2], y[0], y[1], y[2], 0.0, 0.0, 1.0])
        }
        [p, ..] => {
            // solved around the first pair with unit spread for conditioning
            let k = s.iter().map(|v| dist(v.a, p.a).max(dist(v.b, p.b))).fold(1e-6, f64::max);
            let mut m = [[0.0; 8]; 8];
            let mut rhs = [0.0; 8];
            for (i, v) in s.iter().enumerate().take(4) {
                let (x, y) = ((v.a[0] - p.a[0]) / k, (v.a[1] - p.a[1]) / k);
                let (u, w) = ((v.b[0] - p.b[0]) / k, (v.b[1] - p.b[1]) / k);
                m[i * 2] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y];
                m[i * 2 + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -w * x, -w * y];
                rhs[i * 2] = u;
                rhs[i * 2 + 1] = w;
            }
            let h = gauss(m, rhs)?;
            let h = Mat3([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0]);
            let (from, to) = (scaling(1.0 / k, 1.0 / k).mul(&translation([-p.a[0], -p.a[1]])), translation(p.b).mul(&scaling(k, k)));
            normalized(&to.mul(&h).mul(&from))
        }
        [] => return None,
    };
    is_finite(&m).then_some(m)
}
/// True when the minimal set keeps its orientation (a homography that folds the plane is never a camera motion).
fn orientation_kept(s: &[Pair]) -> bool {
    if s.len() < 3 {
        return true;
    }
    let turn = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let n = s.len();
    (0..n).all(|i| {
        let (p, q, r) = (&s[i], &s[(i + 1) % n], &s[(i + 2) % n]);
        let (ta, tb) = (turn(p.a, q.a, r.a), turn(p.b, q.b, r.b));
        ta * tb > 0.0 && ta.abs() > 1.0
    })
}

#[derive(Clone, Debug)]
pub struct Fit {
    pub matrix: Mat3,
    pub inlier: Vec<bool>,
    pub inliers: usize,
    /// Of the inliers, pixels.
    pub rms: f64,
    /// Standard deviation of the fitted motion at the point of the region where it is least certain, pixels.
    pub sigma: f64,
}
#[derive(Copy, Clone, Debug)]
pub struct FitOptions {
    pub dof: Dof,
    /// Center of the pose and typical radius of the region, pixels.
    pub center: P2,
    pub radius: f64,
    /// Pairs farther than this from the motion are outliers, pixels.
    pub threshold: f64,
    pub rounds: usize,
}

const ROBUST: f64 = 4.685;

/// Consensus search, then robust least squares over the enabled parts only.
pub fn fit(pairs: &[Pair], o: &FitOptions, start: Option<&Mat3>) -> Option<Fit> {
    let need = o.dof.minimal();
    if pairs.len() < need {
        return None;
    }
    let mut best: Option<(f64, Pose)> = None;
    let t2 = o.threshold * o.threshold;
    let cost = |m: &Mat3| {
        pairs
            .iter()
            .map(|p| {
                let e = apply(m, p.a);
                p.w * ((e[0] - p.b[0]).powi(2) + (e[1] - p.b[1]).powi(2)).min(t2)
            })
            .sum::<f64>()
    };
    let offer = |m: &Mat3, best: &mut Option<(f64, Pose)>| {
        let Some(p) = Pose::from_matrix(m, o.center) else { return };
        let p = o.dof.project(p);
        let c = cost(&p.matrix(o.center));
        if best.as_ref().is_none_or(|b| c < b.0) {
            *best = Some((c, p));
        }
    };
    if let Some(m) = start {
        offer(m, &mut best);
    }
    let mut rng = Rng::new(pairs.len() as u64 * 31 + 7);
    let mut pick = vec![0usize; need];
    let total: f64 = pairs.iter().map(|p| p.w).sum();
    let mut rounds = o.rounds;
    let mut k = 0;
    while k < rounds {
        k += 1;
        for i in 0..need {
            loop {
                pick[i] = rng.below(pairs.len());
                if !pick[..i].contains(&pick[i]) {
                    break;
                }
            }
        }
        let s: Vec<Pair> = pick.iter().map(|i| pairs[*i]).collect();
        if !orientation_kept(&s) {
            continue;
        }
        if let Some(m) = minimal(&s) {
            let before = best.as_ref().map(|b| b.0);
            offer(&m, &mut best);
            if best.as_ref().map(|b| b.0) != before {
                // stop early once a better all-inlier sample is improbable
                let share = (1.0 - best.as_ref().unwrap().0 / (total * t2)).clamp(0.0, 1.0);
                let p = share.powi(need as i32);
                if p > 0.0 && p < 1.0 {
                    rounds = rounds.min(k + ((1e-4f64).ln() / (1.0 - p).ln()).ceil().max(8.0) as usize);
                } else if p >= 1.0 {
                    rounds = rounds.min(k + 8);
                }
            }
        }
    }
    let mut pose = best?.1;
    // the first rounds keep the consensus threshold, the later ones adapt to the noise actually seen
    let mut scale = o.threshold / 2.0;
    for i in 0..8 {
        let (next, step) = refine(pairs, o, pose, scale)?;
        pose = next;
        let m = pose.matrix(o.center);
        let mut r: Vec<f64> = pairs.iter().map(|p| dist(apply(&m, p.a), p.b)).filter(|d| *d < o.threshold * 1.5).collect();
        if r.is_empty() {
            return None;
        }
        let mid = r.len() / 2;
        r.select_nth_unstable_by(mid, f64::total_cmp);
        // median distance of a 2D normal error is 1.1774 sigma
        scale = (r[mid] / 1.1774 * 1.5).clamp(0.02, o.threshold / 2.0);
        if i >= 3 && step < 1e-4 {
            break;
        }
    }
    let matrix = pose.matrix(o.center);
    let cut = (scale * ROBUST).clamp(0.25, o.threshold * 1.5);
    let d: Vec<f64> = pairs.iter().map(|p| dist(apply(&matrix, p.a), p.b)).collect();
    let inlier: Vec<bool> = d.iter().map(|d| *d < cut).collect();
    let inliers = inlier.iter().filter(|b| **b).count();
    if inliers < need {
        return None;
    }
    let rms = (d.iter().zip(&inlier).filter(|(_, i)| **i).map(|(d, _)| d * d).sum::<f64>() / inliers as f64).sqrt();
    let sigma = uncertainty(pairs, &inlier, o, &pose, rms);
    Some(Fit { matrix, inlier, inliers, rms, sigma })
}
/// d(x')/d(parameter) for the eight pose parameters (translation in units of the radius, perspective in units of 1/radius).
fn derivatives(pose: &Pose, o: &FitOptions, a: P2) -> (P2, [P2; 8]) {
    let l = o.radius;
    let d = [a[0] - o.center[0], a[1] - o.center[1]];
    let w = 1.0 + pose.persp[0] * d[0] + pose.persp[1] * d[1];
    let w = if w.abs() < 1e-6 { 1e-6 } else { w };
    let lin = pose.linear();
    let y = [(lin[0] * d[0] + lin[1] * d[1]) / w, (lin[2] * d[0] + lin[3] * d[1]) / w];
    let x = [o.center[0] + pose.pos[0] + y[0], o.center[1] + pose.pos[1] + y[1]];
    let (c, s) = (pose.rotation.cos() * pose.scale, pose.rotation.sin() * pose.scale);
    let shear = |i: usize| {
        const E: f64 = 1e-5;
        let (mut lo, mut hi) = (pose.shear, pose.shear);
        lo[i] -= E;
        hi[i] += E;
        let (p, q) = (sym_exp(hi[0], hi[1]), sym_exp(lo[0], lo[1]));
        let e: [f64; 4] = std::array::from_fn(|k| (p[k] - q[k]) / (2.0 * E));
        let v = [(e[0] * d[0] + e[1] * d[1]) / w, (e[2] * d[0] + e[3] * d[1]) / w];
        [c * v[0] - s * v[1], s * v[0] + c * v[1]]
    };
    (
        x,
        [
            [l, 0.0],
            [0.0, l],
            y,
            [-y[1], y[0]],
            shear(0),
            shear(1),
            [-y[0] * d[0] / (w * l), -y[1] * d[0] / (w * l)],
            [-y[0] * d[1] / (w * l), -y[1] * d[1] / (w * l)],
        ],
    )
}
fn normal_equations(pairs: &[Pair], o: &FitOptions, pose: &Pose, weight: impl Fn(usize, f64) -> f64) -> ([[f64; 8]; 8], [f64; 8]) {
    let on = o.dof.active();
    let (mut h, mut g) = ([[0.0; 8]; 8], [0.0; 8]);
    for (i, p) in pairs.iter().enumerate() {
        let (x, j) = derivatives(pose, o, p.a);
        let e = [p.b[0] - x[0], p.b[1] - x[1]];
        let w = weight(i, e[0] * e[0] + e[1] * e[1]);
        if w <= 0.0 {
            continue;
        }
        for r in 0..8 {
            if !on[r] {
                continue;
            }
            g[r] += w * (j[r][0] * e[0] + j[r][1] * e[1]);
            for c in 0..=r {
                if on[c] {
                    h[r][c] += w * (j[r][0] * j[c][0] + j[r][1] * j[c][1]);
                }
            }
        }
    }
    for r in 0..8 {
        for c in r + 1..8 {
            h[r][c] = h[c][r];
        }
        if !on[r] {
            h[r][r] = 1.0;
        }
    }
    (h, g)
}
/// One Gauss-Newton step with Tukey weights; returns the new pose and the size of the step in pixels.
fn refine(pairs: &[Pair], o: &FitOptions, pose: Pose, scale: f64) -> Option<(Pose, f64)> {
    let c2 = (ROBUST * scale).powi(2);
    let (mut h, mut g) = normal_equations(pairs, o, &pose, |i, e2| if e2 >= c2 { 0.0 } else { pairs[i].w * (1.0 - e2 / c2).powi(2) });
    for (r, row) in h.iter_mut().enumerate() {
        row[r] *= 1.0 + 1e-9;
    }
    if !cholesky(&mut h, &mut g) {
        return None;
    }
    let l = o.radius;
    let next = Pose {
        pos: [pose.pos[0] + g[0] * l, pose.pos[1] + g[1] * l],
        scale: pose.scale * g[2].clamp(-0.5, 0.5).exp(),
        rotation: pose.rotation + g[3],
        shear: [pose.shear[0] + g[4], pose.shear[1] + g[5]],
        persp: [pose.persp[0] + g[6] / l, pose.persp[1] + g[7] / l],
    };
    let ok = next.scale.is_finite() && next.pos.iter().chain(&next.shear).chain(&next.persp).all(|v| v.is_finite());
    ok.then(|| (next, g.iter().map(|v| v * v).sum::<f64>().sqrt() * l))
}
/// Worst standard deviation of the mapped position over the rim of the region.
fn uncertainty(pairs: &[Pair], inlier: &[bool], o: &FitOptions, pose: &Pose, rms: f64) -> f64 {
    let n = inlier.iter().filter(|b| **b).count();
    let dof = o.dof.count();
    if n * 2 <= dof {
        return f64::INFINITY;
    }
    // residual degrees of freedom, with a floor for the measurement noise of a perfect-looking small set
    let s2 = (rms * rms * n as f64 * 2.0 / (n * 2 - dof) as f64).max(0.02 * 0.02) * 0.5;
    let (h, _) = normal_equations(pairs, o, pose, |i, _| if inlier[i] { 1.0 } else { 0.0 });
    let on = o.dof.active();
    let mut worst = 0.0f64;
    for k in 0..8 {
        let a = k as f64 * std::f64::consts::TAU / 8.0;
        let p = [o.center[0] + o.radius * a.cos(), o.center[1] + o.radius * a.sin()];
        let (_, j) = derivatives(pose, o, p);
        for axis in 0..2 {
            let mut v: [f64; 8] = std::array::from_fn(|r| if on[r] { j[r][axis] } else { 0.0 });
            let u = v;
            let mut m = h;
            if !cholesky(&mut m, &mut v) {
                return f64::INFINITY;
            }
            worst = worst.max(u.iter().zip(&v).map(|(a, b)| a * b).sum::<f64>() * s2);
        }
    }
    worst.sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cloud(n: usize, seed: u64) -> Vec<P2> {
        let mut r = Rng::new(seed);
        (0..n).map(|_| [400.0 + r.unit() * 500.0, 200.0 + r.unit() * 400.0]).collect()
    }
    fn options(dof: Dof) -> FitOptions {
        FitOptions { dof, center: [650.0, 400.0], radius: 300.0, threshold: 1.5, rounds: 400 }
    }
    #[test]
    fn recovers_each_motion_under_noise_and_outliers() {
        let truth = [
            (Dof::TRANSLATION, Pose { pos: [13.0, -7.0], ..Default::default() }),
            (Dof::SIMILARITY, Pose { pos: [13.0, -7.0], scale: 1.2, rotation: 0.3, ..Default::default() }),
            (Dof::AFFINE, Pose { pos: [13.0, -7.0], scale: 0.9, rotation: -0.2, shear: [0.1, -0.05], ..Default::default() }),
            (Dof::PERSPECTIVE, Pose { pos: [13.0, -7.0], scale: 1.1, rotation: 0.1, shear: [0.05, 0.1], persp: [2e-4, -1e-4] }),
            (Dof { tilt: false, rotate: false, ..Dof::SIMILARITY }, Pose { pos: [20.0, 0.0], scale: 1.1, ..Default::default() }),
        ];
        for (k, (dof, pose)) in truth.iter().enumerate() {
            let o = options(*dof);
            let m = pose.matrix(o.center);
            let mut r = Rng::new(99 + k as u64);
            let pairs: Vec<Pair> = cloud(200, 5)
                .into_iter()
                .enumerate()
                .map(|(i, a)| {
                    let b = apply(&m, a);
                    // 40 % outliers, 0.1 px noise
                    if i % 5 < 2 {
                        Pair::new(a, [b[0] + r.unit() * 80.0 - 40.0, b[1] + 12.0])
                    } else {
                        Pair::new(a, [b[0] + r.normal() * 0.1, b[1] + r.normal() * 0.1])
                    }
                })
                .collect();
            let f = fit(&pairs, &o, None).unwrap();
            for c in [[400.0, 200.0], [900.0, 200.0], [900.0, 600.0], [400.0, 600.0]] {
                let e = dist(apply(&f.matrix, c), apply(&m, c));
                assert!(e < 0.12, "{k}: corner error {e}");
            }
            assert!((110..=125).contains(&f.inliers), "{k}: {} inliers", f.inliers);
            assert!(f.sigma > 0.005 && f.sigma < 0.1, "{k}: sigma {}", f.sigma);
        }
    }
    #[test]
    fn disabled_parts_stay_neutral() {
        let o = options(Dof { zoom: true, rotate: false, ..Dof::TRANSLATION });
        let m = Pose { pos: [5.0, 5.0], scale: 1.3, rotation: 0.05, ..Default::default() }.matrix(o.center);
        let pairs: Vec<Pair> = cloud(100, 3).into_iter().map(|a| Pair::new(a, apply(&m, a))).collect();
        let f = fit(&pairs, &FitOptions { threshold: 30.0, ..o }, None).unwrap();
        let p = Pose::from_matrix(&f.matrix, o.center).unwrap();
        assert!(p.rotation.abs() < 1e-12 && p.shear.iter().all(|v| v.abs() < 1e-7) && p.persp == [0.0; 2], "{p:?}");
    }
    #[test]
    fn degenerate_input_is_refused() {
        let o = options(Dof::PERSPECTIVE);
        let line: Vec<Pair> = (0..20).map(|i| Pair::new([i as f64 * 10.0, 5.0], [i as f64 * 10.0, 5.0])).collect();
        assert!(fit(&line, &o, None).is_none());
        assert!(fit(&[], &options(Dof::TRANSLATION), None).is_none());
    }
    #[test]
    fn solver() {
        let mut a = [[4.0, 1.0, 0.5], [1.0, 3.0, 0.2], [0.5, 0.2, 2.0]];
        let (m, mut b) = (a, [1.0, 2.0, 3.0]);
        assert!(cholesky(&mut a, &mut b));
        for r in 0..3 {
            assert!((0..3).map(|c| m[r][c] * b[c]).sum::<f64>() - [1.0, 2.0, 3.0][r] < 1e-12);
        }
    }
}
