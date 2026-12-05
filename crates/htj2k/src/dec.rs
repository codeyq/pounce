//! Decoding of one HT code-block (T.814 clause 7).

use crate::bits::{Fwd, Mel, Rev};
use crate::tables::{DEC0, DEC1};
use crate::{Coded, Error};

/// U-VLC prefix (T.814 Table 3, decodeUPrefix) from the next 3 bits of the VLC bit-stream: (bits used, u_pfx).
const PFX: [(u8, u8); 8] = [(3, 5), (1, 1), (2, 2), (1, 1), (3, 3), (1, 1), (2, 2), (1, 1)];

/// Suffix bits of a U-VLC prefix value (decodeUSuffix).
#[inline(always)]
fn sfx_len(pfx: u32) -> u32 {
    match pfx {
        3 => 1,
        5 => 5,
        _ => 0,
    }
}

#[inline(always)]
fn mask(n: u32) -> u64 {
    (1u64 << n) - 1
}

/// Decodes the U-VLC codewords of a quad-pair (clauses 7.3.4 and 7.3.6): prefixes, then suffixes, then extensions, first quad first.
/// `pair_mel` is the MEL symbol of a pair of the first row in which both quads have u_off = 1 (`None` elsewhere).
#[inline(always)]
fn uvlc_pair(vlc: &mut Rev, off0: bool, off1: bool, pair_mel: Option<u32>) -> (u32, u32) {
    let (mut p0, mut p1, mut l0, mut l1) = (0u32, 0u32, 0u32, 0u32);
    if off0 {
        let (n, p) = PFX[(vlc.bits & 7) as usize];
        vlc.consume(n as u32);
        p0 = p as u32;
        l0 = sfx_len(p0);
    }
    if off1 {
        if pair_mel == Some(0) && p0 > 2 {
            // the first quad's u > 2: the second's is 1 or 2, one bit
            p1 = 1 + (vlc.bits & 1) as u32;
            vlc.consume(1);
        } else {
            let (n, p) = PFX[(vlc.bits & 7) as usize];
            vlc.consume(n as u32);
            p1 = p as u32;
            l1 = sfx_len(p1);
        }
    }
    let s0 = (vlc.bits & mask(l0)) as u32;
    vlc.consume(l0);
    let s1 = (vlc.bits & mask(l1)) as u32;
    vlc.consume(l1);
    let x0 = if s0 >= 28 {
        let x = (vlc.bits & 15) as u32;
        vlc.consume(4);
        x
    } else {
        0
    };
    let x1 = if s1 >= 28 {
        let x = (vlc.bits & 15) as u32;
        vlc.consume(4);
        x
    } else {
        0
    };
    let mut u0 = p0 + s0 + 4 * x0;
    let mut u1 = p1 + s1 + 4 * x1;
    if pair_mel == Some(1) {
        u0 += 2;
        u1 += 2;
    }
    (u0, u1)
}

/// U-VLC prefixes of a quad-pair after the first row, at once: index `(u_off0 | u_off1 << 1) << 6 | next 6 bits`; entry bits 0..3
/// prefix bits in all, 3..6 and 6..9 suffix bits of the two quads, 9..12 and 12..15 their u_pfx (decodeUPrefix, decodeUSuffix).
static UPAIR: [u16; 256] = build_upair();

const fn build_upair() -> [u16; 256] {
    let mut t = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let (mode, mut bits) = (i >> 6, i & 63);
        let (mut n, mut e) = (0u16, 0u16);
        let mut q = 0;
        while q < 2 {
            if mode & (1 << q) != 0 {
                let (len, pfx) = PFX[bits & 7];
                bits >>= len;
                n += len as u16;
                let sl = match pfx {
                    3 => 1,
                    5 => 5,
                    _ => 0,
                };
                e |= (sl << (3 + 3 * q)) | ((pfx as u16) << (9 + 3 * q));
            }
            q += 1;
        }
        t[i] = n | e;
        i += 1;
    }
    t
}

