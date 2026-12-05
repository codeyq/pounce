//! Highpass bands: runs of zeros and magnitudes with a sign bit after them (0 = positive), in one of three codebooks, ending with a code of their own.
//! Magnitudes are expanded as the SDK's decoder does (`ScaleFSM` in `Codec/codebooks.c`: codebook 9 piecewise linear, 17 cubic, 18 not at all),
//! then multiplied by the quantisation of the band and kept in 16 bits, as the SDK keeps them.
use crate::Error;
use crate::tables::*;
use std::sync::OnceLock;

/// Bits looked up at once; longer codes are searched.
const FAST: u32 = 12;

/// What the next `FAST` bits begin with.
#[derive(Copy, Clone, Default)]
struct Entry {
    /// Bits to consume, with the sign where it fits; 0: a longer code.
    len: u8,
    /// The sign follows and was not in `len`.
    sign: bool,
    /// Zeros to skip (0 for a value).
    run: u16,
    /// The value, expanded and signed.
    value: i16,
}

pub struct Book {
    fast: Vec<Entry>,
    /// Codes longer than `FAST` bits (with their magnitude, or a run of zeros), by length then code.
    slow: Vec<(u8, u32, u16, u16)>,
    end: (u8, u32),
    /// Magnitudes as the decoder uses them.
    expanded: [i32; 256],
}

fn build(rows: &[(u8, u32, u16, u16)], end: (u8, u32), expand: impl Fn(i32) -> i32) -> Book {
    let mut expanded = [0; 256];
    for (m, e) in expanded.iter_mut().enumerate() {
        *e = expand(m as i32);
    }
    let mut fast = vec![Entry::default(); 1 << FAST];
    let mut slow = vec![];
    let mut fill = |code: u32, len: u32, e: Entry| {
        let shift = FAST - len;
        for k in 0..1u32 << shift {
            fast[((code << shift) | k) as usize] = e;
        }
    };
    for &(len, code, count, magnitude) in rows {
        let l = len as u32;
        // a run of zeros, or a single zero (count 1, magnitude 0)
        let run = if count > 1 || magnitude == 0 { count } else { 0 };
        if run > 0 && l <= FAST {
            fill(code, l, Entry { len, sign: false, run, value: 0 });
        } else if run == 0 && l < FAST {
            let v = expanded[magnitude as usize];
            fill(code << 1, l + 1, Entry { len: len + 1, sign: false, run: 0, value: v as i16 });
            fill(code << 1 | 1, l + 1, Entry { len: len + 1, sign: false, run: 0, value: -v as i16 });
        } else if run == 0 && l == FAST {
            fill(code, l, Entry { len, sign: true, run: 0, value: expanded[magnitude as usize] as i16 });
        } else {
            slow.push((len, code, count, magnitude));
        }
    }
    slow.push((end.0, end.1, 0, 0));
    slow.sort_unstable();
    Book { fast, slow, end, expanded }
}

/// The codebook that a band names (`CODEC_TAG_BAND_CODING_FLAGS`, low four bits).
pub fn book(n: u16) -> Result<&'static Book, Error> {
    static BOOKS: OnceLock<[Book; 3]> = OnceLock::new();
    let books = BOOKS.get_or_init(|| {
        [
            // `_COMPANDING_MORE` (54) and then 40, as `ScaleFSM` does for a table without flags
            build(&RLV9, END9, |m| {
                let mut v = m;
                if v >= 40 {
                    if v >= 54 {
                        v = (v - 54) * 4 + 54;
                    }
                    v = (v - 40) * 4 + 40;
                }
                v
            }),
            // `FSMTABLE_FLAGS_COMPANDING_CUBIC`: m + m³ · 768 / 2²⁴, truncated
            build(&RLV17, END17, |m| m + ((m as f64) * (m as f64) * (m as f64) * 768.0 / 16_777_216.0) as i32),
            build(&RLV18, END18, |m| m),
        ]
    });
    books.get(n as usize).ok_or(Error::Damaged("a band names a codebook that does not exist"))
}

