//! The wavelet transforms: 5/3 reversible on integers, 9/7 irreversible on floats (T.800 Annex F), both ways, in place on a rectangle whose
//! sub-bands lie as T.800 F.3 places them (low before high in each direction).
//!
//! Rows are lifted one by one; columns are lifted a whole row at a time (what is beside each other in memory is done together).
use rayon::prelude::*;

/// Lifting constants of the 9/7 filter (T.800 Table F.4).
pub const ALPHA: f32 = -1.586_134_3;
pub const BETA: f32 = -0.052_980_12;
pub const GAMMA: f32 = 0.882_911_1;
pub const DELTA: f32 = 0.443_506_87;
pub const K: f32 = 1.230_174_1;

/// A level: the rectangle of the resolution it makes, in its own coordinates; the buffer has `stride` between rows.
#[derive(Clone, Copy)]
pub struct Level {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}
impl Level {
    fn w(&self) -> usize {
        (self.x1 - self.x0) as usize
    }
    fn h(&self) -> usize {
        (self.y1 - self.y0) as usize
    }
    /// Low samples across and down (the rest are high).
    fn lows(&self) -> (usize, usize) {
        ((self.x1.div_ceil(2) - self.x0.div_ceil(2)) as usize, (self.y1.div_ceil(2) - self.y0.div_ceil(2)) as usize)
    }
}

#[inline(always)]
fn m(i: isize, n: isize) -> usize {
    // whole-sample symmetric extension (F.3.7)
    let i = if i < 0 { -i } else { i };
    (if i >= n { 2 * (n - 1) - i } else { i }) as usize
}

// ------------------------------------------------------------------ 1-D, interleaved
#[cfg_attr(not(test), allow(dead_code))]
fn fwd53(x: &mut [i32], odd0: bool) {
    let n = x.len() as isize;
    if n == 1 {
        if odd0 {
            x[0] *= 2;
        }
        return;
    }
    let (e, o) = if odd0 { (1, 0) } else { (0, 1) };
    let mut i = o;
    while i < n {
        let s = x[m(i - 1, n)] + x[m(i + 1, n)];
        x[i as usize] -= s >> 1;
        i += 2;
    }
    let mut i = e;
    while i < n {
        let s = x[m(i - 1, n)] + x[m(i + 1, n)];
        x[i as usize] += (s + 2) >> 2;
        i += 2;
    }
}
fn lift97(x: &mut [f32], from: isize, c: f32) {
    let n = x.len() as isize;
    let mut i = from;
    while i < n {
        let s = x[m(i - 1, n)] + x[m(i + 1, n)];
        x[i as usize] += c * s;
        i += 2;
    }
}
fn inv97(x: &mut [f32], odd0: bool) {
    let n = x.len() as isize;
    if n == 1 {
        if odd0 {
            x[0] /= 2.0;
        }
        return;
    }
    let (e, o) = if odd0 { (1, 0) } else { (0, 1) };
    for (i, v) in x.iter_mut().enumerate() {
        *v *= if (i as isize & 1) == e { K } else { 1.0 / K };
    }
    lift97(x, e, -DELTA);
    lift97(x, o, -GAMMA);
    lift97(x, e, -BETA);
    lift97(x, o, -ALPHA);
}
#[cfg_attr(not(test), allow(dead_code))]
fn fwd97(x: &mut [f32], odd0: bool) {
    let n = x.len() as isize;
    if n == 1 {
        if odd0 {
            x[0] *= 2.0;
        }
        return;
    }
    let (e, o) = if odd0 { (1, 0) } else { (0, 1) };
    lift97(x, o, ALPHA);
    lift97(x, e, BETA);
    lift97(x, o, GAMMA);
    lift97(x, e, DELTA);
    for (i, v) in x.iter_mut().enumerate() {
        *v *= if (i as isize & 1) == e { 1.0 / K } else { K };
    }
}