/// `uvlc_pair` for quads after the first row, from `UPAIR`.
#[inline(always)]
fn uvlc_pair_next(vlc: &mut Rev, off: usize) -> (u32, u32) {
    let e = UPAIR[(off << 6) | (vlc.bits & 63) as usize] as u32;
    vlc.consume(e & 7);
    let (l0, l1) = ((e >> 3) & 7, (e >> 6) & 7);
    let s = vlc.bits;
    let s0 = (s & mask(l0)) as u32;
    let s1 = ((s >> l0) & mask(l1)) as u32;
    vlc.consume(l0 + l1);
    let mut u0 = ((e >> 9) & 7) + s0;
    let mut u1 = (e >> 12) + s1;
    if s0 >= 28 || s1 >= 28 {
        // U-VLC extensions: magnitudes beyond 2^36, which no block here can have; read so that the error is seen
        if s0 >= 28 {
            u0 += 4 * (vlc.bits & 15) as u32;
            vlc.consume(4);
        }
        if s1 >= 28 {
            u1 += 4 * (vlc.bits & 15) as u32;
            vlc.consume(4);
        }
    }
    (u0, u1)
}

/// Context of a quad in the first row (formula 1) from the decoded entry of the quad on its left.
#[inline(always)]
fn ctx_first(left: u32) -> usize {
    let rho = (left >> 4) & 15;
    (((rho & 3) != 0) as usize) | ((((rho >> 2) & 1) as usize) << 1) | ((((rho >> 3) & 1) as usize) << 2)
}

/// Context of a quad in a later row (formula 2) from the entries of its left quad and of the quads above-left, above, above-right.
#[inline(always)]
fn ctx_next(left: u32, al: u32, a: u32, ar: u32) -> usize {
    // rho bit j is entry bit 4 + j; j: 0 top-left, 1 bottom-left, 2 top-right, 3 bottom-right
    let nw_n = ((al >> 7) | (a >> 5)) & 1;
    let w_sw = ((left >> 6) | (left >> 7)) & 1;
    let ne_nf = ((a >> 7) | (ar >> 5)) & 1;
    (nw_n | (w_sw << 1) | (ne_nf << 2)) as usize
}

/// MagSgn of one quad (clauses 7.3.7 and 7.3.8) from its CxtVLC entry `t` and residual `u`: the four values (LSB at bit-plane `p`)
/// and w of its two bottom samples. `nb` is the OR of w of the four samples above (w = v | 1 for a significant sample, whose
/// exponent is the bit length of w; 0 otherwise). A bound above `umax` sets `bad`.
#[inline(always)]
fn magsgn(ms: &mut Fwd, t: u32, u: u32, nb: u32, first: bool, p: u32, umax: u32, bad: &mut bool) -> ([i32; 4], u32, u32) {
    let rho = (t >> 4) & 15;
    if rho == 0 {
        return ([0; 4], 0, 0);
    }
    let e1 = (t >> 8) & 15;
    let ek = (t >> 12) & 15;
    let kappa = if first || rho & (rho - 1) == 0 { 1 } else { 31 - (nb | 2).leading_zeros() };
    let bound = kappa + u;
    *bad |= bound > umax;
    let bound = bound.min(31);
    // m_n = sigma_n U_q - k_n bits of each sample, at offsets one after the other
    let sig = [rho & 1, (rho >> 1) & 1, (rho >> 2) & 1, rho >> 3];
    let m = [sig[0] * bound - (ek & 1), sig[1] * bound - ((ek >> 1) & 1), sig[2] * bound - ((ek >> 2) & 1), sig[3] * bound - (ek >> 3)];
    let off = [0, m[0], m[0] + m[1], m[0] + m[1] + m[2]];
    let total = off[3] + m[3];
    let mut raw = [0u32; 4];
    if total <= 56 {
        if ms.n < total {
            ms.refill();
        }
        let b = ms.bits;
        ms.consume(total);
        for j in 0..4 {
            raw[j] = ((b >> off[j]) as u32) & ((1u32 << m[j]) - 1);
        }
    } else {
        for j in 0..4 {
            if ms.n < 32 {
                ms.refill();
            }
            raw[j] = (ms.bits as u32) & ((1u32 << m[j]) - 1);
            ms.consume(m[j]);
        }
    }
    let mut val = [0i32; 4];
    let mut wv = [0u32; 4];
    for j in 0..4 {
        let v = raw[j] | (((e1 >> j) & 1) << m[j]);
        let mu = (v >> 1) + sig[j];
        let s = v & 1;
        let mag = (mu << p) as i32;
        val[j] = if s != 0 { mag.wrapping_neg() } else { mag };
        wv[j] = v | sig[j];
    }
    (val, wv[1], wv[3])
}

