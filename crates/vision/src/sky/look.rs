//! What is asked of every place of a small picture before it is said whether it is sky: its colour, how even it is around it, what lies above and below, how far it
//! is from the upper and the lower edge on ways along which nothing changes; and, once something has been said, what was said of what is around it.
use crate::frames::Picture;
use rayon::prelude::*;

/// The longer side of the picture that is looked at.
pub const SIZE: usize = 224;
pub type V3 = [f32; 3];
pub struct Small {
    pub w: usize,
    pub h: usize,
    /// Code values, 0 to 1.
    pub c: Vec<V3>,
    y: Vec<f32>,
    slope: Vec<f32>,
}
pub fn small(p: &Picture) -> Small {
    let k = SIZE as f32 / p.w.max(p.h).max(1) as f32;
    let (w, h) = (((p.w as f32 * k.min(1.0)).round() as usize).max(16), ((p.h as f32 * k.min(1.0)).round() as usize).max(16));
    let (kx, ky) = (p.w as f32 / w as f32, p.h as f32 / h as f32);
    let c: Vec<V3> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (x0, x1) = ((x as f32 * kx) as usize, (((x + 1) as f32 * kx).ceil() as usize).min(p.w as usize));
            let (y0, y1) = ((y as f32 * ky) as usize, (((y + 1) as f32 * ky).ceil() as usize).min(p.h as usize));
            let (mut o, mut n) = ([0f32; 3], 0.0);
            for v in y0..y1.max(y0 + 1).min(p.h as usize) {
                for u in x0..x1.max(x0 + 1).min(p.w as usize) {
                    let q = (v * p.w as usize + u) * 4;
                    (0..3).for_each(|k| o[k] += p.bgra[q + 2 - k] as f32 / 255.0);
                    n += 1.0
                }
            }
            o.map(|v| v / f32::max(n, 1.0))
        })
        .collect();
    let y = c.iter().map(luma).collect();
    let mut s = Small { w, h, c, y, slope: vec![] };
    s.slope = (0..w * h)
        .map(|i| {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            (0..3)
                .map(|k| {
                    let g = |dx: i32, dy: i32| s.at(x + dx, y + dy)[k];
                    let a = g(1, -1) + 2.0 * g(1, 0) + g(1, 1) - g(-1, -1) - 2.0 * g(-1, 0) - g(-1, 1);
                    let b = g(-1, 1) + 2.0 * g(0, 1) + g(1, 1) - g(-1, -1) - 2.0 * g(0, -1) - g(1, -1);
                    a.hypot(b) / 4.0
                })
                .fold(0.0, f32::max)
        })
        .collect();
    s
}
impl Small {
    fn at(&self, x: i32, y: i32) -> V3 {
        self.c[y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize]
    }
    /// A length in places of a picture of the full size.
    fn px(&self, v: f32) -> usize {
        ((v * self.w.max(self.h) as f32 / SIZE as f32).round() as usize).max(1)
    }
}
fn luma(c: &V3) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
/// Mean over a rectangle of (2 rx + 1) x (2 ry + 1). What it costs does not depend on its size.
pub fn boxed(v: &[f32], w: usize, h: usize, rx: usize, ry: usize) -> Vec<f32> {
    let mut sum = vec![0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0.0;
        for x in 0..w {
            row += v[y * w + x] as f64;
            sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row
        }
    }
    let mut o = vec![0f32; w * h];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(ry), (y + ry + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(rx), (x + rx + 1).min(w));
            let s = sum[y1 * (w + 1) + x1] - sum[y0 * (w + 1) + x1] - sum[y1 * (w + 1) + x0] + sum[y0 * (w + 1) + x0];
            o[y * w + x] = (s / ((y1 - y0) * (x1 - x0)) as f64) as f32
        }
    }
    o
}
/// Of every value the share of all that are smaller.
pub fn ranks(v: &[f32]) -> Vec<f32> {
    const N: usize = 1024;
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    // (finer where the small ones are)
    let of = |x: f32| ((((x - lo) / (hi - lo).max(1e-9)).sqrt() * (N - 1) as f32) as usize).min(N - 1);
    let mut n = vec![0f32; N];
    v.iter().for_each(|x| n[of(*x)] += 1.0);
    let mut sum = 0.0;
    for x in n.iter_mut() {
        let was = sum;
        sum += *x;
        *x = (was + 0.5 * *x) / v.len() as f32
    }
    v.iter().map(|x| n[of(*x)]).collect()
}
/// How much changes on the way from some places to each: the least of all ways.
fn ways(s: &Small, c: &[V3], from: impl Fn(usize) -> bool) -> Vec<f32> {
    let (w, h) = (s.w, s.h);
    let mut d: Vec<f32> = (0..w * h).map(|i| if from(i) { 0.0 } else { f32::MAX / 4.0 }).collect();
    let step = |i: usize, j: usize, far: f32| far * (0.0015 + (0..3).map(|k| (c[i][k] - c[j][k]).abs()).fold(0.0, f32::max));
    for _ in 0..2 {
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let mut v = d[i];
                if x > 0 { v = v.min(d[i - 1] + step(i, i - 1, 1.0)) }
                if y > 0 {
                    v = v.min(d[i - w] + step(i, i - w, 1.0));
                    if x > 0 { v = v.min(d[i - w - 1] + step(i, i - w - 1, 1.3)) }
                    if x + 1 < w { v = v.min(d[i - w + 1] + step(i, i - w + 1, 1.3)) }
                }
                d[i] = v
            }
            for x in (0..w.saturating_sub(1)).rev() {
                let i = y * w + x;
                d[i] = d[i].min(d[i + 1] + step(i, i + 1, 1.0))
            }
        }
        for y in (0..h).rev() {
            for x in (0..w).rev() {
                let i = y * w + x;
                let mut v = d[i];
                if x + 1 < w { v = v.min(d[i + 1] + step(i, i + 1, 1.0)) }
                if y + 1 < h {
                    v = v.min(d[i + w] + step(i, i + w, 1.0));
                    if x > 0 { v = v.min(d[i + w - 1] + step(i, i + w - 1, 1.3)) }
                    if x + 1 < w { v = v.min(d[i + w + 1] + step(i, i + w + 1, 1.3)) }
                }
                d[i] = v
            }
            for x in 1..w {
                let i = y * w + x;
                d[i] = d[i].min(d[i - 1] + step(i, i - 1, 1.0))
            }
        }
    }
    d.iter_mut().for_each(|v| *v = v.min(40.0));
    d
}
/// Mean and spread of colours of some places: how many spreads away a colour is.
struct Like {
    m: [f32; 3],
    v: [f32; 3],
}
impl Like {
    fn of(it: impl Iterator<Item = V3>) -> Like {
        let (mut n, mut s, mut q) = (1e-6f32, [0f32; 3], [0f32; 3]);
        for c in it {
            n += 1.0;
            (0..3).for_each(|k| {
                s[k] += c[k];
                q[k] += c[k] * c[k]
            })
        }
        let m = s.map(|v| v / n);
        Like { m, v: std::array::from_fn(|k| (q[k] / n - m[k] * m[k]).max(0.0) + 0.0006) }
    }
    fn far(&self, c: &V3) -> f32 {
        ((0..3).map(|k| (c[k] - self.m[k]).powi(2) / self.v[k]).sum::<f32>()).sqrt().min(30.0)
    }
}
/// Columns of numbers, one for every place.
pub struct Looks {
    pub n: usize,
    pub all: Vec<Vec<f32>>,
}
impl Looks {
    /// What of column `f` is at place `i`.
    pub fn at(&self, f: usize, i: usize) -> f32 {
        self.all[f][i]
    }
}
fn moved(v: &[f32], w: usize, h: usize, dx: i32, dy: i32) -> Vec<f32> {
    (0..w * h).map(|i| { let (x, y) = ((i % w) as i32 + dx, (i / w) as i32 + dy); v[y.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize] }).collect()
}
/// Of every row the mean, and of all rows above and below it.
fn rows(v: &[f32], w: usize, h: usize) -> [Vec<f32>; 3] {
    let m: Vec<f32> = (0..h).map(|y| v[y * w..(y + 1) * w].iter().sum::<f32>() / w as f32).collect();
    let run = |m: &mut dyn Iterator<Item = f32>| -> Vec<f32> { let (mut s, mut n) = (0.0, 0.0); m.map(|x| { s += x; n += 1.0; s / n }).collect() };
    let up = run(&mut m.iter().copied());
    let mut down = run(&mut m.iter().rev().copied());
    down.reverse();
    let of = |r: &[f32]| (0..w * h).map(|i| r[i / w]).collect();
    [of(&m), of(&up), of(&down)]
}
/// What is asked first.
pub fn first(s: &Small) -> Looks {
    let (w, h, n) = (s.w, s.h, s.w * s.h);
    let mut all: Vec<Vec<f32>> = vec![];
    let col = |f: &dyn Fn(usize) -> f32| -> Vec<f32> { (0..n).map(f).collect() };
    let (cr, cb) = (col(&|i| s.c[i][0] - s.y[i]), col(&|i| s.c[i][2] - s.y[i]));
    let rms = ((cr.iter().zip(&cb).map(|(a, b)| a * a + b * b).sum::<f32>()) / n as f32).sqrt().max(0.01);
    let light = ranks(&s.y);
    for k in 0..3 { all.push(col(&|i| s.c[i][k])) }
    all.push(light.clone());
    all.push(cr.clone());
    all.push(cb.clone());
    all.push(col(&|i| cr[i] / rms));
    all.push(col(&|i| cb[i] / rms));
    all.push(col(&|i| { let (hi, lo) = s.c[i].iter().fold((0f32, 1f32), |a, v| (a.0.max(*v), a.1.min(*v))); (hi - lo) / hi.max(0.02) }));
    all.push(col(&|i| (i / w) as f32 / h as f32));
    // how even it is, as it is and beside the rest of the picture
    let rough: Vec<Vec<f32>> = [1.0, 3.0, 8.0, 20.0].iter().map(|r| boxed(&s.slope, w, h, s.px(*r), s.px(*r))).collect();
    let order: Vec<Vec<f32>> = rough.iter().map(|r| ranks(r)).collect();
    all.extend(rough.iter().cloned());
    all.extend(order.iter().cloned());
    // which way it changes: from above to below, across or up and down
    let (near, wide) = (boxed(&s.y, w, h, s.px(6.0), s.px(4.0)), boxed(&s.y, w, h, s.px(14.0), s.px(10.0)));
    let warm = col(&|i| s.c[i][2] - s.c[i][0]);
    let cold = boxed(&warm, w, h, s.px(6.0), s.px(4.0));
    let (a, b) = (s.px(5.0) as i32, s.px(11.0) as i32);
    for (v, d) in [(&near, a), (&wide, b), (&cold, a)] {
        let (up, down) = (moved(v, w, h, 0, -d), moved(v, w, h, 0, d));
        all.push(col(&|i| up[i] - down[i]))
    }
    let (gx, gy) = (col(&|i| { let (x, y) = ((i % w) as i32, (i / w) as i32); (luma(&s.at(x + 1, y)) - luma(&s.at(x - 1, y))).abs() }), col(&|i| { let (x, y) = ((i % w) as i32, (i / w) as i32); (luma(&s.at(x, y + 1)) - luma(&s.at(x, y - 1))).abs() }));
    let (gx, gy) = (boxed(&gx, w, h, s.px(8.0), s.px(8.0)), boxed(&gy, w, h, s.px(8.0), s.px(8.0)));
    all.push(col(&|i| (gx[i] - gy[i]) / (gx[i] + gy[i] + 0.004)));
    let square = boxed(&col(&|i| s.y[i] * s.y[i]), w, h, s.px(8.0), s.px(8.0));
    let mean = boxed(&s.y, w, h, s.px(8.0), s.px(8.0));
    all.push(col(&|i| (square[i] - mean[i] * mean[i]).max(0.0).sqrt()));
    // how far from the edges, on ways along which little changes
    let soft: Vec<V3> = {
        let p: Vec<Vec<f32>> = (0..3).map(|k| boxed(&col(&|i| s.c[i][k]), w, h, 1, 1)).collect();
        (0..n).map(|i| [p[0][i], p[1][i], p[2][i]]).collect()
    };
    let (top, bottom) = (ways(s, &soft, |i| i < w), ways(s, &soft, |i| i >= n - w));
    all.push(top.clone());
    all.push(bottom.clone());
    all.push(col(&|i| top[i] / (top[i] + bottom[i] + 0.02)));
    all.push(ranks(&top));
    // what is crossed on the straight way up
    let strong = { let mut v = s.slope.clone(); v.sort_by(f32::total_cmp); v[n * 9 / 10].max(0.01) };
    let (mut most, mut sum, mut many) = (vec![0f32; n], vec![0f32; n], vec![0f32; n]);
    for i in w..n {
        most[i] = most[i - w].max(s.slope[i - w]);
        sum[i] = sum[i - w] + s.slope[i - w];
        many[i] = many[i - w] + (s.slope[i - w] > strong) as u8 as f32
    }
    all.push(most.clone());
    all.push(col(&|i| most[i] / strong));
    all.push(col(&|i| sum[i] / (i / w).max(1) as f32));
    all.push(col(&|i| many[i] / h as f32));
    // how like the uppermost and the lowest part it is
    let band = (h / 10).max(2) * w;
    let (upper, lower) = (Like::of(s.c[..band].iter().copied()), Like::of(s.c[n - band..].iter().copied()));
    let (u, l) = (col(&|i| upper.far(&s.c[i])), col(&|i| lower.far(&s.c[i])));
    all.push(u.clone());
    all.push(l.clone());
    all.push(col(&|i| u[i] - l[i]));
    // rows, and what is above and below them
    for v in [&light, &order[1], &warm] { all.extend(rows(v, w, h)) }
    // what is somewhere around
    let (even, bright, blue) = (&order[2], ranks(&mean), boxed(&warm, w, h, s.px(8.0), s.px(8.0)));
    let d = |v: f32| s.px(v) as i32;
    for (dx, dy) in [(0, -18), (0, 18), (0, -44), (0, 44), (-30, 0), (30, 0)] {
        let (x, y) = (d((dx as f32).abs()) * (dx as i32).signum(), d((dy as f32).abs()) * (dy as i32).signum());
        all.push(moved(even, w, h, x, y));
        all.push(moved(&bright, w, h, x, y));
        all.push(moved(&blue, w, h, x, y))
    }
    Looks { n, all }
}
const BINS: usize = 12;
/// How often colours are there, with what is next to them.
struct Colours(Vec<f32>);
impl Colours {
    fn new() -> Colours {
        Colours(vec![0.0; BINS * BINS * BINS])
    }
    /// The eight bins around a colour and their shares.
    fn around(c: V3, mut f: impl FnMut(usize, f32)) {
        let p = c.map(|v| (v.clamp(0.0, 1.0) * (BINS - 1) as f32).min(BINS as f32 - 1.001));
        let b = p.map(|v| v as usize);
        for k in 0..8 {
            let d = [k & 1, (k >> 1) & 1, k >> 2];
            let w: f32 = (0..3).map(|i| if d[i] == 1 { p[i] - b[i] as f32 } else { 1.0 - (p[i] - b[i] as f32) }).product();
            f(((b[0] + d[0]) * BINS + b[1] + d[1]) * BINS + b[2] + d[2], w)
        }
    }
    fn add(&mut self, c: V3, w: f32) {
        Colours::around(c, |i, k| self.0[i] += k * w)
    }
    fn done(mut self) -> Colours {
        // what is next to a colour is nearly it
        for axis in [1, BINS, BINS * BINS] {
            let was = self.0.clone();
            for (i, v) in self.0.iter_mut().enumerate() {
                let k = (i / axis) % BINS;
                let (a, b) = (if k > 0 { was[i - axis] } else { was[i] }, if k + 1 < BINS { was[i + axis] } else { was[i] });
                *v = 0.6 * was[i] + 0.2 * (a + b)
            }
        }
        let n: f32 = self.0.iter().sum::<f32>().max(1e-6);
        self.0.iter_mut().for_each(|v| *v /= n);
        self
    }
    fn at(&self, c: V3) -> f32 {
        let mut s = 0.0;
        Colours::around(c, |i, k| s += self.0[i] * k);
        s
    }
}
/// What both sides look like around a place: mean and spread of colours, and how much there is of each.
pub struct Around {
    w: usize,
    h: usize,
    /// Of the sky, of the rest: r, g, b, spread, how much.
    v: [Vec<[f32; 5]>; 2],
}
impl Around {
    pub fn new(s: &Small, p: &[f32], r: usize) -> Around {
        let n = s.w * s.h;
        let side = |k: &(dyn Fn(usize) -> f32 + Sync)| -> Vec<[f32; 5]> {
            let m = boxed(&(0..n).map(k).collect::<Vec<_>>(), s.w, s.h, r, r);
            let c: [Vec<f32>; 3] = std::array::from_fn(|q| boxed(&(0..n).map(|i| k(i) * s.c[i][q]).collect::<Vec<_>>(), s.w, s.h, r, r));
            let e = boxed(&(0..n).map(|i| k(i) * s.c[i].iter().map(|v| v * v).sum::<f32>()).collect::<Vec<_>>(), s.w, s.h, r, r);
            (0..n)
                .map(|i| {
                    let a = m[i].max(1e-5);
                    let q = [0, 1, 2].map(|q| c[q][i] / a);
                    [q[0], q[1], q[2], ((e[i] / a - q.iter().map(|v| v * v).sum::<f32>()) / 3.0).max(0.0), m[i]]
                })
                .collect()
        };
        // (what is surely one or the other)
        let sure = |v: f32| ((v - 0.5) * 2.0).max(0.0);
        let (a, b) = rayon::join(|| side(&|i| sure(p[i])), || side(&|i| sure(1.0 - p[i])));
        Around { w: s.w, h: s.h, v: [a, b] }
    }
    fn at(&self, side: usize, uv: [f32; 2]) -> [f32; 5] {
        let (x, y) = ((uv[0] * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.001), (uv[1] * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.001));
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        let g = |a: usize, b: usize| self.v[side][(j + b).min(self.h - 1) * self.w + (i + a).min(self.w - 1)];
        std::array::from_fn(|k| (g(0, 0)[k] * (1.0 - fx) + g(1, 0)[k] * fx) * (1.0 - fy) + (g(0, 1)[k] * (1.0 - fx) + g(1, 1)[k] * fx) * fy)
    }
    /// There is some of both sides around a place.
    pub fn both(&self, i: usize) -> bool {
        self.v[0][i][4] >= 0.004 && self.v[1][i][4] >= 0.004
    }
    /// The brightness of one side at a place; below 0: there is none of it.
    fn mean(&self, side: usize, i: usize) -> f32 {
        let v = &self.v[side][i];
        if v[4] < 0.004 { -1.0 } else { 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2] }
    }
    /// How much more a colour is like the sky here than like the rest here; 0 where one of them is not.
    pub fn says(&self, c: V3, uv: [f32; 2]) -> f32 {
        let (a, b) = (self.at(0, uv), self.at(1, uv));
        let of = |m: &[f32; 5]| {
            let var = m[3] + 0.0012;
            let d: f32 = (0..3).map(|k| (c[k] - m[k]).powi(2)).sum();
            -0.5 * d / var - 1.5 * var.ln()
        };
        if a[4] < 0.004 {
            return 0.0;
        }
        // (where there is none of the rest, anything further off than this is of it)
        let rest = if b[4] < 0.004 { -8.0 - 1.5 * 0.0012f32.ln() } else { of(&b) };
        (of(&a) - rest).clamp(-5.0, 5.0)
    }
}
/// Parts that are no sky and from which no way leads to the lower edge but through sky.
fn apart(p: &[f32], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; w * h];
    let walk = |from: usize, seen: &mut Vec<bool>| -> Vec<usize> {
        let mut part = vec![];
        if std::mem::replace(&mut seen[from], true) {
            return part;
        }
        let mut todo = vec![from];
        while let Some(i) = todo.pop() {
            part.push(i);
            let (x, y) = (i % w, i / w);
            for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                if ok && !seen[j] && p[j] <= 0.5 {
                    seen[j] = true;
                    todo.push(j)
                }
            }
        }
        part
    };
    (0..w).map(|x| (h - 1) * w + x).filter(|i| p[*i] <= 0.5).for_each(|i| drop(walk(i, &mut seen)));
    let mut out = vec![];
    for i in (0..w * h).filter(|i| p[*i] <= 0.5) {
        if !seen[i] {
            out.push(walk(i, &mut seen))
        }
    }
    out
}
/// What is connected to the upper edge through what is sky.
fn connected(p: &[f32], w: usize, h: usize) -> Vec<bool> {
    let mut seen = vec![false; w * h];
    let mut todo: Vec<usize> = (0..w).filter(|x| p[*x] > 0.5).collect();
    todo.iter().for_each(|i| seen[*i] = true);
    while let Some(i) = todo.pop() {
        let (x, y) = (i % w, i / w);
        for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
            if ok && !seen[j] && p[j] > 0.5 {
                seen[j] = true;
                todo.push(j)
            }
        }
    }
    seen
}
/// What is asked when something has been said (`p`) of every place.
pub fn again(s: &Small, p: &[f32]) -> Vec<Vec<f32>> {
    let (w, h, n) = (s.w, s.h, s.w * s.h);
    let col = |f: &dyn Fn(usize) -> f32| -> Vec<f32> { (0..n).map(f).collect() };
    let logit = |v: f32| (v.clamp(0.01, 0.99) / (1.0 - v.clamp(0.01, 0.99))).ln();
    let mut all = vec![col(&|i| logit(p[i]))];
    let soft: Vec<Vec<f32>> = [2.0, 6.0, 16.0].iter().map(|r| boxed(p, w, h, s.px(*r), s.px(*r))).collect();
    all.extend(soft.iter().cloned());
    for (dx, dy) in [(0, -12), (0, 12), (-12, 0), (12, 0), (0, -34), (0, 34), (-34, 0), (34, 0)] {
        let d = |v: i32| s.px(v.abs() as f32) as i32 * v.signum();
        all.push(moved(&soft[0], w, h, d(dx), d(dy)))
    }
    all.extend(rows(p, w, h));
    // in its column: what is above, what is below
    let (mut up, mut down, mut least) = (p.to_vec(), p.to_vec(), soft[0].clone());
    for i in w..n {
        up[i] += up[i - w];
        least[i] = least[i].min(least[i - w])
    }
    for i in (0..n - w).rev() {
        down[i] += down[i + w]
    }
    all.push(col(&|i| up[i] / (i / w + 1) as f32));
    all.push(col(&|i| down[i] / (h - i / w) as f32));
    all.push(least);
    let reach = connected(p, w, h);
    all.push(col(&|i| reach[i] as u8 as f32));
    // what is no sky and from which no way leads to the lower edge but through sky: how large it is, how much lighter than the sky around it
    let (mut part, mut size, mut lift) = (vec![0f32; n], vec![0f32; n], vec![0f32; n]);
    let near = Around::new(s, p, (w.max(h) / 10).max(2));
    for piece in apart(p, w, h) {
        let k = piece.len() as f32 / n as f32;
        let mean = piece.iter().map(|i| s.y[*i]).sum::<f32>() / piece.len() as f32;
        let round: Vec<f32> = piece.iter().step_by((piece.len() / 16).max(1)).map(|i| near.mean(0, *i)).filter(|v| *v >= 0.0).collect();
        let sky = if round.is_empty() { mean } else { round.iter().sum::<f32>() / round.len() as f32 };
        for i in piece {
            (part[i], size[i], lift[i]) = (1.0, k, mean - sky)
        }
    }
    all.extend([part, size, lift]);
    let share = p.iter().sum::<f32>() / n as f32;
    all.push(vec![share; n]);
    // colours of the two sides, everywhere and near it
    let (mut cs, mut cg) = (Colours::new(), Colours::new());
    for i in 0..n {
        cs.add(s.c[i], p[i]);
        cg.add(s.c[i], 1.0 - p[i])
    }
    let (cs, cg) = (cs.done(), cg.done());
    let c = col(&|i| ((cs.at(s.c[i]) + 2e-5) / (cg.at(s.c[i]) + 2e-5)).ln().clamp(-5.0, 5.0));
    all.push(boxed(&c, w, h, s.px(3.0), s.px(3.0)));
    all.push(c);
    for r in [8, 20] {
        let a = Around::new(s, p, (w.max(h) / r).max(2));
        all.push(col(&|i| a.says(s.c[i], [((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32])))
    }
    // how far on ways along which little changes: from what surely is sky, from what surely is not
    let q: Vec<V3> = {
        let b: Vec<Vec<f32>> = (0..3).map(|k| boxed(&col(&|i| s.c[i][k]), w, h, 1, 1)).collect();
        (0..n).map(|i| [b[0][i], b[1][i], b[2][i]]).collect()
    };
    let (a, b) = (ways(s, &q, |i| p[i] > 0.85), ways(s, &q, |i| p[i] < 0.15));
    all.push(a.clone());
    all.push(b.clone());
    all.push(col(&|i| a[i] / (a[i] + b[i] + 0.01)));
    all
}
