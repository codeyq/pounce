//! Encoding of one HT code-block: a cleanup pass, and if asked a SigProp and a MagRef pass (T.814 Annex F, informative; the
//! packers and terminations are those of clause F.4).

use crate::tables::{ENC0, ENC1};
use crate::{Encoded, Options};

/// MagSgn and SigProp packer: bits forwards from each byte's LSB; after a 0xFF byte only 7 bits (emitMagSgnBits, emitSPBit).
struct FwdPack {
    buf: Vec<u8>,
    acc: u64,
    n: u32,
    last_ff: bool,
}

impl FwdPack {
    fn new(cap: usize) -> Self {
        FwdPack { buf: Vec::with_capacity(cap), acc: 0, n: 0, last_ff: false }
    }

    /// Puts the `m` (at most 56) low bits of `v`, which has none above them.
    #[inline(always)]
    fn put(&mut self, v: u64, m: u32) {
        if self.n + m > 63 {
            self.flush();
        }
        self.acc |= v << self.n;
        self.n += m;
    }

    /// Writes every whole byte: all at once when none of them is 0xFF.
    #[inline(always)]
    fn flush(&mut self) {
        let k = self.n / 8;
        if k > 0 && !self.last_ff {
            let keep = (1u64 << (8 * k)) - 1;
            let x = !self.acc;
            if (x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080) & keep == 0 {
                self.buf.extend_from_slice(&self.acc.to_le_bytes()[..k as usize]);
                self.acc >>= 8 * k;
                self.n -= 8 * k;
                return;
            }
        }
        loop {
            let max = if self.last_ff { 7 } else { 8 };
            if self.n < max {
                break;
            }
            let b = (self.acc & ((1 << max) - 1)) as u8;
            self.buf.push(b);
            self.acc >>= max;
            self.n -= max;
            self.last_ff = b == 0xFF;
        }
    }

    /// termMSPacker.
    fn term_magsgn(mut self) -> Vec<u8> {
        self.flush();
        if self.n > 0 {
            let max = if self.last_ff { 7 } else { 8 };
            let b = (self.acc | (((1u64 << max) - 1) & !((1u64 << self.n) - 1))) as u8;
            if b != 0xFF {
                self.buf.push(b);
            }
        } else if self.last_ff {
            self.buf.pop();
        }
        self.buf
    }
}

/// VLC and MagRef packer: bits from each byte's LSB, bytes to be reversed; a byte whose 7 LSBs would all be 1 after a byte above
/// 0x8F gets only 7 bits (emitVLCBits, emitMRBit).
struct RevPack {
    buf: Vec<u8>,
    acc: u64,
    n: u32,
    last: u8,
}

impl RevPack {
    /// initVLCPacker: a first byte 0xFF and 4 bits 1, which the suffix length replaces.
    fn vlc(cap: usize) -> Self {
        let mut buf = Vec::with_capacity(cap);
        buf.push(0xFF);
        RevPack { buf, acc: 0xF, n: 4, last: 0xFF }
    }

    /// initMRPacker.
    fn magref(cap: usize) -> Self {
        RevPack { buf: Vec::with_capacity(cap), acc: 0, n: 0, last: 0xFF }
    }

    /// Puts the `m` (at most 56) low bits of `v`, which has none above them.
    #[inline(always)]
    fn put(&mut self, v: u64, m: u32) {
        if self.n + m > 63 {
            self.flush();
        }
        self.acc |= v << self.n;
        self.n += m;
    }

    /// Writes every whole byte (with the stuffing a byte after one above 0x8F may need): four at a time while none of them
    /// can need it.
    #[inline(always)]
    fn flush(&mut self) {
        let k = self.n / 8;
        if k > 0 {
            let keep = (1u64 << (8 * k)) - 1;
            let x = !(self.acc | 0x8080_8080_8080_8080);
            if (x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080) & keep == 0 {
                let b = self.acc.to_le_bytes();
                self.buf.extend_from_slice(&b[..k as usize]);
                self.last = b[k as usize - 1];
                self.acc >>= 8 * k;
                self.n -= 8 * k;
                return;
            }
        }
        loop {
            let stuff = self.n >= 7 && self.last > 0x8F && self.acc & 0x7F == 0x7F;
            if stuff {
                self.buf.push(0x7F);
                self.acc >>= 7;
                self.n -= 7;
                self.last = 0x7F;
            } else if self.n >= 8 {
                let b = self.acc as u8;
                self.buf.push(b);
                self.acc >>= 8;
                self.n -= 8;
                self.last = b;
            } else {
                break;
            }
        }
    }
}

