//! Bounds-checked cursors. Reading past the end yields zeros and clears `ok`, so parsers stay short and can never panic.

pub fn be16(b: &[u8], o: usize) -> u16 { b.get(o..).and_then(|s| s.first_chunk::<2>()).map_or(0, |a| u16::from_be_bytes(*a)) }
pub fn be32(b: &[u8], o: usize) -> u32 { b.get(o..).and_then(|s| s.first_chunk::<4>()).map_or(0, |a| u32::from_be_bytes(*a)) }
pub fn be64(b: &[u8], o: usize) -> u64 { b.get(o..).and_then(|s| s.first_chunk::<8>()).map_or(0, |a| u64::from_be_bytes(*a)) }
pub fn le16(b: &[u8], o: usize) -> u16 { b.get(o..).and_then(|s| s.first_chunk::<2>()).map_or(0, |a| u16::from_le_bytes(*a)) }
pub fn le32(b: &[u8], o: usize) -> u32 { b.get(o..).and_then(|s| s.first_chunk::<4>()).map_or(0, |a| u32::from_le_bytes(*a)) }
pub fn le64(b: &[u8], o: usize) -> u64 { b.get(o..).and_then(|s| s.first_chunk::<8>()).map_or(0, |a| u64::from_le_bytes(*a)) }
pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> { if needle.is_empty() { None } else { hay.windows(needle.len()).position(|w| w == needle) } }
/// Printable FourCC; non-printable bytes become '?'.
pub fn fcc(t: &[u8; 4]) -> String { t.iter().map(|&c| if (32..127).contains(&c) { c as char } else { '?' }).collect() }
/// Text up to the first NUL, trimmed; UTF-8 or else Latin-1.
pub fn text(b: &[u8]) -> String {
    let b = &b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())];
    match std::str::from_utf8(b) {
        Ok(s) => s.trim().to_string(),
        Err(_) => b.iter().map(|c| *c as char).collect::<String>().trim().to_string(),
    }
}
pub fn utf16be(b: &[u8]) -> String { String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()).trim_matches(['\0', ' ']).to_string() }
pub fn utf16le(b: &[u8]) -> String { String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()).trim_matches(['\0', ' ']).to_string() }

#[derive(Clone, Debug)]
pub struct Cur<'a> {
    pub b: &'a [u8],
    pub p: usize,
    pub ok: bool,
}
impl<'a> Cur<'a> {
    pub fn new(b: &'a [u8]) -> Self { Cur { b, p: 0, ok: true } }
    pub fn left(&self) -> usize { self.b.len().saturating_sub(self.p) }
    pub fn take(&mut self, n: usize) -> &'a [u8] {
        match self.p.checked_add(n).and_then(|e| self.b.get(self.p..e)) {
            Some(s) => {
                self.p += n;
                s
            }
            None => {
                self.ok = false;
                self.p = self.b.len();
                &[]
            }
        }
    }
    /// Everything that is left.
    pub fn rest(&mut self) -> &'a [u8] { self.take(self.left()) }
    pub fn skip(&mut self, n: usize) { self.take(n); }
    fn arr<const N: usize>(&mut self) -> [u8; N] { self.take(N).first_chunk::<N>().copied().unwrap_or([0; N]) }
    pub fn tag(&mut self) -> [u8; 4] { self.arr() }
    pub fn u8(&mut self) -> u8 { self.arr::<1>()[0] }
    pub fn u16(&mut self) -> u16 { u16::from_be_bytes(self.arr()) }
    pub fn u32(&mut self) -> u32 { u32::from_be_bytes(self.arr()) }
    pub fn u64(&mut self) -> u64 { u64::from_be_bytes(self.arr()) }
    pub fn i16(&mut self) -> i16 { i16::from_be_bytes(self.arr()) }
    pub fn i32(&mut self) -> i32 { i32::from_be_bytes(self.arr()) }
    pub fn i64(&mut self) -> i64 { i64::from_be_bytes(self.arr()) }
    pub fn f64(&mut self) -> f64 { f64::from_be_bytes(self.arr()) }
    pub fn lu32(&mut self) -> u32 { u32::from_le_bytes(self.arr()) }
}

/// MSB-first bit reader with Exp-Golomb codes.
#[derive(Clone, Debug)]
pub struct Bits<'a> {
    b: &'a [u8],
    pos: usize,
    pub ok: bool,
}
impl<'a> Bits<'a> {
    pub fn new(b: &'a [u8]) -> Self { Bits { b, pos: 0, ok: true } }
    pub fn left(&self) -> usize { (self.b.len() * 8).saturating_sub(self.pos) }
    pub fn u1(&mut self) -> bool { self.u(1) != 0 }
    pub fn u(&mut self, n: u32) -> u32 {
        let mut v = 0u32;
        for _ in 0..n.min(32) {
            let bit = match self.b.get(self.pos >> 3) {
                Some(x) => (x >> (7 - (self.pos & 7))) & 1,
                None => {
                    self.ok = false;
                    0
                }
            };
            self.pos += 1;
            v = v << 1 | bit as u32;
        }
        v
    }
    pub fn skip(&mut self, n: usize) {
        self.pos = self.pos.saturating_add(n);
        if self.pos > self.b.len() * 8 {
            self.ok = false;
        }
    }
    pub fn ue(&mut self) -> u32 {
        let mut z = 0;
        while self.ok && !self.u1() {
            z += 1;
            if z > 31 {
                self.ok = false;
            }
        }
        if !self.ok { 0 } else { ((1u64 << z) - 1 + self.u(z) as u64) as u32 }
    }
    pub fn se(&mut self) -> i32 {
        let v = self.ue() as i64;
        (if v & 1 == 1 { (v + 1) / 2 } else { -(v / 2) }) as i32
    }
}
/// Strips 00 00 03 emulation prevention.
pub fn rbsp(nal: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(nal.len());
    let mut z = 0;
    for &c in nal {
        if z >= 2 && c == 3 {
            z = 0;
            continue;
        }
        z = if c == 0 { z + 1 } else { 0 };
        o.push(c);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursors() {
        let mut c = Cur::new(&[1, 2, 3, 4, 5]);
        assert_eq!((c.u16(), c.u16(), c.ok, c.u32(), c.ok), (0x102, 0x304, true, 0, false));
        let mut b = Bits::new(&[0b1010_0110, 0b0100_0000]);
        assert_eq!((b.ue(), b.ue(), b.ue(), b.ue()), (0, 1, 2, 3));
        assert_eq!(rbsp(&[0, 0, 3, 1, 0, 0, 3, 0, 0, 3]), [0, 0, 1, 0, 0, 0, 0]);
        let mut b = Bits::new(&[0; 3]);
        assert_eq!((b.ue(), b.ok), (0, false));
        assert_eq!((be32(&[1, 2], 0), be16(&[1, 2], 0), be16(&[1, 2], usize::MAX), find(b"abcd", b"cd")), (0, 258, 0, Some(2)));
    }
}
