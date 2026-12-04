//! A surface that bends and folds (cloth, skin, a page), followed as a mesh (fx-surface-track): what is marked in it is found in every picture again, with the
//! marks of the first one (so that nothing drifts), and a mesh is laid through them that is as smooth as they allow. What covers the surface is told by what it
//! looks like: where a picture does not look as the surface did, as the light on it is now, something stands before it.
use crate::frames::{Ctl, Want, read_all, Order, grab};
use crate::geom::P2;
use crate::image::{CornerOptions, Gray, Pyramid, Scratch, corners};
use crate::klt::{AffineTemplate, Klt};
use crate::mask::{Mask, MaskTrack, Subject};
use crate::points;
use pn_base::*;
use pn_media::VideoSource;
use rayon::prelude::*;
use std::sync::Arc;

/// Cells of the mesh along each side.
pub const CELLS: usize = 12;
const N: usize = CELLS + 1;
const V: usize = N * N;
/// What is hidden is told of so many places along each side.
pub const MAP: usize = 64;
/// Pictures in which it is followed are no larger.
const SIZE: u32 = 1280;
/// Control points of the smooth surface along each side.
const C: usize = 10;

/// The mesh in one picture: vertices row by row (0..1 of the picture), how surely each is where it is, and where the surface is hidden (`MAP` x `MAP`, 255).
#[derive(Clone, Debug)]
pub struct Mesh {
    pub p: Vec<[f32; 2]>,
    pub sure: Vec<f32>,
    pub hidden: Mask,
}
impl Mesh {
    fn pack(&self) -> Mask {
        let mut m = Mask::empty(V as u32, points::ROWS + MAP as u32);
        (0..V).for_each(|i| points::put(&mut m, i, self.p[i], self.sure[i]));
        for y in 0..MAP {
            let at = (points::ROWS as usize + y) * V;
            m.v[at..at + MAP].copy_from_slice(&self.hidden.v[y * MAP..(y + 1) * MAP])
        }
        m
    }
    /// None: the frame has none.
    pub fn of(m: &Mask) -> Option<Mesh> {
        if m.w as usize != V || m.h != points::ROWS + MAP as u32 {
            return None;
        }
        let (p, sure): (Vec<_>, Vec<_>) = (0..V).map(|i| points::get(m, i)).unzip();
        if sure.iter().all(|s| *s <= 0.0) {
            return None;
        }
        let hidden = (0..MAP).flat_map(|y| m.v[(points::ROWS as usize + y) * V..][..MAP].to_vec()).collect();
        Some(Mesh { p, sure, hidden: Mask { w: MAP as u32, h: MAP as u32, v: hidden } })
    }
}
/// The four basis functions of a cubic B-spline and which control points they belong to, for a place 0..1 along a side.
fn basis(t: f64) -> (usize, [f64; 4]) {
    let x = t.clamp(0.0, 1.0) * (C - 3) as f64;
    let i = (x as usize).min(C - 4);
    let f = x - i as f64;
    let g = 1.0 - f;
    (i, [g * g * g / 6.0, (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0, (-3.0 * f * f * f + 3.0 * f * f + 3.0 * f + 1.0) / 6.0, f * f * f / 6.0])
}
/// A smooth surface over the unit square: its control points.
#[derive(Clone)]
struct Sheet(Vec<P2>);
impl Sheet {
    fn at(&self, uv: P2) -> P2 {
        let ((i, a), (j, b)) = (basis(uv[0]), basis(uv[1]));
        let mut o = [0.0; 2];
        for (q, wb) in b.iter().enumerate() {
            for (p, wa) in a.iter().enumerate() {
                let c = self.0[(j + q) * C + i + p];
                (0..2).for_each(|k| o[k] += wa * wb * c[k])
            }
        }
        o
    }
    /// How the surface is stretched at a place: the derivative along u and v.
    fn slope(&self, uv: P2) -> [P2; 2] {
        let e = 1e-3;
        let d = |a: P2, b: P2| {
            let (p, q) = (self.at([(uv[0] + a[0]).min(1.0), (uv[1] + a[1]).min(1.0)]), self.at([(uv[0] - b[0]).max(0.0), (uv[1] - b[1]).max(0.0)]));
            let s = (uv[0] + a[0]).min(1.0) - (uv[0] - b[0]).max(0.0) + (uv[1] + a[1]).min(1.0) - (uv[1] - b[1]).max(0.0);
            [(p[0] - q[0]) / s, (p[1] - q[1]) / s]
        };
        [d([e, 0.0], [e, 0.0]), d([0.0, e], [0.0, e])]
    }
    /// The surface through what was seen: (place, where it is, weight). `like`: it bends as that one does where nothing says otherwise.
    fn through(seen: &[(P2, P2, f64)], like: &Sheet, stiff: f64) -> Sheet {
        let n = C * C;
        let mut a = vec![0f64; n * n];
        let mut r = vec![[0f64; 2]; n];
        for (uv, p, w) in seen {
            let ((i, x), (j, y)) = (basis(uv[0]), basis(uv[1]));
            let q = like.at(*uv);
            let d = [p[0] - q[0], p[1] - q[1]];
            let list: Vec<(usize, f64)> = (0..16).map(|k| ((j + k / 4) * C + i + k % 4, x[k % 4] * y[k / 4])).collect();
            for (m, u) in &list {
                for (l, v) in &list {
                    a[m * n + l] += w * u * v
                }
                (0..2).for_each(|k| r[*m][k] += w * u * d[k])
            }
        }
        // what is between bends evenly (second differences along rows, columns and across)
        let mut bend = |list: &[(usize, f64)], w: f64| {
            for (m, u) in list {
                for (l, v) in list {
                    a[m * n + l] += w * u * v
                }
            }
        };
        for y in 0..C {
            for x in 0..C {
                let at = |x: usize, y: usize| y * C + x;
                if x + 2 < C {
                    bend(&[(at(x, y), 1.0), (at(x + 1, y), -2.0), (at(x + 2, y), 1.0)], stiff)
                }
                if y + 2 < C {
                    bend(&[(at(x, y), 1.0), (at(x, y + 1), -2.0), (at(x, y + 2), 1.0)], stiff)
                }
                if x + 1 < C && y + 1 < C {
                    bend(&[(at(x, y), 1.0), (at(x + 1, y), -1.0), (at(x, y + 1), -1.0), (at(x + 1, y + 1), 1.0)], stiff * 2.0)
                }
                bend(&[(at(x, y), 1.0)], 1e-7)
            }
        }
        let d = solve(&mut a, r, n);
        Sheet(like.0.iter().zip(&d).map(|(c, d)| [c[0] + d[0], c[1] + d[1]]).collect())
    }
}
/// A positive definite system by its Cholesky factors; two right sides.
fn solve(a: &mut [f64], mut b: Vec<[f64; 2]>, n: usize) -> Vec<[f64; 2]> {
    for i in 0..n {
        for j in 0..=i {
            let mut s = a[i * n + j];
            for k in 0..j {
                s -= a[i * n + k] * a[j * n + k]
            }
            a[i * n + j] = if i == j { s.max(1e-12).sqrt() } else { s / a[j * n + j] }
        }
    }
    for i in 0..n {
        for k in 0..i {
            let (l, v) = (a[i * n + k], b[k]);
            (0..2).for_each(|q| b[i][q] -= l * v[q])
        }
        (0..2).for_each(|q| b[i][q] /= a[i * n + i])
    }
    for i in (0..n).rev() {
        for k in i + 1..n {
            let (l, v) = (a[k * n + i], b[k]);
            (0..2).for_each(|q| b[i][q] -= l * v[q])
        }
        (0..2).for_each(|q| b[i][q] /= a[i * n + i])
    }
    b
}
struct Mark {
    uv: P2,
    of: AffineTemplate,
    /// How the surface lay where it was taken (pixels per unit of u, v).
    slope: [P2; 2],
    /// Where it was last, and whether it was seen there.
    at: P2,
    seen: bool,
    missed: u32,
}
/// Follows one surface, picture after picture, in one direction.
pub struct Tracker {
    first: Arc<Pyramid>,
    last: Arc<Pyramid>,
    at_first: Sheet,
    now: Sheet,
    was: Sheet,
    marks: Vec<Mark>,
    /// Where something covered it in the picture before.
    shut: Mask,
    w: f64,
    h: f64,
}
fn near_shut(m: &Mask, uv: P2) -> bool {
    let (x, y) = ((uv[0] * MAP as f64) as i64, (uv[1] * MAP as f64) as i64);
    (-3..=3i64).any(|j| (-3..=3i64).any(|i| { let (a, b) = (x + i, y + j); a >= 0 && b >= 0 && a < MAP as i64 && b < MAP as i64 && m.v[b as usize * MAP + a as usize] > 90 }))
}
/// Radius of a mark.
const R: usize = 8;
fn mul(a: [f64; 4], p: P2) -> P2 {
    [a[0] * p[0] + a[1] * p[1], a[2] * p[0] + a[3] * p[1]]
}
/// How much of the pattern of a place the surface showed has changed by: from `was` (per u, v) to `now`.
fn change(was: [P2; 2], now: [P2; 2]) -> Option<[f64; 4]> {
    let d = was[0][0] * was[1][1] - was[1][0] * was[0][1];
    if d.abs() < 1e-9 {
        return None;
    }
    // (u, v) -> was^-1 -> now
    let inv = [was[1][1] / d, -was[1][0] / d, -was[0][1] / d, was[0][0] / d];
    Some([now[0][0] * inv[0] + now[1][0] * inv[2], now[0][0] * inv[1] + now[1][0] * inv[3], now[0][1] * inv[0] + now[1][1] * inv[2], now[0][1] * inv[1] + now[1][1] * inv[3]])
}
/// The projective way from the unit square to four corners.
fn onto(q: [P2; 4], uv: P2) -> P2 {
    // (Heckbert, "Fundamentals of Texture Mapping and Image Warping", 1989, 2.2.3: square to quadrilateral)
    let (dx1, dx2, sx) = (q[1][0] - q[2][0], q[3][0] - q[2][0], q[0][0] - q[1][0] + q[2][0] - q[3][0]);
    let (dy1, dy2, sy) = (q[1][1] - q[2][1], q[3][1] - q[2][1], q[0][1] - q[1][1] + q[2][1] - q[3][1]);
    let d = dx1 * dy2 - dx2 * dy1;
    let (g, h) = if d.abs() < 1e-12 { (0.0, 0.0) } else { ((sx * dy2 - dx2 * sy) / d, (dx1 * sy - sx * dy1) / d) };
    let (a, b) = (q[1][0] - q[0][0] + g * q[1][0], q[3][0] - q[0][0] + h * q[3][0]);
    let (e, f) = (q[1][1] - q[0][1] + g * q[1][1], q[3][1] - q[0][1] + h * q[3][1]);
    let w = g * uv[0] + h * uv[1] + 1.0;
    [(a * uv[0] + b * uv[1] + q[0][0]) / w, (e * uv[0] + f * uv[1] + q[0][1]) / w]
}
impl Tracker {
    /// `quad`: its corners in the first picture, 0..1 (top left, top right, bottom right, bottom left).
    pub fn new(first: Arc<Pyramid>, quad: [[f32; 2]; 4]) -> Result<Tracker> {
        let (w, h) = (first.w() as f64, first.h() as f64);
        let q = quad.map(|p| [p[0] as f64 * w, p[1] as f64 * h]);
        let area = 0.5 * (0..4).map(|i| q[i][0] * q[(i + 1) % 4][1] - q[(i + 1) % 4][0] * q[i][1]).sum::<f64>();
        ensure!(area.abs() > 900.0, "the surface is too small to be followed");
        // the sheet that lies as the quad does
        let zero = Sheet(vec![[0.0; 2]; C * C]);
        let grid: Vec<(P2, P2, f64)> = (0..24 * 24).map(|i| { let uv = [(i % 24) as f64 / 23.0, (i / 24) as f64 / 23.0]; (uv, onto(q, uv), 1.0) }).collect();
        let sheet = Sheet::through(&grid, &zero, 1e-5);
        let img = &first.levels[0];
        // places on it: corners of the picture, each with where on the surface it lies
        let lo = [0, 1].map(|k| q.iter().map(|p| p[k]).fold(f64::MAX, f64::min));
        let hi = [0, 1].map(|k| q.iter().map(|p| p[k]).fold(f64::MIN, f64::max));
        let inside = |p: P2| uv_of(q, p).filter(|u| (0.0..=1.0).contains(&u[0]) && (0.0..=1.0).contains(&u[1]));
        let size = (area.abs().sqrt() / 18.0).clamp(7.0, 40.0);
        let o = CornerOptions { max: 500, spacing: (size * 0.6).max(6.0), cell: size * 2.0, floor: 6e-7 };
        let mut s = Scratch::default();
        let marks: Vec<Mark> = corners(img, [lo[0], lo[1], hi[0], hi[1]], |p| inside(p).is_some(), &o)
            .into_iter()
            .filter_map(|c| {
                let uv = inside(c.p)?;
                Some(Mark { uv, of: AffineTemplate::new(img, c.p, R, &mut s)?, slope: sheet.slope(uv), at: c.p, seen: true, missed: 0 })
            })
            .collect();
        ensure!(marks.len() >= 8, "the surface has too little to follow: {} places in it can be told from others", marks.len());
        Ok(Tracker { last: first.clone(), first, at_first: sheet.clone(), was: sheet.clone(), now: sheet, marks, shut: Mask::empty(MAP as u32, MAP as u32), w, h })
    }
    pub fn marks(&self) -> usize {
        self.marks.len()
    }
    /// The mesh in the next picture.
    pub fn step(&mut self, cur: Arc<Pyramid>) -> Mesh {
        let (now, was, last, shut) = (&self.now, &self.was, self.last.clone(), &self.shut);
        let (w, h) = (self.w, self.h);
        let top = cur.levels.len() - 1;
        // how the surface goes on, if it goes on as it did
        let guess = |uv: P2| {
            let (a, b) = (now.at(uv), was.at(uv));
            [a[0] + (a[0] - b[0]) * 0.7, a[1] + (a[1] - b[1]) * 0.7]
        };
        let img = &cur.levels[0];
        let found: Vec<Option<(P2, f32, f32)>> = self
            .marks
            .par_iter()
            .map_init(
                || (Scratch::default(), vec![]),
                |(s, buf), m| {
                    let here = if m.seen { m.at } else { now.at(m.uv) };
                    // beside what covers it a mark has to look more like itself
                    let sure_from = if near_shut(shut, m.uv) { 0.85 } else { 0.75 };
                    let start = guess(m.uv);
                    let start = [start[0] + here[0] - now.at(m.uv)[0], start[1] + here[1] - now.at(m.uv)[1]];
                    if start[0] < 2.0 || start[1] < 2.0 || start[0] > w - 2.0 || start[1] > h - 2.0 {
                        return None;
                    }
                    let k = Klt { r: 7, top, bottom: 0, interp: crate::image::Interp::Linear };
                    let rough = if m.seen { k.track_checked(&last, &cur, here, start, 1.0, s, buf).map(|h| h.p) } else { None };
                    let a = change(m.slope, now.slope(m.uv))?;
                    // against the mark of the first picture: nothing drifts
                    let at = rough.unwrap_or(start);
                    let hit = m.of.align(img, at, a, 12, buf)?;
                    let far = (hit.p[0] - at[0]).hypot(hit.p[1] - at[1]);
                    (hit.ncc > sure_from && far < if rough.is_some() { 3.0 } else { 8.0 }).then_some((hit.p, hit.ncc, if rough.is_some() { 1.0 } else { 0.5 }))
                },
            )
            .collect();
        // the sheet through them; what does not fit counts less and less
        let mut sheet = Sheet(self.now.0.iter().zip(&self.was.0).map(|(a, b)| [a[0] + (a[0] - b[0]) * 0.7, a[1] + (a[1] - b[1]) * 0.7]).collect());
        let mut worth: Vec<f64> = found.iter().map(|f| f.map_or(0.0, |f| f.1 as f64 * f.2 as f64)).collect();
        let many = worth.iter().filter(|v| **v > 0.0).count();
        if many >= 6 {
            // (first as a whole, then bending)
            for (turn, stiff) in [200.0, 4.0, 0.15, 0.04, 0.04].into_iter().enumerate() {
                let seen: Vec<(P2, P2, f64)> = self.marks.iter().zip(&found).zip(&worth).filter_map(|((m, f), k)| Some((m.uv, f.as_ref()?.0, *k))).filter(|s| s.2 > 1e-4).collect();
                sheet = Sheet::through(&seen, &sheet, stiff);
                let tol = [12.0, 6.0, 3.0, 1.6, 1.2][turn];
                for ((m, f), k) in self.marks.iter().zip(&found).zip(&mut worth) {
                    if let Some((p, ncc, how)) = f {
                        let q = sheet.at(m.uv);
                        let r = (p[0] - q[0]).hypot(p[1] - q[1]) / tol;
                        *k = if r < 1.0 { (1.0 - r * r).powi(2) * (*ncc * *how) as f64 } else { 0.0 }
                    }
                }
            }
        }
        self.was = std::mem::replace(&mut self.now, sheet);
        let hidden = self.hidden(img);
        self.shut = hidden.clone();
        for ((m, f), k) in self.marks.iter_mut().zip(&found).zip(&worth) {
            match f.filter(|_| *k > 0.05) {
                Some((p, ..)) => (m.at, m.seen, m.missed) = (p, true, 0),
                None => (m.seen, m.missed) = (false, m.missed + 1),
            }
        }
        let mesh = self.mesh(Some((hidden, &worth)));
        self.last = cur;
        mesh
    }
    /// The picture is not there: the surface goes on as it did.
    pub fn missed(&mut self) -> Mesh {
        let on = Sheet(self.now.0.iter().zip(&self.was.0).map(|(a, b)| [a[0] + (a[0] - b[0]), a[1] + (a[1] - b[1])]).collect());
        self.was = std::mem::replace(&mut self.now, on);
        self.mesh(None)
    }
    pub fn start(&self) -> Mesh {
        self.mesh(None)
    }
    fn mesh(&self, seen: Option<(Mask, &[f64])>) -> Mesh {
        let uv = |i: usize| [(i % N) as f64 / CELLS as f64, (i / N) as f64 / CELLS as f64];
        let p: Vec<[f32; 2]> = (0..V).map(|i| { let q = self.now.at(uv(i)); [(q[0] / self.w) as f32, (q[1] / self.h) as f32] }).collect();
        // near what was seen it is sure
        let sure = (0..V)
            .map(|i| {
                let Some((_, worth)) = &seen else { return 1.0 };
                let u = uv(i);
                let near: f64 = self.marks.iter().zip(*worth).map(|(m, k)| k * (-((m.uv[0] - u[0]).powi(2) + (m.uv[1] - u[1]).powi(2)) / 0.012).exp()).sum();
                near.min(1.0).max(0.05) as f32
            })
            .collect();
        let hidden = match seen {
            Some((m, _)) => m,
            None => Mask::empty(MAP as u32, MAP as u32),
        };
        Mesh { p, sure, hidden }
    }
    /// Where the picture does not look as the surface did: as bright and as contrasty as its surroundings on it are now.
    fn hidden(&self, img: &Gray) -> Mask {
        let first = &self.first.levels[0];
        const K: usize = MAP * 3;
        let take = |g: &Gray, p: P2| -> f32 {
            let (x, y) = (p[0] - 0.5, p[1] - 0.5);
            let (i, j) = (x.floor(), y.floor());
            let (fx, fy) = ((x - i) as f32, (y - j) as f32);
            let v = |a: i64, b: i64| g.at(i as i64 + a, j as i64 + b);
            (v(0, 0) * (1.0 - fx) + v(1, 0) * fx) * (1.0 - fy) + (v(0, 1) * (1.0 - fx) + v(1, 1) * fx) * fy
        };
        let both: Vec<(f32, f32, bool)> = (0..K * K)
            .into_par_iter()
            .map(|i| {
                let uv = [((i % K) as f64 + 0.5) / K as f64, ((i / K) as f64 + 0.5) / K as f64];
                let q = self.now.at(uv);
                let inside = q[0] > 1.0 && q[1] > 1.0 && q[0] < self.w - 1.0 && q[1] < self.h - 1.0;
                (take(first, self.at_first.at(uv)), if inside { take(img, q) } else { 0.0 }, inside)
            })
            .collect();
        // light: means over a wide square of both
        let sums = |both: &[(f32, f32, bool)], f: &dyn Fn(&(f32, f32, bool)) -> f32| {
            let mut s = vec![0f64; (K + 1) * (K + 1)];
            for y in 0..K {
                let mut r = 0.0;
                for x in 0..K {
                    r += f(&both[y * K + x]) as f64;
                    s[(y + 1) * (K + 1) + x + 1] = s[y * (K + 1) + x + 1] + r
                }
            }
            s
        };
        let over = |s: &[f64], x: usize, y: usize, r: usize| -> f64 {
            let (x0, x1, y0, y1) = (x.saturating_sub(r), (x + r + 1).min(K), y.saturating_sub(r), (y + r + 1).min(K));
            s[y1 * (K + 1) + x1] - s[y0 * (K + 1) + x1] - s[y1 * (K + 1) + x0] + s[y0 * (K + 1) + x0]
        };
        let one = sums(&both, &|_| 1.0);
        // the light on it: how much brighter each place is than it was, a surface of the third degree over it, by everything that is like it at all
        let terms = |u: f64, v: f64| [1.0, u, v, u * u, u * v, v * v, u * u * u, u * u * v, u * v * v, v * v * v];
        let place = |i: usize| (((i % K) as f64 + 0.5) / K as f64 * 2.0 - 1.0, ((i / K) as f64 + 0.5) / K as f64 * 2.0 - 1.0);
        let mut gain = vec![1.0f32; K * K];
        // (what is least unlike first: the middle of what the picture over the first one is)
        let mut ratio: Vec<f32> = both.iter().filter(|x| x.2 && x.0 > 0.02).map(|x| x.1 / x.0).collect();
        ratio.sort_by(f32::total_cmp);
        if let Some(m) = ratio.get(ratio.len() / 2) {
            gain.fill(m.clamp(0.2, 5.0))
        }
        for turn in 0..8 {
            let mut a = vec![0f64; 100];
            let mut r = vec![[0f64; 2]; 10];
            let tol = [0.12, 0.1, 0.08, 0.06, 0.05, 0.04, 0.04, 0.04][turn];
            for (i, (x, y, inside)) in both.iter().enumerate().step_by(3) {
                if !inside {
                    continue;
                }
                let d = (gain[i] * x - y).abs() as f64 / tol;
                let k = if d < 1.0 { (1.0 - d * d).powi(2) } else { 0.0 };
                let (u, v) = place(i);
                let t = terms(u, v);
                for m in 0..10 {
                    for n in 0..10 {
                        a[m * 10 + n] += k * t[m] * t[n] * (x * x) as f64
                    }
                    r[m][0] += k * t[m] * (x * y) as f64
                }
            }
            // (nothing is told far from what is seen: nearly even there)
            (0..10).for_each(|m| a[m * 10 + m] += if m == 0 { 1e-3 } else { 2.0 });
            let c = solve(&mut a, r, 10);
            for (i, g) in gain.iter_mut().enumerate() {
                let (u, v) = place(i);
                *g = terms(u, v).iter().zip(&c).map(|(t, c)| t * c[0]).sum::<f64>().clamp(0.2, 5.0) as f32
            }
        }
        // and from place to place, by what is like it there
        for tol in [0.11f32, 0.08, 0.06, 0.05] {
            let (mut xx, mut xy) = (vec![0f64; (K + 1) * (K + 1)], vec![0f64; (K + 1) * (K + 1)]);
            for y in 0..K {
                let (mut a, mut b) = (0.0, 0.0);
                for x in 0..K {
                    let (p, q, inside) = both[y * K + x];
                    let d = (gain[y * K + x] * p - q).abs() / tol;
                    let k = if inside && d < 1.0 { (1.0 - d * d).powi(2) as f64 } else { 0.0 };
                    a += k * (p * p) as f64;
                    b += k * (p * q) as f64;
                    xx[(y + 1) * (K + 1) + x + 1] = xx[y * (K + 1) + x + 1] + a;
                    xy[(y + 1) * (K + 1) + x + 1] = xy[y * (K + 1) + x + 1] + b
                }
            }
            let over = |s: &[f64], x: usize, y: usize| -> f64 {
                let r = 11;
                let (x0, x1, y0, y1) = (x.saturating_sub(r), (x + r + 1).min(K), y.saturating_sub(r), (y + r + 1).min(K));
                s[y1 * (K + 1) + x1] - s[y0 * (K + 1) + x1] - s[y1 * (K + 1) + x0] + s[y0 * (K + 1) + x0]
            };
            for i in 0..K * K {
                let (a, b) = (over(&xx, i % K, i / K), over(&xy, i % K, i / K));
                // (few that are like it say little: the surface of the third degree stands)
                let much = 2.0;
                gain[i] = ((b + much * gain[i] as f64 * 0.16) / (a + much * 0.16)) as f32
            }
        }
        let both: Vec<(f32, f32, bool)> = both.iter().zip(&gain).map(|(x, g)| (g * x.0, x.1, x.2)).collect();
        let off = sums(&both, &|x| if x.2 { (x.0 - x.1).abs().min(0.3) } else { 0.3 });
        let here = sums(&both, &|x| if x.2 { x.1 } else { 0.0 });
        let there = sums(&both, &|x| if x.2 { x.0 } else { 0.0 });
        let v = (0..MAP * MAP)
            .map(|i| {
                let (x, y) = ((i % MAP) * 3 + 1, (i / MAP) * 3 + 1);
                let m = over(&off, x, y, 3) / over(&one, x, y, 3);
                // a fold darkens all of a place alike
                let light = ((over(&here, x, y, 18) - over(&there, x, y, 18)) / over(&one, x, y, 18)).abs();
                let t = ((m - 0.04 - 0.3 * light.min(0.08)) / 0.05).clamp(0.0, 1.0);
                (t * t * (3.0 - 2.0 * t) * 255.0).round() as u8
            })
            .collect();
        Mask { w: MAP as u32, h: MAP as u32, v }
    }
}
/// The place on the square of a point within four corners, by Newton's steps.
fn uv_of(q: [P2; 4], p: P2) -> Option<P2> {
    let mut uv = [0.5, 0.5];
    for _ in 0..20 {
        let at = onto(q, uv);
        let d = [p[0] - at[0], p[1] - at[1]];
        let e = 1e-5;
        let (a, b) = (onto(q, [uv[0] + e, uv[1]]), onto(q, [uv[0], uv[1] + e]));
        let j = [(a[0] - at[0]) / e, (b[0] - at[0]) / e, (a[1] - at[1]) / e, (b[1] - at[1]) / e];
        let det = j[0] * j[3] - j[1] * j[2];
        if det.abs() < 1e-9 {
            return None;
        }
        let s = mul([j[3] / det, -j[1] / det, -j[2] / det, j[0] / det], d);
        uv = [(uv[0] + s[0]).clamp(-1.0, 2.0), (uv[1] + s[1]).clamp(-1.0, 2.0)];
        if s[0].hypot(s[1]) < 1e-7 {
            break;
        }
    }
    let at = onto(q, uv);
    ((at[0] - p[0]).hypot(at[1] - p[1]) < 0.01).then_some(uv)
}
/// Follows the surface of an outline (`quad` in `frame`) through its frames, forwards and backwards.
pub fn track(src: &Arc<dyn VideoSource>, media: u64, stream: u32, o: &pn_model::Outline, ctl: &Ctl) -> Result<MaskTrack> {
    let end = src.frame_count() - 1;
    let quad = o.quad.context("a surface needs its four corners")?;
    let (first, last) = (o.first.max(0), o.last.min(end));
    ensure!((first..=last).contains(&o.frame), "the frame of the corners is not among those that are followed");
    let want = Want::luma(SIZE, 5);
    let start = grab(src, o.frame, &want)?.luma.context("no picture")?;
    let total = (last - first).max(1) as f64;
    let mut all: Vec<(i64, Mask)> = vec![];
    let mut done = 0.0;
    for (to, dir) in [(last, 1i64), (first, -1)] {
        let mut t = Tracker::new(start.clone(), quad)?;
        if dir == 1 {
            all.push((o.frame, t.start().pack()))
        }
        if to == o.frame {
            continue;
        }
        let base = done;
        let progress = |p: f64| (ctl.progress)((base + p * (to - o.frame).abs() as f64) / total);
        read_all(src, Order::new(o.frame + dir, to), &want, &Ctl { progress: &progress, cancelled: ctl.cancelled }, |f| {
            let m = if f.concealed { t.missed() } else { t.step(f.luma.context("no picture")?) };
            all.push((f.index, m.pack()));
            Ok(true)
        })?;
        done += (to - o.frame).abs() as f64
    }
    all.sort_by_key(|a| a.0);
    all.dedup_by_key(|a| a.0);
    let mut t = MaskTrack::new(media, stream, Subject::Surface, 1, first, V as u32, points::ROWS + MAP as u32);
    let mut k = 0;
    for i in first..=last {
        while k + 1 < all.len() && all[k + 1].0 <= i {
            k += 1
        }
        t.push(&all[k].1)
    }
    Ok(t)
}