/// MEL encoder (initMELEncoder, encodeMEL, termMEL) with its packer (emitMELBit): bits from each byte's MSB, after 0xFF only 7.
struct MelEnc {
    buf: Vec<u8>,
    tmp: u32,
    rem: u32,
    k: usize,
    run: u32,
    t: u32,
}

const MEL_E: [u32; 13] = [0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 5];

impl MelEnc {
    fn new() -> Self {
        MelEnc { buf: Vec::with_capacity(64), tmp: 0, rem: 8, k: 0, run: 0, t: 1 }
    }

    fn bit(&mut self, b: u32) {
        self.tmp = 2 * self.tmp + b;
        self.rem -= 1;
        if self.rem == 0 {
            self.buf.push(self.tmp as u8);
            self.rem = if self.tmp == 0xFF { 7 } else { 8 };
            self.tmp = 0;
        }
    }

    #[inline]
    fn sym(&mut self, s: bool) {
        if !s {
            self.run += 1;
            if self.run >= self.t {
                self.bit(1);
                self.run = 0;
                self.k = (self.k + 1).min(12);
                self.t = 1 << MEL_E[self.k];
            }
        } else {
            self.bit(0);
            let mut e = MEL_E[self.k];
            while e > 0 {
                e -= 1;
                self.bit((self.run >> e) & 1);
            }
            self.run = 0;
            self.k = self.k.saturating_sub(1);
            self.t = 1 << MEL_E[self.k];
        }
    }

    fn term(&mut self) {
        if self.run > 0 {
            self.bit(1);
        }
    }
}

/// U-VLC codeword of u > 0 (T.814 Table 3) as (prefix, prefix bits, suffix, suffix bits, extension, extension bits).
#[inline(always)]
fn uvlc(u: u32) -> (u32, u32, u32, u32, u32, u32) {
    match u {
        1 => (1, 1, 0, 0, 0, 0),
        2 => (2, 2, 0, 0, 0, 0),
        3 | 4 => (4, 3, u - 3, 1, 0, 0),
        5..=32 => (0, 3, u - 5, 5, 0, 0),
        _ => (0, 3, 28 + (u - 33) % 4, 5, (u - 33) / 4, 4),
    }
}

/// `uvlc` of u = 0 (no bits) ..= 32 (no extension), from a table: bits 0..3 prefix, 3..5 its length, 5..10 suffix, 10..13 its
/// length.
static UENC: [u16; 33] = {
    let mut t = [0u16; 33];
    let mut u = 1;
    while u <= 32 {
        let (p, pl, s, sl) = match u {
            1 => (1, 1, 0, 0),
            2 => (2, 2, 0, 0),
            3 | 4 => (4, 3, u - 3, 1),
            _ => (0, 3, u - 5, 5),
        };
        t[u as usize] = (p | (pl << 3) | (s << 5) | (sl << 10)) as u16;
        u += 1;
    }
    t
};

#[inline(always)]
fn uvlc_any(u: u32) -> (u32, u32, u32, u32, u32, u32) {
    if u <= 32 {
        let e = UENC[u as usize] as u32;
        (e & 7, (e >> 3) & 3, (e >> 5) & 31, e >> 10, 0, 0)
    } else {
        uvlc(u)
    }
}

/// One quad as the encoder codes it (T.814 F.2, F.3).
#[derive(Clone, Copy, Default)]
struct Quad {
    rho: u32,
    /// The bits of the MagSgn values v = 2(mu - 1) + s that go to the bit-stream, one after the other, and how many.
    ms: u64,
    nms: u32,
    /// Per sample, when they do not fit in `ms`: v and m_n.
    v: [u32; 4],
    m: [u32; 4],
    /// u_q (u_off = u > 0).
    u: u32,
    /// CxtVLC codeword and its length.
    cwd: u32,
    len: u32,
    cxt: u32,
}

/// The samples of the quad at column `x` (0 outside the block).
#[inline(always)]
fn samples(r0: &[i32], r1: &[i32], x: usize, w: usize, two: bool) -> [i32; 4] {
    if two && x + 1 < w {
        [r0[x], r1[x], r0[x + 1], r1[x + 1]]
    } else {
        [r0[x], if two { r1[x] } else { 0 }, if x + 1 < w { r0[x + 1] } else { 0 }, 0]
    }
}

