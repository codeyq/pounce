//! Where the things of one photograph are in another one: photographs of one scene, exposed differently, from another direction, with another focus.
//!
//! What is compared is light in stops, so that an exposure is an offset. Points are found by what their surroundings look like (Brown, Szeliski, Winder: Multi-image
//! matching using multi-scale oriented patches, 2005; upright here: photographs of one scene are held alike), made exact by `klt`, and one motion explains them.
use crate::fit::{self, Dof, FitOptions, Pair};
use crate::geom::*;
use crate::image::*;
use crate::klt::{Align, Template};
use pn_color::Mat3;
use pn_media::Light;
use rayon::prelude::*;

/// Longest side of the pictures in which points are looked for.
const WORK: usize = 1800;
/// Points of a picture that are compared.
const POINTS: usize = 1800;
/// Rows and columns of what is compared of their surroundings, and pixels of a working picture between two of them.
const SIDE: usize = 8;
const STEP: f64 = 5.0;

/// What two photographs both see of light: what is darker than `low` is lost in the noise of one, what is brighter than `top` one could not hold.
#[derive(Copy, Clone, Debug)]
pub struct Both {
    pub low: f32,
    pub top: f32,
}
impl Both {
    pub const ALL: Both = Both { low: 0.004, top: 32.0 };
}
/// Light in stops, `gain` times as bright.
pub fn grey(l: &Light, gain: f32, both: Both) -> Gray {
    let (from, k) = (stops(both.low), 65535.0 / 13.0);
    let mut px = vec![0u16; l.w * l.h];
    // a table of every half float is a 64th of the logarithms
    let table: Vec<f32> = (0..1u32 << 16).map(|i| { let v = half::f16::from_bits(i as u16).to_f32(); if v.is_finite() { v.max(0.0) } else { 0.0 } }).collect();
    px.par_chunks_mut(l.w).zip(l.px.par_chunks(l.w)).for_each(|(o, p)| {
        for (o, p) in o.iter_mut().zip(p) {
            let y = 0.25 * table[p[0].to_bits() as usize] + 0.6 * table[p[1].to_bits() as usize] + 0.15 * table[p[2].to_bits() as usize];
            *o = ((stops((y * gain).min(both.top) + both.low) - from) * k).clamp(0.0, 65535.0) as u16;
        }
    });
    Gray { w: l.w, h: l.h, px }
}
/// log2 to a few thousandths, of what is larger than nothing.
#[inline]
fn stops(v: f32) -> f32 {
    let b = v.to_bits();
    let e = ((b >> 23) & 255) as f32 - 127.0;
    let m = f32::from_bits((b & 0x7f_ffff) | 0x3f80_0000);
    e + ((-0.344_845 * m + 2.024_658) * m - 1.674_873) + 0.005_06 * (m - 1.0) * (2.0 - m)
}
pub fn pyramid(l: &Light, gain: f32, both: Both) -> Pyramid {
    let g = grey(l, gain, both);
    let n = (g.w.max(g.h) / 24).max(1).ilog2() as usize + 1;
    Pyramid::build(g, n.min(9))
}
type Surroundings = [f32; SIDE * SIDE];
struct Seen {
    p: P2,
    s: Surroundings,
}
fn bilinear(g: &Gray, p: P2) -> f32 {
    let (x, y) = (p[0] - 0.5, p[1] - 0.5);
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = ((x - i) as f32, (y - j) as f32);
    let (i, j) = (i as i64, j as i64);
    (g.at(i, j) * (1.0 - u) + g.at(i + 1, j) * u) * (1.0 - v) + (g.at(i, j + 1) * (1.0 - u) + g.at(i + 1, j + 1) * u) * v
}
/// The level that is looked at, and the points of it.
fn seen(p: &Pyramid, k: usize) -> Vec<Seen> {
    let g = &p.levels[k];
    let soft = &p.levels[(k + 2).min(p.levels.len() - 1)];
    let by = soft.w as f64 / g.w as f64;
    let o = CornerOptions { max: POINTS, spacing: 9.0, cell: (g.w.max(g.h) as f64 / 14.0).max(48.0), floor: 4e-6 };
    corners(g, [0.0, 0.0, g.w as f64, g.h as f64], |_| true, &o)
        .into_par_iter()
        .filter_map(|c| {
            let mut s: Surroundings = std::array::from_fn(|i| {
                let d = |i: usize| (i as f64 - (SIDE as f64 - 1.0) * 0.5) * STEP;
                bilinear(soft, [(c.p[0] + d(i % SIDE)) * by, (c.p[1] + d(i / SIDE)) * by])
            });
            let mean = s.iter().sum::<f32>() / s.len() as f32;
            s.iter_mut().for_each(|v| *v -= mean);
            let len = s.iter().map(|v| v * v).sum::<f32>().sqrt();
            s.iter_mut().for_each(|v| *v /= len.max(1e-9));
            (len > 0.02).then_some(Seen { p: c.p, s })
        })
        .collect()
}
/// How one photograph lies in another one.
#[derive(Clone, Debug)]
pub struct Place {
    /// Pixels of the first one to pixels of the other.
    pub m: Mat3,
    /// Points that say so, of the pairs that were found.
    pub points: usize,
    pub pairs: usize,
    /// How far they are off, in pixels.
    pub rms: f64,
    /// Those points: in the first, in the other.
    pub at: Vec<[P2; 2]>,
}
/// What has been looked at of a photograph, so that it is compared with many.
pub struct Looked<'a> {
    p: &'a Pyramid,
    k: usize,
    seen: Vec<Seen>,
}
impl Looked<'_> {
    pub fn new(p: &Pyramid) -> Looked<'_> {
        let k = (0..p.levels.len()).find(|k| p.levels[*k].w.max(p.levels[*k].h) <= WORK).unwrap_or(p.levels.len() - 1);
        Looked { p, k, seen: seen(p, k) }
    }
}
fn options(w: f64, h: f64, dof: Dof, threshold: f64, rounds: usize) -> FitOptions {
    FitOptions { dof, center: [w * 0.5, h * 0.5], radius: 0.5 * w.min(h), threshold, rounds }
}
/// None: there is nothing that shows that they are of one scene. `near`: they were taken with one hand: without it, the other may lie anywhere.
pub fn place(a: &Looked, b: &Looked, dof: Dof) -> Option<Place> {
    let found: Vec<Pair> = a
        .seen
        .par_iter()
        .filter_map(|s| {
            let (mut first, mut second, mut at) = (f32::MIN, f32::MIN, [0.0; 2]);
            for o in &b.seen {
                let d: f32 = s.s.iter().zip(&o.s).map(|(x, y)| x * y).sum();
                if d > first {
                    // (the neighbour of a point looks like it and is no other one)
                    if dist(at, o.p) > 2.0 * STEP {
                        second = first
                    }
                    (first, at) = (d, o.p)
                } else if d > second && dist(at, o.p) > 2.0 * STEP {
                    second = d
                }
            }
            // distances are 2 - 2 d
            (first > 0.6 && (1.0 - first) < 0.64 * (1.0 - second)).then(|| Pair::new(s.p, at))
        })
        .collect();
    if found.len() < 10 {
        return None;
    }
    let g = &a.p.levels[a.k];
    let f = fit::fit(&found, &options(g.w as f64, g.h as f64, dof, 4.0, 3000), None)?;
    // (Brown, Lowe: Automatic panoramic image stitching, 2007, 3.2)
    if (f.inliers as f64) < 8.0 + 0.2 * found.len() as f64 {
        return None;
    }
    let (sa, sb) = (a.p.w() as f64 / g.w as f64, b.p.w() as f64 / b.p.levels[b.k].w as f64);
    let m = scaling(sb, sb).mul(&f.matrix).mul(&scaling(1.0 / sa, 1.0 / sa));
    let mut p = Place { m: normalized(&m), points: f.inliers, pairs: found.len(), rms: f.rms * sa, at: found.iter().zip(&f.inlier).filter(|x| *x.1).map(|(q, _)| [[q.a[0] * sa, q.a[1] * sa], [q.b[0] * sb, q.b[1] * sb]]).collect() };
    // (the first steps are of small pictures, which have little noise)
    for k in (0..=(a.k + 2).min(a.p.levels.len() - 1).min(b.p.levels.len() - 1)).rev() {
        exact(a.p, b.p, k, dof, &mut p)
    }
    Some(p)
}
/// The same to a fraction of a pixel of a level of both.
fn exact(a: &Pyramid, b: &Pyramid, k: usize, dof: Dof, p: &mut Place) {
    let (ga, gb) = (&a.levels[k], &b.levels[k]);
    let (sa, sb) = (a.w() as f64 / ga.w as f64, b.w() as f64 / gb.w as f64);
    let m = scaling(1.0 / sb, 1.0 / sb).mul(&p.m).mul(&scaling(sa, sa));
    let inside = |q: P2| q[0] > 8.0 && q[1] > 8.0 && q[0] < gb.w as f64 - 8.0 && q[1] < gb.h as f64 - 8.0;
    let o = CornerOptions { max: 900, spacing: 14.0, cell: (ga.w.max(ga.h) as f64 / 14.0).max(48.0), floor: 4e-6 };
    let c = corners(ga, [0.0, 0.0, ga.w as f64, ga.h as f64], |q| inside(apply(&m, q)), &o);
    let pairs: Vec<Pair> = c
        .into_par_iter()
        .filter_map(|c| {
            let to = apply(&m, c.p);
            let j = jacobian(&m, c.p);
            let d = j[0] * j[3] - j[1] * j[2];
            let back = [j[3] / d, -j[1] / d, -j[2] / d, j[0] / d];
            let t = Template::warped(ga, c.p, back, 9)?;
            let h = t.align(gb, to, &Align { interp: Interp::Fine, steps: 20, eps: 0.01, reach: 5.0 }, &mut Scratch::default(), &mut vec![])?;
            (h.converged && h.ncc > 0.6).then(|| Pair { a: c.p, b: h.p, w: h.ncc as f64 })
        })
        .collect();
    if pairs.len() < 16 {
        return;
    }
    let Some(f) = fit::fit(&pairs, &options(ga.w as f64, ga.h as f64, dof, 2.5, 400), Some(&m)) else { return };
    if f.inliers * 3 < pairs.len() || f.inliers < 16 {
        return;
    }
    p.m = normalized(&scaling(sb, sb).mul(&f.matrix).mul(&scaling(1.0 / sa, 1.0 / sa)));
    (p.points, p.pairs, p.rms) = (f.inliers, pairs.len(), f.rms * sa);
    p.at = pairs.iter().zip(&f.inlier).filter(|x| *x.1).map(|(q, _)| [[q.a[0] * sa, q.a[1] * sa], [q.b[0] * sb, q.b[1] * sb]]).collect();
}

