//! Minimal PNG writer (8/16-bit RGB) with a small LZ77 + fixed-Huffman deflate.
use pn_base::*;
use std::path::Path;

fn crc(d: &[u8], mut c: u32) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| std::array::from_fn(|i| { let mut c = i as u32; for _ in 0..8 { c = if c & 1 == 1 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 } } c }));
    for b in d { c = t[((c ^ *b as u32) & 255) as usize] ^ (c >> 8) }
    c
}
fn adler(d: &[u8]) -> u32 { let (mut a, mut b) = (1u32, 0u32); for c in d.chunks(3800) { for x in c { a += *x as u32; b += a } a %= 65521; b %= 65521 } b << 16 | a }
struct Bits { o: Vec<u8>, acc: u64, n: u32 }
impl Bits {
    fn put(&mut self, v: u32, n: u32) { self.acc |= (v as u64) << self.n; self.n += n; while self.n >= 8 { self.o.push(self.acc as u8); self.acc >>= 8; self.n -= 8 } }
    fn huff(&mut self, code: u32, n: u32) { self.put(code.reverse_bits() >> (32 - n), n) }
    fn lit(&mut self, v: u32) { match v { 0..=143 => self.huff(0x30 + v, 8), 144..=255 => self.huff(0x190 + v - 144, 9), 256..=279 => self.huff(v - 256, 7), _ => self.huff(0xC0 + v - 280, 8) } }
}
const LB: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const DB: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
/// zlib stream
pub fn deflate(d: &[u8]) -> Vec<u8> {
    let mut b = Bits { o: vec![0x78, 0x9C], acc: 0, n: 0 };
    b.put(1, 1);
    b.put(1, 2);
    let mut head = vec![-1i32; 1 << 15];
    let mut i = 0;
    while i < d.len() {
        let mut best = (0usize, 0usize);
        if i + 4 <= d.len() {
            let h = (u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]).wrapping_mul(2654435761) >> 17) as usize;
            let p = head[h];
            head[h] = i as i32;
            if p >= 0 && i - p as usize <= 32768 {
                let p = p as usize;
                let m = (d.len() - i).min(258);
                let mut l = 0;
                while l < m && d[p + l] == d[i + l] { l += 1 }
                if l >= 4 { best = (l, i - p) }
            }
        }
        if best.0 > 0 {
            let (l, dist) = best;
            let k = LB.partition_point(|x| *x as usize <= l) - 1;
            b.lit(257 + k as u32);
            let eb = if (8..28).contains(&k) { (k as u32 - 4) / 4 } else { 0 };
            b.put((l - LB[k] as usize) as u32, eb);
            let k = DB.partition_point(|x| *x as usize <= dist) - 1;
            b.huff(k as u32, 5);
            b.put((dist - DB[k] as usize) as u32, if k < 2 { 0 } else { (k as u32 - 2) / 2 });
            i += l;
        } else {
            b.lit(d[i] as u32);
            i += 1;
        }
    }
    b.lit(256);
    if b.n > 0 { b.put(0, 8 - b.n) }
    b.o.extend(adler(d).to_be_bytes());
    b.o
}
fn chunk(o: &mut Vec<u8>, t: &[u8; 4], d: &[u8]) {
    o.extend((d.len() as u32).to_be_bytes());
    let s = o.len();
    o.extend(t);
    o.extend(d);
    let c = !crc(&o[s..], !0);
    o.extend(c.to_be_bytes());
}
pub fn encode_rgb8(w: u32, h: u32, rgb: &[[u8; 3]]) -> Vec<u8> {
    let w_ = w as usize;
    let mut raw = Vec::with_capacity((w_ * 3 + 1) * h as usize);
    for y in 0..h as usize {
        // Sub/Up/Paeth chosen by minimum absolute sum
        let row: &[u8] = bytemuck::cast_slice(&rgb[y * w_..(y + 1) * w_]);
        let up: Vec<u8> = if y > 0 { bytemuck::cast_slice(&rgb[(y - 1) * w_..y * w_]).to_vec() } else { vec![0; w_ * 3] };
        let mut best: Option<(u64, u8, Vec<u8>)> = None;
        for f in [1u8, 2, 4] {
            let v: Vec<u8> = (0..row.len()).map(|i| {
                let (a, b, c) = (if i >= 3 { row[i - 3] } else { 0 }, up[i], if i >= 3 { up[i - 3] } else { 0 });
                let p = match f { 1 => a, 2 => b, _ => { let p = a as i32 + b as i32 - c as i32; let (pa, pb, pc) = ((p - a as i32).abs(), (p - b as i32).abs(), (p - c as i32).abs()); if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c } } };
                row[i].wrapping_sub(p)
            }).collect();
            let s = v.iter().map(|x| (*x as i8).unsigned_abs() as u64).sum();
            if best.as_ref().is_none_or(|b| s < b.0) { best = Some((s, f, v)) }
        }
        let (_, f, v) = best.unwrap();
        raw.push(f);
        raw.extend(v);
    }
    let mut o = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = vec![];
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]);
    chunk(&mut o, b"IHDR", &ihdr);
    chunk(&mut o, b"sRGB", &[0]);
    chunk(&mut o, b"IDAT", &deflate(&raw));
    chunk(&mut o, b"IEND", &[]);
    o
}
pub fn write_rgb8(p: &Path, w: u32, h: u32, rgb: &[[u8; 3]]) -> Result<()> {
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).ok(); }
    std::fs::write(p, encode_rgb8(w, h, rgb)).with_context(|| format!("cannot write {}", p.display()))
}
/// 8-bit RGB image assembled from tiles (contact sheets).
pub struct Sheet { pub w: u32, pub h: u32, pub px: Vec<[u8; 3]> }
impl Sheet {
    pub fn new(w: u32, h: u32) -> Sheet { Sheet { w, h, px: vec![[18; 3]; (w * h) as usize] } }
    pub fn blit(&mut self, x: u32, y: u32, w: u32, h: u32, src: &[[u8; 3]]) {
        for j in 0..h.min(self.h.saturating_sub(y)) { for i in 0..w.min(self.w.saturating_sub(x)) { self.px[((y + j) * self.w + x + i) as usize] = src[(j * w + i) as usize] } }
    }
    pub fn save(&self, p: &Path) -> Result<()> { write_rgb8(p, self.w, self.h, &self.px) }
}
