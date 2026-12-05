//! The block coder of Part 1, EBCOT (T.800 Annex D): coding passes, contexts, both ways.
//!
//! Values are kept as "doubled" magnitudes with their sign: once a sample is significant at bit-plane p it stands for the middle of what it can still
//! be (3·2^p, D.3's reconstruction with r = 1/2), every refinement halves the interval; half of it is the quantization index of a stream decoded to its
//! end, exactly.
use crate::header::{BYPASS, CAUSAL, RESET, SEGSYM, TERMALL};
#[cfg(test)]
use crate::mq::Encoder;
use crate::mq::{self, Decoder, Raw};
use crate::tile::Kind;
use crate::{Result, damaged};

const SIG: u32 = 1;
const VISIT: u32 = 2;
const REFINED: u32 = 4;
const NEG: u32 = 8;
const N: u32 = 1 << 4;
const S: u32 = 1 << 5;
const W: u32 = 1 << 6;
const E: u32 = 1 << 7;
const NW: u32 = 1 << 8;
const NE: u32 = 1 << 9;
const SW: u32 = 1 << 10;
const SE: u32 = 1 << 11;
const NN: u32 = 1 << 12;
const SN: u32 = 1 << 13;
const WN: u32 = 1 << 14;
const EN: u32 = 1 << 15;
const AROUND: u32 = N | S | W | E | NW | NE | SW | SE;
/// What a sample of the last row of a stripe does not see in the vertically causal way.
const BELOW: u32 = S | SW | SE | SN;

/// Table D.1: the context of significance by the 8 neighbours (N, S, W, E, NW, NE, SW, SE in bits 0 to 7), for LL and LH, HL, HH.
static ZC: [[u8; 256]; 3] = zc_tables();
const fn zc_tables() -> [[u8; 256]; 3] {
    let mut t = [[0u8; 256]; 3];
    let mut i = 0;
    while i < 256 {
        let v = (i & 1) + (i >> 1 & 1);
        let h = (i >> 2 & 1) + (i >> 3 & 1);
        let d = (i >> 4 & 1) + (i >> 5 & 1) + (i >> 6 & 1) + (i >> 7 & 1);
        t[0][i] = zc_lh(h, v, d);
        t[1][i] = zc_lh(v, h, d);
        t[2][i] = if d >= 3 {
            8
        } else if d == 2 {
            if h + v >= 1 { 7 } else { 6 }
        } else if d == 1 {
            if h + v >= 2 {
                5
            } else if h + v == 1 {
                4
            } else {
                3
            }
        } else if h + v >= 2 {
            2
        } else if h + v == 1 {
            1
        } else {
            0
        };
        i += 1;
    }
    t
}
const fn zc_lh(h: usize, v: usize, d: usize) -> u8 {
    if h == 2 {
        8
    } else if h == 1 {
        if v >= 1 {
            7
        } else if d >= 1 {
            6
        } else {
            5
        }
    } else if v == 2 {
        4
    } else if v == 1 {
        3
    } else if d >= 2 {
        2
    } else if d == 1 {
        1
    } else {
        0
    }
}
/// Tables D.2 and D.3: context and the bit that is XORed, by the sign and significance of N, S, W, E (index: significance in bits 0..3, negative in 4..7).
static SC: [(u8, u8); 256] = sc_table();
const fn contribution(i: usize, k: usize) -> i32 {
    if i >> k & 1 == 0 {
        0
    } else if i >> (k + 4) & 1 == 1 {
        -1
    } else {
        1
    }
}
const fn clamp1(x: i32) -> i32 {
    if x > 1 {
        1
    } else if x < -1 {
        -1
    } else {
        x
    }
}
const fn sc_table() -> [(u8, u8); 256] {
    let mut t = [(0u8, 0u8); 256];
    let mut i = 0;
    while i < 256 {
        let v = clamp1(contribution(i, 0) + contribution(i, 1));
        let h = clamp1(contribution(i, 2) + contribution(i, 3));
        t[i] = match (h, v) {
            (1, 1) => (13, 0),
            (1, 0) => (12, 0),
            (1, -1) => (11, 0),
            (0, 1) => (10, 0),
            (0, 0) => (9, 0),
            (0, -1) => (10, 1),
            (-1, 1) => (11, 1),
            (-1, 0) => (12, 1),
            _ => (13, 1),
        };
        i += 1;
    }
    t
}
#[inline(always)]
fn zc(f: u32, band: usize) -> usize {
    let n = (f >> 4) & 0xff;
    ZC[band][n as usize] as usize
}
#[inline(always)]
fn sc(f: u32) -> (usize, u32) {
    let sig = (f >> 4) & 0xf;
    let neg = (f >> 12) & 0xf;
    let (c, x) = SC[(sig | neg << 4) as usize];
    (c as usize, x as u32)
}
pub fn band_index(k: Kind) -> usize {
    match k {
        Kind::LL | Kind::LH => 0,
        Kind::HL => 1,
        Kind::HH => 2,
    }
}

