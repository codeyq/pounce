//! The MQ arithmetic coder (T.800 Annex C).

/// Table C.2: Qe, the next index after an MPS, after an LPS, and whether an LPS switches the sense of the MPS.
pub const QE: [(u16, u8, u8, u8); 47] = [
    (0x5601, 1, 1, 1),
    (0x3401, 2, 6, 0),
    (0x1801, 3, 9, 0),
    (0x0AC1, 4, 12, 0),
    (0x0521, 5, 29, 0),
    (0x0221, 38, 33, 0),
    (0x5601, 7, 6, 1),
    (0x5401, 8, 14, 0),
    (0x4801, 9, 14, 0),
    (0x3801, 10, 14, 0),
    (0x3001, 11, 17, 0),
    (0x2401, 12, 18, 0),
    (0x1C01, 13, 20, 0),
    (0x1601, 29, 21, 0),
    (0x5601, 15, 14, 1),
    (0x5401, 16, 14, 0),
    (0x5101, 17, 15, 0),
    (0x4801, 18, 16, 0),
    (0x3801, 19, 17, 0),
    (0x3401, 20, 18, 0),
    (0x3001, 21, 19, 0),
    (0x2801, 22, 19, 0),
    (0x2401, 23, 20, 0),
    (0x2201, 24, 21, 0),
    (0x1C01, 25, 22, 0),
    (0x1801, 26, 23, 0),
    (0x1601, 27, 24, 0),
    (0x1401, 28, 25, 0),
    (0x1201, 29, 26, 0),
    (0x1101, 30, 27, 0),
    (0x0AC1, 31, 28, 0),
    (0x09C1, 32, 29, 0),
    (0x08A1, 33, 30, 0),
    (0x0521, 34, 31, 0),
    (0x0441, 35, 32, 0),
    (0x02A1, 36, 33, 0),
    (0x0221, 37, 34, 0),
    (0x0141, 38, 35, 0),
    (0x0111, 39, 36, 0),
    (0x0085, 40, 37, 0),
    (0x0049, 41, 38, 0),
    (0x0025, 42, 39, 0),
    (0x0015, 43, 40, 0),
    (0x0009, 44, 41, 0),
    (0x0005, 45, 42, 0),
    (0x0001, 45, 43, 0),
    (0x5601, 46, 46, 0),
];
/// States of the 19 contexts: index into QE in the upper bits, MPS in bit 0.
pub type States = [u8; 19];
/// D.7: all contexts start at 0 but the uniform one (46), run-length (3) and the first of significance (4).
pub fn initial() -> States {
    let mut s = [0u8; 19];
    s[0] = 4 << 1;
    s[17] = 3 << 1;
    s[18] = 46 << 1;
    s
}

pub struct Decoder<'a> {
    d: &'a [u8],
    at: usize,
    c: u32,
    a: u32,
    ct: u32,
}
impl<'a> Decoder<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        let mut m = Decoder { d, at: 0, c: 0, a: 0x8000, ct: 0 };
        // INITDEC (C.3.5); beyond the end lie 0xFF bytes
        m.c = (m.byte(0) as u32) << 16;
        m.byte_in();
        m.c <<= 7;
        m.ct -= 7;
        m.a = 0x8000;
        m
    }
    #[inline(always)]
    fn byte(&self, i: usize) -> u8 {
        if i < self.d.len() { self.d[i] } else { 0xff }
    }
    #[inline(always)]
    fn byte_in(&mut self) {
        // BYTEIN (C.3.4)
        if self.byte(self.at) == 0xff {
            let b1 = self.byte(self.at + 1);
            if b1 > 0x8f {
                self.c += 0xff00;
                self.ct = 8;
            } else {
                self.at += 1;
                self.c += (b1 as u32) << 9;
                self.ct = 7;
            }
        } else {
            self.at += 1;
            self.c += (self.byte(self.at) as u32) << 8;
            self.ct = 8;
        }
    }
    #[inline(always)]
    fn renorm(&mut self) {
        loop {
            if self.ct == 0 {
                self.byte_in();
            }
            self.a <<= 1;
            self.c <<= 1;
            self.ct -= 1;
            if self.a & 0x8000 != 0 {
                break;
            }
        }
    }
    /// DECODE (C.3.2).
    #[inline(always)]
    pub fn decode(&mut self, s: &mut u8) -> u32 {
        let (qe, nmps, nlps, switch) = QE[(*s >> 1) as usize];
        let qe = qe as u32;
        let mps = (*s & 1) as u32;
        self.a -= qe;
        let d;
        if (self.c >> 16) < qe {
            // LPS_EXCHANGE
            if self.a < qe {
                d = mps;
                *s = nmps << 1 | mps as u8;
            } else {
                d = 1 - mps;
                *s = nlps << 1 | (mps ^ switch as u32) as u8;
            }
            self.a = qe;
            self.renorm();
        } else {
            self.c -= qe << 16;
            if self.a & 0x8000 == 0 {
                // MPS_EXCHANGE
                if self.a < qe {
                    d = 1 - mps;
                    *s = nlps << 1 | (mps ^ switch as u32) as u8;
                } else {
                    d = mps;
                    *s = nmps << 1 | mps as u8;
                }
                self.renorm();
            } else {
                d = mps;
            }
        }
        d
    }
}