/// Reads bits, most significant first; past the end it reads zeros and counts on.
struct Bits<'a> {
    data: &'a [u8],
    /// Next byte to load.
    pos: usize,
    buf: u64,
    /// Valid bits in `buf`, from the top.
    n: u32,
}
impl<'a> Bits<'a> {
    #[inline(always)]
    fn fill(&mut self) {
        if let Some(w) = self.data.get(self.pos..self.pos + 8) {
            let w = u64::from_be_bytes([w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]]);
            self.buf |= w >> self.n;
            let k = (63 - self.n) / 8;
            self.pos += k as usize;
            self.n += k * 8;
        } else {
            while self.n <= 56 {
                let b = self.data.get(self.pos).copied().unwrap_or(0);
                self.buf |= (b as u64) << (56 - self.n);
                self.pos += 1;
                self.n += 8;
            }
        }
    }
    #[inline(always)]
    fn peek(&mut self, k: u32) -> u32 {
        if self.n < k {
            self.fill();
        }
        (self.buf >> (64 - k)) as u32
    }
    #[inline(always)]
    fn skip(&mut self, k: u32) {
        self.buf <<= k;
        self.n -= k;
    }
    /// Bits read so far.
    fn used(&self) -> usize {
        self.pos * 8 - self.n as usize
    }
}

/// Decodes a band of `out.len()` coefficients that lie one after the other, from the start of `data`; returns the number of bytes up to the next
/// tag (the band end, rounded up to four bytes). Values beyond the band are a damage. (Every code moves on by one value at least, so that the loop
/// ends: past the end of the data it reads zeros, which are values or runs, until the band is full.)
pub fn band(book: &Book, data: &[u8], quant: i32, out: &mut [i16]) -> Result<usize, Error> {
    let mut b = Bits { data, pos: 0, buf: 0, n: 0 };
    let mut at = 0usize;
    let n = out.len();
    out.fill(0);
    loop {
        let e = book.fast[b.peek(FAST) as usize];
        let value = if e.len > 0 {
            b.skip(e.len as u32);
            if e.run > 0 {
                at += e.run as usize;
                if at > n {
                    break;
                }
                continue;
            }
            if e.sign && b.peek(1) == 1 {
                b.skip(1);
                -(e.value as i32)
            } else {
                b.skip(e.sign as u32);
                e.value as i32
            }
        } else {
            match slow(book, &mut b)? {
                // the band ends here
                None => break,
                Some((count, magnitude)) => {
                    if count != 1 || magnitude == 0 {
                        at += count as usize;
                        if at > n {
                            break;
                        }
                        continue;
                    }
                    let negative = b.peek(1) == 1;
                    b.skip(1);
                    let v = book.expanded[magnitude as usize];
                    if negative { -v } else { v }
                }
            }
        };
        match out.get_mut(at) {
            Some(o) => *o = (value * quant) as i16,
            None => {
                at = n + 1;
                break;
            }
        }
        at += 1;
    }
    if b.used() > data.len() * 8 {
        return Err(Error::Damaged("a band runs past the end of the sample"));
    }
    if at > n {
        return Err(Error::Damaged("a band has more values than it is large"));
    }
    Ok(b.used().div_ceil(32) * 4)
}

/// A code longer than the fast table: (count, magnitude), or None at the end of the band.
#[cold]
fn slow(book: &Book, b: &mut Bits) -> Result<Option<(u16, u16)>, Error> {
    let word = b.peek(32);
    for &(len, code, count, magnitude) in &book.slow {
        if word >> (32 - len as u32) == code {
            b.skip(len as u32);
            if (len, code) == book.end {
                return Ok(None);
            }
            return Ok(Some((count, magnitude)));
        }
    }
    if b.used() > b.data.len() * 8 {
        return Err(Error::Damaged("a band runs past the end of the sample"));
    }
    Err(Error::Damaged("a band holds a code that its codebook does not have"))
}
