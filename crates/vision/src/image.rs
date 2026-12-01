//! Working pictures: 16-bit luma with a pyramid, sub-pixel patches, corners.
use crate::geom::P2;
use rayon::prelude::*;

/// Single-channel picture of code values, 65535 = 1.0. Continuous coordinates put the center of the first pixel at (0.5, 0.5).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u16>,
}
impl Gray {
    pub fn new(w: usize, h: usize, px: Vec<u16>) -> Gray {
        assert_eq!(px.len(), w * h, "picture size mismatch");
        Gray { w, h, px }
    }
    /// `f` is called with continuous pixel centers and returns 0..1.
    pub fn from_fn(w: usize, h: usize, f: impl Fn(f64, f64) -> f64 + Sync) -> Gray {
        let mut px = vec![0u16; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, p) in row.iter_mut().enumerate() {
                *p = (f(x as f64 + 0.5, y as f64 + 0.5).clamp(0.0, 1.0) * 65535.0).round() as u16;
            }
        });
        Gray { w, h, px }
    }
    pub fn row(&self, y: usize) -> &[u16] {
        &self.px[y * self.w..(y + 1) * self.w]
    }
    /// 0..1, clamped to the edge.
    pub fn at(&self, x: i64, y: i64) -> f32 {
        self.px[y.clamp(0, self.h as i64 - 1) as usize * self.w + x.clamp(0, self.w as i64 - 1) as usize] as f32 / 65535.0
    }
    /// Half size: binomial (1 3 3 1)/8 in both directions, so that continuous coordinates scale by exactly 2. Mirrored by `frames.metal`.
    pub fn half(&self) -> Gray {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut px = vec![0u16; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
            let rows: [&[u16]; 4] = std::array::from_fn(|k| self.row((2 * y + k).saturating_sub(1).min(self.h - 1)));
            let sum = |x: usize| rows[0][x] as u32 + 3 * (rows[1][x] as u32 + rows[2][x] as u32) + rows[3][x] as u32;
            for (x, o) in out.iter_mut().enumerate() {
                let c: [usize; 4] = std::array::from_fn(|k| (2 * x + k).saturating_sub(1).min(self.w - 1));
                *o = ((sum(c[0]) + 3 * (sum(c[1]) + sum(c[2])) + sum(c[3]) + 32) >> 6) as u16;
            }
        });
        Gray { w, h, px }
    }
}

/// Level k is the picture at 1/2^k.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pyramid {
    pub levels: Vec<Gray>,
}
impl Pyramid {
    pub fn build(g: Gray, levels: usize) -> Pyramid {
        let mut v = vec![g];
        while v.len() < levels && v.last().unwrap().w >= 32 && v.last().unwrap().h >= 32 {
            let n = v.last().unwrap().half();
            v.push(n);
        }
        Pyramid { levels: v }
    }
    pub fn w(&self) -> usize {
        self.levels[0].w
    }
    pub fn h(&self) -> usize {
        self.levels[0].h
    }
}

