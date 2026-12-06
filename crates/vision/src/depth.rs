//! How near everything in a picture is, guessed: no model is asked, and no system of this Mac has one that could be. What is nearer moves more when the
//! camera moves; where it stands still, what stands lower on the ground is nearer, what stands on it is as near as its foot, and what lies in haze is far.
//! The map orders things; it measures no distances. It is called a guess wherever it is told of.
use crate::apple::{self, Instances};
use crate::frames::*;
use crate::mask::{Mask, MaskTrack, Subject};
use pn_base::*;
use pn_media::VideoSource;
use rayon::prelude::*;
use std::sync::Arc;

/// Longest side of a map.
pub const SIZE: u32 = 256;
/// Frames before and behind a piece that say something of it, and how many of them one stands for.
const AROUND: i64 = 128;
const STEP: i64 = 4;
/// Pixels of a cell in which motion is looked for.
const CELL: usize = 4;

/// A picture as the guess sees it: 0..1 as it is shown.
struct Look {
    w: usize,
    h: usize,
    rgb: Vec<[f32; 3]>,
    /// The same without its noise (a mean over nine).
    soft: Vec<[f32; 3]>,
    /// Brightness, finest first, each half of the one before.
    y: Vec<Plane>,
    /// What stands out, as the system tells it; empty: nobody asked.
    subjects: Vec<Mask>,
}
#[derive(Clone)]
struct Plane {
    w: usize,
    h: usize,
    v: Vec<f32>,
}
impl Plane {
    fn at(&self, x: i64, y: i64) -> f32 {
        self.v[y.clamp(0, self.h as i64 - 1) as usize * self.w + x.clamp(0, self.w as i64 - 1) as usize]
    }
    fn linear(&self, x: f32, y: f32) -> f32 {
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = (x - ix, y - iy);
        let (ix, iy) = (ix as i64, iy as i64);
        (self.at(ix, iy) * (1.0 - fx) + self.at(ix + 1, iy) * fx) * (1.0 - fy) + (self.at(ix, iy + 1) * (1.0 - fx) + self.at(ix + 1, iy + 1) * fx) * fy
    }
    fn half(&self) -> Plane {
        let (w, h) = (self.w.div_ceil(2), self.h.div_ceil(2));
        let v = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w * 2) as i64, (i / w * 2) as i64);
                0.25 * (self.at(x, y) + self.at(x + 1, y) + self.at(x, y + 1) + self.at(x + 1, y + 1))
            })
            .collect();
        Plane { w, h, v }
    }
    /// Mean over (2r+1)² pixels, fewer at the borders.
    fn mean(&self, r: usize) -> Plane {
        let (w, h) = (self.w, self.h);
        let mut sum = vec![0f64; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0f64;
            for x in 0..w {
                row += self.v[y * w + x] as f64;
                sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row
            }
        }
        let v = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let (x0, y0, x1, y1) = (x.saturating_sub(r), y.saturating_sub(r), (x + r + 1).min(w), (y + r + 1).min(h));
                let s = sum[y1 * (w + 1) + x1] - sum[y0 * (w + 1) + x1] - sum[y1 * (w + 1) + x0] + sum[y0 * (w + 1) + x0];
                (s / ((x1 - x0) * (y1 - y0)) as f64) as f32
            })
            .collect();
        Plane { w, h, v }
    }
    fn zip(&self, o: &Plane, f: impl Fn(f32, f32) -> f32) -> Plane {
        Plane { w: self.w, h: self.h, v: self.v.iter().zip(&o.v).map(|(a, b)| f(*a, *b)).collect() }
    }
    fn map(&self, f: impl Fn(f32) -> f32) -> Plane {
        Plane { w: self.w, h: self.h, v: self.v.iter().map(|a| f(*a)).collect() }
    }
}
/// The value below which so many of them lie.
fn percentile(v: &[f32], share: f32) -> f32 {
    let mut s: Vec<f32> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if s.is_empty() {
        return 0.0;
    }
    let k = ((s.len() - 1) as f32 * share).round() as usize;
    *s.select_nth_unstable_by(k, f32::total_cmp).1
}
fn corr(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().max(1) as f64;
    let mean = |v: &[f32]| v.iter().map(|x| *x as f64).sum::<f64>() / n;
    let (ma, mb) = (mean(a), mean(b));
    let (mut ab, mut aa, mut bb) = (0f64, 0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (*x as f64 - ma, *y as f64 - mb);
        ab += x * y;
        aa += x * x;
        bb += y * y
    }
    if aa * bb > 0.0 { (ab / (aa * bb).sqrt()) as f32 } else { 0.0 }
}
/// What follows the edges of `guide`: the local straight line from it to `v` (a guided filter).
fn guided(guide: &Plane, v: &Plane, r: usize, eps: f32) -> Plane {
    let (mg, mv) = (guide.mean(r), v.mean(r));
    let gv = guide.zip(v, |a, b| a * b).mean(r);
    let gg = guide.map(|a| a * a).mean(r);
    let a = Plane { w: v.w, h: v.h, v: (0..v.v.len()).map(|i| (gv.v[i] - mg.v[i] * mv.v[i]) / (gg.v[i] - mg.v[i] * mg.v[i] + eps)).collect() };
    let b = Plane { w: v.w, h: v.h, v: (0..v.v.len()).map(|i| mv.v[i] - a.v[i] * mg.v[i]).collect() };
    let (a, b) = (a.mean(r), b.mean(r));
    Plane { w: v.w, h: v.h, v: (0..v.v.len()).map(|i| a.v[i] * guide.v[i] + b.v[i]).collect() }
}
impl Look {
    fn of(p: &Picture, subjects: Vec<Mask>) -> Look {
        let rgb: Vec<[f32; 3]> = p.bgra.as_chunks::<4>().0.iter().map(|c| [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0]).collect();
        let (w, h) = (p.w as usize, p.h as usize);
        let y0 = Plane { w, h, v: rgb.iter().map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]).collect() };
        let mut y = vec![y0];
        while y.len() < 4 && y[y.len() - 1].w.min(y[y.len() - 1].h) >= 32 {
            y.push(y[y.len() - 1].half())
        }
        let each: Vec<Plane> = (0..3).map(|k| Plane { w, h, v: rgb.iter().map(|c| c[k]).collect() }.mean(1)).collect();
        let soft = (0..w * h).map(|i| std::array::from_fn(|k| each[k].v[i])).collect();
        Look { w, h, rgb, soft, y, subjects }
    }
    /// What other pictures ask of it.
    fn kept(&self) -> Look {
        Look { w: self.w, h: self.h, rgb: vec![], soft: self.soft.clone(), y: self.y.clone(), subjects: vec![] }
    }
    fn colour(&self, x: f32, y: f32) -> [f32; 3] {
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = (x - ix, y - iy);
        let at = |i: i64, j: i64| self.soft[(iy as i64 + j).clamp(0, self.h as i64 - 1) as usize * self.w + (ix as i64 + i).clamp(0, self.w as i64 - 1) as usize];
        let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}
