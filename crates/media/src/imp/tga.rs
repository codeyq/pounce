//! TGA that ImageIO reads as another picture, or not at all (Truevision TGA File Format Specification 2.0; measured on macOS 27, 2026-12-04), made one of the plain
//! kind, which it reads as it is. With a table of colours (image types 1 and 9) red and blue are exchanged where an entry has 32 bits, its transparency is lost, and
//! what is run-length coded or has entries of 15 bits is not read. Where run-length packets go on over the end of a line (version 1 of the format; types 9 to 11), the
//! picture is empty. Lines that are written from the right (bit 4 of the descriptor) are shown mirrored.
use crate::*;

/// The same picture in true colours (or grey), every pixel written out, its lines from the left. None: it is of the plain kind already, or no TGA.
pub fn plain(d: &[u8]) -> Option<Vec<u8>> {
    // (Table 1: length of the ID, color map type, image type, first entry, entries, bits of an entry, origin, width, height, bits of a pixel, descriptor)
    let h = d.get(..18)?;
    let u16 = |i: usize| u16::from_le_bytes([h[i], h[i + 1]]) as usize;
    let (first, entries, bits, w, height, depth) = (u16(3), u16(5), h[7], u16(12), u16(14), h[16]);
    let (mapped, packets, right) = (matches!(h[2], 1 | 9), h[2] & 8 != 0, h[17] & 0x10 != 0);
    if !matches!(h[2], 1 | 2 | 3 | 9 | 10 | 11) || w * height == 0 || !(mapped || packets || right) {
        return None;
    }
    if mapped && (h[1] != 1 || !matches!(bits, 15 | 16 | 24 | 32) || !matches!(depth, 8 | 16)) || !mapped && !matches!(depth, 8 | 15 | 16 | 24 | 32) {
        return None;
    }
    let (each, wide, alpha) = (bits.div_ceil(8) as usize, depth.div_ceil(8) as usize, h[17] & 15 != 0 && matches!(bits, 16 | 32));
    // (true colours may come with a table that nobody needs)
    let rest = d.get(18 + h[0] as usize..)?;
    let table = if h[1] == 1 { entries * each } else { 0 };
    let (map, mut data) = (rest.get(..table)?, rest.get(table..)?);
    let five = |v: u16, s: u32| ((v >> s & 31) * 255 / 31) as u8;
    let colours: Vec<[u8; 4]> = match mapped {
        false => vec![],
        true => map
            .chunks_exact(each)
            .map(|e| match each {
                2 => {
                    let v = u16::from_le_bytes([e[0], e[1]]);
                    [five(v, 0), five(v, 5), five(v, 10), if v >> 15 == 1 { 255 } else { 0 }]
                }
                3 => [e[0], e[1], e[2], 255],
                _ => [e[0], e[1], e[2], e[3]],
            })
            .collect(),
    };
    let px = match mapped {
        true => 3 + alpha as usize,
        false => wide,
    };
    let mut o = Vec::with_capacity(18 + data.len().min(w * height * wide) / wide * px);
    o.extend([0, 0, if h[2] & 7 == 3 { 3 } else { 2 }, 0, 0, 0, 0, 0]);
    o.extend(&h[8..16]);
    o.extend(if mapped { [px as u8 * 8, h[17] & 0x20 | if alpha { 8 } else { 0 }] } else { [depth, h[17] & !0x10] });
    let colour = |p: &[u8]| {
        let n = if wide == 1 { p[0] as usize } else { u16::from_le_bytes([p[0], p[1]]) as usize };
        n.checked_sub(first).and_then(|n| colours.get(n)).copied().unwrap_or([0, 0, 0, 255])
    };
    let put = |o: &mut Vec<u8>, p: &[u8]| if mapped { o.extend(&colour(p)[..px]) } else { o.extend(p) };
    let end = 18 + w * height * px;
    while o.len() < end {
        // ("Run-length Packets": the highest bit of the first byte, and how many pixels without one)
        let (repeated, n) = match packets {
            true => (data.first()? & 0x80 != 0, (data[0] & 0x7f) as usize + 1),
            false => (false, w),
        };
        data = &data[packets as usize..];
        let n = n.min((end - o.len()) / px);
        let p = data.get(..if repeated { wide } else { n * wide })?;
        data = &data[p.len()..];
        match repeated {
            true => (0..n).for_each(|_| put(&mut o, p)),
            false => p.chunks_exact(wide).for_each(|p| put(&mut o, p)),
        }
    }
    if right {
        for l in o[18..].chunks_exact_mut(w * px) {
            l.reverse();
            l.chunks_exact_mut(px).for_each(<[u8]>::reverse)
        }
    }
    Some(o)
}
/// What `plain` makes of a file that is called a TGA.
pub fn of_file(p: &Path) -> Option<Vec<u8>> {
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tga")) {
        return None;
    }
    let h = pn_base::bounded::head(p, 18).ok()?;
    if h.len() < 18 || !(h[1] == 1 || h[2] & 8 != 0 || h[17] & 0x10 != 0) {
        return None;
    }
    plain(&pn_base::bounded::read(p, pn_base::bounded::PICTURE).ok()?)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn tga(kind: u8, bits: u8, descriptor: u8, map: &[&[u8]], data: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8, 1, kind, 0, 0, map.len() as u8, 0, bits, 0, 0, 0, 0, 2, 0, 2, 0, 8, descriptor];
        map.iter().for_each(|m| d.extend(*m));
        d.extend(data);
        d
    }
    /// Every kind of entry, straight and in runs: blue, green, red of every pixel; transparency where the descriptor says that it is one.
    #[test]
    fn every_table_is_read() {
        let (dark, light) = ([1u8, 2, 3, 0x40], [0x10u8, 0x20, 0xf0, 0x80]);
        let both = |n: usize| [&dark[..n], &light[..n]];
        let want = [1u8, 2, 3, 0x10, 0x20, 0xf0, 0x10, 0x20, 0xf0, 1, 2, 3];
        assert_eq!(plain(&tga(1, 24, 0x20, &both(3), &[0, 1, 1, 0])).unwrap()[18..], want);
        assert_eq!(plain(&tga(1, 32, 0x20, &both(4), &[0, 1, 1, 0])).unwrap()[18..], want);
        assert_eq!(plain(&tga(9, 24, 0x20, &both(3), &[0, 0, 0x81, 1, 0, 0])).unwrap()[18..], want);
        let with = plain(&tga(1, 32, 0x28, &both(4), &[0, 1, 1, 0])).unwrap();
        assert_eq!((with[16], with[17], &with[18..26]), (32, 0x28, &[1, 2, 3, 0x40, 0x10, 0x20, 0xf0, 0x80][..]));
        let v = (31u16 << 10 | 1).to_le_bytes();
        assert_eq!(plain(&tga(1, 15, 0x20, &[&[0, 0], &v], &[1, 1, 1, 1])).unwrap()[18..21], [8, 0, 255]);
        // true colours in packets that go on over the end of a line, and lines from the right
        let mut t = vec![0u8, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 24, 0x20];
        t.extend([0x82, 1, 2, 3, 0, 4, 5, 6]);
        assert_eq!(plain(&t).unwrap()[18..], [1, 2, 3, 1, 2, 3, 1, 2, 3, 4, 5, 6]);
        (t[2], t[17]) = (2, 0x30);
        t.truncate(18);
        t.extend([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let o = plain(&t).unwrap();
        assert_eq!((o[17], &o[18..]), (0x20, &[4, 5, 6, 1, 2, 3, 10, 11, 12, 7, 8, 9][..]));
        t[17] = 0x20;
        assert!(plain(&t).is_none(), "it is read as it is");
        // what ends early or says no size is nothing; a size that the file does not have takes no memory
        assert!(plain(&tga(1, 24, 0x20, &both(3), &[0, 1, 1])).is_none() && plain(&tga(9, 24, 0x20, &both(3), &[0x81, 1])).is_none());
        let mut lies = tga(9, 24, 0x20, &both(3), &[0xff, 1]);
        lies[12..16].fill(0xff);
        assert!(plain(&lies).is_none());
    }
}
