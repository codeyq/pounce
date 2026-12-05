//! The scans of the HT SigProp and MagRef passes (T.814 clauses 7.4 and 7.5) as the encoder makes them: stripes of four rows,
//! column by column, top to bottom. Without branches on the bits themselves: `bit(st, x, y, take)` writes one bit when `take` is 1
//! and none when it is 0, and returns it (0 when none). The decoder has its own scans (`dec::refine`), so that the tests see the
//! two disagree when one of them is wrong.

/// SigProp: every sample not significant in the cleanup pass (`sig`) that has a significant neighbour (cleanup significance, or a
/// refinement value of 1 earlier in the scan) takes a bit, its refinement value. After each group of four columns `sign` is called
/// for those that became significant, in the same order. With `causal`, the row below a stripe is not a neighbour.
///
/// Per column of the stripe a mask: bit 0 the row above (significance or refinement value, final), bits 1..=4 the rows of the
/// stripe (as the scan goes), bit 5 the row below (cleanup significance).
#[inline(always)]
pub(crate) fn sigprop<T>(
    st: &mut T,
    w: usize,
    h: usize,
    causal: bool,
    sig: impl Fn(&T, usize, usize) -> bool,
    mut bit: impl FnMut(&mut T, usize, usize, u32) -> u32,
    mut sign: impl FnMut(&mut T, usize, usize),
) {
    let mut col = [0u8; 1026];
    let mut above = [0u8; 1026];
    for y0 in (0..h).step_by(4) {
        let rows = (h - y0).min(4);
        let below = !causal && y0 + 4 < h;
        // a stripe of four rows (all but maybe the last) with loops of known length
        if rows == 4 {
            stripe(st, w, y0, 4, below, &mut col, &mut above, &sig, &mut bit, &mut sign);
        } else {
            stripe(st, w, y0, rows, below, &mut col, &mut above, &sig, &mut bit, &mut sign);
        }
    }
}

#[inline(always)]
fn stripe<T>(
    st: &mut T,
    w: usize,
    y0: usize,
    rows: usize,
    below: bool,
    col: &mut [u8; 1026],
    above: &mut [u8; 1026],
    sig: &impl Fn(&T, usize, usize) -> bool,
    bit: &mut impl FnMut(&mut T, usize, usize, u32) -> u32,
    sign: &mut impl FnMut(&mut T, usize, usize),
) {
    for x in 0..w {
        let mut c = above[x + 1];
        for r in 0..rows {
            c |= (sig(st, x, y0 + r) as u8) << (r + 1);
        }
        if below {
            c |= (sig(st, x, y0 + 4) as u8) << 5;
        }
        col[x + 1] = c;
    }
    for x0 in (0..w).step_by(4) {
        let x1 = (x0 + 4).min(w);
        let mut new = 0u32;
        for x in x0..x1 {
            let spread = |v: u8| v | (v << 1) | (v >> 1);
            let side = spread(col[x]) | spread(col[x + 2]);
            let mut c = col[x + 1];
            let sig0 = c;
            for r in 0..rows {
                let m = 2u8 << r;
                let take = (c & m == 0) as u32 & ((side | (c << 1) | (c >> 1)) & m != 0) as u32;
                let b = bit(st, x, y0 + r, take) as u8;
                c |= m & b.wrapping_neg();
            }
            col[x + 1] = c;
            new |= (((c ^ sig0) >> 1) as u32) << (4 * (x - x0));
        }
        while new != 0 {
            let i = new.trailing_zeros() as usize;
            sign(st, x0 + i / 4, y0 + i % 4);
            new &= new - 1;
        }
    }
    for x in 0..w {
        above[x + 1] = (col[x + 1] >> rows) & 1;
    }
}

/// MagRef: every sample significant in the cleanup pass takes a bit, in the stripe scan; `bit` is called for every sample.
#[inline(always)]
pub(crate) fn magref<T>(
    st: &mut T,
    w: usize,
    h: usize,
    sig: impl Fn(&T, usize, usize) -> bool,
    mut bit: impl FnMut(&mut T, usize, usize, u32),
) {
    for y0 in (0..h).step_by(4) {
        let y1 = (y0 + 4).min(h);
        for x in 0..w {
            for y in y0..y1 {
                let take = sig(st, x, y) as u32;
                bit(st, x, y, take);
            }
        }
    }
}