/// Significance, exponents, predictor (from `nb`, the OR of w of the four samples above), bound, residual, EMB pattern and
/// codeword of a quad; also w of its two bottom samples.
#[inline(always)]
fn make(s: [i32; 4], pc: u32, first: bool, nb: u32, cxt: u32, t: &[u16; 2048]) -> (Quad, u32, u32) {
    let mut v = [0u32; 4];
    let mut wv = [0u32; 4];
    let mut rho = 0;
    for j in 0..4 {
        let mu = s[j].unsigned_abs() >> pc;
        let sig = (mu != 0) as u32;
        let x = mu.wrapping_mul(2).wrapping_sub(2) | (s[j] < 0) as u32;
        v[j] = x & sig.wrapping_neg();
        wv[j] = (x | 1) & sig.wrapping_neg();
        rho |= sig << j;
    }
    let kappa = if first || rho & rho.wrapping_sub(1) == 0 { 1 } else { 31 - (nb | 2).leading_zeros() };
    let emax = 32 - (wv[0] | wv[1] | wv[2] | wv[3]).leading_zeros();
    let bound = emax.max(kappa);
    let u = bound - kappa;
    let mut q = Quad { rho, u, cxt, v, ..Default::default() };
    if rho != 0 || cxt != 0 {
        // the samples whose exponent is the largest, when u > 0
        let emb = if u > 0 {
            let t = 1u32 << (bound - 1);
            (wv[0] >= t) as u32 | ((wv[1] >= t) as u32) << 1 | ((wv[2] >= t) as u32) << 2 | ((wv[3] >= t) as u32) << 3
        } else {
            0
        };
        let ent = t[((cxt << 8) | (rho << 4) | emb) as usize] as u32;
        debug_assert!(ent != 0, "no CxtVLC codeword for this quad");
        q.cwd = ent & 0x7F;
        q.len = (ent >> 7) & 7;
        let ek = (ent >> 10) & 15;
        for j in 0..4 {
            q.m[j] = ((rho >> j) & 1) * bound - ((ek >> j) & 1);
            // with k_n = 1 and i_n = 1 the top bit of v is implied
            q.v[j] &= (1u32 << q.m[j]) - 1;
        }
        q.nms = q.m[0] + q.m[1] + q.m[2] + q.m[3];
        if q.nms <= 56 {
            let (o1, o2) = (q.m[0], q.m[0] + q.m[1]);
            q.ms = q.v[0] as u64 | (q.v[1] as u64) << o1 | (q.v[2] as u64) << o2 | (q.v[3] as u64) << (o2 + q.m[2]);
        }
    }
    (q, wv[1], wv[3])
}

#[inline(always)]
fn put_magsgn(ms: &mut FwdPack, q: &Quad) {
    if q.nms <= 56 {
        ms.put(q.ms, q.nms);
    } else {
        for j in 0..4 {
            ms.put(q.v[j] as u64, q.m[j]);
        }
    }
}

/// See `crate::encode_with`.
pub(crate) fn encode(values: &[i32], stride: usize, w: usize, h: usize, mb: u8, p: u8, o: Options) -> Encoded {
    let nothing = Encoded { data: vec![], cleanup: 0, passes: 0, zero: 0 };
    assert!(w <= 1024 && h <= 1024 && w * h <= 4096, "code-block larger than T.800 allows");
    assert!(mb <= 30, "more than 30 magnitude bit-planes");
    if w == 0 || h == 0 || p >= mb {
        return nothing;
    }
    assert!(stride >= w && values.len() >= (h - 1) * stride + w, "values smaller than the code-block");
    // Cleanup bit-plane: p, or p + 1 when bit-plane p goes to the refinement passes.
    let mut refine = o.refine && p + 1 < mb;
    let all = (0..h).fold(0u32, |a, y| values[y * stride..y * stride + w].iter().fold(a, |a, &x| a | x.unsigned_abs()));
    if refine && all >> (p + 1) == 0 {
        refine = false;
    }
    let pcl = p as u32 + refine as u32;
    if all >> pcl == 0 {
        return nothing;
    }
    debug_assert!(
        (0..h).all(|y| values[y * stride..y * stride + w].iter().all(|&x| x.unsigned_abs() >> mb == 0)),
        "a magnitude does not fit in mb bit-planes"
    );
    let mut data = cleanup(values, stride, w, h, pcl);
    let cleanup = data.len();
    let mut passes = 1u8;
    if refine {
        data.extend(refinement(values, stride, w, h, p as u32, o.causal));
        passes = 3;
    }
    // S_blk = zero + placeholders must be mb - 1 - pcl (T.814 B.3 and 7.6).
    let s_blk = mb as u32 - 1 - pcl;
    // at most 164 passes in all (T.800 Table B.4)
    let ph = (o.placeholders as u32).min(s_blk).min((164 - passes as u32) / 3);
    Encoded { data, cleanup, passes: passes + 3 * ph as u8, zero: (s_blk - ph) as u8 }
}