/// Puts low (first `nl`) and high samples where they lie in the signal, or takes them out again.
fn interleave<T: Copy>(src: &[T], dst: &mut [T], nl: usize, odd0: bool) {
    let n = src.len();
    let (mut lo, mut hi) = (0, nl);
    for (i, d) in dst[..n].iter_mut().enumerate() {
        let low = ((i & 1) == 0) != odd0;
        if low {
            *d = src[lo];
            lo += 1;
        } else {
            *d = src[hi];
            hi += 1;
        }
    }
}
#[cfg(test)]
fn deinterleave<T: Copy>(src: &[T], dst: &mut [T], nl: usize, odd0: bool) {
    let (mut lo, mut hi) = (0, nl);
    for (i, s) in src.iter().enumerate() {
        let low = ((i & 1) == 0) != odd0;
        if low {
            dst[lo] = *s;
            lo += 1;
        } else {
            dst[hi] = *s;
            hi += 1;
        }
    }
}

// ------------------------------------------------------------------ lifting on the halves
// The interleaved signal x has its low samples L where (u0 + i) is even and its high ones H elsewhere. A step changes one half from the two
// samples of the other half around each of its own; whole-sample symmetric extension (F.3.7) is the same as taking the first or last sample of
// the other half again (x[-1] = x[1], x[n] = x[n-2]). With x[0] low, L[k] lies between H[k-1] and H[k], H[k] between L[k] and L[k+1]; with x[0]
// high, L[k] between H[k] and H[k+1], H[k] between L[k-1] and L[k].