/// The flags of a code-block, one sample of border around it.
pub struct Flags {
    pub f: Vec<u32>,
    pub w: usize,
    pub h: usize,
    pub stride: usize,
}
impl Flags {
    pub fn new(w: usize, h: usize) -> Flags {
        let stride = w + 2;
        Flags { f: vec![0; stride * (h + 2)], w, h, stride }
    }
    #[inline(always)]
    fn at(&self, x: usize, y: usize) -> usize {
        (y + 1) * self.stride + x + 1
    }
    #[inline(always)]
    fn set_sig(&mut self, i: usize, neg: bool) {
        let s = self.stride;
        let f = &mut self.f;
        f[i] |= SIG | if neg { NEG } else { 0 };
        let n = neg as u32;
        f[i - s] |= S | (n * SN);
        f[i + s] |= N | (n * NN);
        f[i - 1] |= E | (n * EN);
        f[i + 1] |= W | (n * WN);
        f[i - s - 1] |= SE;
        f[i - s + 1] |= SW;
        f[i + s - 1] |= NE;
        f[i + s + 1] |= NW;
    }
}

impl Flags {
    /// The flags of the samples of a column of a stripe, ORed and ANDed: what tells that a pass has nothing to do there.
    #[inline(always)]
    fn column(&self, x: usize, y0: usize, rows: usize) -> (u32, u32) {
        let mut i = self.at(x, y0);
        let (mut or, mut and) = (0, u32::MAX);
        for _ in 0..rows {
            or |= self.f[i];
            and &= self.f[i];
            i += self.stride;
        }
        (or, and)
    }
}
/// How a code-block was coded (from COD/COC) and what it is.
#[derive(Clone, Copy)]
pub struct Style {
    pub style: u8,
    pub band: usize,
}

/// Decodes the passes of a code-block. `segs`: the codeword segments (passes, bytes); `p0`: the bit-plane of the first (cleanup) pass.
pub fn decode(data: &[u8], segs: &[(u8, u32)], p0: i32, st: Style, w: usize, h: usize, out: &mut [i32], fl: &mut Flags) -> Result<()> {
    let total: u32 = segs.iter().map(|s| s.0 as u32).sum();
    if total == 0 {
        return Ok(());
    }
    if p0 - ((total as i32 + 1) / 3) < 0 || p0 > 29 {
        return Err(damaged(format!("{total} coding passes from bit-plane {p0}")));
    }
    fl.f.iter_mut().for_each(|x| *x = 0);
    let mut cx = mq::initial();
    let mut at = 0usize;
    let mut k = 0u32;
    let causal = st.style & CAUSAL != 0;
    for &(passes, len) in segs {
        let end = at
            .checked_add(len as usize)
            .filter(|e| *e <= data.len())
            .ok_or_else(|| damaged("a codeword segment reaches beyond its code-block"))?;
        let seg = &data[at..end];
        at = end;
        let raw = st.style & BYPASS != 0 && k >= 10 && !k.is_multiple_of(3);
        let mut mq = Decoder::new(seg);
        let mut rw = Raw::new(seg);
        for _ in 0..passes {
            let p = p0 - (k as i32 + 2) / 3;
            match k % 3 {
                0 => cleanup(&mut mq, &mut cx, fl, out, w, h, p, st.band, causal, st.style & SEGSYM != 0),
                1 if raw => sig_raw(&mut rw, fl, out, w, h, p, causal),
                1 => sig_prop(&mut mq, &mut cx, fl, out, w, h, p, st.band, causal),
                _ if raw => refine_raw(&mut rw, fl, out, w, h, p),
                _ => refine(&mut mq, &mut cx, fl, out, w, h, p, causal),
            }
            if st.style & RESET != 0 {
                cx = mq::initial();
            }
            k += 1;
        }
    }
    // (TERMALL and the rest change only where segments end, which tier 2 has said)
    let _ = TERMALL;
    Ok(())
}

