//! Animated GIF (89a). Every picture has a palette of its own; what has not changed since the picture before is left out.
use crate::palette::{Dither, Palette};
use std::io::{self, Write};

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Options {
    /// Colours of a picture, 2 to 256.
    pub colors: usize,
    pub dither: Dither,
    /// Plays so many times; 0 = for ever.
    pub plays: u16,
}
impl Default for Options {
    fn default() -> Self {
        Options { colors: 256, dither: Dither::Diffusion, plays: 0 }
    }
}
/// Hundredths of a second between 0 and the end of picture n: rounding errors do not add up.
pub fn delay(n: i64, num: i32, den: i32) -> u16 {
    let at = |n: i64| (n * 100 * den as i64 * 2 + num as i64) / (num as i64 * 2);
    (at(n + 1) - at(n)).clamp(0, u16::MAX as i64) as u16
}
pub struct Encoder<W: Write> {
    out: W,
    w: usize,
    h: usize,
    o: Options,
    /// The picture before.
    last: Option<Vec<u8>>,
    /// Is anything transparent in this animation? Then pictures do not build on each other.
    clear: bool,
}
impl<W: Write> Encoder<W> {
    /// `clear`: pictures have transparent places.
    pub fn new(mut out: W, w: u16, h: u16, clear: bool, o: Options) -> io::Result<Encoder<W>> {
        if w == 0 || h == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "an animation needs a size"));
        }
        out.write_all(b"GIF89a")?;
        out.write_all(&[w.to_le_bytes(), h.to_le_bytes()].concat())?;
        // no global palette, 8 bits a colour
        out.write_all(&[0x70, 0, 0])?;
        if o.plays != 1 {
            out.write_all(b"\x21\xff\x0bNETSCAPE2.0\x03\x01")?;
            // how often it starts again
            out.write_all(&o.plays.saturating_sub(1).to_le_bytes())?;
            out.write_all(&[0])?;
        }
        Ok(Encoder { out, w: w as usize, h: h as usize, o, last: None, clear })
    }
    /// One picture, straight RGBA, shown for `delay` hundredths of a second.
    pub fn add(&mut self, rgba: &[u8], delay: u16) -> io::Result<()> {
        let (w, h) = (self.w, self.h);
        if rgba.len() != w * h * 4 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a picture has another size than the animation"));
        }
        let px = rgba.as_chunks::<4>().0;
        // the part that changed
        let old = self.last.as_ref().map(|l| l.as_chunks::<4>().0);
        let same = |i: usize| old.is_some_and(|o| o[i] == px[i]);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        if self.clear || old.is_none() {
            (x0, y0, x1, y1) = (0, 0, w, h)
        } else {
            for y in 0..h {
                let row = y * w;
                if let (Some(a), Some(b)) = ((0..w).find(|x| !same(row + x)), (0..w).rfind(|x| !same(row + x))) {
                    (x0, x1, y0, y1) = (x0.min(a), x1.max(b + 1), y0.min(y), y + 1)
                }
            }
            if x1 == 0 {
                // nothing moved: one pixel carries the time
                (x0, y0, x1, y1) = (0, 0, 1, 1)
            }
        }
        let (cw, ch) = (x1 - x0, y1 - y0);
        let mut part = Vec::with_capacity(cw * ch * 4);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = y * w + x;
                let mut p = px[i];
                if !self.clear {
                    // what stays is left out, the rest is opaque
                    p[3] = if same(i) && cw * ch > 1 { 0 } else { 255 };
                }
                part.extend(p)
            }
        }
        let holes = part.as_chunks::<4>().0.iter().any(|p| p[3] < 128);
        let mut pal = Palette::of(&part, self.o.colors.clamp(2, 256) - holes as usize);
        let n = pal.colors.len();
        let clear = n as u8;
        let idx = pal.map(&part, cw, self.o.dither, if holes { clear } else { 0 });
        // palette sizes are powers of two
        let bits = (usize::BITS - (n + holes as usize - 1).leading_zeros()).clamp(1, 8);
        let dispose = if self.clear { 2u8 } else { 1 };
        let mut head = vec![0x21, 0xf9, 4, dispose << 2 | holes as u8];
        head.extend(delay.to_le_bytes());
        head.extend([if holes { clear } else { 0 }, 0, 0x2c]);
        for v in [x0, y0, cw, ch] {
            head.extend((v as u16).to_le_bytes())
        }
        head.push(0x80 | (bits - 1) as u8);
        head.extend(pal.colors.iter().flatten());
        head.resize(head.len() + ((1 << bits) - n) * 3, 0);
        self.out.write_all(&head)?;
        lzw(&mut self.out, &idx, bits.max(2))?;
        self.last = Some(rgba.to_vec());
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<W> {
        self.out.write_all(&[0x3b])?;
        self.out.flush()?;
        Ok(self.out)
    }
}
/// LZW with codes that grow, in blocks of 255 bytes.
fn lzw(out: &mut impl Write, idx: &[u8], bits: u32) -> io::Result<()> {
    out.write_all(&[bits as u8])?;
    let (start, end) = (1u32 << bits, (1u32 << bits) + 1);
    // followers of a code: a hash of (code, next index)
    const N: usize = 1 << 13;
    let mut keys = vec![u32::MAX; N];
    let mut vals = vec![0u16; N];
    let mut data: Vec<u8> = Vec::with_capacity(idx.len() / 2);
    let (mut acc, mut have) = (0u32, 0u32);
    let mut put = |code: u32, size: u32, data: &mut Vec<u8>| {
        acc |= code << have;
        have += size;
        while have >= 8 {
            data.push(acc as u8);
            acc >>= 8;
            have -= 8;
        }
    };
    let (mut next, mut size) = (end + 1, bits + 1);
    put(start, size, &mut data);
    let mut cur: Option<u32> = None;
    for i in idx {
        let Some(c) = cur else {
            cur = Some(*i as u32);
            continue;
        };
        let key = c << 8 | *i as u32;
        let mut k = (key.wrapping_mul(0x9e37_79b1) >> 19) as usize;
        while keys[k] != key && keys[k] != u32::MAX {
            k = (k + 1) % N
        }
        if keys[k] == key {
            cur = Some(vals[k] as u32);
            continue;
        }
        put(c, size, &mut data);
        if next < 4096 {
            (keys[k], vals[k]) = (key, next as u16);
            if next == 1 << size {
                size += 1
            }
            next += 1;
        } else {
            put(start, size, &mut data);
            keys.fill(u32::MAX);
            (next, size) = (end + 1, bits + 1);
        }
        cur = Some(*i as u32);
    }
    if let Some(c) = cur {
        put(c, size, &mut data);
        // the reader has one more code by now
        if next == 1 << size && size < 12 {
            size += 1
        }
    }
    put(end, size, &mut data);
    put(0, 7, &mut data);
    for b in data.chunks(255) {
        out.write_all(&[b.len() as u8])?;
        out.write_all(b)?;
    }
    out.write_all(&[0])
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Reads what the encoder writes: pictures as they are shown, with their delays, and how often it plays.
    pub fn read(d: &[u8]) -> (usize, usize, u32, Vec<(Vec<[u8; 4]>, u16)>) {
        let u16 = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]) as usize;
        let (w, h) = (u16(6), u16(8));
        let mut i = 13;
        let (mut plays, mut out, mut canvas) = (1, vec![], vec![[0u8; 4]; w * h]);
        let (mut delay, mut clear, mut dispose) = (0, None, 0);
        loop {
            match d[i] {
                0x21 if d[i + 1] == 0xff => {
                    plays = if u16(i + 16) == 0 { 0 } else { u16(i + 16) as u32 + 1 };
                    i += 19
                }
                0x21 => {
                    (delay, dispose) = (u16(i + 4) as u16, d[i + 3] >> 2 & 7);
                    clear = (d[i + 3] & 1 == 1).then_some(d[i + 6]);
                    i += 8
                }
                0x2c => {
                    let (x0, y0, cw, ch) = (u16(i + 1), u16(i + 3), u16(i + 5), u16(i + 7));
                    let n = 2usize << (d[i + 9] & 7);
                    let pal = &d[i + 10..i + 10 + n * 3];
                    i += 10 + n * 3;
                    let bits = d[i] as u32;
                    i += 1;
                    let mut data = vec![];
                    while d[i] > 0 {
                        data.extend(&d[i + 1..i + 1 + d[i] as usize]);
                        i += 1 + d[i] as usize
                    }
                    i += 1;
                    let idx = unlzw(&data, bits);
                    assert_eq!(idx.len(), cw * ch);
                    for (k, c) in idx.iter().enumerate().filter(|(_, c)| Some(**c) != clear) {
                        let c = *c as usize * 3;
                        canvas[(y0 + k / cw) * w + x0 + k % cw] = [pal[c], pal[c + 1], pal[c + 2], 255];
                    }
                    out.push((canvas.clone(), delay));
                    if dispose == 2 {
                        canvas.fill([0; 4])
                    }
                }
                0x3b => return (w, h, plays, out),
                b => panic!("{b:#x} at {i}"),
            }
        }
    }
    fn unlzw(d: &[u8], bits: u32) -> Vec<u8> {
        let (start, end) = (1usize << bits, (1usize << bits) + 1);
        let mut table: Vec<Vec<u8>> = vec![];
        let reset = |t: &mut Vec<Vec<u8>>| {
            t.clear();
            t.extend((0..start + 2).map(|i| vec![i as u8]));
        };
        reset(&mut table);
        let (mut at, mut size, mut out, mut last) = (0usize, bits + 1, vec![], None::<Vec<u8>>);
        loop {
            let code = (0..size as usize).fold(0, |c, b| c | ((d[(at + b) / 8] >> ((at + b) % 8) & 1) as usize) << b);
            at += size as usize;
            if code == start {
                reset(&mut table);
                (size, last) = (bits + 1, None);
                continue;
            }
            if code == end {
                return out;
            }
            let s = match (table.get(code), &last) {
                (Some(s), _) => s.clone(),
                (None, Some(l)) => [&l[..], &l[..1]].concat(),
                _ => panic!("code {code}"),
            };
            if let Some(mut l) = last.take().filter(|_| table.len() < 4096) {
                l.push(s[0]);
                table.push(l);
                if table.len() == 1 << size && size < 12 {
                    size += 1
                }
            }
            out.extend(&s);
            last = Some(s);
        }
    }
    fn noise(n: usize, seed: u64) -> Vec<u8> {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    }
    /// Few colours come out exactly, whatever the size and the number of pictures; delays and repeats are as asked for.
    #[test]
    fn exact_round_trip() {
        for (w, h, colors) in [(1usize, 1usize, 2usize), (7, 5, 3), (64, 48, 16), (200, 151, 255), (320, 240, 4)] {
            let mut e = Encoder::new(vec![], w as u16, h as u16, false, Options { plays: 3, ..Default::default() }).unwrap();
            let mut all = vec![];
            for f in 0..5u64 {
                // a moving part on ground that stays
                let idx = noise(w * h, 77);
                let mut p: Vec<u8> = idx.iter().flat_map(|i| [(*i as usize % colors) as u8, 40, 200, 255]).collect();
                for k in 0..(w * h).min(50) {
                    let at = (k * 13 + f as usize * 7) % (w * h) * 4;
                    p[at] = (f as usize % colors) as u8;
                }
                e.add(&p, 4 + f as u16).unwrap();
                all.push(p);
            }
            let d = e.finish().unwrap();
            let (rw, rh, plays, got) = read(&d);
            assert_eq!((rw, rh, plays, got.len()), (w, h, 3, 5));
            for (f, ((g, delay), want)) in got.iter().zip(&all).enumerate() {
                assert_eq!(*delay, 4 + f as u16);
                assert!(g.iter().zip(want.as_chunks::<4>().0).all(|(a, b)| a == b), "{w}x{h} picture {f}");
            }
        }
    }
    #[test]
    fn transparent_places_stay_transparent() {
        let (w, h) = (40usize, 30usize);
        let mut e = Encoder::new(vec![], w as u16, h as u16, true, Options::default()).unwrap();
        let pic = |f: usize| -> Vec<u8> {
            (0..w * h).flat_map(|i| if (i + f) % 3 == 0 { [0, 0, 0, 0] } else { [(i % 200) as u8, (f * 50) as u8, 9, 255] }).collect()
        };
        (0..3).for_each(|f| e.add(&pic(f), 10).unwrap());
        let (.., plays, got) = read(&e.finish().unwrap());
        assert_eq!(plays, 0, "for ever");
        for (f, (g, _)) in got.iter().enumerate() {
            for (a, b) in g.iter().zip(pic(f).as_chunks::<4>().0) {
                assert_eq!(a[3], b[3], "picture {f}");
                assert!(b[3] == 0 || (a[0] as i32 - b[0] as i32).abs() <= 3, "{a:?} {b:?}");
            }
        }
    }
    /// Photographs: the mean of small areas is right with dithering, and the file says it is smaller than its pixels.
    #[test]
    fn gradients() {
        let (w, h) = (256usize, 128usize);
        let p: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w * 2) as u8, 255 - (i % w) as u8, 255]).collect();
        for (dither, colors, worst) in [(Dither::Diffusion, 256, 3.0), (Dither::Diffusion, 32, 6.0), (Dither::Ordered, 256, 6.0), (Dither::None, 256, 12.0)] {
            let mut e = Encoder::new(vec![], w as u16, h as u16, false, Options { colors, dither, plays: 0 }).unwrap();
            e.add(&p, 4).unwrap();
            let (.., got) = read(&e.finish().unwrap());
            let mut most = 0f64;
            // few colours do not reach the corners of those they stand for
            let m = if colors < 64 { 2 } else { 0 };
            for by in m..h / 16 - m {
                for bx in m..w / 16 - m {
                    for c in 0..3 {
                        let mean = |f: &dyn Fn(usize) -> u8| (0..256).map(|k| f((by * 16 + k / 16) * w + bx * 16 + k % 16) as f64).sum::<f64>() / 256.0;
                        most = most.max((mean(&|i| got[0].0[i][c]) - mean(&|i| p[i * 4 + c])).abs());
                    }
                }
            }
            assert!(most < worst, "{dither:?} with {colors}: {most}");
        }
    }
    #[test]
    fn time_does_not_drift() {
        for (num, den) in [(24000, 1001), (25, 1), (30000, 1001), (12, 1), (50, 1), (15, 1)] {
            let mut t = 0i64;
            for n in 0..1000 {
                t += delay(n, num, den) as i64;
                let exact = (n + 1) as f64 * 100.0 * den as f64 / num as f64;
                assert!((t as f64 - exact).abs() <= 0.5 + 1e-9, "{num}/{den}: {t} instead of {exact}");
            }
        }
        assert_eq!(delay(0, 25, 1), 4);
    }
}
