//! Bit readers of the HT byte-streams (T.814 clause 7.1). Each keeps up to 64 bits in a word, the next bit in its LSB.

/// Reads a byte-stream forwards, bits of each byte from the LSB up; a byte after 0xFF gives only its 7 LSBs (its MSB is a stuffing
/// bit). Used for MagSgn (clause 7.1.2: one 0xFF is put after the end, anything further is an error) and SigProp (clause 7.1.5:
/// zeros after the end).
pub(crate) struct Fwd<'a> {
    d: &'a [u8],
    pos: usize,
    pub bits: u64,
    pub n: u32,
    last_ff: bool,
    /// MagSgn: one 0xFF after the end, then zeros that count as `fake`.
    magsgn: bool,
    tail: bool,
    /// Bits put in after everything there is to read.
    fake: u32,
}

impl<'a> Fwd<'a> {
    pub fn new(d: &'a [u8], magsgn: bool) -> Self {
        let mut f = Fwd { d, pos: 0, bits: 0, n: 0, last_ff: false, magsgn, tail: false, fake: 0 };
        f.refill();
        f
    }

    /// Brings the word to at least 56 bits.
    #[inline(always)]
    pub fn refill(&mut self) {
        if !self.last_ff && self.pos + 8 <= self.d.len() {
            // As many whole bytes as fit, when none of them is 0xFF (the lowest byte flagged by the test below is always one).
            let w = u64::from_le_bytes(self.d[self.pos..self.pos + 8].try_into().unwrap());
            let k = 63u32.saturating_sub(self.n) >> 3;
            let keep = (1u64 << (8 * k)) - 1;
            let x = !w;
            if (x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080) & keep == 0 {
                self.bits |= (w & keep) << self.n;
                self.n += 8 * k;
                self.pos += k as usize;
                return;
            }
        }
        self.refill_slow();
    }

    #[inline(never)]
    fn refill_slow(&mut self) {
        while self.n <= 56 {
            let b = if self.pos < self.d.len() {
                let b = self.d[self.pos];
                self.pos += 1;
                b
            } else if self.magsgn && !self.tail {
                self.tail = true;
                0xFF
            } else {
                self.n += 8;
                if self.magsgn {
                    self.fake += 8;
                }
                continue;
            };
            let (v, k) = if self.last_ff { (b & 0x7F, 7) } else { (b, 8) };
            self.bits |= (v as u64) << self.n;
            self.n += k;
            self.last_ff = b == 0xFF;
        }
    }

    #[inline(always)]
    pub fn consume(&mut self, m: u32) {
        self.bits >>= m;
        self.n -= m;
    }

    /// Whether bits were taken from past the end where that is an error (MagSgn only).
    pub fn overrun(&self) -> bool {
        self.fake > self.n
    }
}

/// Reads a byte-stream backwards, bits of each byte from the LSB up; a byte whose 7 LSBs are all 1 and that follows (in reading
/// order) a byte above 0x8F gives only its 7 LSBs. Used for VLC (clause 7.1.4: reading below the prefix is an error) and MagRef
/// (clause 7.1.6: zeros before the start).
pub(crate) struct Rev<'a> {
    d: &'a [u8],
    /// Bytes `lo..pos` are still to be read, `pos - 1` next.
    pos: usize,
    lo: usize,
    pub bits: u64,
    pub n: u32,
    last: u8,
    fake: u32,
}

impl<'a> Rev<'a> {
    /// The VLC byte-stream of a cleanup segment `d` whose MagSgn prefix is `pcup` bytes (clause 7.1.4 initVLC).
    pub fn vlc(d: &'a [u8], pcup: usize) -> Self {
        let l = d.len();
        let last = d[l - 2] | 0x0F;
        let tmp = last >> 4;
        let k = if (tmp & 7) < 7 { 4 } else { 3 };
        let mut r = Rev { d, pos: l - 2, lo: pcup, bits: (tmp & ((1 << k) - 1)) as u64, n: k, last, fake: 0 };
        r.refill();
        r
    }

    /// The MagRef byte-stream: the refinement segment read from its end (clause 7.1.6 initMR).
    pub fn magref(d: &'a [u8]) -> Self {
        let mut r = Rev { d, pos: d.len(), lo: 0, bits: 0, n: 0, last: 0xFF, fake: 0 };
        r.refill();
        r
    }