/// Values that lifting works on: a row of them is changed from two rows of the other half.
pub trait Sample: Copy + Send + Sync + Default + 'static {
    /// One step of the inverse (`forward` false) or forward transform: the `step`th of the filter, on `own` from `a` and `b` (the samples around).
    fn step(own: &mut [Self], a: &[Self], b: &[Self], step: usize, forward: bool);
    /// The steps of the filter, in the order of the inverse transform: (which half changes: true = low, constant index).
    const STEPS: &'static [bool];
    /// Scaling before the inverse (and after the forward) transform: low, high.
    fn scale(_v: &mut [Self], _low: bool, _forward: bool) {}
    /// A signal of one sample that lies at an odd place.
    fn alone(v: &mut [Self], forward: bool);
}
impl Sample for i32 {
    // 5/3 (F-5, F-6): update the low samples, then predict the high ones
    const STEPS: &'static [bool] = &[true, false];
    #[inline(always)]
    fn step(own: &mut [i32], a: &[i32], b: &[i32], step: usize, forward: bool) {
        match (step, forward) {
            (0, false) => own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o -= (*x + *y + 2) >> 2),
            (0, true) => own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o += (*x + *y + 2) >> 2),
            (_, false) => own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o += (*x + *y) >> 1),
            (_, true) => own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o -= (*x + *y) >> 1),
        }
    }
    fn alone(v: &mut [i32], forward: bool) {
        v.iter_mut().for_each(|x| if forward { *x *= 2 } else { *x /= 2 });
    }
}
impl Sample for f32 {
    // 9/7 (Table F.4): δ on the low, γ on the high, β on the low, α on the high
    const STEPS: &'static [bool] = &[true, false, true, false];
    #[inline(always)]
    fn step(own: &mut [f32], a: &[f32], b: &[f32], step: usize, forward: bool) {
        let c = [DELTA, GAMMA, BETA, ALPHA][step];
        let c = if forward { c } else { -c };
        own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o += c * (*x + *y));
    }
    fn scale(v: &mut [f32], low: bool, forward: bool) {
        let k = match (low, forward) {
            (true, false) | (false, true) => K,
            _ => 1.0 / K,
        };
        v.iter_mut().for_each(|x| *x *= k);
    }
    fn alone(v: &mut [f32], forward: bool) {
        v.iter_mut().for_each(|x| if forward { *x *= 2.0 } else { *x /= 2.0 });
    }
}
/// One lifting step on one row of samples: `own` the half that changes, `other` the half it is changed from.
#[inline(always)]
fn lift_row<T: Sample>(own: &mut [T], other: &[T], before: bool, step: usize, forward: bool) {
    // own[k] lies between other[k + d - 1] and other[k + d], d = 0 when it comes after... (see above)
    let (n, m) = (own.len(), other.len());
    if n == 0 || m == 0 {
        return;
    }
    let at = |i: isize| other[i.clamp(0, m as isize - 1) as usize];
    // `before`: the sample of the other half before own[k] is other[k - 1] (low of x[0] low; high of x[0] high), else other[k]
    let d: isize = if before { -1 } else { 0 };
    // the samples whose both neighbours lie inside of `other`
    let lo = (-d) as usize;
    let hi = (m as isize - 1 - d).clamp(0, n as isize) as usize;
    let lo = lo.min(hi);
    for k in (0..lo).chain(hi..n) {
        let (x, y) = (at(k as isize + d), at(k as isize + d + 1));
        T::step(std::slice::from_mut(&mut own[k]), &[x], &[y], step, forward);
    }
    if lo < hi {
        let a = &other[(lo as isize + d) as usize..(hi as isize + d) as usize];
        let b = &other[(lo as isize + d + 1) as usize..(hi as isize + d + 1) as usize];
        T::step(&mut own[lo..hi], a, b, step, forward);
    }
}
/// Every step of the filter on a signal held as its two halves.
fn lift_halves<T: Sample>(low: &mut [T], high: &mut [T], odd0: bool, forward: bool) {
    if low.len() + high.len() == 1 {
        if odd0 {
            T::alone(if low.is_empty() { high } else { low }, forward);
        }
        return;
    }
    // low[k] has high[k - 1] before it when x[0] is low; high[k] has low[k - 1] before it when x[0] is high
    let steps: Vec<(usize, bool)> = T::STEPS.iter().copied().enumerate().collect();
    if !forward {
        T::scale(low, true, false);
        T::scale(high, false, false);
        for (i, on_low) in steps {
            if on_low { lift_row(low, high, !odd0, i, false) } else { lift_row(high, low, odd0, i, false) }
        }
    } else {
        for (i, on_low) in steps.into_iter().rev() {
            if on_low { lift_row(low, high, !odd0, i, true) } else { lift_row(high, low, odd0, i, true) }
        }
        T::scale(low, true, true);
        T::scale(high, false, true);
    }
}

