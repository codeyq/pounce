// SPDX-License-Identifier: LGPL-2.1-or-later. Written for Pounce after the standard, not after FFmpeg, which has no such decoder.
//! Alpha of VC-3: SMPTE ST 2019-1:2016 and its amendment 1:2023. Behind the video macroblocks of a row lie as many of alpha (7.3.1, figure 27), coded with the
//! DCT like luma (6.3, 8.1.2), or without loss (7.3.1.2, 8.3). And alpha as Avid's older QuickTime codec writes it, which no document that is public has: a
//! second picture behind the first one, whose luma is alpha from black to white, and behind that where it begins.
//!
//! Where the standard says two things, what the bits say decides. Its words (7.3.1.2) have RL = 1 for runs and 0 for plain samples, its pseudo code (figure 50) the
//! other way round; the rest R of a run length is drawn from its highest bit on (figure 36), and by a note its lowest one comes first. A row is read in all four
//! ways until one ends where the row ends, with 256 samples in every macroblock. Its words (6.3, 8.1.2) give DCT alpha the matrix of luma, the heading of
//! table D.11 that one for three compression ids: the words go before tables (conformance notation), so luma's.
use crate::bits::Bits;
use crate::header::Header;
use crate::idct::Depth;
use crate::row::{Band, Decoder};
use crate::{Error, Info, Planes, Report};