/// The raw way of bypass (D.6): bits as they are, a 0 stuffed after every 0xFF.
pub struct Raw<'a> {
    d: &'a [u8],
    at: usize,
    c: u32,
    ct: u32,
}
impl<'a> Raw<'a> {
    pub fn new(d: &'a [u8]) -> Self {
        Raw { d, at: 0, c: 0, ct: 0 }
    }
    #[inline(always)]
    pub fn bit(&mut self) -> u32 {
        if self.ct == 0 {
            let was = self.c;
            self.c = if self.at < self.d.len() { self.d[self.at] as u32 } else { 0xff };
            self.at += 1;
            self.ct = if was == 0xff { 7 } else { 8 };
        }
        self.ct -= 1;
        (self.c >> self.ct) & 1
    }
}

/// The coder as Annex C writes it, decision by decision: what `t1enc` is compared with.
#[cfg(test)]
pub struct Encoder {
    pub out: Vec<u8>,
    a: u32,
    c: u32,
    ct: u32,
}
#[cfg(test)]
impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}
#[cfg(test)]
impl Encoder {
    pub fn new() -> Self {
        // INITENC (C.2.8): the byte before the first is a 0 that is taken away at the end
        Encoder { out: vec![0], a: 0x8000, c: 0, ct: 12 }
    }
    pub fn reset(&mut self) {
        self.out.clear();
        self.out.push(0);
        self.a = 0x8000;
        self.c = 0;
        self.ct = 12;
    }
    #[inline(always)]
    fn byte_out(&mut self) {
        // BYTEOUT (C.2.7)
        let b = self.out.last_mut().expect("never empty");
        if *b == 0xff {
            self.out.push((self.c >> 20) as u8);
            self.c &= 0xfffff;
            self.ct = 7;
        } else if self.c < 0x8000000 {
            self.out.push((self.c >> 19) as u8);
            self.c &= 0x7ffff;
            self.ct = 8;
        } else {
            *b += 1;
            if *b == 0xff {
                self.c &= 0x7ffffff;
                self.out.push((self.c >> 20) as u8);
                self.c &= 0xfffff;
                self.ct = 7;
            } else {
                self.out.push((self.c >> 19) as u8);
                self.c &= 0x7ffff;
                self.ct = 8;
            }
        }
    }
    #[inline(always)]
    fn renorm(&mut self) {
        loop {
            self.a <<= 1;
            self.c <<= 1;
            self.ct -= 1;
            if self.ct == 0 {
                self.byte_out();
            }
            if self.a & 0x8000 != 0 {
                break;
            }
        }
    }
    #[inline(always)]
    pub fn encode(&mut self, d: u32, s: &mut u8) {
        let (qe, nmps, nlps, switch) = QE[(*s >> 1) as usize];
        let qe = qe as u32;
        let mps = (*s & 1) as u32;
        self.a -= qe;
        if d == mps {
            // CODEMPS (C.2.4)
            if self.a & 0x8000 == 0 {
                if self.a < qe {
                    self.a = qe;
                } else {
                    self.c += qe;
                }
                *s = nmps << 1 | mps as u8;
                self.renorm();
            } else {
                self.c += qe;
            }
        } else {
            // CODELPS (C.2.5)
            if self.a < qe {
                self.c += qe;
            } else {
                self.a = qe;
            }
            *s = nlps << 1 | (mps ^ switch as u32) as u8;
            self.renorm();
        }
    }
    /// Bytes written so far, the byte being made among them.
    pub fn written(&self) -> usize {
        self.out.len() - 1
    }
    /// FLUSH (C.2.9): the bytes of the segment.
    pub fn flush(&mut self) -> &[u8] {
        let t = self.c + self.a;
        self.c |= 0xffff;
        if self.c >= t {
            self.c -= 0x8000;
        }
        self.c <<= self.ct;
        self.byte_out();
        self.c <<= self.ct;
        self.byte_out();
        // (a last 0xFF is left out)
        if self.out.last() == Some(&0xff) {
            self.out.pop();
        }
        &self.out[1..]
    }
}