/// Writes a quad at column `x` of rows `r0`, `r1` (`two`: there is a second row), as far as the block is `w` wide.
#[inline(always)]
fn put(r0: &mut [i32], r1: &mut [i32], x: usize, w: usize, two: bool, v: [i32; 4]) {
    if two && x + 1 < w {
        r0[x..x + 2].copy_from_slice(&[v[0], v[2]]);
        r1[x..x + 2].copy_from_slice(&[v[1], v[3]]);
        return;
    }
    r0[x] = v[0];
    if two {
        r1[x] = v[1];
    }
    if x + 1 < w {
        r0[x + 1] = v[2];
        if two {
            r1[x + 1] = v[3];
        }
    }
}

/// Decodes the cleanup pass: `out` gets the values with their LSB at bit-plane `p`. Each quad-pair's MagSgn bits are decoded right
/// after its VLC bits: the two bit-streams are independent chains that the processor can follow at once.
pub(crate) fn cleanup(cup: &[u8], w: usize, h: usize, p: u32, s_blk: u32, out: &mut [i32], stride: usize) -> Result<(), Error> {
    let lcup = cup.len();
    if lcup < 2 {
        return Err(Error::Damaged("cleanup segment shorter than 2 bytes"));
    }
    let scup = ((cup[lcup - 1] as usize) << 4) | (cup[lcup - 2] & 0x0F) as usize;
    if scup < 2 || scup > lcup || scup > 4079 {
        return Err(Error::Damaged("suffix length of the cleanup segment out of range"));
    }
    let pcup = lcup - scup;
    let mut ms = Fwd::new(&cup[..pcup], true);
    let mut mel = Mel::new(cup, pcup);
    let mut vlc = Rev::vlc(cup, pcup);

    let qw = w.div_ceil(2);
    let qh = h.div_ceil(2);
    // Largest exponent bound a conforming block can have: magnitudes below 2^(s_blk + 1).
    let umax = s_blk + 2;

    // Decoded CxtVLC entries of two quad rows (current and previous), each with one empty entry on both sides. (Every 7-bit word
    // begins with a codeword of every context: no entry of DEC0 or DEC1 is empty.)
    let mut rows = [0u32; 2 * 514];
    // pw[i] = w of the bottom samples of columns 2i-1 and 2i of the row above, OR-ed: the exponent predictors come from it.
    let mut pw = [0u32; 513];
    let mut bad = false;

    for qy in 0..qh {
        let (cur, prev) = if qy & 1 == 0 { (0, 514) } else { (514, 0) };
        let y0 = 2 * qy;
        let two = y0 + 1 < h;
        let (top, rest) = out.split_at_mut(y0 * stride + if two { stride } else { w });
        let r0 = &mut top[y0 * stride..y0 * stride + w];
        let r1: &mut [i32] = if two { &mut rest[..w] } else { &mut [] };
        let mut prev_br = 0u32;
        let mut qx = 0;
        if qy == 0 {
            let mut c = 0usize;
            while qx < qw {
                let has1 = qx + 1 < qw;
                vlc.refill();
                let mut t0 = DEC0[(c << 7) | (vlc.bits & 0x7F) as usize] as u32;
                if c == 0 && mel.sym() == 0 {
                    t0 = 0;
                }
                vlc.consume(t0 & 7);
                rows[cur + qx + 1] = t0;
                let mut t1 = 0;
                if has1 {
                    c = ctx_first(t0);
                    t1 = DEC0[(c << 7) | (vlc.bits & 0x7F) as usize] as u32;
                    if c == 0 && mel.sym() == 0 {
                        t1 = 0;
                    }
                    vlc.consume(t1 & 7);
                    rows[cur + qx + 2] = t1;
                }
                c = ctx_first(t1);
                let off0 = t0 & 8 != 0;
                let off1 = t1 & 8 != 0;
                let pair_mel = if off0 && off1 { Some(mel.sym()) } else { None };
                let (u0, u1) = uvlc_pair(&mut vlc, off0, off1, pair_mel);
                let (v, bl, br) = magsgn(&mut ms, t0, u0, 0, true, p, umax, &mut bad);
                put(r0, r1, 2 * qx, w, two, v);
                pw[qx] = prev_br | bl;
                prev_br = br;
                if has1 {
                    let (v, bl, br) = magsgn(&mut ms, t1, u1, 0, true, p, umax, &mut bad);
                    put(r0, r1, 2 * qx + 2, w, two, v);
                    pw[qx + 1] = prev_br | bl;
                    prev_br = br;
                }
                qx += 2;
            }
        } else {
            let mut left = 0u32;
            while qx < qw {
                let has1 = qx + 1 < qw;
                vlc.refill();
                let al = rows[prev + qx];
                let a = rows[prev + qx + 1];
                let ar = rows[prev + qx + 2];
                let c = ctx_next(left, al, a, ar);
                let mut t0 = DEC1[(c << 7) | (vlc.bits & 0x7F) as usize] as u32;
                if c == 0 && mel.sym() == 0 {
                    t0 = 0;
                }
                vlc.consume(t0 & 7);
                rows[cur + qx + 1] = t0;
                let mut t1 = 0;
                if has1 {
                    let ar2 = rows[prev + qx + 3];
                    let c = ctx_next(t0, a, ar, ar2);
                    t1 = DEC1[(c << 7) | (vlc.bits & 0x7F) as usize] as u32;
                    if c == 0 && mel.sym() == 0 {
                        t1 = 0;
                    }
                    vlc.consume(t1 & 7);
                    rows[cur + qx + 2] = t1;
                }
                left = t1;
                let (u0, u1) = uvlc_pair_next(&mut vlc, (((t0 >> 3) & 1) | ((t1 >> 2) & 2)) as usize);
                let nb0 = pw[qx] | pw[qx + 1];
                let (v, bl, br) = magsgn(&mut ms, t0, u0, nb0, false, p, umax, &mut bad);
                put(r0, r1, 2 * qx, w, two, v);
                pw[qx] = prev_br | bl;
                prev_br = br;
                if has1 {
                    let nb1 = pw[qx + 1] | pw[qx + 2];
                    let (v, bl, br) = magsgn(&mut ms, t1, u1, nb1, false, p, umax, &mut bad);
                    put(r0, r1, 2 * qx + 2, w, two, v);
                    pw[qx + 1] = prev_br | bl;
                    prev_br = br;
                }
                qx += 2;
            }
        }
        pw[qw] = prev_br;
        // The entry after the last quad of the row is read as the above-right neighbour by the next row.
        rows[cur + qw + 1] = 0;
        if bad {
            return Err(Error::Damaged("exponent bound above the bit-planes of the code-block"));
        }
    }
    if ms.overrun() {
        return Err(Error::Damaged("MagSgn bit-stream read past its end"));
    }
    if vlc.overrun() {
        return Err(Error::Damaged("VLC bit-stream read past its start"));
    }
    Ok(())
}