    /// Brings the word to at least 56 bits.
    #[inline(always)]
    pub fn refill(&mut self) {
        if self.n > 56 {
            return;
        }
        if self.pos >= self.lo + 8 {
            // As many whole bytes as fit, when none of them can be a stuffed one (7 LSBs all 1; the lowest byte flagged by the
            // test below is always one).
            let p = self.pos;
            let w = u64::from_be_bytes(self.d[p - 8..p].try_into().unwrap());
            let k = 63u32.saturating_sub(self.n) >> 3;
            let keep = (1u64 << (8 * k)) - 1;
            let x = !(w | 0x8080_8080_8080_8080);
            if (x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080) & keep == 0 {
                self.bits |= (w & keep) << self.n;
                self.n += 8 * k;
                self.pos -= k as usize;
                self.last = self.d[self.pos];
                return;
            }
        }
        self.refill_slow();
    }

    #[inline(never)]
    fn refill_slow(&mut self) {
        while self.n <= 56 {
            if self.pos > self.lo {
                self.pos -= 1;
                let b = self.d[self.pos];
                let (v, k) = if self.last > 0x8F && (b & 0x7F) == 0x7F { (b & 0x7F, 7) } else { (b, 8) };
                self.bits |= (v as u64) << self.n;
                self.n += k;
                self.last = b;
            } else {
                self.n += 8;
                self.fake += 8;
            }
        }
    }

    #[inline(always)]
    pub fn consume(&mut self, m: u32) {
        self.bits >>= m;
        self.n -= m;
    }

    /// Whether bits were taken from before the start (an error for VLC).
    pub fn overrun(&self) -> bool {
        self.fake > self.n
    }
}

/// Reads the MEL byte-stream: forwards from the end of the MagSgn prefix, bits of each byte from the MSB down, a byte after 0xFF
/// giving only its 7 LSBs; 0xFF after the end of the segment (clause 7.1.3). The last two bytes of the cleanup segment read as
/// modDcup makes them (clause 7.1.1).
pub(crate) struct Mel<'a> {
    d: &'a [u8],
    pos: usize,
    tmp: u8,
    nbits: u8,
    k: usize,
    run: u32,
    one: bool,
}

/// MEL_E of T.814 Table 2.
const MEL_E: [u8; 13] = [0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 5];

impl<'a> Mel<'a> {
    pub fn new(d: &'a [u8], pcup: usize) -> Self {
        Mel { d, pos: pcup, tmp: 0, nbits: 0, k: 0, run: 0, one: false }
    }

    #[inline]
    fn bit(&mut self) -> u32 {
        if self.nbits == 0 {
            self.nbits = if self.tmp == 0xFF { 7 } else { 8 };
            let l = self.d.len();
            self.tmp = if self.pos < l {
                let b = self.d[self.pos];
                let b = if self.pos == l - 1 {
                    0xFF
                } else if self.pos == l - 2 {
                    b | 0x0F
                } else {
                    b
                };
                self.pos += 1;
                b
            } else {
                0xFF
            };
        }
        self.nbits -= 1;
        ((self.tmp >> self.nbits) & 1) as u32
    }

    /// decodeMELSym of clause 7.3.3: within a run of zeros here, a new run apart.
    #[inline(always)]
    pub fn sym(&mut self) -> u32 {
        if self.run > 0 {
            self.run -= 1;
            return 0;
        }
        self.sym_run()
    }

    #[inline(never)]
    fn sym_run(&mut self) -> u32 {
        if self.run == 0 && !self.one {
            let mut eval = MEL_E[self.k];
            if self.bit() == 1 {
                self.run = 1 << eval;
                self.k = (self.k + 1).min(12);
            } else {
                self.run = 0;
                while eval > 0 {
                    self.run = 2 * self.run + self.bit();
                    eval -= 1;
                }
                self.k = self.k.saturating_sub(1);
                self.one = true;
            }
        }
        if self.run > 0 {
            self.run -= 1;
            0
        } else {
            self.one = false;
            1
        }
    }
}
