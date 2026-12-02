// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! The inverse transform, bit by bit the integer one that every ffmpeg based tool uses for this codec ("simple idct"): 16-bit rows, then columns, all
//! sums modulo 2^32. Loops run over eight rows (or columns) at once so that the compiler turns lanes into vectors.

/// Coefficients stored by columns: `c[column * 8 + row]`.
pub(crate) type Coefs = [i16; 64];

/// Constants for one sample depth.
pub(crate) trait Depth {
    const W: [i32; 8];
    const ROW_SHIFT: u32;
    const COL_SHIFT: u32;
    const BITS: u32;
    const MAX: i32 = (1 << Self::BITS) - 1;
    /// ffmpeg shifts the first coefficient of a row that has no other one instead of multiplying it, which amounts to a weight of one more.
    const DC_EXTRA: i32;
}
pub(crate) struct D8;
impl Depth for D8 {
    const W: [i32; 8] = [16383, 22725, 21407, 19266, 16383, 12873, 8867, 4520];
    const ROW_SHIFT: u32 = 11;
    const COL_SHIFT: u32 = 20;
    const BITS: u32 = 8;
    const DC_EXTRA: i32 = 1;
}
pub(crate) struct D10;
impl Depth for D10 {
    const W: [i32; 8] = [16384, 22725, 21407, 19265, 16384, 12873, 8867, 4520];
    const ROW_SHIFT: u32 = 12;
    const COL_SHIFT: u32 = 19;
    const BITS: u32 = 10;
    const DC_EXTRA: i32 = 0;
}
pub(crate) struct D12;
impl Depth for D12 {
    const W: [i32; 8] = [32767, 45451, 42813, 38531, 32767, 25746, 17734, 9041];
    const ROW_SHIFT: u32 = 16;
    const COL_SHIFT: u32 = 17;
    const BITS: u32 = 12;
    const DC_EXTRA: i32 = 1;
}

/// One 8-point transform of the inputs `x`; `dc` is the first input's product with the rounding included. `LOW`: inputs 4..8 are zero.
#[inline(always)]
fn butterfly<D: Depth, const LOW: bool>(dc: i32, x: [i32; 8]) -> [i32; 8] {
    let w = &D::W;
    let m = |k: usize, i: usize| x[i].wrapping_mul(w[k]);
    let sum = |a: i32, b: i32| a.wrapping_add(b);
    let dif = |a: i32, b: i32| a.wrapping_sub(b);
    let mut e = [sum(dc, m(2, 2)), sum(dc, m(6, 2)), dif(dc, m(6, 2)), dif(dc, m(2, 2))];
    let mut o = [sum(m(1, 1), m(3, 3)), dif(m(3, 1), m(7, 3)), dif(m(5, 1), m(1, 3)), dif(m(7, 1), m(5, 3))];
    if !LOW {
        e[0] = sum(sum(e[0], m(4, 4)), m(6, 6));
        e[1] = dif(dif(e[1], m(4, 4)), m(2, 6));
        e[2] = sum(dif(e[2], m(4, 4)), m(2, 6));
        e[3] = dif(sum(e[3], m(4, 4)), m(6, 6));
        o[0] = sum(sum(o[0], m(5, 5)), m(7, 7));
        o[1] = dif(dif(o[1], m(1, 5)), m(5, 7));
        o[2] = sum(sum(o[2], m(7, 5)), m(3, 7));
        o[3] = dif(sum(o[3], m(3, 5)), m(1, 7));
    }
    [sum(e[0], o[0]), sum(e[1], o[1]), sum(e[2], o[2]), sum(e[3], o[3]), dif(e[3], o[3]), dif(e[2], o[2]), dif(e[1], o[1]), dif(e[0], o[0])]
}
/// What `rows` leaves for `columns`: the left and the right half of the block, row by row.
type Halves = [[[i16; 4]; 8]; 2];

/// Transforms the rows. A call of its own, and halves as the form of the result, because the compiler then finds vector code without a transposition
/// (interleaved stores here, four lanes from each half there).
#[inline(never)]
fn rows<D: Depth, const LOW: bool>(c: &Coefs, [left, right]: &mut Halves) {
    for r in 0..8 {
        let x: [i32; 8] = std::array::from_fn(|k| c[k * 8 + r] as i32);
        let alone = i32::from(x[1] | x[2] | x[3] | x[4] | x[5] | x[6] | x[7] == 0);
        let dc = x[0].wrapping_mul(D::W[4]).wrapping_add(1 << (D::ROW_SHIFT - 1)).wrapping_add(x[0] & -(alone * D::DC_EXTRA));
        let y = butterfly::<D, LOW>(dc, x).map(|y| (y >> D::ROW_SHIFT) as i16);
        left[r] = [y[0], y[1], y[2], y[3]];
        right[r] = [y[4], y[5], y[6], y[7]];
    }
}
#[inline(never)]
fn columns<D: Depth, const LOW: bool>([a, b]: &Halves, out: &mut [u16; 64]) {
    let m: [[i16; 8]; 8] = std::array::from_fn(|k| [a[k][0], a[k][1], a[k][2], a[k][3], b[k][0], b[k][1], b[k][2], b[k][3]]);
    for i in 0..8 {
        let x: [i32; 8] = std::array::from_fn(|k| m[k][i] as i32);
        let y = butterfly::<D, LOW>(column_dc::<D>(x[0]), x);
        for k in 0..8 {
            out[k * 8 + i] = (y[k] >> D::COL_SHIFT).clamp(0, D::MAX) as u16;
        }
    }
}
#[inline(always)]
fn column_dc<D: Depth>(x: i32) -> i32 {
    x.wrapping_add((1 << (D::COL_SHIFT - 1)) / D::W[4]).wrapping_mul(D::W[4])
}

