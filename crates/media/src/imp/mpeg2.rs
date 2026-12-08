//! Field pictures of MPEG-2, as the system's decoder draws them. Of the lower fields it leaves the prediction out where a macroblock has two of them ("dual prime", the mean of both
//! fields before it: Rec. ITU-T H.262, 7.6.3.6): what is left stands on black, and everything that is made of that picture shows it too. (Found by looking: every such macroblock
//! of a recording is so, none of any other kind, and none of upper fields.) Such a macroblock is written as one that has the first of the two, from the field of its own parity,
//! whose vector it carries as it is. That is no longer exact: half of what differs between the two fields is missing there until the next whole picture, which is said of the
//! recording (`told`). Nothing is decoded for it: a slice is read through, code by code, to know where each macroblock begins. Safe code; what cannot be read stays as it is.
use super::nal::start_code;
use crate::*;
use std::borrow::Cow;

struct Bits<'a> {
    d: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    /// The next `n` of them (at most 24), zero behind the end.
    fn see(&self, n: usize) -> u32 {
        let b = |k: usize| self.d.get(self.at / 8 + k).copied().unwrap_or(0) as u32;
        let v = b(0) << 24 | b(1) << 16 | b(2) << 8 | b(3);
        if n == 0 { 0 } else { v << (self.at % 8) >> (32 - n) }
    }
    fn skip(&mut self, n: usize) -> Option<()> {
        self.at += n;
        (self.at <= self.d.len() * 8).then_some(())
    }
    fn take(&mut self, n: usize) -> Option<u32> {
        let v = self.see(n);
        self.skip(n)?;
        Some(v)
    }
    /// One of a table of codes: (code, bits) at the place that it means.
    fn code(&mut self, table: &[(u8, u8)]) -> Option<usize> {
        let k = table.iter().position(|(c, n)| self.see(*n as usize) == *c as u32)?;
        self.skip(table[k].1 as usize)?;
        Some(k)
    }
    /// Nothing but what fills it up to a whole byte, or to more of them.
    fn over(&self) -> bool {
        let (i, k) = (self.at / 8, self.at % 8);
        self.d.get(i).is_none_or(|b| b & (0xff >> k) == 0) && self.d.iter().skip(i + 1).all(|b| *b == 0)
    }
}
#[derive(Default)]
struct Out {
    d: Vec<u8>,
    at: usize,
}
impl Out {
    fn put(&mut self, n: usize, v: u32) {
        for k in (0..n).rev() {
            if self.at % 8 == 0 {
                self.d.push(0)
            }
            if let Some(b) = self.d.last_mut() {
                *b |= ((v >> k & 1) as u8) << (7 - self.at % 8)
            }
            self.at += 1
        }
    }
    fn copy(&mut self, from: &Bits, to: usize) {
        let mut r = Bits { d: from.d, at: from.at };
        while r.at < to {
            let n = (to - r.at).min(8);
            self.put(n, r.see(n));
            r.at += n
        }
    }
}
/// What a picture says of its slices (picture_coding_extension: 6.2.3.1).
struct Picture {
    /// f_code of the vectors forward, across and down: a component that is not zero has its sign and f_code - 1 bits behind its code.
    f: [u32; 2],
    concealment: bool,
    intra_vlc: bool,
    /// Blocks of chroma in a macroblock.
    chroma: usize,
}
/// Table B.3, macroblock_type of P-pictures: the code, its bits; quant, vector, pattern, intra.
const TYPES: [(u8, u8); 7] = [(1, 1), (1, 2), (1, 3), (3, 5), (2, 5), (1, 5), (1, 6)];
const KINDS: [[bool; 4]; 7] = [
    [false, true, true, false],
    [false, false, true, false],
    [false, true, false, false],
    [false, false, false, true],
    [true, true, true, false],
    [true, false, true, false],
    [true, false, false, true],
];
/// Table B.10, motion_code without its sign, from 0.
const MOTION: [(u8, u8); 17] =
    [(1, 1), (1, 2), (1, 3), (1, 4), (3, 6), (5, 7), (4, 7), (3, 7), (11, 9), (10, 9), (9, 9), (17, 10), (16, 10), (15, 10), (14, 10), (13, 10), (12, 10)];
