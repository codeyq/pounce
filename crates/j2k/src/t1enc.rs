//! The encoder's side of the block coder of Part 1 (T.800 Annex D), made for speed: a code-block is held as bit-planes whose bits lie in the
//! order of the scan (D.1: stripes of four rows, down every column), 16 columns a word, and what a coding pass asks of every sample (is it
//! coded now, in which context, with which sign context) is asked of 64 samples at a time with operations on words. Each pass becomes a list of
//! (context, decision), which the MQ coder (Annex C) then takes without a branch that depends on the data.
//!
//! The order inside of a pass is kept exactly: what is significant "by now" for a sample are the neighbours before it in the scan as they are after
//! the pass, and those behind it as they were before. `t1::encode`, the coder written sample by sample as Annex D reads, gives the same bytes
//! (the tests compare them).
use crate::mq::QE;
use std::hint::select_unpredictable;

/// Fractional bits that a magnitude keeps below the quantization index, for the measure of error.
pub const FRAC: u32 = 4;
/// The sign of a coefficient; the bits below it are its magnitude.
pub const SIGN: u32 = 1 << 31;

const R0: u64 = 0x1111_1111_1111_1111;
const R3: u64 = 0x8888_8888_8888_8888;
/// The sample above each one (the last row of the stripe above for those of the first row).
#[inline(always)]
fn above(x: u64, up: u64) -> u64 {
    ((x << 1) & !R0) | ((up >> 3) & R0)
}
#[inline(always)]
fn below(x: u64, down: u64) -> u64 {
    ((x >> 1) & !R3) | ((down << 3) & R3)
}
#[inline(always)]
fn west(x: u64, left: u64) -> u64 {
    (x << 4) | (left >> 60)
}
#[inline(always)]
fn east(x: u64, right: u64) -> u64 {
    (x >> 4) | (right << 60)
}

// the contexts as the MQ coder counts them here: 0 to 8 significance, 14 uniform, 15 run-length, 16 to 20 sign, 24 to 26 refinement
const UNIFORM: u8 = 14;
const RUN: u8 = 15;
const SIGNS: u8 = 16;
const REFINE: u8 = 24;
const ONE: u8 = 0x80;