/// Decodes the SigProp pass (clause 7.4) and, if `magref`, the MagRef pass (clause 7.5): `out` holds the cleanup values with their
/// LSB at bit-plane `p` (> 0); refinement bits go to bit-plane p - 1.
pub(crate) fn refine(seg: &[u8], magref: bool, causal: bool, w: usize, h: usize, p: u32, out: &mut [i32], stride: usize) {
    let half = 1i32 << (p - 1);
    // SigProp (the decoder's own scan; the encoder has `crate::refine`)
    let mut sp = Fwd::new(seg, false);
    let mut col = [0u8; 1026];
    let mut above = [0u8; 1026];
    for y0 in (0..h).step_by(4) {
        let rows = (h - y0).min(4);
        let below = !causal && y0 + 4 < h;
        if rows == 4 {
            sigprop_stripe(out, &mut sp, stride, w, y0, 4, below, p, half, &mut col, &mut above);
        } else {
            sigprop_stripe(out, &mut sp, stride, w, y0, rows, below, p, half, &mut col, &mut above);
        }
    }
    if !magref {
        return;
    }
    // MagRef, a stripe column at a time: its significant samples take the next bits, in order
    let mut mr = Rev::magref(seg);
    for y0 in (0..h).step_by(4) {
        let rows = (h - y0).min(4);
        if rows == 4 {
            magref_stripe(out, &mut mr, stride, w, y0, 4, p, half);
        } else {
            magref_stripe(out, &mut mr, stride, w, y0, rows, p, half);
        }
    }
}

