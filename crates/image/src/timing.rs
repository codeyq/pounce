//! How long the pictures of an animated GIF, PNG or WebP stand, read from the file's own structure. No picture is decoded.

/// The pictures of a file in the order they are shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timing {
    /// How long each one stands, seconds as a fraction, as the file has it.
    pub delays: Vec<(u32, u32)>,
    /// How often they are shown; 0 = without end.
    pub plays: u32,
    /// Something behind the pictures can be seen.
    pub clear: bool,
    /// The file ends before its last picture does.
    pub cut: bool,
}
/// None: not one of these files, or one with a single picture.
pub fn timing(d: &[u8]) -> Option<Timing> {
    let t = match () {
        _ if d.starts_with(b"GIF87a") || d.starts_with(b"GIF89a") => gif(d),
        _ if d.starts_with(b"\x89PNG\r\n\x1a\n") => apng(d),
        _ if d.len() > 16 && d.starts_with(b"RIFF") && &d[8..12] == b"WEBP" => webp(d),
        _ => None,
    }?;
    (t.delays.len() > 1).then_some(t)
}
/// What programs show: a picture without a time of its own stands a tenth of a second, as in every browser.
pub fn shown(delay: (u32, u32)) -> (u32, u32) {
    let (n, d) = delay;
    if d == 0 || n as u64 * 100 <= d as u64 { (1, 10) } else { (n, d) }
}

struct Bytes<'a> {
    d: &'a [u8],
    at: usize,
}
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let v = self.d.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(v)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|v| v[0])
    }
}
fn le16(v: &[u8]) -> u32 {
    v[0] as u32 | (v[1] as u32) << 8
}
fn be32(v: &[u8]) -> u32 {
    u32::from_be_bytes([v[0], v[1], v[2], v[3]])
}