/// Table C.2 for a decision (bit 7), a state and the sense of its MPS (2 · index + MPS): Qe in the upper half, whether the decision is the less probable
/// one (bit 8), and the state and sense that come when the interval is made larger again (an LPS always does that).
static STATES: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 94 {
        let (qe, nmps, nlps, switch) = QE[i / 2];
        let mps = i as u32 % 2;
        let mut d = 0;
        while d < 2 {
            let lps = (d != mps) as u32;
            let next = if d == mps { (nmps as u32) << 1 | mps } else { (nlps as u32) << 1 | (mps ^ switch as u32) };
            t[i + 128 * d as usize] = (qe as u32) << 16 | lps << 8 | next;
            d += 1;
        }
        i += 1;
    }
    t
};
/// The MQ coder (Annex C) on lists of decisions. A and C are 16 places further up than Annex C has them.
struct Mq {
    a: u32,
    c: u64,
    ct: u32,
    /// The last byte written (the first one is a 0 before the segment).
    pos: usize,
    out: Vec<u8>,
    cx: [u8; 32],
}
/// What a pass left: where the coder was, and the bytes that the largest codeword with the same decisions goes on with (from `pos` on).
#[derive(Clone, Copy, Default)]
struct Mark {
    pos: u32,
    most: [u8; 5],
}
/// A register of a coder while it takes decisions.
#[derive(Clone, Copy, Default)]
struct Reg {
    a: u32,
    c: u64,
    ct: u32,
    pos: usize,
}
impl Reg {
    /// BYTEOUT (C.2.7): the carry goes into the last byte unless it is 0xFF, after which a byte has 7 bits.
    #[inline(always)]
    fn byte_out(&mut self, out: &mut [u8]) {
        let b = out[self.pos] as u64;
        let carry = if b == 0xff { 0 } else { self.c >> 43 };
        let b = b + carry;
        out[self.pos] = b as u8;
        let stuff = (b == 0xff) as u32;
        let v = self.c & !(carry << 43);
        self.pos += 1;
        out[self.pos] = (v >> (35 + stuff)) as u8;
        self.c = v & ((1 << (35 + stuff)) - 1);
        self.ct = 8 - stuff;
    }
    /// ENCODE (C.2).
    #[inline(always)]
    fn decision(&mut self, s: u8, cx: &mut [u8; 32], out: &mut [u8]) {
        let k = (s & 31) as usize;
        let st = cx[k];
        let e = STATES[(st | s & ONE) as usize];
        let qe = e & 0xffff_0000;
        let lps = e & 0x100 != 0;
        let a = self.a - qe;
        // the more probable one keeps the larger part of the interval, the less probable one the smaller (C.2.4, C.2.5); A lies below
        let small = a < qe;
        let (lo, hi) = (select_unpredictable(small, a, qe), select_unpredictable(small, qe, a));
        let add = select_unpredictable(small, 0, qe) ^ select_unpredictable(lps, qe, 0);
        let a = select_unpredictable(lps, lo, hi);
        self.c += add as u64;
        let mut n = a.leading_zeros();
        cx[k] = select_unpredictable(n != 0, e as u8, st);
        self.a = a << n;
        while n >= self.ct {
            std::hint::cold_path();
            self.c <<= self.ct;
            n -= self.ct;
            self.byte_out(out);
        }
        self.c <<= n;
        self.ct -= n;
    }
}
/// How many coders take decisions side by side: one alone waits for itself (what a context became is needed by the next decision in it) while the
/// processor has room for several.
const SIDE: usize = 3;
/// The first `n` decisions of every list, coder by coder in turn.
#[inline(never)]
fn together<const N: usize>(mut mq: [&mut Mq; N], lists: [&[u8]; N], n: usize) {
    let mut r = [Reg::default(); N];
    let mut cx = [[0u8; 32]; N];
    for l in 0..N {
        // (a decision makes at most 15 bits)
        let need = mq[l].pos + 2 * n + 16;
        if mq[l].out.len() < need {
            mq[l].out.resize(need * 2, 0);
        }
        r[l] = Reg { a: mq[l].a, c: mq[l].c, ct: mq[l].ct, pos: mq[l].pos };
        cx[l] = mq[l].cx;
    }
    let out = mq.each_mut().map(|m| &mut m.out[..]);
    let lists = lists.map(|l| &l[..n]);
    for i in 0..n {
        for l in 0..N {
            r[l].decision(lists[l][i], &mut cx[l], out[l]);
        }
    }
    for l in 0..N {
        let m = &mut mq[l];
        (m.a, m.c, m.ct, m.pos, m.cx) = (r[l].a, r[l].c, r[l].ct, r[l].pos, cx[l]);
    }
}
impl Mq {
    fn begin(&mut self) {
        (self.a, self.c, self.ct, self.pos) = (0x8000_0000, 0, 12, 0);
        if self.out.is_empty() {
            self.out.resize(1 << 12, 0);
        }
        self.out[0] = 0;
        // D.7
        self.cx = [0; 32];
        self.cx[0] = 4 << 1;
        self.cx[RUN as usize] = 3 << 1;
        self.cx[UNIFORM as usize] = 46 << 1;
    }
    /// `n` times a 0 in the context of run-lengths, which nearly always is the more probable one: as many at once as the interval allows.
    fn zeros(&mut self, mut n: u32) {
        while n > 0 {
            let st = self.cx[RUN as usize];
            let qe = STATES[(st & 127) as usize] & 0xffff_0000;
            let k = if st & 1 == 0 { ((self.a - 0x8000_0000) / qe).min(n) } else { 0 };
            if k > 0 {
                self.a -= k * qe;
                self.c += (k * qe) as u64;
                n -= k;
            } else {
                together([&mut *self], [&[RUN]], 1);
                n -= 1;
            }
        }
    }
    fn mark(&self) -> Mark {
        // the upper end of the interval, and ones behind it
        let mut tail = [0u8; 6];
        tail[0] = self.out[self.pos];
        let mut r = Reg { a: 0, c: self.c + self.a as u64 - 1, ct: self.ct, pos: 0 };
        for _ in 0..4 {
            r.c = (r.c << r.ct) | ((1 << r.ct) - 1);
            r.byte_out(&mut tail);
        }
        Mark { pos: self.pos as u32, most: [tail[0], tail[1], tail[2], tail[3], tail[4]] }
    }
    /// FLUSH (C.2.9): the bytes of the segment.
    fn flush(&mut self) -> &[u8] {
        let mut r = Reg { a: 0, c: self.c >> 16, ct: self.ct, pos: self.pos };
        let t = r.c + (self.a >> 16) as u64;
        r.c |= 0xffff;
        if r.c >= t {
            r.c -= 0x8000;
        }
        r.c <<= 16;
        if self.out.len() < self.pos + 4 {
            self.out.resize(self.pos + 64, 0);
        }
        for _ in 0..2 {
            r.c <<= r.ct;
            r.byte_out(&mut self.out);
        }
        // (a last 0xFF is left out)
        let end = if self.out[r.pos] == 0xff { r.pos } else { r.pos + 1 };
        &self.out[1..end.max(1)]
    }
}

/// One truncation point: bytes that the decoder needs for every pass up to this one, and how much the error goes down with the pass (in squared
/// quantization steps).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pass {
    pub rate: u32,
    pub gain: f32,
}
/// A code-block coded: its one segment, its passes, its missing bit-planes.
#[derive(Clone, Debug, Default)]
pub struct Coded {
    pub data: Vec<u8>,
    pub passes: Vec<Pass>,
    pub zero: u8,
    /// The coder stopped before the last bit-plane.
    pub cut: bool,
}

