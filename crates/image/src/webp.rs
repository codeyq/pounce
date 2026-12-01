//! Animated WebP, lossless (VP8L): subtract-green and predictor transforms, backward references, one set of prefix codes a picture.
use std::io::{self, Seek, SeekFrom, Write};

/// Milliseconds between 0 and the end of picture n: rounding errors do not add up.
pub fn delay(n: i64, num: i32, den: i32) -> u32 {
    let at = |n: i64| (n * 1000 * den as i64 * 2 + num as i64) / (num as i64 * 2);
    (at(n + 1) - at(n)).clamp(0, 0xff_ffff) as u32
}
pub struct Encoder<W: Write + Seek> {
    out: W,
    w: usize,
    h: usize,
    last: Option<Vec<u8>>,
    clear: bool,
}
impl<W: Write + Seek> Encoder<W> {
    /// `clear`: pictures have transparent places. `plays`: 0 = for ever.
    pub fn new(mut out: W, w: u32, h: u32, clear: bool, plays: u16) -> io::Result<Encoder<W>> {
        if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "WebP pictures have 1 to 16384 pixels a side"));
        }
        out.write_all(b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0")?;
        // an animation, with transparency: opaque ones leave out what has not changed
        out.write_all(&[0x12, 0, 0, 0])?;
        out.write_all(&[u24(w - 1), u24(h - 1)].concat())?;
        out.write_all(b"ANIM\x06\0\0\0\0\0\0\0")?;
        out.write_all(&plays.to_le_bytes())?;
        Ok(Encoder { out, w: w as usize, h: h as usize, last: None, clear })
    }
    /// One picture, straight RGBA, shown for `ms` milliseconds.
    pub fn add(&mut self, rgba: &[u8], ms: u32) -> io::Result<()> {
        let (w, h) = (self.w, self.h);
        if rgba.len() != w * h * 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a picture has another size than the animation"));
        }
        let px = rgba.as_chunks::<4>().0;
        let old = self.last.as_ref().map(|l| l.as_chunks::<4>().0);
        let same = |i: usize| old.is_some_and(|o| o[i] == px[i]);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for y in 0..h {
            let row = y * w;
            if let (Some(a), Some(b)) = ((0..w).find(|x| !same(row + x)), (0..w).rfind(|x| !same(row + x))) {
                (x0, x1, y0, y1) = (x0.min(a), x1.max(b + 1), y0.min(y), y + 1)
            }
        }
        if x1 == 0 {
            (x0, y0, x1, y1) = (0, 0, 1, 1)
        }
        // places are even
        (x0, y0) = (x0 & !1, y0 & !1);
        let (cw, ch) = (x1 - x0, y1 - y0);
        // transparent animations replace what was there; opaque ones are blended over it, with holes where nothing changed
        let blend = !self.clear && old.is_some();
        let mut part: Vec<u32> = Vec::with_capacity(cw * ch);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * w + x;
                let p = px[i];
                let a = if self.clear { p[3] } else { 255 };
                let hole = if self.clear { a == 0 } else { blend && same(i) };
                part.push(if hole { 0 } else { (a as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32 })
            }
        }
        let data = vp8l(&part, cw, ch);
        let pad = data.len() % 2;
        let mut head = b"ANMF".to_vec();
        head.extend((16 + 8 + (data.len() + pad) as u32).to_le_bytes());
        for v in [x0 as u32 / 2, y0 as u32 / 2, cw as u32 - 1, ch as u32 - 1, ms.min(0xff_ffff)] {
            head.extend(u24(v))
        }
        head.push(if blend { 0 } else { 2 });
        head.extend(b"VP8L");
        head.extend((data.len() as u32).to_le_bytes());
        self.out.write_all(&head)?;
        self.out.write_all(&data)?;
        self.out.write_all(&[0][..pad])?;
        self.last = Some(rgba.to_vec());
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<W> {
        let n = self.out.stream_position()?;
        let size = u32::try_from(n - 8).map_err(|_| io::Error::new(io::ErrorKind::FileTooLarge, "WebP files end at 4 GB"))?;
        self.out.seek(SeekFrom::Start(4))?;
        self.out.write_all(&size.to_le_bytes())?;
        self.out.seek(SeekFrom::End(0))?;
        self.out.flush()?;
        Ok(self.out)
    }
}
fn u24(v: u32) -> [u8; 3] {
    let b = v.to_le_bytes();
    [b[0], b[1], b[2]]
}
/// A single lossless picture as a file.
pub fn still(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let px: Vec<u32> = rgba.as_chunks::<4>().0.iter().map(|p| (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect();
    let data = vp8l(&px, w as usize, h as usize);
    let pad = data.len() % 2;
    let mut out = b"RIFF".to_vec();
    out.extend((12 + (data.len() + pad) as u32).to_le_bytes());
    out.extend(b"WEBPVP8L");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(&data);
    out.resize(out.len() + pad, 0);
    out
}

// ------------------------------------------------------------------ bits
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Bits {
    /// The lowest `n` bits of v (at most 32).
    fn put(&mut self, v: u32, n: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    fn done(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8)
        }
        self.out
    }
}
/// A canonical prefix code; symbols that stand alone need no bits.
struct Code {
    len: Vec<u8>,
    bits: Vec<u16>,
}
impl Code {
    fn of(freq: &[u32], limit: u8) -> Code {
        let len = lengths(freq, limit);
        let mut bits = vec![0u16; len.len()];
        let mut next = [0u32; 17];
        let mut count = [0u32; 17];
        len.iter().for_each(|l| count[*l as usize] += 1);
        count[0] = 0;
        for i in 1..17 {
            next[i] = (next[i - 1] + count[i - 1]) << 1
        }
        for (b, l) in bits.iter_mut().zip(&len).filter(|(_, l)| **l > 0) {
            *b = ((next[*l as usize] as u16).reverse_bits()) >> (16 - *l as u32);
            next[*l as usize] += 1;
        }
        Code { len, bits }
    }
    fn put(&self, b: &mut Bits, s: usize) {
        b.put(self.bits[s] as u32, self.len[s] as u32)
    }
    /// Writes the code itself. A code of one symbol is written in short and then takes no bits.
    fn write(&mut self, b: &mut Bits) {
        let used: Vec<usize> = (0..self.len.len()).filter(|i| self.len[*i] > 0).collect();
        if used.len() <= 1 && used.first().is_none_or(|s| *s < 256) {
            let s = used.first().copied().unwrap_or(0) as u32;
            b.put(1, 1);
            b.put(0, 1);
            b.put((s > 1) as u32, 1);
            b.put(s, if s > 1 { 8 } else { 1 });
            if let Some(s) = used.first() {
                (self.len[*s], self.bits[*s]) = (0, 0)
            }
            return;
        }
        b.put(0, 1);
        // lengths as runs: (symbol, extra value, extra bits)
        let mut runs: Vec<(usize, u32, u32)> = vec![];
        let (mut i, mut last) = (0, 8u8);
        while i < self.len.len() {
            let l = self.len[i];
            let n = self.len[i..].iter().take_while(|x| **x == l).count();
            i += n;
            let mut n = n;
            if l == 0 {
                while n >= 11 {
                    let k = n.min(138);
                    runs.push((18, k as u32 - 11, 7));
                    n -= k
                }
                if n >= 3 {
                    runs.push((17, n as u32 - 3, 3));
                    n = 0
                }
            } else {
                if l != last {
                    runs.push((l as usize, 0, 0));
                    (n, last) = (n - 1, l)
                }
                while n >= 3 {
                    let k = n.min(6);
                    runs.push((16, k as u32 - 3, 2));
                    n -= k
                }
            }
            runs.extend(std::iter::repeat_n((l as usize, 0, 0), n));
        }
        let mut freq = [0u32; 19];
        runs.iter().for_each(|r| freq[r.0] += 1);
        let code = Code::of(&freq, 7);
        const ORDER: [usize; 19] = [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let n = (4..=19).rev().find(|n| code.len[ORDER[n - 1]] > 0).unwrap_or(4);
        b.put(n as u32 - 4, 4);
        ORDER[..n].iter().for_each(|s| b.put(code.len[*s] as u32, 3));
        // all lengths are written
        b.put(0, 1);
        let alone = code.len.iter().filter(|l| **l > 0).count() == 1;
        for (s, v, n) in runs {
            if !alone {
                code.put(b, s)
            }
            b.put(v, n)
        }
    }
}
/// Code lengths for frequencies, at most `limit` bits (package by merging; lengths that are too long are traded for shorter ones).
fn lengths(freq: &[u32], limit: u8) -> Vec<u8> {
    let mut len = vec![0u8; freq.len()];
    let mut used: Vec<usize> = (0..freq.len()).filter(|i| freq[*i] > 0).collect();
    if used.len() <= 1 {
        used.iter().for_each(|i| len[*i] = 1);
        return len;
    }
    used.sort_by_key(|i| (freq[*i], *i));
    // two queues: leaves by frequency, and the nodes made of them, which come out sorted
    let n = used.len();
    let mut weight: Vec<u64> = used.iter().map(|i| freq[*i] as u64).collect();
    let mut up = vec![0usize; 2 * n - 1];
    let (mut a, mut b) = (0, n);
    for k in n..2 * n - 1 {
        let mut take = || {
            if a < n && (b >= k || weight[a] <= weight[b]) {
                a += 1;
                a - 1
            } else {
                b += 1;
                b - 1
            }
        };
        let (x, y) = (take(), take());
        (up[x], up[y]) = (k, k);
        weight.push(weight[x] + weight[y]);
    }
    let mut depth = vec![0u32; 2 * n - 1];
    for k in (0..2 * n - 2).rev() {
        depth[k] = depth[up[k]] + 1
    }
    let mut count = [0u64; 64];
    depth[..n].iter().for_each(|d| count[(*d).min(limit as u32) as usize] += 1);
    // Kraft: what was cut off is paid for by making short codes longer
    let l = limit as usize;
    let mut sum: u64 = (1..=l).map(|i| count[i] << (l - i)).sum();
    while sum > 1 << l {
        let i = (1..l).rev().find(|i| count[*i] > 0).unwrap_or(1);
        count[i] -= 1;
        count[i + 1] += 1;
        sum -= 1 << (l - i - 1);
    }
    let mut it = used.iter();
    for i in (1..=l).rev() {
        it.by_ref().take(count[i] as usize).for_each(|s| len[*s] = i as u8)
    }
    len
}

// ------------------------------------------------------------------ pictures
#[cfg(test)]
fn add(a: u32, b: u32) -> u32 {
    (a & 0x00ff_00ff).wrapping_add(b & 0x00ff_00ff) & 0x00ff_00ff | (a & 0xff00_ff00).wrapping_add(b & 0xff00_ff00) & 0xff00_ff00
}
fn sub(a: u32, b: u32) -> u32 {
    (a & 0x00ff_00ff | 0x0100_0100).wrapping_sub(b & 0x00ff_00ff) & 0x00ff_00ff
        | ((a >> 8 & 0x00ff_00ff | 0x0100_0100).wrapping_sub(b >> 8 & 0x00ff_00ff) & 0x00ff_00ff) << 8
}
fn avg(a: u32, b: u32) -> u32 {
    (((a ^ b) & 0xfefe_fefe) >> 1).wrapping_add(a & b)
}
fn each(f: impl Fn(u32) -> i32) -> u32 {
    (0..4).fold(0, |v, i| v | (f(i * 8).clamp(0, 255) as u32) << (i * 8))
}
fn at(p: u32, s: u32) -> i32 {
    (p >> s & 255) as i32
}
/// One of the fourteen predictions from left, top, top right and top left.
fn predict(mode: u8, l: u32, t: u32, tr: u32, tl: u32) -> u32 {
    match mode {
        0 => 0xff00_0000,
        1 => l,
        2 => t,
        3 => tr,
        4 => tl,
        5 => avg(avg(l, tr), t),
        6 => avg(l, tl),
        7 => avg(l, t),
        8 => avg(tl, t),
        9 => avg(t, tr),
        10 => avg(avg(l, tl), avg(t, tr)),
        11 => {
            let d = |a: u32, b: u32| (0..4).map(|i| (at(a, i * 8) - at(b, i * 8)).abs()).sum::<i32>();
            // nearer to the top or to the left neighbour of what the gradient says
            if d(t, tl) < d(l, tl) { l } else { t }
        }
        12 => each(|s| at(l, s) + at(t, s) - at(tl, s)),
        _ => {
            let a = avg(l, t);
            each(|s| at(a, s) + (at(a, s) - at(tl, s)) / 2)
        }
    }
}
/// Blocks of 1 << BLOCK pixels share a prediction.
const BLOCK: u32 = 4;
fn transform(px: &[u32], w: usize, h: usize) -> (Vec<u32>, Vec<u8>) {
    let (bw, bh) = (w.div_ceil(1 << BLOCK), h.div_ceil(1 << BLOCK));
    let mut modes = vec![0u8; bw * bh];
    let mut res = vec![0u32; px.len()];
    let around = |x: usize, y: usize| {
        let i = y * w + x;
        // right of the last column lies the first pixel of this row
        (px[i - 1], px[i - w], px[i - w + 1], px[i - w - 1])
    };
    for by in 0..bh {
        for bx in 0..bw {
            let (x0, y0) = ((bx << BLOCK).max(1), (by << BLOCK).max(1));
            let (x1, y1) = (((bx + 1) << BLOCK).min(w), ((by + 1) << BLOCK).min(h));
            let mut best = (u64::MAX, 0);
            for mode in 0..14u8 {
                let mut cost = 0u64;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let (l, t, tr, tl) = around(x, y);
                        let r = sub(px[y * w + x], predict(mode, l, t, tr, tl));
                        cost += (0..4).map(|i| (at(r, i * 8) as u8 as i8).unsigned_abs() as u64).sum::<u64>();
                    }
                    if cost >= best.0 {
                        break;
                    }
                }
                if cost < best.0 {
                    best = (cost, mode)
                }
            }
            modes[by * bw + bx] = best.1;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let p = match (x, y) {
                (0, 0) => 0xff00_0000,
                (_, 0) => px[i - 1],
                (0, _) => px[i - w],
                _ => {
                    let (l, t, tr, tl) = around(x, y);
                    predict(modes[(y >> BLOCK) * bw + (x >> BLOCK)], l, t, tr, tl)
                }
            };
            res[i] = sub(px[i], p);
        }
    }
    (res, modes)
}
/// Green taken out of red and blue.
fn no_green(p: u32) -> u32 {
    let g = p >> 8 & 255;
    p & 0xff00_ff00 | ((p >> 16 & 255).wrapping_sub(g) & 255) << 16 | (p & 255).wrapping_sub(g) & 255
}
enum Token {
    Pixel(u32),
    /// Length and distance.
    Copy(u32, u32),
}
/// (prefix, extra bits, their number) of a length or distance code (from 1).
fn prefix(v: u32) -> (usize, u32, u32) {
    let v = v - 1;
    if v < 4 {
        return (v as usize, 0, 0);
    }
    let high = 31 - v.leading_zeros();
    let second = v >> (high - 1) & 1;
    (2 * high as usize + second as usize, v & ((1 << (high - 1)) - 1), high - 1)
}
/// The code for a distance: the pixel above and the one to the left are near, everything else is counted.
fn distance(d: u32, w: usize) -> u32 {
    match d {
        1 => 2,
        d if d as usize == w => 1,
        d => d + 120,
    }
}
fn tokens(px: &[u32]) -> Vec<Token> {
    const HASH: u32 = 15;
    const DEPTH: usize = 24;
    const LONGEST: usize = 4096;
    const WINDOW: usize = (1 << 20) - 120;
    let mut head = vec![u32::MAX; 1 << HASH];
    let mut prev = vec![u32::MAX; px.len()];
    let key = |i: usize| ((px[i].wrapping_mul(0x9e37_79b1) ^ px[i + 1].wrapping_mul(0x85eb_ca6b)).wrapping_mul(0xc2b2_ae35) >> (32 - HASH)) as usize;
    let mut out = vec![];
    let mut i = 0;
    while i < px.len() {
        let mut best = (0usize, 0usize);
        if i + 2 < px.len() {
            let most = LONGEST.min(px.len() - i);
            let (mut c, mut n) = (head[key(i)], 0);
            while c != u32::MAX && n < DEPTH && i - c as usize <= WINDOW {
                let j = c as usize;
                if best.0 == 0 || px.get(j + best.0) == px.get(i + best.0) {
                    let len = (0..most).take_while(|k| px[j + k] == px[i + k]).count();
                    if len > best.0 {
                        best = (len, i - j)
                    }
                    if len == most {
                        break;
                    }
                }
                c = prev[j];
                n += 1;
            }
        }
        let len = if best.0 >= 3 { best.0 } else { 1 };
        out.push(if len > 1 { Token::Copy(len as u32, best.1 as u32) } else { Token::Pixel(px[i]) });
        // every place is known to those that follow; inside long runs a few are enough
        for k in i..(i + len).min(px.len().saturating_sub(1)) {
            if k - i < 64 || k + 64 > i + len || k % 8 == 0 {
                let h = key(k);
                prev[k] = head[h];
                head[h] = k as u32;
            }
        }
        i += len;
    }
    out
}
/// Pixels with their prefix codes. `main`: says as well that there is one set of codes.
fn image(b: &mut Bits, px: &[u32], w: usize, main: bool) {
    let t = tokens(px);
    let mut freq = [vec![0u32; 280], vec![0; 256], vec![0; 256], vec![0; 256], vec![0; 40]];
    for x in &t {
        match x {
            Token::Pixel(p) => {
                for (f, s) in [(0, 8), (1, 16), (2, 0), (3, 24)] {
                    freq[f][at(*p, s) as usize] += 1
                }
            }
            Token::Copy(n, d) => {
                freq[0][256 + prefix(*n).0] += 1;
                freq[4][prefix(distance(*d, w)).0] += 1;
            }
        }
    }
    // no colour cache; one set of codes
    b.put(0, 1);
    if main {
        b.put(0, 1);
    }
    let mut codes = freq.map(|f| Code::of(&f, 15));
    codes.iter_mut().for_each(|c| c.write(b));
    for x in t {
        match x {
            Token::Pixel(p) => {
                for (f, s) in [(0, 8), (1, 16), (2, 0), (3, 24)] {
                    codes[f].put(b, at(p, s) as usize)
                }
            }
            Token::Copy(n, d) => {
                for (f, base, v) in [(0, 256, n), (4, 0, distance(d, w))] {
                    let (s, extra, bits) = prefix(v);
                    codes[f].put(b, base + s);
                    b.put(extra, bits);
                }
            }
        }
    }
}
/// The lossless bit stream of a picture (ARGB).
fn vp8l(px: &[u32], w: usize, h: usize) -> Vec<u8> {
    let mut b = Bits::default();
    b.put(0x2f, 8);
    b.put(w as u32 - 1, 14);
    b.put(h as u32 - 1, 14);
    b.put(px.iter().any(|p| p >> 24 != 255) as u32, 1);
    b.put(0, 3);
    let green: Vec<u32> = px.iter().map(|p| no_green(*p)).collect();
    // present, subtract green
    b.put(1, 1);
    b.put(2, 2);
    if w > 1 && h > 1 {
        let (res, modes) = transform(&green, w, h);
        b.put(1, 1);
        b.put(0, 2);
        b.put(BLOCK - 2, 3);
        let m: Vec<u32> = modes.iter().map(|m| 0xff00_0000 | (*m as u32) << 8).collect();
        image(&mut b, &m, w.div_ceil(1 << BLOCK), false);
        b.put(0, 1);
        image(&mut b, &res, w, true);
    } else {
        b.put(0, 1);
        image(&mut b, &green, w, true);
    }
    b.done()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arithmetic_of_packed_pixels() {
        let mut x = 0x1234_5678u32;
        for _ in 0..10_000 {
            x = x.wrapping_mul(0x9e37_79b1).wrapping_add(0x7f4a_7c15);
            let y = x.rotate_left(11) ^ 0x55aa_1234;
            let by = |f: &dyn Fn(u8, u8) -> u8| (0..4).fold(0u32, |v, i| v | (f((x >> (i * 8)) as u8, (y >> (i * 8)) as u8) as u32) << (i * 8));
            assert_eq!(sub(x, y), by(&|a, b| a.wrapping_sub(b)), "{x:08x} {y:08x}");
            assert_eq!(add(x, y), by(&|a, b| a.wrapping_add(b)));
            assert_eq!(avg(x, y), by(&|a, b| ((a as u32 + b as u32) / 2) as u8));
        }
    }
    #[test]
    fn code_lengths_fill_the_tree() {
        let mut x = 7u32;
        for n in [2usize, 3, 17, 40, 256, 280] {
            for limit in [7u8, 15] {
                if n > 1 << limit {
                    continue;
                }
                for skew in 0..4 {
                    let f: Vec<u32> = (0..n)
                        .map(|i| {
                            x = x.wrapping_mul(0x9e37_79b1).wrapping_add(1);
                            match skew {
                                0 => x >> 20,
                                // as uneven as it gets
                                1 => 1u32 << (i % 31),
                                2 => (i == 3 || i == 5) as u32,
                                _ => 1,
                            }
                        })
                        .collect();
                    let l = lengths(&f, limit);
                    let used = f.iter().filter(|f| **f > 0).count();
                    assert!(l.iter().zip(&f).all(|(l, f)| (*l > 0) == (*f > 0) && *l <= limit));
                    let kraft: u64 = l.iter().filter(|l| **l > 0).map(|l| 1u64 << (limit - l)).sum();
                    assert!(used < 2 || kraft <= 1 << limit, "{n} {limit} {skew}: {kraft}");
                }
            }
        }
    }
    #[test]
    fn prefixes() {
        for v in 1..5000u32 {
            let (p, e, n) = prefix(v);
            let back = if p < 4 { p as u32 + 1 } else { ((2 + (p as u32 & 1)) << n) + e + 1 };
            assert_eq!(back, v);
        }
        assert_eq!(prefix(4096).0, 23, "the longest copy is in the alphabet");
        assert_eq!(prefix(1 << 20).0, 39, "so is the farthest");
    }
    /// What others read: needs dwebp (skipped without it).
    #[test]
    fn others_read_it() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/image");
        std::fs::create_dir_all(&dir).unwrap();
        let dwebp = |d: &[u8], name: &str| -> Option<Vec<u8>> {
            let (f, o) = (dir.join(format!("{name}.webp")), dir.join(format!("{name}.pam")));
            std::fs::write(&f, d).unwrap();
            let r = std::process::Command::new("dwebp").arg("-quiet").arg("-pam").arg(&f).arg("-o").arg(&o).output().ok()?;
            assert!(r.status.success(), "{name}: {}", String::from_utf8_lossy(&r.stderr));
            let d = std::fs::read(&o).unwrap();
            let at = d.windows(7).position(|w| w == b"ENDHDR\n").unwrap() + 7;
            Some(d[at..].to_vec())
        };
        let mut x = 99u32;
        let mut rnd = || {
            x = x.wrapping_mul(0x9e37_79b1).wrapping_add(0x7f4a_7c15);
            (x >> 16) as u8
        };
        let mut read = 0;
        for (w, h) in [(1usize, 1usize), (2, 1), (1, 9), (17, 16), (64, 64), (333, 101)] {
            for kind in 0..5 {
                let p: Vec<u8> = (0..w * h)
                    .flat_map(|i| {
                        let (cx, cy) = (i % w, i / w);
                        match kind {
                            0 => [0, 0, 0, 255],
                            1 => [rnd(), rnd(), rnd(), 255],
                            2 => [(cx * 2) as u8, (cy * 3) as u8, (cx + cy) as u8, 255],
                            3 => [if cx / 8 % 2 == cy / 8 % 2 { 255 } else { 3 }, 77, (cy / 16) as u8, 255],
                            _ => {
                                let a = (cx * 7 + cy) as u8;
                                if a == 0 { [0; 4] } else { [rnd() / 8, cx as u8, 9, a] }
                            }
                        }
                    })
                    .collect();
                let Some(got) = dwebp(&still(&p, w as u32, h as u32), &format!("s{w}x{h}-{kind}")) else {
                    eprintln!("dwebp not found: skipped");
                    return;
                };
                assert!(got == p, "{w}x{h} kind {kind}");
                read += 1;
            }
        }
        assert_eq!(read, 30);
    }
}