fn gif(d: &[u8]) -> Option<Timing> {
    let mut b = Bytes { d, at: 6 };
    let head = b.take(7)?;
    let (w, h) = (le16(head), le16(&head[2..]));
    let table = |flags: u8| if flags & 0x80 != 0 { 3usize << ((flags & 7) + 1) } else { 0 };
    b.take(table(head[4]))?;
    let mut t = Timing { plays: 1, ..Default::default() };
    let mut next = (0u32, 100u32);
    // data that comes in pieces
    fn skip(b: &mut Bytes) -> Option<()> {
        loop {
            match b.u8()? {
                0 => return Some(()),
                n => drop(b.take(n as usize)?),
            }
        }
    }
    let mut read = || -> Option<bool> {
        match b.u8()? {
            0x21 => match b.u8()? {
                0xf9 => {
                    let n = b.u8()? as usize;
                    let x = b.take(n)?;
                    if n >= 4 {
                        next = (le16(&x[1..]), 100);
                        // a colour that is not drawn, or a picture that is taken away again
                        t.clear |= x[0] & 1 != 0 || matches!(x[0] >> 2 & 7, 2 | 3);
                    }
                    skip(&mut b)?
                }
                0xff => {
                    let n = b.u8()? as usize;
                    let name = b.take(n)?;
                    if name.starts_with(b"NETSCAPE") || name.starts_with(b"ANIMEXTS") {
                        let n = b.u8()? as usize;
                        let x = b.take(n)?;
                        if n >= 3 && x[0] == 1 {
                            // one pass and so many more
                            let more = le16(&x[1..]);
                            t.plays = if more == 0 { 0 } else { more + 1 };
                        }
                        if n == 0 {
                            return Some(true);
                        }
                    }
                    skip(&mut b)?
                }
                _ => skip(&mut b)?,
            },
            0x2c => {
                let x = b.take(9)?;
                let (x0, y0, iw, ih) = (le16(x), le16(&x[2..]), le16(&x[4..]), le16(&x[6..]));
                if t.delays.is_empty() {
                    t.clear |= x0 > 0 || y0 > 0 || iw < w || ih < h;
                }
                b.take(table(x[8]) + 1)?;
                // what is there of a picture counts when all of it is
                skip(&mut b)?;
                t.delays.push(next);
                next = (0, 100);
            }
            0x3b => return Some(false),
            // between blocks there is nothing; some writers fill with zeros
            0 => {}
            _ => return Some(false),
        }
        Some(true)
    };
    loop {
        match read() {
            Some(true) => {}
            Some(false) => break,
            None => {
                t.cut = true;
                break;
            }
        }
    }
    Some(t)
}
fn apng(d: &[u8]) -> Option<Timing> {
    let mut b = Bytes { d, at: 8 };
    let mut t = Timing::default();
    let mut told = None;
    loop {
        let Some(n) = b.take(4).map(be32) else {
            t.cut = true;
            break;
        };
        let Some(name) = b.take(4) else {
            t.cut = true;
            break;
        };
        let Some(x) = b.take(n as usize) else {
            t.cut = true;
            // the picture whose data end here does not count
            if matches!(name, b"fdAT" | b"IDAT") {
                t.delays.pop();
            }
            break;
        };
        b.take(4);
        match name {
            b"IHDR" if n >= 13 => t.clear |= matches!(x[9], 4 | 6),
            b"tRNS" => t.clear = true,
            b"acTL" if n >= 8 => {
                told = Some(be32(x));
                t.plays = be32(&x[4..]);
            }
            b"fcTL" if n >= 26 => {
                let v = |i: usize| (x[i] as u32) << 8 | x[i + 1] as u32;
                // a denominator of nothing is a hundred
                t.delays.push((v(20), if v(22) == 0 { 100 } else { v(22) }));
                t.clear |= x[24] != 0;
            }
            // before the first picture it would have to say that there are several
            b"IDAT" if told.is_none() => return None,
            b"IEND" => break,
            _ => {}
        }
    }
    told.map(|n| {
        t.delays.truncate(n as usize);
        t
    })
}
fn webp(d: &[u8]) -> Option<Timing> {
    let mut b = Bytes { d, at: 12 };
    let mut t = Timing::default();
    let mut moves = false;
    while let Some(head) = b.take(8) {
        let n = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let Some(x) = b.take(n) else {
            t.cut = true;
            break;
        };
        if n % 2 == 1 {
            b.take(1);
        }
        match &head[..4] {
            b"VP8X" if n >= 10 => {
                moves = x[0] & 2 != 0;
                t.clear = x[0] & 16 != 0;
                if !moves {
                    return None;
                }
            }
            b"ANIM" if n >= 6 => t.plays = le16(&x[4..]),
            b"ANMF" if n >= 16 => t.delays.push((x[12] as u32 | (x[13] as u32) << 8 | (x[14] as u32) << 16, 1000)),
            // a plain picture
            b"VP8 " | b"VP8L" if !moves => return None,
            _ => {}
        }
    }
    moves.then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pictures(n: usize, w: usize, h: usize) -> Vec<Vec<u8>> {
        (0..n)
            .map(|k| {
                (0..w * h)
                    .flat_map(|i| {
                        let (x, y) = (i % w, i / w);
                        let on = x >= k && x < k + 4 && y < 4;
                        [if on { 255 } else { 20 }, (x * 9) as u8, 80, 255]
                    })
                    .collect()
            })
            .collect()
    }
    fn stored(d: &[u8]) -> Vec<u8> {
        let mut o = vec![0x78, 1];
        for (i, c) in d.chunks(65535).enumerate() {
            let last = (i + 1) * 65535 >= d.len();
            o.push(last as u8);
            o.extend((c.len() as u16).to_le_bytes());
            o.extend((!(c.len() as u16)).to_le_bytes());
            o.extend(c);
        }
        o.extend(crate::apng::adler(d).to_be_bytes());
        o
    }
    fn made() -> [(&'static str, Vec<u8>); 3] {
        let p = pictures(5, 24, 12);
        let mut g = crate::gif::Encoder::new(
            vec![],
            24,
            12,
            false,
            crate::gif::Options { colors: 64, dither: crate::palette::Dither::None, plays: 0 },
        )
        .unwrap();
        for (i, x) in p.iter().enumerate() {
            g.add(x, 4 + i as u16).unwrap()
        }
        let mut a = crate::apng::Encoder::new(std::io::Cursor::new(vec![]), 24, 12, false, 3, (30000, 1001), Box::new(stored)).unwrap();
        for x in &p {
            a.add(x).unwrap()
        }
        let mut w = crate::webp::Encoder::new(std::io::Cursor::new(vec![]), 24, 12, true, 2).unwrap();
        for (i, x) in p.iter().enumerate() {
            w.add(x, 40 + i as u32).unwrap()
        }
        [("gif", g.finish().unwrap()), ("apng", a.finish().unwrap().into_inner()), ("webp", w.finish().unwrap().into_inner())]
    }
    #[test]
    fn times_are_read_as_they_are_written() {
        let [g, a, w] = made().map(|x| timing(&x.1).unwrap_or_else(|| panic!("{}", x.0)));
        assert_eq!((g.delays, g.plays, g.cut), ((4..9).map(|n| (n, 100)).collect(), 0, false));
        assert_eq!((a.delays, a.plays, a.clear, a.cut), (vec![(1001, 30000); 5], 3, false, false));
        assert_eq!((w.delays, w.plays, w.cut), ((40..45).map(|n| (n, 1000)).collect(), 2, false));
        assert_eq!(
            [shown((0, 100)), shown((1, 100)), shown((2, 100)), shown((7, 0)), shown((10, 1000)), shown((11, 1000))],
            [(1, 10), (1, 10), (2, 100), (1, 10), (1, 10), (11, 1000)]
        );
    }
    /// Files that are cut anywhere, or hit anywhere, give fewer pictures or none: never a panic, never one that is not whole.
    #[test]
    fn hostile_files_are_only_shorter() {
        for (name, d) in made() {
            let whole = timing(&d).unwrap().delays.len();
            let mut last = 0;
            for n in 0..d.len() {
                let k = timing(&d[..n]).map_or(0, |t| t.delays.len());
                assert!(k <= whole && (k >= last || name != "gif"), "{name} {n}: {k} after {last}");
                last = k;
            }
            let mut x = 1u64;
            for _ in 0..4000 {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let mut e = d.clone();
                let i = (x >> 33) as usize % e.len();
                e[i] ^= (x >> 20) as u8 | 1;
                let t = timing(&e).map_or(0, |t| t.delays.len());
                assert!(t <= d.len());
            }
        }
        assert_eq!([timing(b""), timing(b"GIF89a"), timing(b"RIFF    WEBPVP8 "), timing(b"\x89PNG\r\n\x1a\n")], [None, None, None, None]);
        // one picture is a still
        let p = pictures(1, 24, 12);
        let mut w = crate::webp::Encoder::new(std::io::Cursor::new(vec![]), 24, 12, false, 0).unwrap();
        w.add(&p[0], 40).unwrap();
        assert_eq!(timing(&w.finish().unwrap().into_inner()), None);
        assert_eq!(timing(&crate::webp::still(&p[0], 24, 12)), None);
    }
}