/// Codes the cleanup pass of bit-plane `pc`; returns the HT cleanup segment.
fn cleanup(values: &[i32], stride: usize, w: usize, h: usize, pc: u32) -> Vec<u8> {
    let qw = w.div_ceil(2);
    let qh = h.div_ceil(2);
    let mut ms = FwdPack::new(w * h * 2 + 16);
    let mut vlc = RevPack::vlc(qw * qh + 16);
    let mut mel = MelEnc::new();
    // rho of two quad rows, each with an empty entry on both sides
    let mut rows = [0u8; 2 * 514];
    // pw[i]: w (v | 1, or 0 where insignificant) of the bottom samples of columns 2i-1 and 2i of the row above, OR-ed
    let mut pw = [0u32; 513];

    for qy in 0..qh {
        let (cur, prev) = if qy & 1 == 0 { (0, 514) } else { (514, 0) };
        let y0 = 2 * qy;
        let two = y0 + 1 < h;
        let first = qy == 0;
        let t = if first { &ENC0 } else { &ENC1 };
        let r0 = &values[y0 * stride..y0 * stride + w];
        let r1 = if two { &values[(y0 + 1) * stride..(y0 + 1) * stride + w] } else { &[][..] };
        let mut prev_br = 0u32;
        let mut left = 0u32;
        let mut qx = 0;
        while qx < qw {
            let has1 = qx + 1 < qw;
            let cxt = |rows: &[u8; 2 * 514], left: u32, qx: usize| -> u32 {
                if first {
                    ((left & 3 != 0) as u32) | (((left >> 2) & 1) << 1) | (((left >> 3) & 1) << 2)
                } else {
                    let (al, a, ar) = (rows[prev + qx] as u32, rows[prev + qx + 1] as u32, rows[prev + qx + 2] as u32);
                    (((al >> 3) | (a >> 1)) & 1) | ((((left >> 2) | (left >> 3)) & 1) << 1) | ((((a >> 3) | (ar >> 1)) & 1) << 2)
                }
            };
            let c0 = cxt(&rows, left, qx);
            let (q0, bl, br) = make(samples(r0, r1, 2 * qx, w, two), pc, first, pw[qx] | pw[qx + 1], c0, t);
            pw[qx] = prev_br | bl;
            prev_br = br;
            rows[cur + qx + 1] = q0.rho as u8;
            let q1 = if has1 {
                let c1 = cxt(&rows, q0.rho, qx + 1);
                let (q1, bl, br) = make(samples(r0, r1, 2 * qx + 2, w, two), pc, first, pw[qx + 1] | pw[qx + 2], c1, t);
                pw[qx + 1] = prev_br | bl;
                prev_br = br;
                rows[cur + qx + 2] = q1.rho as u8;
                left = q1.rho;
                q1
            } else {
                Quad::default()
            };
            // MEL symbols of quads in context 0, CxtVLC codewords, then the U-VLC codewords of the pair (7.3.4)
            if c0 == 0 {
                mel.sym(q0.rho != 0);
            }
            if has1 && q1.cxt == 0 {
                mel.sym(q1.rho != 0);
            }
            let mut bits = q0.cwd as u64 | (q1.cwd as u64) << q0.len;
            let mut nb = q0.len + q1.len;
            let (mut u0, mut u1) = (q0.u, q1.u);
            let mut one_bit = false;
            if first && u0 > 0 && u1 > 0 {
                let s = u0.min(u1) > 2;
                mel.sym(s);
                if s {
                    u0 -= 2;
                    u1 -= 2;
                } else if u0 > 2 {
                    one_bit = true;
                }
            }
            let a = uvlc_any(u0);
            let b = if one_bit { (u1 - 1, 1, 0, 0, 0, 0) } else { uvlc_any(u1) };
            for (v, m) in [(a.0, a.1), (b.0, b.1), (a.2, a.3), (b.2, b.3), (a.4, a.5), (b.4, b.5)] {
                bits |= (v as u64) << nb;
                nb += m;
            }
            vlc.put(bits, nb);
            put_magsgn(&mut ms, &q0);
            if has1 {
                put_magsgn(&mut ms, &q1);
            }
            qx += 2;
        }
        pw[qw] = prev_br;
        rows[cur + qw + 1] = 0;
    }
    mel.term();

    // termMELandVLCPackers, then MagSgn ++ MEL ++ reversed VLC, the suffix length in the last two bytes.
    let mut msb = ms.term_magsgn();
    vlc.flush();
    let mel_tmp = (mel.tmp << mel.rem) & 0xFF;
    let mel_mask = (0xFFu32 << mel.rem) & 0xFF;
    let vlc_mask = (1u32 << vlc.n) - 1;
    let vlc_tmp = vlc.acc as u32 & vlc_mask;
    if (mel_mask | vlc_mask) != 0 {
        let fuse = mel_tmp | vlc_tmp;
        if (((fuse ^ mel_tmp) & mel_mask) | ((fuse ^ vlc_tmp) & vlc_mask)) == 0 && fuse != 0xFF {
            mel.buf.push(fuse as u8);
        } else {
            mel.buf.push(mel_tmp as u8);
            vlc.buf.push(vlc_tmp as u8);
        }
    }
    let scup = mel.buf.len() + vlc.buf.len();
    debug_assert!(scup <= 4079);
    msb.extend_from_slice(&mel.buf);
    msb.extend(vlc.buf.iter().rev());
    let l = msb.len();
    msb[l - 1] = (scup >> 4) as u8;
    msb[l - 2] = (msb[l - 2] & 0xF0) | (scup & 0x0F) as u8;
    msb
}