/// After a bit-plane that took away `s` of the error a byte, the first pass of the next one takes away about half of it and the other two less than a
/// third: the coder stops where that is below what is asked for.
const FIRST: f32 = 2.0;
const OTHERS: f32 = 3.5;
const LIST: usize = 1 << 14;
/// What comes after a part of a list.
#[derive(Clone, Copy)]
enum After {
    /// So many columns of a 0 in the context of run-lengths.
    Zeros(u32),
    /// A pass ends, which took this much of the error away.
    Pass(f32),
}
/// A code-block to code: its coefficients (sign and magnitude, FRAC bits below the index) from the first one on, its size, the bit-planes of its band;
/// `band`: 0 LL and LH, 1 HL, 2 HH. `least`: passes that take away less of the error a byte (in squared quantization steps) are not asked for; where
/// those to come would not take more, the coder stops.
#[derive(Clone, Copy)]
pub struct Job<'a> {
    pub v: &'a [u32],
    pub stride: usize,
    pub w: usize,
    pub h: usize,
    pub mb: u8,
    pub band: usize,
    pub least: f32,
}
/// Codes blocks, several side by side.
#[derive(Default)]
pub struct Coders([Coder; SIDE]);
/// A code-block on its way.
struct Coder {
    /// Words of 16 columns across, stripes down.
    k: usize,
    s: usize,
    /// Bit-planes from the lowest one up (FRAC fractional ones first), then the signs; `k · s` words each.
    planes: Vec<u64>,
    /// With a border of a word and a stripe on every side: significant, coded by the first pass of the plane, refined before, negative.
    sig: Vec<u64>,
    pi: Vec<u64>,
    refined: Vec<u64>,
    neg: Vec<u64>,
    /// Any sample of the stripe is significant (a border of a stripe).
    live: Vec<bool>,
    /// The samples of a word of every column and stripe that exist: of the last word across, of the last stripe.
    last_col: u64,
    last_row: u64,
    /// The lowest byte whose planes are there, and where they are made.
    have: usize,
    bytes: [Vec<u8>; 2],
    /// The decisions of a bit-plane, how many are coded, and what comes where.
    list: Box<[u8; LIST]>,
    n: usize,
    done: usize,
    run: u32,
    after: Vec<(u32, After)>,
    at: usize,
    mq: Mq,
    marks: Vec<Mark>,
    passes: Vec<Pass>,
    /// Which block it is, its band, its next bit-plane and highest one, the slope of the plane before, where it began.
    job: usize,
    band: usize,
    least: f32,
    plane: i32,
    top: i32,
    was: f32,
    from: usize,
    gain: f32,
    zero: u8,
}
impl Default for Coder {
    fn default() -> Self {
        Coder {
            k: 0,
            s: 0,
            planes: vec![],
            sig: vec![],
            pi: vec![],
            refined: vec![],
            neg: vec![],
            live: vec![],
            last_col: 0,
            last_row: 0,
            have: 4,
            bytes: [vec![], vec![]],
            list: Box::new([0; LIST]),
            n: 0,
            done: 0,
            run: 0,
            after: vec![],
            at: 0,
            mq: Mq { a: 0, c: 0, ct: 0, pos: 0, out: vec![], cx: [0; 32] },
            marks: vec![],
            passes: vec![],
            job: 0,
            band: 0,
            least: 0.0,
            plane: -1,
            top: 0,
            was: 0.0,
            from: 0,
            gain: 0.0,
            zero: 0,
        }
    }
}
/// What a pass counted: samples, and the bits below theirs, for the error that it takes away.
#[derive(Clone, Copy, Default)]
struct Sum {
    n: u32,
    ones: u32,
    f: [u32; 3],
}
#[derive(Clone, Copy)]
struct Near {
    w: u64,
    e: u64,
    n: u64,
    s: u64,
    nw: u64,
    ne: u64,
    sw: u64,
    se: u64,
}
impl Near {
    fn any(&self) -> u64 {
        self.w | self.e | self.n | self.s | self.nw | self.ne | self.sw | self.se
    }
}
/// Of a word and of those around it, what they hold (three words of the stripe above, of its own, of the one below).
type Window<'a> = [&'a [u64; 3]; 3];
#[inline(always)]
fn window(of: &[u64], i: usize, row: usize) -> Window<'_> {
    let at = |i: usize| of[i - 1..].first_chunk::<3>().unwrap_or(&[0; 3]);
    [at(i - row), at(i), at(i + row)]
}
/// The neighbours of every sample of a word that are significant: `before` what lies before it in the scan sees of the word, `after` what lies
/// behind it.
#[inline(always)]
fn near([u, m, d]: Window, before: u64, after: u64) -> Near {
    let w = west(before, m[0]);
    let e = east(after, m[2]);
    Near {
        w,
        e,
        n: above(before, u[1]),
        s: below(after, d[1]),
        nw: above(w, west(u[1], u[0])),
        sw: below(w, west(d[1], d[0])),
        ne: above(e, east(u[1], u[2])),
        se: below(e, east(d[1], d[2])),
    }
}
/// Table D.1: the context of every sample of a word, a bit a word.
#[inline(always)]
fn zero_contexts(q: &Near, band: usize) -> [u64; 4] {
    let d1 = q.nw | q.ne | q.sw | q.se;
    let (a0, a1, b0, b1) = (q.nw ^ q.ne, q.nw & q.ne, q.sw ^ q.se, q.sw & q.se);
    let d2 = a1 | b1 | (a0 & b0);
    if band < 2 {
        // (HL is LH turned: its horizontal neighbours are the vertical ones)
        let (h, g, v, u) = if band == 0 { (q.w, q.e, q.n, q.s) } else { (q.n, q.s, q.w, q.e) };
        let (h1, h2) = (h ^ g, h & g);
        let h0 = !(h | g);
        let (v1, v2, va) = (v ^ u, v & u, v | u);
        let quiet = h0 & !va;
        [(h1 & (va | !d1)) | (h0 & v1) | (quiet & d1 & !d2), (h1 & (va | d1)) | (h0 & v1) | (quiet & d2), h1 | (h0 & v2), h2]
    } else {
        let d3 = (a1 & (b0 | b1)) | (b1 & (a0 | a1));
        let (x0, x1, y0, y1) = (q.w ^ q.e, q.w & q.e, q.n ^ q.s, q.n & q.s);
        let s1 = q.w | q.e | q.n | q.s;
        let s2 = x1 | y1 | (x0 & y0);
        // 0 to 2 by the sum of the four where there is no diagonal one, 3 to 5 with one, 6 and 7 with two, 8 with more
        let (one, two) = (d1 & !d2, d2 & !d3);
        let none = !d1;
        [(none & s1 & !s2) | (one & !(s1 & !s2)) | (two & s1), (none & s2) | (one & !s1) | two, (one & s1) | two, d3]
    }
}
/// Tables D.2 and D.3: the sign context (from 0) of every sample of a word, and what its sign is XORed with.
#[inline(always)]
fn sign_contexts(q: &Near, [u, m, d]: Window) -> [u64; 4] {
    let x = m[1];
    let (wn, en) = (west(x, m[0]), east(x, m[2]));
    let (nn, sn) = (above(x, u[1]), below(x, d[1]));
    let (hp, hm) = ((q.w & !wn) | (q.e & !en), (q.w & wn) | (q.e & en));
    let (vp, vm) = ((q.n & !nn) | (q.s & !sn), (q.n & nn) | (q.s & sn));
    let (hp, hm) = (hp & !hm, hm & !hp);
    let (vp, vm) = (vp & !vm, vm & !vp);
    let (h, v) = (hp | hm, vp | vm);
    let same = (hp & vp) | (hm & vm);
    // 4: both the same way, 3: only across, 2: against each other, 1: only down, 0: none
    [(h & !v) | (!h & v), h & !same, h & same, hm | (!h & vm)]
}
#[inline(always)]
fn bit(x: u64, i: u32) -> u8 {
    x.wrapping_shr(i) as u8 & 1
}
#[inline(always)]
fn code(c: &[u64; 4], b: u64, i: u32) -> u8 {
    bit(c[0], i) | bit(c[1], i) << 1 | bit(c[2], i) << 2 | bit(c[3], i) << 3 | bit(b, i) << 7
}
#[inline(always)]
fn sign_code(c: &[u64; 4], neg: u64, i: u32) -> u8 {
    SIGNS | bit(c[0], i) | bit(c[1], i) << 1 | bit(c[2], i) << 2 | bit(c[3] ^ neg, i) << 7
}

