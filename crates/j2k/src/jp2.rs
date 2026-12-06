//! The boxes of JP2 and JPH files (T.800 Annex I, T.814 Annex D): where the codestream is, and what its colours are.

/// The codestream of a file, and the enumerated colour space of its `colr` box (16 sRGB, 17 grey, 18 sYCC, …), if it has one. A bare codestream
/// is given back as it is, that of a sample of a QuickTime movie out of its box.
pub fn codestream(d: &[u8]) -> Option<(&[u8], Option<u32>)> {
    if d.starts_with(&[0xff, 0x4f, 0xff, 0x51]) {
        return Some((d, None));
    }
    if !d.starts_with(&[0, 0, 0, 12, b'j', b'P', b' ', b' ', 13, 10, 0x87, 10]) && d.get(4..8) != Some(b"jp2c") {
        return None;
    }
    let mut colour = None;
    let mut found = None;
    walk(d, &mut |kind, body| match kind {
        b"colr" if body.len() >= 7 && body[0] == 1 && colour.is_none() => {
            colour = Some(u32::from_be_bytes([body[3], body[4], body[5], body[6]]))
        }
        b"jp2c" if found.is_none() => found = Some(body),
        _ => {}
    });
    found.map(|c| (c, colour))
}
fn walk<'a>(d: &'a [u8], f: &mut impl FnMut(&[u8; 4], &'a [u8])) {
    let mut at = 0usize;
    while at + 8 <= d.len() {
        let len = u32::from_be_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]) as u64;
        let kind: [u8; 4] = [d[at + 4], d[at + 5], d[at + 6], d[at + 7]];
        let (head, len) = match len {
            0 => (8, (d.len() - at) as u64),
            1 if at + 16 <= d.len() => (16, u64::from_be_bytes(d[at + 8..at + 16].try_into().expect("eight bytes"))),
            1 => return,
            l => (8, l),
        };
        if len < head as u64 || at as u64 + len > d.len() as u64 {
            // (a codestream box that is cut short is read as far as it goes)
            if &kind == b"jp2c" {
                f(&kind, &d[at + head..]);
            }
            return;
        }
        let body = &d[at + head..at + len as usize];
        if &kind == b"jp2h" || &kind == b"res " {
            walk(body, f);
        }
        f(&kind, body);
        at += len as usize;
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn samples_of_quicktime_movies() {
        let d = [&[0, 0, 0, 13][..], b"jp2c", &[0xff, 0x4f, 0xff, 0x51, 9]].concat();
        assert_eq!(super::codestream(&d), Some((&[0xff, 0x4f, 0xff, 0x51, 9][..], None)));
        assert_eq!(super::codestream(&[0, 0, 0, 13, b'm', b'd', b'a', b't', 0xff, 0x4f, 0xff, 0x51]), None);
    }
}
