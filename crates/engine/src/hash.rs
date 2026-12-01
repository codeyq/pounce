//! Checksums that identify copied files: xxHash64 and MD5, incremental.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verify {
    Off,
    #[default]
    Xxh64,
    Md5,
}
impl Verify {
    pub const ALL: [Verify; 3] = [Verify::Off, Verify::Xxh64, Verify::Md5];
    pub fn id(self) -> &'static str {
        ["off", "xxh64", "md5"][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["", "xxHash64", "MD5"][self as usize]
    }
    pub fn parse(s: &str) -> Option<Verify> {
        Verify::ALL.into_iter().find(|v| v.id() == s)
    }
}
pub enum Sum {
    Off,
    Xxh(Xxh64),
    Md5(Box<Md5>),
}
impl Sum {
    pub fn new(v: Verify) -> Sum {
        match v {
            Verify::Off => Sum::Off,
            Verify::Xxh64 => Sum::Xxh(Xxh64::default()),
            Verify::Md5 => Sum::Md5(Box::default()),
        }
    }
    pub fn update(&mut self, b: &[u8]) {
        match self {
            Sum::Off => {}
            Sum::Xxh(x) => x.update(b),
            Sum::Md5(m) => m.update(b),
        }
    }
    /// Lower-case hex, "" without a checksum.
    pub fn hex(self) -> String {
        match self {
            Sum::Off => String::new(),
            Sum::Xxh(x) => format!("{:016x}", x.finish()),
            Sum::Md5(m) => m.finish().iter().map(|b| format!("{b:02x}")).collect(),
        }
    }
}
const P1: u64 = 0x9E37_79B1_85EB_CA87;
const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const P3: u64 = 0x1656_67B1_9E37_79F9;
const P4: u64 = 0x85EB_CA77_C2B2_AE63;
const P5: u64 = 0x27D4_EB2F_1656_67C5;
pub struct Xxh64 {
    v: [u64; 4],
    buf: [u8; 32],
    n: usize,
    len: u64,
}
impl Default for Xxh64 {
    fn default() -> Self {
        Xxh64 { v: [P1.wrapping_add(P2), P2, 0, 0u64.wrapping_sub(P1)], buf: [0; 32], n: 0, len: 0 }
    }
}
fn u64le(b: &[u8]) -> u64 {
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}
fn round(a: u64, x: u64) -> u64 {
    a.wrapping_add(x.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1)
}
impl Xxh64 {
    fn block(v: &mut [u64; 4], b: &[u8]) {
        for (i, c) in b.chunks_exact(8).enumerate() {
            v[i] = round(v[i], u64le(c))
        }
    }
    pub fn update(&mut self, mut b: &[u8]) {
        self.len += b.len() as u64;
        if self.n > 0 {
            let k = b.len().min(32 - self.n);
            self.buf[self.n..self.n + k].copy_from_slice(&b[..k]);
            self.n += k;
            b = &b[k..];
            if self.n < 32 {
                return;
            }
            let buf = self.buf;
            Self::block(&mut self.v, &buf);
            self.n = 0;
        }
        let mut it = b.chunks_exact(32);
        for c in &mut it {
            Self::block(&mut self.v, c)
        }
        let r = it.remainder();
        self.buf[..r.len()].copy_from_slice(r);
        self.n = r.len();
    }
    pub fn finish(self) -> u64 {
        let v = self.v;
        let mut h = if self.len >= 32 {
            let mut h = v[0].rotate_left(1).wrapping_add(v[1].rotate_left(7)).wrapping_add(v[2].rotate_left(12)).wrapping_add(v[3].rotate_left(18));
            for x in v {
                h = (h ^ round(0, x)).wrapping_mul(P1).wrapping_add(P4)
            }
            h
        } else {
            P5
        };
        h = h.wrapping_add(self.len);
        let mut b = &self.buf[..self.n];
        while b.len() >= 8 {
            h = (h ^ round(0, u64le(b))).rotate_left(27).wrapping_mul(P1).wrapping_add(P4);
            b = &b[8..];
        }
        if b.len() >= 4 {
            let x = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64;
            h = (h ^ x.wrapping_mul(P1)).rotate_left(23).wrapping_mul(P2).wrapping_add(P3);
            b = &b[4..];
        }
        for x in b {
            h = (h ^ (*x as u64).wrapping_mul(P5)).rotate_left(11).wrapping_mul(P1)
        }
        h = (h ^ (h >> 33)).wrapping_mul(P2);
        h = (h ^ (h >> 29)).wrapping_mul(P3);
        h ^ (h >> 32)
    }
}
pub struct Md5 {
    s: [u32; 4],
    buf: [u8; 64],
    n: usize,
    len: u64,
}
impl Default for Md5 {
    fn default() -> Self {
        Md5 { s: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476], buf: [0; 64], n: 0, len: 0 }
    }
}
const R: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
impl Md5 {
    fn table() -> &'static [u32; 64] {
        static K: std::sync::OnceLock<[u32; 64]> = std::sync::OnceLock::new();
        K.get_or_init(|| std::array::from_fn(|i| (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32))
    }
    fn block(s: &mut [u32; 4], b: &[u8]) {
        let k = Self::table();
        let m: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]));
        let [mut a, mut bb, mut c, mut d] = *s;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((bb & c) | (!bb & d), i),
                1 => ((d & bb) | (!d & c), (5 * i + 1) % 16),
                2 => (bb ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (bb | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            (a, d, c) = (d, c, bb);
            bb = bb.wrapping_add(f.rotate_left(R[i / 16 * 4 + i % 4]));
        }
        for (x, y) in s.iter_mut().zip([a, bb, c, d]) {
            *x = x.wrapping_add(y)
        }
    }
    pub fn update(&mut self, mut b: &[u8]) {
        self.len += b.len() as u64;
        if self.n > 0 {
            let k = b.len().min(64 - self.n);
            self.buf[self.n..self.n + k].copy_from_slice(&b[..k]);
            self.n += k;
            b = &b[k..];
            if self.n < 64 {
                return;
            }
            let buf = self.buf;
            Self::block(&mut self.s, &buf);
            self.n = 0;
        }
        let mut it = b.chunks_exact(64);
        for c in &mut it {
            Self::block(&mut self.s, c)
        }
        let r = it.remainder();
        self.buf[..r.len()].copy_from_slice(r);
        self.n = r.len();
    }
    pub fn finish(mut self) -> [u8; 16] {
        let bits = self.len * 8;
        self.update(&[0x80]);
        while self.n != 56 {
            self.update(&[0])
        }
        self.update(&bits.to_le_bytes());
        let mut o = [0; 16];
        for (i, x) in self.s.iter().enumerate() {
            o[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes())
        }
        o
    }
}
const K256: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
/// SHA-256, lower-case hex: what identifies a file that somebody else might imitate.
pub fn sha256(data: &[u8]) -> String {
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut block = |b: &[u8]| {
        let mut w = [0u32; 64];
        for (i, c) in b.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K256[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let t2 = s0.wrapping_add((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    };
    let whole = data.len() / 64 * 64;
    data[..whole].chunks(64).for_each(&mut block);
    let mut tail = data[whole..].to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    tail.chunks(64).for_each(&mut block);
    h.iter().map(|x| format!("{x:08x}")).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha256_of_known_texts() {
        assert_eq!(sha256(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256(&vec![b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }
    fn hex(v: Verify, b: &[u8], step: usize) -> String {
        let mut s = Sum::new(v);
        b.chunks(step.max(1)).for_each(|c| s.update(c));
        s.hex()
    }
    #[test]
    fn known_values() {
        assert_eq!(hex(Verify::Xxh64, b"", 1), "ef46db3751d8e999");
        assert_eq!(hex(Verify::Xxh64, b"a", 1), "d24ec4f1a98c6e5b");
        assert_eq!(hex(Verify::Xxh64, b"abc", 3), "44bc2cf5ad770999");
        assert_eq!(hex(Verify::Xxh64, b"Nobody inspects the spammish repetition", 7), "fbcea83c8a378bf1");
        assert_eq!(hex(Verify::Md5, b"", 1), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(Verify::Md5, b"abc", 2), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(hex(Verify::Md5, b"12345678901234567890123456789012345678901234567890123456789012345678901234567890", 13), "57edf4a22be3c955ac49da2e2107b67a");
    }
    #[test]
    fn chunks_do_not_matter() {
        let d: Vec<u8> = (0..10_000u32).map(|i| (i * 31 + 7) as u8).collect();
        for v in [Verify::Xxh64, Verify::Md5] {
            let a = hex(v, &d, 10_000);
            for step in [1, 3, 31, 32, 33, 64, 100, 4096] {
                assert_eq!(hex(v, &d, step), a);
            }
        }
    }
}
