//! Bits, and the arithmetic decoder (CABAC).
use crate::tables::{AFTER_LPS, CONTEXTS, LPS};

/// The bytes of a unit without what keeps start codes out (emulation_prevention_three_byte, 7.3.1).
pub fn unescape(nal: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(nal.len());
    let mut from = 0;
    let mut i = 2;
    while i < nal.len() {
        // (a byte above 3 cannot be the third of one)
        if nal[i] > 3 {
            i += 3;
        } else if nal[i] == 3 && nal[i - 1] == 0 && nal[i - 2] == 0 {
            o.extend_from_slice(&nal[from..i]);
            from = i + 1;
            i += 3;
        } else {
            i += 1;
        }
    }
    o.extend_from_slice(&nal[from.min(nal.len())..]);
    o
}
/// Most significant bit first. Past the end it supplies zeros and goes on counting (`over`).
pub struct Bits<'a> {
    d: &'a [u8],
    pub pos: usize,
    end: usize,
}
impl<'a> Bits<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        Bits { d, pos: 0, end: d.len() * 8 }
    }
    /// Only up to the bit that closes the unit.
    pub fn closed(d: &'a [u8]) -> Self {
        let n = d.iter().rposition(|b| *b != 0).map_or(0, |i| i * 8 + 7 - d[i].trailing_zeros() as usize);
        Bits { d, pos: 0, end: n }
    }
    pub fn data(&self) -> &'a [u8] {
        self.d
    }
    pub fn over(&self) -> bool {
        self.pos > self.end
    }
    pub fn more(&self) -> bool {
        self.pos < self.end
    }
    /// The bit that closes a unit, and the zeros to the next byte, are next (rbsp_trailing_bits, 7.3.2.11).
    pub fn stops(&self) -> bool {
        let left = 8 - self.pos as u32 % 8;
        !self.over() && self.peek32() >> (32 - left) == 1 << (left - 1)
    }
    #[inline(always)]
    pub fn peek32(&self) -> u32 {
        let at = self.pos >> 3;
        let w = match self.d.get(at..at + 8).and_then(|w| w.first_chunk::<8>()) {
            Some(w) => u64::from_be_bytes(*w),
            None => (0..8).fold(0u64, |v, i| v << 8 | self.d.get(at + i).copied().unwrap_or(0) as u64),
        };
        (w << (self.pos & 7) >> 32) as u32
    }
    #[inline(always)]
    pub fn peek16(&self) -> u32 {
        self.peek32() >> 16
    }
    /// At most 32 bits.
    #[inline(always)]
    pub fn u(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let v = self.peek32() >> (32 - n);
        self.pos += n as usize;
        v
    }
    #[inline(always)]
    pub fn bit(&mut self) -> bool {
        self.u(1) == 1
    }
    /// The number of zeros before the next one, which is read along (32: too many).
    #[inline(always)]
    pub fn zeros(&mut self) -> u32 {
        let n = self.peek32().leading_zeros();
        self.pos += n as usize + 1;
        n
    }
    /// ue(v), 9.1. (Nothing that is read here needs more than 24 zeros.)
    pub fn ue(&mut self) -> u32 {
        let n = self.zeros();
        if n > 24 {
            self.pos = self.end + 64;
            return 0;
        }
        (1 << n) - 1 + self.u(n)
    }
    /// se(v), 9.1.1.
    pub fn se(&mut self) -> i32 {
        let v = self.ue() as i32;
        if v & 1 == 1 { (v + 1) / 2 } else { -(v / 2) }
    }
    pub fn align(&mut self) {
        self.pos = self.pos.next_multiple_of(8)
    }
}
/// The arithmetic decoder (9.3.1.2, 9.3.3.2). `value` holds the nine bits of codIOffset and `avail` more, `range` is codIRange.
pub struct Cabac<'a> {
    d: &'a [u8],
    at: usize,
    range: u32,
    value: u64,
    avail: u32,
    /// pStateIdx above valMPS, the lowest bit.
    pub state: [u8; CONTEXTS.len()],
}
impl<'a> Cabac<'a> {
    /// `table`: 0 of I slices, 1 to 3 (cabac_init_idc and one) of others (9.3.1.1).
    pub fn new(d: &'a [u8], at: usize, qp: i32, table: usize) -> Self {
        let mut c = Cabac { d, at, range: 510, value: 0, avail: 0, state: [0; CONTEXTS.len()] };
        c.start(at);
        for (s, row) in c.state.iter_mut().zip(CONTEXTS) {
            let (m, n) = row[table & 3];
            // preCtxState (9-5)
            let pre = (((m as i32 * qp.clamp(0, 51)) >> 4) + n as i32).clamp(1, 126);
            *s = if pre <= 63 { (63 - pre) << 1 } else { (pre - 64) << 1 | 1 } as u8;
        }
        c
    }
    fn start(&mut self, at: usize) {
        (self.at, self.range, self.value, self.avail) = (at, 510, 0, 0);
        for _ in 0..4 {
            self.value = self.value << 8 | self.byte();
        }
        self.avail = 32 - 9;
    }
    fn byte(&mut self) -> u64 {
        let b = self.d.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        b as u64
    }
    #[inline(always)]
    fn refill(&mut self) {
        if self.avail < 16 {
            for _ in 0..4 {
                self.value = self.value << 8 | self.byte();
            }
            self.avail += 32;
        }
    }
    /// It has read behind its end (a few bytes are read ahead).
    pub fn over(&self) -> bool {
        self.at * 8 - self.avail as usize > self.d.len() * 8 + 16
    }
    /// DecodeDecision (9.3.3.2.1) and what follows it.
    #[inline(always)]
    pub fn bin(&mut self, ctx: usize) -> bool {
        let s = self.state[ctx];
        let p = (s >> 1) as usize & 63;
        let lps = LPS[p][(self.range >> 6) as usize & 3] as u32;
        self.range -= lps;
        let cut = (self.range as u64) << self.avail;
        let mps = s & 1 == 1;
        if self.value < cut {
            self.state[ctx] = if p < 62 { s + 2 } else { s };
            if self.range < 256 {
                self.range <<= 1;
                self.avail -= 1;
                self.refill();
            }
            mps
        } else {
            self.value -= cut;
            let shift = lps.leading_zeros() - 23;
            self.range = lps << shift;
            self.avail -= shift;
            self.state[ctx] = AFTER_LPS[p] << 1 | if p == 0 { s & 1 ^ 1 } else { s & 1 };
            self.refill();
            !mps
        }
    }
    /// DecodeBypass (9.3.3.2.3).
    #[inline(always)]
    pub fn bypass(&mut self) -> bool {
        self.avail -= 1;
        let cut = (self.range as u64) << self.avail;
        let b = self.value >= cut;
        if b {
            self.value -= cut;
        }
        self.refill();
        b
    }
    /// DecodeTerminate (9.3.3.2.4).
    pub fn ends(&mut self) -> bool {
        self.range -= 2;
        if self.value >= (self.range as u64) << self.avail {
            return true;
        }
        if self.range < 256 {
            self.range <<= 1;
            self.avail -= 1;
            self.refill();
        }
        false
    }
    /// After `ends`: the byte where what is not coded begins; `begin` goes on behind it.
    pub fn plain(&self) -> usize {
        (self.at * 8 - self.avail as usize).div_ceil(8)
    }
    pub fn begin(&mut self, at: usize) {
        self.start(at)
    }
    pub fn data(&self) -> &'a [u8] {
        self.d
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escapes_are_taken_out() {
        assert_eq!(unescape(&[0, 0, 3, 1, 0, 0, 3, 0, 0, 3, 3, 9]), [0, 0, 1, 0, 0, 0, 0, 3, 9]);
        assert_eq!(unescape(&[1, 0, 3, 0, 0, 3]), [1, 0, 3, 0, 0]);
        for short in [&[][..], &[0], &[0, 0], &[0, 0, 3]] {
            assert!(unescape(short).len() <= short.len());
        }
    }
    #[test]
    fn codes_of_whole_numbers() {
        // 1 010 011 00100 00101
        let d = [0b1010_0110, 0b0100_0010, 0b1000_0000];
        let mut b = Bits::new(&d);
        assert_eq!([b.ue(), b.ue(), b.ue(), b.ue(), b.ue()], [0, 1, 2, 3, 4]);
        let mut b = Bits::new(&d);
        assert_eq!([b.se(), b.se(), b.se(), b.se(), b.se()], [0, 1, -1, 2, -2]);
        // nothing but zeros is no number
        let mut b = Bits::new(&[0; 9]);
        b.ue();
        assert!(b.over());
        assert!(!Bits::closed(&[0, 0]).more() && Bits::closed(&[0x40, 0]).more());
        let stops = |pos, d: &[u8]| { let mut b = Bits::new(d); b.pos = pos; b.stops() };
        assert!(stops(0, &[0x80, 7]) && stops(5, &[0xfc, 7]) && stops(7, &[0xff, 7]));
        assert!(!stops(0, &[0x81, 7]) && !stops(0, &[0x40]) && !stops(7, &[0xfe, 0xff]) && !stops(9, &[0x80]));
    }
}