// ------------------------------------------------------------------ 2-D
/// Synthesis of one level (2D_SR, F.3.2): rows, then columns.
pub fn inverse<T: Sample>(buf: &mut [T], stride: usize, l: Level) {
    let (w, h) = (l.w(), l.h());
    if w == 0 || h == 0 {
        return;
    }
    let (nlx, nly) = l.lows();
    let (ox, oy) = (l.x0 & 1 == 1, l.y0 & 1 == 1);
    buf.par_chunks_mut(stride).take(h).for_each_init(
        || vec![T::default(); w],
        |tmp, row| {
            let (lo, hi) = row[..w].split_at_mut(nlx);
            lift_halves(lo, hi, ox, false);
            interleave(&row[..w], tmp, nlx, ox);
            row[..w].copy_from_slice(&tmp[..w]);
        },
    );
    columns(buf, stride, w, h, nly, oy, false);
}
/// Analysis of one level (2D_SD, F.4.2): columns, then rows, step by step on the whole picture: what `fwd` is compared with.
#[cfg(test)]
pub fn forward<T: Sample>(buf: &mut [T], stride: usize, l: Level) {
    let (w, h) = (l.w(), l.h());
    if w == 0 || h == 0 {
        return;
    }
    let (nlx, nly) = l.lows();
    let (ox, oy) = (l.x0 & 1 == 1, l.y0 & 1 == 1);
    columns(buf, stride, w, h, nly, oy, true);
    buf.par_chunks_mut(stride).take(h).for_each_init(
        || vec![T::default(); w],
        |tmp, row| {
            deinterleave(&row[..w], tmp, nlx, ox);
            row[..w].copy_from_slice(&tmp[..w]);
            let (lo, hi) = row[..w].split_at_mut(nlx);
            lift_halves(lo, hi, ox, true);
        },
    );
}
/// The vertical transform: every step on whole rows (the low rows from the high ones around them, and so on), then the rows in the order of
/// the signal (inverse) or, before it, out of it (forward).
fn columns<T: Sample>(buf: &mut [T], stride: usize, w: usize, h: usize, nly: usize, oy: bool, forward: bool) {
    if forward {
        reorder(buf, stride, w, h, nly, oy, false);
    }
    if h == 1 {
        if oy {
            buf[..w].iter_mut().for_each(|v| T::alone(std::slice::from_mut(v), forward));
        }
    } else {
        let (low, high) = buf[..h * stride].split_at_mut(nly * stride);
        let step = |own: &mut [T], other: &[T], n_own: usize, n_other: usize, before: bool, i: usize| {
            own.par_chunks_mut(stride).take(n_own).enumerate().for_each(|(k, row)| {
                let d = if before { -1isize } else { 0 };
                let (a, b) = ((k as isize + d).max(0) as usize, (k as isize + d + 1).max(0) as usize);
                T::step(&mut row[..w], row_of(other, a, n_other, stride, w), row_of(other, b, n_other, stride, w), i, forward);
            })
        };
        let (nl, nh) = (nly, h - nly);
        let steps: Vec<(usize, bool)> = T::STEPS.iter().copied().enumerate().collect();
        let scale =
            |b: &mut [T], n: usize, on_low: bool| b.par_chunks_mut(stride).take(n).for_each(|r| T::scale(&mut r[..w], on_low, forward));
        if !forward {
            scale(low, nl, true);
            scale(high, nh, false);
            for (i, on_low) in steps {
                if on_low { step(low, high, nl, nh, !oy, i) } else { step(high, low, nh, nl, oy, i) }
            }
        } else {
            for (i, on_low) in steps.into_iter().rev() {
                if on_low { step(low, high, nl, nh, !oy, i) } else { step(high, low, nh, nl, oy, i) }
            }
            scale(low, nl, true);
            scale(high, nh, false);
        }
    }
    if !forward {
        reorder(buf, stride, w, h, nly, oy, true);
    }
}
/// Row `k` of a half of `n` rows, the last one beyond it.
fn row_of<T>(b: &[T], k: usize, n: usize, stride: usize, w: usize) -> &[T] {
    &b[k.min(n - 1) * stride..][..w]
}
/// Rows of the low half and of the high half into the order of the signal (`into`), or the other way.
fn reorder<T: Sample>(buf: &mut [T], stride: usize, w: usize, h: usize, nly: usize, oy: bool, into: bool) {
    let mut t = vec![T::default(); w * h];
    let place = |i: usize| -> usize {
        // the row of the halves that is row i of the signal
        // (whichever half comes first, row i is the (i / 2)th of its half)
        let low = ((i & 1) == 0) != oy;
        if low { i / 2 } else { nly + i / 2 }
    };
    {
        let src = &*buf;
        t.par_chunks_mut(w).enumerate().for_each(|(i, d)| {
            let from = if into { place(i) } else { i };
            d.copy_from_slice(&src[from * stride..][..w]);
        });
    }
    let t = &t;
    if into {
        buf.par_chunks_mut(stride).take(h).enumerate().for_each(|(i, r)| r[..w].copy_from_slice(&t[i * w..][..w]));
    } else {
        // row i of the signal goes to its place among the halves
        let mut to = vec![0usize; h];
        for (i, v) in to.iter_mut().enumerate() {
            *v = place(i);
        }
        let mut from = vec![0usize; h];
        for (i, p) in to.iter().enumerate() {
            from[*p] = i;
        }
        buf.par_chunks_mut(stride).take(h).enumerate().for_each(|(r, d)| d[..w].copy_from_slice(&t[from[r] * w..][..w]));
    }
}

