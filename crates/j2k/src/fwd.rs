//! The encoder's transforms: level shift, component transform (T.800 Annex G), wavelets (Annex F), quantization (Annex E), from samples to sign and
//! magnitude as the block coder takes them (`t1enc`), the sub-bands where F.3 places them.
//!
//! A level is done in strips of rows: the rows of a strip and those around it that its filter reaches, lifted in a place of their own (which stays in
//! the cache), then each row across, and what is ready goes to where it belongs. Strips know nothing of each other, so that they are done side by side
//! and the result is the same however many there are. Steps of 9/7 are single operations (`mul_add`), what they scale with is folded into the
//! quantization: media's kernels do exactly these operations on the GPU and give the same coefficients, bit for bit.
use crate::dwt::{ALPHA, BETA, DELTA, GAMMA};
use crate::t1enc::{FRAC, SIGN};
use rayon::prelude::*;

/// What makes sign and magnitude of the coefficients of a band: they are multiplied with it (irreversible), and none is larger than `most`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub mul: f32,
    pub most: u32,
}
/// The scales of a resolution: LL of the lowest one in all three, else HL, LH, HH.
pub type Scales = [Scale; 3];

/// Values that are transformed.
pub trait Value: Copy + Default + Send + Sync + 'static {
    /// The steps of the forward transform, the first one on the high samples, then in turn.
    const STEPS: usize;
    fn of(sample: i32) -> Self;
    /// One step: `own` from the samples around (a before, b behind).
    fn step(own: &mut [Self], a: &[Self], b: &[Self], step: usize);
    /// A signal of one sample at an odd place.
    fn double(self) -> Self;
    fn quantized(self, s: Scale) -> u32;
    fn colour(r: &mut [Self], g: &mut [Self], b: &mut [Self]);
}
impl Value for i32 {
    const STEPS: usize = 2;
    fn of(sample: i32) -> i32 {
        sample
    }
    #[inline(always)]
    fn step(own: &mut [i32], a: &[i32], b: &[i32], step: usize) {
        if step == 0 {
            own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o -= (*x + *y) >> 1)
        } else {
            own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o += (*x + *y + 2) >> 2)
        }
    }
    fn double(self) -> i32 {
        self * 2
    }
    #[inline(always)]
    fn quantized(self, s: Scale) -> u32 {
        (self.unsigned_abs() << FRAC).min(s.most) | if self < 0 { SIGN } else { 0 }
    }
    /// G-6 to G-8 the other way.
    fn colour(r: &mut [i32], g: &mut [i32], b: &mut [i32]) {
        for ((r, g), b) in r.iter_mut().zip(g).zip(b) {
            let y = (*r + 2 * *g + *b) >> 2;
            let (u, v) = (*b - *g, *r - *g);
            (*r, *g, *b) = (y, u, v);
        }
    }
}
impl Value for f32 {
    const STEPS: usize = 4;
    fn of(sample: i32) -> f32 {
        sample as f32
    }
    #[inline(always)]
    fn step(own: &mut [f32], a: &[f32], b: &[f32], step: usize) {
        let c = [ALPHA, BETA, GAMMA, DELTA][step];
        own.iter_mut().zip(a.iter().zip(b)).for_each(|(o, (x, y))| *o = c.mul_add(*x + *y, *o));
    }
    fn double(self) -> f32 {
        self * 2.0
    }
    #[inline(always)]
    fn quantized(self, s: Scale) -> u32 {
        ((self.abs() * s.mul) as u32).min(s.most) | if self < 0.0 { SIGN } else { 0 }
    }
    /// G-9 to G-11.
    fn colour(r: &mut [f32], g: &mut [f32], b: &mut [f32]) {
        for ((r, g), b) in r.iter_mut().zip(g).zip(b) {
            let (x, y, z) = (*r, *g, *b);
            *r = 0.114f32.mul_add(z, 0.587f32.mul_add(y, 0.299 * x));
            *g = 0.5f32.mul_add(z, (-0.331_26f32).mul_add(y, -0.168_75 * x));
            *b = (-0.081_31f32).mul_add(z, (-0.418_69f32).mul_add(y, 0.5 * x));
        }
    }
}