/// What one motion does not explain: near things seen from another place, rows that a sensor read later.
#[derive(Clone, Debug)]
pub struct Field {
    cols: usize,
    rows: usize,
    step: f64,
    d: Vec<[f32; 2]>,
}
impl Field {
    pub fn at(&self, p: P2) -> P2 {
        let (x, y) = ((p[0] / self.step).clamp(0.0, (self.cols - 1) as f64), (p[1] / self.step).clamp(0.0, (self.rows - 1) as f64));
        let (i, j) = ((x as usize).min(self.cols - 2), (y as usize).min(self.rows - 2));
        let (u, v) = (x - i as f64, y - j as f64);
        let q = |i: usize, j: usize| self.d[j * self.cols + i].map(f64::from);
        let (a, b, c, d) = (q(i, j), q(i + 1, j), q(i, j + 1), q(i + 1, j + 1));
        [0, 1].map(|k| (a[k] * (1.0 - u) + b[k] * u) * (1.0 - v) + (c[k] * (1.0 - u) + d[k] * u) * v)
    }
    pub fn most(&self) -> f32 {
        self.d.iter().fold(0.0, |m, d| m.max(d[0].hypot(d[1])))
    }
    /// What is left over, all over the picture.
    pub fn find(a: &Pyramid, b: &Pyramid, m: &Mat3) -> Field {
        let step = (a.w().max(a.h()) as f64 / 64.0).max(24.0);
        let (cols, rows) = ((a.w() as f64 / step).ceil() as usize + 1, (a.h() as f64 / step).ceil() as usize + 1);
        let k = (a.w().max(a.h()) > 3000) as usize;
        let k = k.min(a.levels.len() - 1).min(b.levels.len() - 1);
        let (ga, gb) = (&a.levels[k], &b.levels[k]);
        let (sa, sb) = (a.w() as f64 / ga.w as f64, b.w() as f64 / gb.w as f64);
        let m = scaling(1.0 / sb, 1.0 / sb).mul(m).mul(&scaling(sa, sa));
        let r = ((step / sa * 0.4) as usize).clamp(7, 20);
        let found: Vec<Option<[f32; 2]>> = (0..cols * rows)
            .into_par_iter()
            .map(|i| {
                let c = [((i % cols) as f64 * step / sa).min(ga.w as f64), ((i / cols) as f64 * step / sa).min(ga.h as f64)];
                let to = apply(&m, c);
                if coverage(ga, c, r as f64) < 0.7 || coverage(gb, to, r as f64) < 0.7 {
                    return None;
                }
                let j = jacobian(&m, c);
                let d = j[0] * j[3] - j[1] * j[2];
                let t = Template::warped(ga, c, [j[3] / d, -j[1] / d, -j[2] / d, j[0] / d], r)?;
                let h = t.align(gb, to, &Align { interp: Interp::Fine, steps: 16, eps: 0.02, reach: 8.0 }, &mut Scratch::default(), &mut vec![])?;
                (h.converged && h.ncc > 0.85).then(|| [((h.p[0] - to[0]) * sb) as f32, ((h.p[1] - to[1]) * sb) as f32])
            })
            .collect();
        // what its neighbours do not say is a thing that moved by itself
        let around = |v: &[Option<[f32; 2]>], i: usize, r: i64| -> Vec<[f32; 2]> {
            let (x, y) = ((i % cols) as i64, (i / cols) as i64);
            (y - r..=y + r).flat_map(|y| (x - r..=x + r).map(move |x| (x, y))).filter(|(x, y)| *x >= 0 && *y >= 0 && *x < cols as i64 && *y < rows as i64).filter_map(|(x, y)| v[y as usize * cols + x as usize]).collect()
        };
        let middle = |mut v: Vec<[f32; 2]>| -> [f32; 2] {
            let n = v.len() / 2;
            [0, 1].map(|k| v.select_nth_unstable_by(n, |a, b| a[k].total_cmp(&b[k])).1[k])
        };
        let kept: Vec<Option<[f32; 2]>> = (0..found.len()).map(|i| { let v = around(&found, i, 1); (v.len() >= 3).then(|| middle(v)) }).collect();
        let d = (0..found.len())
            .map(|i| {
                // (where nothing can be followed, as around it; far from everything, as the one motion says)
                let v = [0, 1, 2, 4].iter().map(|r| around(&kept, i, *r)).find(|v| !v.is_empty());
                v.map_or([0.0; 2], |v| [0, 1].map(|k| v.iter().map(|d| d[k]).sum::<f32>() / v.len() as f32))
            })
            .collect();
        Field { cols, rows, step, d }
    }
}