#[inline(always)]
fn around(f: u32, row: usize, causal: bool) -> u32 {
    if causal && row == 3 { f & AROUND & !BELOW } else { f & AROUND }
}
#[inline(always)]
fn seen(f: u32, row: usize, causal: bool) -> u32 {
    if causal && row == 3 { f & !BELOW } else { f }
}

fn sig_prop(mq: &mut Decoder, cx: &mut mq::States, fl: &mut Flags, out: &mut [i32], w: usize, h: usize, p: i32, band: usize, causal: bool) {
    let one = 3i32 << p;
    for y0 in (0..h).step_by(4) {
        for x in 0..w {
            let (or, and) = fl.column(x, y0, 4.min(h - y0));
            if or & AROUND == 0 || and & SIG != 0 {
                continue;
            }
            for r in 0..4.min(h - y0) {
                let y = y0 + r;
                let i = fl.at(x, y);
                let f = fl.f[i];
                if f & SIG != 0 || around(f, r, causal) == 0 {
                    continue;
                }
                let g = seen(f, r, causal);
                if mq.decode(&mut cx[zc(g, band)]) != 0 {
                    let (c, xr) = sc(g);
                    let neg = mq.decode(&mut cx[c]) ^ xr;
                    out[y * w + x] = if neg != 0 { -one } else { one };
                    fl.set_sig(i, neg != 0);
                }
                fl.f[i] |= VISIT;
            }
        }
    }
}
fn sig_raw(rw: &mut Raw, fl: &mut Flags, out: &mut [i32], w: usize, h: usize, p: i32, causal: bool) {
    let one = 3i32 << p;
    for y0 in (0..h).step_by(4) {
        for x in 0..w {
            let (or, and) = fl.column(x, y0, 4.min(h - y0));
            if or & AROUND == 0 || and & SIG != 0 {
                continue;
            }
            for r in 0..4.min(h - y0) {
                let y = y0 + r;
                let i = fl.at(x, y);
                let f = fl.f[i];
                if f & SIG != 0 || around(f, r, causal) == 0 {
                    continue;
                }
                if rw.bit() != 0 {
                    let neg = rw.bit();
                    out[y * w + x] = if neg != 0 { -one } else { one };
                    fl.set_sig(i, neg != 0);
                }
                fl.f[i] |= VISIT;
            }
        }
    }
}
fn refine(mq: &mut Decoder, cx: &mut mq::States, fl: &mut Flags, out: &mut [i32], w: usize, h: usize, p: i32, causal: bool) {
    let half = 1i32 << p;
    for y0 in (0..h).step_by(4) {
        for x in 0..w {
            let (or, _) = fl.column(x, y0, 4.min(h - y0));
            if or & SIG == 0 {
                continue;
            }
            for r in 0..4.min(h - y0) {
                let y = y0 + r;
                let i = fl.at(x, y);
                let f = fl.f[i];
                if f & (SIG | VISIT) != SIG {
                    continue;
                }
                let c = if f & REFINED != 0 {
                    16
                } else if around(f, r, causal) != 0 {
                    15
                } else {
                    14
                };
                let b = mq.decode(&mut cx[c]);
                let v = &mut out[y * w + x];
                let d = if b != 0 { half } else { -half };
                *v += if *v < 0 { -d } else { d };
                fl.f[i] |= REFINED;
            }
        }
    }
}
fn refine_raw(rw: &mut Raw, fl: &mut Flags, out: &mut [i32], w: usize, h: usize, p: i32) {
    let half = 1i32 << p;
    for y0 in (0..h).step_by(4) {
        for x in 0..w {
            let (or, _) = fl.column(x, y0, 4.min(h - y0));
            if or & SIG == 0 {
                continue;
            }
            for r in 0..4.min(h - y0) {
                let y = y0 + r;
                let i = fl.at(x, y);
                let f = fl.f[i];
                if f & (SIG | VISIT) != SIG {
                    continue;
                }
                let b = rw.bit();
                let v = &mut out[y * w + x];
                let d = if b != 0 { half } else { -half };
                *v += if *v < 0 { -d } else { d };
                fl.f[i] |= REFINED;
            }
        }
    }
}
fn cleanup(
    mq: &mut Decoder,
    cx: &mut mq::States,
    fl: &mut Flags,
    out: &mut [i32],
    w: usize,
    h: usize,
    p: i32,
    band: usize,
    causal: bool,
    segsym: bool,
) {
    let one = 3i32 << p;
    for y0 in (0..h).step_by(4) {
        let rows = 4.min(h - y0);
        for x in 0..w {
            let mut r = 0;
            if rows == 4 {
                let i = fl.at(x, y0);
                let s = fl.stride;
                let quiet = (0..4).all(|k| {
                    let f = fl.f[i + k * s];
                    f & (SIG | VISIT) == 0 && around(f, k, causal) == 0
                });
                if quiet {
                    if mq.decode(&mut cx[17]) == 0 {
                        continue;
                    }
                    r = (mq.decode(&mut cx[18]) << 1 | mq.decode(&mut cx[18])) as usize;
                    let j = i + r * s;
                    let g = seen(fl.f[j], r, causal);
                    let (c, xr) = sc(g);
                    let neg = mq.decode(&mut cx[c]) ^ xr;
                    out[(y0 + r) * w + x] = if neg != 0 { -one } else { one };
                    fl.set_sig(j, neg != 0);
                    r += 1;
                }
            }
            while r < rows {
                let y = y0 + r;
                let i = fl.at(x, y);
                let f = fl.f[i];
                if f & (SIG | VISIT) == 0 {
                    let g = seen(f, r, causal);
                    if mq.decode(&mut cx[zc(g, band)]) != 0 {
                        let (c, xr) = sc(g);
                        let neg = mq.decode(&mut cx[c]) ^ xr;
                        out[y * w + x] = if neg != 0 { -one } else { one };
                        fl.set_sig(i, neg != 0);
                    }
                }
                r += 1;
            }
        }
    }
    for y in 0..h {
        let i = fl.at(0, y);
        fl.f[i..i + w].iter_mut().for_each(|f| *f &= !VISIT);
    }
    if segsym {
        for _ in 0..4 {
            mq.decode(&mut cx[18]);
        }
    }
}