/// Motion from one picture to another, of every cell: pixels, and how sure it is.
struct Flow {
    w: usize,
    h: usize,
    v: Vec<[f32; 2]>,
    sure: Vec<f32>,
}
impl Flow {
    fn at(&self, x: i64, y: i64) -> [f32; 2] {
        self.v[y.clamp(0, self.h as i64 - 1) as usize * self.w + x.clamp(0, self.w as i64 - 1) as usize]
    }
    /// At a pixel of the picture.
    fn linear(&self, x: f32, y: f32) -> ([f32; 2], f32) {
        let (x, y) = ((x + 0.5) / CELL as f32 - 0.5, (y + 0.5) / CELL as f32 - 0.5);
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = (x - ix, y - iy);
        let mut out = ([0f32; 2], 0f32);
        for (i, j, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            let (cx, cy) = ((ix as i64 + i).clamp(0, self.w as i64 - 1) as usize, (iy as i64 + j).clamp(0, self.h as i64 - 1) as usize);
            let n = cy * self.w + cx;
            out.0[0] += self.v[n][0] * k;
            out.0[1] += self.v[n][1] * k;
            out.1 += self.sure[n] * k
        }
        out
    }
}
fn flow(a: &Look, b: &Look) -> Flow {
    const R: i64 = 4;
    let mut last: Option<Flow> = None;
    for l in (0..a.y.len().min(b.y.len())).rev() {
        let (p, q) = (&a.y[l], &b.y[l]);
        let (w, h) = (p.w.div_ceil(CELL), p.h.div_ceil(CELL));
        let reach: i64 = if last.is_none() { 6 } else { 2 };
        let cells: Vec<([f32; 2], f32)> = (0..w * h)
            .into_par_iter()
            .map(|n| {
                let (cx, cy) = (n % w, n / w);
                let (x, y) = ((cx * CELL + CELL / 2) as i64, (cy * CELL + CELL / 2) as i64);
                let from = last.as_ref().map_or([0.0; 2], |f| {
                    let v = f.at(cx as i64 / 2, cy as i64 / 2);
                    [(v[0] * 2.0).round(), (v[1] * 2.0).round()]
                });
                let off = |dx: i64, dy: i64| {
                    let mut s = 0f32;
                    for j in -R..=R {
                        for i in -R..=R {
                            s += (p.at(x + i, y + j) - q.at(x + i + dx, y + j + dy)).abs()
                        }
                    }
                    s / ((2 * R + 1) * (2 * R + 1)) as f32
                };
                let mut best = (f32::MAX, 0i64, 0i64);
                // from where the coarser level was, and from where nothing moves
                for (ox, oy, reach) in [(from[0] as i64, from[1] as i64, reach), (0, 0, 1)] {
                    for dy in -reach..=reach {
                        for dx in -reach..=reach {
                            let e = off(ox + dx, oy + dy) + 4e-4 * ((dx * dx + dy * dy) as f32).sqrt();
                            if e < best.0 {
                                best = (e, ox + dx, oy + dy)
                            }
                        }
                    }
                }
                let (e, dx, dy) = best;
                // between the pixels: where a parabola through three of them is lowest
                let part = |a: f32, b: f32, c: f32| if a + c - 2.0 * b > 1e-6 { (0.5 * (a - c) / (a + c - 2.0 * b)).clamp(-0.5, 0.5) } else { 0.0 };
                let mid = off(dx, dy);
                let v = [dx as f32 + part(off(dx - 1, dy), mid, off(dx + 1, dy)), dy as f32 + part(off(dx, dy - 1), mid, off(dx, dy + 1))];
                // what it is like here along the steeper and the flatter way
                let (mut gx, mut gy) = (0f32, 0f32);
                for j in -R..=R {
                    for i in -R..=R {
                        gx += (p.at(x + i + 1, y + j) - p.at(x + i - 1, y + j)).powi(2);
                        gy += (p.at(x + i, y + j + 1) - p.at(x + i, y + j - 1)).powi(2)
                    }
                }
                let n = ((2 * R + 1) * (2 * R + 1)) as f32;
                let rich = (gx.max(gy) / n / 4e-4).min(1.0);
                (v, rich * (-(e / 0.05).powi(2)).exp())
            })
            .collect();
        // a cell that went astray goes with those around it
        let med: Vec<[f32; 2]> = (0..w * h)
            .map(|n| {
                let (cx, cy) = ((n % w) as i64, (n / w) as i64);
                let mut v: [Vec<f32>; 2] = Default::default();
                for j in -1..=1 {
                    for i in -1..=1 {
                        let k = (cy + j).clamp(0, h as i64 - 1) as usize * w + (cx + i).clamp(0, w as i64 - 1) as usize;
                        v[0].push(cells[k].0[0]);
                        v[1].push(cells[k].0[1])
                    }
                }
                v.map(|mut v| {
                    v.sort_by(f32::total_cmp);
                    v[v.len() / 2]
                })
            })
            .collect();
        last = Some(Flow { w, h, v: med, sure: cells.iter().map(|c| c.1).collect() });
    }
    last.unwrap_or(Flow { w: 1, h: 1, v: vec![[0.0; 2]], sure: vec![0.0] })
}
/// How near what moved is, and how much that says: in shares of the cells. None: the camera stands, or what moves does so without order.
fn parallax(f: &Flow, prior: &Plane) -> Option<(Vec<f32>, f32)> {
    let sure: f32 = f.sure.iter().sum();
    if sure < 0.15 * f.v.len() as f32 {
        return None;
    }
    let mean = |g: &dyn Fn(usize) -> f32| (0..f.v.len()).map(|n| g(n) * f.sure[n]).sum::<f32>() / sure;
    let place = |n: usize| [(n % f.w) as f32 - (f.w as f32 - 1.0) * 0.5, (n / f.w) as f32 - (f.h as f32 - 1.0) * 0.5];
    let m = [mean(&|n| f.v[n][0]), mean(&|n| f.v[n][1])];
    // the way along which motions differ the most
    let (xx, xy, yy) = (mean(&|n| (f.v[n][0] - m[0]).powi(2)), mean(&|n| (f.v[n][0] - m[0]) * (f.v[n][1] - m[1])), mean(&|n| (f.v[n][1] - m[1]).powi(2)));
    let turn = 0.5 * (2.0 * xy).atan2(xx - yy);
    let e = [turn.cos(), turn.sin()];
    let along = xx * e[0] * e[0] + 2.0 * xy * e[0] * e[1] + yy * e[1] * e[1];
    let across = (xx + yy - along).max(0.0);
    let spread = along.sqrt();
    if spread < 0.35 {
        return None;
    }
    // everything away from a place, or towards it: the camera goes there, or comes from there. The place that the lines of all motions pass by the nearest
    let (mut aa, mut ab, mut bb, mut ca, mut cb) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for n in 0..f.v.len() {
        let (k, p) = (f.sure[n], place(n));
        let c = [-f.v[n][1], f.v[n][0]];
        let d = c[0] * p[0] + c[1] * p[1];
        aa += k * c[0] * c[0];
        ab += k * c[0] * c[1];
        bb += k * c[1] * c[1];
        ca += k * c[0] * d;
        cb += k * c[1] * d
    }
    let det = aa * bb - ab * ab;
    let foe = if det > 1e-6 * (aa + bb).powi(2) { Some([(ca * bb - cb * ab) / det, (cb * aa - ca * ab) / det]) } else { None };
    let half = (f.w as f32).hypot(f.h as f32) * 0.5;
    let radial = foe.filter(|o| o[0].hypot(o[1]) < 1.2 * half).and_then(|o| {
        let (mut out, mut beside, mut all) = (0f32, 0f32, 0f32);
        for n in 0..f.v.len() {
            let p = [place(n)[0] - o[0], place(n)[1] - o[1]];
            let l = p[0].hypot(p[1]).max(1e-3);
            let (r, t) = ((f.v[n][0] * p[0] + f.v[n][1] * p[1]) / l, (f.v[n][1] * p[0] - f.v[n][0] * p[1]) / l);
            out += f.sure[n] * r * r.abs();
            beside += f.sure[n] * t * t;
            all += f.sure[n] * (r * r + t * t)
        }
        (beside < 0.12 * all && out.abs() > 0.7 * all && across > 0.08 * along).then_some((o, out.signum()))
    });
    let forward = radial.is_some();
    let v: Vec<f32> = if let Some((o, way)) = radial {
        (0..f.v.len())
            .map(|n| {
                let p = [place(n)[0] - o[0], place(n)[1] - o[1]];
                let l = p[0].hypot(p[1]);
                // (beside the place itself nothing moves, however near it is: what is around it says more)
                let r = way * (f.v[n][0] * p[0] + f.v[n][1] * p[1]) / l.max(1e-3);
                r / l.max(3.0)
            })
            .collect()
    } else {
        let s: Vec<f32> = f.v.iter().map(|v| (v[0] - m[0]) * e[0] + (v[1] - m[1]) * e[1]).collect();
        let before: Vec<f32> = (0..f.v.len()).map(|n| prior.linear(((n % f.w) * CELL + 1) as f32, ((n / f.w) * CELL + 1) as f32)).collect();
        let agree = corr(&s, &before);
        // which end of it is near: the prior says so, or else what moves the most
        let far_moves: f32 = mean(&|n| s[n] * (f.v[n][0].powi(2) + f.v[n][1].powi(2)).sqrt());
        let sign = if agree.abs() > 0.12 { agree.signum() } else { far_moves.signum() };
        s.iter().map(|x| x * sign).collect()
    };
    // motion in two ways at once is not one of the camera
    let order = if forward { 1.0 } else { (1.0 - across / along.max(1e-9)).clamp(0.0, 1.0) };
    Some((v, ((spread - 0.35) / 0.65).clamp(0.0, 1.0) * (order * 1.5).min(1.0)))
}
/// How much neighbours differ where a picture is even: what is left of it when everything that goes straight on is taken out, in the calmer part of its places.
fn noise(y: &Plane) -> f32 {
    let k = |x: i64, j: i64| if x == 0 && j == 0 { 4.0 } else if x == 0 || j == 0 { -2.0 } else { 1.0 };
    let bent = |i: usize| (-1..=1).flat_map(|j| (-1..=1).map(move |x| (x, j))).map(|(x, j)| k(x, j) * y.at((i % y.w) as i64 + x, (i / y.w) as i64 + j)).sum::<f32>();
    let v = Plane { w: y.w, h: y.h, v: (0..y.v.len()).map(|i| bent(i).powi(2) / 36.0).collect() };
    percentile(&v.mean(4).v, 0.15).sqrt()
}
/// What a still picture says.
fn prior(l: &Look) -> Plane {
    let (w, h) = (l.w, l.h);
    let ground = Plane { w, h, v: (0..w * h).map(|i| (i / w) as f32 / (h - 1).max(1) as f32).collect() };
    // haze: what is farther is lighter in its darkest channel, and has less of its own contrast
    let least = Plane { w, h, v: l.rgb.iter().map(|c| c[0].min(c[1]).min(c[2])).collect() };
    let dark = eroded(&least, 3).mean(3);
    let y = &l.y[0];
    let m = y.mean(4);
    // (the noise of a camera is no texture: a clear sky has it too)
    let grain = 1.6 * noise(y).powi(2);
    let texture = y.map(|v| v * v).mean(4).zip(&m, |a, b| (a - b * b - grain).max(0.0).sqrt());
    // (a clear sky is light and even too: what has some texture has to say it)
    let some: Vec<usize> = (0..w * h).filter(|i| texture.v[*i] > 0.004).collect();
    let of = |p: &Plane| some.iter().map(|i| p.v[*i]).collect::<Vec<f32>>();
    let (td, tt, tg) = (of(&dark), of(&texture), of(&ground));
    let wide = if some.len() * 8 > w * h { percentile(&td, 0.95) - percentile(&td, 0.05) } else { 0.0 };
    let says = ((wide - 0.1) / 0.2).clamp(0.0, 1.0) * (-2.6 * corr(&tt, &td)).clamp(0.0, 1.0) * (-2.6 * corr(&td, &tg)).clamp(0.0, 1.0);
    let (lo, hi) = (percentile(&dark.v, 0.05), percentile(&dark.v, 0.95));
    let near = dark.map(|d| 1.0 - ((d - lo) / (hi - lo).max(1e-3)).clamp(0.0, 1.0));
    let mut out = ground.zip(&near, |g, n| g * (1.0 - 0.9 * says) + n * 0.9 * says);
    // what stands on the ground is as near as its foot: what the system tells, and what differs in its colour
    let own = standing(l);
    for s in l.subjects.iter().chain(&own) {
        let there = |x: usize, y: usize| s.at([(x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32]);
        let rows: Vec<usize> = (0..h).filter(|y| (0..w).filter(|x| there(*x, *y) > 0.5).count() * 50 > w).collect();
        let Some(foot) = rows.last().copied() else { continue };
        let at = (foot as f32 / (h - 1).max(1) as f32).max(0.35);
        for i in 0..w * h {
            let k = there(i % w, i / w);
            out.v[i] += (at.max(out.v[i]) - out.v[i]) * k
        }
    }
    out
}
/// Places of one colour that stand out from what is around and could stand on the ground: neither most of the picture nor a speck, about as high as wide,
/// not cut off below. Brightness is left out: a thing is lit from one side.
fn standing(l: &Look) -> Vec<Mask> {
    let (w, h) = (l.w, l.h);
    let tone = |k: usize| Plane { w, h, v: l.rgb.iter().map(|c| c[k] / (c[0] + c[1] + c[2]).max(0.08)).collect() }.mean(1);
    let (a, b) = (tone(0), tone(1));
    // edges between neighbours, the weakest first; two places become one when what divides them is no more than what varies inside of either, and a little
    let mut edges: Vec<(f32, u32, u32)> = Vec::with_capacity(2 * w * h);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let d = |j: usize| (a.v[i] - a.v[j]).hypot(b.v[i] - b.v[j]);
            if x + 1 < w {
                edges.push((d(i + 1), i as u32, i as u32 + 1))
            }
            if y + 1 < h {
                edges.push((d(i + w), i as u32, (i + w) as u32))
            }
        }
    }
    edges.sort_by(|p, q| p.0.total_cmp(&q.0).then((p.1, p.2).cmp(&(q.1, q.2))));
    let mut up: Vec<u32> = (0..(w * h) as u32).collect();
    let (mut size, mut inner) = (vec![1f32; w * h], vec![0f32; w * h]);
    fn root(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize]
        }
        i
    }
    const K: f32 = 2.0;
    for (d, i, j) in edges {
        let (p, q) = (root(&mut up, i), root(&mut up, j));
        if p != q && d <= (inner[p as usize] + K / size[p as usize]).min(inner[q as usize] + K / size[q as usize]) {
            up[q as usize] = p;
            size[p as usize] += size[q as usize];
            inner[p as usize] = d
        }
    }
    let of: Vec<u32> = (0..(w * h) as u32).map(|i| root(&mut up, i)).collect();
    // what hangs together by a thread is two things: only places with two of their own on every side count
    let same = |i: usize, dx: i64, dy: i64| {
        let (x, y) = ((i % w) as i64 + dx, (i / w) as i64 + dy);
        x < 0 || y < 0 || x >= w as i64 || y >= h as i64 || of[y as usize * w + x as usize] == of[i]
    };
    let core: Vec<bool> = (0..w * h).map(|i| (-2..=2).all(|d| same(i, d, 0) && same(i, 0, d) && same(i, d, d) && same(i, d, -d))).collect();
    let mut part = vec![u32::MAX; w * h];
    for i in (0..w * h).filter(|i| core[*i]).collect::<Vec<_>>() {
        if part[i] != u32::MAX {
            continue;
        }
        let mut todo = vec![i];
        part[i] = i as u32;
        while let Some(k) = todo.pop() {
            let (x, y) = (k % w, k / w);
            for (u, v, ok) in [(x.wrapping_sub(1), y, x > 0), (x + 1, y, x + 1 < w), (x, y.wrapping_sub(1), y > 0), (x, y + 1, y + 1 < h)] {
                let n = if ok { v * w + u } else { continue };
                if core[n] && part[n] == u32::MAX && of[n] == of[i] {
                    part[n] = i as u32;
                    todo.push(n)
                }
            }
        }
    }
    // and grow again by what was taken
    for _ in 0..2 {
        let was = part.clone();
        for i in 0..w * h {
            if was[i] == u32::MAX {
                let (x, y) = (i % w, i / w);
                let near = [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)];
                if let Some(n) = near.into_iter().flatten().find(|n| was[*n] != u32::MAX && of[*n] == of[i]) {
                    part[i] = was[n]
                }
            }
        }
    }
    let of = part;
    let mut boxes: std::collections::BTreeMap<u32, [usize; 5]> = Default::default();
    for (i, r) in of.iter().enumerate().filter(|x| *x.1 != u32::MAX) {
        let (x, y) = (i % w, i / w);
        let e = boxes.entry(*r).or_insert([x, y, x, y, 0]);
        *e = [e[0].min(x), e[1].min(y), e[2].max(x), e[3].max(y), e[4] + 1]
    }
    let fits = |e: &[usize; 5]| {
        let (bw, bh, n) = (e[2] - e[0] + 1, e[3] - e[1] + 1, e[4]);
        n * 400 > w * h && n * 5 < w * h && bh * 5 > bw * 3 && n * 2 > bw * bh && e[3] + 2 < h
    };
    let found = boxes.iter().filter(|e| fits(e.1));
    found.map(|(r, _)| Mask { w: w as u32, h: h as u32, v: of.iter().map(|o| if o == r { 255 } else { 0 }).collect() }).collect()
}
fn eroded(p: &Plane, r: i64) -> Plane {
    let once = |p: &Plane, dx: i64, dy: i64| Plane {
        w: p.w,
        h: p.h,
        v: (0..p.v.len()).map(|i| (-r..=r).map(|k| p.at((i % p.w) as i64 + k * dx, (i / p.w) as i64 + k * dy)).fold(f32::MAX, f32::min)).collect(),
    };
    once(&once(p, 1, 0), 0, 1)
}
/// Cells to pixels: what is sure speaks for what is like it and not, and edges are those of the picture.
fn spread(l: &Look, f: &Flow, v: &[f32]) -> Plane {
    const R: i64 = 4;
    let colour: Vec<[f32; 3]> = (0..f.v.len())
        .map(|n| {
            let (x, y) = ((n % f.w * CELL + CELL / 2).min(l.w - 1), (n / f.w * CELL + CELL / 2).min(l.h - 1));
            l.rgb[y * l.w + x]
        })
        .collect();
    let smooth: Vec<f32> = (0..v.len())
        .into_par_iter()
        .map(|n| {
            let (cx, cy) = ((n % f.w) as i64, (n / f.w) as i64);
            let (mut s, mut k) = (0f32, 0f32);
            for j in -R..=R {
                for i in -R..=R {
                    let (x, y) = (cx + i, cy + j);
                    if x < 0 || y < 0 || x >= f.w as i64 || y >= f.h as i64 {
                        continue;
                    }
                    let m = y as usize * f.w + x as usize;
                    let d: f32 = (0..3).map(|c| (colour[m][c] - colour[n][c]).powi(2)).sum();
                    let g = (f.sure[m] + 0.02) * (-((i * i + j * j) as f32) / 6.0).exp() * (-d / 0.01).exp();
                    s += v[m] * g;
                    k += g
                }
            }
            s / k.max(1e-9)
        })
        .collect();
    let cells = Plane { w: f.w, h: f.h, v: smooth };
    let up = Plane { w: l.w, h: l.h, v: (0..l.w * l.h).map(|i| cells.linear(((i % l.w) as f32 + 0.5) / CELL as f32 - 0.5, ((i / l.w) as f32 + 0.5) / CELL as f32 - 0.5)).collect() };
    guided(&l.y[0], &up, 5, 1e-3)
}
/// 0..1 by what is nearly the least and nearly the most.
fn scaled(p: &Plane) -> Plane {
    let (lo, hi) = (percentile(&p.v, 0.02), percentile(&p.v, 0.98));
    p.map(|v| ((v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0))
}
/// What a picture says without those around it: how near what is in it looks, and how near it is by how it moves, with how much that says, 0..1.
struct Alone {
    still: Plane,
    moved: Plane,
    says: f32,
}
/// `at`: pictures by their frame.
fn alone<'a>(at: &dyn Fn(i64) -> Option<&'a Look>, i: i64) -> Option<Alone> {
    let l = at(i)?;
    let before = prior(l);
    let still = guided(&l.y[0], &before, 5, 1e-2);
    // the pair that moves enough to be seen and not so far that it is lost
    for k in [4, 2, 1] {
        let Some(o) = at(i + k).or_else(|| at(i - k)).filter(|o| (o.w, o.h) == (l.w, l.h)) else { continue };
        let mut f = flow(l, o);
        // what does not come back to where it went from is no motion
        let back = flow(o, l);
        for n in 0..f.v.len() {
            let v = f.v[n];
            let (r, _) = back.linear((n % f.w * CELL + CELL / 2) as f32 + v[0], (n / f.w * CELL + CELL / 2) as f32 + v[1]);
            f.sure[n] *= (-((v[0] + r[0]).powi(2) + (v[1] + r[1]).powi(2))).exp()
        }
        let far = percentile(&f.v.iter().map(|v| v[0].hypot(v[1])).collect::<Vec<_>>(), 0.9);
        if far > 12.0 && k > 1 {
            continue;
        }
        if let Some((v, says)) = parallax(&f, &before).filter(|x| x.1 > 0.0) {
            // (what hardly moves is mostly the noise of measuring it)
            return Some(Alone { moved: scaled(&spread(l, &f, &v)), still, says: says * says });
        }
        break;
    }
    Some(Alone { moved: still.clone(), still, says: 0.0 })
}
/// What has been gathered of a scene, by how it moves and by how it looks: how near, and how many pictures that is worth.
#[derive(Clone)]
struct Held {
    by: [(Plane, Plane); 2],
    /// Nothing of what was there before is there any more: another scene begins.
    new: bool,
    /// How much the first of them counts. It does not grow while a piece is gone through: what will be known at its end is known at its beginning.
    sure: Plane,
}
/// How far two maps go up and down together, -1 to 1, by what their places count.
fn alike(a: &Plane, b: &Plane, count: &[f32]) -> f32 {
    let sum = |f: &dyn Fn(usize) -> f32| (0..count.len()).map(|i| (f(i) * count[i]) as f64).sum::<f64>();
    let n = sum(&|_| 1.0).max(1e-9);
    let (ma, mb) = ((sum(&|i| a.v[i]) / n) as f32, (sum(&|i| b.v[i]) / n) as f32);
    let (ab, aa, bb) = (sum(&|i| (a.v[i] - ma) * (b.v[i] - mb)), sum(&|i| (a.v[i] - ma).powi(2)), sum(&|i| (b.v[i] - mb).powi(2)));
    if aa * bb > 0.0 { (ab / (aa * bb).sqrt()) as f32 } else { 0.0 }
}
/// How much is made of what so many pictures say of how things move.
fn sure(worth: f32) -> f32 {
    let t = ((worth - 0.7) / 4.3).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// No more than so many pictures of full worth.
const MOST: f32 = 24.0;
impl Held {
    fn new(s: &Alone, says: f32) -> Held {
        Held { by: [(s.moved.clone(), s.moved.map(|_| says)), (s.still.clone(), s.still.map(|_| 1.0))], new: true, sure: s.still.map(|_| sure(says)) }
    }
    /// Two guesses of one picture, each of every `STEP`th around it.
    fn with(&self, o: &Held) -> Held {
        let one = |k: usize| -> (Plane, Plane) {
            let ((a, wa), (b, wb)) = (&self.by[k], &o.by[k]);
            let near = (0..a.v.len()).map(|i| {
                let (x, y) = (wa.v[i], wb.v[i]);
                if x + y > 1e-6 { (a.v[i] * x + b.v[i] * y) / (x + y) } else { a.v[i] }
            });
            (Plane { w: a.w, h: a.h, v: near.collect() }, wa.zip(wb, |a, b| (a + b) * STEP as f32))
        };
        let by = [one(0), one(1)];
        Held { sure: by[0].1.map(sure), by, new: false }
    }
    /// The map: by how it moves as far as that is known, else by how it looks.
    fn map(&self) -> Plane {
        let [(m, _), (s, _)] = &self.by;
        Plane { w: m.w, h: m.h, v: (0..m.v.len()).map(|i| s.v[i] + (m.v[i] - s.v[i]) * self.sure.v[i]).collect() }
    }
}
/// The maps of before, moved to where things are now, and these go together by what they are worth; what does not look like what was there (something else
/// came out, or went there) begins anew. A picture in which nothing moves says nothing of how it moves: what was known of that stays.
fn steadied(now: &Alone, says: f32, was: &Held, then: &Look, l: &Look) -> Held {
    let (w0, h0) = (was.sure.w, was.sure.h);
    if (w0, h0, then.w, then.h) != (now.still.w, now.still.h, l.w, l.h) {
        return Held::new(now, says);
    }
    let f = flow(l, then);
    let n = now.still.v.len();
    let mut like = vec![0f32; n];
    let mut from = vec![[0f32; 2]; n];
    for i in 0..n {
        let (x, y) = ((i % w0) as f32, (i / w0) as f32);
        let (v, _) = f.linear(x, y);
        let (px, py) = (x + v[0], y + v[1]);
        from[i] = [px, py];
        let inside = px >= -0.5 && py >= -0.5 && px <= w0 as f32 - 0.5 && py <= h0 as f32 - 0.5;
        let off = l.soft[i].iter().zip(then.colour(px, py)).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        let t = ((off - 0.05) / 0.09).clamp(0.0, 1.0);
        like[i] = if inside { 1.0 - t * t * (3.0 - 2.0 * t) } else { 0.0 };
    }
    // nothing of it is there any more: another scene
    if like.iter().sum::<f32>() < 0.1 * n as f32 {
        return Held::new(now, says);
    }
    let one = |k: usize, now: &Plane, w: f32| -> (Plane, Plane) {
        let (near, worth) = &was.by[k];
        let moved = Plane { w: w0, h: h0, v: from.iter().map(|p| near.linear(p[0], p[1])).collect() };
        let kept = Plane { w: w0, h: h0, v: from.iter().map(|p| worth.linear(p[0], p[1])).collect() };
        if w <= 0.0 {
            return (moved, Plane { v: kept.v.iter().zip(&like).map(|(k, l)| k * l).collect(), ..kept });
        }
        let known: Vec<f32> = like.iter().zip(&kept.v).map(|(l, k)| l * k.min(1.0)).collect();
        // (which end of it is near is told wrong at times: what says the opposite of all that is known says nothing)
        let much = known.iter().sum::<f32>() / n as f32;
        let w = if k == 0 && much > 0.0 { w * (1.0 - much * (1.0 - (alike(now, &moved, &known) * 1.5).clamp(0.0, 1.0))) } else { w };
        if w <= 1e-6 {
            return (moved, kept);
        }
        let mut out = (now.clone(), kept);
        for i in 0..n {
            // (things differ the more the less the two are the same thing, also where they look alike)
            let k = out.1.v[i].min(MOST) * (1.0 - 0.015 * w.min(1.0)) * like[i] * (-((now.v[i] - moved.v[i]) / 0.45).powi(2)).exp();
            out.0.v[i] = (now.v[i] * w + moved.v[i] * k) / (w + k);
            out.1.v[i] = w + k
        }
        out
    };
    let by = [one(0, &now.moved, says), one(1, &now.still, 1.0)];
    let known = (0..n).map(|i| (was.sure.linear(from[i][0], from[i][1]) * like[i]).max(sure(by[0].1.v[i]))).collect();
    Held { by, new: false, sure: Plane { w: w0, h: h0, v: known } }
}
fn mask(p: &Plane) -> Mask {
    Mask { w: p.w as u32, h: p.h as u32, v: p.v.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect() }
}
/// A picture and what it says by itself.
struct Seen {
    look: Look,
    alone: Alone,
}
type All = std::collections::BTreeMap<i64, Seen>;
/// What is known of a scene at a frame, by the frames before it and those behind it: every fourth of them, and no piece in particular.
fn anchor(all: &All, at: i64) -> Option<Held> {
    let gather = |list: &mut dyn Iterator<Item = (&i64, &Seen)>, own: bool| -> Option<Held> {
        let mut last: Option<(Held, &Seen)> = None;
        for (i, s) in list.filter(|(i, _)| *i % STEP == 0 || **i == at) {
            // (the frame itself is in both lists, and says no more than others do)
            let says = if *i == at && !own { 0.0 } else { s.alone.says };
            let held = match &last {
                Some((was, then)) => steadied(&s.alone, says, was, &then.look, &s.look),
                None => Held::new(&s.alone, says),
            };
            last = Some((held, s))
        }
        last.map(|l| l.0)
    };
    let (a, b) = (gather(&mut all.range(at - AROUND..=at), at % STEP == 0)?, gather(&mut all.range(at..=at + AROUND).rev(), false)?);
    Some(if a.sure.v.len() == b.sure.v.len() { a.with(&b) } else { a })
}
/// The maps of frames `first..=last`, of which `all` has what is around them. Where a piece ends it is what is known of the scene there, and where the next one
/// begins that is the same: between them what was known at its beginning and what will be known at its end go over into each other. Where there is a cut the two
/// scenes know nothing of each other: what is known of the one is gathered to its last frame, and goes back from there.
fn piece(all: &All, first: i64, last: i64, each: &mut dyn FnMut(f64) -> Result<()>) -> Result<Vec<(i64, Mask)>> {
    let list: Vec<(i64, &Seen)> = all.range(first..=last + 1).map(|(i, s)| (*i, s)).collect();
    let (Some(a), Some(b)) = (list.first(), list.last()) else { return Ok(vec![]) };
    let (Some(from), Some(to)) = (anchor(all, a.0), anchor(all, b.0)) else { return Ok(vec![]) };
    let n = list.len();
    let mut on = vec![from];
    for k in 1..n {
        each(0.5 * k as f64 / n as f64)?;
        on.push(steadied(&list[k].1.alone, list[k].1.alone.says, &on[k - 1], &list[k - 1].1.look, &list[k].1.look))
    }
    // (the first frame of the scene that is gone through)
    let begins = |k: usize| (1..=k).rev().find(|j| on[*j].new).unwrap_or(0);
    let (mut back, mut out) = (to, vec![]);
    for k in (0..n).rev() {
        each(1.0 - 0.5 * k as f64 / n as f64)?;
        if k + 1 < n {
            back = if on[k + 1].new { on[k].clone() } else { steadied(&list[k].1.alone, list[k].1.alone.says, &back, &list[k + 1].1.look, &list[k].1.look) }
        }
        if list[k].0 <= last {
            // (of a scene that begins within the piece what is gathered from behind is all of it)
            let s = if begins(k) > 0 { 1.0 } else { k as f32 / (n - 1).max(1) as f32 };
            let (a, b) = (on[k].map(), back.map());
            let m = if a.v.len() == b.v.len() { a.zip(&b, |a, b| a * (1.0 - s) + b * s) } else { a };
            out.push((list[k].0, mask(&m)))
        }
    }
    out.reverse();
    Ok(out)
}
/// Looks at pictures as they come, and keeps of them what a piece needs: each one of it, every fourth around it.
struct Looking {
    first: i64,
    last: i64,
    /// The last ones: a picture is looked at when the fourth one behind it is there.
    window: std::collections::VecDeque<(i64, Look)>,
    done: i64,
    all: All,
}
impl Looking {
    fn new(first: i64, last: i64) -> Looking {
        Looking { first, last, window: Default::default(), done: i64::MIN, all: All::new() }
    }
    fn wanted(&self, i: i64) -> bool {
        (self.first..=self.last + 1).contains(&i) || i % STEP == 0
    }
    /// All that can be told of pictures up to frame `upto`.
    fn tell(&mut self, upto: i64) {
        let list: Vec<i64> = self.window.iter().map(|w| w.0).filter(|i| *i > self.done && *i <= upto).collect();
        for i in list {
            self.done = i;
            if !self.wanted(i) {
                continue;
            }
            let w = &self.window;
            let Some(alone) = alone(&|k| w.iter().find(|w| w.0 == k).map(|w| &w.1), i) else { continue };
            if let Some(l) = self.window.iter().find(|w| w.0 == i) {
                self.all.insert(i, Seen { look: l.1.kept(), alone });
            }
        }
    }
    fn push(&mut self, i: i64, l: Look) {
        self.window.push_back((i, l));
        self.tell(i - STEP);
        while self.window.len() > 2 * STEP as usize + 1 {
            self.window.pop_front();
        }
    }
    fn finish(mut self) -> All {
        self.tell(i64::MAX);
        self.all
    }
}
/// Maps of consecutive pictures of one size, 255 what is nearest: as `guess` makes them, piece by piece, of a recording that is these pictures.
pub fn maps(pictures: &[Picture]) -> Vec<Mask> {
    let end = pictures.len() as i64 - 1;
    let mut out = vec![];
    for k in 0..=end / crate::mask::PIECE {
        let (first, last) = (k * crate::mask::PIECE, ((k + 1) * crate::mask::PIECE - 1).min(end));
        let mut l = Looking::new(first, last);
        for i in around(first, last, end) {
            l.push(i, Look::of(&pictures[i as usize], vec![]))
        }
        out.extend(piece(&l.finish(), first, last, &mut |_| Ok(())).unwrap_or_default().into_iter().map(|m| m.1))
    }
    out
}
/// Frames that are looked at for a piece.
fn around(first: i64, last: i64, end: i64) -> std::ops::RangeInclusive<i64> {
    (first - AROUND).max(0)..=(last + 1 + AROUND + STEP).min(end)
}
/// The depth of frames `first..=last`, guessed. `view` must be a display view.
pub fn guess(src: &Arc<dyn VideoSource>, media: u64, stream: u32, first: i64, last: i64, view: View, ctl: &Ctl) -> Result<MaskTrack> {
    let end = src.frame_count() - 1;
    ensure!(first <= last && first >= 0 && first <= end, "frames {first} to {last} are not in the media");
    let look = around(first, last, end);
    let n = (look.end() - look.start() + 1) as f64;
    let (mut l, mut held, mut seen): (Looking, Vec<Mask>, i64) = (Looking::new(first, last.min(end)), vec![], i64::MIN);
    read(src, Order::new(*look.start(), *look.end()), &Want::picture(SIZE, view), ctl, |f| {
        let p = f.picture.context("no picture")?;
        // who and what stands out (what the system makes of it: nothing depends on its being there). The same frames are asked about whatever piece they are in
        let group = f.index.div_euclid(STEP);
        if group != seen {
            seen = group;
            let found = apple::instance_masks(&p, Instances::Foreground).unwrap_or_default();
            held = found.iter().map(|m| Mask::of(m, p.w, p.h)).filter(|m| m.area() > 2e-3 && m.area() < 0.6).collect()
        }
        l.push(f.index, Look::of(&p, held.clone()));
        (ctl.progress)(0.7 * (f.index - look.start()) as f64 / n);
        Ok(true)
    })?;
    let all = l.finish();
    ensure!(!all.is_empty(), "no frame could be read");
    let maps = piece(&all, first, last.min(end), &mut |p| {
        ctl.check()?;
        (ctl.progress)(0.7 + 0.3 * p);
        Ok(())
    })?;
    let one = maps.first().context("no frame could be read")?;
    let mut t = MaskTrack::new(media, stream, Subject::GuessedDepth, 1, first, one.1.w, one.1.h);
    // a frame that could not be read has the map of the one before
    let mut k = 0;
    for i in first..=last.min(end) {
        while k + 1 < maps.len() && maps[k + 1].0 <= i {
            k += 1
        }
        t.push(&maps[k].1)
    }
    Ok(t)
}