/// Tables B.12 and B.13, dct_dc_size, from 0.
const LUMA: [(u8, u8); 9] = [(4, 3), (0, 2), (1, 2), (5, 3), (6, 3), (14, 4), (30, 5), (62, 6), (126, 7)];
const CHROMA: [(u8, u8); 9] = [(0, 2), (1, 2), (2, 2), (6, 3), (14, 4), (30, 5), (62, 6), (126, 7), (254, 8)];
/// Table B.9, coded_block_pattern: of codes of so many bits, from the greatest one down, what each means.
const PATTERNS: [(usize, u32, &[u8]); 8] = [
    (3, 7, &[60]),
    (4, 13, &[4, 8, 16, 32]),
    (5, 19, &[12, 48, 20, 40, 28, 44, 52, 56, 1, 61, 2, 62]),
    (6, 15, &[24, 36, 3, 63]),
    (7, 23, &[5, 9, 17, 33, 6, 10, 18, 34]),
    (8, 31, &[7, 11, 19, 35, 13, 49, 21, 41, 14, 50, 22, 42, 15, 51, 23, 43, 25, 37, 26, 38, 29, 45, 53, 57, 30, 46, 54, 58]),
    (9, 7, &[31, 47, 55, 59, 27, 39, 0]),
    (0, 0, &[]),
];
/// macroblock_address_increment (Table B.1): how long its codes are.
fn next(r: &mut Bits) -> Option<()> {
    // (macroblock_escape)
    while r.see(11) == 8 {
        r.skip(11)?
    }
    let n = match r.see(11).leading_zeros() - 21 {
        0 => 1,
        1 => 3,
        2 => 4,
        3 => 5,
        4 => if r.see(6) == 3 { 7 } else { 8 },
        // (0000011x; 00000101xx, 0000010011 and 0000010010; 0000010000x and 0000010001x)
        5 => if r.see(7) == 3 { 8 } else if r.see(9) >= 9 { 10 } else { 11 },
        6 => 11,
        _ => return None,
    };
    r.skip(n)
}
/// The coefficients of a block, up to its end: how long their codes are (Tables B.14 and B.15, which differ in the short ones).
fn coefficients(r: &mut Bits, one: bool, mut first: bool) -> Option<()> {
    loop {
        let n = match (r.see(16).leading_zeros() - 16, one) {
            // (the first of a block that is no picture by itself cannot be its end: 1s)
            (0, false) if first => 2,
            (0, false) => if r.see(2) == 2 { return r.skip(2) } else { 3 },
            (1, false) => if r.see(3) == 3 { 4 } else { 5 },
            (0, true) => match r.see(8) {
                0..0xc0 => 3,
                0xc0..0xe0 => 4,
                0xe0..0xf0 => 6,
                0xf0..0xfa => 8,
                _ => 9,
            },
            (1, true) => match r.see(4) {
                6 => return r.skip(4),
                7 => 5,
                _ => 4,
            },
            (2, _) => if r.see(5) == 4 { 9 } else { 6 },
            (3, _) => 7,
            (4, _) => 8,
            // (escape: six bits of run and twelve of level)
            (5, _) => 24,
            (6, false) => 11,
            (6, true) => if r.see(9) == 6 { 11 } else { 10 },
            (k @ 7..=11, _) => 6 + k as usize,
            _ => return None,
        };
        r.skip(n)?;
        first = false
    }
}
/// A slice of a P-picture that is a lower field, from behind its start code. None: nothing is to be changed in it, or it cannot be read.
fn slice(d: &[u8], p: &Picture) -> Option<Vec<u8>> {
    let mut r = Bits { d, at: 0 };
    let mut o = Out::default();
    let mut done = Bits { d, at: 0 };
    r.skip(5)?;
    if r.see(1) == 1 {
        r.skip(9)?;
        while r.see(1) == 1 {
            r.skip(9)?
        }
    }
    r.skip(1)?;
    while !r.over() {
        next(&mut r)?;
        let [quant, vector, pattern, intra] = KINDS[r.code(&TYPES)?];
        // (how: Table 6-18. Field, 16×8, dual prime)
        let motion = if vector { r.take(2)? } else { 1 };
        let dual = motion == 3;
        if dual {
            o.copy(&done, r.at - 2);
            o.put(2, 1);
            done.at = r.at
        }
        if quant {
            r.skip(5)?
        }
        if vector || intra && p.concealment {
            if motion == 0 {
                return None;
            }
            if dual {
                // (of the lower field)
                o.copy(&done, r.at);
                o.put(1, 1);
                done.at = r.at
            }
            for _ in 0..if motion == 2 { 2 } else { 1 } {
                if !dual {
                    r.skip(1)?
                }
                for f in p.f {
                    if r.code(&MOTION)? > 0 {
                        r.skip(f as usize)?
                    }
                    // (how far the second one is from where the first one points: Table B.11)
                    if dual {
                        o.copy(&done, r.at);
                        r.skip(if r.see(1) == 0 { 1 } else { 2 })?;
                        done.at = r.at
                    }
                }
            }
            if intra {
                r.skip(1)?
            }
        }
        if intra {
            for b in 0..4 + p.chroma {
                let size = r.code(if b < 4 { &LUMA } else { &CHROMA }).or_else(|| larger(&mut r, b < 4))?;
                r.skip(size)?;
                coefficients(&mut r, p.intra_vlc, false)?
            }
        } else if pattern {
            let (n, at, l) = PATTERNS.iter().find(|(n, at, l)| *n > 0 && (at + 1 - l.len() as u32..=*at).contains(&r.see(*n)))?;
            let cbp = l[(at - r.see(*n)) as usize];
            r.skip(*n)?;
            let more = r.take(p.chroma - 2)?;
            for _ in 0..cbp.count_ones() + more.count_ones() {
                coefficients(&mut r, false, true)?
            }
        }
    }
    if done.at == 0 {
        return None;
    }
    o.copy(&done, d.len() * 8);
    Some(o.d)
}
/// The sizes 9 to 11 of Tables B.12 and B.13, whose codes are longer than a byte or nearly so.
fn larger(r: &mut Bits, luma: bool) -> Option<usize> {
    let ones = (!(r.see(12) << 20)).leading_zeros() as usize;
    let top = if luma { 9 } else { 10 };
    let (size, n) = match ones {
        k if k >= top => (11, top),
        k if k + 1 == top => (10, top),
        k if k + 2 == top => (9, top - 1),
        _ => return None,
    };
    r.skip(n)?;
    Some(size)
}
/// The pictures of a sample, if they are fields, with what each begins with (picture_coding_extension). Of whole pictures the first lines are looked at and no more.
fn structure(h: &[u8]) -> Option<u8> {
    (h.len() > 4 && h[0] >> 4 == 8).then(|| h[2] & 3)
}
/// A sample is of fields.
fn of_fields(d: &[u8]) -> bool {
    let mut at = 0;
    while let Some(i) = start_code(d, at) {
        at = i + 3;
        if d.get(i + 3) == Some(&0xb5) && let Some(s) = structure(&d[i + 4..]) {
            return s == 1 || s == 2;
        }
    }
    false
}
/// A sample as the decoder gets it. `chroma`: 420, 422, 444.
pub fn fields(d: &[u8], chroma: u16) -> Cow<'_, [u8]> {
    let mut out: Option<Vec<u8>> = None;
    let (mut p, mut predicted) = (None, false);
    let (mut from, mut at) = (0, 0);
    while let Some(i) = start_code(d, at) {
        at = i + 3;
        let Some(code) = d.get(i + 3) else { break };
        let h = &d[i + 4..];
        match code {
            0 => (p, predicted) = (None, h.get(1).is_some_and(|b| b >> 3 & 7 == 2)),
            0xb5 => match structure(h) {
                Some(3) => return Cow::Borrowed(d),
                Some(2) if predicted => {
                    let f = [h[0] & 15, h[1] >> 4].map(u32::from);
                    let ok = f.iter().all(|f| (1..10).contains(f));
                    p = ok.then(|| Picture { f, concealment: h[3] & 0x20 != 0, intra_vlc: h[3] & 8 != 0, chroma: match chroma { 422 => 4, 444 => 8, _ => 2 } })
                }
                _ => {}
            },
            1..=0xaf => {
                let Some(p) = &p else { continue };
                let end = start_code(d, i + 4).unwrap_or(d.len());
                if let Some(s) = slice(&d[i + 4..end], p) {
                    let o = out.get_or_insert_with(|| Vec::with_capacity(d.len() + 64));
                    o.extend_from_slice(&d[from..i + 4]);
                    o.extend_from_slice(&s);
                    from = end
                }
                at = end
            }
            _ => {}
        }
    }
    match out {
        Some(mut o) => {
            o.extend_from_slice(&d[from..]);
            Cow::Owned(o)
        }
        None => Cow::Borrowed(d),
    }
}
/// How many pictures of a recording are looked at: two groups of them, as broadcasters make them.
const LOOK: usize = 40;
/// There may be fields in a file: its beginning has a picture that says so. (Few have some; the others are not opened once more for it.)
fn may_have_fields(path: &Path) -> bool {
    let d = bounded::head(path, 4 << 20).unwrap_or_default();
    let mut at = 0;
    while let Some(i) = start_code(&d, at) {
        at = i + 3;
        if d.get(at) == Some(&0xb5) && matches!(structure(&d[at + 1..]), Some(1 | 2)) {
            return true;
        }
    }
    false
}
/// Says of a recording that its pictures are not exactly what was recorded.
pub fn told(path: &Path, m: &mut MediaInfo) {
    let Some(chroma) = m.video.iter().find(|v| v.codec == "mpeg2" && v.interlaced).map(|v| v.chroma).filter(|_| may_have_fields(path)) else { return };
    let Ok(o) = super::source::open(path) else { return };
    let Some(t) = o.c.tracks.iter().find(|t| t.video.is_some()) else { return };
    let mut l = t.samples.iter().take(LOOK).filter_map(|s| o.c.read_sample(t, s).ok()).peekable();
    if l.peek().is_some_and(|d| of_fields(d)) && l.any(|d| matches!(fields(&d, chroma), Cow::Owned(_))) {
        m.meta.insert(NOT_EXACT.into(), "dual prime".into());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Whatever lies in a slice: nothing but a part of it is changed, and nothing fails.
    #[test]
    fn what_means_no_good() {
        let mut seed = 5u64;
        let mut byte = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 40) as u8
        };
        let mut changed = 0;
        for n in 0..20_000 {
            // (a predicted lower field)
            let mut d = vec![0, 0, 1, 0, 0, 0x10, 0xff, 0xff, 0, 0, 0, 1, 0xb5, 0x82, 0x1f, 0xf2, byte() & 0x28, 0, 0, 0, 1, 1];
            let head = d.len();
            // (mostly what a square that is made of two fields begins with)
            d.extend([0x42, if n % 3 == 0 { byte() } else { 0b0100_1111 }]);
            d.extend((0..n % 60).map(|_| byte()));
            match fields(&d, [420, 422, 444][n % 3]) {
                Cow::Owned(o) => {
                    changed += 1;
                    assert_eq!(o[..head], d[..head]);
                    assert!(o.len() <= d.len() + 8)
                }
                Cow::Borrowed(o) => assert_eq!(o, d),
            }
            for k in 0..d.len() {
                let _ = fields(&d[..k], 420);
            }
        }
        assert!(changed > 20, "{changed}");
        // whole pictures, and what is no picture
        assert!(matches!(fields(&[0, 0, 1, 0, 0, 0x10, 0, 0, 1, 0xb5, 0x82, 0x1f, 0xf3, 0, 0, 0, 0, 1, 1, 9, 9, 9], 420), Cow::Borrowed(_)));
        assert!(matches!(fields(&[], 420), Cow::Borrowed(_)));
    }
}