/// A photograph as it lies on another one of `w` x `h`: sharp (Catmull, Rom 1974). Where it does not reach, nothing is a number.
pub fn laid(l: &Light, m: &Mat3, f: Option<&Field>, w: usize, h: usize) -> Vec<[half::f16; 3]> {
    use half::f16;
    let mut out = vec![[f16::NAN; 3]; w * h];
    // every eighth place is calculated, what is between lies between
    const N: usize = 8;
    out.par_chunks_mut(w * N).enumerate().for_each(|(band, rows)| {
        let y0 = band * N;
        let place = |x: usize, y: usize| {
            let p = [x as f64 + 0.5, y as f64 + 0.5];
            let q = apply(m, p);
            let d = f.map_or([0.0; 2], |f| f.at(p));
            [(q[0] + d[0]) as f32, (q[1] + d[1]) as f32]
        };
        let line = |y: usize| (0..=w.div_ceil(N)).map(|i| place(i * N, y)).collect::<Vec<_>>();
        let (top, low) = (line(y0), line(y0 + N));
        for (j, row) in rows.chunks_mut(w).enumerate() {
            let v = j as f32 / N as f32;
            let side: Vec<[f32; 2]> = top.iter().zip(&low).map(|(a, b)| [0, 1].map(|k| a[k] + (b[k] - a[k]) * v)).collect();
            for (x, o) in row.iter_mut().enumerate() {
                let (a, b) = (side[x / N], side[x / N + 1]);
                let u = (x % N) as f32 / N as f32;
                if let Some(c) = sharp(l, a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u) {
                    *o = c.map(f16::from_f32)
                }
            }
        }
    });
    out
}
/// A photograph at a place between its pixels.
pub fn near(l: &Light, x: f32, y: f32) -> Option<[f32; 3]> {
    sharp(l, x, y)
}
#[inline]
fn sharp(l: &Light, x: f32, y: f32) -> Option<[f32; 3]> {
    let (x, y) = (x - 0.5, y - 0.5);
    // (half a pixel beyond the border is still its last one)
    if !(x > -0.51 && y > -0.51 && x < l.w as f32 - 0.49 && y < l.h as f32 - 0.49) {
        return None;
    }
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (x - i, y - j);
    let (i, j) = (i as i64, j as i64);
    let k = |t: f32| [((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t];
    let (a, b) = (k(u), k(v));
    let (mut s, mut lo, mut hi) = ([0f32; 3], [f32::MAX; 3], [0f32; 3]);
    for n in 0..4 {
        let row = (j + n as i64 - 1).clamp(0, l.h as i64 - 1) as usize * l.w;
        let mut r = [0f32; 3];
        for m in 0..4 {
            let p = l.px[row + (i + m as i64 - 1).clamp(0, l.w as i64 - 1) as usize];
            for c in 0..3 {
                let q = p[c].to_f32();
                r[c] += q * a[m];
                if (n == 1 || n == 2) && (m == 1 || m == 2) {
                    (lo[c], hi[c]) = (lo[c].min(q), hi[c].max(q))
                }
            }
        }
        (0..3).for_each(|c| s[c] += r[c] * b[n]);
    }
    // a lamp has no rings, and what is beside a window is not black
    Some(std::array::from_fn(|c| s[c].clamp((lo[c] - (hi[c] - lo[c]) * 0.25).max(lo[c] * 0.75), hi[c] + (hi[c] - lo[c]) * 0.25)))
}