/// SigProp of one stripe (clause 7.4). Per column a mask: bit 0 the row above (significance or refinement value, final), bits 1..=4
/// the rows of the stripe (as the scan goes), bit 5 the row below (cleanup significance; not with vertically causal contexts).
/// A sample takes a bit when it is not significant and a neighbour is; refinement values of samples later in the scan are still 0.
#[inline(always)]
fn sigprop_stripe(
    out: &mut [i32],
    sp: &mut Fwd,
    stride: usize,
    w: usize,
    y0: usize,
    rows: usize,
    below: bool,
    p: u32,
    half: i32,
    col: &mut [u8; 1026],
    above: &mut [u8; 1026],
) {
    let cols = &mut col[1..w + 1];
    cols.copy_from_slice(&above[1..w + 1]);
    for r in 0..rows + below as usize {
        let row = &out[(y0 + r) * stride..(y0 + r) * stride + w];
        let shift = if r < rows { r + 1 } else { 5 };
        for (c, &v) in cols.iter_mut().zip(row) {
            *c |= ((v.unsigned_abs() >> p != 0) as u8) << shift;
        }
    }
    for x0 in (0..w).step_by(4) {
        let x1 = (x0 + 4).min(w);
        // at most 16 bits for the magnitudes of the group, 16 for its signs
        if sp.n < 16 {
            sp.refill();
        }
        let mut bits = sp.bits;
        let mut used = 0;
        let mut new = 0u32;
        for x in x0..x1 {
            let spread = |v: u8| v | (v << 1) | (v >> 1);
            let side = spread(col[x]) | spread(col[x + 2]);
            let mut c = col[x + 1];
            let sig0 = c;
            for r in 0..rows {
                let m = 2u8 << r;
                let take = ((c & m == 0) & ((side | (c << 1) | (c >> 1)) & m != 0)) as u32;
                let b = (bits as u8) & take as u8;
                bits >>= take;
                used += take;
                c |= m & b.wrapping_neg();
            }
            col[x + 1] = c;
            new |= (((c ^ sig0) >> 1) as u32) << (4 * (x - x0));
        }
        sp.consume(used);
        if new != 0 {
            if sp.n < 16 {
                sp.refill();
            }
            let mut sb = sp.bits;
            sp.consume(new.count_ones());
            while new != 0 {
                let i = new.trailing_zeros() as usize;
                let s = (sb as i32 & 1).wrapping_neg();
                sb >>= 1;
                out[(y0 + i % 4) * stride + x0 + i / 4] = (half ^ s) - s;
                new &= new - 1;
            }
        }
    }
    for x in 0..w {
        above[x + 1] = (col[x + 1] >> rows) & 1;
    }
}