/// A byte of every sample of a block (in the order of the scan) into the bit-planes of that byte, the lowest one first: in groups of eight samples the
/// 8 × 8 bits are turned over, then the bytes of every plane are brought together.
fn turn(bytes: &mut Vec<u8>, other: &mut Vec<u8>, planes: &mut [u64]) {
    for b in bytes.as_chunks_mut::<8>().0 {
        let mut w = u64::from_le_bytes(*b);
        let t = (w ^ (w >> 7)) & 0x00aa_00aa_00aa_00aa;
        w ^= t ^ (t << 7);
        let t = (w ^ (w >> 14)) & 0x0000_cccc_0000_cccc;
        w ^= t ^ (t << 14);
        let t = (w ^ (w >> 28)) & 0x0000_0000_f0f0_f0f0;
        w ^= t ^ (t << 28);
        *b = w.to_le_bytes();
    }
    for _ in 0..3 {
        // every second byte into the first half, the others into the second one
        let (lo, hi) = other.split_at_mut(bytes.len() / 2);
        for ((lo, hi), b) in lo.iter_mut().zip(hi).zip(bytes.as_chunks::<2>().0) {
            (*lo, *hi) = (b[0], b[1]);
        }
        std::mem::swap(bytes, other);
    }
    for (p, b) in planes.iter_mut().zip(bytes.as_chunks::<8>().0) {
        *p = u64::from_le_bytes(*b);
    }
}

