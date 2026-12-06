//! A VC-3 encoder, written from SMPTE ST 2019-1:2016 (pub.smpte.org) and nothing else: frames of the resolution independent compression ids
//! 1270 to 1274 (4:4:4 at 10 bits, 4:2:2 at 10 and 8), and where the picture is 1920 x 1080 the ids of the HD profile that are the same
//! (6.2: "a VC-3 encoder shall use the HD profile encoding, whenever applicable"). Constant bit rate, progressive, without alpha.
//!
//! Clauses: 6.3 (macroblocks and their blocks, Tables 5 and 6), 7.1 (size of a frame, equation 7.1), 7.2 (header, Table 8, Figures 19 to 26),
//! 7.3 (macroblock data, Figure 30, padding of a scan line), 7.4 (EOF signature, Figure 39), 8.2 (DC prediction 8.2.4, AC codes 8.2.5 and
//! Annex A, zig-zag Figure 48, quantization 8.2.7 equation 8.2, forward DCT 8.2.8.2 equation 8.4), Annex C (Tables C.1, C.2), D and E (tables.rs).
//! How the scale factor of each macroblock is chosen is the encoder's own (the standard leaves it open, 8.2.7): the finest one with which the frame
//! fits, then the next finer one for as many scan lines as still fit.
//!
//! Where the decoders in use read otherwise than the text, it is written as they read (measured from outside, :
//! - 1271 is weighted by Table D.4, not by Table D.1 that Table C.2 names: a DNxHR HQX file of Avid's codec (colour bars, 12 bits) comes back
//!   with its bars flat to 2 codes of 4096 beside every edge with D.4 and off by up to 34 with D.1; ffmpeg's encoder weights 1271 so as well
//!   (39.6 against 35.5 dB of its colours), and its decoder reads it so.
//! - 1270 of Y'CbCr is told as both of those encoders tell it: CLF 1 (7.2.5) and ACF 1 in every macroblock (7.3.1.1, Figure 31), a picture of
//!   RGB whose every macroblock is coded as Y'CbCr. With CLF 0 ffmpeg's decoder and `pn_dnx` take the samples for RGB. ACF 1 is not allowed with the colour
//!   volume out of band (CLV 11), so 1270 is of BT.709 or BT.2020.
#![forbid(unsafe_code)]
pub mod tables;
use tables::{Vlc, Weights};

/// Of the four families of the resolution independent profile (Table C.2) and the one of 4:4:4.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// 1274: 8 bits 4:2:2, the smallest.
    Lb,
    /// 1273: 8 bits 4:2:2.
    Sq,
    /// 1272: 8 bits 4:2:2.
    Hq,
    /// 1271: 10 bits 4:2:2.
    Hqx,
    /// 1270: 10 bits Y'CbCr 4:4:4.
    Ycc444,
}
/// What the colour difference signals are made of (Coding Control B, CLV, 7.2.5).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Volume {
    Bt709,
    /// Non-constant luminance; resolution independent ids only.
    Bt2020,
    /// Said by the container.
    OutOfBand,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Width and height: 1 to 16384; even for 4:2:2.
    Size(u32, u32),
    /// The planes are smaller than the picture.
    Planes(&'static str),
    /// BT.2020 is of the resolution independent ids; at 1920 x 1080 the HD id is used (6.2).
    Volume,
    /// 4:4:4 of Y'CbCr is told in macroblocks of ACF 1, which a colour volume out of band does not allow (7.3.1.1).
    Volume444,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Size(w, h) => {
                write!(f, "VC-3 takes 1 to 16384 samples a line and lines, an even number of samples in 4:2:2: not {w} x {h}")
            }
            Error::Planes(s) => write!(f, "VC-3: {s}"),
            Error::Volume => write!(f, "VC-3 at 1920 x 1080 is of the HD profile, which knows BT.709 alone"),
            Error::Volume444 => write!(f, "VC-3 4:4:4 is of BT.709 or BT.2020"),
        }
    }
}
impl std::error::Error for Error {}

