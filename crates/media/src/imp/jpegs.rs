//! Motion JPEG as recorders made it: two fields in one sample, each a JPEG of its own; and without the tables that all of them have.
//! Safe code, which walks over markers (ITU-T T.81, annex B) and never goes back.
use std::borrow::Cow;
use std::ops::Range;

/// The tables of ITU-T T.81, K.3.3 (K.3 to K.6), each behind its class and number: which codes there are of every length, and what they mean. The pictures of
/// Motion JPEG in AVI leave them out (OpenDML AVI File Format Extensions 1.02).
#[rustfmt::skip]
const TABLES: [u8; 416] = [
    0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x01, 0x00, 0x03,
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03,
    0x02, 0x04, 0x03, 0x05, 0x05, 0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81,
    0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36,
    0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76,
    0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3,
    0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7,
    0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0x11, 0x00, 0x02, 0x01, 0x02, 0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01,
    0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15, 0x62,
    0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a,
    0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
];
/// A picture with its tables. The system's decoders know them only of some.
pub fn whole(d: &[u8]) -> Cow<'_, [u8]> {
    let mut p = 2;
    while let Some(&[0xff, m, a, b]) = d.get(p..p + 4) {
        match m {
            0xff => p += 1,
            0xc4 => return d.into(),
            0xda => return [&[0xff, 0xd8, 0xff, 0xc4, 1, 0xa2][..], &TABLES, &d[2..]].concat().into(),
            _ => p += 2 + u16::from_be_bytes([a, b]).max(2) as usize,
        }
    }
    d.into()
}