// ------------------------------------------------------------------ the encoder as Annex D reads, sample by sample: what `t1enc` is compared with
/// One truncation point: bytes up to the end of a pass, and how much the error goes down with it (in squared quantization steps).
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Pass {
    pub rate: u32,
    pub gain: f64,
}
/// A code-block coded: its one segment, its passes, its missing bit-planes.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub struct Coded {
    pub data: Vec<u8>,
    pub passes: Vec<Pass>,
    pub zero: u8,
}
/// Fractional bits that the encoder keeps below the quantization index, for its measure of error.
#[cfg(test)]
pub const FRAC: u32 = 6;

/// Encodes magnitudes `v` (quantization indices with FRAC bits below them) and their signs, all bit-planes, one segment.
#[cfg(test)]
pub fn encode(v: &[u32], neg: &[bool], w: usize, h: usize, mb: u8, band: usize, fl: &mut Flags, enc: &mut Encoder) -> Coded {
    let max = v.iter().copied().max().unwrap_or(0) >> FRAC;
    if max == 0 {
        return Coded { data: vec![], passes: vec![], zero: mb };
    }
    let top = 31 - max.leading_zeros() as i32;
    let zero = (mb as i32 - 1 - top).max(0) as u8;
    fl.f.iter_mut().for_each(|x| *x = 0);
    enc.reset();
    let mut cx = mq::initial();
    let mut passes = Vec::with_capacity(3 * top as usize + 1);
    // (errors in units of 2^-FRAC of a step, squared; made steps at the end)
    let f = (1u64 << (2 * FRAC)) as f64;
    let x = |i: usize| v[i] as f64;
    let mut push = |enc: &Encoder, gain: f64| {
        let rate = enc.written() as u32 + 4;
        passes.push(Pass { rate, gain });
    };
    for p in (0..=top).rev() {
        if p < top {
            // significance propagation
            let mut gain = 0.0;
            let one = (3u64 << (FRAC + p as u32 - 1)) as f64;
            for y0 in (0..h).step_by(4) {
                for xx in 0..w {
                    let (or, and) = fl.column(xx, y0, 4.min(h - y0));
                    if or & AROUND == 0 || and & SIG != 0 {
                        continue;
                    }
                    for r in 0..4.min(h - y0) {
                        let y = y0 + r;
                        let i = fl.at(xx, y);
                        let fg = fl.f[i];
                        if fg & SIG != 0 || fg & AROUND == 0 {
                            continue;
                        }
                        let k = y * w + xx;
                        let b = (v[k] >> (FRAC + p as u32)) & 1;
                        enc.encode(b, &mut cx[zc(fg, band)]);
                        if b != 0 {
                            let (c, xr) = sc(fg);
                            enc.encode(neg[k] as u32 ^ xr, &mut cx[c]);
                            fl.set_sig(i, neg[k]);
                            gain += one * (2.0 * x(k) - one);
                        }
                        fl.f[i] |= VISIT;
                    }
                }
            }
            push(enc, gain / f);
            // refinement
            let mut gain = 0.0;
            let (hi, lo) = ((1u32 << (FRAC + p as u32 + 1)) - 1, (1u32 << (FRAC + p as u32)) - 1);
            let (mid_hi, mid_lo) = ((1i64 << (FRAC + p as u32)) as f64, (1i64 << (FRAC + p as u32 - 1)) as f64);
            for y0 in (0..h).step_by(4) {
                for xx in 0..w {
                    let (or, _) = fl.column(xx, y0, 4.min(h - y0));
                    if or & SIG == 0 {
                        continue;
                    }
                    for r in 0..4.min(h - y0) {
                        let y = y0 + r;
                        let i = fl.at(xx, y);
                        let fg = fl.f[i];
                        if fg & (SIG | VISIT) != SIG {
                            continue;
                        }
                        let k = y * w + xx;
                        let c = if fg & REFINED != 0 {
                            16
                        } else if fg & AROUND != 0 {
                            15
                        } else {
                            14
                        };
                        enc.encode((v[k] >> (FRAC + p as u32)) & 1, &mut cx[c]);
                        fl.f[i] |= REFINED;
                        // the middle of the interval before and after this bit
                        let (old, new) = ((v[k] & hi) as f64 - mid_hi, (v[k] & lo) as f64 - mid_lo);
                        gain += old * old - new * new;
                    }
                }
            }
            push(enc, gain / f);
        }
        // cleanup
        let mut gain = 0.0;
        let one = (3u64 << (FRAC + p as u32 - 1)) as f64;
        let bit = |k: usize| (v[k] >> (FRAC + p as u32)) & 1;
        for y0 in (0..h).step_by(4) {
            let rows = 4.min(h - y0);
            for xx in 0..w {
                let mut r = 0;
                if rows == 4 {
                    let i = fl.at(xx, y0);
                    let s = fl.stride;
                    let quiet = (0..4).all(|q| {
                        let fg = fl.f[i + q * s];
                        fg & (SIG | VISIT) == 0 && fg & AROUND == 0
                    });
                    if quiet {
                        let first = (0..4).find(|q| bit((y0 + q) * w + xx) != 0);
                        let Some(q) = first else {
                            enc.encode(0, &mut cx[17]);
                            continue;
                        };
                        enc.encode(1, &mut cx[17]);
                        enc.encode((q >> 1) as u32, &mut cx[18]);
                        enc.encode((q & 1) as u32, &mut cx[18]);
                        let k = (y0 + q) * w + xx;
                        let j = i + q * s;
                        let (c, xr) = sc(fl.f[j]);
                        enc.encode(neg[k] as u32 ^ xr, &mut cx[c]);
                        fl.set_sig(j, neg[k]);
                        gain += one * (2.0 * x(k) - one);
                        r = q + 1;
                    }
                }
                while r < rows {
                    let y = y0 + r;
                    let i = fl.at(xx, y);
                    let fg = fl.f[i];
                    if fg & (SIG | VISIT) == 0 {
                        let k = y * w + xx;
                        let b = bit(k);
                        enc.encode(b, &mut cx[zc(fg, band)]);
                        if b != 0 {
                            let (c, xr) = sc(fg);
                            enc.encode(neg[k] as u32 ^ xr, &mut cx[c]);
                            fl.set_sig(i, neg[k]);
                            gain += one * (2.0 * x(k) - one);
                        }
                    }
                    r += 1;
                }
            }
        }
        for y in 0..h {
            let i = fl.at(0, y);
            fl.f[i..i + w].iter_mut().for_each(|f| *f &= !VISIT);
        }
        push(enc, gain / f);
    }
    let data = enc.flush().to_vec();
    let len = data.len() as u32;
    let mut last = 0;
    for p in passes.iter_mut() {
        p.rate = p.rate.min(len).max(last);
        // (a truncation never ends on 0xFF: the byte after it is what tells it apart from a marker)
        while p.rate < len && p.rate > 0 && data[p.rate as usize - 1] == 0xff {
            p.rate += 1;
        }
        last = p.rate;
    }
    Coded { data, passes, zero }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What is coded with every pass comes back exactly, at every size, in every band.
    #[test]
    fn blocks_come_back() {
        let mut s = 7u64;
        let mut rnd = |m: u32| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) as u32) % m
        };
        let mut enc = Encoder::new();
        for (w, h) in [(1, 7), (1, 1), (2, 3), (5, 4), (7, 9), (32, 16), (64, 64), (1, 64), (64, 1), (13, 5)] {
            for band in 0..3 {
                for sparse in [2, 30] {
                    let n = w * h;
                    let v: Vec<u32> = (0..n).map(|_| if rnd(sparse) == 0 { rnd(300) << FRAC } else { 0 }).collect();
                    let neg: Vec<bool> = (0..n).map(|_| rnd(2) == 1).collect();
                    let mut fl = Flags::new(w, h);
                    let c = encode(&v, &neg, w, h, 12, band, &mut fl, &mut enc);
                    let mut out = vec![0i32; n];
                    let segs = [(c.passes.len() as u8, c.data.len() as u32)];
                    let p0 = 12 - 1 - c.zero as i32;
                    let mut fl = Flags::new(w, h);
                    decode(&c.data, &segs, p0, Style { style: 0, band }, w, h, &mut out, &mut fl).unwrap();
                    for i in 0..n {
                        let want = (v[i] >> FRAC) as i32 * if neg[i] && v[i] >> FRAC != 0 { -1 } else { 1 };
                        assert_eq!(out[i] / 2, want, "{w}x{h} band {band} at {i}");
                    }
                }
            }
        }
    }
}