/// A compression id as Annex C has it.
struct Cid {
    id: u32,
    /// Header version (7.2.1).
    hvn: u8,
    bits: u8,
    c444: bool,
    weights: &'static Weights,
    vlc: &'static Vlc,
    /// Of equation 8.1 and 8.2.
    p: i32,
    /// HD: bytes of a frame (Table C.1); RI: the reference size C0 for 8160 macroblocks (Table C.2).
    bytes: usize,
}
const fn cid(id: u32, hvn: u8, bits: u8, c444: bool, weights: &'static Weights, vlc: &'static Vlc, p: i32, bytes: usize) -> Cid {
    Cid { id, hvn, bits, c444, weights, vlc, p, bytes }
}
// Table C.1 (HD, 1920 x 1080 progressive) and Table C.2 (RI); p after 8.2.7.
static C1235: Cid = cid(1235, 1, 10, false, &tables::D1, &tables::E1, 8, 917_504);
static C1237: Cid = cid(1237, 1, 8, false, &tables::D2, &tables::E4, 32, 606_208);
static C1238: Cid = cid(1238, 1, 8, false, &tables::D3, &tables::E7, 32, 917_504);
static C1253: Cid = cid(1253, 1, 8, false, &tables::D2, &tables::E4, 32, 188_416);
static C1270: Cid = cid(1270, 3, 10, true, &tables::D11, &tables::E1, 32, 1_835_008);
// (D.4 in place of D.1: see the head of this file)
static C1271: Cid = cid(1271, 3, 10, false, &tables::D4, &tables::E1, 32, 917_504);
static C1272: Cid = cid(1272, 3, 8, false, &tables::D3, &tables::E7, 32, 917_504);
static C1273: Cid = cid(1273, 3, 8, false, &tables::D2, &tables::E4, 32, 606_208);
static C1274: Cid = cid(1274, 3, 8, false, &tables::D2, &tables::E4, 32, 188_416);
/// Macroblocks of the reference size of Table C.2.
const MT: usize = 8160;

/// Figure 48: the place `v * 8 + u` of the coefficient that comes r-th in the bitstream.
const ZIGZAG: [u8; 64] = {
    // r of every place, as the figure draws it: lines are v, columns u
    const R: [[u8; 8]; 8] = [
        [0, 1, 5, 6, 14, 15, 27, 28],
        [2, 4, 7, 13, 16, 26, 29, 42],
        [3, 8, 12, 17, 25, 30, 41, 43],
        [9, 11, 18, 24, 31, 40, 44, 53],
        [10, 19, 23, 32, 39, 45, 52, 54],
        [20, 22, 33, 38, 46, 51, 55, 60],
        [21, 34, 37, 47, 50, 56, 59, 61],
        [35, 36, 48, 49, 57, 58, 62, 63],
    ];
    let mut z = [0u8; 64];
    let mut v = 0;
    while v < 8 {
        let mut u = 0;
        while u < 8 {
            z[R[v][u] as usize] = (v * 8 + u) as u8;
            u += 1;
        }
        v += 1;
    }
    z
};

/// A picture as the decoders of the system and `pn_dnx` have it: luma, then Cb Cr pairs (half as many a line in 4:2:2); samples of 8 bits as
/// bytes, deeper ones as little-endian 16 bits, left-aligned.
pub struct Picture<'a> {
    pub luma: &'a [u8],
    pub luma_stride: usize,
    pub chroma: &'a [u8],
    pub chroma_stride: usize,
    pub words: bool,
}

