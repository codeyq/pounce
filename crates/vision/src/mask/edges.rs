//! The edge of a mask laid onto the edges of a picture, where the colours say where it is: a colour guided filter (He, Sun, Tang, "Guided image filtering", PAMI 35
//! (2013)) whose coefficients are found in a smaller picture (He, Sun, "Fast guided filter", arXiv:1505.00996, 2015). Black hair before a black wall has no edge in the
//! picture: there the filter would blur the mask over as much as it looks at, so that in every window only as much of it counts as the colours say of the mask.
use crate::frames::Picture;
use rayon::prelude::*;

/// What colours have to differ by at the least.
const EPS: f32 = 1.2e-4;
/// The share of what changes in the mask that the colours have to say before they are believed, and from where on they are believed wholly.
const SAYS: (f32, f32) = (0.25, 0.65);

/// So many rows have a sum of their own down the columns: each piece of them begins with one.
const PIECE: usize = 64;
/// The means over squares of 2r+1 around every place of a picture of `w` by `h`, of what there is of it, made row by row as its rows come: along the
/// rows, then down the columns, with the sums in the order that a whole picture of them would have. No more is kept than the rows that a square has.
struct Means<const C: usize> {
    w: usize,
    h: usize,
    r: usize,
    /// The means along the rows, 2r+2 of them, row y at y modulo that.
    rows: Vec<[f32; C]>,
    sum: Vec<[f32; C]>,
    /// The row that comes next, and the one whose means are next.
    next: usize,
    at: usize,
}
impl<const C: usize> Means<C> {
    /// The means from row `at` on (where a piece begins); the first row that has to come is `next`.
    fn new(w: usize, h: usize, r: usize, at: usize) -> Means<C> {
        Means { w, h, r, rows: vec![[0.0; C]; w * (2 * r + 2)], sum: vec![[0.0; C]; w], next: at.saturating_sub(r), at }
    }
    /// The next row comes.
    fn come(&mut self, v: &[[f32; C]]) {
        let (w, r, k) = (self.w, self.r, self.next % (2 * self.r + 2));
        let o = &mut self.rows[k * w..][..w];
        let mut s = [0f32; C];
        v[..r.min(w)].iter().for_each(|x| (0..C).for_each(|c| s[c] += x[c]));
        // (from where a square lies wholly on the row to where it does not any more, each place gives one and takes one)
        let (from, to) = ((r + 1).min(w), w.saturating_sub(r).max((r + 1).min(w)));
        let edge = |s: &mut [f32; C], o: &mut [[f32; C]], x: usize| {
            if x + r < w {
                (0..C).for_each(|c| s[c] += v[x + r][c])
            }
            if x > r {
                (0..C).for_each(|c| s[c] -= v[x - r - 1][c])
            }
            let n = ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f32;
            o[x] = s.map(|s| s / n)
        };
        (0..from).for_each(|x| edge(&mut s, o, x));
        if to > from {
            let n = (2 * r + 1) as f32;
            for ((o, a), b) in o[from..to].iter_mut().zip(&v[from + r..]).zip(v) {
                // (one thing at a time for all of them: so they are added side by side)
                (0..C).for_each(|c| s[c] += a[c]);
                (0..C).for_each(|c| s[c] -= b[c]);
                *o = s.map(|s| s / n)
            }
        }
        (to..w).for_each(|x| edge(&mut s, o, x));
        self.next += 1
    }
    /// The sums down the columns of the next row whose squares have all come, and what each is to be divided by for its mean; and which row it is.
    fn made(&mut self) -> Option<(usize, &[[f32; C]], f32)> {
        let (w, h, r, y, size) = (self.w, self.h, self.r, self.at, 2 * self.r + 2);
        if y >= h || self.next < h.min(y + r + 1) {
            return None;
        }
        let row = |y: usize| &self.rows[y % size * w..][..w];
        let add = |s: &mut [[f32; C]], v: &[[f32; C]]| s.iter_mut().zip(v).for_each(|(s, v)| (0..C).for_each(|c| s[c] += v[c]));
        let first = y % PIECE == 0;
        if first {
            self.sum.fill([0.0; C]);
            (y.saturating_sub(r)..(y + r).min(h)).for_each(|y| add(&mut self.sum, row(y)))
        }
        match (y + r < h, !first && y > r) {
            (true, true) => self.sum.iter_mut().zip(row(y + r)).zip(row(y - r - 1)).for_each(|((s, a), b)| {
                (0..C).for_each(|c| s[c] += a[c]);
                (0..C).for_each(|c| s[c] -= b[c])
            }),
            (true, false) => add(&mut self.sum, row(y + r)),
            (false, true) => self.sum.iter_mut().zip(row(y - r - 1)).for_each(|(s, b)| (0..C).for_each(|c| s[c] -= b[c])),
            (false, false) => {}
        }
        self.at += 1;
        Some((y, &self.sum, ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as f32))
    }
}
/// Places of a row that are worked on at once.
const LANES: usize = 16;
/// Of the means around some places (`m`: colour, mask, and the products of both), divided by `n`: how the mask goes with the colours there (what each
/// colour adds, and a constant), as much as the colours say of it, and how much that is.
#[inline(always)]
fn told(m: &[[f32; 16]], n: f32, o: &mut [[f32; 8]]) {
    for (m, o) in m.chunks(LANES).zip(o.chunks_mut(LANES)) {
        let mut a = [[0f32; LANES]; 14];
        for (j, m) in m.iter().enumerate() {
            (0..14).for_each(|c| a[c][j] = m[c])
        }
        let mut t = [[0f32; LANES]; 5];
        for j in 0..LANES {
            let m: [f32; 14] = std::array::from_fn(|c| a[c][j] / n);
            let [mr, mg, mb, mp] = [m[0], m[1], m[2], m[3]];
            let cp = [m[4] - mr * mp, m[5] - mg * mp, m[6] - mb * mp];
            let (rr, rg, rb) = (m[7] - mr * mr + EPS, m[8] - mr * mg, m[9] - mr * mb);
            let (gg, gb, bb) = (m[10] - mg * mg + EPS, m[11] - mg * mb, m[12] - mb * mb + EPS);
            let i = [gg * bb - gb * gb, gb * rb - rg * bb, rg * gb - gg * rb, rr * bb - rb * rb, rb * rg - rr * gb, rr * gg - rg * rg];
            let det = (rr * i[0] + rg * i[1] + rb * i[2]).max(1e-13);
            let a = [(i[0] * cp[0] + i[1] * cp[1] + i[2] * cp[2]) / det, (i[1] * cp[0] + i[3] * cp[1] + i[4] * cp[2]) / det, (i[2] * cp[0] + i[4] * cp[1] + i[5] * cp[2]) / det];
            let says = (a[0] * cp[0] + a[1] * cp[1] + a[2] * cp[2]) / (m[13] - mp * mp).max(1e-4);
            let s = super::parts::smooth(SAYS.0, SAYS.1, says);
            (t[0][j], t[1][j], t[2][j], t[3][j], t[4][j]) = (a[0] * s, a[1] * s, a[2] * s, (mp - a[0] * mr - a[1] * mg - a[2] * mb) * s, s)
        }
        for (j, o) in o.iter_mut().enumerate() {
            (0..5).for_each(|c| o[c] = t[c][j])
        }
    }
}
/// `m` (0 to 1 at every pixel of `p`) with its edges where those of the picture are, no farther than `r` pixels away.
pub(super) fn laid(p: &Picture, m: &[f32], r: f32) -> Vec<f32> {
    // (where there is something of it, and as far around as the filter looks)
    let (pw, ph) = (p.w as usize, p.h as usize);
    let edge = (r * 2.5).ceil() as usize + 2;
    let some = |v: &[f32]| v.iter().any(|v| *v > 0.01);
    let Some(y0) = (0..ph).find(|y| some(&m[y * pw..][..pw])) else { return vec![0.0; pw * ph] };
    let y1 = (0..ph).rfind(|y| some(&m[y * pw..][..pw])).unwrap_or(y0);
    let (x0, x1) = m[y0 * pw..(y1 + 1) * pw].par_chunks(pw).map(|v| (v.iter().position(|v| *v > 0.01).unwrap_or(pw), v.iter().rposition(|v| *v > 0.01).unwrap_or(0))).reduce(|| (pw, 0), |a, b| (a.0.min(b.0), a.1.max(b.1)));
    let (x0, y0, x1, y1) = (x0.saturating_sub(edge), y0.saturating_sub(edge), (x1 + edge + 1).min(pw), (y1 + edge + 1).min(ph));
    let (w, h) = (x1 - x0, y1 - y0);
    let part = Picture { w: w as u32, h: h as u32, bgra: (y0..y1).flat_map(|y| p.bgra[(y * pw + x0) * 4..][..w * 4].iter().copied()).collect() };
    let of: Vec<f32> = (y0..y1).flat_map(|y| m[y * pw + x0..][..w].iter().copied()).collect();
    let done = filtered(&part, &of, r, w * h > LARGE);
    let mut out = vec![0.0; pw * ph];
    (y0..y1).for_each(|y| out[y * pw + x0..][..w].copy_from_slice(&done[(y - y0) * w..][..w]));
    out
}
/// A picture of more places than this is laid in parts at once; a smaller one (a frame of a film) takes a few milliseconds where it is, which is less than
/// parts of it wait for processors of their own on a Mac that does other things as well.
const LARGE: usize = 3 << 19;
/// `apart`: in parts at once (`LARGE`).
fn filtered(p: &Picture, m: &[f32], r: f32, apart: bool) -> Vec<f32> {
    let (w, h) = (p.w as usize, p.h as usize);
    let k = ((r / 8.0) as usize).max(1);
    let r = ((r / k as f32).round() as usize).max(2);
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    // (colour and mask of a row, smaller)
    let small = |y: usize, o: &mut [[f32; 4]]| {
        if k == 1 {
            for ((o, c), m) in o.iter_mut().zip(p.bgra[y * w * 4..].as_chunks::<4>().0).zip(&m[y * w..]) {
                *o = [c[2] as f32 / 255.0, c[1] as f32 / 255.0, c[0] as f32 / 255.0, *m]
            }
            return;
        }
        for (x, o) in o.iter_mut().enumerate() {
            let (x0, y0) = (x * k, y * k);
            let (mut s, mut n) = ([0f32; 4], 0f32);
            for y in y0..(y0 + k).min(h) {
                for x in x0..(x0 + k).min(w) {
                    let c = &p.bgra[(y * w + x) * 4..][..3];
                    (0..3).for_each(|j| s[j] += c[2 - j] as f32 / 255.0);
                    s[3] += m[y * w + x];
                    n += 1.0
                }
            }
            *o = s.map(|v| v / n)
        }
    };
    // (the rows `to` of what is told of the smaller picture, each given to `then`)
    let rows = |to: std::ops::Range<usize>, then: &mut dyn FnMut(usize, &[[f32; 8]], f32)| {
        // (what is told of the rows around them, from where their piece begins)
        let mut first = Means::<16>::new(sw, sh, r, to.start.saturating_sub(r) / PIECE * PIECE);
        let mut second = Means::<8>::new(sw, sh, r, to.start);
        let (mut c, mut v, mut t) = (vec![[0f32; 4]; sw], vec![[0f32; 16]; sw], vec![[0f32; 8]; sw]);
        while second.at < to.end {
            small(first.next, &mut c);
            for (v, [r, g, b, p]) in v.iter_mut().zip(&c) {
                *v = [*r, *g, *b, *p, r * p, g * p, b * p, r * r, r * g, r * b, g * g, g * b, b * b, p * p, 0.0, 0.0]
            }
            first.come(&v);
            while let Some((y, m, n)) = first.made() {
                if y < second.next {
                    continue;
                }
                told(m, n, &mut t);
                second.come(&t);
                while second.at < to.end
                    && let Some((y, m, n)) = second.made()
                {
                    then(y, m, n)
                }
            }
        }
    };
    // (pieces of rows, all at once where the picture is large)
    let pieces = |width: usize, rows: usize, done: &(dyn Fn(std::ops::Range<usize>, &mut [f32]) + Sync), out: &mut [f32]| match apart {
        true => out.par_chunks_mut(width * rows).enumerate().for_each(|(i, o)| done(i * rows..i * rows + o.len() / width, o)),
        false => done(0..out.len() / width, out),
    };
    if k == 1 {
        // (what is told at a place is that of the place)
        let mut out = vec![0f32; w * h];
        let part = |to: std::ops::Range<usize>, out: &mut [f32]| {
            let from = to.start;
            rows(to, &mut |y, t, n| {
                let (c, m, o) = (p.bgra[y * w * 4..].as_chunks::<4>().0, &m[y * w..], &mut out[(y - from) * w..][..w]);
                for (((o, t), c), m) in o.iter_mut().zip(t).zip(c).zip(m) {
                    let t: [f32; 5] = std::array::from_fn(|j| t[j] / n);
                    let q = t[0] * (c[2] as f32 / 255.0) + t[1] * (c[1] as f32 / 255.0) + t[2] * (c[0] as f32 / 255.0) + t[3] + (1.0 - t[4]) * m;
                    *o = ((q - 0.05) / 0.9).clamp(0.0, 1.0)
                }
            })
        };
        pieces(w, 4 * PIECE, &part, &mut out);
        return out;
    }
    let mut all = vec![0f32; sw * sh * 5];
    let part = |to: std::ops::Range<usize>, out: &mut [f32]| {
        let from = to.start;
        rows(to, &mut |y, t, n| out[(y - from) * sw * 5..][..sw * 5].as_chunks_mut::<5>().0.iter_mut().zip(t).for_each(|(o, t)| (0..5).for_each(|j| o[j] = t[j] / n)))
    };
    pieces(sw * 5, 4 * PIECE, &part, &mut all);
    let told = all.as_chunks::<5>().0;
    let px = |i: usize| { let o = i * 4; [p.bgra[o + 2], p.bgra[o + 1], p.bgra[o]].map(|v| v as f32 / 255.0) };
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((((i % w) as f32 + 0.5) / k as f32 - 0.5).max(0.0), (((i / w) as f32 + 0.5) / k as f32 - 0.5).max(0.0));
            let (ix, iy, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
            let at = |a: usize, b: usize| &told[(iy + b).min(sh - 1) * sw + (ix + a).min(sw - 1)];
            let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
            let o: [f32; 5] = std::array::from_fn(|j| (a[j] * (1.0 - fx) + b[j] * fx) * (1.0 - fy) + (c[j] * (1.0 - fx) + d[j] * fx) * fy);
            let c = px(i);
            let q = o[0] * c[0] + o[1] * c[1] + o[2] * c[2] + o[3] + (1.0 - o[4]) * m[i];
            ((q - 0.05) / 0.9).clamp(0.0, 1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The code before the means were made in pieces (2026-12-14): kept to hold what is laid now to its bits.
    mod before {
        use super::super::{EPS, SAYS};
        use crate::frames::Picture;
        use rayon::prelude::*;
        /// The mean over a square of 2r+1 around every place, of what there is of it.
        fn mean<const C: usize>(v: &[[f32; C]], w: usize, h: usize, r: usize) -> Vec<[f32; C]> {
            let mut rows = vec![[0f32; C]; w * h];
            rows.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(o, v)| {
                let mut s = [0f32; C];
                v[..r.min(w)].iter().for_each(|x| (0..C).for_each(|c| s[c] += x[c]));
                for x in 0..w {
                    if x + r < w {
                        (0..C).for_each(|c| s[c] += v[x + r][c])
                    }
                    if x > r {
                        (0..C).for_each(|c| s[c] -= v[x - r - 1][c])
                    }
                    let n = ((x + r).min(w - 1) - x.saturating_sub(r) + 1) as f32;
                    o[x] = s.map(|s| s / n)
                }
            });
            let mut out = vec![[0f32; C]; w * h];
            // (a piece of some rows begins with a sum of its own)
            const ROWS: usize = 64;
            out.par_chunks_mut(w * ROWS).enumerate().for_each(|(k, o)| {
                let y0 = k * ROWS;
                let mut s = vec![[0f32; C]; w];
                let mut add = |s: &mut Vec<[f32; C]>, y: usize, f: f32| s.iter_mut().zip(&rows[y * w..][..w]).for_each(|(s, v)| (0..C).for_each(|c| s[c] += v[c] * f));
                (y0.saturating_sub(r)..(y0 + r).min(h)).for_each(|y| add(&mut s, y, 1.0));
                for (j, o) in o.chunks_mut(w).enumerate() {
                    let y = y0 + j;
                    if y + r < h {
                        add(&mut s, y + r, 1.0)
                    }
                    if j > 0 && y > r {
                        add(&mut s, y - r - 1, -1.0)
                    }
                    let n = ((y + r).min(h - 1) - y.saturating_sub(r) + 1) as f32;
                    o.iter_mut().zip(&s).for_each(|(o, s)| *o = s.map(|s| s / n))
                }
            });
            out
        }
        /// `m` (0 to 1 at every pixel of `p`) with its edges where those of the picture are, no farther than `r` pixels away.
        pub(super) fn laid(p: &Picture, m: &[f32], r: f32) -> Vec<f32> {
            // (where there is something of it, and as far around as the filter looks)
            let (pw, ph) = (p.w as usize, p.h as usize);
            let edge = (r * 2.5).ceil() as usize + 2;
            let some = |v: &[f32]| v.iter().any(|v| *v > 0.01);
            let Some(y0) = (0..ph).find(|y| some(&m[y * pw..][..pw])) else { return vec![0.0; pw * ph] };
            let y1 = (0..ph).rfind(|y| some(&m[y * pw..][..pw])).unwrap_or(y0);
            let (x0, x1) = m[y0 * pw..(y1 + 1) * pw].par_chunks(pw).map(|v| (v.iter().position(|v| *v > 0.01).unwrap_or(pw), v.iter().rposition(|v| *v > 0.01).unwrap_or(0))).reduce(|| (pw, 0), |a, b| (a.0.min(b.0), a.1.max(b.1)));
            let (x0, y0, x1, y1) = (x0.saturating_sub(edge), y0.saturating_sub(edge), (x1 + edge + 1).min(pw), (y1 + edge + 1).min(ph));
            let (w, h) = (x1 - x0, y1 - y0);
            let part = Picture { w: w as u32, h: h as u32, bgra: (y0..y1).flat_map(|y| p.bgra[(y * pw + x0) * 4..][..w * 4].iter().copied()).collect() };
            let of: Vec<f32> = (y0..y1).flat_map(|y| m[y * pw + x0..][..w].iter().copied()).collect();
            let done = filtered(&part, &of, r);
            let mut out = vec![0.0; pw * ph];
            (y0..y1).for_each(|y| out[y * pw + x0..][..w].copy_from_slice(&done[(y - y0) * w..][..w]));
            out
        }
        pub(super) fn filtered(p: &Picture, m: &[f32], r: f32) -> Vec<f32> {
            let (w, h) = (p.w as usize, p.h as usize);
            let k = ((r / 8.0) as usize).max(1);
            let r = ((r / k as f32).round() as usize).max(2);
            let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
            let px = |i: usize| { let o = i * 4; [p.bgra[o + 2], p.bgra[o + 1], p.bgra[o]].map(|v| v as f32 / 255.0) };
            // (colour and mask, smaller)
            let small: Vec<[f32; 4]> = (0..sw * sh)
                .into_par_iter()
                .map(|i| {
                    let (x0, y0) = (i % sw * k, i / sw * k);
                    let (mut s, mut n) = ([0f32; 4], 0f32);
                    for y in y0..(y0 + k).min(h) {
                        for x in x0..(x0 + k).min(w) {
                            let c = px(y * w + x);
                            (0..3).for_each(|j| s[j] += c[j]);
                            s[3] += m[y * w + x];
                            n += 1.0
                        }
                    }
                    s.map(|v| v / n)
                })
                .collect();
            let moments: Vec<[f32; 14]> = small.par_iter().map(|[r, g, b, p]| [*r, *g, *b, *p, r * p, g * p, b * p, r * r, r * g, r * b, g * g, g * b, b * b, p * p]).collect();
            let told: Vec<[f32; 5]> = mean(&moments, sw, sh, r)
                .par_iter()
                .map(|m| {
                    let [mr, mg, mb, mp] = [m[0], m[1], m[2], m[3]];
                    let cp = [m[4] - mr * mp, m[5] - mg * mp, m[6] - mb * mp];
                    let (rr, rg, rb) = (m[7] - mr * mr + EPS, m[8] - mr * mg, m[9] - mr * mb);
                    let (gg, gb, bb) = (m[10] - mg * mg + EPS, m[11] - mg * mb, m[12] - mb * mb + EPS);
                    let i = [gg * bb - gb * gb, gb * rb - rg * bb, rg * gb - gg * rb, rr * bb - rb * rb, rb * rg - rr * gb, rr * gg - rg * rg];
                    let det = (rr * i[0] + rg * i[1] + rb * i[2]).max(1e-13);
                    let a = [(i[0] * cp[0] + i[1] * cp[1] + i[2] * cp[2]) / det, (i[1] * cp[0] + i[3] * cp[1] + i[4] * cp[2]) / det, (i[2] * cp[0] + i[4] * cp[1] + i[5] * cp[2]) / det];
                    let says = (a[0] * cp[0] + a[1] * cp[1] + a[2] * cp[2]) / (m[13] - mp * mp).max(1e-4);
                    let t = crate::mask::parts::smooth(SAYS.0, SAYS.1, says);
                    [a[0] * t, a[1] * t, a[2] * t, (mp - a[0] * mr - a[1] * mg - a[2] * mb) * t, t]
                })
                .collect();
            let told = mean(&told, sw, sh, r);
            (0..w * h)
                .into_par_iter()
                .map(|i| {
                    let (x, y) = ((((i % w) as f32 + 0.5) / k as f32 - 0.5).max(0.0), (((i / w) as f32 + 0.5) / k as f32 - 0.5).max(0.0));
                    let (ix, iy, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
                    let at = |a: usize, b: usize| &told[(iy + b).min(sh - 1) * sw + (ix + a).min(sw - 1)];
                    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
                    let o: [f32; 5] = std::array::from_fn(|j| (a[j] * (1.0 - fx) + b[j] * fx) * (1.0 - fy) + (c[j] * (1.0 - fx) + d[j] * fx) * fy);
                    let c = px(i);
                    let q = o[0] * c[0] + o[1] * c[1] + o[2] * c[2] + o[3] + (1.0 - o[4]) * m[i];
                    ((q - 0.05) / 0.9).clamp(0.0, 1.0)
                })
                .collect()
        }
    }
    /// A picture and a mask of `w` by `h`: colours of a scene with edges and noise, a mask of a blob that is soft at its edge and nothing where `empty`.
    fn input(w: usize, h: usize, seed: u64, empty: bool) -> (Picture, Vec<f32>) {
        let mut s = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut next = move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 33) as u32
        };
        let (cx, cy, rad) = (w as f32 * 0.45, h as f32 * 0.55, (w.min(h) as f32 * 0.3).max(1.0));
        let mut bgra = vec![0u8; w * h * 4];
        let mut m = vec![0f32; w * h];
        for i in 0..w * h {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let d = ((x - cx).hypot(y - cy) - rad) / 3.0;
            let inside = d < 0.0;
            for c in 0..3 {
                let base = if inside { 60 + 50 * c as u32 } else { 200 - 40 * c as u32 };
                bgra[i * 4 + c] = (base + next() % 24).min(255) as u8
            }
            bgra[i * 4 + 3] = 255;
            m[i] = if empty { 0.0 } else { match next() % 50 { 0 => 0.0, 1 => 1.0, _ => (0.5 - d).clamp(0.0, 1.0) } };
        }
        (Picture { w: w as u32, h: h as u32, bgra }, m)
    }
    /// What is laid is the bits of what the code before laid: pictures of one place to more than two pieces of rows, every way of the filter (laid at
    /// the size of the picture and smaller), a mask with nothing.
    #[test]
    fn what_is_laid_is_what_it_was_bit_for_bit() {
        let mut n = 0;
        for (w, h) in [(1, 1), (3, 7), (40, 33), (130, 70), (97, 200), (257, 131), (70, 601)] {
            for r in [3.0, 5.5, 8.0, 14.0, 16.0, 23.5, 40.0] {
                for (seed, empty) in [(1, false), (2, false), (3, true)] {
                    let (p, m) = input(w, h, seed + w as u64 * 31 + h as u64, empty);
                    let same = |a: &[f32], b: &[f32], how: &str| {
                        assert_eq!(a.len(), b.len());
                        let differ = a.iter().zip(b).filter(|(a, b)| a.to_bits() != b.to_bits()).count();
                        assert_eq!(differ, 0, "{w}x{h}, r {r}, seed {seed}, {how}: {differ} places differ");
                    };
                    let a = laid(&p, &m, r);
                    same(&a, &before::laid(&p, &m, r), "laid");
                    same(&filtered(&p, &m, r, true), &before::filtered(&p, &m, r), "in parts");
                    n += a.iter().filter(|v| **v > 0.0 && **v < 1.0).count();
                }
            }
        }
        assert!(n > 10_000, "too little between 0 and 1: {n}");
    }
    /// How long laying takes, now and before: by hand, in a release build.
    #[test]
    #[ignore = "measures; by hand, in a release build"]
    fn measure_laying() {
        for (w, h, r) in [(420, 640, 8.0), (700, 960, 10.0), (1200, 1600, 14.0)] {
            let (p, m) = input(w, h, 9, false);
            let time = |f: &dyn Fn() -> Vec<f32>| {
                let mut v: Vec<f64> = (0..15).map(|_| { let t = std::time::Instant::now(); std::hint::black_box(f()); t.elapsed().as_secs_f64() * 1e3 }).collect();
                v.sort_by(f64::total_cmp);
                (v[0], v[v.len() / 2])
            };
            let (now, was, now2) = (time(&|| laid(&p, &m, r)), time(&|| before::laid(&p, &m, r)), time(&|| laid(&p, &m, r)));
            println!("{w}x{h} r {r}: now {now:.2?} / {now2:.2?} ms, before {was:.2?} ms (least and median of 15)");
        }
    }
}
