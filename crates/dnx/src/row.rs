// SPDX-License-Identifier: LGPL-2.1-or-later. After files of FFmpeg, see NOTICE.md.
//! One row of macroblocks: entropy decoding, dequantisation, and the pixels of its band of picture lines.
use crate::bits::Bits;
use crate::header::Header;
use crate::idct::{Coefs, Depth, idct};
use crate::vlc::{self, AcTable, EOB_MOVE, FAST};

/// Zigzag scan; positions as `column * 8 + row`, the order in which `idct` reads coefficients.
pub(crate) static SCAN: [u8; 64] = {
    let mut t = [0; 64];
    let (mut r, mut c, mut i) = (0usize, 0usize, 0);
    while i < 64 {
        t[i] = (c * 8 + r) as u8;
        let up = (r + c) % 2 == 0;
        if up && c < 7 && r > 0 {
            (r, c) = (r - 1, c + 1);
        } else if up {
            if c < 7 { c += 1 } else { r += 1 }
        } else if c > 0 && r < 7 {
            (r, c) = (r + 1, c - 1);
        } else {
            if r < 7 { r += 1 } else { c += 1 }
        }
        i += 1;
    }
    t
};

/// How a row ended.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    Ok,
    /// Decoded, but something about it cannot be right.
    Suspect,
    Bad,
}
/// The lines of the picture a row of macroblocks covers.
pub(crate) struct Band<'b> {
    pub luma: &'b mut [u8],
    pub luma_stride: usize,
    pub chroma: &'b mut [u8],
    pub chroma_stride: usize,
    /// Empty: alpha is not asked for.
    pub alpha: &'b mut [u8],
    pub alpha_stride: usize,
    /// First line and distance of lines inside the band (fields).
    pub first: usize,
    pub step: usize,
    /// Lines of the band in the picture.
    pub lines: usize,
}
#[derive(Copy, Clone)]
struct Scale {
    mul: i32,
    add: i32,
}
/// What all rows of a coding unit share.
pub(crate) struct Params {
    ac: &'static AcTable,
    dc: &'static [u8; 128],
    weights: [&'static [u8; 64]; 2],
    bias: i32,
    /// Weight for which the bias is left out (0 = none: that weight never occurs on AC positions).
    bias_skip: u8,
    shift: u32,
    dc_shift: u32,
    dc_start: i32,
    pub mbaff: bool,
    is_444: bool,
    is_420: bool,
    pub mbs: usize,
    pub width: usize,
    chroma_width: usize,
    bits: u8,
    /// Alpha lies behind the video of a row; without loss.
    pub alpha: Option<bool>,
}
impl Params {
    pub fn new(h: &Header) -> Self {
        let hqx = h.cid.cid == 1271;
        let (bias, shift, dc_shift) = match (h.bits, h.is_444) {
            (8, _) => (32, 6, 0),
            (10, s) if s || hqx => (32, 6, 0),
            (10, _) => (8, 4, 0),
            (_, true) => (32, 4, 2),
            (_, false) => (8, 4, 2),
        };
        Params {
            ac: vlc::ac(h.cid.ac),
            dc: vlc::dc(h.bits),
            weights: [h.cid.luma, h.cid.chroma],
            bias,
            bias_skip: if bias == 32 { 32 } else { 0 },
            shift,
            dc_shift,
            dc_start: 1 << (h.bits + 2),
            mbaff: h.mbaff,
            is_444: h.is_444,
            is_420: h.is_420,
            mbs: h.width.div_ceil(16) as usize,
            width: h.width as usize,
            chroma_width: if h.is_444 { h.width as usize } else { h.width.div_ceil(2) as usize },
            bits: h.bits,
            alpha: h.alpha.then_some(h.lossless_alpha),
        }
    }
    pub fn bytes(&self) -> usize {
        if self.bits == 8 { 1 } else { 2 }
    }
    /// Bytes of one line of the two planes.
    pub fn line_bytes(&self) -> (usize, usize) {
        (self.width * self.bytes(), self.chroma_width * 2 * self.bytes())
    }
}
/// Working memory of one thread.
pub(crate) struct Decoder<'p> {
    pub p: &'p Params,
    scale: [[Scale; 64]; 2],
    qscale: u32,
    coefs: Coefs,
    pub pixels: [[u16; 64]; 12],
    /// Which reading of the lossless alpha the last row had (`alpha`).
    pub alpha_way: usize,
    /// Colour models of the macroblocks in the rows that were decoded: bit 0 RGB, bit 1 YCbCr.
    pub act_seen: u8,
}
impl<'p> Decoder<'p> {
    pub fn new(p: &'p Params) -> Self {
        Decoder { p, scale: [[Scale { mul: 0, add: 0 }; 64]; 2], qscale: u32::MAX, coefs: [0; 64], pixels: [[0; 64]; 12], alpha_way: 0, act_seen: 0 }
    }
    pub fn set_qscale(&mut self, q: u32) {
        if q == self.qscale {
            return;
        }
        self.qscale = q;
        for (s, w) in self.scale.iter_mut().zip(self.p.weights) {
            for (s, &w) in s.iter_mut().zip(w) {
                let mul = (q * w as u32) as i32;
                *s = Scale { mul, add: (mul >> 1) + self.p.bias * i32::from(w != self.p.bias_skip) };
            }
        }
    }
    /// Decodes the row whose data starts `data`; `size` = bytes until the next row starts (None: unknown).
    pub fn row<D: Depth>(&mut self, data: &[u8], size: Option<usize>, band: &mut Band) -> Outcome {
        // there is no 8-bit 4:4:4
        if D::BITS > 8 && self.p.is_444 { self.row_of::<D, true>(data, size, band) } else { self.row_of::<D, false>(data, size, band) }
    }
    fn row_of<D: Depth, const C444: bool>(&mut self, data: &[u8], size: Option<usize>, band: &mut Band) -> Outcome {
        let p = self.p;
        let mut r = Bits::new(data);
        let mut dc = [p.dc_start; 3];
        let (mut suspect, mut act_seen) = (false, 0);
        for x in 0..p.mbs {
            r.refill();
            let field_mb = p.mbaff && r.take(1) != 0;
            let qscale = r.take(if p.mbaff { 10 } else { 11 });
            let act = r.take(1);
            act_seen |= 1 << act;
            self.set_qscale(qscale);
            // (tables 4 to 6: 4:2:0 has no second pair of colours)
            for n in 0..if C444 { 12 } else if p.is_420 { 6 } else { 8 } {
                let component = if C444 {
                    n / 2 % 3
                } else if n & 2 != 0 {
                    1 + (n & 1)
                } else {
                    0
                };
                if !self.block::<D>(&mut r, n, component, &mut dc[component]) {
                    return Outcome::Bad;
                }
            }
            if r.overrun() {
                return Outcome::Bad;
            }
            if (x + 1) * 16 <= p.width {
                self.store::<D, C444, true>(x, field_mb, band);
            } else {
                self.store::<D, C444, false>(x, field_mb, band);
            }
        }
        if p.alpha.is_some() {
            // (what is not asked for is not looked at)
            suspect |= !band.alpha.is_empty() && !self.alpha::<D>(r, size, band);
        } else if let Some(size) = size {
            let used = r.consumed_bits().div_ceil(8);
            if used > size {
                return Outcome::Bad;
            }
            suspect |= r.rest().iter().take(size - used).any(|&b| b != 0);
        }
        self.act_seen |= act_seen;
        // (7.3.1.1, figure 30: the last bit of the header is 0. Older encoders of broadcasters set it, in every macroblock)
        suspect |= act_seen == 3 && !C444;
        if suspect { Outcome::Suspect } else { Outcome::Ok }
    }
    #[inline(always)]
    pub fn block<D: Depth>(&mut self, reader: &mut Bits, n: usize, component: usize, last_dc: &mut i32) -> bool {
        let p = self.p;
        let (fast, shift) = (&*p.ac.fast, p.shift);
        let scale = &self.scale[usize::from(component != 0)];
        let c = &mut self.coefs;
        *c = [0; 64];
        let mut r = *reader;
        r.refill();
        let e = p.dc[r.peek(7) as usize] as u32;
        r.skip(e >> 4);
        let len = e & 15;
        if len != 0 {
            // a difference whose first bit is 0 is negative
            let v = r.take(len) as i32;
            let d = if v >> (len - 1) == 0 { v - (1 << len) + 1 } else { v };
            *last_dc = last_dc.wrapping_add(d << p.dc_shift);
        }
        c[0] = *last_dc as i16;
        let (mut i, mut last) = (0u32, 0u32);
        'symbols: loop {
            r.refill();
            for _ in 0..4 {
                let mut s = fast[r.peek(FAST) as usize];
                let long = s == 0;
                if long {
                    (s, r) = p.ac.slow(r);
                } else {
                    r.skip(s & 0x3f);
                }
                i += s >> 8 & 0xff;
                if i > 63 {
                    break 'symbols;
                }
                last = i;
                let q = scale[i as usize & 63];
                let sign = s as i32 >> 31;
                let v = ((s << 1 >> 17) as i32).wrapping_mul(q.mul).wrapping_add(q.add) >> shift;
                c[SCAN[i as usize & 63] as usize & 63] = ((v ^ sign) - sign) as i16;
                if long {
                    continue 'symbols;
                }
            }
        }
        *reader = r;
        idct::<D>(c, last as usize, &mut self.pixels[n]);
        i >= EOB_MOVE
    }
    /// Writes the macroblock at column `x`; `FULL`: all of its 16 columns are in the picture.
    fn store<D: Depth, const C444: bool, const FULL: bool>(&self, x: usize, field_mb: bool, b: &mut Band) {
        let p = self.p;
        let bytes = if D::BITS == 8 { 1 } else { 2 };
        let luma_n = if FULL { 16 } else { p.width - x * 16 } * bytes;
        let (chroma_x, chroma_side) = if C444 { (x * 16, 16) } else { (x * 8, 8) };
        let chroma_n = if FULL { chroma_side } else { p.chroma_width - chroma_x } * 2 * bytes;
        let below = if C444 { 6 } else { 4 };
        for l in 0..16 {
            let line = b.first + l * b.step;
            if line >= b.lines {
                break;
            }
            let (lower, j) = if field_mb { (l & 1, l >> 1) } else { (l >> 3, l & 7) };
            let px = |block: usize| -> &[u16; 8] { self.pixels[block + lower * below][j * 8..].first_chunk().expect("a line of a block") };
            let dst = &mut b.luma[line * b.luma_stride + x * 16 * bytes..][..luma_n];
            let luma: [u16; 16] = std::array::from_fn(|i| if i < 8 { px(0)[i] } else { px(1)[i - 8] });
            write::<D>(dst, &luma);
            if p.is_420 {
                if l % 2 == 0 {
                    let of = |block: usize| -> &[u16; 8] { self.pixels[block][l / 2 * 8..].first_chunk().expect("a line of a block") };
                    write::<D>(&mut b.chroma[line / 2 * b.chroma_stride + chroma_x * 2 * bytes..][..chroma_n], &pairs(of(2), of(3)));
                }
                continue;
            }
            let cdst = &mut b.chroma[line * b.chroma_stride + chroma_x * 2 * bytes..][..chroma_n];
            if C444 {
                let (left, right) = cdst.split_at_mut(chroma_n.min(16 * bytes));
                write::<D>(left, &pairs(px(2), px(4)));
                write::<D>(right, &pairs(px(3), px(5)));
            } else {
                write::<D>(cdst, &pairs(px(2), px(3)));
            }
        }
    }
}
#[inline(always)]
fn pairs(cb: &[u16; 8], cr: &[u16; 8]) -> [u16; 16] {
    std::array::from_fn(|i| if i & 1 == 0 { cb[i / 2] } else { cr[i / 2] })
}
/// Samples in output format; as many as `dst` has room for.
#[inline(always)]
fn write<D: Depth>(dst: &mut [u8], s: &[u16; 16]) {
    if D::BITS == 8 {
        match dst.first_chunk_mut::<16>() {
            Some(d) => *d = s.map(|v| v as u8),
            None => dst.iter_mut().zip(s).for_each(|(d, &v)| *d = v as u8),
        }
    } else {
        let shift = 16 - D::BITS;
        match dst.first_chunk_mut::<32>() {
            Some(d) => d.as_chunks_mut::<2>().0.iter_mut().zip(s).for_each(|(d, &v)| *d = (v << shift).to_le_bytes()),
            None => dst.as_chunks_mut::<2>().0.iter_mut().zip(s).for_each(|(d, &v)| *d = (v << shift).to_le_bytes()),
        }
    }
}
