//! Motion JPEG as recorders made it: two fields in one sample, each a JPEG of its own (the system's decoders know the tables that such pictures leave out).
//! Safe code, which walks over markers (ITU-T T.81, annex B) and never goes back.
use std::ops::Range;

/// Markers that stand alone.
fn bare(m: u8) -> bool {
    matches!(m, 0x01 | 0xd0..=0xd8)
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