pub struct Encoder {
    cid: &'static Cid,
    w: usize,
    h: usize,
    /// Macroblocks of a line and lines of them.
    nw: usize,
    ns: usize,
    header: usize,
    frame: usize,
    volume: Volume,
    /// Bits of the amplitude codes `[run > 0][amplitude]`, with the sign and the index.
    cost: Box<[[u8; 4097]; 2]>,
    quarter: bool,
}
fn cid_of(class: Class, w: usize, h: usize) -> &'static Cid {
    match (class, (w, h) == (1920, 1080)) {
        (Class::Lb, true) => &C1253,
        (Class::Sq, true) => &C1237,
        (Class::Hq, true) => &C1238,
        (Class::Hqx, true) => &C1235,
        (Class::Lb, false) => &C1274,
        (Class::Sq, false) => &C1273,
        (Class::Hq, false) => &C1272,
        (Class::Hqx, false) => &C1271,
        (Class::Ycc444, _) => &C1270,
    }
}
/// Bytes of every frame of this size.
pub fn frame_bytes(class: Class, width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    let cid = cid_of(class, w, h);
    if cid.hvn < 3 { cid.bytes } else { ri_size(cid.bytes, w.div_ceil(16) * h.div_ceil(16)) }
}
impl Encoder {
    pub fn new(class: Class, width: u32, height: u32, volume: Volume) -> Result<Encoder, Error> {
        let (w, h) = (width as usize, height as usize);
        if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) || class != Class::Ycc444 && !w.is_multiple_of(2) {
            return Err(Error::Size(width, height));
        }
        let cid = cid_of(class, w, h);
        if cid.hvn < 3 && volume == Volume::Bt2020 {
            return Err(Error::Volume);
        }
        if cid.c444 && volume == Volume::OutOfBand {
            return Err(Error::Volume444);
        }
        let (nw, ns) = (w.div_ceil(16), h.div_ceil(16));
        // 7.2: 640 bytes up to 1088 lines, 4 more for every 16 beyond
        let header = 640 + 4 * ns.saturating_sub(68);
        let frame = frame_bytes(class, width, height);
        let mut cost = Box::new([[0u8; 4097]; 2]);
        let pbits = if cid.bits == 8 { 4 } else { 6 };
        for (run, row) in cost.iter_mut().enumerate() {
            for (a, c) in row.iter_mut().enumerate().skip(1).take(max_amp(cid.bits) as usize) {
                let (index, base) = amp_parts(a as u32);
                *c = cid.vlc.amp[run][index as usize][base as usize - 1].len + 1 + if index { pbits } else { 0 };
            }
        }
        Ok(Encoder { cid, w, h, nw, ns, header, frame, volume, cost, quarter: false })
    }
    /// Colours of half the lines (4:2:0, of DNxHR alone): no export has them, the tests of the decoder do.
    #[doc(hidden)]
    pub fn quarter(self) -> Encoder {
        Encoder { quarter: self.cid.hvn >= 3 && !self.cid.c444, ..self }
    }
    pub fn cid(&self) -> u32 {
        self.cid.id
    }
    /// Bytes of every frame.
    pub fn frame_bytes(&self) -> usize {
        self.frame
    }
    /// Bits of a sample.
    pub fn bits(&self) -> u8 {
        self.cid.bits
    }
    pub fn is_444(&self) -> bool {
        self.cid.c444
    }
    /// One frame; `threads` share its scan lines.
    pub fn encode(&self, p: &Picture<'_>, threads: usize) -> Result<Vec<u8>, Error> {
        let (cw, size) = (if self.cid.c444 { self.w } else { self.w.div_ceil(2) }, if p.words { 2 } else { 1 });
        let need = |stride: usize, n: usize| stride.checked_mul(self.h - 1).and_then(|x| x.checked_add(n * size));
        if p.luma_stride < self.w * size || need(p.luma_stride, self.w).is_none_or(|n| p.luma.len() < n) {
            return Err(Error::Planes("the luma plane is smaller than the picture"));
        }
        if p.chroma_stride < 2 * cw * size || !self.quarter && need(p.chroma_stride, 2 * cw).is_none_or(|n| p.chroma.len() < n) {
            return Err(Error::Planes("the chroma plane is smaller than the picture"));
        }
        let threads = threads.clamp(1, self.ns);
        // 1. transform: coefficients of every scan line once, and what its DC values cost
        let rows: Vec<Line> = par(self.ns, threads, |s| self.transform(p, s));
        // 2. the finest scale factor with which everything fits (7.3.2: the rest is padding)
        let budget = (self.frame - self.header - 4) as u64 * 8;
        let total = |q: u32| -> (Vec<u64>, u64) {
            let bits: Vec<u64> = par(self.ns, threads, |s| self.line_bits(&rows[s], q));
            let all = bits.iter().sum();
            (bits, all)
        };
        // where it lies, from every fourth scan line (a pass over all of them costs as much as the transform); then the place itself, from
        // there outwards with steps that double, and halving between: two or three passes over all lines where the guess was right
        let some: Vec<usize> = (0..self.ns).step_by(if self.ns >= 16 { 4 } else { 1 }).collect();
        let guess = |q: u32| -> u64 {
            let bits: u64 = par(some.len(), threads, |k| self.line_bits(&rows[some[k]], q)).iter().sum();
            bits * self.ns as u64 / some.len() as u64
        };
        let (mut lo, mut hi) = (1u32, 2047u32);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if guess(mid) <= budget { hi = mid } else { lo = mid + 1 }
        }
        let mut seen: std::collections::HashMap<u32, (Vec<u64>, u64)> = std::collections::HashMap::new();
        let mut fits = |q: u32| seen.entry(q).or_insert_with(|| total(q)).1 <= budget;
        let g = lo;
        let (mut lo, mut hi) = if fits(g) { (g, g) } else { (g + 1, 2047) };
        if hi == g {
            // finer while it fits
            let mut step = 1;
            while lo > 1 {
                let t = lo.saturating_sub(step).max(1);
                if fits(t) {
                    (lo, hi) = (t, t);
                    step *= 2;
                } else {
                    lo = t + 1;
                    break;
                }
            }
        } else {
            // coarser until it fits
            let mut step = 1;
            loop {
                let t = (g + step).min(2047);
                if t == 2047 || fits(t) {
                    hi = t;
                    break;
                }
                lo = t + 1;
                step *= 2;
            }
        }
        while lo < hi {
            let mid = (lo + hi) / 2;
            if fits(mid) { hi = mid } else { lo = mid + 1 }
        }
        let q = lo;
        let mut qs = vec![q; self.ns];
        if q > 1 {
            // lines one step finer for as long as they fit
            let mut take = |q: u32| seen.remove(&q).unwrap_or_else(|| total(q));
            let (at, mut used) = take(q);
            let (finer, _) = take(q - 1);
            for s in 0..self.ns {
                let more = finer[s] - at[s];
                if used + more <= budget {
                    used += more;
                    qs[s] = q - 1;
                }
            }
        }
        // 3. the scan lines, each on a boundary of four bytes
        let lines: Vec<Vec<u8>> = par(self.ns, threads, |s| self.write_line(&rows[s], qs[s]));
        let mut out = vec![0u8; self.frame];
        self.head(&mut out, &lines);
        let mut at = self.header;
        for l in &lines {
            out[at..at + l.len()].copy_from_slice(l);
            at += l.len();
        }
        debug_assert!(at <= self.frame - 4, "{at} of {}", self.frame);
        // Figure 39: without a CRC
        let n = out.len();
        out[n - 4..].copy_from_slice(&[0x60, 0x0d, 0xc0, 0xde]);
        Ok(out)
    }
    /// Blocks of a macroblock: 8 (4:2:2) or 12 (4:4:4).
    fn blocks(&self) -> usize {
        if self.cid.c444 { 12 } else if self.quarter { 6 } else { 8 }
    }
    /// Coefficients of scan line `s` in the order of the bitstream (Tables 5 and 6, Figure 48), eight times as large, and the bits of its DC codes.
    fn transform(&self, p: &Picture<'_>, s: usize) -> Line {
        let nb = self.blocks();
        let mut coef = vec![0i16; self.nw * nb * 64];
        let bits = self.cid.bits as u32;
        let shift = 1i32 << (bits - 1);
        let max = (1i32 << bits) - 1;
        let sample = |plane: &[u8], stride: usize, lines: usize, x: usize, y: usize| -> i32 {
            let y = y.min(lines - 1);
            if p.words {
                let i = y * stride + x * 2;
                let v = u16::from_le_bytes([plane[i], plane[i + 1]]) as i32;
                let sh = 16 - bits;
                ((v + (1 << (sh - 1))) >> sh).min(max)
            } else {
                let v = plane[y * stride + x] as i32;
                v << (bits - 8)
            }
        };
        let c444 = self.cid.c444;
        let cw = if c444 { self.w } else { self.w.div_ceil(2) };
        let ch = if self.quarter { self.h.div_ceil(2) } else { self.h };
        let mut dc_bits = 0u64;
        let mut pred = [0i32; 3];
        let dc_lim = if bits == 8 { 1023 } else { 4095 };
        let mut x = [[0i32; 8]; 8];
        for m in 0..self.nw {
            for k in 0..nb {
                // which plane, and the corner of the block in it
                let (comp, bx, by) = if c444 {
                    let comp = (k % 6) / 2;
                    (comp, m * 16 + (k % 2) * 8, s * 16 + (k / 6) * 8)
                } else {
                    match k {
                        0 | 1 | 4 | 5 => (0, m * 16 + (k % 2) * 8, s * 16 + (k / 4) * 8),
                        // (table 4: one pair of colours)
                        2 | 3 if self.quarter => (k - 1, m * 8, s * 8),
                        2 | 6 => (1, m * 8, s * 16 + (k / 4) * 8),
                        _ => (2, m * 8, s * 16 + (k / 4) * 8),
                    }
                };
                for (j, line) in x.iter_mut().enumerate() {
                    for (i, v) in line.iter_mut().enumerate() {
                        *v = match comp {
                            0 => sample(p.luma, p.luma_stride, self.h, (bx + i).min(self.w - 1), by + j),
                            c => {
                                let cx = (bx + i).min(cw - 1);
                                sample(p.chroma, p.chroma_stride, ch, cx * 2 + c - 1, by + j)
                            }
                        } - shift;
                    }
                }
                let out = &mut coef[(m * nb + k) * 64..][..64];
                fdct(&x, out);
                // the DC: not quantized (8.2.7), told as the difference to the one before of its component (8.2.4)
                let sum: i32 = x.iter().flatten().sum();
                let dc = ((sum + 4) >> 3).clamp(-dc_lim - 1, dc_lim);
                out[0] = dc as i16;
                dc_bits += dc_code(self.cid.vlc, dc - pred[comp]).1 as u64;
                pred[comp] = dc;
            }
        }
        Line { coef, dc_bits }
    }
    /// Bits of a scan line at scale factor q, with its padding.
    fn line_bits(&self, l: &Line, q: u32) -> u64 {
        let nb = self.blocks();
        let mut n = l.dc_bits + 12 * self.nw as u64;
        for (k, b) in l.coef.as_chunks::<64>().0.iter().enumerate() {
            let div = self.divisors(q, k % nb);
            let mut run = 0usize;
            for r in 1..64 {
                let a = self.amp(b[r], &div, r);
                if a == 0 {
                    run += 1;
                    continue;
                }
                n += self.cost[(run > 0) as usize][a as usize] as u64;
                if run > 0 {
                    n += self.cid.vlc.run[run - 1].len as u64;
                }
                run = 0;
            }
            n += self.cid.vlc.eob.len as u64;
        }
        n.div_ceil(32) * 32
    }
    /// Luma and chroma have their weights (Annex D), 4:4:4 one for all.
    /// The largest amplitude whose value after equation 8.1 is still inside of what the inverse DCT takes (Table 14), and at most what an index
    /// can say (Annex A), too.
    fn divisors(&self, q: u32, k: usize) -> Quant {
        let chroma = !self.cid.c444 && !matches!(k, 0 | 1 | 4 | 5);
        let w = if chroma { &self.cid.weights.chroma } else { &self.cid.weights.luma };
        let (p, lim) = (self.cid.p, if self.cid.bits == 8 { 1023 } else { 4095 });
        let mut o = Quant { div: [1; 64], most: [0; 64] };
        for r in 1..64 {
            let wq = q as i32 * w[ZIGZAG[r] as usize] as i32;
            o.div[r] = 8 * wq;
            let half = if w[ZIGZAG[r] as usize] as i32 != p { p / 2 } else { 0 };
            let room = lim * p + p - 1 - wq / 2 - half;
            o.most[r] = if room < 0 { 0 } else { ((room / wq) as u32).min(max_amp(self.cid.bits)) };
        }
        o
    }
    /// Equation 8.2 of a coefficient that is eight times as large.
    fn amp(&self, c8: i16, q: &Quant, r: usize) -> u32 {
        ((self.cid.p * (c8 as i32).abs() / q.div[r]) as u32).min(q.most[r])
    }
    fn write_line(&self, l: &Line, q: u32) -> Vec<u8> {
        let nb = self.blocks();
        let vlc = self.cid.vlc;
        let pbits = if self.cid.bits == 8 { 4 } else { 6 };
        let mut w = Bits::default();
        let mut pred = [0i32; 3];
        // (Figure 31: ACF 1, Y'CbCr in a picture of CLF 1; Figure 30: 0)
        let acf = self.cid.c444 as u32;
        for mb in l.coef.chunks_exact(nb * 64) {
            // Figures 30 and 31: the scale factor, then ACF or 0
            w.put(q << 1 | acf, 12);
            for (k, b) in mb.as_chunks::<64>().0.iter().enumerate() {
                let comp = if self.cid.c444 { (k % 6) / 2 } else { [0, 0, 1, 2, 0, 0, 1, 2][k] };
                let dc = b[0] as i32;
                let (code, _) = dc_code(vlc, dc - pred[comp]);
                pred[comp] = dc;
                for (bits, len) in code {
                    w.put(bits, len);
                }
                let div = self.divisors(q, k);
                let mut run = 0usize;
                for r in 1..64 {
                    let a = self.amp(b[r], &div, r);
                    if a == 0 {
                        run += 1;
                        continue;
                    }
                    // Figure A.2: amplitude, sign, index, run
                    let (index, base) = amp_parts(a);
                    let c = vlc.amp[(run > 0) as usize][index as usize][base as usize - 1];
                    w.put(c.bits, c.len as u32);
                    w.put((b[r] < 0) as u32, 1);
                    if index {
                        w.put((a - 1) >> 6, pbits);
                    }
                    if run > 0 {
                        let c = vlc.run[run - 1];
                        w.put(c.bits, c.len as u32);
                    }
                    run = 0;
                }
                w.put(vlc.eob.bits, vlc.eob.len as u32);
            }
        }
        // 7.3.1.3: zeros up to the next four bytes
        w.align(32);
        w.into_bytes()
    }
    /// Table 8 and Figures 19 to 26.
    fn head(&self, o: &mut [u8], lines: &[Vec<u8>]) {
        let c = self.cid;
        o[..4].copy_from_slice(&(self.header as u32).to_be_bytes());
        o[4] = c.hvn;
        // CBR, a progressive frame; MACF 0, no CRC; no alpha
        o[5] = 0x01;
        o[6] = 0x80;
        o[7] = 0xa0;
        let (w, h) = (self.w as u16, self.h as u16);
        o[0x18..0x1a].copy_from_slice(&h.to_be_bytes());
        o[0x1a..0x1c].copy_from_slice(&w.to_be_bytes());
        // pixel aspect 0/0: said out of band (RI), or by the id (HD)
        o[0x1d..0x1f].copy_from_slice(&h.to_be_bytes());
        let sbd = match c.bits {
            8 => 1,
            10 => 2,
            _ => 3,
        };
        o[0x21] = sbd << 5 | 0x18;
        // progressive
        o[0x22] = 0x88;
        o[0x28..0x2c].copy_from_slice(&c.id.to_be_bytes());
        let clv = match (c.hvn, self.volume) {
            (3, Volume::Bt2020) => 1,
            (3, Volume::OutOfBand) => 3,
            _ => 0,
        };
        // frame encoding, 4:2:2 or 4:4:4, the colour volume; CLF 0 (Y'CbCr) for 4:2:2, CLF 1 for 4:4:4 (its macroblocks say Y'CbCr)
        o[0x2c] = 0x80 | if c.c444 { 2 << 5 | 1 } else { (self.quarter as u8) << 5 } | clv << 1;
        // no time code, no user data
        o[0x5f] = 0x01;
        let area = 4 * self.ns.max(68);
        o[0x167] = 0x02;
        o[0x16a..0x16c].copy_from_slice(&((area + 4) as u16).to_be_bytes());
        o[0x16c..0x16e].copy_from_slice(&(self.ns as u16).to_be_bytes());
        o[0x16f] = 0x10;
        let mut at = 0u32;
        for (s, l) in lines.iter().enumerate() {
            o[0x170 + 4 * s..][..4].copy_from_slice(&at.to_be_bytes());
            at += l.len() as u32;
        }
    }
}
/// 8 · q · W(u, v) of the coefficients in the order of the bitstream, and the largest amplitude of each.
struct Quant {
    div: [i32; 64],
    most: [u32; 64],
}
struct Line {
    coef: Vec<i16>,
    dc_bits: u64,
}
/// Equation 7.1 with fA = 0, rounded as Note 1 of 7.1 does.
fn ri_size(c0: usize, nt: usize) -> usize {
    let size = c0 * nt / MT;
    let rem = size % 4096;
    let size = if rem >= 2048 { size + 4096 - rem } else { size - rem };
    size.max(8192)
}
/// Annex A: amplitudes to 64 alone, beyond with an index of 4 bits (8-bit video) or 6.
fn max_amp(bits: u8) -> u32 {
    if bits == 8 { 1024 } else { 4096 }
}
/// (in the index range, the amplitude that the code says).
fn amp_parts(a: u32) -> (bool, u32) {
    if a <= 64 { (false, a) } else { (true, a - ((a - 1) >> 6) * 64) }
}
/// 8.2.4: the code of η, then ρ (Figure 46 the other way round). Returns the pieces and their bits.
fn dc_code(vlc: &Vlc, e: i32) -> ([(u32, u32); 2], u32) {
    let n = 32 - e.unsigned_abs().leading_zeros();
    let n = n.min(vlc.dc_max as u32);
    let rho = if e >= 0 { e as u32 } else { (e + (1 << n) - 1) as u32 };
    let c = vlc.dc[n as usize];
    ([(c.bits, c.len as u32), (rho, n)], c.len as u32 + n)
}
/// Equation 8.4 of a block of samples less the half of their range (`x[line][sample]`), in the order of the bitstream, eight times as large.
fn fdct(x: &[[i32; 8]; 8], out: &mut [i16]) {
    let c = basis();
    let mut t = [[0f32; 8]; 8];
    for j in 0..8 {
        for u in 0..8 {
            t[j][u] = (0..8).map(|i| c[u][i] * x[j][i] as f32).sum();
        }
    }
    for r in 1..64 {
        let (v, u) = (ZIGZAG[r] as usize / 8, ZIGZAG[r] as usize % 8);
        let s: f32 = (0..8).map(|j| c[v][j] * t[j][u]).sum();
        out[r] = (s * 8.0).round().clamp(-32767.0, 32767.0) as i16;
    }
}
/// C(u) / 2 · cos((2i + 1) u π / 16).
fn basis() -> &'static [[f32; 8]; 8] {
    static B: std::sync::OnceLock<[[f32; 8]; 8]> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        let mut b = [[0f32; 8]; 8];
        for (u, row) in b.iter_mut().enumerate() {
            for (i, v) in row.iter_mut().enumerate() {
                let c = if u == 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                *v = (c / 2.0 * ((2 * i + 1) as f64 * u as f64 * std::f64::consts::PI / 16.0).cos()) as f32;
            }
        }
        b
    })
}
/// The same work for every scan line, shared by threads; the results in their order.
fn par<T: Send>(n: usize, threads: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    if threads <= 1 || n < 2 {
        return (0..n).map(f).collect();
    }
    let f = &f;
    let mut parts: Vec<Vec<T>> = std::thread::scope(|sc| {
        let h: Vec<_> =
            (0..threads).map(|t| sc.spawn(move || (n * t / threads..n * (t + 1) / threads).map(f).collect::<Vec<T>>())).collect();
        h.into_iter().map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    parts.iter_mut().flat_map(std::mem::take).collect()
}
/// Bits, the first one the highest (Figure 28).
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Bits {
    fn put(&mut self, v: u32, len: u32) {
        if len == 0 {
            return;
        }
        self.acc = self.acc << len | (v as u64 & ((1u64 << len) - 1));
        self.n += len;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
    }
    fn align(&mut self, to: u32) {
        let total = self.out.len() as u32 * 8 + self.n;
        let pad = (to - total % to) % to;
        let mut left = pad;
        while left > 0 {
            let k = left.min(24);
            self.put(0, k);
            left -= k;
        }
    }
    fn into_bytes(self) -> Vec<u8> {
        debug_assert_eq!(self.n, 0);
        self.out
    }
}
#[cfg(test)]
mod tests;
