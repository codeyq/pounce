//! Small PNG encoder (LZ77 + fixed Huffman) for screenshots. Deterministic, no dependencies.

/// Encode 8-bit RGBA rows as an sRGB PNG. Fully opaque images are stored as RGB.
pub fn encode_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    assert!(rgba.len() >= wu * hu * 4);
    let opaque = rgba[..wu * hu * 4].as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let n = if opaque { 3 } else { 4 };
    let mut raw = Vec::with_capacity(hu * (wu * n + 1));
    let mut prev = vec![0u8; wu * n];
    let mut cur = vec![0u8; wu * n];
    for y in 0..hu {
        for (d, s) in cur.chunks_exact_mut(n).zip(rgba[y * wu * 4..(y + 1) * wu * 4].as_chunks::<4>().0) {
            d.copy_from_slice(&s[..n]);
        }
        // Up for rows equal to or similar to the previous one, Sub otherwise.
        let up: u64 = cur.iter().zip(&prev).map(|(a, b)| (a.wrapping_sub(*b) as i8).unsigned_abs() as u64).sum();
        let sub: u64 =
            cur.iter().enumerate().map(|(i, a)| (a.wrapping_sub(if i >= n { cur[i - n] } else { 0 }) as i8).unsigned_abs() as u64).sum();
        if up <= sub {
            raw.push(2);
            raw.extend(cur.iter().zip(&prev).map(|(a, b)| a.wrapping_sub(*b)));
        } else {
            raw.push(1);
            raw.extend(cur.iter().enumerate().map(|(i, a)| a.wrapping_sub(if i >= n { cur[i - n] } else { 0 })));
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    let mut o = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = vec![];
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, if opaque { 2 } else { 6 }, 0, 0, 0]);
    chunk(&mut o, b"IHDR", &ihdr);
    chunk(&mut o, b"sRGB", &[0]);
    chunk(&mut o, b"IDAT", &zlib(&raw));
    chunk(&mut o, b"IEND", &[]);
    o
}
fn chunk(o: &mut Vec<u8>, ty: &[u8; 4], d: &[u8]) {
    o.extend((d.len() as u32).to_be_bytes());
    let s = o.len();
    o.extend(ty);
    o.extend(d);
    let c = crc32(&o[s..]);
    o.extend(c.to_be_bytes());
}
fn crc32(d: &[u8]) -> u32 {
    const T: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !d.iter().fold(!0u32, |c, b| T[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
}
fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for c in d.chunks(5552) {
        for x in c {
            a += *x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}
struct Bits {
    o: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += n;
        while self.n >= 8 {
            self.o.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    /// Huffman codes are stored most significant bit first.
    fn code(&mut self, c: u32, n: u32) {
        self.put(c.reverse_bits() >> (32 - n), n)
    }
    fn lit(&mut self, s: u32) {
        match s {
            0..=143 => self.code(0x30 + s, 8),
            144..=255 => self.code(0x190 + s - 144, 9),
            256..=279 => self.code(s - 256, 7),
            _ => self.code(0xc0 + s - 280, 8),
        }
    }
    fn pair(&mut self, len: usize, dist: usize) {
        const LB: [u16; 29] =
            [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
        const LE: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
        const DB: [u16; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289,
            16385, 24577,
        ];
        const DE: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
        let l = LB.partition_point(|b| *b as usize <= len) - 1;
        self.lit(257 + l as u32);
        self.put((len - LB[l] as usize) as u32, LE[l] as u32);
        let d = DB.partition_point(|b| *b as usize <= dist) - 1;
        self.code(d as u32, 5);
        self.put((dist - DB[d] as usize) as u32, DE[d] as u32);
    }
}
fn zlib(d: &[u8]) -> Vec<u8> {
    let mut b = Bits { o: vec![0x78, 0x9c], acc: 0, n: 0 };
    b.put(1, 1);
    b.put(1, 2);
    const H: usize = 1 << 16;
    let hash = |i: usize| ((u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]).wrapping_mul(0x9e3779b1)) >> 16) as usize;
    let mut head = vec![usize::MAX; H];
    let mut i = 0;
    while i < d.len() {
        let mut best = (0usize, 0usize);
        if i + 4 <= d.len() {
            let h = hash(i);
            let p = head[h];
            head[h] = i;
            if p != usize::MAX && i - p <= 32768 {
                let max = (d.len() - i).min(258);
                let mut l = 0;
                while l < max && d[p + l] == d[i + l] {
                    l += 1;
                }
                best = (l, i - p);
            }
        }
        if best.0 >= 4 {
            b.pair(best.0, best.1);
            // Sparse hash insertion inside long matches keeps this fast on flat UI content.
            let step = if best.0 > 32 { 16 } else { 1 };
            let mut k = i + 1;
            while k < i + best.0 && k + 4 <= d.len() {
                head[hash(k)] = k;
                k += step;
            }
            i += best.0;
        } else {
            b.lit(d[i] as u32);
            i += 1;
        }
    }
    b.lit(256);
    if b.n > 0 {
        let pad = 8 - b.n;
        b.put(0, pad);
    }
    b.o.extend(adler32(d).to_be_bytes());
    b.o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksums() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e60398);
    }
    #[test]
    fn structure() {
        let px: Vec<u8> = (0..64 * 32).flat_map(|i| [i as u8, (i / 7) as u8, 0, 255]).collect();
        let p = encode_rgba(64, 32, &px);
        assert_eq!(&p[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        assert_eq!(&p[p.len() - 8..p.len() - 4], b"IEND");
        assert_eq!(p, encode_rgba(64, 32, &px));
        assert!(encode_rgba(512, 512, &vec![255; 512 * 512 * 4]).len() < 12_000);
    }
}