/// Samples of a component as values, `shift` taken away: a rectangle of `data` (`stride` between its rows).
pub fn take<T: Value>(data: &[i32], stride: usize, at: (usize, usize), size: (usize, usize), shift: i32) -> Vec<T> {
    let (w, h) = size;
    let mut v = vec![T::default(); w * h];
    v.par_chunks_mut((w * 16).max(1)).enumerate().for_each(|(i, rows)| {
        for (y, row) in rows.chunks_mut(w).enumerate() {
            let from = &data[(at.1 + 16 * i + y) * stride + at.0..][..w];
            row.iter_mut().zip(from).for_each(|(d, s)| *d = T::of(*s - shift));
        }
    });
    v
}
/// The component transform of three components.
pub fn colour<T: Value>(v: &mut [Vec<T>]) {
    let [r, g, b, ..] = v else { return };
    r.par_chunks_mut(1 << 15).zip(g.par_chunks_mut(1 << 15)).zip(b.par_chunks_mut(1 << 15)).for_each(|((r, g), b)| T::colour(r, g, b));
}

/// Low rows (or columns) of a strip.
const STRIP: usize = 16;
/// The wavelets of a component, and its quantization: `levels` the rectangles of its resolutions from the lowest up, `scales` what each has.
pub fn analyse<T: Value>(mut cur: Vec<T>, levels: &[[u32; 4]], scales: &[Scales]) -> Vec<u32> {
    let full = levels.last().copied().unwrap_or_default();
    let stride = (full[2] - full[0]) as usize;
    let mut out = vec![0u32; cur.len()];
    for r in (1..levels.len()).rev() {
        let l = levels[r];
        let (w, h) = ((l[2] - l[0]) as usize, (l[3] - l[1]) as usize);
        if w == 0 || h == 0 {
            return out;
        }
        cur = level(&cur, &mut out, stride, (w, h), (l[0] & 1 == 1, l[1] & 1 == 1), &scales[r]);
    }
    if let (Some(l), Some(s)) = (levels.first(), scales.first()) {
        let w = (l[2] - l[0]) as usize;
        if w > 0 {
            for (o, v) in out.chunks_mut(stride).zip(cur.chunks(w)) {
                o.iter_mut().zip(v).for_each(|(o, v)| *o = v.quantized(s[0]));
            }
        }
    }
    out
}
/// The index inside of a signal of `n` samples that stands for one outside of it (F.3.7).
fn mirror(i: isize, n: usize) -> usize {
    let n = n as isize;
    let mut i = i;
    while i < 0 || i >= n {
        i = if i < 0 { -i } else { 2 * (n - 1) - i };
    }
    i as usize
}
/// One level: `cur` (`w` by `h`, the first sample of a row or column at an odd place where `odd` says so); its high bands go into `out`, its low
/// one comes back.
fn level<T: Value>(cur: &[T], out: &mut [u32], stride: usize, (w, h): (usize, usize), odd: (bool, bool), scales: &Scales) -> Vec<T> {
    let (nlx, nly) = (if odd.0 { w / 2 } else { w.div_ceil(2) }, if odd.1 { h / 2 } else { h.div_ceil(2) });
    let nhy = h - nly;
    let mut low = vec![T::default(); nlx * nly];
    let (top, bottom) = out.split_at_mut(nly * stride);
    // every strip: its low rows of the low band, its rows above (HL) and below (LH, HH)
    type Strip<'a, T> = (Option<&'a mut [T]>, Option<&'a mut [u32]>, Option<&'a mut [u32]>);
    let mut strips: Vec<Strip<T>> = vec![];
    let (mut a, mut b, mut c) =
        (low.chunks_mut((STRIP * nlx).max(1)), top.chunks_mut(STRIP * stride), bottom[..nhy * stride].chunks_mut(STRIP * stride));
    for _ in 0..nly.max(nhy).div_ceil(STRIP) {
        strips.push((a.next(), b.next(), c.next()));
    }
    strips.into_par_iter().enumerate().for_each_init(
        || (vec![], vec![], vec![]),
        |(tmp, lo, hi): &mut (Vec<T>, Vec<T>, Vec<T>), (i, (mut ll, mut top, mut bottom))| {
            let k0 = i * STRIP;
            // the rows of the signal that this strip makes, and those that its filter reaches
            let of = |k: usize, is_low: bool| 2 * k + (is_low == odd.1) as usize;
            let reach = if h > 1 { T::STEPS as isize } else { 0 };
            let first = (2 * k0) as isize - reach;
            let rows = (2 * STRIP).min(h - 2 * k0) + 2 * reach as usize;
            tmp.resize(rows * w, T::default());
            for (y, t) in tmp.chunks_exact_mut(w).take(rows).enumerate() {
                t.copy_from_slice(&cur[mirror(first + y as isize, h) * w..][..w]);
            }
            if h == 1 {
                if odd.1 {
                    tmp.iter_mut().for_each(|v| *v = v.double());
                }
            } else {
                for step in 0..T::STEPS {
                    // steps 0 and 2 change the high rows, 1 and 3 the low ones; each reaches one row less far
                    let high = step % 2 == 0;
                    for y in step + 1..rows - step - 1 {
                        let odd_row = (first + y as isize).rem_euclid(2) == 1;
                        if (odd_row != odd.1) != high {
                            continue;
                        }
                        let (before, rest) = tmp.split_at_mut(y * w);
                        let (own, behind) = rest.split_at_mut(w);
                        T::step(own, &before[(y - 1) * w..], &behind[..w], step);
                    }
                }
            }
            for is_low in [true, false] {
                let n = if is_low { nly } else { nhy };
                for k in k0..(k0 + STRIP).min(n) {
                    let y = (of(k, is_low) as isize - first) as usize;
                    across(&tmp[y * w..][..w], lo, hi, nlx, odd.0);
                    let at = (k - k0) * stride;
                    let put = |o: &mut [u32], v: &[T], s: Scale| o.iter_mut().zip(v).for_each(|(o, v)| *o = v.quantized(s));
                    if is_low {
                        if let Some(ll) = ll.as_deref_mut() {
                            ll[(k - k0) * nlx..][..nlx].copy_from_slice(lo);
                        }
                        if let Some(o) = top.as_deref_mut() {
                            put(&mut o[at + nlx..at + w], hi, scales[0]);
                        }
                    } else if let Some(o) = bottom.as_deref_mut() {
                        put(&mut o[at..at + nlx], lo, scales[1]);
                        put(&mut o[at + nlx..at + w], hi, scales[2]);
                    }
                }
            }
        },
    );
    low
}
/// A row into its low and its high samples.
fn across<T: Value>(row: &[T], lo: &mut Vec<T>, hi: &mut Vec<T>, nl: usize, odd: bool) {
    let w = row.len();
    lo.resize(nl, T::default());
    hi.resize(w - nl, T::default());
    let (a, b) = if odd { (&mut *hi, &mut *lo) } else { (&mut *lo, &mut *hi) };
    for ((a, b), p) in a.iter_mut().zip(b.iter_mut()).zip(row.as_chunks::<2>().0) {
        (*a, *b) = (p[0], p[1]);
    }
    if w % 2 == 1 {
        a[w / 2] = row[w - 1];
    }
    if w == 1 {
        if odd {
            hi[0] = hi[0].double();
        }
        return;
    }
    for step in 0..T::STEPS {
        // the high samples have the low one before them at the same index where the first sample is low
        if step % 2 == 0 { halves(hi, lo, odd, step) } else { halves(lo, hi, !odd, step) }
    }
}
/// A step on one half of a row from the other: before own[k] lies other[k − 1] (`before`) or other[k], the one behind it follows.
#[inline(always)]
fn halves<T: Value>(own: &mut [T], other: &[T], before: bool, step: usize) {
    let (n, m) = (own.len(), other.len());
    let d = before as usize;
    // (a sample at an end sees the one that it has on both sides)
    let at = |k: isize| other[k.clamp(0, m as isize - 1) as usize];
    let inner = d..(m - 1 + d).min(n).max(d);
    for k in (0..d.min(n)).chain(inner.end..n) {
        let k0 = k as isize - d as isize;
        T::step(&mut own[k..k + 1], &[at(k0)], &[at(k0 + 1)], step);
    }
    if inner.start < inner.end {
        let l = inner.len();
        T::step(&mut own[inner], &other[..l], &other[1..1 + l], step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dwt::{self, K, Level};
    /// What `dwt::forward` (written step by step on whole pictures) gives, at every place and size.
    #[test]
    fn strips_are_the_whole() {
        let mut s = 5u64;
        let mut rnd = || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 40) as i32 & 1023
        };
        for (x0, y0, w, h) in [
            (0u32, 0u32, 1usize, 1usize),
            (1, 0, 1, 5),
            (0, 1, 7, 1),
            (3, 0, 9, 1),
            (0, 5, 1, 6),
            (3, 5, 9, 6),
            (2, 1, 16, 13),
            (5, 4, 2, 2),
            (1, 1, 33, 31),
            (0, 0, 130, 77),
            (7, 2, 64, 129),
            (0, 1, 5, 66),
        ] {
            let full = [x0, y0, x0 + w as u32, y0 + h as u32];
            let half = |r: [u32; 4]| r.map(|v| v.div_ceil(2));
            let levels = [half(half(full)), half(full), full];
            let data: Vec<i32> = (0..w * h).map(|_| rnd()).collect();
            let one = Scale { mul: 16.0, most: SIGN - 1 };
            // integers: exact
            let got = analyse(take::<i32>(&data, w, (0, 0), (w, h), 512), &levels, &[[one; 3]; 3]);
            let mut want: Vec<i32> = data.iter().map(|v| v - 512).collect();
            let mut wf: Vec<f32> = want.iter().map(|v| *v as f32).collect();
            for r in [2, 1] {
                let l = levels[r];
                let l = Level { x0: l[0], y0: l[1], x1: l[2], y1: l[3] };
                dwt::forward(&mut want, w, l);
                dwt::forward(&mut wf, w, l);
            }
            let back = |m: u32| (m & !SIGN) as f32 / 16.0 * if m & SIGN != 0 { -1.0 } else { 1.0 };
            for i in 0..w * h {
                assert_eq!(back(got[i]), want[i] as f32, "{w}x{h} at {x0},{y0}: {i}");
            }
            // floats: the scaling of 9/7 is in the scales (a direction of one sample has none)
            let mut low = 1.0f32;
            let mut scales = vec![[one; 3]; 3];
            for r in [2usize, 1] {
                let l = levels[r];
                let k = |n: u32, high: bool| {
                    if n == 1 {
                        1.0
                    } else if high {
                        K
                    } else {
                        1.0 / K
                    }
                };
                let (nx, ny) = (l[2] - l[0], l[3] - l[1]);
                let of = |hx: bool, hy: bool| Scale { mul: 16.0 * low * k(nx, hx) * k(ny, hy), ..one };
                scales[r] = [of(true, false), of(false, true), of(true, true)];
                low *= k(nx, false) * k(ny, false);
            }
            scales[0] = [Scale { mul: 16.0 * low, ..one }; 3];
            let got = analyse(take::<f32>(&data, w, (0, 0), (w, h), 512), &levels, &scales);
            for i in 0..w * h {
                assert!((back(got[i]) - wf[i]).abs() < 0.08, "{w}x{h} at {x0},{y0}: float {i}: {} for {}", back(got[i]), wf[i]);
            }
        }
    }
}