// ------------------------------------------------------------------ patches
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Interp {
    Linear,
    /// Six-point Lagrange: no visible sub-pixel bias up to detail of four pixels per cycle.
    Fine,
}
/// Weights of the samples at -2..=3 for a position t in 0..1.
fn lagrange6(t: f32) -> [f32; 6] {
    let d: [f32; 6] = std::array::from_fn(|k| t + 2.0 - k as f32);
    const N: [f32; 6] = [-1.0 / 120.0, 1.0 / 24.0, -1.0 / 12.0, 1.0 / 12.0, -1.0 / 24.0, 1.0 / 120.0];
    std::array::from_fn(|i| (0..6).filter(|k| *k != i).map(|k| d[k]).product::<f32>() * N[i])
}
/// Reused buffers of the patch samplers.
#[derive(Default, Clone)]
pub struct Scratch {
    rows: Vec<f32>,
    line: Vec<f32>,
}
/// Square patch of side 2 r + 1 whose middle sample lies at `c` (continuous pixels).
pub fn patch_shift(img: &Gray, c: P2, r: usize, how: Interp, s: &mut Scratch, out: &mut Vec<f32>) {
    let n = 2 * r + 1;
    out.resize(n * n, 0.0);
    let (x0, y0) = (c[0] - 0.5 - r as f64, c[1] - 0.5 - r as f64);
    let (ix, iy) = (x0.floor() as i64, y0.floor() as i64);
    let (fx, fy) = ((x0 - ix as f64) as f32, (y0 - iy as f64) as f32);
    let (lead, taps) = if how == Interp::Fine { (2i64, 6usize) } else { (0, 2) };
    let (wx, wy) = if how == Interp::Fine {
        (lagrange6(fx), lagrange6(fy))
    } else {
        ([1.0 - fx, fx, 0.0, 0.0, 0.0, 0.0], [1.0 - fy, fy, 0.0, 0.0, 0.0, 0.0])
    };
    let (m, rows) = (n + taps - 1, n + taps - 1);
    s.rows.resize(n * rows, 0.0);
    s.line.resize(m, 0.0);
    let sx = ix - lead;
    let safe = sx >= 0 && sx + m as i64 <= img.w as i64;
    for j in 0..rows {
        let y = (iy - lead + j as i64).clamp(0, img.h as i64 - 1) as usize;
        let row = img.row(y);
        if safe {
            for (d, v) in s.line.iter_mut().zip(&row[sx as usize..sx as usize + m]) {
                *d = *v as f32 * (1.0 / 65535.0);
            }
        } else {
            for (i, d) in s.line.iter_mut().enumerate() {
                *d = row[(sx + i as i64).clamp(0, img.w as i64 - 1) as usize] as f32 * (1.0 / 65535.0);
            }
        }
        let o = &mut s.rows[j * n..(j + 1) * n];
        if taps == 6 {
            for (i, d) in o.iter_mut().enumerate() {
                let l = &s.line[i..i + 6];
                *d = l[0] * wx[0] + l[1] * wx[1] + l[2] * wx[2] + l[3] * wx[3] + l[4] * wx[4] + l[5] * wx[5];
            }
        } else {
            for (i, d) in o.iter_mut().enumerate() {
                let l = &s.line[i..i + 2];
                *d = l[0] * wx[0] + l[1] * wx[1];
            }
        }
    }
    for j in 0..n {
        let o = &mut out[j * n..(j + 1) * n];
        if taps == 6 {
            let src = &s.rows[j * n..(j + 6) * n];
            let (a, b, c) = (&src[..n], &src[n..2 * n], &src[2 * n..3 * n]);
            let (d, e, f) = (&src[3 * n..4 * n], &src[4 * n..5 * n], &src[5 * n..]);
            for i in 0..n {
                o[i] = a[i] * wy[0] + b[i] * wy[1] + c[i] * wy[2] + d[i] * wy[3] + e[i] * wy[4] + f[i] * wy[5];
            }
        } else {
            let (a, rest) = s.rows[j * n..].split_at(n);
            let b = &rest[..n];
            for i in 0..n {
                o[i] = a[i] * wy[0] + b[i] * wy[1];
            }
        }
    }
}
/// Patch sampled through a linear map: sample (i, j) lies at c + a (i - r, j - r). `Interp::Fine`.
pub fn patch_affine(img: &Gray, c: P2, a: [f64; 4], r: usize, out: &mut Vec<f32>) {
    let n = 2 * r + 1;
    out.clear();
    out.reserve(n * n);
    let rf = r as f64;
    // the whole footprint is inside when its corners are
    let reach = [(a[0].abs() + a[1].abs()) * rf, (a[2].abs() + a[3].abs()) * rf];
    let safe =
        c[0] - reach[0] >= 3.5 && c[1] - reach[1] >= 3.5 && c[0] + reach[0] < img.w as f64 - 4.0 && c[1] + reach[1] < img.h as f64 - 4.0;
    for j in 0..n {
        let v = j as f64 - rf;
        for i in 0..n {
            let u = i as f64 - rf;
            let (x, y) = (c[0] - 0.5 + a[0] * u + a[1] * v, c[1] - 0.5 + a[2] * u + a[3] * v);
            let (ix, iy) = (x.floor(), y.floor());
            let (wx, wy) = (lagrange6((x - ix) as f32), lagrange6((y - iy) as f32));
            let (ix, iy) = (ix as i64 - 2, iy as i64 - 2);
            let mut s = 0.0f32;
            if safe {
                for k in 0..6 {
                    let o = (iy as usize + k) * img.w + ix as usize;
                    let p = &img.px[o..o + 6];
                    s += wy[k]
                        * (p[0] as f32 * wx[0]
                            + p[1] as f32 * wx[1]
                            + p[2] as f32 * wx[2]
                            + p[3] as f32 * wx[3]
                            + p[4] as f32 * wx[4]
                            + p[5] as f32 * wx[5]);
                }
                out.push(s * (1.0 / 65535.0));
            } else {
                for k in 0..6 {
                    s += wy[k] * (0..6).map(|q| img.at(ix + q as i64, iy + k as i64) * wx[q]).sum::<f32>();
                }
                out.push(s);
            }
        }
    }
}
/// Share of a patch that lies inside the picture.
pub fn coverage(img: &Gray, c: P2, r: f64) -> f64 {
    let span = |c: f64, n: usize| ((c + r).min(n as f64) - (c - r).max(0.0)).max(0.0) / (2.0 * r);
    span(c[0], img.w) * span(c[1], img.h)
}

