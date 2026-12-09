//! Points of faces, calm over time (fx-face-retouch): what the system finds in every picture, each face followed, its points at the same places of every outline,
//! and steadied: how the face lies (place, size, turn) and what its features do each over its own time, forwards and backwards, so that nothing lags.
use crate::apple::{self, Face, Landmarks};
use crate::frames::{Ctl, Order, Picture, View, Want, read_all};
use crate::geom::Box2;
use crate::image::{CornerOptions, Interp, Pyramid, Scratch, corners};
use crate::klt::Klt;
use crate::mask::{Mask, MaskTrack, Subject};
use crate::points;
use pn_base::*;
use pn_media::VideoSource;
use rayon::prelude::*;
use std::sync::Arc;

/// Faces that are kept of a frame.
pub const FACES: usize = 4;
/// Where the points of a face are in its list: first, how many, closed.
pub struct Part(pub usize, pub usize, pub bool);
pub const LEFT_EYE: Part = Part(0, 8, true);
pub const RIGHT_EYE: Part = Part(8, 8, true);
pub const LEFT_BROW: Part = Part(16, 5, false);
pub const RIGHT_BROW: Part = Part(21, 5, false);
pub const NOSE: Part = Part(26, 6, false);
pub const LIPS: Part = Part(32, 12, true);
pub const MOUTH: Part = Part(44, 8, true);
pub const CONTOUR: Part = Part(52, 15, false);
pub const LEFT_PUPIL: Part = Part(67, 1, false);
pub const RIGHT_PUPIL: Part = Part(68, 1, false);
pub const POINTS: usize = 69;
/// Longest side of the pictures that are looked at.
const SIDE: u32 = 1280;
/// Frames on each side that steady a face; those of a piece's ends look as far into the pieces beside it.
const REACH: i64 = 18;
/// A face that is not seen for longer than this is another one.
const GAP: i64 = 6;

