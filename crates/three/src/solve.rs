//! The way of a camera from what it saw: places of the picture that are followed from frame to frame, and nothing else. Two frames that see things from
//! different sides give the first depths (the epipolar constraint by Sampson's distance, from many starting directions, so that flat things are no special case); the
//! others find their place among them, and all of it is made to agree (bundle adjustment: Gauss and Newton with Levenberg and Marquardt's damping, points eliminated
//! by Schur's complement, Huber's weights). R. Hartley and A. Zisserman, Multiple View Geometry; B. Triggs et al., Bundle Adjustment, a Modern Synthesis.
//!
//! Lengths of the picture are its height, from its middle, y down.
use crate::math::{M34, V, add, cross, dot, len, mul, sub, unit};

pub type P = [f64; 2];
/// Frames that are solved together; the others are placed among them.
const KEYS: usize = 36;
/// Points that are solved together.
const POINTS: usize = 1500;

#[derive(Clone, Debug, Default)]
pub struct Track {
    /// Frames in rising order and where it is seen there.
    pub seen: Vec<(u32, P)>,
}
impl Track {
    fn at(&self, f: u32) -> Option<P> {
        self.seen.binary_search_by_key(&f, |x| x.0).ok().map(|i| self.seen[i].1)
    }
}
#[derive(Copy, Clone, Debug)]
pub struct Options {
    /// Width over height.
    pub aspect: f64,
    /// Known focal length, heights; None: it is found.
    pub focal: Option<f64>,
    /// The lens may bend lines.
    pub bends: bool,
    /// What noise there is, heights: half a pixel of a 1080-line picture.
    pub noise: f64,
}
impl Default for Options {
    fn default() -> Options {
        Options { aspect: 16.0 / 9.0, focal: None, bends: true, noise: 0.5 / 1080.0 }
    }
}
/// From space to a camera: x right, y down, z into the picture.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pose {
    pub r: [V; 3],
    pub t: V,
}
impl Pose {
    const ID: Pose = Pose { r: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], t: [0.; 3] };
    pub fn to(&self, x: V) -> V {
        let q = rot(&self.r, x);
        add(q, self.t)
    }
    /// Where it stands.
    pub fn place(&self) -> V {
        mul(trot(&self.r, self.t), -1.0)
    }
    /// Its axes and place.
    pub fn camera(&self) -> M34 {
        let (r, p) = (&self.r, self.place());
        M34(std::array::from_fn(|i| [r[0][i], r[1][i], r[2][i], p[i]]))
    }
}
#[derive(Clone, Debug)]
pub struct Solved {
    /// Heights.
    pub focal: f64,
    /// Radial distortion of Brown's model, lengths in halves of the diagonal.
    pub k1: f64,
    pub poses: Vec<Option<Pose>>,
    /// Which track, and where it is.
    pub points: Vec<(usize, V)>,
    /// Root of the mean square of how far things are from where they should be seen, heights; over what was used.
    pub error: f64,
    pub used: usize,
    /// It turns and does not move: there is no depth.
    pub turns: bool,
}
fn rot(r: &[V; 3], x: V) -> V {
    [dot(r[0], x), dot(r[1], x), dot(r[2], x)]
}
fn trot(r: &[V; 3], x: V) -> V {
    std::array::from_fn(|i| r[0][i] * x[0] + r[1][i] * x[1] + r[2][i] * x[2])
}
fn mm(a: &[V; 3], b: &[V; 3]) -> [V; 3] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
/// The turn about an axis by its length.
pub fn exp(w: V) -> [V; 3] {
    let t = len(w);
    if t < 1e-12 {
        return [[1., -w[2], w[1]], [w[2], 1., -w[0]], [-w[1], w[0], 1.]];
    }
    let a = mul(w, 1.0 / t);
    let (s, c) = t.sin_cos();
    let k = [[0., -a[2], a[1]], [a[2], 0., -a[0]], [-a[1], a[0], 0.]];
    let k2 = mm(&k, &k);
    std::array::from_fn(|i| std::array::from_fn(|j| (i == j) as u8 as f64 + s * k[i][j] + (1.0 - c) * k2[i][j]))
}
fn turned(p: &Pose, w: V, d: V) -> Pose {
    let e = exp(w);
    let mut r = mm(&e, &p.r);
    // (kept a turn)
    let z = unit(r[2]);
    let x = unit(sub(r[0], mul(z, dot(r[0], z))));
    r = [x, cross(z, x), z];
    Pose { r, t: add(rot(&e, p.t), d) }
}
#[derive(Copy, Clone, Debug)]
struct Lens {
    f: f64,
    k: f64,
    /// Half of the diagonal, squared, heights.
    d2: f64,
}
impl Lens {
    fn see(&self, q: V) -> P {
        let (x, y) = (self.f * q[0] / q[2], self.f * q[1] / q[2]);
        let k = 1.0 + self.k * (x * x + y * y) / self.d2;
        [x * k, y * k]
    }
    /// The ray of a place of the picture (z 1).
    fn ray(&self, p: P) -> V {
        let mut u = p;
        for _ in 0..8 {
            let k = 1.0 + self.k * (u[0] * u[0] + u[1] * u[1]) / self.d2;
            if !(k > 0.2) {
                break;
            }
            u = [p[0] / k, p[1] / k]
        }
        [u[0] / self.f, u[1] / self.f, 1.0]
    }
}
/// Solves a dense symmetric system in place. False: it has no solution.
fn solve(a: &mut [f64], b: &mut [f64], n: usize) -> bool {
    for j in 0..n {
        let mut d = a[j * n + j];
        for k in 0..j {
            d -= a[j * n + k] * a[j * n + k]
        }
        if !(d > 1e-300) || !d.is_finite() {
            return false;
        }
        let d = d.sqrt();
        a[j * n + j] = d;
        for i in j + 1..n {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= a[i * n + k] * a[j * n + k]
            }
            a[i * n + j] = s / d
        }
    }
    for i in 0..n {
        let mut s = b[i];
        for k in 0..i {
            s -= a[i * n + k] * b[k]
        }
        b[i] = s / a[i * n + i]
    }
    for i in (0..n).rev() {
        let mut s = b[i];
        for k in i + 1..n {
            s -= a[k * n + i] * b[k]
        }
        b[i] = s / a[i * n + i]
    }
    b.iter().all(|v| v.is_finite())
}
fn inv3(m: &[V; 3]) -> Option<[V; 3]> {
    let d = dot(m[0], cross(m[1], m[2]));
    if !(d.abs() > 1e-300) {
        return None;
    }
    let c = [cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1])];
    Some(std::array::from_fn(|i| std::array::from_fn(|j| c[j][i] / d)))
}
/// How a place is seen changes with the pose (turn, then way), the lens (focal, bend) and the place itself.
struct Slope {
    cam: [[f64; 6]; 2],
    lens: [[f64; 2]; 2],
    point: [[f64; 3]; 2],
}
fn slope(l: &Lens, p: &Pose, x: V) -> Option<(P, Slope)> {
    let q = p.to(x);
    if q[2] < 1e-6 {
        return None;
    }
    let iz = 1.0 / q[2];
    let (a, b) = (q[0] * iz, q[1] * iz);
    let (u, v) = (l.f * a, l.f * b);
    let r2 = (u * u + v * v) / l.d2;
    let k = 1.0 + l.k * r2;
    let seen = [u * k, v * k];
    // d seen / d (u, v)
    let g = 2.0 * l.k / l.d2;
    let du = [[k + g * u * u, g * u * v], [g * u * v, k + g * v * v]];
    // d (u, v) / d q
    let dq = [[l.f * iz, 0.0, -u * iz], [0.0, l.f * iz, -v * iz]];
    let m: [[f64; 3]; 2] = std::array::from_fn(|i| std::array::from_fn(|j| du[i][0] * dq[0][j] + du[i][1] * dq[1][j]));
    // q' = e(w) (R x + t) + d: d q / d w = -[q]x
    let cam = std::array::from_fn(|i| {
        let g = m[i];
        [g[2] * q[1] - g[1] * q[2], g[0] * q[2] - g[2] * q[0], g[1] * q[0] - g[0] * q[1], g[0], g[1], g[2]]
    });
    let point = std::array::from_fn(|i| std::array::from_fn(|j| m[i][0] * p.r[0][j] + m[i][1] * p.r[1][j] + m[i][2] * p.r[2][j]));
    let lens = std::array::from_fn(|i| [(du[i][0] * a) + (du[i][1] * b), seen_k(i, u, v, r2)]);
    Some((seen, Slope { cam, lens, point }))
}
fn seen_k(i: usize, u: f64, v: f64, r2: f64) -> f64 {
    if i == 0 { u * r2 } else { v * r2 }
}
/// Weight of a residual: one within `h`, less beyond.
fn huber(e: f64, h: f64) -> f64 {
    if e <= h { 1.0 } else { h / e }
}
struct Problem<'a> {
    obs: &'a [(usize, usize, P)],
    cams: Vec<Pose>,
    points: Vec<V>,
    lens: Lens,
    /// The camera does not move, places lie on a ball.
    turns: bool,
    /// What may change of the lens.
    free: [bool; 2],
    /// How far off before it counts less.
    soft: f64,
}
impl Problem<'_> {
    fn cost(&self) -> f64 {
        self.obs
            .iter()
            .map(|(c, p, seen)| {
                let q = self.cams[*c].to(self.points[*p]);
                if q[2] < 1e-6 {
                    return 1e3 * self.soft * self.soft;
                }
                let s = self.lens.see(q);
                let e = (s[0] - seen[0]).hypot(s[1] - seen[1]);
                if e <= self.soft { e * e } else { self.soft * (2.0 * e - self.soft) }
            })
            .sum()
    }
    fn run(&mut self, rounds: usize) {
        let k = self.cams.len();
        let n = k * 6 + 2;
        let mut damp = 1e-3;
        let mut cost = self.cost();
        for _ in 0..rounds {
            // blocks: cameras and lens; places; what joins them
            let mut u = vec![0.0f64; n * n];
            let mut g = vec![0.0f64; n];
            let mut v = vec![[[0.0f64; 3]; 3]; self.points.len()];
            let mut h = vec![[0.0f64; 3]; self.points.len()];
            let mut w: Vec<Vec<(usize, [[f64; 3]; 8])>> = vec![vec![]; self.points.len()];
            for (c, p, seen) in self.obs {
                let Some((s, j)) = slope(&self.lens, &self.cams[*c], self.points[*p]) else { continue };
                let r = [seen[0] - s[0], seen[1] - s[1]];
                let weight = huber(r[0].hypot(r[1]), self.soft);
                let mut row = [[0.0f64; 8]; 2];
                for i in 0..2 {
                    for a in 0..6 {
                        row[i][a] = if (*c == 0) || (self.turns && a >= 3) { 0.0 } else { j.cam[i][a] }
                    }
                    for a in 0..2 {
                        row[i][6 + a] = if self.free[a] { j.lens[i][a] } else { 0.0 }
                    }
                }
                let at = |a: usize| if a < 6 { c * 6 + a } else { k * 6 + a - 6 };
                for a in 0..8 {
                    for b in 0..8 {
                        u[at(a) * n + at(b)] += weight * (row[0][a] * row[0][b] + row[1][a] * row[1][b])
                    }
                    g[at(a)] += weight * (row[0][a] * r[0] + row[1][a] * r[1])
                }
                for a in 0..3 {
                    for b in 0..3 {
                        v[*p][a][b] += weight * (j.point[0][a] * j.point[0][b] + j.point[1][a] * j.point[1][b])
                    }
                    h[*p][a] += weight * (j.point[0][a] * r[0] + j.point[1][a] * r[1])
                }
                let block = std::array::from_fn(|a| std::array::from_fn(|b| weight * (row[0][a] * j.point[0][b] + row[1][a] * j.point[1][b])));
                w[*p].push((*c, block))
            }
            let mut better = false;
            for _ in 0..6 {
                let (mut s, mut b) = (u.clone(), g.clone());
                for i in 0..n {
                    s[i * n + i] += damp * s[i * n + i] + 1e-9;
                }
                let mut vi = vec![[[0.0; 3]; 3]; self.points.len()];
                for p in 0..self.points.len() {
                    let mut m = v[p];
                    for a in 0..3 {
                        m[a][a] += damp * m[a][a] + 1e-12
                    }
                    let Some(i) = inv3(&m) else { continue };
                    vi[p] = i;
                    let e = rot(&i, h[p]);
                    let at = |c: usize, a: usize| if a < 6 { c * 6 + a } else { k * 6 + a - 6 };
                    let y: Vec<[[f64; 3]; 8]> = w[p].iter().map(|(_, m)| std::array::from_fn(|a| std::array::from_fn(|b| (0..3).map(|q| m[a][q] * i[q][b]).sum()))).collect();
                    for (x, (c, m)) in w[p].iter().enumerate() {
                        for a in 0..8 {
                            b[at(*c, a)] -= dot(m[a], e)
                        }
                        for (d, m2) in &w[p] {
                            for a in 0..8 {
                                for q in 0..8 {
                                    s[at(*c, a) * n + at(*d, q)] -= dot(y[x][a], m2[q])
                                }
                            }
                        }
                    }
                }
                // what does not change
                for i in 0..n {
                    if u[i * n + i] == 0.0 {
                        s[i * n + i] = 1.0;
                        b[i] = 0.0
                    }
                }
                if !solve(&mut s, &mut b, n) {
                    damp *= 10.0;
                    continue;
                }
                let next = Problem {
                    obs: self.obs,
                    cams: self.cams.iter().enumerate().map(|(i, c)| turned(c, [b[i * 6], b[i * 6 + 1], b[i * 6 + 2]], [b[i * 6 + 3], b[i * 6 + 4], b[i * 6 + 5]])).collect(),
                    points: (0..self.points.len())
                        .map(|p| {
                            let mut e = h[p];
                            for (c, m) in &w[p] {
                                for a in 0..8 {
                                    let x = if a < 6 { b[c * 6 + a] } else { b[k * 6 + a - 6] };
                                    e = sub(e, mul(m[a], x))
                                }
                            }
                            let q = add(self.points[p], rot(&vi[p], e));
                            if self.turns { unit(q) } else { q }
                        })
                        .collect(),
                    lens: Lens { f: (self.lens.f + b[k * 6]).clamp(self.lens.f * 0.7, self.lens.f * 1.4).clamp(0.15, 30.0), k: (self.lens.k + b[k * 6 + 1]).clamp(-0.6, 0.6), d2: self.lens.d2 },
                    turns: self.turns,
                    free: self.free,
                    soft: self.soft,
                };
                let c = next.cost();
                if c < cost {
                    let gain = (cost - c) / cost.max(1e-300);
                    (self.cams, self.points, self.lens) = (next.cams, next.points, next.lens);
                    cost = c;
                    damp = (damp * 0.2).max(1e-9);
                    better = gain > 1e-7;
                    break;
                }
                damp *= 8.0
            }
            if !better {
                break;
            }
        }
    }
}
/// The pose of a camera among known places, from a pose that is near.
fn placed(l: &Lens, near: &Pose, list: &[(V, P)], soft: f64, turns: bool) -> (Pose, f64, usize) {
    let cost = |p: &Pose| -> f64 {
        list.iter()
            .map(|(x, s)| {
                let q = p.to(*x);
                if q[2] < 1e-6 {
                    return 1e3 * soft * soft;
                }
                let v = l.see(q);
                let e = (v[0] - s[0]).hypot(v[1] - s[1]);
                if e <= soft { e * e } else { soft * (2.0 * e - soft) }
            })
            .sum()
    };
    let mut p = *near;
    let mut c = cost(&p);
    let mut damp = 1e-3;
    for _ in 0..40 {
        let (mut a, mut b) = ([0.0f64; 36], [0.0f64; 6]);
        for (x, s) in list {
            let Some((v, j)) = slope(l, &p, *x) else { continue };
            let r = [s[0] - v[0], s[1] - v[1]];
            let w = huber(r[0].hypot(r[1]), soft);
            for i in 0..6 {
                if turns && i >= 3 {
                    continue;
                }
                for k in 0..6 {
                    if !(turns && k >= 3) {
                        a[i * 6 + k] += w * (j.cam[0][i] * j.cam[0][k] + j.cam[1][i] * j.cam[1][k])
                    }
                }
                b[i] += w * (j.cam[0][i] * r[0] + j.cam[1][i] * r[1])
            }
        }
        let mut done = true;
        for _ in 0..6 {
            let (mut m, mut y) = (a, b);
            for i in 0..6 {
                m[i * 6 + i] += damp * m[i * 6 + i] + if turns && i >= 3 { 1.0 } else { 1e-12 }
            }
            if !solve(&mut m, &mut y, 6) {
                damp *= 10.0;
                continue;
            }
            let q = turned(&p, [y[0], y[1], y[2]], [y[3], y[4], y[5]]);
            let d = cost(&q);
            if d < c {
                done = (c - d) / c.max(1e-300) < 1e-9;
                (p, c) = (q, d);
                damp = (damp * 0.2).max(1e-9);
                break;
            }
            damp *= 8.0
        }
        if done {
            break;
        }
    }
    let (mut sum, mut n) = (0.0, 0);
    for (x, s) in list {
        let q = p.to(*x);
        if q[2] > 1e-6 {
            let v = l.see(q);
            let e = (v[0] - s[0]).hypot(v[1] - s[1]);
            if e < soft * 4.0 {
                sum += e * e;
                n += 1
            }
        }
    }
    (p, (sum / n.max(1) as f64).sqrt(), n)
}
/// Where two or more rays meet best, and the widest angle between them.
fn met(l: &Lens, seen: &[(&Pose, P)]) -> Option<(V, f64)> {
    let mut a = [[0.0f64; 3]; 3];
    let mut b = [0.0f64; 3];
    let mut dirs = vec![];
    for (p, s) in seen {
        let d = unit(trot(&p.r, l.ray(*s)));
        let o = p.place();
        dirs.push(d);
        for i in 0..3 {
            for j in 0..3 {
                let m = (i == j) as u8 as f64 - d[i] * d[j];
                a[i][j] += m;
                b[i] += m * o[j]
            }
        }
    }
    let mut wide = 0.0f64;
    for i in 0..dirs.len() {
        for j in i + 1..dirs.len().min(i + 12) {
            wide = wide.max(dot(dirs[i], dirs[j]).clamp(-1.0, 1.0).acos())
        }
        wide = wide.max(dot(dirs[0], dirs[i]).clamp(-1.0, 1.0).acos())
    }
    let mut x = rot(&inv3(&a)?, b);
    if !x.iter().all(|v| v.is_finite()) {
        return None;
    }
    // as it is seen
    for _ in 0..8 {
        let (mut v, mut h) = ([[0.0f64; 3]; 3], [0.0f64; 3]);
        for (p, s) in seen {
            let (z, j) = slope(l, p, x)?;
            let r = [s[0] - z[0], s[1] - z[1]];
            for a in 0..3 {
                for b in 0..3 {
                    v[a][b] += j.point[0][a] * j.point[0][b] + j.point[1][a] * j.point[1][b]
                }
                h[a] += j.point[0][a] * r[0] + j.point[1][a] * r[1]
            }
        }
        for a in 0..3 {
            v[a][a] *= 1.0 + 1e-6
        }
        let d = rot(&inv3(&v)?, h);
        x = add(x, d);
        if len(d) < 1e-9 * len(x).max(1.0) {
            break;
        }
    }
    seen.iter().all(|(p, _)| p.to(x)[2] > 1e-4).then_some((x, wide))
}
/// The turn that brings directions onto others best (by steps, from none).
fn spun(a: &[V], b: &[V]) -> [V; 3] {
    let mut p = Pose::ID;
    for _ in 0..30 {
        let (mut m, mut g) = ([[0.0f64; 3]; 3], [0.0f64; 3]);
        for (x, y) in a.iter().zip(b) {
            let q = rot(&p.r, *x);
            let r = sub(*y, q);
            let w = huber(len(r), 0.02);
            // d q / d w = -[q]x
            let j = [[0.0, q[2], -q[1]], [-q[2], 0.0, q[0]], [q[1], -q[0], 0.0]];
            for i in 0..3 {
                for k in 0..3 {
                    m[i][k] += w * (0..3).map(|c| j[c][i] * j[c][k]).sum::<f64>()
                }
                g[i] += w * (0..3).map(|c| j[c][i] * r[c]).sum::<f64>()
            }
        }
        for i in 0..3 {
            m[i][i] += 1e-9
        }
        let Some(i) = inv3(&m) else { break };
        let d = rot(&i, g);
        p = turned(&p, d, [0.0; 3]);
        if len(d) < 1e-10 {
            break;
        }
    }
    p.r
}
/// Two poses from directions of the same things: turn, way (of length 1), how far off the rays are.
fn pair(a: &[V], b: &[V], soft: f64) -> Option<(Pose, f64)> {
    let start = spun(&a.iter().map(|v| unit(*v)).collect::<Vec<_>>(), &b.iter().map(|v| unit(*v)).collect::<Vec<_>>());
    let error = |p: &Pose, x: V, y: V| -> f64 {
        // Sampson's distance of y' E x
        let e = |v: V| cross(p.t, rot(&p.r, v));
        let ex = e(x);
        let ety = trot(&p.r, cross(y, p.t));
        let n = dot(y, ex);
        let d = ex[0] * ex[0] + ex[1] * ex[1] + ety[0] * ety[0] + ety[1] * ety[1];
        n / d.max(1e-18).sqrt()
    };
    let cost = |p: &Pose| -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| {
                let e = error(p, *x, *y).abs();
                if e <= soft { e * e } else { soft * (2.0 * e - soft) }
            })
            .sum()
    };
    let mut best: Option<(Pose, f64)> = None;
    for k in 0..26 {
        // directions over a half ball
        let z = (k as f64 + 0.5) / 26.0;
        let (s, c) = (k as f64 * 2.399963).sin_cos();
        let r = (1.0 - z * z).sqrt();
        let mut p = Pose { r: start, t: [r * c, r * s, z] };
        let mut now = cost(&p);
        let mut damp = 1e-3;
        for _ in 0..25 {
            // the way changes across itself
            let u = unit(if p.t[0].abs() < 0.9 { cross(p.t, [1., 0., 0.]) } else { cross(p.t, [0., 1., 0.]) });
            let v = cross(p.t, u);
            let moved = |d: &[f64; 5]| {
                let mut q = Pose { t: unit(add(p.t, add(mul(u, d[3]), mul(v, d[4])))), r: p.r };
                q.r = mm(&exp([d[0], d[1], d[2]]), &q.r);
                q
            };
            let (mut m, mut g) = ([0.0f64; 25], [0.0f64; 5]);
            const H: f64 = 1e-6;
            let steps: Vec<Pose> = (0..5).map(|i| moved(&std::array::from_fn(|j| if i == j { H } else { 0.0 }))).collect();
            for (x, y) in a.iter().zip(b) {
                let e = error(&p, *x, *y);
                let w = huber(e.abs(), soft);
                let j: [f64; 5] = std::array::from_fn(|i| (error(&steps[i], *x, *y) - e) / H);
                for i in 0..5 {
                    for k in 0..5 {
                        m[i * 5 + k] += w * j[i] * j[k]
                    }
                    g[i] -= w * j[i] * e
                }
            }
            let mut on = false;
            for _ in 0..5 {
                let (mut a2, mut y) = (m, g);
                for i in 0..5 {
                    a2[i * 5 + i] += damp * a2[i * 5 + i] + 1e-15
                }
                if !solve(&mut a2, &mut y, 5) {
                    damp *= 10.0;
                    continue;
                }
                let q = moved(&y);
                let c = cost(&q);
                if c < now {
                    on = (now - c) / now.max(1e-300) > 1e-6;
                    p = q;
                    p.r = turned(&p, [0.0; 3], [0.0; 3]).r;
                    now = c;
                    damp *= 0.2;
                    break;
                }
                damp *= 8.0
            }
            if !on {
                break;
            }
        }
        if best.as_ref().is_none_or(|b| now < b.1) {
            best = Some((p, now))
        }
    }
    let (p, c) = best?;
    // of the two ways (and of two turns) the one that has things in front of both
    let f = Lens { f: 1.0, k: 0.0, d2: 1.0 };
    let front = |p: &Pose| a.iter().zip(b).filter(|(x, y)| met(&f, &[(&Pose::ID, [x[0], x[1]]), (p, [y[0], y[1]])]).is_some()).count();
    let t = p.t;
    // the other turn of the same constraint: half round the way
    let half = exp(mul(t, std::f64::consts::PI));
    let all = [Pose { r: p.r, t }, Pose { r: p.r, t: mul(t, -1.0) }, Pose { r: mm(&half, &p.r), t }, Pose { r: mm(&half, &p.r), t: mul(t, -1.0) }];
    let n: Vec<usize> = all.iter().map(front).collect();
    let i = (0..4).max_by_key(|i| (n[*i], 4 - i))?;
    (n[i] * 2 > a.len()).then_some((all[i], c / a.len() as f64))
}
/// Frames that see enough of something new: each a few hundredths of the picture from the one before.
fn keys(tracks: &[Track], frames: usize) -> Vec<u32> {
    let shift = |a: u32, b: u32| -> Option<f64> {
        let mut d: Vec<f64> = tracks.iter().filter_map(|t| Some((t.at(a)?, t.at(b)?))).map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1])).collect();
        if d.len() < 8 {
            return None;
        }
        d.sort_by(f64::total_cmp);
        Some(d[d.len() / 2])
    };
    let seen: Vec<bool> = {
        let mut v = vec![0; frames];
        tracks.iter().for_each(|t| t.seen.iter().for_each(|s| v[s.0 as usize] += 1));
        v.into_iter().map(|n| n >= 12).collect()
    };
    let all: Vec<u32> = (0..frames as u32).filter(|f| seen[*f as usize]).collect();
    let Some(first) = all.first().copied() else { return vec![] };
    for step in [0.02, 0.03, 0.045, 0.07, 0.1, 0.15, 0.25, 0.4] {
        let mut v = vec![first];
        let mut last = first;
        for f in &all {
            let s = shift(*v.last().unwrap_or(&first), *f);
            match s {
                Some(s) if s < step => {}
                // what they share is too little: the one before it
                None if last != v[v.len() - 1] => v.push(last),
                _ if *f != first => v.push(*f),
                _ => {}
            }
            last = *f
        }
        if v.last() != all.last() {
            v.push(all[all.len() - 1])
        }
        v.dedup();
        if v.len() <= KEYS {
            return v;
        }
    }
    let n = all.len();
    (0..KEYS).map(|i| all[i * (n - 1) / (KEYS - 1)]).collect()
}
struct Model {
    cams: Vec<Option<Pose>>,
    points: Vec<Option<V>>,
    lens: Lens,
}
/// Everything that is known made to agree, and what does not left out.
fn adjust(m: &mut Model, keys: &[u32], tracks: &[Track], o: &Options, free: [bool; 2], rounds: usize, turns: bool) -> f64 {
    let soft = o.noise * 3.0;
    let which: Vec<usize> = (0..keys.len()).filter(|i| m.cams[*i].is_some()).collect();
    let place: std::collections::HashMap<u32, usize> = which.iter().enumerate().map(|(i, k)| (keys[*k], i)).collect();
    let mut points: Vec<usize> = (0..tracks.len()).filter(|i| m.points[*i].is_some()).collect();
    let mut count: Vec<usize> = tracks.iter().map(|t| t.seen.iter().filter(|s| place.contains_key(&s.0)).count()).collect();
    if points.len() > POINTS {
        // those that are seen longest
        points.sort_by(|a, b| count[*b].cmp(&count[*a]).then(a.cmp(b)));
        points.truncate(POINTS);
        points.sort_unstable()
    }
    count.clear();
    let mut obs = vec![];
    for (j, i) in points.iter().enumerate() {
        for (f, p) in &tracks[*i].seen {
            if let Some(c) = place.get(f) {
                obs.push((*c, j, *p))
            }
        }
    }
    let mut p = Problem {
        obs: &obs,
        cams: which.iter().filter_map(|i| m.cams[*i]).collect(),
        points: points.iter().filter_map(|i| m.points[*i]).collect(),
        lens: m.lens,
        turns,
        free,
        soft,
    };
    p.run(rounds);
    let (mut sum, mut n) = (0.0, 0);
    let mut worst = vec![0.0f64; points.len()];
    for (c, j, s) in &obs {
        let q = p.cams[*c].to(p.points[*j]);
        let e = if q[2] > 1e-6 {
            let v = p.lens.see(q);
            (v[0] - s[0]).hypot(v[1] - s[1])
        } else {
            1.0
        };
        worst[*j] = worst[*j].max(e);
        if e < soft * 4.0 {
            sum += e * e;
            n += 1
        }
    }
    m.lens = p.lens;
    for (k, i) in which.iter().enumerate() {
        m.cams[*i] = Some(p.cams[k])
    }
    for (j, i) in points.iter().enumerate() {
        m.points[*i] = (worst[j] < soft * 4.0).then_some(p.points[j])
    }
    (sum / n.max(1) as f64).sqrt()
}
fn newly(m: &mut Model, keys: &[u32], tracks: &[Track], o: &Options, least: f64) {
    for (i, t) in tracks.iter().enumerate() {
        if m.points[i].is_some() {
            continue;
        }
        let seen: Vec<(&Pose, P)> = keys.iter().enumerate().filter_map(|(k, f)| Some((m.cams[k].as_ref()?, t.at(*f)?))).collect();
        if seen.len() < 2 {
            continue;
        }
        let Some((x, wide)) = met(&m.lens, &seen) else { continue };
        let fits = seen.iter().all(|(p, s)| {
            let v = m.lens.see(p.to(x));
            (v[0] - s[0]).hypot(v[1] - s[1]) < o.noise * 8.0
        });
        if fits && wide > least {
            m.points[i] = Some(x)
        }
    }
}
/// The whole of it for a focal length to begin with.
fn build(tracks: &[Track], keys: &[u32], f: f64, o: &Options, rounds: usize) -> Option<(Model, f64)> {
    let lens = Lens { f, k: 0.0, d2: 0.25 * (o.aspect * o.aspect + 1.0) };
    let shared = |a: u32, b: u32| -> Vec<usize> { (0..tracks.len()).filter(|i| tracks[*i].at(a).is_some() && tracks[*i].at(b).is_some()).collect() };
    // the pair that sees enough from sides that are different enough
    let mut best: Option<(f64, usize, usize, Pose, Vec<usize>)> = None;
    for i in 0..keys.len() {
        for j in i + 1..keys.len().min(i + 10) {
            let s = shared(keys[i], keys[j]);
            if s.len() < 16 {
                break;
            }
            // (few of the possible: those from the middle of where much is shared)
            if j - i < 2 && keys.len() > 6 || i % (keys.len() / 12 + 1) != 0 {
                continue;
            }
            let some: Vec<usize> = s.iter().copied().step_by(s.len() / 120 + 1).collect();
            let of = |k: u32| some.iter().filter_map(|t| tracks[*t].at(k)).map(|p| lens.ray(p)).collect::<Vec<_>>();
            let (a, b) = (of(keys[i]), of(keys[j]));
            let Some((p, _)) = pair(&a, &b, o.noise * 3.0 / f) else { continue };
            let one = Lens { f: 1.0, k: 0.0, d2: 1.0 };
            let mut angles: Vec<f64> = a.iter().zip(&b).filter_map(|(x, y)| met(&one, &[(&Pose::ID, [x[0], x[1]]), (&p, [y[0], y[1]])])).map(|m| m.1).collect();
            if angles.len() * 2 < a.len() {
                continue;
            }
            angles.sort_by(f64::total_cmp);
            let mid = angles[angles.len() / 2];
            let score = mid.min(0.2) * (s.len() as f64).sqrt();
            if mid > 0.015 && best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, i, j, p, s))
            }
        }
    }
    let (_, i, j, p, s) = best?;
    let mut m = Model { cams: vec![None; keys.len()], points: vec![None; tracks.len()], lens };
    m.cams[i] = Some(Pose::ID);
    m.cams[j] = Some(p);
    for t in s {
        if let (Some(a), Some(b)) = (tracks[t].at(keys[i]), tracks[t].at(keys[j]))
            && let Some((x, w)) = met(&lens, &[(&Pose::ID, a), (&p, b)])
            && w > 0.008
        {
            m.points[t] = Some(x)
        }
    }
    adjust(&mut m, keys, tracks, o, [false, false], 12, false);
    // the others, the nearest to what is known first
    for round in 0..keys.len() {
        let next = (0..keys.len())
            .filter(|k| m.cams[*k].is_none())
            .map(|k| (k, (0..tracks.len()).filter(|t| m.points[*t].is_some() && tracks[*t].at(keys[k]).is_some()).count()))
            .filter(|x| x.1 >= 10)
            .max_by_key(|x| (x.1, usize::MAX - x.0));
        let Some((k, _)) = next else { break };
        let near = (0..keys.len()).filter(|i| m.cams[*i].is_some()).min_by_key(|i| i.abs_diff(k)).and_then(|i| m.cams[i])?;
        let list: Vec<(V, P)> = (0..tracks.len()).filter_map(|t| Some((m.points[t]?, tracks[t].at(keys[k])?))).collect();
        let (p, e, n) = placed(&m.lens, &near, &list, o.noise * 4.0, false);
        if e > o.noise * 12.0 || n * 2 < list.len() {
            break;
        }
        m.cams[k] = Some(p);
        newly(&mut m, keys, tracks, o, 0.01);
        if round % 4 == 3 {
            adjust(&mut m, keys, tracks, o, [round > 3 && o.focal.is_none(), false], 4, false);
            newly(&mut m, keys, tracks, o, 0.01)
        }
    }
    let e = adjust(&mut m, keys, tracks, o, [o.focal.is_none(), false], rounds, false);
    Some((m, e))
}
/// How a camera that only turns sees: rays of all frames on one ball.
fn nodal(tracks: &[Track], keys: &[u32], f: f64, o: &Options, rounds: usize) -> Option<(Model, f64)> {
    let lens = Lens { f, k: 0.0, d2: 0.25 * (o.aspect * o.aspect + 1.0) };
    let mut m = Model { cams: vec![None; keys.len()], points: vec![None; tracks.len()], lens };
    m.cams[0] = Some(Pose::ID);
    for k in 0..keys.len() {
        if k > 0 {
            let list: Vec<(V, V)> = (0..tracks.len()).filter_map(|t| Some((m.points[t]?, unit(lens.ray(tracks[t].at(keys[k])?))))).collect();
            if list.len() < 8 {
                break;
            }
            let (a, b): (Vec<V>, Vec<V>) = list.into_iter().unzip();
            m.cams[k] = Some(Pose { r: spun(&a, &b), t: [0.0; 3] })
        }
        let p = m.cams[k]?;
        for t in 0..tracks.len() {
            if m.points[t].is_none()
                && let Some(s) = tracks[t].at(keys[k])
            {
                m.points[t] = Some(unit(trot(&p.r, lens.ray(s))))
            }
        }
    }
    let e = adjust(&mut m, keys, tracks, o, [o.focal.is_none(), false], rounds, true);
    Some((m, e))
}
pub fn run(tracks: &[Track], frames: usize, o: &Options, stop: &dyn Fn(f64) -> bool) -> Result<Solved, String> {
    let sound: Vec<Track> = tracks.iter().filter(|t| t.seen.len() >= 3).cloned().collect();
    let back: Vec<usize> = (0..tracks.len()).filter(|i| tracks[*i].seen.len() >= 3).collect();
    let tracks = &sound;
    if tracks.len() < 16 || frames < 3 {
        return Err("too few things could be followed".into());
    }
    let keys = keys(tracks, frames);
    if keys.len() < 2 {
        return Err("the camera stands still, or too few things could be followed".into());
    }
    let focals: Vec<f64> = match o.focal {
        Some(f) => vec![f],
        // from 100 degrees of the height to 14
        None => vec![0.45, 0.7, 1.0, 1.4, 2.0, 2.9, 4.2],
    };
    let mut best: Option<(Model, f64, bool)> = None;
    let count = |m: &Model| m.cams.iter().flatten().count() * 10_000 + m.points.iter().flatten().count().min(5000);
    let better = |a: (&Model, f64), b: (&Model, f64)| {
        // far more that agrees, or as much that agrees better
        let (x, y) = (count(a.0) as f64, count(b.0) as f64);
        if x > y * 1.15 { true } else if x < y * 0.87 { false } else { a.1 < b.1 }
    };
    for (i, f) in focals.iter().enumerate() {
        if stop(0.05 + 0.6 * i as f64 / focals.len() as f64) {
            return Err("stopped".into());
        }
        if let Some((m, e)) = build(tracks, &keys, *f, o, 12)
            && best.as_ref().is_none_or(|b| better((&m, e), (&b.0, b.1)))
        {
            best = Some((m, e, false))
        }
    }
    let solved = best.as_ref().is_some_and(|b| b.0.cams.iter().flatten().count() >= keys.len().div_ceil(2) && b.1 < o.noise * 4.0);
    // perhaps it only turns: that explains as much as it would with a way, which noise gives to everything
    let mut turn: Option<(Model, f64)> = None;
    for f in &focals {
        if let Some((m, e)) = nodal(tracks, &keys, *f, o, 20)
            && turn.as_ref().is_none_or(|b| better((&m, e), (&b.0, b.1)))
        {
            turn = Some((m, e))
        }
    }
    let alike = best.as_ref().map_or(f64::INFINITY, |b| b.1 * 1.5 + o.noise * 0.2);
    let most = best.as_ref().filter(|_| solved).map_or(0, |b| count(&b.0));
    if let Some((m, e)) = turn.filter(|t| t.1 < (if solved { alike } else { o.noise * 3.0 }) && t.0.cams.iter().flatten().count() >= 2 && count(&t.0) * 100 >= most * 85) {
        best = Some((m, e, true))
    }
    let Some((mut m, _, turns)) = best else {
        return Err("the things that were followed do not agree on a way of the camera: too little moves, or too much moves by itself".into());
    };
    if stop(0.7) {
        return Err("stopped".into());
    }
    let free = [o.focal.is_none(), false];
    for _ in 0..2 {
        if !turns {
            newly(&mut m, &keys, tracks, o, 0.008)
        }
        adjust(&mut m, &keys, tracks, o, free, 15, turns);
    }
    if o.bends {
        adjust(&mut m, &keys, tracks, o, [o.focal.is_none(), true], 25, turns);
        if !turns {
            newly(&mut m, &keys, tracks, o, 0.008);
            adjust(&mut m, &keys, tracks, o, [o.focal.is_none(), true], 25, turns);
        }
    }
    if stop(0.85) {
        return Err("stopped".into());
    }
    // every frame among what is known
    let mut poses: Vec<Option<Pose>> = vec![None; frames];
    for (k, f) in keys.iter().enumerate() {
        poses[*f as usize] = m.cams[k]
    }
    let known: Vec<(usize, Pose)> = poses.iter().enumerate().filter_map(|(i, p)| Some((i, (*p)?))).collect();
    if known.len() < 2 {
        return Err("too few frames could be placed".into());
    }
    let mut by_frame: Vec<Vec<(usize, P)>> = vec![vec![]; frames];
    for (i, t) in tracks.iter().enumerate() {
        t.seen.iter().filter(|s| (s.0 as usize) < frames).for_each(|s| by_frame[s.0 as usize].push((i, s.1)))
    }
    for f in 0..frames {
        if poses[f].is_some() {
            continue;
        }
        let near = known.iter().min_by_key(|k| k.0.abs_diff(f)).map(|k| k.1).unwrap_or(Pose::ID);
        let near = if f > 0 { poses[f - 1].unwrap_or(near) } else { near };
        let list: Vec<(V, P)> = by_frame[f].iter().filter_map(|(t, p)| Some((m.points[*t]?, *p))).collect();
        if list.len() < 6 {
            continue;
        }
        let (p, e, n) = placed(&m.lens, &near, &list, o.noise * 3.0, turns);
        if e < o.noise * 8.0 && n * 2 >= list.len() {
            poses[f] = Some(p)
        }
    }
    let (mut sum, mut used) = (0.0, 0);
    for f in 0..frames {
        let Some(p) = poses[f] else { continue };
        for (t, s) in &by_frame[f] {
            let Some(x) = m.points[*t] else { continue };
            let q = p.to(x);
            if q[2] > 1e-6 {
                let v = m.lens.see(q);
                let e = (v[0] - s[0]).hypot(v[1] - s[1]);
                if e < o.noise * 12.0 {
                    sum += e * e;
                    used += 1
                }
            }
        }
    }
    let points: Vec<(usize, V)> = m.points.iter().enumerate().filter_map(|(i, p)| Some((back[i], (*p)?))).collect();
    let all: usize = tracks.iter().map(|t| t.seen.len()).sum();
    if points.len() < 12 || used * 3 < all || poses.iter().flatten().count() * 2 < frames {
        return Err("the things that were followed do not agree on a way of the camera: too little moves, or too much moves by itself".into());
    }
    Ok(Solved { focal: m.lens.f, k1: m.lens.k, poses, points, error: (sum / used.max(1) as f64).sqrt(), used, turns })
}
/// The plane that most things lie on and that cameras stand above: a place of it, its normal (towards the cameras), how many lie on it.
pub fn ground(s: &Solved) -> Option<(V, V, usize)> {
    let pts: Vec<V> = s.points.iter().map(|p| p.1).collect();
    if s.turns || pts.len() < 12 {
        return None;
    }
    let cams: Vec<Pose> = s.poses.iter().flatten().copied().collect();
    let up = unit(cams.iter().fold([0.0; 3], |a, p| add(a, mul(p.r[1], -1.0))));
    let mid = mul(cams.iter().fold([0.0; 3], |a, p| add(a, p.place())), 1.0 / cams.len().max(1) as f64);
    let mut far: Vec<f64> = pts.iter().map(|p| len(sub(*p, mid))).collect();
    far.sort_by(f64::total_cmp);
    let tol = far[far.len() / 2] * 0.012;
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x as usize % pts.len()
    };
    let mut best: Option<(usize, V, V)> = None;
    for _ in 0..1500 {
        let (a, b, c) = (pts[next()], pts[next()], pts[next()]);
        let n = unit(cross(sub(b, a), sub(c, a)));
        if len(n) < 0.5 {
            continue;
        }
        let n = if dot(n, sub(mid, a)) < 0.0 { mul(n, -1.0) } else { n };
        // not steeper than it could be walked on
        if dot(n, up) < 0.5 {
            continue;
        }
        let k = pts.iter().filter(|p| dot(sub(**p, a), n).abs() < tol).count();
        if best.as_ref().is_none_or(|b| k > b.0) {
            best = Some((k, a, n))
        }
    }
    let (_, a, n) = best?;
    // the plane of those that lie on it, by least squares
    let on: Vec<V> = pts.iter().copied().filter(|p| dot(sub(*p, a), n).abs() < tol).collect();
    if on.len() < 8 {
        return None;
    }
    let c = mul(on.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / on.len() as f64);
    let mut m = [[0.0f64; 3]; 3];
    for p in &on {
        let d = sub(*p, c);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += d[i] * d[j]
            }
        }
    }
    for i in 0..3 {
        m[i][i] += 1e-12
    }
    // the least direction: by the inverse, again and again
    let i = inv3(&m)?;
    let mut v = n;
    for _ in 0..50 {
        v = unit(rot(&i, v))
    }
    let v = if dot(v, n) < 0.0 { mul(v, -1.0) } else { v };
    Some((c, v, on.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Rng(u64);
    impl Rng {
        fn unit(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as f64 / (1u64 << 31) as f64
        }
        fn normal(&mut self) -> f64 {
            (-2.0 * self.unit().max(1e-12).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
        }
    }
    /// A world of points (on a floor and in the air) that a camera passes; what it sees, with noise, and some that move by themselves.
    fn world(frames: usize, f: f64, k: f64, noise: f64, way: &dyn Fn(f64) -> Pose) -> (Vec<Track>, Vec<Pose>, Lens) {
        let mut r = Rng(42);
        let lens = Lens { f, k, d2: 0.25 * ((16.0f64 / 9.0).powi(2) + 1.0) };
        let pts: Vec<V> = (0..500).map(|i| if i % 2 == 0 { [r.unit() * 16.0 - 8.0, 1.5, 3.0 + r.unit() * 14.0] } else { [r.unit() * 16.0 - 8.0, r.unit() * 6.0 - 4.5, 4.0 + r.unit() * 12.0] }).collect();
        let poses: Vec<Pose> = (0..frames).map(|i| way(i as f64 / (frames - 1) as f64)).collect();
        let mut tracks = vec![];
        for (i, x) in pts.iter().enumerate() {
            let mut t = Track::default();
            for (n, p) in poses.iter().enumerate() {
                let q = p.to(*x);
                if q[2] < 0.5 {
                    continue;
                }
                let mut s = lens.see(q);
                // (two of a hundred go their own way)
                if i % 50 == 7 {
                    s[0] += n as f64 * 0.001
                }
                s = [s[0] + r.normal() * noise, s[1] + r.normal() * noise];
                if s[0].abs() < 16.0 / 18.0 && s[1].abs() < 0.5 {
                    t.seen.push((n as u32, s))
                } else if !t.seen.is_empty() {
                    break;
                }
            }
            if t.seen.len() > 2 {
                tracks.push(t)
            }
        }
        (tracks, poses, lens)
    }
    fn at(place: V, turn: V) -> Pose {
        let r = mm(&exp([turn[0], 0.0, 0.0]), &mm(&exp([0.0, turn[1], 0.0]), &exp([0.0, 0.0, turn[2]])));
        Pose { r, t: mul(rot(&r, place), -1.0) }
    }
    /// How far places of cameras are from the true ones, after the best similarity; as a share of the way's length.
    fn off(a: &[Pose], b: &[Pose]) -> f64 {
        let (pa, pb): (Vec<V>, Vec<V>) = (a.iter().map(Pose::place).collect(), b.iter().map(Pose::place).collect());
        // turned by the first pose, scaled by lengths, moved by middles
        let r = mm(&[[b[0].r[0][0], b[0].r[1][0], b[0].r[2][0]], [b[0].r[0][1], b[0].r[1][1], b[0].r[2][1]], [b[0].r[0][2], b[0].r[1][2], b[0].r[2][2]]], &a[0].r);
        let mid = |v: &[V]| mul(v.iter().fold([0.0; 3], |s, p| add(s, *p)), 1.0 / v.len() as f64);
        let (ma, mb) = (mid(&pa), mid(&pb));
        let spread = |v: &[V], m: V| v.iter().map(|p| dot(sub(*p, m), sub(*p, m))).sum::<f64>().sqrt();
        let k = spread(&pb, mb) / spread(&pa, ma);
        let e = pa.iter().zip(&pb).map(|(x, y)| len(sub(add(rot(&r, mul(sub(*x, ma), k)), mb), *y))).fold(0.0, f64::max);
        e / len(sub(pb[0], pb[pb.len() - 1]))
    }
    const PX: f64 = 1.0 / 1080.0;
    #[test]
    fn a_way_is_found_with_its_focal_length() {
        let ways: Vec<(&str, f64, f64, Box<dyn Fn(f64) -> Pose>)> = vec![
            ("aside", 1.2, 0.0, Box::new(|t| at([t * 4.0 - 2.0, 0.1 * (t * 9.0).sin(), 0.0], [0.02, 0.1 * t, 0.0]))),
            ("round", 1.9, 0.0, Box::new(|t| at([(t - 0.5) * 8.0, -0.5 * t, 2.0 * (t - 0.5).powi(2)], [0.05, -(t - 0.5) * 0.7, 0.03 * t]))),
            ("forward", 0.9, 0.0, Box::new(|t| at([0.3 * t, 0.0, t * 3.0], [0.0, 0.05 * t, 0.0]))),
            ("bent", 1.0, -0.12, Box::new(|t| at([t * 4.0 - 2.0, 0.3 * t, 0.5 * t], [0.0, 0.2 * t, 0.0]))),
        ];
        for (what, f, k, way) in ways {
            let (tracks, poses, _) = world(90, f, k, 0.15 * PX, &*way);
            let s = run(&tracks, 90, &Options::default(), &|_| false).unwrap_or_else(|e| panic!("{what}: {e}"));
            let got: Vec<Pose> = s.poses.iter().map(|p| p.unwrap_or_else(|| panic!("{what}: a frame is missing"))).collect();
            let e = off(&got, &poses);
            println!("{what}: focal {} of {f}, k1 {} of {k}, {} points, error {:.3} px, way off by {:.4}", s.focal, s.k1, s.points.len(), s.error / PX, e);
            assert!(s.error < 0.5 * PX, "{what}: {} px", s.error / PX);
            assert!((s.focal / f - 1.0).abs() < 0.03, "{what}: focal {} of {f}", s.focal);
            assert!((s.k1 - k).abs() < 0.02, "{what}: k1 {} of {k}", s.k1);
            assert!(e < 0.03 && !s.turns, "{what}: {e}");
            // the floor is found: its normal is up
            let (_, n, many) = ground(&s).unwrap();
            let up = rot(&mm(&[[poses[0].r[0][0], poses[0].r[1][0], poses[0].r[2][0]], [poses[0].r[0][1], poses[0].r[1][1], poses[0].r[2][1]], [poses[0].r[0][2], poses[0].r[1][2], poses[0].r[2][2]]], &got[0].r), n);
            assert!(up[1] < -0.999 && many > 40, "{what}: {up:?} {many}")
        }
    }
    #[test]
    fn a_known_focal_length_is_kept() {
        let (tracks, _, _) = world(60, 1.2, 0.0, 0.1 * PX, &|t| at([t * 3.0, 0.0, 0.0], [0.0, 0.1 * t, 0.0]));
        let s = run(&tracks, 60, &Options { focal: Some(1.2), bends: false, ..Default::default() }, &|_| false).unwrap();
        assert!(s.focal == 1.2 && s.k1 == 0.0 && s.error < 0.3 * PX)
    }
    #[test]
    fn a_camera_that_only_turns_is_told() {
        let (tracks, poses, _) = world(60, 1.3, 0.0, 0.1 * PX, &|t| at([0.0; 3], [0.1 * t, 0.5 * t, 0.02 * t]));
        let s = run(&tracks, 60, &Options { bends: false, ..Default::default() }, &|_| false).unwrap();
        assert!(s.turns && s.error < 0.4 * PX && (s.focal / 1.3 - 1.0).abs() < 0.04, "{} {} {}", s.turns, s.error / PX, s.focal);
        let (a, b) = (s.poses[59].unwrap(), &poses[59]);
        let rel = mm(&a.r, &[[s.poses[0].unwrap().r[0][0], s.poses[0].unwrap().r[1][0], s.poses[0].unwrap().r[2][0]], [s.poses[0].unwrap().r[0][1], s.poses[0].unwrap().r[1][1], s.poses[0].unwrap().r[2][1]], [s.poses[0].unwrap().r[0][2], s.poses[0].unwrap().r[1][2], s.poses[0].unwrap().r[2][2]]]);
        let want = mm(&b.r, &[[poses[0].r[0][0], poses[0].r[1][0], poses[0].r[2][0]], [poses[0].r[0][1], poses[0].r[1][1], poses[0].r[2][1]], [poses[0].r[0][2], poses[0].r[1][2], poses[0].r[2][2]]]);
        assert!((0..3).all(|i| (0..3).all(|j| (rel[i][j] - want[i][j]).abs() < 0.01)), "{rel:?} {want:?}");
        assert!(ground(&s).is_none())
    }
    #[test]
    fn what_cannot_be_solved_is_said() {
        assert!(run(&[], 10, &Options::default(), &|_| false).is_err());
        let mut r = Rng(3);
        // things that go wherever they want
        let tracks: Vec<Track> = (0..200).map(|_| Track { seen: (0..40).map(|f| (f, [r.unit() - 0.5, r.unit() - 0.5])).collect() }).collect();
        assert!(run(&tracks, 40, &Options::default(), &|_| false).is_err());
        // four of five go their own way: what the fifth says is not the way of the camera
        let (mut tracks, _, _) = world(40, 1.2, 0.0, 0.1 * PX, &|t| at([t * 3.0, 0.0, 0.0], [0.0, 0.1 * t, 0.0]));
        for (i, t) in tracks.iter_mut().enumerate().filter(|x| x.0 % 5 != 0) {
            let (d, e) = (0.006 * (r.unit() - 0.5), 0.006 * (r.unit() - 0.5));
            let w = 0.2 + (i % 7) as f64 * 0.1;
            t.seen.iter_mut().for_each(|s| {
                let n = s.0 as f64;
                s.1 = [s.1[0] + d * n + 0.01 * (n * w).sin(), s.1[1] + e * n + 0.01 * (n * w * 1.3).cos()]
            })
        }
        let s = run(&tracks, 40, &Options::default(), &|_| false);
        assert!(s.is_err(), "{:?}", s.map(|s| (s.used, s.points.len(), s.error / PX)));
        // nothing moves
        let tracks: Vec<Track> = (0..200)
            .map(|_| {
                let p = [r.unit() - 0.5, r.unit() - 0.5];
                Track { seen: (0..40).map(|f| (f, p)).collect() }
            })
            .collect();
        let s = run(&tracks, 40, &Options::default(), &|_| false);
        assert!(s.is_err() || s.is_ok_and(|s| s.turns))
    }
}