// ------------------------------------------------------------------ corners
#[derive(Copy, Clone, Debug)]
pub struct Corner {
    /// Continuous pixels.
    pub p: P2,
    /// Smaller eigenvalue of the mean gradient covariance, (value per pixel)^2.
    pub score: f32,
}
#[derive(Copy, Clone, Debug)]
pub struct CornerOptions {
    pub max: usize,
    /// Pixels between corners.
    pub spacing: f64,
    /// The picture is divided into cells of this size; each cell gets an equal share of the corners.
    pub cell: f64,
    /// Corners weaker than this (value per pixel)^2 are noise.
    pub floor: f32,
}
impl Default for CornerOptions {
    fn default() -> Self {
        CornerOptions { max: 250, spacing: 8.0, cell: 64.0, floor: 1.5e-6 }
    }
}
/// Well-textured points inside `area` = [x0, y0, x1, y1] for which `keep` holds, spread evenly, strongest first within each cell.
pub fn corners(img: &Gray, area: [f64; 4], keep: impl Fn(P2) -> bool + Sync, o: &CornerOptions) -> Vec<Corner> {
    const R: usize = 3;
    let m = R + 2;
    let x0 = (area[0].floor().max(0.0) as usize).max(m);
    let y0 = (area[1].floor().max(0.0) as usize).max(m);
    let x1 = (area[2].ceil().max(0.0) as usize).min(img.w.saturating_sub(m));
    let y1 = (area[3].ceil().max(0.0) as usize).min(img.h.saturating_sub(m));
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return vec![];
    }
    let (w, h) = (x1 - x0, y1 - y0);
    // structure tensor summed over a (2 R + 1) square, one output row at a time
    let mut score = vec![0f32; w * h];
    score.par_chunks_mut(w * 16).enumerate().for_each(|(block, out)| {
        let first = y0 + block * 16;
        let rows = out.len() / w;
        let span = w + 2 * R;
        let gradient = |y: usize, into: &mut Vec<[f32; 3]>| {
            into.clear();
            let (a, b, c) = (img.row(y - 1), img.row(y), img.row(y + 1));
            for x in x0 - R..x0 - R + span {
                let gx = (b[x + 1] as f32 - b[x - 1] as f32) * (0.5 / 65535.0);
                let gy = (c[x] as f32 - a[x] as f32) * (0.5 / 65535.0);
                into.push([gx * gx, gx * gy, gy * gy]);
            }
        };
        let mut ring: Vec<Vec<[f32; 3]>> = vec![Vec::new(); 2 * R + 1];
        for k in 0..2 * R {
            gradient(first - R + k, &mut ring[k]);
        }
        let mut column = vec![[0f32; 3]; span];
        for j in 0..rows {
            gradient(first + j + R, &mut ring[(j + 2 * R) % (2 * R + 1)]);
            for (x, c) in column.iter_mut().enumerate() {
                *c = ring.iter().fold([0.0; 3], |a, r| [a[0] + r[x][0], a[1] + r[x][1], a[2] + r[x][2]]);
            }
            let o = &mut out[j * w..(j + 1) * w];
            let norm = 1.0 / ((2 * R + 1) * (2 * R + 1)) as f32;
            for x in 0..w {
                let s = column[x..x + 2 * R + 1].iter().fold([0.0f32; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]);
                let (a, b, c) = (s[0] * norm, s[1] * norm, s[2] * norm);
                o[x] = 0.5 * (a + c - ((a - c) * (a - c) + 4.0 * b * b).sqrt());
            }
        }
    });
    // local maxima
    let mut found: Vec<(f32, usize, usize)> = (1..h - 1)
        .into_par_iter()
        .flat_map_iter(|y| {
            let (a, b, c) = (&score[(y - 1) * w..y * w], &score[y * w..(y + 1) * w], &score[(y + 1) * w..(y + 2) * w]);
            (1..w - 1)
                .filter(move |x| {
                    let (x, v) = (*x, b[*x]);
                    v > o.floor
                        && v > b[x - 1]
                        && v >= b[x + 1]
                        && v > a[x - 1]
                        && v > a[x]
                        && v > a[x + 1]
                        && v >= c[x - 1]
                        && v >= c[x]
                        && v >= c[x + 1]
                })
                .map(move |x| (b[x], x, y))
                .collect::<Vec<_>>()
        })
        .collect();
    found.retain(|(_, x, y)| keep([(x0 + x) as f64 + 0.5, (y0 + y) as f64 + 0.5]));
    if found.is_empty() {
        return vec![];
    }
    // weak corners next to strong ones add nothing: relative floor from the typical strength
    let mut s: Vec<f32> = found.iter().map(|f| f.0).collect();
    let k = s.len() * 9 / 10;
    let strong = *s.select_nth_unstable_by(k, f32::total_cmp).1;
    found.retain(|f| f.0 > strong * 0.01);
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.2.cmp(&b.2)).then(a.1.cmp(&b.1)));
    let (cols, rows) = ((w as f64 / o.cell).ceil().max(1.0) as usize, (h as f64 / o.cell).ceil().max(1.0) as usize);
    let mut cells: Vec<Vec<(f32, usize, usize)>> = vec![vec![]; cols * rows];
    for f in found {
        let c = (f.1 as f64 / o.cell) as usize + (f.2 as f64 / o.cell) as usize * cols;
        cells[c].push(f);
    }
    // round robin over the cells keeps the cloud spread out
    let (mut out, mut taken): (Vec<Corner>, Grid) = (vec![], Grid::new(o.spacing));
    let mut cursor = vec![0usize; cells.len()];
    loop {
        let mut any = false;
        for (c, list) in cells.iter().enumerate() {
            while cursor[c] < list.len() {
                let (score, x, y) = list[cursor[c]];
                cursor[c] += 1;
                let p = [(x0 + x) as f64 + 0.5, (y0 + y) as f64 + 0.5];
                if taken.free(p) {
                    taken.add(p);
                    out.push(Corner { p, score });
                    any = true;
                    break;
                }
            }
            if out.len() >= o.max {
                return out;
            }
        }
        if !any {
            return out;
        }
    }
}
/// Points hashed by cell for minimum-distance tests.
pub struct Grid {
    d: f64,
    map: std::collections::HashMap<(i64, i64), Vec<P2>>,
}
impl Grid {
    pub fn new(d: f64) -> Grid {
        Grid { d: d.max(1e-9), map: Default::default() }
    }
    fn key(&self, p: P2) -> (i64, i64) {
        ((p[0] / self.d).floor() as i64, (p[1] / self.d).floor() as i64)
    }
    pub fn add(&mut self, p: P2) {
        let k = self.key(p);
        self.map.entry(k).or_default().push(p);
    }
    /// No point closer than the spacing.
    pub fn free(&self, p: P2) -> bool {
        let k = self.key(p);
        (-1..=1).all(|y| {
            (-1..=1).all(|x| self.map.get(&(k.0 + x, k.1 + y)).is_none_or(|v| v.iter().all(|q| crate::geom::dist(*q, p) >= self.d)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wave(x: f64, y: f64) -> f64 {
        0.5 + 0.2 * (x * 0.23 + 0.4).sin() * (y * 0.19).cos() + 0.15 * (x * 0.11 - y * 0.17).sin()
    }
    #[test]
    fn pyramid_scales_coordinates_by_exactly_two() {
        let g = Gray::from_fn(256, 200, |x, y| x / 512.0 + y / 800.0);
        let h = g.half();
        assert_eq!((h.w, h.h), (128, 100));
        // a ramp stays the same ramp: pixel (i, j) of the half picture has its center at 2 (i + 0.5)
        for (x, y) in [(10, 10), (64, 50), (100, 90)] {
            let want = (2.0 * (x as f64 + 0.5)) / 512.0 + 2.0 * (y as f64 + 0.5) / 800.0;
            assert!((h.at(x, y) as f64 - want).abs() < 3e-5);
        }
        assert_eq!(Pyramid::build(g, 5).levels.len(), 4);
    }
    #[test]
    fn samplers_agree_with_the_signal() {
        let g = Gray::from_fn(160, 120, wave);
        let (mut s, mut out) = (Scratch::default(), vec![]);
        let c = [70.37, 55.81];
        for (how, tol) in [(Interp::Linear, 4e-3), (Interp::Fine, 1e-4)] {
            patch_shift(&g, c, 8, how, &mut s, &mut out);
            for j in 0..17 {
                for i in 0..17 {
                    let want = wave(c[0] + i as f64 - 8.0, c[1] + j as f64 - 8.0);
                    assert!((out[j * 17 + i] as f64 - want).abs() < tol, "{how:?}");
                }
            }
        }
        let a = [0.9, -0.3, 0.25, 1.1];
        patch_affine(&g, c, a, 8, &mut out);
        for j in 0..17 {
            for i in 0..17 {
                let (u, v) = (i as f64 - 8.0, j as f64 - 8.0);
                assert!((out[j * 17 + i] as f64 - wave(c[0] + a[0] * u + a[1] * v, c[1] + a[2] * u + a[3] * v)).abs() < 1e-4);
            }
        }
        // at the border the samplers clamp instead of reading outside
        patch_shift(&g, [0.2, 119.9], 8, Interp::Fine, &mut s, &mut out);
        patch_affine(&g, [159.0, 0.0], a, 8, &mut out);
        assert!(out.iter().all(|v| v.is_finite()));
        assert!((coverage(&g, [0.0, 60.0], 10.0) - 0.5).abs() < 1e-9);
    }
    #[test]
    fn corners_are_spread_and_deterministic() {
        let g = Gray::from_fn(640, 360, |x, y| if ((x / 20.0) as i64 + (y / 20.0) as i64) % 2 == 0 { 0.8 } else { 0.2 });
        let o = CornerOptions { max: 200, spacing: 6.0, ..Default::default() };
        let c = corners(&g, [0.0, 0.0, 640.0, 360.0], |p| p[0] > 100.0, &o);
        assert_eq!(c.len(), 200);
        assert!(c.iter().all(|c| c.p[0] > 100.0));
        // checker crossings, within the flat top of the box filter
        assert!(c.iter().all(|c| {
            let d = |v: f64| {
                let m = v.rem_euclid(20.0);
                m.min(20.0 - m)
            };
            d(c.p[0]) < 4.0 && d(c.p[1]) < 4.0
        }));
        let quadrant = |a: bool, b: bool| c.iter().filter(|c| (c.p[0] > 370.0) == a && (c.p[1] > 180.0) == b).count();
        for (a, b) in [(false, false), (false, true), (true, false), (true, true)] {
            assert!(quadrant(a, b) > 35);
        }
        let again = corners(&g, [0.0, 0.0, 640.0, 360.0], |p| p[0] > 100.0, &o);
        assert!(c.iter().zip(&again).all(|(a, b)| a.p == b.p));
        assert!(corners(&Gray::from_fn(100, 100, |_, _| 0.5), [0.0, 0.0, 100.0, 100.0], |_| true, &o).is_empty());
    }
}