/// Where alpha goes: little-endian 16 bit, 0 is nothing and 65535 all.
pub struct Alpha<'a> {
    pub data: &'a mut [u8],
    pub stride: usize,
}
/// Bytes of a coding unit (of a field): with alpha half as many more.
pub(crate) fn unit(h: &Header) -> usize {
    let n = h.cid.unit as usize;
    if h.alpha { n + n / 2 } else { n }
}
/// The picture behind the first one that is its alpha: the last four bytes say where it begins, and it is as large as the first one.
fn second(frame: &[u8]) -> Option<&[u8]> {
    let end = frame.len().checked_sub(4)?;
    let at = u32::from_be_bytes(*frame[end..].first_chunk()?) as usize;
    if at == 0 || at.checked_mul(2)? != end {
        return None;
    }
    let (a, b) = (Header::parse(frame).ok()?, Header::parse(&frame[at..]).ok()?);
    let same = |h: &Header| (h.cid.cid, h.width, h.height, h.bits, h.fields, h.is_444);
    (same(&a) == same(&b) && !a.alpha && !b.alpha).then_some(&frame[at..end])
}
/// Is there alpha in a whole frame, in its rows or behind it?
pub fn has_alpha(frame: &[u8]) -> bool {
    crate::info(frame).is_ok_and(|i| i.alpha) || second(frame).is_some()
}
/// `decode`, and alpha; opaque where there is none.
pub fn decode_with_alpha(frame: &[u8], out: &mut Planes<'_>, alpha: &mut Alpha<'_>, threads: usize) -> Result<Report, Error> {
    let i = crate::info(frame)?;
    let (line, h) = (i.width as usize * 2, i.height as usize);
    let fits =
        alpha.stride >= line && alpha.stride.checked_mul(h - 1).and_then(|n| n.checked_add(line)).is_some_and(|n| alpha.data.len() >= n);
    if !fits {
        return Err(Error::Planes("alpha plane too small"));
    }
    if let Some(d) = second(frame) {
        let mut r = crate::decode_frame(frame, out, None, threads)?;
        let a = behind(d, &i, alpha, threads)?;
        // (a row of it that is damaged is a row of the picture that is)
        r.rows.extend(a.rows);
        r.rows.sort_unstable();
        r.rows.dedup_by_key(|x| (x.row, x.unit));
        return Ok(r);
    }
    if !i.alpha {
        alpha.data.chunks_mut(alpha.stride).take(h).for_each(|l| l[..line].fill(0xff));
    }
    crate::decode_frame(frame, out, Some(alpha), threads)
}
fn behind(d: &[u8], i: &Info, alpha: &mut Alpha, threads: usize) -> Result<Report, Error> {
    let (w, h, b) = (i.width as usize, i.height as usize, if i.bits == 8 { 1 } else { 2 });
    let (cw, mut luma) = (if i.chroma == crate::Chroma::C422 { w.div_ceil(2) } else { w } * 2 * b, vec![0; w * h * b]);
    let mut chroma = vec![0; cw * h];
    let r =
        crate::decode_frame(d, &mut Planes { luma: &mut luma, luma_stride: w * b, chroma: &mut chroma, chroma_stride: cw }, None, threads)?;
    for (to, from) in alpha.data.chunks_mut(alpha.stride).zip(luma.chunks(w * b)) {
        for (k, o) in to[..w * 2].as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let v = if b == 1 { from[k] as u32 } else { u16::from_le_bytes([from[k * 2], from[k * 2 + 1]]) as u32 >> (16 - i.bits) };
            *o = full(v, i.bits as u32).to_le_bytes();
        }
    }
    Ok(r)
}
/// A sample of so many bits as one of 16, the largest as the largest.
fn full(v: u32, bits: u32) -> u16 {
    let max = (1 << bits) - 1;
    ((v.min(max) * 65535 + max / 2) / max) as u16
}
/// The readings of a row without loss: does RL = 1 mean runs; does the rest of a run length begin with its highest bit.
const WAYS: [(bool, bool); 4] = [(true, true), (true, false), (false, true), (false, false)];
impl Decoder<'_> {
    /// The alpha of a row, which begins where its video ended. False: it is not what it should be (then it is opaque, if nothing could be made of it).
    pub(crate) fn alpha<D: Depth>(&mut self, r: Bits, size: Option<usize>, band: &mut Band) -> bool {
        match self.p.alpha {
            Some(true) => self.lossless::<D>(r, size, band),
            _ => self.transformed::<D>(r, size, band),
        }
    }
    fn transformed<D: Depth>(&mut self, mut r: Bits, size: Option<usize>, band: &mut Band) -> bool {
        let p = self.p;
        let mut dc = 1 << (D::BITS + 2);
        for x in 0..p.mbs {
            r.refill();
            // (the header of a macroblock of this compression id)
            let field_mb = p.mbaff && r.take(1) != 0;
            let q = r.take(if p.mbaff { 10 } else { 11 });
            r.skip(1);
            self.set_qscale(q);
            let good = (0..4).all(|n| self.block::<D>(&mut r, n, 0, &mut dc)) && !r.overrun();
            if !good {
                opaque(band, p.width, x);
                return false;
            }
            for l in 0..16 {
                let (lower, j) = if field_mb { (l & 1, l >> 1) } else { (l >> 3, l & 7) };
                let of = |i: usize| self.pixels[lower * 2 + i / 8][j * 8 + i % 8] as u32;
                put::<D>(band, p.width, x, l, of);
            }
        }
        // (what was read out of the next row is none of this one)
        if over(&r, size) {
            opaque(band, p.width, 0);
        }
        ends(&r, size)
    }
    fn lossless<D: Depth>(&mut self, r: Bits, size: Option<usize>, band: &mut Band) -> bool {
        let p = self.p;
        let mut row = vec![[0u16; 256]; p.mbs];
        let mut whole = None;
        for k in 0..WAYS.len() {
            let way = (self.alpha_way + k) % WAYS.len();
            let mut at = r;
            let read = row.iter_mut().all(|mb| macroblock(&mut at, D::BITS, WAYS[way], mb)) && !at.overrun() && !over(&at, size);
            if read && ends(&at, size) {
                self.alpha_way = way;
                whole = Some(true);
                break;
            }
            whole = whole.or(read.then_some(false));
        }
        match whole {
            None => {
                opaque(band, p.width, 0);
                return false;
            }
            // (it could be read, and something is left over: as the words of the standard have it)
            Some(false) => {
                let mut at = r;
                let way = (0..WAYS.len()).find(|w| {
                    at = r;
                    row.iter_mut().all(|mb| macroblock(&mut at, D::BITS, WAYS[*w], mb)) && !at.overrun() && !over(&at, size)
                });
                debug_assert!(way.is_some());
            }
            Some(true) => {}
        }
        for (x, mb) in row.iter().enumerate() {
            for l in 0..16 {
                // (figure 16: from the left, the next line from the right)
                let of = |i: usize| mb[l * 16 + if l % 2 == 0 { i } else { 15 - i }] as u32;
                put::<D>(band, p.width, x, l, of);
            }
        }
        whole == Some(true)
    }
}
/// More was read than the row has.
fn over(r: &Bits, size: Option<usize>) -> bool {
    size.is_some_and(|n| r.consumed_bits().div_ceil(8) > n)
}
/// A row ends with this macroblock: what is left of it are zeros, less than a word where it is known how long it is (7.3.1.3), all of them to the mark of the end
/// where it is the last one.
fn ends(r: &Bits, size: Option<usize>) -> bool {
    let (used, rest) = (r.consumed_bits().div_ceil(8), r.rest());
    let zeros = |n: usize| rest.iter().take(n).all(|b| *b == 0);
    // (the last byte that was begun)
    let (mut last, bits) = (*r, (8 - r.consumed_bits() as u32 % 8) % 8);
    last.refill();
    if bits > 0 && last.take(bits) != 0 {
        return false;
    }
    match size {
        Some(n) => used <= n && n - used < 4 && zeros(n - used),
        None => zeros(rest.len().saturating_sub(4)),
    }
}
/// Line `l` of macroblock `x`.
fn put<D: Depth>(b: &mut Band, width: usize, x: usize, l: usize, of: impl Fn(usize) -> u32) {
    let line = b.first + l * b.step;
    if line >= b.lines {
        return;
    }
    let n = (width - x * 16).min(16);
    for (i, o) in b.alpha[line * b.alpha_stride + x * 32..][..n * 2].as_chunks_mut::<2>().0.iter_mut().enumerate() {
        *o = full(of(i), D::BITS).to_le_bytes();
    }
}
/// What cannot be read covers.
fn opaque(b: &mut Band, width: usize, from: usize) {
    for line in (b.first..b.lines).step_by(b.step).take(16) {
        b.alpha[line * b.alpha_stride..][from * 32..width * 2].fill(0xff);
    }
}
/// 7.3.1.2, 8.3: the 256 samples of a macroblock without loss, in the order in which they are coded.
fn macroblock(r: &mut Bits, bits: u32, (runs, high_first): (bool, bool), out: &mut [u16; 256]) -> bool {
    let mask = (1u32 << bits) - 1;
    r.refill();
    let head = r.take(4);
    if head > 1 {
        return false;
    }
    if (head == 1) != runs {
        for o in out.iter_mut() {
            r.refill();
            *o = r.take(bits) as u16;
        }
        return true;
    }
    // the difference that a sample has from the one before, or from the line through the two before; for so many samples
    let (mut one, mut two) = (mask >> 1, mask >> 1);
    let mut n = 0;
    while n < out.len() {
        r.refill();
        let line = r.take(1) == 1;
        let zeros = r.peek(9).leading_zeros() - 23;
        if zeros > 8 {
            return false;
        }
        r.skip(zeros + 1);
        let rest = if zeros == 0 { 0 } else { r.take(zeros) };
        let rest = if high_first || zeros == 0 { rest } else { rest.reverse_bits() >> (32 - zeros) };
        let run = (1usize << zeros) + rest as usize;
        if run > out.len() - n {
            return false;
        }
        let code = if r.take(1) == 0 {
            r.refill();
            r.take(bits)
        } else {
            let low = bits / 2 - 2;
            let mut q = 0u32;
            loop {
                r.refill();
                let ones = (!r.peek(32)).leading_zeros();
                q += ones;
                if q > mask >> low {
                    return false;
                }
                if ones == 32 {
                    r.skip(32);
                    continue;
                }
                r.skip(ones + 1);
                break;
            }
            r.refill();
            q << low | r.take(low)
        };
        let d = if code & 1 != 0 { mask.wrapping_sub(code >> 1) } else { code >> 1 };
        for o in &mut out[n..n + run] {
            let v = if line { one.wrapping_mul(2).wrapping_sub(two).wrapping_add(d) } else { one.wrapping_add(d) } & mask;
            (two, one) = (one, v);
            *o = v as u16;
        }
        n += run;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::ROW_TABLE;
    use crate::idct::{D8, D10};
    use crate::row::Params;
    use crate::{decode, vlc};
    use std::process::Command;

    #[derive(Default)]
    struct W(Vec<u8>, usize);
    impl W {
        fn push(&mut self, v: u32, n: u32) {
            for k in (0..n).rev() {
                if self.1 % 8 == 0 {
                    self.0.push(0);
                }
                if v >> k & 1 == 1 {
                    *self.0.last_mut().unwrap() |= 0x80 >> (self.1 % 8);
                }
                self.1 += 1;
            }
        }
        fn copy(&mut self, d: &[u8], from: usize, to: usize) {
            (from..to).for_each(|i| self.push((d[i / 8] >> (7 - i % 8) & 1) as u32, 1));
        }
        fn pad(&mut self) {
            while self.0.len() % 4 != 0 {
                self.0.push(0);
            }
            self.1 = self.0.len() * 8;
        }
    }
    /// A code of a book that means this, drawn out of the table that decodes it.
    fn dc_code(bits: u8, size: u8) -> (u32, u32) {
        let (v, e) = vlc::dc(bits).iter().enumerate().find(|e| e.1 & 15 == size).unwrap();
        (v as u32 >> (7 - (e >> 4)), (e >> 4) as u32)
    }
    fn end_code(book: usize) -> (u32, u32) {
        let (v, s) = vlc::ac(book).fast.iter().enumerate().find(|s| s.1 >> 8 & 0xff == vlc::EOB_MOVE).unwrap();
        (v as u32 >> (vlc::FAST - (s & 0x3f)), s & 0x3f)
    }
    /// A grey picture of a compression id, with the alpha of each row behind its video.
    fn frame(cid: u32, bits: u8, (w, h): (u32, u32), lossless: bool, pma: bool, alpha: &dyn Fn(&mut W, usize)) -> Vec<u8> {
        let (rows, mbs) = (h.div_ceil(16) as usize, w.div_ceil(16) as usize);
        let mut d = vec![0u8; 0x280];
        d[2..4].copy_from_slice(&0x280u16.to_be_bytes());
        (d[4], d[5], d[6], d[7]) = (3, 0x11, 0x80, 0xa1 | u8::from(lossless) << 1 | u8::from(pma) << 2);
        d[0x18..0x1a].copy_from_slice(&(h as u16).to_be_bytes());
        d[0x1a..0x1c].copy_from_slice(&(w as u16).to_be_bytes());
        d[0x21] = ((bits - 8) / 2 + 1) << 5 | 0x18;
        d[0x22] = 0x88;
        d[0x28..0x2c].copy_from_slice(&cid.to_be_bytes());
        d[0x2c] = if cid == 1270 { 0x41 } else { 0x01 };
        d[0x16c..0x16e].copy_from_slice(&(rows as u16).to_be_bytes());
        let book = crate::tables::CIDS.iter().find(|c| c.cid == cid).unwrap().ac;
        let ((a, an), (b, bn)) = (dc_code(bits, 0), end_code(book));
        for row in 0..rows {
            let at = (d.len() - 0x280) as u32;
            d[ROW_TABLE + row * 4..][..4].copy_from_slice(&at.to_be_bytes());
            let mut o = W::default();
            for _ in 0..mbs {
                o.push(32, 11);
                o.push(0, 1);
                for _ in 0..if cid == 1270 { 12 } else { 8 } {
                    o.push(a, an);
                    o.push(b, bn);
                }
            }
            alpha(&mut o, row);
            o.pad();
            d.extend(o.0);
        }
        d.extend([0x60, 0x0d, 0xc0, 0xde]);
        d
    }
    /// 256 samples as runs of a difference (from the one before, or from the line through both before), as figure 35 has them.
    fn code(o: &mut W, v: &[u16; 256], bits: u32, (runs, high_first): (bool, bool)) -> bool {
        let mask = (1u32 << bits) - 1;
        let mut x = W::default();
        let (mut one, mut two) = (mask >> 1, mask >> 1);
        let mut n = 0;
        while n < 256 {
            let long = |line: bool| {
                let (mut a, mut b) = (one, two);
                let d = (v[n] as u32).wrapping_sub(if line { a.wrapping_mul(2).wrapping_sub(b) } else { a }) & mask;
                let mut k = n;
                while k < 256 && v[k] as u32 == if line { a.wrapping_mul(2).wrapping_sub(b) } else { a }.wrapping_add(d) & mask {
                    (b, a) = (a, v[k] as u32);
                    k += 1;
                }
                (k - n, line, d)
            };
            let (run, line, d) = [long(false), long(true)].into_iter().max_by_key(|x| (x.0, !x.1)).unwrap();
            x.push(u32::from(line), 1);
            let zeros = run.ilog2();
            let rest = run as u32 - (1 << zeros);
            x.push(1, zeros + 1);
            if zeros > 0 {
                x.push(if high_first { rest } else { rest.reverse_bits() >> (32 - zeros) }, zeros);
            }
            // the difference with its sign: 0, -1, 1, -2, …
            let code = if d >> (bits - 1) == 0 { 2 * d } else { 2 * (mask - d) + 1 };
            let low = bits / 2 - 2;
            let q = code >> low;
            if q < bits - low {
                x.push(1, 1);
                (0..q).for_each(|_| x.push(1, 1));
                x.push(0, 1);
                x.push(code & ((1 << low) - 1), low);
            } else {
                x.push(0, 1);
                x.push(code, bits);
            }
            (two, one) = if run == 1 { (one, v[n] as u32) } else { (v[n + run - 2] as u32, v[n + run - 1] as u32) };
            n += run;
        }
        let coded = x.1 <= bits as usize * 256;
        o.push(u32::from(coded == runs), 4);
        if coded {
            o.copy(&x.0, 0, x.1);
        } else {
            v.iter().for_each(|v| o.push(*v as u32, bits));
        }
        coded
    }
    /// What alpha shows at a place: a matte with a soft edge, a ramp, letters, noise.
    fn matte(x: usize, y: usize, max: u32) -> u32 {
        let noise = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
        match (x / 24 + y / 20) % 6 {
            0 => 0,
            1 => max,
            2 => (x as u32 * 7 + y as u32 * 3) % (max + 1),
            3 => (noise >> 9) & max,
            4 => {
                if (x / 3 + y / 5) % 2 == 0 {
                    max
                } else {
                    0
                }
            }
            _ => ((x as f32 - 70.0).hypot(y as f32 - 40.0) * max as f32 / 60.0).min(max as f32) as u32,
        }
    }
    struct Out {
        y: Vec<u8>,
        c: Vec<u8>,
        a: Vec<u8>,
    }
    fn read(d: &[u8], threads: usize) -> (Info, Out, Report) {
        let i = crate::info(d).unwrap();
        let (w, h) = (i.width as usize, i.height as usize);
        let b = if i.bits == 8 { 1 } else { 2 };
        let mut o = Out { y: vec![0; w * h * b], c: vec![0; w * h * 2 * b], a: vec![7; (w * 2 + 6) * h] };
        let r = decode_with_alpha(
            d,
            &mut Planes { luma: &mut o.y, luma_stride: w * b, chroma: &mut o.c, chroma_stride: w * 2 * b },
            &mut Alpha { data: &mut o.a, stride: w * 2 + 6 },
            threads,
        )
        .unwrap();
        assert!(o.a.chunks(w * 2 + 6).all(|l| l[w * 2..] == [7; 6]), "what lies beside the picture is not touched");
        o.a = o.a.chunks(w * 2 + 6).flat_map(|l| l[..w * 2].to_vec()).collect();
        (i, o, r)
    }
    fn sample(o: &Out, w: usize, x: usize, y: usize) -> u16 {
        u16::from_le_bytes([o.a[(y * w + x) * 2], o.a[(y * w + x) * 2 + 1]])
    }
    /// Without loss, every sample, of 10 and of 12 bits, however the standard's two readings are meant; with a width and a height that fill no macroblock.
    #[test]
    fn without_loss() {
        let (w, h) = (150u32, 90u32);
        for (bits, way) in [10u8, 12].into_iter().flat_map(|b| WAYS.map(|w| (b, w))) {
            let max = (1u32 << bits) - 1;
            let (coded, plain) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            let d = frame(1270, bits, (w, h), true, bits == 12, &|o, row| {
                for x in 0..10 {
                    let v: [u16; 256] = std::array::from_fn(|k| {
                        let (l, c) = (k / 16, if k / 16 % 2 == 0 { k % 16 } else { 15 - k % 16 });
                        matte(x * 16 + c, row * 16 + l, max) as u16
                    });
                    let n = if code(o, &v, bits as u32, way) { &coded } else { &plain };
                    n.set(n.get() + 1);
                }
            });
            assert!(coded.get() > 10 && plain.get() > 3, "both kinds: {coded:?} {plain:?}");
            for threads in [1, 4] {
                let (i, o, r) = read(&d, threads);
                assert!(r.rows.is_empty() && i.alpha && has_alpha(&d) && i.premultiplied == (bits == 12), "{bits} bits, {way:?}: {r:?}");
                for (x, y) in (0..h as usize).flat_map(|y| (0..w as usize).map(move |x| (x, y))) {
                    assert_eq!(sample(&o, w as usize, x, y), full(matte(x, y, max), bits as u32), "{bits} bits, {way:?}, {x}, {y}");
                }
                assert!(o.y.as_chunks::<2>().0.iter().all(|v| u16::from_le_bytes(*v) == 0x8000), "the picture is what it is");
            }
            // who does not ask for it has the picture, whole
            let (mut y, mut c) = (vec![0; 150 * 90 * 2], vec![0; 150 * 90 * 4]);
            let r = decode(&d, &mut Planes { luma: &mut y, luma_stride: 300, chroma: &mut c, chroma_stride: 600 }, 2).unwrap();
            assert!(r.rows.is_empty() && y.as_chunks::<2>().0.iter().all(|v| u16::from_le_bytes(*v) == 0x8000));
        }
        assert_eq!((full(0, 10), full(1023, 10), full(4095, 12), full(255, 8)), (0, 65535, 65535, 65535));
    }
    fn ffmpeg(pix: &str, args: &[&str], source: &str) -> Option<Vec<u8>> {
        let mut c = Command::new("ffmpeg");
        c.args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "2",
            "-f",
            "lavfi",
            "-i",
            source,
            "-frames:v",
            "1",
            "-pix_fmt",
            pix,
            "-c:v",
            "dnxhd",
            "-threads",
            "2",
        ])
        .args(args)
        .args(["-f", "dnxhd", "-"]);
        match c.output() {
            Ok(o) if o.status.success() => Some(o.stdout),
            Ok(o) => panic!("{}", String::from_utf8_lossy(&o.stderr)),
            Err(_) => {
                println!("skipped: no ffmpeg");
                None
            }
        }
    }
    /// The blocks of luma of a picture by another encoder, once more as alpha behind its rows.
    fn luma_as_alpha<D: Depth>(d: &[u8], of_luma: [usize; 4]) -> Vec<u8> {
        let h = Header::parse(d).unwrap();
        let p = Params::new(&h);
        let mut dec = Decoder::new(&p);
        let mut o = d[..h.data_offset].to_vec();
        o[7] |= 1;
        for row in 0..h.rows {
            let at = u32::from_be_bytes(*d[ROW_TABLE + row * 4..].first_chunk().unwrap()) as usize;
            let data = &d[h.data_offset + at..];
            let mut r = Bits::new(data);
            let mut dc = [1 << (D::BITS + 2); 3];
            let mut heads = vec![];
            for _ in 0..p.mbs {
                r.refill();
                let from = r.consumed_bits();
                let q = r.take(11);
                r.skip(1);
                dec.set_qscale(q);
                let mut own = vec![(from, from + 12)];
                for n in 0..if h.is_444 { 12 } else { 8 } {
                    let a = r.consumed_bits();
                    let c = if h.is_444 {
                        n / 2 % 3
                    } else if n & 2 != 0 {
                        1 + (n & 1)
                    } else {
                        0
                    };
                    assert!(dec.block::<D>(&mut r, n, c, &mut dc[c]));
                    if of_luma.contains(&n) {
                        own.push((a, r.consumed_bits()));
                    }
                }
                heads.push(own);
            }
            let mut w = W::default();
            w.copy(data, 0, r.consumed_bits());
            heads.iter().flatten().for_each(|(a, b)| w.copy(data, *a, *b));
            w.pad();
            let here = (o.len() - h.data_offset) as u32;
            o[ROW_TABLE + row * 4..][..4].copy_from_slice(&here.to_be_bytes());
            o.extend(w.0);
        }
        o.extend([0x60, 0x0d, 0xc0, 0xde]);
        o
    }
    /// Alpha with the DCT: coded as luma is, it is what luma is, of every compression id that has it and of a thin picture, with one thread and several.
    #[test]
    fn with_the_transform() {
        const SOURCE: &str = "testsrc2=s=416x250:r=25:d=0.04,noise=alls=12:allf=t";
        for (pix, profile, luma) in [
            ("yuv444p10le", "dnxhr_444", [0, 1, 6, 7]),
            ("gbrp10le", "dnxhr_444", [0, 1, 6, 7]),
            ("yuv422p10le", "dnxhr_hqx", [0, 1, 4, 5]),
            ("yuv422p", "dnxhr_hq", [0, 1, 4, 5]),
            ("yuv422p", "dnxhr_sq", [0, 1, 4, 5]),
        ] {
            let Some(d) = ffmpeg(pix, &["-profile:v", profile], SOURCE) else { return };
            let a = if pix == "yuv422p" { luma_as_alpha::<D8>(&d, luma) } else { luma_as_alpha::<D10>(&d, luma) };
            let (_, was, _) = read(&d, 2);
            assert!(was.a.iter().all(|v| *v == 0xff), "{profile}: without alpha it is opaque");
            for threads in [1, 3] {
                let (i, o, r) = read(&a, threads);
                assert!(r.rows.is_empty() && i.alpha && !i.premultiplied, "{profile}: {r:?}");
                assert!(o.y == was.y && o.c == was.c, "{profile}: the picture is what it was");
                let (w, n) = (i.width as usize, if i.bits == 8 { 1 } else { 2 });
                for k in 0..w * i.height as usize {
                    let v = if n == 1 { o.y[k] as u32 } else { u16::from_le_bytes([o.y[k * 2], o.y[k * 2 + 1]]) as u32 >> (16 - i.bits) };
                    assert_eq!(sample(&o, w, k % w, k / w), full(v, i.bits as u32), "{profile}, {}, {}", k % w, k / w);
                }
            }
        }
    }
    /// Alpha as a second picture behind the first one; one whose size is not what the end says is none.
    #[test]
    fn behind_the_picture() {
        let make = |pix: &str, s: &str| ffmpeg(pix, &["-b:v", "185M"], &format!("{s}=s=1920x1080:r=25:d=0.04"));
        for pix in ["yuv422p", "yuv422p10le"] {
            let (Some(a), Some(b)) = (make(pix, "testsrc2"), make(pix, "smptehdbars")) else { return };
            assert_eq!(a.len(), b.len());
            let both = [&a[..], &b, &(a.len() as u32).to_be_bytes()].concat();
            assert!(has_alpha(&both) && !has_alpha(&a) && !crate::info(&both).unwrap().alpha);
            let ((i, o, r), (_, first, _), (_, other, _)) = (read(&both, 4), read(&a, 4), read(&b, 4));
            assert!(r.rows.is_empty() && o.y == first.y && o.c == first.c && first.a.iter().all(|v| *v == 0xff));
            let n = if i.bits == 8 { 1 } else { 2 };
            for k in (0..1920 * 1080).step_by(7) {
                let v = if n == 1 { other.y[k] as u32 } else { u16::from_le_bytes([other.y[k * 2], other.y[k * 2 + 1]]) as u32 >> 6 };
                assert_eq!(sample(&o, 1920, k % 1920, k / 1920), full(v, i.bits as u32), "{pix}");
            }
            for wrong in [a.len() as u32 + 4, 0, u32::MAX, a.len() as u32 / 2] {
                assert!(!has_alpha(&[&a[..], &b, &wrong.to_be_bytes()].concat()));
            }
            assert!(!has_alpha(&[&a[..], &a[..a.len() - 4], &[0; 4], &(a.len() as u32).to_be_bytes()].concat()[..a.len()]));
        }
    }
    /// A row in which something is left over, or that ends too early, is said, and the others are what they are; with the transform and without loss.
    #[test]
    fn rows_that_do_not_end_as_they_should() {
        for (lossless, left) in [(true, 70u32), (true, 3), (false, 70), (false, 40)] {
            let ((a, an), (b, bn)) = (dc_code(10, 0), end_code(0));
            let d = frame(1270, 10, (64, 64), lossless, false, &|o, row| {
                for x in 0..4 {
                    if lossless {
                        code(o, &std::array::from_fn(|k| matte(x * 16 + k % 16, k / 16, 1023) as u16), 10, WAYS[0]);
                        continue;
                    }
                    o.push(32, 12);
                    for _ in 0..4 {
                        o.push(a, an);
                        o.push(b, bn);
                    }
                }
                // (more than a word of ones, or a few of them where there should be nothing)
                for _ in 0..if row == 1 { left } else { 0 } {
                    o.push(1, 1);
                }
            });
            let (_, o, r) = read(&d, 2);
            assert_eq!(r.rows, [crate::BadRow { row: 1, unit: 0, concealed: false }], "{lossless} {left}");
            if !lossless {
                assert!(o.a.as_chunks::<2>().0.iter().all(|v| u16::from_le_bytes(*v) == full(512, 10)));
            }
        }
    }
    /// Wrong bits, rows that are cut: never a panic, and what is not whole is in the report; what cannot be read covers.
    #[test]
    fn hostile() {
        let max = 1023;
        let d = frame(1270, 10, (128, 64), true, false, &|o, row| {
            for x in 0..8 {
                let v: [u16; 256] = std::array::from_fn(|k| matte(x * 16 + k % 16, row * 16 + k / 16, max) as u16);
                code(o, &v, 10, WAYS[0]);
            }
        });
        let mut seed = 99u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % n
        };
        let mut said = 0;
        for k in 0..1500 {
            let mut x = d.clone();
            for _ in 0..1 + k % 4 {
                let at = 0x280 + next(x.len() - 0x284);
                x[at] ^= 1 << next(8);
            }
            if k % 5 == 0 {
                x.truncate(0x290 + next(x.len() - 0x290));
            }
            let (mut y, mut c, mut a) = (vec![0; 128 * 64 * 2], vec![0; 128 * 64 * 4], vec![0; 128 * 64 * 2]);
            let r = decode_with_alpha(
                &x,
                &mut Planes { luma: &mut y, luma_stride: 256, chroma: &mut c, chroma_stride: 512 },
                &mut Alpha { data: &mut a, stride: 256 },
                1 + k % 3,
            );
            said += usize::from(r.is_ok_and(|r| !r.rows.is_empty()));
        }
        assert!(said > 700, "{said}");
        // too small a plane is an error
        let (mut y, mut c, mut a) = (vec![0; 128 * 64 * 2], vec![0; 128 * 64 * 4], vec![0; 100]);
        let r = decode_with_alpha(
            &d,
            &mut Planes { luma: &mut y, luma_stride: 256, chroma: &mut c, chroma_stride: 512 },
            &mut Alpha { data: &mut a, stride: 256 },
            1,
        );
        assert!(matches!(r, Err(Error::Planes(_))));
        let r = decode_with_alpha(
            &d,
            &mut Planes { luma: &mut y, luma_stride: 256, chroma: &mut c, chroma_stride: 512 },
            &mut Alpha { data: &mut a, stride: usize::MAX },
            1,
        );
        assert!(matches!(r, Err(Error::Planes(_))));
    }
}
