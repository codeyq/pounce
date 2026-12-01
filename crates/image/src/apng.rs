//! Animated PNG: every picture is the part that changed, deflated by whoever calls.
use std::io::{self, Seek, SeekFrom, Write};

/// zlib stream of some bytes.
pub type Deflate = dyn Fn(&[u8]) -> Vec<u8> + Send;

pub struct Encoder<W: Write + Seek> {
    out: W,
    w: usize,
    h: usize,
    clear: bool,
    deflate: Box<Deflate>,
    plays: u32,
    /// Duration of a picture in seconds.
    delay: (u16, u16),
    last: Option<Vec<u8>>,
    frames: u32,
    seq: u32,
    /// Place of the chunk that counts the pictures.
    count_at: u64,
}
pub fn crc(d: &[u8], seed: u32) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0; 256];
        let mut i = 0;
        while i < 256 {
            let (mut c, mut k) = (i as u32, 0);
            while k < 8 {
                c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
                k += 1
            }
            t[i] = c;
            i += 1
        }
        t
    };
    !d.iter().fold(!seed, |c, b| TABLE[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
}
pub fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for part in d.chunks(5552) {
        for x in part {
            a += *x as u32;
            b += a
        }
        (a, b) = (a % 65521, b % 65521)
    }
    b << 16 | a
}
fn chunk(out: &mut impl Write, name: &[u8; 4], data: &[u8]) -> io::Result<()> {
    let n = u32::try_from(data.len()).map_err(|_| io::Error::new(io::ErrorKind::FileTooLarge, "a PNG chunk ends at 4 GB"))?;
    out.write_all(&n.to_be_bytes())?;
    out.write_all(name)?;
    out.write_all(data)?;
    out.write_all(&crc(data, crc(name, 0)).to_be_bytes())
}
/// The delay of pictures at a rate: exact up to 65535.
pub fn delay(num: i32, den: i32) -> (u16, u16) {
    let (mut a, mut b) = (den.max(1) as u64, num.max(1) as u64);
    while a > 65535 || b > 65535 {
        (a, b) = (a.div_ceil(2), b.div_ceil(2))
    }
    (a as u16, b as u16)
}
/// Rows with the filter that leaves least.
fn filtered(px: &[u8], row: usize, bpp: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len() + px.len() / row.max(1) + 1);
    let zero = vec![0u8; row];
    let mut best = vec![0u8; row];
    let mut tryout = vec![0u8; row];
    for (y, r) in px.chunks_exact(row).enumerate() {
        let up = if y == 0 { &zero[..] } else { &px[(y - 1) * row..y * row] };
        let mut least = (u64::MAX, 0u8);
        for f in 0..5u8 {
            for i in 0..row {
                let (a, b, c) = (if i >= bpp { r[i - bpp] } else { 0 }, up[i], if i >= bpp { up[i - bpp] } else { 0 });
                let p = match f {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    _ => {
                        let e = a as i32 + b as i32 - c as i32;
                        let (pa, pb, pc) = ((e - a as i32).abs(), (e - b as i32).abs(), (e - c as i32).abs());
                        if pa <= pb && pa <= pc {
                            a
                        } else if pb <= pc {
                            b
                        } else {
                            c
                        }
                    }
                };
                tryout[i] = r[i].wrapping_sub(p);
            }
            let cost: u64 = tryout.iter().map(|v| (*v as i8).unsigned_abs() as u64).sum();
            if cost < least.0 {
                least = (cost, f);
                std::mem::swap(&mut best, &mut tryout);
            }
        }
        out.push(least.1);
        out.extend_from_slice(&best);
    }
    out
}
impl<W: Write + Seek> Encoder<W> {
    /// `clear`: pictures have transparent places; `plays`: 0 = for ever; `rate`: pictures a second. Colours are sRGB.
    pub fn new(mut out: W, w: u32, h: u32, clear: bool, plays: u32, rate: (i32, i32), deflate: Box<Deflate>) -> io::Result<Encoder<W>> {
        if w == 0 || h == 0 || w > 1 << 24 || h > 1 << 24 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "an animation needs a size"));
        }
        out.write_all(b"\x89PNG\r\n\x1a\n")?;
        let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, if clear { 6 } else { 2 }, 0, 0, 0]].concat();
        chunk(&mut out, b"IHDR", &head)?;
        chunk(&mut out, b"sRGB", &[0])?;
        let count_at = out.stream_position()?;
        chunk(&mut out, b"acTL", &[0; 8])?;
        Ok(Encoder { out, w: w as usize, h: h as usize, clear, deflate, plays, delay: delay(rate.0, rate.1), last: None, frames: 0, seq: 0, count_at })
    }
    /// One picture, straight RGBA.
    pub fn add(&mut self, rgba: &[u8]) -> io::Result<()> {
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
        // the first picture is the whole one: programs that know no animations show it
        if old.is_none() {
            (x0, y0, x1, y1) = (0, 0, w, h)
        } else if x1 == 0 {
            (x0, y0, x1, y1) = (0, 0, 1, 1)
        }
        let bpp = if self.clear { 4 } else { 3 };
        let (cw, ch) = (x1 - x0, y1 - y0);
        let mut part = Vec::with_capacity(cw * ch * bpp);
        for y in y0..y1 {
            for p in &px[y * w + x0..y * w + x1] {
                part.extend_from_slice(&p[..bpp])
            }
        }
        let data = (self.deflate)(&filtered(&part, cw * bpp, bpp));
        let mut head = self.seq.to_be_bytes().to_vec();
        for v in [cw, ch, x0, y0] {
            head.extend((v as u32).to_be_bytes())
        }
        head.extend([self.delay.0.to_be_bytes(), self.delay.1.to_be_bytes()].concat());
        // it stays, and replaces what is there
        head.extend([0, 0]);
        chunk(&mut self.out, b"fcTL", &head)?;
        self.seq += 1;
        if self.frames == 0 {
            chunk(&mut self.out, b"IDAT", &data)?;
        } else {
            chunk(&mut self.out, b"fdAT", &[&self.seq.to_be_bytes()[..], &data].concat())?;
            self.seq += 1;
        }
        self.frames += 1;
        self.last = Some(rgba.to_vec());
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<W> {
        chunk(&mut self.out, b"IEND", &[])?;
        let count = [self.frames.to_be_bytes(), self.plays.to_be_bytes()].concat();
        self.out.seek(SeekFrom::Start(self.count_at))?;
        chunk(&mut self.out, b"acTL", &count)?;
        self.out.seek(SeekFrom::End(0))?;
        self.out.flush()?;
        Ok(self.out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksums() {
        assert_eq!(crc(b"123456789", 0), 0xcbf4_3926);
        assert_eq!(adler(b"Wikipedia"), 0x11e6_0398);
        assert_eq!((delay(24000, 1001), delay(25, 1), delay(60000, 1001)), ((1001, 24000), (1, 25), (1001, 60000)));
    }
    #[test]
    fn chunks_are_in_order_and_counted() {
        let mut e = Encoder::new(std::io::Cursor::new(vec![]), 8, 4, false, 3, (25, 1), Box::new(|d| d.to_vec())).unwrap();
        for f in 0..3u8 {
            let p: Vec<u8> = (0..32).flat_map(|i| if i == 9 { [f, 0, 0, 255] } else { [1, 2, 3, 255] }).collect();
            e.add(&p).unwrap();
        }
        let d = e.finish().unwrap().into_inner();
        let (mut i, mut names, mut seq) = (8, vec![], vec![]);
        while i < d.len() {
            let n = u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize;
            let body = &d[i + 8..i + 8 + n];
            assert_eq!(crc(&d[i + 4..i + 8 + n], 0).to_be_bytes(), d[i + 8 + n..i + 12 + n]);
            let name = String::from_utf8_lossy(&d[i + 4..i + 8]).into_owned();
            match name.as_str() {
                "acTL" => assert_eq!(body, [0, 0, 0, 3, 0, 0, 0, 3]),
                "fcTL" | "fdAT" => seq.push(u32::from_be_bytes(body[..4].try_into().unwrap())),
                _ => {}
            }
            names.push(name);
            i += 12 + n;
        }
        assert_eq!(names, ["IHDR", "sRGB", "acTL", "fcTL", "IDAT", "fcTL", "fdAT", "fcTL", "fdAT", "IEND"]);
        assert_eq!(seq, [0, 1, 2, 3, 4]);
    }
}