/// Markers that stand alone.
fn bare(m: u8) -> bool {
    matches!(m, 0x01 | 0xd0..=0xd8)
}
/// Whether the picture of a JPEG stops before its end: its file was not written whole. None: it is no JPEG. (What a program put behind the end, and the small picture in
/// its metadata, which has an end of its own, count for nothing.)
pub fn cut(d: &[u8]) -> Option<bool> {
    let r = d.starts_with(&[0xff, 0xd8, 0xff]).then(|| one(d, 0)).flatten()?;
    Some(r.end == d.len() && !d.ends_with(&[0xff, 0xd9]))
}
/// The same of a file. What is no JPEG, and one that ends as it should, are not read.
pub fn cut_file(p: &std::path::Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let ends = || -> std::io::Result<([u8; 3], [u8; 2])> {
        let (mut f, _) = pn_base::bounded::open(p)?;
        let (mut a, mut z) = ([0; 3], [0; 2]);
        f.read_exact(&mut a)?;
        f.seek(SeekFrom::End(-2))?;
        f.read_exact(&mut z)?;
        Ok((a, z))
    };
    ends().is_ok_and(|(a, z)| a == [0xff, 0xd8, 0xff] && z != [0xff, 0xd9]) && pn_base::bounded::read(p, pn_base::bounded::PICTURE).is_ok_and(|d| cut(&d) == Some(true))
}
/// Whether the picture in the file of a photo stops before its end: JPEG, and what is written as TIFF or PNG, whatever the file is called. None: it is something else.
pub fn cut_photo(path: &std::path::Path) -> Option<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let (mut f, len) = pn_base::bounded::open(path).ok()?;
    let mut at = |from: u64, n: usize| -> Option<Vec<u8>> {
        let mut v = vec![0; n];
        f.seek(SeekFrom::Start(from)).ok()?;
        f.read_exact(&mut v).ok()?;
        Some(v)
    };
    let head = at(0, 8)?;
    match &head[..4] {
        [0xff, 0xd8, 0xff, _] => Some(cut_file(path)),
        b"\x89PNG" => {
            let mut p = 8;
            loop {
                let Some(h) = at(p, 8) else { return Some(true) };
                p += 12 + u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
                if &h[4..] == b"IEND" || p > len {
                    return Some(p > len);
                }
            }
        }
        b"II*\0" | b"MM\0*" => {
            let big = head[0] == b'M';
            let int = |d: &[u8]| d.iter().enumerate().fold(0u64, |v, (i, b)| v | (*b as u64) << (8 * if big { d.len() - 1 - i } else { i }));
            let ifd = int(&head[4..8]);
            // (what it is of cannot even be read)
            let Some(n) = at(ifd, 2).map(|n| int(&n)) else { return Some(true) };
            let Some(all) = at(ifd + 2, n as usize * 12) else { return Some(true) };
            // where its strips or tiles lie, and how long they are
            let mut list = |tags: [u64; 2]| -> Option<Vec<u64>> {
                let e = all.chunks_exact(12).find(|e| tags.contains(&int(&e[..2])))?;
                let (w, n) = (if int(&e[2..4]) == 3 { 2 } else { 4 }, int(&e[4..8]) as usize);
                let d = if n * w <= 4 { e[8..8 + n * w].to_vec() } else { at(int(&e[8..12]), n.min(1 << 20) * w).unwrap_or_default() };
                Some(d.chunks_exact(w).map(int).collect())
            };
            let (from, long) = (list([273, 324])?, list([279, 325])?);
            Some(from.is_empty() || from.iter().zip(&long).any(|(a, n)| a + n > len))
        }
        _ => None,
    }
}
/// A picture that begins at or behind `from`: where it lies. Without an end it goes to the next one, or to the end of the data.
fn one(d: &[u8], from: usize) -> Option<Range<usize>> {
    let start = from + d.get(from..)?.windows(3).position(|w| w == [0xff, 0xd8, 0xff])?;
    let mut p = start + 2;
    loop {
        // what follows a scan, up to the next marker
        while p + 1 < d.len() && !(d[p] == 0xff && !matches!(d[p + 1], 0x00 | 0xff | 0xd0..=0xd7)) {
            p += 1;
        }
        match d.get(p + 1) {
            None => return Some(start..d.len()),
            Some(0xd9) => return Some(start..p + 2),
            Some(0xd8) => return Some(start..p),
            Some(m) if bare(*m) => p += 2,
            Some(_) => {
                let n = d.get(p + 2..p + 4).map_or(0, |n| u16::from_be_bytes([n[0], n[1]]) as usize);
                if n < 2 || p + 2 + n > d.len() {
                    return Some(start..d.len());
                }
                p += 2 + n;
            }
        }
    }
}
/// Two fields of a picture.
#[derive(Debug, PartialEq)]
pub struct Fields {
    pub parts: [Range<usize>; 2],
    pub size: (u32, u32),
    /// What AVI says of the first one: the lower field.
    pub lower: Option<bool>,
}
pub fn fields(d: &[u8]) -> Option<Fields> {
    let a = one(d, 0)?;
    let b = one(d, a.end)?;
    let (x, y) = (pn_demux::jpeg_size(&d[a.clone()])?, pn_demux::jpeg_size(&d[b.clone()])?);
    (x == y && x.0 > 0 && x.1 > 0).then(|| Fields { lower: lower(&d[a.clone()]), parts: [a, b], size: x })
}
/// Does the mark that AVI has say that a picture is the lower field? (OpenDML AVI File Format Extensions 1.02: the byte behind "AVI1" is 0 of a frame, 1 of
/// the odd field, which has the first line, 2 of the even one.)
pub fn lower(d: &[u8]) -> Option<bool> {
    let d = &d[..d.len().min(1 << 12)];
    match d.windows(5).find(|w| w.starts_with(b"AVI1"))?[4] {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn picture(h: u16, mark: u8, scan: &[u8], end: bool) -> Vec<u8> {
        let mut d = vec![0xff, 0xd8, 0xff, 0xe0, 0, 8, b'A', b'V', b'I', b'1', mark, 0];
        d.extend([0xff, 0xc0, 0, 17, 8]);
        d.extend(h.to_be_bytes());
        d.extend([0, 64, 3, 1, 0x21, 0, 2, 0x11, 1, 3, 0x11, 1]);
        d.extend([0xff, 0xda, 0, 4, 9, 9]);
        d.extend(scan);
        if end {
            d.extend([0xff, 0xd9]);
        }
        d
    }
    #[test]
    fn a_picture_that_stops_is_cut() {
        let d = picture(32, 0, &[1, 2, 0xff, 0, 3], true);
        assert_eq!(cut(&d), Some(false));
        assert_eq!(cut(&[&d[..], b"what a phone puts there"].concat()), Some(false));
        // half written, and the rest of it zeros
        assert_eq!((cut(&d[..d.len() - 4]), cut(&d[..20])), (Some(true), Some(true)));
        assert_eq!(cut(&[&d[..d.len() - 4], &[0; 64][..]].concat()), Some(true));
        // the end of the small picture in the metadata is none of it
        let small = [&[0xff, 0xd8, 0xff, 0xe1, 0, 8, 0xff, 0xd9, 0xff, 0xd9, 0, 0][..], &d[2..d.len() - 2]].concat();
        assert_eq!(cut(&small), Some(true));
        assert_eq!((cut(b"GIF89a"), cut(&[])), (None, None));
    }
    #[test]
    fn tables_are_put_in() {
        let d = picture(32, 0, &[1, 2], true);
        let w = whole(&d);
        assert!(w.len() == d.len() + 420 && w.starts_with(&[0xff, 0xd8, 0xff, 0xc4, 1, 0xa2, 0, 0, 1, 5]) && w.ends_with(&d[2..]));
        // once, and of nothing else
        assert_eq!(whole(&w), w);
        for n in 0..d.len() {
            let _ = whole(&d[..n]);
        }
        // (every table has as many meanings as codes)
        let mut t = &TABLES[..];
        while let Some(n) = t.get(1..17) {
            let n: usize = n.iter().map(|n| *n as usize).sum();
            t = &t[17 + n..];
        }
        assert!(t.is_empty());
    }
    /// Of a file it is the same as of what is in it, whatever it is.
    #[test]
    fn files_that_stop_before_their_end() {
        let d = std::env::temp_dir().join(format!("pn-jpegs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (whole, open) = (picture(32, 0, &[1, 2, 3, 4], true), picture(32, 0, &[1, 2, 3, 4], false));
        // (a program put something behind the end; a name and nothing in it; a folder; nothing there)
        let more = [&whole[..], &[7; 9]].concat();
        for (n, (b, is)) in [(&whole[..], false), (&open, true), (&more, false), (&[], false), (b"II*\0 no JPEG", false), (&[0xff, 0xd8, 0xff], true)].into_iter().enumerate() {
            let f = d.join(format!("{n}.jpg"));
            std::fs::write(&f, b).unwrap();
            assert_eq!((cut_file(&f), cut(b) == Some(true)), (is, is), "{n}");
        }
        assert!(!cut_file(&d) && !cut_file(&d.join("none.jpg")));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn pairs_are_found() {
        // what looks like a marker in a scan, and a picture inside of a segment, are none
        let a = picture(32, 2, &[1, 0xff, 0, 0xff, 0xd3, 0xff, 0xff, 0x00, 7], true);
        let b = picture(32, 1, &[2, 3], true);
        let all = [&a[..], &[0; 9], &b].concat();
        let f = fields(&all).unwrap();
        assert_eq!(f, Fields { parts: [0..a.len(), a.len() + 9..all.len()], size: (64, 32), lower: Some(true) });
        // without an end the first one goes to the second
        let open = picture(32, 0, &[1, 2, 3, 4], false);
        let all = [&open[..], &b].concat();
        assert_eq!(fields(&all).unwrap().parts, [0..open.len(), open.len()..all.len()]);
        assert_eq!(fields(&all).unwrap().lower, None);
        // one picture, two of two sizes, none
        assert_eq!(fields(&a), None);
        assert_eq!(fields(&[&a[..], &picture(40, 1, &[2], true)].concat()), None);
        assert_eq!(fields(&[]), None);
        // whatever is cut, and lengths that lie
        for n in 0..all.len() {
            let _ = fields(&all[..n]);
            for v in [0, 0xff, 0xd8, 0xda] {
                let mut d = all.clone();
                d[n] = v;
                let _ = fields(&d);
            }
        }
    }
}