impl Coder {
    /// Looks at a code-block; gives back the OR of its magnitudes. Its bit-planes are taken as they are needed.
    fn load(&mut self, j: &Job) -> u32 {
        let Job { v, stride, w, h, .. } = *j;
        let or = (0..h).map(|y| v[y * stride..][..w].iter().fold(0, |a, x| a | x)).fold(0, |a, x| a | x) & !SIGN;
        if or >> FRAC == 0 {
            return or;
        }
        let (k, s) = (w.div_ceil(16), h.div_ceil(4));
        (self.k, self.s) = (k, s);
        self.last_col = if w.is_multiple_of(16) { u64::MAX } else { (1 << (4 * (w % 16))) - 1 };
        self.last_row = if h.is_multiple_of(4) { u64::MAX } else { R0 * ((1 << (h % 4)) - 1) };
        let border = (k + 2) * (s + 2);
        for b in [&mut self.sig, &mut self.pi, &mut self.refined, &mut self.neg] {
            b.clear();
            b.resize(border, 0);
        }
        self.live.clear();
        self.live.resize(s + 2, false);
        self.planes.resize(40 * k * s, 0);
        self.bytes[0].resize(64 * k * s, 0);
        self.bytes[1].resize(64 * k * s, 0);
        // (the signs: the highest bit of the highest byte)
        self.have = 4;
        self.take(j, 3);
        for t in 0..s {
            self.neg[(t + 1) * (k + 2) + 1..][..k].copy_from_slice(&self.planes[(31 * s + t) * k..][..k]);
        }
        self.have = (32 - or.leading_zeros() as usize).div_ceil(8).min(4);
        or
    }
    /// The bit-planes of a byte of the coefficients.
    fn take(&mut self, j: &Job, byte: usize) {
        let Job { v, stride, w, h, .. } = *j;
        let (across, shift) = (64 * self.k, 8 * byte as u32);
        for (t, o) in self.bytes[0].chunks_exact_mut(across).enumerate() {
            let mut held;
            let rows: [&[u32]; 4] = if w.is_multiple_of(16) && h - 4 * t >= 4 {
                std::array::from_fn(|r| &v[(4 * t + r) * stride..][..w])
            } else {
                // (what a column or a row lacks is 0)
                let n = w.next_multiple_of(16);
                held = [[0u32; 1024]; 4];
                for (r, o) in held.iter_mut().enumerate() {
                    if 4 * t + r < h {
                        o[..w].copy_from_slice(&v[(4 * t + r) * stride..][..w]);
                    }
                }
                held.each_ref().map(|r| &r[..n])
            };
            let [a, b, c, d] = rows;
            for ((((o, a), b), c), d) in o.as_chunks_mut::<4>().0.iter_mut().zip(a).zip(b).zip(c).zip(d) {
                *o = [(*a >> shift) as u8, (*b >> shift) as u8, (*c >> shift) as u8, (*d >> shift) as u8];
            }
        }
        let ks = self.k * self.s;
        let [a, b] = &mut self.bytes;
        turn(a, b, &mut self.planes[8 * byte * ks..][..8 * ks]);
    }
    #[inline(always)]
    fn push(&mut self, s: u8) {
        self.list[self.n & (LIST - 1)] = s;
        self.n += 1;
    }
    /// The samples of `m` in the order of the scan: their contexts and bits, and the signs of those of `new`.
    #[inline(always)]
    fn emit(&mut self, mut m: u64, new: u64, c: &[u64; 4], b: u64, signs: &[u64; 4], neg: u64) {
        // (four at a time, whether they are there or not: what is too much is written over, and how many words of four there are can be foreseen)
        let mut n = self.n;
        let end = n + (m.count_ones() + new.count_ones()) as usize;
        for _ in 0..m.count_ones().div_ceil(4) {
            for _ in 0..4 {
                let i = m.trailing_zeros();
                m &= m.wrapping_sub(1);
                self.list[n & (LIST - 1)] = code(c, b, i);
                if new == 0 {
                    n += 1;
                } else {
                    self.list[(n + 1) & (LIST - 1)] = sign_code(signs, neg, i);
                    n += 1 + bit(new, i) as usize;
                }
            }
        }
        self.n = end;
    }
    #[inline(always)]
    fn below_plane(&self, q: usize, at: usize) -> [u64; 4] {
        let ks = self.k * self.s;
        [self.planes[q * ks + at], self.planes[(q - 1) * ks + at], self.planes[(q - 2) * ks + at], self.planes[(q - 3) * ks + at]]
    }
    #[inline(always)]
    fn valid(&self, t: usize, c: usize) -> u64 {
        let a = if t + 1 == self.s { self.last_row } else { u64::MAX };
        let b = if c + 1 == self.k { self.last_col } else { u64::MAX };
        a & b
    }
    /// The significance propagation pass (D.3.1) of plane `q`.
    fn propagation(&mut self, q: usize, band: usize) -> Sum {
        let (k, row) = (self.k, self.k + 2);
        let mut sum = Sum::default();
        for t in 0..self.s {
            let alive = self.live[t] | self.live[t + 1] | self.live[t + 2];
            if !alive {
                self.pi[(t + 1) * row + 1..][..k].fill(0);
                continue;
            }
            for c in 0..k {
                let i = (t + 1) * row + c + 1;
                let around = window(&self.sig, i, row);
                let old = around[1][1];
                let free = !old & self.valid(t, c);
                let mut cand = near(around, old, old).any() & free;
                self.pi[i] = cand;
                if cand == 0 {
                    continue;
                }
                let p = self.below_plane(q, t * k + c);
                let b = p[0];
                // a sample that becomes significant makes those behind it ones of this pass
                let mut add = cand & b;
                while add != 0 {
                    let e = add << 4;
                    let next = (e | ((e << 1) & !R0) | ((e >> 1) & !R3) | ((add << 1) & !R0)) & free & !cand;
                    cand |= next;
                    add = next & b;
                }
                self.pi[i] = cand;
                let new = cand & b;
                let near = near(around, old | new, old);
                let zc = zero_contexts(&near, band);
                let sc = if new != 0 { sign_contexts(&near, window(&self.neg, i, row)) } else { [0; 4] };
                self.emit(cand, new, &zc, b, &sc, self.neg[i]);
                if new != 0 {
                    self.sig[i] = old | new;
                    self.live[t + 1] = true;
                    sum.grown(new, &p);
                }
            }
        }
        sum
    }
    /// The magnitude refinement pass (D.3.3).
    fn refinement(&mut self, q: usize) -> Sum {
        let (k, row) = (self.k, self.k + 2);
        let mut sum = Sum::default();
        for t in 0..self.s {
            if !self.live[t + 1] {
                continue;
            }
            for c in 0..k {
                let i = (t + 1) * row + c + 1;
                let sig = self.sig[i];
                let mut m = sig & !self.pi[i];
                if m == 0 {
                    continue;
                }
                let p = self.below_plane(q, t * k + c);
                let done = self.refined[i];
                let first = if m & !done != 0 { near(window(&self.sig, i, row), sig, sig).any() & !done } else { 0 };
                self.refined[i] = done | m;
                sum.refined(m, &p);
                let mut n = self.n;
                while m != 0 {
                    let i = m.trailing_zeros();
                    m &= m - 1;
                    self.list[n & (LIST - 1)] = REFINE | bit(first, i) | bit(done, i) << 1 | bit(p[0], i) << 7;
                    n += 1;
                }
                self.n = n;
            }
        }
        sum
    }
    /// The cleanup pass (D.3.4).
    fn cleanup(&mut self, q: usize, band: usize) -> Sum {
        let (k, row) = (self.k, self.k + 2);
        let mut sum = Sum::default();
        for t in 0..self.s {
            let alive = self.live[t] | self.live[t + 1] | self.live[t + 2];
            let whole = t + 1 < self.s || self.last_row == u64::MAX;
            for c in 0..k {
                let i = (t + 1) * row + c + 1;
                let around = window(&self.sig, i, row);
                let old = around[1][1];
                let valid = self.valid(t, c);
                let m = valid & !old & !self.pi[i];
                let p = self.below_plane(q, t * k + c);
                let b = p[0];
                let new = m & b;
                if new == 0 && whole && !alive && !self.live[t + 1] {
                    // (nothing around, nothing here: a 0 for every column)
                    self.zeros((valid & R0).count_ones());
                    continue;
                }
                if m == 0 {
                    continue;
                }
                let near = near(around, old | new, old);
                // columns of four that see nothing significant begin with a run-length (D.3.4, Table D.5)
                let seen = old | !valid | near.w | near.e | near.s | near.nw | near.ne | near.sw | near.se | above(old, around[0][1]);
                let quiet = !(seen | seen >> 1 | seen >> 2 | seen >> 3) & R0;
                if quiet == R0 && new == 0 {
                    self.zeros(16);
                    continue;
                }
                let columns = quiet * 15;
                let ones = new & columns;
                // what lies below the first 1 of such a column is coded as elsewhere
                let mut under = (ones & !R3) << 1;
                under |= (under & !R3) << 1;
                under |= (under & !R3) << 1;
                let first = ones & !under;
                let with = (ones | ones >> 1 | ones >> 2 | ones >> 3) & R0;
                let empty = quiet & !with;
                let m = m & (!columns | under);
                let mut zc = zero_contexts(&near, band);
                for x in zc.iter_mut() {
                    *x |= empty;
                }
                let sc = if new != 0 { sign_contexts(&near, window(&self.neg, i, row)) } else { [0; 4] };
                let neg = self.neg[i];
                self.settle();
                if first == 0 {
                    self.emit(m | empty, new, &zc, b, &sc, neg);
                } else {
                    let mut all = m | empty | first;
                    while all != 0 {
                        let i = all.trailing_zeros();
                        all &= all - 1;
                        if bit(first, i) != 0 {
                            let r = i as u8 & 3;
                            self.push(RUN | ONE);
                            self.push(UNIFORM | (r >> 1) << 7);
                            self.push(UNIFORM | (r & 1) << 7);
                            self.push(sign_code(&sc, neg, i));
                        } else {
                            self.push(code(&zc, b, i));
                            self.list[self.n & (LIST - 1)] = sign_code(&sc, neg, i);
                            self.n += bit(new, i) as usize;
                        }
                    }
                }
                if new != 0 {
                    self.sig[i] = old | new;
                    self.live[t + 1] = true;
                    sum.grown(new, &p);
                }
            }
        }
        sum
    }
    /// So many columns of a 0 in the context of run-lengths, one after the other.
    #[inline(always)]
    fn zeros(&mut self, n: u32) {
        self.run += n;
    }
    /// Something else comes after them.
    #[inline(always)]
    fn settle(&mut self) {
        if self.run > 0 {
            self.after.push((self.n as u32, After::Zeros(self.run)));
            self.run = 0;
        }
    }
    fn end(&mut self, gain: f32) {
        self.settle();
        self.after.push((self.n as u32, After::Pass(gain)));
    }
    /// Takes a block. Nothing to code: what there is to say of it.
    fn begin(&mut self, i: usize, j: &Job) -> Option<Coded> {
        let or = self.load(j);
        if or >> FRAC == 0 {
            return Some(Coded { zero: j.mb, ..Coded::default() });
        }
        self.top = 31 - or.leading_zeros() as i32 - FRAC as i32;
        self.zero = (j.mb as i32 - 1 - self.top).max(0) as u8;
        (self.job, self.band, self.least, self.plane, self.was) = (i, j.band, j.least, self.top, f32::INFINITY);
        self.mq.begin();
        self.marks.clear();
        self.passes.clear();
        self.plane(j);
        None
    }
    /// How much more a byte must have taken away in plane `p` than is asked for, that the next one is coded. Of the highest plane, where few samples are
    /// significant and each costs most, nothing is concluded.
    fn factor(&self, p: i32, f: f32) -> f32 {
        if p == self.top { 1.0 } else { f }
    }
    /// The decisions of the next bit-plane.
    fn plane(&mut self, j: &Job) {
        let (p, q) = (self.plane, (self.plane as u32 + FRAC) as usize);
        // (three planes below it are asked for how much the error goes down)
        while self.have > (q - 3) / 8 {
            self.have -= 1;
            self.take(j, self.have);
        }
        let four = 4f32.powi(p);
        (self.n, self.done, self.at, self.run) = (0, 0, 0, 0);
        self.after.clear();
        (self.from, self.gain) = (self.mq.pos, 0.0);
        self.plane -= 1;
        if p < self.top {
            let s = self.propagation(q, self.band);
            self.end(s.growth() * four);
            if self.was < self.least * self.factor(p + 1, OTHERS) {
                return;
            }
            let s = self.refinement(q);
            self.end(s.refinement() * four);
        }
        let s = self.cleanup(q, self.band);
        self.end(s.growth() * four);
    }
    /// Decisions that can be taken now; what lies before them is done. None: the block is coded.
    fn ready(&mut self, jobs: &[Job]) -> Option<usize> {
        loop {
            while let Some(&(end, what)) = self.after.get(self.at) {
                if self.done < end as usize {
                    return Some(end as usize - self.done);
                }
                self.at += 1;
                match what {
                    After::Zeros(n) => self.mq.zeros(n),
                    After::Pass(gain) => {
                        self.gain += gain;
                        self.marks.push(self.mq.mark());
                        self.passes.push(Pass { rate: 0, gain });
                    }
                }
            }
            // the plane is done
            let stopped = self.plane + 1 < self.top && self.was < self.least * self.factor(self.plane + 2, OTHERS);
            // (a plane may take nothing away where everything in the block is of one size, an edge of a drawing: the next ones do)
            let before = if self.was.is_finite() { self.was / 8.0 } else { 0.0 };
            self.was = (self.gain / (self.mq.pos - self.from).max(1) as f32).max(before);
            if stopped || self.plane < 0 || self.was < self.least * self.factor(self.plane + 1, FIRST) {
                return None;
            }
            self.plane(&jobs[self.job]);
        }
    }
    /// The block as it was coded.
    fn finish(&mut self) -> Coded {
        let all = self.passes.len() == 3 * self.top as usize + 1;
        let data = self.mq.flush().to_vec();
        let mut last = 0;
        let n = self.passes.len();
        for (j, (p, m)) in self.passes.iter_mut().zip(&self.marks).enumerate() {
            let mut r = data.len();
            if j + 1 < n {
                // the first byte in which the whole codeword is below the largest one that decodes the same so far: with it, and ones behind it
                // (what a decoder reads beyond the end), it is inside of the interval
                for (i, most) in m.most.iter().enumerate() {
                    let at = m.pos as usize + i;
                    if at == 0 {
                        continue;
                    }
                    match data.get(at - 1) {
                        Some(b) if b == most => {}
                        Some(_) => {
                            r = at;
                            break;
                        }
                        None => break,
                    }
                }
                // (a truncation never ends on 0xFF, ones are what comes anyway; and it has a byte)
                while r > last as usize && r > 1 && data[r - 1] == 0xff {
                    r -= 1;
                }
                if r == 1 && data[0] == 0xff {
                    r = 2;
                }
            }
            last = last.max(r as u32);
            p.rate = last;
        }
        Coded { data, passes: std::mem::take(&mut self.passes), zero: self.zero, cut: !all }
    }
}
impl Coders {
    /// Codes blocks; they come back in their order.
    pub fn encode(&mut self, jobs: &[Job]) -> Vec<Coded> {
        let mut out: Vec<Coded> = Vec::new();
        out.resize_with(jobs.len(), Coded::default);
        let mut next = 0;
        // the coders that have a block lie before the others
        let mut busy = 0;
        while busy < SIDE && self.take(busy, jobs, &mut next, &mut out) {
            busy += 1;
        }
        loop {
            // as many decisions as everyone has; whoever is through with a block takes the next one, or leaves its place
            let (mut i, mut n) = (0, usize::MAX);
            while i < busy {
                if let Some(k) = self.0[i].ready(jobs) {
                    n = n.min(k);
                    i += 1;
                    continue;
                }
                let c = &mut self.0[i];
                out[c.job] = c.finish();
                if !self.take(i, jobs, &mut next, &mut out) {
                    busy -= 1;
                    self.0.swap(i, busy);
                }
            }
            if busy == 0 {
                return out;
            }
            let [a, b, c] = &mut self.0;
            let list = |c: &Coder| c.done..c.done + n;
            let (ra, rb, rc) = (list(a), list(b), list(c));
            match busy {
                1 => together([&mut a.mq], [&a.list[ra]], n),
                2 => together([&mut a.mq, &mut b.mq], [&a.list[ra], &b.list[rb]], n),
                _ => together([&mut a.mq, &mut b.mq, &mut c.mq], [&a.list[ra], &b.list[rb], &c.list[rc]], n),
            }
            self.0[..busy].iter_mut().for_each(|c| c.done += n);
        }
    }
    /// The next block that has something to code goes to a coder; false: there is none.
    fn take(&mut self, i: usize, jobs: &[Job], next: &mut usize, out: &mut [Coded]) -> bool {
        while let Some(j) = jobs.get(*next) {
            let n = *next;
            *next += 1;
            match self.0[i].begin(n, j) {
                Some(c) => out[n] = c,
                None => return true,
            }
        }
        false
    }
}
impl Sum {
    /// Samples that become significant: x = 1 + f in units of the plane, taken from 0 to 1.5, x² − (x − 1.5)² = 0.75 + 3 f.
    #[inline(always)]
    fn grown(&mut self, new: u64, p: &[u64; 4]) {
        self.n += new.count_ones();
        for (f, x) in self.f.iter_mut().zip(&p[1..]) {
            *f += (new & x).count_ones();
        }
    }
    fn growth(&self) -> f32 {
        // (the bits that are not counted are 1/16 in the mean)
        let f = self.f[0] as f32 / 2.0 + self.f[1] as f32 / 4.0 + self.f[2] as f32 / 8.0 + self.n as f32 / 16.0;
        0.75 * self.n as f32 + 3.0 * f
    }
    /// Samples refined: from the middle of two units to that of one; with f below the bit b, f − 1/4 where it is 1 and 3/4 − f where it is 0.
    #[inline(always)]
    fn refined(&mut self, m: u64, p: &[u64; 4]) {
        self.n += m.count_ones();
        self.ones += (m & p[0]).count_ones();
        for (f, x) in self.f.iter_mut().zip(&p[1..]) {
            *f += (m & !(p[0] ^ x)).count_ones();
        }
    }
    fn refinement(&self) -> f32 {
        let (one, zero) = (self.ones as f32, (self.n - self.ones) as f32);
        let same = self.f[0] as f32 / 2.0 + self.f[1] as f32 / 4.0 + self.f[2] as f32 / 8.0;
        same - 0.875 * zero + (one - zero) / 16.0 - 0.25 * one + 0.75 * zero
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::t1;
    fn blocks() -> impl Iterator<Item = (usize, usize, u32, u32)> {
        [
            (1, 7),
            (1, 1),
            (2, 3),
            (5, 4),
            (7, 9),
            (32, 16),
            (32, 32),
            (64, 64),
            (1, 64),
            (64, 1),
            (13, 5),
            (17, 33),
            (48, 20),
            (256, 16),
            (16, 256),
            (1024, 4),
            (4, 1024),
        ]
        .into_iter()
        .flat_map(|(w, h)| [(2, 300), (30, 300), (3, 4), (400, 60000), (1, 20)].map(move |(sparse, size)| (w, h, sparse, size)))
    }
    /// Byte for byte, pass for pass, what the coder that goes sample by sample makes; its truncations are shorter and still enough.
    #[test]
    fn the_same_as_sample_by_sample() {
        let mut s = 11u64;
        let mut rnd = |m: u32| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) as u32) % m
        };
        let mut coder = Coders::default();
        let mut reference = crate::mq::Encoder::new();
        let (mut ours, mut theirs, mut checked) = (0u64, 0u64, 0);
        for (w, h, sparse, size) in blocks() {
            for band in 0..3 {
                let n = w * h;
                let v: Vec<u32> = (0..n)
                    .map(|_| {
                        let m = if rnd(sparse) == 0 { rnd(size) << FRAC } else { 0 } | rnd(1 << FRAC);
                        m | if rnd(2) == 1 { SIGN } else { 0 }
                    })
                    .collect();
                let fine: Vec<u32> = v.iter().map(|x| (x & !SIGN) << (t1::FRAC - FRAC)).collect();
                let neg: Vec<bool> = v.iter().map(|x| x & SIGN != 0).collect();
                let mut fl = t1::Flags::new(w, h);
                let want = t1::encode(&fine, &neg, w, h, 20, band, &mut fl, &mut reference);
                let job = Job { v: &v, stride: w, w, h, mb: 20, band, least: 0.0 };
                let got = coder.encode(&[job]).remove(0);
                assert_eq!((got.zero, got.passes.len()), (want.zero, want.passes.len()), "{w}x{h} band {band} 1/{sparse} of {size}");
                assert!(got.data == want.data, "{w}x{h} band {band} 1/{sparse} of {size}: other bytes");
                for (i, (a, b)) in got.passes.iter().zip(&want.passes).enumerate() {
                    assert!(a.rate <= b.rate, "{w}x{h} band {band}: pass {i} takes {} bytes, not {}", a.rate, b.rate);
                    // (three of the bits below a sample are counted, the rest is a mean: a fourth at most of what one takes away that becomes significant,
                    // a sixteenth of a squared unit of the plane where one is refined)
                    let d = (a.gain as f64 - b.gain).abs();
                    let p = (got.passes.len() as i32 - 1 - i as i32 + 2) / 3;
                    let most = if i % 3 == 2 { 0.07 * 4f64.powi(p) * n as f64 } else { 0.26 * b.gain };
                    assert!(d <= most + 0.01, "{w}x{h} band {band}: pass {i} takes away {}, not {}", a.gain, b.gain);
                    ours += a.rate as u64;
                    theirs += b.rate as u64;
                }
                // what is cut at a pass decodes as what is cut behind everything does up to there
                let decode = |data: &[u8], passes: usize| {
                    let mut out = vec![0i32; n];
                    let mut fl = t1::Flags::new(w, h);
                    let st = t1::Style { style: 0, band };
                    t1::decode(data, &[(passes as u8, data.len() as u32)], 20 - 1 - got.zero as i32, st, w, h, &mut out, &mut fl).unwrap();
                    out
                };
                for i in [0, 1, 2, got.passes.len() / 2, got.passes.len().saturating_sub(2)] {
                    if let Some(p) = got.passes.get(i) {
                        assert!(
                            decode(&got.data[..p.rate as usize], i + 1) == decode(&got.data, i + 1),
                            "{w}x{h} band {band}: cut at pass {i}"
                        );
                        checked += 1;
                    }
                }
            }
        }
        println!("{checked} cuts; bytes of the truncations {ours}, of the coder that adds four {theirs}");
        assert!(checked > 500 && ours < theirs);
    }
}