/// Inverse transform and clipping. `last` is the scan position of the last coefficient that is not zero.
pub(crate) fn idct<D: Depth>(c: &Coefs, last: usize, out: &mut [u16; 64]) {
    let mut t = [[[0i16; 4]; 8]; 2];
    match last {
        0 => {
            let x = c[0] as i32 * (D::W[4] + D::DC_EXTRA) + (1 << (D::ROW_SHIFT - 1));
            let v = column_dc::<D>((x >> D::ROW_SHIFT) as i16 as i32) >> D::COL_SHIFT;
            *out = [v.clamp(0, D::MAX) as u16; 64];
        }
        // the first ten positions of the scan lie in the first four rows and columns
        1..=9 => {
            rows::<D, true>(c, &mut t);
            columns::<D, true>(&t, out);
        }
        _ => {
            rows::<D, false>(c, &mut t);
            columns::<D, false>(&t, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The plain form of the transform, value by value, as the reference decoder computes it.
    fn plain<D: Depth>(c: &Coefs, shortcut: fn(i32) -> i32) -> Vec<u16> {
        let cosine = |x: &[i64; 8], dc: i64| -> [i64; 8] {
            let w: [i64; 8] = std::array::from_fn(|k| D::W[k] as i64);
            let e = [
                dc + w[2] * x[2] + w[4] * x[4] + w[6] * x[6],
                dc + w[6] * x[2] - w[4] * x[4] - w[2] * x[6],
                dc - w[6] * x[2] - w[4] * x[4] + w[2] * x[6],
                dc - w[2] * x[2] + w[4] * x[4] - w[6] * x[6],
            ];
            let o = [
                w[1] * x[1] + w[3] * x[3] + w[5] * x[5] + w[7] * x[7],
                w[3] * x[1] - w[7] * x[3] - w[1] * x[5] - w[5] * x[7],
                w[5] * x[1] - w[1] * x[3] + w[7] * x[5] + w[3] * x[7],
                w[7] * x[1] - w[5] * x[3] + w[3] * x[5] - w[1] * x[7],
            ];
            std::array::from_fn(|k| if k < 4 { e[k] + o[k] } else { e[7 - k] - o[7 - k] })
        };
        let mut m = [[0i64; 8]; 8];
        for (r, m) in m.iter_mut().enumerate() {
            let x: [i64; 8] = std::array::from_fn(|k| c[k * 8 + r] as i64);
            *m = if x[1..].iter().all(|&v| v == 0) {
                [shortcut(x[0] as i32) as i16 as i64; 8]
            } else {
                cosine(&x, x[0] * D::W[4] as i64 + (1 << (D::ROW_SHIFT - 1))).map(|v| (v as i32 >> D::ROW_SHIFT) as i16 as i64)
            };
        }
        let mut out = vec![0; 64];
        for i in 0..8 {
            let x: [i64; 8] = std::array::from_fn(|k| m[k][i]);
            let dc = (x[0] + ((1 << (D::COL_SHIFT - 1)) / D::W[4]) as i64) * D::W[4] as i64;
            for (k, v) in cosine(&x, dc).into_iter().enumerate() {
                out[k * 8 + i] = (v as i32 >> D::COL_SHIFT).clamp(0, D::MAX) as u16;
            }
        }
        out
    }
    fn compare<D: Depth>(shortcut: fn(i32) -> i32) {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for n in 0..20000 {
            let mut c = [0i16; 64];
            // how many coefficients, how large
            let (last, bits) = ((next() % 64) as usize, 1 + next() % 16);
            for (i, &at) in crate::row::SCAN.iter().enumerate().take(last + 1) {
                if i == 0 || i == last || next() % 3 == 0 {
                    c[at as usize] = (next() as i16) >> (16 - bits);
                }
            }
            let mut out = [0; 64];
            idct::<D>(&c, last, &mut out);
            assert_eq!(out[..], plain::<D>(&c, shortcut)[..], "case {n}: {c:?}");
        }
    }
    #[test]
    fn equals_the_plain_form() {
        compare::<D8>(|x| x << 3);
        compare::<D10>(|x| x << 2);
        compare::<D12>(|x| (x + 1) >> 1);
    }
}
