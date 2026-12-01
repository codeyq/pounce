//! DEFLATE (RFC 1951) decoding with a bounded result.
use pn_base::*;

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    hold: u32,
    count: u32,
}
impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32> {
        while self.count < n {
            self.hold |= (*self.data.get(self.at).context("compressed data ends early")? as u32) << self.count;
            self.at += 1;
            self.count += 8;
        }
        let v = self.hold & ((1u32 << n) - 1);
        self.hold >>= n;
        self.count -= n;
        Ok(v)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(8)? as u8)
    }
}
/// Canonical Huffman code: how many codes of each length, and the symbols in code order.
struct Code {
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Code {
    fn new(lengths: &[u8]) -> Result<Code> {
        let mut counts = [0u16; 16];
        lengths.iter().for_each(|l| counts[*l as usize] += 1);
        counts[0] = 0;
        let mut left = 1i32;
        for c in &counts[1..] {
            left = left * 2 - *c as i32;
            ensure!(left >= 0, "damaged compressed data");
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|s| lengths[*s as usize] > 0).collect();
        symbols.sort_by_key(|s| lengths[*s as usize]);
        Ok(Code { counts, symbols })
    }
    fn read(&self, bits: &mut Bits) -> Result<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for count in &self.counts[1..] {
            code |= bits.take(1)? as i32;
            let count = *count as i32;
            if code - first < count {
                return self.symbols.get((index + code - first) as usize).copied().context("damaged compressed data");
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        bail!("damaged compressed data")
    }
}
const LENGTHS: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
const DISTANCES: [(u16, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// At most `limit` bytes; more is an error.
pub(super) fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut b = Bits { data, at: 0, hold: 0, count: 0 };
    let mut out = vec![];
    loop {
        let last = b.take(1)? == 1;
        match b.take(2)? {
            0 => {
                (b.hold, b.count) = (0, 0);
                let len = b.byte()? as usize | (b.byte()? as usize) << 8;
                let check = b.byte()? as usize | (b.byte()? as usize) << 8;
                ensure!(len == !check & 0xFFFF, "damaged compressed data");
                let part = b.data.get(b.at..b.at + len).context("compressed data ends early")?;
                ensure!(out.len() + len <= limit, "the file is larger than {limit} bytes");
                out.extend_from_slice(part);
                b.at += len;
            }
            1 => {
                let lengths: Vec<u8> = (0..288)
                    .map(|i| {
                        if i < 144 {
                            8
                        } else if i < 256 {
                            9
                        } else if i < 280 {
                            7
                        } else {
                            8
                        }
                    })
                    .collect();
                block(&mut b, &Code::new(&lengths)?, &Code::new(&[5; 30])?, &mut out, limit)?;
            }
            2 => {
                let (lit, dist) = tables(&mut b)?;
                block(&mut b, &lit, &dist, &mut out, limit)?;
            }
            _ => bail!("damaged compressed data"),
        }
        if last {
            return Ok(out);
        }
    }
}
fn tables(b: &mut Bits) -> Result<(Code, Code)> {
    let (nlit, ndist, ncode) = (b.take(5)? as usize + 257, b.take(5)? as usize + 1, b.take(4)? as usize + 4);
    let mut lengths = [0u8; 19];
    for i in &ORDER[..ncode] {
        lengths[*i] = b.take(3)? as u8;
    }
    let code = Code::new(&lengths)?;
    let mut all: Vec<u8> = vec![];
    while all.len() < nlit + ndist {
        let (value, times) = match code.read(b)? {
            s @ 0..=15 => (s as u8, 1),
            16 => (*all.last().context("damaged compressed data")?, 3 + b.take(2)?),
            17 => (0, 3 + b.take(3)?),
            _ => (0, 11 + b.take(7)?),
        };
        all.extend(std::iter::repeat_n(value, times as usize));
    }
    ensure!(all.len() == nlit + ndist, "damaged compressed data");
    Ok((Code::new(&all[..nlit])?, Code::new(&all[nlit..])?))
}
fn block(b: &mut Bits, lit: &Code, dist: &Code, out: &mut Vec<u8>, limit: usize) -> Result<()> {
    loop {
        match lit.read(b)? {
            s @ 0..=255 => out.push(s as u8),
            256 => return Ok(()),
            s => {
                let (base, extra) = *LENGTHS.get(s as usize - 257).context("damaged compressed data")?;
                let len = base as usize + b.take(extra as u32)? as usize;
                let (base, extra) = *DISTANCES.get(dist.read(b)? as usize).context("damaged compressed data")?;
                let back = base as usize + b.take(extra as u32)? as usize;
                let from = out.len().checked_sub(back).context("damaged compressed data")?;
                for i in 0..len {
                    out.push(out[from + i]);
                }
            }
        }
        ensure!(out.len() <= limit, "the file is larger than {limit} bytes");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks() {
        // fixed codes, a stored block and dynamic codes, as zlib makes them
        let fixed = [0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0xb9, 0x00];
        assert_eq!(inflate(&fixed, 100).unwrap(), b"hello hello hello hello\n");
        assert!(inflate(&fixed, 10).unwrap_err().to_string().contains("larger"));
        assert_eq!(inflate(&[1, 3, 0, 0xFC, 0xFF, b'a', b'b', b'c'], 100).unwrap(), b"abc");
        let dynamic = [
            0x0d, 0xca, 0x41, 0x01, 0x00, 0x00, 0x08, 0xc2, 0xc0, 0xac, 0x03, 0xd1, 0xfe, 0x0d, 0xe4, 0xc9, 0xb8, 0x89, 0xb5, 0x28, 0x0c,
            0xcb, 0x45, 0x02, 0x5b, 0xe6, 0x06, 0x93, 0xee, 0x51, 0x9f, 0x9a, 0xe4, 0x8c, 0x9a, 0x2a, 0x2b, 0xe4, 0xcd, 0x03,
        ];
        assert_eq!(inflate(&dynamic, 100).unwrap(), b"decbfabeadafagebbaaccbcagdacaeebbdbdafcbfeegcabaeeadaccbbcfe");
        for n in 0..dynamic.len() {
            assert!(inflate(&dynamic[..n], 100).is_err());
        }
        for bad in [&[][..], &[7], &[1, 3, 0, 0, 0, 1, 2, 3], &[0xcb], &[0x4b, 0x04, 0xff]] {
            assert!(inflate(bad, 1000).is_err(), "{bad:?}");
        }
    }
}
