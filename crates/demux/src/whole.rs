//! Whether a file is there to its end, as far as it says itself how long it is: what is being copied or recorded can often be read from its beginning long before.
//!
//! Sources: ISO/IEC 14496-12 §4.2 (boxes); RIFF (Multimedia Programming Interface and Data Specifications 1.0), EBU Tech 3306 (RF64); AIFF 1.3; FLAC, RFC 9639 §8 to §10;
//! Matroska, RFC 9559 and EBML, RFC 8794; JPEG, ITU-T T.81 B.1; PNG §5; TIFF 6.0; DPX, SMPTE ST 268; Cineon 4.5; MXF, SMPTE ST 377-1 §7.
use crate::Reader;
use std::path::Path;

/// `Some(false)`: there is less than it says. `None`: it says nothing of its length, or is none of these.
pub fn whole(p: &Path) -> Option<bool> {
    let r = Reader::open(p).ok()?;
    let h = r.read_some(0, 64);
    let be = |a: usize, n: usize| h.get(a..a + n).map(|b| b.iter().fold(0u64, |x, y| x << 8 | *y as u64));
    let le = |a: usize, n: usize| h.get(a..a + n).map(|b| b.iter().rev().fold(0u64, |x, y| x << 8 | *y as u64));
    let is = |a: usize, b: &[u8]| h.get(a..a + b.len()) == Some(b);
    // (what is there already says what it is: less of it than a header is not whole)
    if r.len < 16 {
        return Some(false);
    }
    if [&b"ftyp"[..], b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot"].iter().any(|k| is(4, k)) {
        return boxes(&r);
    }
    if is(0, b"RIFF") || is(0, b"RF64") || is(0, b"BW64") {
        return riff(&r);
    }
    if is(0, b"FORM") && (is(8, b"AIFF") || is(8, b"AIFC")) {
        return Some(be(4, 4)? + 8 <= r.len + 1);
    }
    if is(0, b"fLaC") {
        return flac(&r);
    }
    if is(0, &[0x1a, 0x45, 0xdf, 0xa3]) {
        return matroska(&r);
    }
    if is(0, &[0xff, 0xd8, 0xff]) {
        return Some(jpeg(&r));
    }
    if is(0, b"\x89PNG\r\n\x1a\n") {
        return Some(png(&r));
    }
    if is(0, b"II*\0") || is(0, b"MM\0*") {
        return tiff(&r, is(0, b"II"));
    }
    if is(0, b"SDPX") {
        return size(be(16, 4)?, &r);
    }
    if is(0, b"XPDS") {
        return size(le(16, 4)?, &r);
    }
    if is(0, &[0x80, 0x2a, 0x5f, 0xd7]) {
        return size(be(20, 4)?, &r);
    }
    if is(0, b"BM") && le(14, 4)? >= 12 {
        return size(le(2, 4)?, &r);
    }
    if is(0, &[6, 0x0e, 0x2b, 0x34, 2, 5, 1, 1, 0x0d, 1, 2, 1, 1, 2]) {
        return mxf(&r);
    }
    mp3(&r)
}
/// A size that a header says; 0 and one that is all ones are not known.
fn size(n: u64, r: &Reader) -> Option<bool> {
    (n != 0 && n != u32::MAX as u64).then_some(n <= r.len)
}
/// Boxes one after the other, with one that lists what is in the film and one that has it.
fn boxes(r: &Reader) -> Option<bool> {
    let (mut at, mut index, mut pieces, mut data) = (0u64, false, false, false);
    while at + 8 <= r.len {
        let h = r.read_some(at, 16);
        let n = u32::from_be_bytes(h.get(..4)?.try_into().ok()?) as u64;
        let kind = &h[4..8];
        // what follows the last box is not one (some programs add to a file)
        if !kind.iter().all(|c| c.is_ascii_graphic() || *c == b' ' || *c == 0xa9) {
            break;
        }
        let n = match n {
            0 => return if index { None } else { Some(false) },
            1 => match h.get(8..16) {
                Some(b) => u64::from_be_bytes(b.try_into().ok()?),
                None => return Some(false),
            },
            n => n,
        };
        if n < 8 {
            break;
        }
        // (behind the film and its index some programs write what is none)
        let box_ = [&b"ftyp"[..], b"styp", b"moov", b"mdat", b"moof", b"mfra", b"sidx", b"ssix", b"prft", b"emsg", b"uuid", b"meta", b"udta", b"free", b"skip", b"wide", b"pnot", b"PICT"].contains(&kind);
        if index && data && !box_ {
            break;
        }
        index |= kind == b"moov" || kind == b"meta";
        pieces |= kind == b"moof";
        data |= kind == b"mdat";
        if at.checked_add(n).is_none_or(|e| e > r.len) {
            return Some(false);
        }
        at += n
    }
    // (a film of fragments ends with any of them; one whose index comes first has its pictures still to come)
    if !index { Some(false) } else if pieces || !data { None } else { Some(true) }
}
fn riff(r: &Reader) -> Option<bool> {
    let mut at = 0u64;
    let mut k = 0;
    while at + 12 <= r.len {
        let h = r.read_some(at, 32);
        let id = h.get(..4)?;
        if !(id == b"RIFF" || k == 0) {
            break;
        }
        let mut n = u32::from_le_bytes(h[4..8].try_into().ok()?) as u64;
        // (the size in ds64, the first chunk of these)
        if id != b"RIFF" && n == u32::MAX as u64 {
            if h.get(12..16) != Some(b"ds64") {
                return None;
            }
            n = u64::from_le_bytes(h.get(20..28)?.try_into().ok()?)
        }
        // (who writes into a pipe cannot say it: nothing, all ones, or as much as a signed number holds)
        if n == 0 || (0x7fff_0000..=u32::MAX as u64).contains(&n) && id == b"RIFF" {
            return None;
        }
        // (one byte that fills up an odd chunk is left out by some)
        if at.checked_add(8).and_then(|x| x.checked_add(n)).is_none_or(|e| e > r.len + 1) {
            return Some(false);
        }
        at += 8 + n + (n & 1);
        k += 1
    }
    Some(true)
}
/// The last frame that begins near the end, against the number of samples that it says it has.
fn flac(r: &Reader) -> Option<bool> {
    let h = r.read_some(0, 42);
    let total = u64::from_be_bytes(h.get(18..26)?.try_into().ok()?) & ((1 << 36) - 1);
    let most = u16::from_be_bytes(h.get(10..12)?.try_into().ok()?) as u64;
    if total == 0 {
        return None;
    }
    let n = r.len.min(1 << 20);
    let d = r.read_some(r.len - n, n as usize);
    // (a header is trusted when its check is right; the last one says where the stream is)
    Some((0..d.len().saturating_sub(6)).any(|i| d[i] == 0xff && d[i + 1] & 0xfe == 0xf8 && frame_end(&d[i..], most) == Some(total)))
}
/// The sample behind a frame.
fn frame_end(d: &[u8], most: u64) -> Option<u64> {
    let code = d.get(2)? >> 4;
    let mut at = 4;
    // the number of the frame or of its first sample, coded as UTF-8 codes
    let b = *d.get(at)?;
    let more = match b {
        0..=0x7f => 0,
        0xc0..=0xdf => 1,
        0xe0..=0xef => 2,
        0xf0..=0xf7 => 3,
        0xf8..=0xfb => 4,
        0xfc..=0xfd => 5,
        0xfe => 6,
        _ => return None,
    };
    let mut n = if more == 0 { b as u64 } else { (b as u64) & (0x7f >> (more + 1)) };
    at += 1;
    for _ in 0..more {
        let c = *d.get(at)?;
        if c & 0xc0 != 0x80 {
            return None;
        }
        n = n << 6 | (c & 0x3f) as u64;
        at += 1
    }
    let len = match code {
        0 => return None,
        1 => 192,
        2..=5 => 576u64 << (code - 2),
        6 => {
            at += 1;
            *d.get(at - 1)? as u64 + 1
        }
        7 => {
            at += 2;
            u16::from_be_bytes(d.get(at - 2..at)?.try_into().ok()?) as u64 + 1
        }
        _ => 256u64 << (code - 8),
    };
    at += match d[2] & 15 {
        12 => 1,
        13 | 14 => 2,
        15 => return None,
        _ => 0,
    };
    let crc = d.get(..at)?.iter().fold(0u8, |c, x| (0..8).fold(c ^ x, |c, _| if c & 0x80 != 0 { c << 1 ^ 7 } else { c << 1 }));
    if *d.get(at)? != crc {
        return None;
    }
    // (with frames of one size it is the number of the frame)
    n.checked_mul(if d[1] & 1 == 0 { most.max(1) } else { 1 })?.checked_add(len)
}
fn matroska(r: &Reader) -> Option<bool> {
    let d = r.read_some(0, 4096);
    let size = |at: usize| -> Option<(u64, usize)> {
        let b = *d.get(at)?;
        let n = b.leading_zeros() as usize + 1;
        if n > 8 {
            return None;
        }
        let v = d.get(at..at + n)?.iter().enumerate().fold(0u64, |x, (i, c)| x << 8 | if i == 0 { *c as u64 & ((1u64 << (8 - n)) - 1) } else { *c as u64 });
        Some((v, n))
    };
    let (head, n) = size(4)?;
    let mut at = 4 + n + head as usize;
    // (a void may lie between)
    for _ in 0..8 {
        if d.get(at..at + 4)? == [0x18, 0x53, 0x80, 0x67] {
            let (v, n) = size(at + 4)?;
            // all ones: it is not known how long it is
            return if v == (1u64 << (7 * n)) - 1 { None } else { Some((at + 4 + n) as u64 + v <= r.len) };
        }
        let (v, n) = size(at + 1)?;
        at = at.checked_add(1 + n)?.checked_add(usize::try_from(v).ok()?)?;
    }
    None
}
fn jpeg(r: &Reader) -> bool {
    // (nearly all of them end with their end)
    let n = r.len.min(64);
    if r.read_some(r.len - n, n as usize).windows(2).any(|w| w == [0xff, 0xd9]) {
        return true;
    }
    let mut p = crate::Peek::new(r, 1 << 16);
    let mut at = 2u64;
    loop {
        // a marker
        let b = p.get(at, 4);
        if b.len() < 2 {
            return false;
        }
        if b[0] != 0xff {
            return false;
        }
        match b[1] {
            0xff => at += 1,
            0xd9 => return true,
            0x01 | 0xd0..=0xd8 => at += 2,
            kind => {
                if b.len() < 4 {
                    return false;
                }
                let n = u16::from_be_bytes([b[2], b[3]]) as u64;
                if n < 2 {
                    return false;
                }
                at += 2 + n;
                if kind == 0xda {
                    // coded data, to a marker that is not part of it
                    'scan: loop {
                        let d = p.get(at, 1 << 15);
                        if d.len() < 2 {
                            return false;
                        }
                        for (i, w) in d.windows(2).enumerate() {
                            if w[0] == 0xff && w[1] != 0 && !(0xd0..=0xd7).contains(&w[1]) && w[1] != 0xff {
                                at += i as u64;
                                break 'scan;
                            }
                        }
                        at += d.len() as u64 - 1
                    }
                }
            }
        }
    }
}
fn png(r: &Reader) -> bool {
    let mut at = 8u64;
    while at + 12 <= r.len {
        let h = r.read_some(at, 8);
        let Some(n) = h.get(..4).and_then(|b| b.try_into().ok()).map(|b| u32::from_be_bytes(b) as u64) else { return false };
        if at + 12 + n > r.len {
            return false;
        }
        // (room that nothing was written to yet is no chunk)
        if !h[4..8].iter().all(u8::is_ascii_alphabetic) {
            return false;
        }
        if &h[4..8] == b"IEND" {
            return true;
        }
        at += 12 + n
    }
    false
}
/// The lists of its pictures (those inside of others too: the raw one of a DNG is in one), and the strips, tiles and previews that they name.
fn tiff(r: &Reader, small: bool) -> Option<bool> {
    let num = |b: &[u8]| if small { b.iter().rev().fold(0u64, |x, y| x << 8 | *y as u64) } else { b.iter().fold(0u64, |x, y| x << 8 | *y as u64) };
    let mut todo = vec![num(r.read_some(4, 4).get(..4)?)];
    let mut seen = std::collections::HashSet::new();
    while let Some(at) = todo.pop() {
        if at == 0 || seen.len() > 64 || !seen.insert(at) {
            continue;
        }
        let Some(n) = r.read_some(at, 2).get(..2).map(&num) else { return Some(false) };
        let d = r.read_some(at + 2, n as usize * 12 + 4);
        if (d.len() as u64) < n * 12 {
            return Some(false);
        }
        // (the next list; a file may end with the last)
        todo.extend(d.get(n as usize * 12..n as usize * 12 + 4).map(&num));
        let (mut strips, mut tiles, mut preview) = ((vec![], vec![]), (vec![], vec![]), (vec![], vec![]));
        for e in d.chunks_exact(12).take(n as usize) {
            let (tag, kind, count) = (num(&e[..2]), num(&e[2..4]), num(&e[4..8]));
            let w = if kind == 3 { 2 } else { 4 };
            if !matches!(tag, 273 | 279 | 324 | 325 | 330 | 513 | 514) || !matches!(kind, 3 | 4 | 13) || count == 0 || count > 1 << 20 {
                continue;
            }
            let bytes = if count * w <= 4 { e[8..8 + (count * w) as usize].to_vec() } else { r.read_some(num(&e[8..12]), (count * w) as usize) };
            if (bytes.len() as u64) < count * w {
                return Some(false);
            }
            let v: Vec<u64> = bytes.chunks_exact(w as usize).map(&num).collect();
            match tag {
                273 => strips.0 = v,
                279 => strips.1 = v,
                324 => tiles.0 = v,
                325 => tiles.1 = v,
                513 => preview.0 = v,
                514 => preview.1 = v,
                _ => todo.extend(v),
            }
        }
        if [strips, tiles, preview].iter().any(|(from, len)| from.iter().zip(len).any(|(a, n)| a + n > r.len)) {
            return Some(false);
        }
    }
    Some(true)
}
/// The partition at the foot, where the one at the head says that it lies.
fn mxf(r: &Reader) -> Option<bool> {
    let d = r.read_some(0, 64);
    let n = match *d.get(16)? {
        b @ 0..=0x7f => return (b >= 64).then_some(None)?,
        b => (b & 0x7f) as usize,
    };
    let v = d.get(17 + n..)?;
    let foot = u64::from_be_bytes(v.get(24..32)?.try_into().ok()?);
    if foot == 0 {
        return None;
    }
    let k = r.read_some(foot, 14);
    Some(k.get(..13) == Some(&[6, 0x0e, 0x2b, 0x34, 2, 5, 1, 1, 0x0d, 1, 2, 1, 1][..]))
}
/// The bytes of the stream that a Xing or Info header names.
fn mp3(r: &Reader) -> Option<bool> {
    let h = r.read_some(0, 10);
    let at = if h.get(..3) == Some(b"ID3") { 10 + h.get(6..10)?.iter().fold(0u64, |x, b| x << 7 | (*b & 0x7f) as u64) } else { 0 };
    let d = r.read_some(at, 256);
    if *d.first()? != 0xff || d.get(1)? & 0xe0 != 0xe0 {
        return None;
    }
    let i = d.windows(4).position(|w| w == b"Xing" || w == b"Info")?;
    let flags = *d.get(i + 7)?;
    if flags & 2 == 0 {
        return None;
    }
    let k = i + 8 + if flags & 1 != 0 { 4 } else { 0 };
    let n = u32::from_be_bytes(d.get(k..k + 4)?.try_into().ok()?) as u64;
    (n != 0).then_some(at + n <= r.len)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str, d: &[u8]) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("pn-whole-{}-{name}", std::process::id()));
        std::fs::write(&p, d).unwrap();
        p
    }
    /// Every length of a small file of each kind: whole only when it is there to its end; and no length of damaged ones panics.
    #[test]
    fn only_what_is_there_to_its_end() {
        let bx = |k: &[u8], n: usize| [&((n as u32 + 8).to_be_bytes())[..], k, &vec![7u8; n]].concat();
        let riff = |k: &[u8], n: usize| [k, &(n as u32 + 4).to_le_bytes()[..], b"WAVE", &vec![0u8; n]].concat();
        let chunk = |k: &[u8], n: usize| [&(n as u32).to_be_bytes()[..], k, &vec![1u8; n], &[0u8; 4]].concat();
        let mut mkv = vec![0x1a, 0x45, 0xdf, 0xa3, 0x84, 1, 2, 3, 4, 0xec, 0x82, 0, 0, 0x18, 0x53, 0x80, 0x67, 0x40, 40];
        mkv.extend([9u8; 40]);
        let jpg = [&[0xff, 0xd8, 0xff, 0xe0, 0, 6, 1, 2, 3, 4, 0xff, 0xda, 0, 4, 1, 2][..], &[5, 0xff, 0, 6, 0xff, 0xd1, 8, 9], &[0xff, 0xd9]].concat();
        let png = [&b"\x89PNG\r\n\x1a\n"[..], &chunk(b"IHDR", 13), &chunk(b"IDAT", 20), &chunk(b"IEND", 0)].concat();
        let mut dpx = [&b"SDPX"[..], &[0; 12], &100u32.to_be_bytes(), &[0; 80]].concat();
        dpx.resize(100, 3);
        let mut tif = b"II*\0\x08\0\0\0\x02\0".to_vec();
        for (tag, v) in [(273u16, 40u32), (279, 30)] {
            tif.extend(tag.to_le_bytes());
            tif.extend(4u16.to_le_bytes());
            tif.extend(1u32.to_le_bytes());
            tif.extend(v.to_le_bytes())
        }
        // (no list behind this one)
        tif.extend([0; 4]);
        tif.resize(70, 9);
        let all = [
            ("mp4", [bx(b"ftyp", 8), bx(b"moov", 30), bx(b"mdat", 50)].concat()),
            ("mov", [bx(b"wide", 8), bx(b"mdat", 50), bx(b"moov", 30)].concat()),
            ("wav", riff(b"RIFF", 60)),
            ("avi", [riff(b"RIFF", 60), riff(b"RIFF", 40)].concat()),
            ("aif", [&b"FORM"[..], &40u32.to_be_bytes(), b"AIFF", &[0; 36]].concat()),
            ("mkv", mkv),
            ("jpg", jpg),
            ("png", png),
            ("dpx", dpx),
            ("tif", tif),
        ];
        for (name, d) in &all {
            for n in 0..=d.len() {
                let w = whole(&file(name, &d[..n]));
                // (two pieces that were joined are whole at the joint, and one byte may be missing where an odd chunk is not filled up)
                let joint = *name == "avi" && (67..=84).contains(&n);
                let even = matches!(*name, "wav" | "avi" | "aif") && n + 1 == d.len();
                assert!(if n == d.len() { w == Some(true) } else { joint || even || w != Some(true) }, "{name}: {n} of {} bytes: {w:?}", d.len());
            }
            let mut x = 1u32;
            for _ in 0..2000 {
                let mut e = d.clone();
                for _ in 0..3 {
                    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                    let i = (x >> 8) as usize % e.len();
                    e[i] = (x >> 24) as u8
                }
                whole(&file(name, &e));
            }
            let _ = std::fs::remove_file(file(name, d));
        }
        assert_eq!(whole(&file("ts", &[0x47; 188 * 4])), None, "what says nothing");
        assert_eq!(whole(&file("frag", &[bx(b"ftyp", 8), bx(b"moov", 30), bx(b"moof", 8), bx(b"mdat", 50)].concat())), None);
    }
}