/// A face in one frame, 0..1 of the picture: how much it counts (it comes and goes softly), its points.
#[derive(Clone, Debug, PartialEq)]
pub struct Points {
    pub counts: f32,
    pub p: Vec<[f32; 2]>,
}
impl Points {
    pub fn part(&self, p: &Part) -> &[[f32; 2]] {
        &self.p[p.0..p.0 + p.1]
    }
}
/// The faces of a frame, by their place in the list: 1 is the same face as long as it is seen.
pub fn of(m: &Mask) -> Vec<Option<Points>> {
    if m.w as usize != FACES * POINTS || m.h != points::ROWS {
        return vec![];
    }
    (0..FACES)
        .map(|f| {
            let (p, c): (Vec<_>, Vec<_>) = (0..POINTS).map(|i| points::get(m, f * POINTS + i)).unzip();
            (c[0] > 0.0).then_some(Points { counts: c[0], p })
        })
        .collect()
}
/// `n` places along a line of points, at even distances; a closed one begins at its point that is farthest along `from`.
fn along(v: &[[f32; 2]], n: usize, closed: bool, aspect: f32, from: [f32; 2]) -> Vec<[f32; 2]> {
    if v.is_empty() {
        return vec![[0.0; 2]; n];
    }
    let mut v = v.to_vec();
    if closed && v.len() > 2 {
        let k = (0..v.len()).max_by(|a, b| (v[*a][0] * from[0] * aspect + v[*a][1] * from[1]).total_cmp(&(v[*b][0] * from[0] * aspect + v[*b][1] * from[1]))).unwrap_or(0);
        v.rotate_left(k);
        // always the same way round
        let area: f32 = (0..v.len()).map(|i| { let (a, b) = (v[i], v[(i + 1) % v.len()]); a[0] * b[1] - b[0] * a[1] }).sum();
        if area < 0.0 {
            v[1..].reverse()
        }
        v.push(v[0])
    }
    if v.len() == 1 {
        return vec![v[0]; n];
    }
    let d: Vec<f32> = v.windows(2).map(|w| ((w[1][0] - w[0][0]) * aspect).hypot(w[1][1] - w[0][1])).collect();
    let total: f32 = d.iter().sum();
    let parts = if closed { n } else { n - 1 };
    (0..n)
        .map(|i| {
            let mut at = total * i as f32 / parts as f32;
            for (k, l) in d.iter().enumerate() {
                if at <= *l || k + 1 == d.len() {
                    let t = if *l > 0.0 { (at / l).clamp(0.0, 1.0) } else { 0.0 };
                    return [v[k][0] + (v[k + 1][0] - v[k][0]) * t, v[k][1] + (v[k + 1][1] - v[k][1]) * t];
                }
                at -= l
            }
            v[v.len() - 1]
        })
        .collect()
}
/// The points of a face in their order. None: it has none.
pub fn arranged(l: &Landmarks, aspect: f32) -> Option<Vec<[f32; 2]>> {
    if l.left_eye.len() < 3 || l.right_eye.len() < 3 || l.outer_lips.len() < 4 || l.contour.len() < 3 {
        return None;
    }
    let mid = |v: &[[f32; 2]]| [v.iter().map(|p| p[0]).sum::<f32>() / v.len().max(1) as f32, v.iter().map(|p| p[1]).sum::<f32>() / v.len().max(1) as f32];
    // left is what is left in the picture
    let (mut le, mut re, mut lb, mut rb, mut lp, mut rp) = (&l.left_eye, &l.right_eye, &l.left_brow, &l.right_brow, l.left_pupil, l.right_pupil);
    if mid(le)[0] > mid(re)[0] {
        std::mem::swap(&mut le, &mut re);
        std::mem::swap(&mut lb, &mut rb);
        std::mem::swap(&mut lp, &mut rp)
    }
    let (a, b) = (mid(le), mid(re));
    let (dx, dy) = ((b[0] - a[0]) * aspect, b[1] - a[1]);
    let e = dx.hypot(dy).max(1e-6);
    let left = [-dx / e, -dy / e];
    let mut o = vec![];
    for (v, p) in [(le, LEFT_EYE), (re, RIGHT_EYE)] {
        o.extend(along(v, p.1, true, aspect, left))
    }
    // open lines from left to right
    let open = |v: &[[f32; 2]], n: usize| {
        let mut v = v.to_vec();
        let s = |p: [f32; 2]| p[0] * aspect * left[0] + p[1] * left[1];
        if v.len() > 1 && s(v[0]) < s(v[v.len() - 1]) {
            v.reverse()
        }
        along(&v, n, false, aspect, left)
    };
    for (v, p) in [(lb, LEFT_BROW), (rb, RIGHT_BROW)] {
        o.extend(if v.is_empty() { vec![mid(le); p.1] } else { open(v, p.1) })
    }
    o.extend(if l.nose.is_empty() { vec![mid(&l.outer_lips); NOSE.1] } else { open(&l.nose, NOSE.1) });
    o.extend(along(&l.outer_lips, LIPS.1, true, aspect, left));
    o.extend(if l.inner_lips.len() < 3 { vec![mid(&l.outer_lips); MOUTH.1] } else { along(&l.inner_lips, MOUTH.1, true, aspect, left) });
    o.extend(open(&l.contour, CONTOUR.1));
    o.push(lp.unwrap_or(a));
    o.push(rp.unwrap_or(b));
    debug_assert_eq!(o.len(), POINTS);
    Some(o)
}
/// A turn, a scale and a way, of places in heights of the picture: x' = a x - b y + c, y' = b x + a y + d.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Turn([f64; 4]);
impl Turn {
    const NONE: Turn = Turn([1.0, 0.0, 0.0, 0.0]);
    fn of(&self, p: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d] = self.0;
        [a * p[0] - b * p[1] + c, b * p[0] + a * p[1] + d]
    }
    /// The other way round.
    fn back(&self) -> Turn {
        let [a, b, c, d] = self.0;
        let n = (a * a + b * b).max(1e-12);
        let (u, v) = (a / n, -b / n);
        Turn([u, v, -(u * c - v * d), -(v * c + u * d)])
    }
    /// The one that takes the first places to the second, what does not fit counts less and less.
    fn fit(pairs: &[([f64; 2], [f64; 2])], tol: f64) -> Option<Turn> {
        if pairs.len() < 3 {
            return None;
        }
        let mut w = vec![1.0; pairs.len()];
        let mut t = Turn::NONE;
        for turn in 0..8 {
            let n: f64 = w.iter().sum::<f64>().max(1e-9);
            let m = |f: &dyn Fn(usize) -> f64| (0..pairs.len()).map(|i| w[i] * f(i)).sum::<f64>() / n;
            let (px, py, qx, qy) = (m(&|i| pairs[i].0[0]), m(&|i| pairs[i].0[1]), m(&|i| pairs[i].1[0]), m(&|i| pairs[i].1[1]));
            let (mut s, mut u, mut v) = (0.0, 0.0, 0.0);
            for (i, (p, q)) in pairs.iter().enumerate() {
                let (x, y, z, k) = (p[0] - px, p[1] - py, q[0] - qx, q[1] - qy);
                s += w[i] * (x * x + y * y);
                u += w[i] * (x * z + y * k);
                v += w[i] * (x * k - y * z)
            }
            if s < 1e-12 {
                return None;
            }
            let (a, b) = (u / s, v / s);
            t = Turn([a, b, qx - a * px + b * py, qy - b * px - a * py]);
            let off: Vec<f64> = pairs.iter().map(|(p, q)| { let r = t.of(*p); (r[0] - q[0]).hypot(r[1] - q[1]) }).collect();
            let mut o = off.clone();
            o.sort_by(f64::total_cmp);
            let wide = (o[o.len() / 2] * 3.0).max(tol * (1.0 + (6 - turn.min(6)) as f64));
            w = off.iter().map(|d| { let r = d / wide; if r < 1.0 { (1.0 - r * r).powi(2) } else { 0.0 } }).collect()
        }
        Some(t)
    }
}
/// How a face lies: its middle and half of the distance of its eyes as a vector, heights of the picture.
fn lies(p: &[[f32; 2]], aspect: f64) -> ([f64; 2], [f64; 2]) {
    let mid = |q: &Part| {
        let v = &p[q.0..q.0 + q.1];
        [v.iter().map(|x| x[0] as f64).sum::<f64>() / v.len() as f64 * aspect, v.iter().map(|x| x[1] as f64).sum::<f64>() / v.len() as f64]
    };
    let (a, b, m) = (mid(&LEFT_EYE), mid(&RIGHT_EYE), mid(&LIPS));
    ([(a[0] + b[0] + m[0]) / 3.0, (a[1] + b[1] + m[1]) / 3.0], [(b[0] - a[0]) / 2.0, (b[1] - a[1]) / 2.0])
}
/// How what is seen of a face moved from one picture to another: its skin and features, by many small places.
fn moved(from: &Arc<Pyramid>, to: &Arc<Pyramid>, p: &[[f32; 2]], q: &[[f32; 2]]) -> Option<Turn> {
    let (w, h) = (from.w() as f64, from.h() as f64);
    let aspect = w / h;
    let pairs: Vec<([f64; 2], [f64; 2])> = p.iter().zip(q).map(|(a, b)| ([a[0] as f64 * aspect, a[1] as f64], [b[0] as f64 * aspect, b[1] as f64])).collect();
    // (the points of the face say where it went nearly)
    let near = Turn::fit(&pairs, 0.004)?;
    let x = |f: fn(f32, f32) -> f32, k: usize, s: f32| p.iter().map(|v| v[k]).fold(s, f);
    let (x0, x1, y0, y1) = (x(f32::min, 0, 9.0), x(f32::max, 0, -9.0), x(f32::min, 1, 9.0), x(f32::max, 1, -9.0));
    let up = (y1 - y0) * 0.25;
    let area = [x0 as f64 * w, (y0 - up) as f64 * h, x1 as f64 * w, y1 as f64 * h];
    let size = ((area[2] - area[0]) * (area[3] - area[1])).max(1.0).sqrt();
    let o = CornerOptions { max: 90, spacing: (size / 26.0).max(4.0), cell: (size / 6.0).max(12.0), floor: 4e-8 };
    let c = corners(&from.levels[0], area, |_| true, &o);
    let k = Klt { r: 7, top: 3, bottom: 0, interp: Interp::Linear };
    let seen: Vec<([f64; 2], [f64; 2])> = c
        .par_iter()
        .map_init(
            || (Scratch::default(), vec![]),
            |(s, buf), c| {
                let a = [c.p[0] / h, c.p[1] / h];
                let g = near.of(a);
                k.track_checked(from, to, c.p, [g[0] * h, g[1] * h], 0.5, s, buf).filter(|x| x.ncc > 0.6).map(|x| (a, [x.p[0] / h, x.p[1] / h]))
            },
        )
        .flatten()
        .collect();
    if seen.len() < 8 { Some(near) } else { Turn::fit(&seen, 0.3 / h).or(Some(near)) }
}
/// A value over time, steadied: a straight line (or a parabola) through what is around every moment, what is near counts more, what is far off counts less.
fn steadied(v: &[(f64, f64)], at: f64, sigma: f64, degree: usize) -> f64 {
    let mut w: Vec<f64> = v.iter().map(|x| (-((x.0 - at) / sigma).powi(2) * 0.5).exp()).collect();
    let mut out = 0.0;
    for _ in 0..3 {
        // least squares in (t - at)
        let n = degree + 1;
        let mut a = [[0f64; 4]; 3];
        for (x, k) in v.iter().zip(&w) {
            let t = x.0 - at;
            let p = [1.0, t, t * t];
            for i in 0..n {
                for j in 0..n {
                    a[i][j] += k * p[i] * p[j]
                }
                a[i][3] += k * p[i] * x.1
            }
        }
        for (i, r) in a.iter_mut().enumerate().take(n) {
            r[i] += 1e-9
        }
        for i in 0..n {
            let d = a[i][i];
            (0..4).for_each(|j| a[i][j] /= d);
            for k in 0..n {
                if k != i {
                    let f = a[k][i];
                    (0..4).for_each(|j| a[k][j] -= f * a[i][j])
                }
            }
        }
        out = a[0][3];
        // what is off by more than the rest is not believed
        let fit = |t: f64| (0..n).map(|i| a[i][3] * t.powi(i as i32)).sum::<f64>();
        let off: Vec<f64> = v.iter().map(|x| (x.1 - fit(x.0 - at)).abs()).collect();
        let mut s = off.clone();
        s.sort_by(f64::total_cmp);
        let tol = (s[s.len() / 2] * 4.0).max(1e-5);
        for ((k, x), o) in w.iter_mut().zip(v).zip(&off) {
            let r = (o / tol).min(1.0);
            *k = (-((x.0 - at) / sigma).powi(2) * 0.5).exp() * (1.0 - r * r).powi(2)
        }
    }
    out
}
struct Seen {
    frame: i64,
    p: Vec<[f32; 2]>,
    /// From the one before to this one.
    step: Turn,
}
/// One face over time.
struct Follow {
    v: Vec<Seen>,
    last: Arc<Pyramid>,
}
/// The faces of pictures that come one after the other.
#[derive(Default)]
struct Faces {
    v: Vec<Follow>,
    all: Vec<i64>,
    aspect: f64,
}
impl Faces {
    fn add(&mut self, frame: i64, p: &Picture) -> Result<()> {
        // (a frame that stands for several is one)
        if self.all.last() == Some(&frame) {
            return Ok(());
        }
        self.all.push(frame);
        self.aspect = p.w as f64 / p.h.max(1) as f64;
        let aspect = self.aspect;
        let list = look(p)?;
        let luma = Arc::new(Pyramid::build(p.luma(), 4));
        let mut free: Vec<usize> = (0..self.v.len()).filter(|i| self.v[*i].v.last().is_some_and(|s| frame - s.frame <= GAP && s.frame < frame)).collect();
        let mut pairs = vec![];
        for (j, p) in list.iter().enumerate() {
            let l = lies(p, aspect);
            for i in &free {
                let s = lies(&self.v[*i].v[self.v[*i].v.len() - 1].p, aspect);
                let d = (l.0[0] - s.0[0]).hypot(l.0[1] - s.0[1]) / s.1[0].hypot(s.1[1]).max(1e-6);
                let k = l.1[0].hypot(l.1[1]) / s.1[0].hypot(s.1[1]).max(1e-6);
                if d < 4.0 && (0.4..2.5).contains(&k) {
                    pairs.push((d, *i, j))
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut mine = vec![None; list.len()];
        for (_, i, j) in pairs {
            if mine[j].is_none() && free.contains(&i) {
                mine[j] = Some(i);
                free.retain(|x| *x != i)
            }
        }
        for (j, q) in list.into_iter().enumerate() {
            match mine[j] {
                Some(i) => {
                    let f = &mut self.v[i];
                    let step = f.v.last().and_then(|s| moved(&f.last, &luma, &s.p, &q)).unwrap_or(Turn::NONE);
                    f.v.push(Seen { frame, p: q, step });
                    f.last = luma.clone()
                }
                None => self.v.push(Follow { v: vec![Seen { frame, p: q, step: Turn::NONE }], last: luma.clone() }),
            }
        }
        Ok(())
    }
    /// For every frame of `first..=last` the faces, by place, steadied.
    fn settled(mut self, first: i64, last: i64) -> Vec<Mask> {
        let (aspect, all) = (self.aspect, self.all);
        // what was seen once or twice was none
        let many = all.len();
        self.v.retain(|f| f.v.len() >= 3 || f.v.len() == many);
        // the one with the most face is the first
        let size = |f: &Follow| f.v.iter().map(|s| { let l = lies(&s.p, aspect); l.1[0].hypot(l.1[1]) }).sum::<f64>();
        self.v.sort_by(|a, b| size(b).total_cmp(&size(a)));
        // faces that are never there at the same time share a place
        let mut slots: Vec<Vec<&Follow>> = vec![];
        for f in &self.v {
            let span = (f.v[0].frame, f.v[f.v.len() - 1].frame);
            let fits = |s: &Vec<&Follow>| s.iter().all(|g| span.1 + GAP < g.v[0].frame || span.0 > g.v[g.v.len() - 1].frame + GAP);
            match slots.iter().position(fits) {
                Some(k) => slots[k].push(f),
                None if slots.len() < FACES => slots.push(vec![f]),
                None => {}
            }
        }
        let mut out = vec![];
        for i in first..=last {
            let mut m = Mask::empty((FACES * POINTS) as u32, points::ROWS);
            for (k, s) in slots.iter().enumerate() {
                let Some(f) = s.iter().find(|f| f.v[0].frame <= i && i <= f.v[f.v.len() - 1].frame) else { continue };
                // the frame of it that is nearest, and what its neighbours saw, brought there as the face moved
                let here = (0..f.v.len()).min_by_key(|n| (f.v[*n].frame - i).abs()).unwrap_or(0);
                let mut near: Vec<(f64, Turn, usize)> = vec![(f.v[here].frame as f64, Turn::NONE, here)];
                let mut t = Turn::NONE;
                for n in (0..here).rev().take_while(|n| i - f.v[*n].frame <= REACH) {
                    // (from that one forward to here)
                    let s = f.v[n + 1].step;
                    t = together(&s, &t);
                    near.push((f.v[n].frame as f64, t, n))
                }
                let mut t = Turn::NONE;
                for n in (here + 1..f.v.len()).take_while(|n| f.v[*n].frame - i <= REACH) {
                    t = together(&f.v[n].step.back(), &t);
                    near.push((f.v[n].frame as f64, t, n))
                }
                // a face that comes or goes does so over three frames; at the ends of what is known it is simply there
                let (a, b) = (f.v[0].frame, f.v[f.v.len() - 1].frame);
                let edge = |d: i64, open: bool| if open { 1.0 } else { ((d + 1) as f32 / 3.0).clamp(0.0, 1.0) };
                let counts = edge(i - a, all.first() == Some(&a)).min(edge(b - i, all.last() == Some(&b)));
                // where nobody looked it lies between the two that were seen
                let gap = f.v[here].frame - i;
                for q in 0..POINTS {
                    // lids and lips are quicker than a head
                    let quick = q < 16 || (LIPS.0..CONTOUR.0).contains(&q);
                    let sigma = if quick { 4.0 } else { 9.0 };
                    let at: Vec<(f64, [f64; 2])> = near.iter().map(|(t, w, n)| (*t, w.of([f.v[*n].p[q][0] as f64 * aspect, f.v[*n].p[q][1] as f64]))).collect();
                    let one = |d: usize| steadied(&at.iter().map(|x| (x.0, x.1[d])).collect::<Vec<_>>(), i as f64, sigma, if near.len() > 6 { 1 } else { 0 });
                    let mut p = [one(0), one(1)];
                    if gap != 0 {
                        // as far on its way as the moment is
                        let step = if gap > 0 { f.v[here].step.back() } else { f.v.get(here + 1).map_or(Turn::NONE, |s| s.step) };
                        let to = step.of(p);
                        let other = if gap > 0 { here.checked_sub(1).map(|n| f.v[n].frame) } else { f.v.get(here + 1).map(|s| s.frame) };
                        let whole = other.map_or(1, |o| (o - f.v[here].frame).abs()).max(1);
                        let k = gap.abs() as f64 / whole as f64;
                        p = [p[0] + (to[0] - p[0]) * k, p[1] + (to[1] - p[1]) * k]
                    }
                    points::put(&mut m, k * POINTS + q, [(p[0] / aspect) as f32, p[1] as f32], counts)
                }
            }
            out.push(m)
        }
        out
    }
}
/// First `a`, then `b`.
fn together(a: &Turn, b: &Turn) -> Turn {
    let ([a1, b1, c1, d1], [a2, b2, c2, d2]) = (a.0, b.0);
    Turn([a2 * a1 - b2 * b1, b2 * a1 + a2 * b1, a2 * c1 - b2 * d1 + c2, b2 * c1 + a2 * d1 + d2])
}
/// The points of all faces in pictures that follow each other.
pub fn maps(pictures: &[Picture]) -> Result<Vec<Mask>> {
    let mut f = Faces::default();
    for (i, p) in pictures.iter().enumerate() {
        f.add(i as i64, p)?
    }
    Ok(f.settled(0, pictures.len() as i64 - 1))
}
/// How much larger than the box that the system finds for a face the box is in which its points are looked for. In the box as found every point is put
/// inside it, and that box is not steady: of the same face it is a fifth larger or smaller with a little more or less light, or the colours of a display (a
/// face of the rendered people of the tests, eyes 71 px apart: 131 to 170 px; tests/faces_of_a_clip.rs). Where it is small for the face the points fall
/// together (eyes 23 px apart, its contour 57 px wide instead of 162). In a box half as large again they do not: of 128 rendered faces (four people, four
/// sizes, turned and not, four lights) the eyes of 27 came out less than 0.8 of the rendered distance in the box as found, of 1 (a turned head) in this one.
const ROOM: f32 = 1.5;
/// The points of the faces of one picture, the largest first.
pub(crate) fn look(p: &Picture) -> Result<Vec<Vec<[f32; 2]>>> {
    seen(p, 0.4, 40.0)
}
/// `sure`: how sure it is of a face at the least; `size`: how high it is, in pixels.
fn seen(p: &Picture, sure: f32, size: f32) -> Result<Vec<Vec<[f32; 2]>>> {
    let found: Vec<Face> = apple::faces(p, false, false)?.into_iter().filter(|f| f.confidence > sure && f.bounds.h * p.h as f32 > size).collect();
    let roomy: Vec<Face> = found.iter().map(|f| Face { bounds: f.bounds.scaled(ROOM), ..f.clone() }).collect();
    let mut v: Vec<(f32, Vec<[f32; 2]>)> = found
        .iter()
        .zip(apple::landmarks_in(p, &roomy)?)
        .filter_map(|(f, l)| Some((f.bounds.h, arranged(l.as_ref()?, p.w as f32 / p.h.max(1) as f32)?)))
        .collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(v.into_iter().take(FACES * 2).map(|x| x.1).collect())
}
/// How far around a head it is looked at by itself, in distances of it from the neck; and how sure the system has to be of a face there, and how high it is (pixels):
/// the points of one that is seen less well lie anywhere.
const NEARER: f32 = 1.6;
const SEEN: (f32, f32) = (0.7, 56.0);
/// The points of the faces of a photo: where none is seen in all of it, the heads of those who are there are looked at from nearer by. (Faces that are small in a photo,
/// or turned away, the system finds only so.)
pub(crate) fn look_at_photo(p: &Picture) -> Result<Vec<Vec<[f32; 2]>>> {
    let all = look(p)?;
    if !all.is_empty() {
        return Ok(all);
    }
    let (w, h) = (p.w as f32, p.h as f32);
    let mut v: Vec<(f32, Vec<[f32; 2]>)> = vec![];
    for b in apple::bodies(p)? {
        // (nose, eyes and ears; the neck)
        let on: Vec<[f32; 2]> = b[..5].iter().filter(|j| j[2] > 0.2).map(|j| [j[0] * w, j[1] * h]).collect();
        if on.is_empty() || b[7][2] <= 0.2 {
            continue;
        }
        let c = [0, 1].map(|k| on.iter().map(|q| q[k]).sum::<f32>() / on.len() as f32);
        let r = NEARER * (c[0] - b[7][0] * w).hypot(c[1] - b[7][1] * h);
        let area = Box2::new((c[0] - r) / w, (c[1] - r) / h, 2.0 * r / w, 2.0 * r / h).clamped();
        if r < 40.0 || area.w <= 0.0 || area.h <= 0.0 {
            continue;
        }
        let part = p.crop(&area);
        let (x0, y0) = ((area.x * w).floor(), (area.y * h).floor());
        for f in seen(&part, SEEN.0, SEEN.1)? {
            let f: Vec<[f32; 2]> = f.iter().map(|q| [(x0 + q[0] * part.w as f32) / w, (y0 + q[1] * part.h as f32) / h]).collect();
            let size = |f: &[[f32; 2]]| ((f[LEFT_PUPIL.0][0] - f[RIGHT_PUPIL.0][0]) * w).hypot((f[LEFT_PUPIL.0][1] - f[RIGHT_PUPIL.0][1]) * h);
            let nose = |f: &[[f32; 2]]| [f[NOSE.0][0] * w, f[NOSE.0][1] * h];
            let (a, s) = (nose(&f), size(&f));
            // (somebody beside them has been seen already)
            if !v.iter().any(|x| { let b = nose(&x.1); (a[0] - b[0]).hypot(a[1] - b[1]) < s.max(x.0) }) {
                v.push((s, f))
            }
        }
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(v.into_iter().take(FACES * 2).map(|x| x.1).collect())
}
/// The points of the faces in frames `first..=last`. `view` must be a display view.
pub fn analyze(src: &Arc<dyn VideoSource>, media: u64, stream: u32, first: i64, last: i64, view: View, ctl: &Ctl) -> Result<MaskTrack> {
    let end = src.frame_count() - 1;
    ensure!(first <= last && first >= 0 && first <= end, "frames {first} to {last} are not in the media");
    let (a, b) = ((first - REACH).max(0), (last + REACH).min(end));
    let mut f = Faces::default();
    read_all(src, Order::new(a, b), &Want::picture(SIDE, view), ctl, |x| {
        f.add(x.index, &x.picture.context("no picture")?)?;
        Ok(true)
    })?;
    ensure!(!f.all.is_empty(), "no frame could be read");
    let masks = f.settled(first, last.min(end));
    let mut t = MaskTrack::new(media, stream, Subject::Faces, 1, first, (FACES * POINTS) as u32, points::ROWS);
    masks.iter().for_each(|m| t.push(m));
    Ok(t)
}