/// The inverse of 1-D as T.800 writes it, on an interleaved signal of floats (the norms of the encoder are made with it).
pub fn inv1(x: &mut [f32], odd0: bool) {
    inv97(x, odd0)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The 2-D transforms on the halves are the 1-D ones of T.800 (interleaved, mirrored sample by sample) row by row and column by column.
    #[test]
    fn halves_are_what_the_signal_is() {
        let mut s = 3u64;
        let mut rnd = || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 40) as i32 & 1023) - 512
        };
        for (x0, y0, w, h) in [
            (0u32, 0u32, 1usize, 1usize),
            (1, 0, 1, 5),
            (0, 1, 7, 1),
            (0, 2, 7, 1),
            (3, 0, 9, 1),
            (3, 0, 8, 1),
            (0, 5, 1, 6),
            (0, 5, 1, 7),
            (3, 5, 9, 6),
            (2, 1, 16, 13),
            (5, 4, 2, 2),
            (1, 1, 33, 31),
        ] {
            let l = Level { x0, y0, x1: x0 + w as u32, y1: y0 + h as u32 };
            let stride = w + 3;
            let orig: Vec<i32> = (0..stride * h).map(|_| rnd()).collect();
            // integers: forward then inverse is the identity; forward is what 1-D forward gives
            let mut a = orig.clone();
            forward(&mut a, stride, l);
            let mut r = orig.clone();
            // reference: columns (1-D, interleaved), then rows, then halves
            for c in 0..w {
                let mut col: Vec<i32> = (0..h).map(|y| r[y * stride + c]).collect();
                fwd53(&mut col, l.y0 & 1 == 1);
                let mut t = col.clone();
                deinterleave(&col, &mut t, l.lows().1, l.y0 & 1 == 1);
                for y in 0..h {
                    r[y * stride + c] = t[y];
                }
            }
            for y in 0..h {
                let row = &mut r[y * stride..y * stride + w];
                fwd53(row, l.x0 & 1 == 1);
                let mut t = row.to_vec();
                deinterleave(row, &mut t, l.lows().0, l.x0 & 1 == 1);
                row.copy_from_slice(&t);
            }
            for y in 0..h {
                assert_eq!(&a[y * stride..y * stride + w], &r[y * stride..y * stride + w], "{w}x{h} at {x0},{y0}: forward row {y}");
            }
            inverse(&mut a, stride, l);
            for y in 0..h {
                assert_eq!(&a[y * stride..y * stride + w], &orig[y * stride..y * stride + w], "{w}x{h} at {x0},{y0}: back, row {y}");
            }
            // floats: back to what they were
            let f: Vec<f32> = orig.iter().map(|v| *v as f32).collect();
            let mut g = f.clone();
            forward(&mut g, stride, l);
            inverse(&mut g, stride, l);
            for y in 0..h {
                for x in 0..w {
                    assert!((g[y * stride + x] - f[y * stride + x]).abs() < 1e-2, "{w}x{h}: float back");
                }
            }
            // and the float forward is the 1-D one of T.800 on a row (of one row at an even place: one at an odd one is doubled, F.4.7)
            if h == 1 && y0 % 2 == 0 {
                let mut g = f.clone();
                forward(&mut g, stride, l);
                let mut row = f[..w].to_vec();
                fwd97(&mut row, l.x0 & 1 == 1);
                let mut t = row.clone();
                deinterleave(&row, &mut t, l.lows().0, l.x0 & 1 == 1);
                for x in 0..w {
                    assert!((g[x] - t[x]).abs() < 1e-3, "{w} at {x0}: float row");
                }
            }
        }
    }
}