/// Codes bit-plane `p` with a SigProp and a MagRef pass after a cleanup pass of bit-plane p + 1; returns the HT refinement segment.
fn refinement(values: &[i32], stride: usize, w: usize, h: usize, p: u32, causal: bool) -> Vec<u8> {
    let sig = |x: usize, y: usize| values[y * stride + x].unsigned_abs() >> (p + 1) != 0;
    let bitp = |x: usize, y: usize| (values[y * stride + x].unsigned_abs() >> p) & 1;
    let mut sp = FwdPack::new(w * h / 4 + 8);
    crate::refine::sigprop(
        &mut sp,
        w,
        h,
        causal,
        |_, x, y| sig(x, y),
        |sp, x, y, take| {
            let b = bitp(x, y) & take;
            sp.put(b as u64, take);
            b
        },
        |sp, x, y| sp.put((values[y * stride + x] < 0) as u64, 1),
    );
    let mut mr = RevPack::magref(w * h / 8 + 8);
    crate::refine::magref(&mut mr, w, h, |_, x, y| sig(x, y), |mr, x, y, take| mr.put((bitp(x, y) & take) as u64, take));
    // termSPandMRPackers, then SigProp ++ reversed MagRef.
    sp.flush();
    mr.flush();
    let sp_max = if sp.last_ff { 7 } else { 8 };
    let sp_tmp = sp.acc as u32 & ((1 << sp.n) - 1);
    let mr_tmp = mr.acc as u32 & ((1 << mr.n) - 1);
    let sp_mask = ((1u32 << sp.n) - 1) | ((1u32 << sp_max) & 0x80);
    let mr_mask = (1u32 << mr.n) - 1;
    let mut out = sp.buf;
    if (sp_mask | mr_mask) != 0 {
        let fuse = sp_tmp | mr_tmp;
        if (((fuse ^ sp_tmp) & sp_mask) | ((fuse ^ mr_tmp) & mr_mask)) == 0 {
            out.push(fuse as u8);
        } else {
            out.push(sp_tmp as u8);
            mr.buf.push(mr_tmp as u8);
        }
    }
    out.extend(mr.buf.iter().rev());
    out
}
