//! The inverse of CineForm's 2/6 wavelet, in the integer arithmetic of the SDK's decoder (`InvertSpatialQuant16s`, `InvertSpatialQuantDescale16s`,
//! `InvertSpatialQuant1x16s` in `Codec/spatial.c`, `InvertHorizontalStrip16s*` in `Codec/InvertHorizontalStrip16s.c`): the vertical step halves,
//! the horizontal one halves, keeps or doubles as the prescale of the level says (0, 1, 2); every result is kept in 16 bits.

/// One plane of 16-bit coefficients.
#[derive(Clone, Default)]
pub struct Plane {
    pub w: usize,
    pub h: usize,
    pub v: Vec<i16>,
}
impl Plane {
    pub fn new(w: usize, h: usize) -> Plane {
        Plane { w, h, v: vec![0; w * h] }
    }
    #[inline(always)]
    pub fn row(&self, y: usize) -> &[i16] {
        &self.v[y * self.w..][..self.w]
    }
}

#[inline(always)]
fn sat(x: i32) -> i16 {
    x.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// The vertical step of band row `y` of `h`: the lowpass rows filtered, the highpass row `high` added to the even and taken from the odd result, both
/// halved. `shifted`: the bottom row is filtered from the three rows above it, as `InvertSpatialQuantOverflowProtected16s` does (it leaves its
/// pointer one row behind).
fn vertical(b: &Plane, high: &[i16], y: usize, shifted: bool, even: &mut [i16], odd: &mut [i16]) {
    let h = b.h;
    let (e, o) = (&mut even[..b.w], &mut odd[..b.w]);
    if y == 0 {
        let (a, n, c) = (b.row(0), b.row(1), b.row(2));
        for x in 0..b.w {
            let (a, n, c, hi) = (a[x] as i32, n[x] as i32, c[x] as i32, high[x] as i32);
            e[x] = sat((((11 * a - 4 * n + c + 4) >> 3) + hi) >> 1);
            o[x] = sat((((5 * a + 4 * n - c + 4) >> 3) - hi) >> 1);
        }
    } else if y == h - 1 {
        let up = (shifted && h >= 4) as usize;
        let (a, n, c) = (b.row(y - up), b.row(y - 1 - up), b.row(y - 2 - up));
        for x in 0..b.w {
            let (a, n, c, hi) = (a[x] as i32, n[x] as i32, c[x] as i32, high[x] as i32);
            e[x] = sat((((5 * a + 4 * n - c + 4) >> 3) + hi) >> 1);
            o[x] = sat((((11 * a - 4 * n + c + 4) >> 3) - hi) >> 1);
        }
    } else {
        let (p, a, q) = (b.row(y - 1), b.row(y), b.row(y + 1));
        for x in 0..b.w {
            let (p, a, q, hi) = (p[x] as i32, a[x] as i32, q[x] as i32, high[x] as i32);
            e[x] = sat((((p - q + 4) >> 3) + a + hi) >> 1);
            o[x] = sat((((q - p + 4) >> 3) + a - hi) >> 1);
        }
    }
}

/// The horizontal step of a row: `out` gets 2n values, halved, kept or doubled (prescale 0, 1, 2).
#[inline(always)]
fn horizontal(low: &[i16], high: &[i16], prescale: u8, out: &mut [i16]) {
    match prescale {
        0 => horizontal_by::<0>(low, high, out),
        1 => horizontal_by::<1>(low, high, out),
        _ => horizontal_by::<2>(low, high, out),
    }
}

/// (one for every prescale, so that the loop has no branch)
#[inline(always)]
fn horizontal_by<const P: u8>(low: &[i16], high: &[i16], out: &mut [i16]) {
    let n = low.len();
    let scale = |v: i32| -> i16 {
        sat(if P == 0 {
            v >> 1
        } else if P == 1 {
            v
        } else {
            v << 1
        })
    };
    let (a, b, c) = (low[0] as i32, low[1] as i32, low[2] as i32);
    out[0] = scale(((11 * a - 4 * b + c + 4) >> 3) + high[0] as i32);
    out[1] = scale(((5 * a + 4 * b - c + 4) >> 3) - high[0] as i32);
    let (before, here, after, hi) = (&low[..n - 2], &low[1..n - 1], &low[2..], &high[1..n - 1]);
    for (((o, &p), &a), (&q, &h)) in out[2..2 * n - 2].as_chunks_mut::<2>().0.iter_mut().zip(before).zip(here).zip(after.iter().zip(hi)) {
        let (p, a, q, h) = (p as i32, a as i32, q as i32, h as i32);
        o[0] = scale(((p - q + 4) >> 3) + a + h);
        o[1] = scale(((q - p + 4) >> 3) + a - h);
    }
    let (a, b, c) = (low[n - 1] as i32, low[n - 2] as i32, low[n - 3] as i32);
    out[2 * n - 2] = scale(((5 * a + 4 * b - c + 4) >> 3) + high[n - 1] as i32);
    out[2 * n - 1] = scale(((11 * a - 4 * b + c + 4) >> 3) - high[n - 1] as i32);
}

/// Inverts band rows `rows` of one level (bands `ll`, `lh`: horizontal highpass, `hl`: vertical highpass, `hh`, each w × h, w and h at least 3):
/// `row` is given every output row (2w values) with its number.
fn invert_rows(
    ll: &Plane,
    lh: &Plane,
    hl: &Plane,
    hh: &Plane,
    prescale: u8,
    shifted: bool,
    rows: std::ops::Range<usize>,
    mut row: impl FnMut(usize, &[i16]),
) {
    let w = ll.w;
    let (mut el, mut ol, mut eh, mut oh) = (vec![0i16; w], vec![0i16; w], vec![0i16; w], vec![0i16; w]);
    let mut out = vec![0i16; 2 * w];
    for y in rows {
        vertical(ll, hl.row(y), y, shifted, &mut el, &mut ol);
        vertical(lh, hh.row(y), y, false, &mut eh, &mut oh);
        horizontal(&el, &eh, prescale, &mut out);
        row(2 * y, &out);
        horizontal(&ol, &oh, prescale, &mut out);
        row(2 * y + 1, &out);
    }
}

/// Band rows a thread takes.
fn share(h: usize, threads: usize) -> usize {
    h.div_ceil(threads.max(1)).max(8)
}

/// Inverts one level in full, on `threads` threads.
pub fn invert(ll: &Plane, lh: &Plane, hl: &Plane, hh: &Plane, prescale: u8, shifted: bool, threads: usize) -> Plane {
    let (w, h) = (ll.w, ll.h);
    let mut out = Plane::new(2 * w, 2 * h);
    let per = share(h, threads);
    std::thread::scope(|s| {
        for (k, part) in out.v.chunks_mut(per * 4 * w).enumerate() {
            let (start, end) = (k * per, ((k + 1) * per).min(h));
            let mut work = move || {
                invert_rows(ll, lh, hl, hh, prescale, shifted, start..end, |y, r| {
                    part[(y - 2 * start) * 2 * w..][..2 * w].copy_from_slice(r)
                })
            };
            if end == h {
                work()
            } else {
                s.spawn(work);
            }
        }
    });
    out
}

/// Inverts the last level straight into samples: the first `width` × `height` of the output, each made by `finish`.
pub fn invert_into(
    ll: &Plane,
    lh: &Plane,
    hl: &Plane,
    hh: &Plane,
    width: usize,
    height: usize,
    threads: usize,
    finish: impl Fn(i16) -> u16 + Sync,
) -> Vec<u16> {
    let h = ll.h;
    let mut data = vec![0u16; width * height];
    let per = share(h, threads);
    let finish = &finish;
    std::thread::scope(|s| {
        for (k, part) in data.chunks_mut(per * 2 * width).enumerate() {
            let (start, end) = (k * per, ((k + 1) * per).min(h).min(height.div_ceil(2)));
            let mut work = move || {
                invert_rows(ll, lh, hl, hh, 0, false, start..end, |y, r| {
                    if let Some(o) = part.get_mut((y - 2 * start) * width..(y - 2 * start + 1) * width) {
                        for (o, &v) in o.iter_mut().zip(&r[..width]) {
                            *o = finish(v);
                        }
                    }
                })
            };
            if end >= h.min(height.div_ceil(2)) {
                work()
            } else {
                s.spawn(work);
            }
        }
    });
    data
}

/// Inverts the last level of an interlaced picture straight into samples (`TransformInverseFrameToBuffer` of `Codec/decoder.c`,
/// `InvertInterlacedRow16sToV210` of `Codec/temporal.c`): every band row is inverted horizontally, the lowpass bands into the sum of the two fields
/// and the highpass bands into their difference; the upper field is half their difference, the lower one half their sum.
pub fn invert_fields_into(
    ll: &Plane,
    lh: &Plane,
    hl: &Plane,
    hh: &Plane,
    width: usize,
    height: usize,
    threads: usize,
    finish: impl Fn(i16) -> u16 + Sync,
) -> Vec<u16> {
    let (w, h) = (ll.w, ll.h);
    let mut data = vec![0u16; width * height];
    let per = share(h, threads);
    let finish = &finish;
    std::thread::scope(|s| {
        for (k, part) in data.chunks_mut(per * 2 * width).enumerate() {
            let (start, end) = (k * per, ((k + 1) * per).min(h).min(height.div_ceil(2)));
            let mut work = move || {
                let (mut sum, mut difference) = (vec![0i16; 2 * w], vec![0i16; 2 * w]);
                for y in start..end {
                    horizontal(ll.row(y), lh.row(y), 0, &mut sum);
                    horizontal(hl.row(y), hh.row(y), 0, &mut difference);
                    for (field, sign) in [(0, -1), (1, 1)] {
                        if let Some(o) = part.get_mut((2 * (y - start) + field) * width..(2 * (y - start) + field + 1) * width) {
                            for ((o, &a), &b) in o.iter_mut().zip(&sum[..width]).zip(&difference[..width]) {
                                *o = finish(sat((a as i32 + sign * b as i32) >> 1));
                            }
                        }
                    }
                }
            };
            if end >= h.min(height.div_ceil(2)) {
                work()
            } else {
                s.spawn(work);
            }
        }
    });
    data
}