/// MagRef of one stripe, a column at a time: its significant samples take the next bits, in order.
#[inline(always)]
fn magref_stripe(out: &mut [i32], mr: &mut Rev, stride: usize, w: usize, y0: usize, rows: usize, p: u32, half: i32) {
    {
        let sig = |o: &[i32], x: usize, y: usize| o[y * stride + x].unsigned_abs() >> p != 0;
        for x in 0..w {
            let mut mask = 0u32;
            for r in 0..rows {
                mask |= (sig(out, x, y0 + r) as u32) << r;
            }
            if mask == 0 {
                continue;
            }
            if mr.n < 4 {
                mr.refill();
            }
            let n = mask.count_ones();
            let b = mr.bits as u32 & ((1 << n) - 1);
            mr.consume(n);
            let spread = SPREAD[((mask << 4) | b) as usize] as i32;
            for r in 0..rows {
                let v = &mut out[(y0 + r) * stride + x];
                let s = *v >> 31;
                *v += ((half * ((spread >> r) & 1)) ^ s) - s;
            }
        }
    }
}

/// The bits `b` taken by the rows set in `mask`, put in those rows: index `mask << 4 | b`.
static SPREAD: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let (mask, b) = (i >> 4, i & 15);
        let (mut k, mut out, mut r) = (0, 0, 0);
        while r < 4 {
            if mask & (1 << r) != 0 {
                out |= ((b >> k) & 1) << r;
                k += 1;
            }
            r += 1;
        }
        t[i] = out as u8;
        i += 1;
    }
    t
};

/// See `crate::decode`.
pub(crate) fn decode(b: &Coded, out: &mut [i32], stride: usize) -> Result<u8, Error> {
    let (w, h) = (b.width, b.height);
    if w == 0 || h == 0 {
        return Ok(b.mb);
    }
    if w > 1024 || h > 1024 || w * h > 4096 {
        return Err(Error::Unsupported("code-block larger than T.800 allows"));
    }
    if stride < w || (h - 1).checked_mul(stride).and_then(|n| n.checked_add(w)).is_none_or(|n| out.len() < n) {
        return Err(Error::Unsupported("output smaller than the code-block"));
    }
    let empty = |out: &mut [i32]| {
        for y in 0..h {
            out[y * stride..y * stride + w].fill(0);
        }
    };
    if b.mb > 30 {
        empty(out);
        return Err(Error::Unsupported("more than 30 magnitude bit-planes"));
    }
    if b.passes == 0 {
        empty(out);
        return Ok(b.mb);
    }
    let mb = b.mb as u32;
    let s_blk = b.zero as u32 + (b.passes as u32 - 1) / 3;
    if s_blk >= mb {
        empty(out);
        return Err(Error::Damaged("more missing bit-planes than the sub-band has"));
    }
    let p = mb - 1 - s_blk;
    let z = (b.passes as u32 - 1) % 3 + 1;
    if b.cleanup > b.data.len() {
        empty(out);
        return Err(Error::Damaged("cleanup segment longer than the data"));
    }
    if b.cleanup == 0 {
        // Z_blk = 0 (T.814 clause 7.1.1): every value is 0.
        empty(out);
        return Ok(b.mb);
    }
    let (cup, rf) = b.data.split_at(b.cleanup);
    let mut zblk = z;
    if rf.is_empty() || p == 0 {
        // Z_blk = 1 (Annex B.3) when the refinement segment is empty; and nothing can refine below bit-plane 0.
        zblk = 1;
    }
    if let Err(e) = cleanup(cup, w, h, p, s_blk, out, stride) {
        empty(out);
        return Err(e);
    }
    if zblk == 1 {
        return Ok(p as u8);
    }
    refine(rf, zblk == 3, b.causal, w, h, p, out, stride);
    Ok(p as u8 - 1)
}
