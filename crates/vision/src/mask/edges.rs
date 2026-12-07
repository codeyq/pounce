//! The edge of a mask laid onto the edges of a picture, where the colours say where it is: a colour guided filter (He, Sun, Tang, "Guided image filtering", PAMI 35
//! (2013)) whose coefficients are found in a smaller picture (He, Sun, "Fast guided filter", arXiv:1505.00996, 2015). Black hair before a black wall has no edge in the
//! picture: there the filter would blur the mask over as much as it looks at, so that in every window only as much of it counts as the colours say of the mask.
use crate::frames::Picture;
use rayon::prelude::*;

/// What colours have to differ by at the least.
const EPS: f32 = 1.2e-4;
/// The share of what changes in the mask that the colours have to say before they are believed, and from where on they are believed wholly.
const SAYS: (f32, f32) = (0.25, 0.65);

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
fn filtered(p: &Picture, m: &[f32], r: f32) -> Vec<f32> {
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
            let t = super::parts::smooth(SAYS.0, SAYS.1, says);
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
