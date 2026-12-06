//! Whether a file is there to its end, as far as it says itself how long it is: what is being copied or recorded can often be read from its beginning long before.
//!
//! Sources: ISO/IEC 14496-12 §4.2 (boxes); RIFF (Multimedia Programming Interface and Data Specifications 1.0), EBU Tech 3306 (RF64); AIFF 1.3; FLAC, RFC 9639 §8 to §10;
//! Matroska, RFC 9559 and EBML, RFC 8794; JPEG, ITU-T T.81 B.1; PNG §5; TIFF 6.0; DPX, SMPTE ST 268; Cineon 4.5; MXF, SMPTE ST 377-1 §7; CAF, Apple Core Audio Format
//! Specification 1.0; Ogg, RFC 3533 §6; GIF89a (CompuServe, 1990) §12 to §27; OpenEXR, "OpenEXR File Layout"; Truevision TGA File Format Specification 2.0; MPEG-2 systems,
//! ISO/IEC 13818-1 §2.4.3 and §2.5.3; camera RAW of Fujifilm and Olympus, as files of them are (the lengths add up to the file); ADTS, ISO/IEC 13818-7 §6.2; JPEG 2000, ITU-T T.800 A.4 and I.
use crate::{Kind, Reader};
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
    // (camera RAW of Olympus is the same with letters of its own in place of 42)
    if is(0, b"II*\0") || is(0, b"MM\0*") || is(0, b"IIRO") || is(0, b"IIRS") || is(0, b"MMOR") {
        return tiff(&r, is(0, b"II"), &mut vec![]);
    }
    // camera RAW of Fujifilm: where its picture, its list and its pixels lie, and how long they are
    if is(0, b"FUJIFILMCCD-RAW") {
        let d = r.read_some(84, 24);
        let int = |k: usize| d.get(k * 4..k * 4 + 4).map(|b| b.iter().fold(0u64, |x, y| x << 8 | *y as u64));
        return Some((0..3).all(|k| matches!((int(k * 2), int(k * 2 + 1)), (Some(at), Some(n)) if at + n <= r.len)));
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
    if is(0, b"caff") {
        return caf(&r);
    }
    if is(0, b"OggS") {
        return ogg(&r);
    }
    if is(0, b"GIF8") {
        return Some(gif(&r));
    }
    if is(0, &[0x76, 0x2f, 0x31, 1]) {
        return exr(&r);
    }
    if is(0, &[0, 0, 0, 12, b'j', b'P', b' ', b' ']) || is(0, &[0xff, 0x4f, 0xff, 0x51]) {
        return jpeg2000(&r, is(0, &[0xff, 0x4f]));
    }
    // a stream of packets: each is whole, how many there are is nowhere said
    if let Some(n) = packets(&r) {
        return (r.len % n != 0).then_some(false);
    }
    // a program stream ends with its end code, where its writer wrote one
    if is(0, &[0, 0, 1, 0xba]) {
        let n = r.len.min(1 << 16);
        return r.read_some(r.len - n, n as usize).windows(4).any(|w| w == [0, 0, 1, 0xb9]).then_some(true);
    }
    if is(0, &[0xff, 0xf1]) || is(0, &[0xff, 0xf9]) {
        return adts(&r);
    }
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("tga")) {
        return tga(&r);
    }
    mp3(&r)
}
/// The length of the packets of a transport stream.
fn packets(r: &Reader) -> Option<u64> {
    [188u64, 192].into_iter().find(|n| { let at = if *n == 192 { 4 } else { 0 }; (0..3).all(|k| r.read_some(at + k * n, 1) == [0x47] || at + k * n >= r.len) })
}
/// A file that does not say how long it is, made of pieces that do (packets, pages, frames of sound), of which the last one is there: what breaks off does so in the
/// middle of one nearly always.
pub fn ends_with_a_piece(p: &Path) -> bool {
    let Ok(r) = Reader::open(p) else { return false };
    let h = r.read_some(0, 4);
    whole(p).is_none() && (h == b"OggS" || h.starts_with(&[0xff, 0xf1]) || h.starts_with(&[0xff, 0xf9]) || packets(&r).is_some())
}
/// Whether what is there was written: a file may have the room of all of it, and noughts where nothing was written yet (`holes`: some of it has no room on the disk).
/// `None`: it ends with noughts, as silence does. Pictures that are coded are never all noughts; sound that is there and breaks off into a hole of a quarter of the file
/// and more was not written to its end.
pub fn written(p: &Path, holes: bool) -> Option<bool> {
    let r = Reader::open(p).ok()?;
    let n = r.len.min(1 << 16);
    let ends = r.read_some(r.len - n, n as usize).iter().any(|b| *b != 0);
    if ends && !holes {
        return Some(true);
    }
    // (camera RAW and TIFF say where their pixels lie: the last of them, in a file that ends with noughts, that ends with 4 KB of noughts itself was not
    // written to its end yet; what is coded never does, and a sensor has noise. With holes on the disk, any of them)
    if let Some(mut pieces) = raw_pieces(&r).filter(|v| !v.is_empty()) {
        let none = |&(at, n): &(u64, u64)| r.read_some(at + n - n.min(4096), n.min(4096) as usize).iter().all(|b| *b == 0);
        pieces.sort_by_key(|(at, n)| at + n);
        let last = pieces.split_off(pieces.len() - 1);
        return Some(!last.iter().chain(pieces.iter().filter(|_| holes)).any(none));
    }
    let c = crate::open(p).ok();
    let of = |k: Kind| c.iter().flat_map(|c| &c.tracks).filter(move |t| t.kind == k).flat_map(|t| t.samples.iter().map(|s| (s.offset, s.size))).filter(|s| s.1 > 0);
    let pictures: Vec<(u64, u32)> = of(Kind::Video).collect();
    if pictures.is_empty() {
        let first = of(Kind::Audio).map(|s| s.0).min().filter(|_| holes && !ends)?;
        let some = |at: u64, to: u64| {
            let mut p = crate::Peek::new(&r, 1 << 20);
            (at..to).step_by(1 << 16).any(|x| p.get(x, ((to - x) as usize).min(1 << 16)).iter().any(|b| *b != 0))
        };
        let quarter = r.len - r.len / 4;
        return (!some(quarter.max(first), r.len) && some(first, quarter.min(first + (4 << 20)).max(first))).then_some(false);
    }
    let step = pictures.len().div_ceil(20_000);
    let mut pictures: Vec<(u64, u32)> = pictures.into_iter().collect();
    pictures.sort_unstable();
    let some = |s: &(u64, u32)| r.read_some(s.0, (s.1 as usize).min(64)).iter().any(|b| *b != 0);
    Some(pictures.iter().step_by(step).chain(pictures.last()).all(some))
}
/// Where the pictures of a TIFF or a camera RAW lie (strips, tiles, previews; the pixels of Fujifilm), when it is one.
fn raw_pieces(r: &Reader) -> Option<Vec<(u64, u64)>> {
    let h = r.read_some(0, 108);
    let is = |a: usize, b: &[u8]| h.get(a..a + b.len()) == Some(b);
    let mut v = vec![];
    if is(0, b"II*\0") || is(0, b"MM\0*") || is(0, b"IIRO") || is(0, b"IIRS") || is(0, b"MMOR") {
        tiff(r, is(0, b"II"), &mut v)?;
    } else if is(0, b"FUJIFILMCCD-RAW") {
        let int = |k: usize| h.get(84 + k * 4..88 + k * 4).map(|b| b.iter().fold(0u64, |x, y| x << 8 | *y as u64));
        v = (0..3).filter_map(|k| Some((int(k * 2)?, int(k * 2 + 1)?))).collect();
    } else {
        return None;
    }
    v.retain(|(at, n)| *n > 0 && at + n <= r.len);
    Some(v)
}
/// Chunks one after the other, whose sizes do not count their heads; that of the sound may be unknown.
fn caf(r: &Reader) -> Option<bool> {
    let (mut at, mut data) = (8u64, false);
    while at + 12 <= r.len {
        let h = r.read_some(at, 12);
        let n = i64::from_be_bytes(h.get(4..12)?.try_into().ok()?);
        if n < 0 {
            return None;
        }
        data |= h.starts_with(b"data");
        at = at.saturating_add(12).saturating_add(n as u64);
        if at > r.len {
            return Some(false);
        }
    }
    Some(data && at == r.len)
}
/// The last page: there to its end, and marked as the last one.
fn ogg(r: &Reader) -> Option<bool> {
    // (a page is at most 65,307 bytes)
    let n = r.len.min(1 << 17);
    let d = r.read_some(r.len - n, n as usize);
    let at = (0..d.len().saturating_sub(3)).rev().find(|i| d[*i..].starts_with(b"OggS\0"))?;
    let page = &d[at..];
    let Some(k) = page.get(26) else { return Some(false) };
    let Some(sizes) = page.get(27..27 + *k as usize) else { return Some(false) };
    let end = 27 + *k as usize + sizes.iter().map(|b| *b as usize).sum::<usize>();
    // (a page of which the first letters alone are there)
    if end > page.len() || end < page.len() && b"OggS".starts_with(&page[end..]) {
        return Some(false);
    }
    // (a stream that was cut off has no last page: nothing is said)
    (page[5] & 4 != 0).then_some(true)
}
fn gif(r: &Reader) -> bool {
    let mut p = crate::Peek::new(r, 1 << 16);
    let table = |b: u8| if b & 0x80 != 0 { 3u64 << ((b & 7) + 1) } else { 0 };
    let Some(b) = p.get(10, 1).first().copied() else { return false };
    let mut at = 13 + table(b);
    loop {
        let sub = match p.get(at, 1).first() {
            Some(0x3b) => return true,
            Some(0x21) => at + 2,
            Some(0x2c) => {
                let Some(b) = p.get(at + 9, 1).first().copied() else { return false };
                at + 10 + table(b) + 1
            }
            _ => return false,
        };
        at = sub;
        loop {
            match p.get(at, 1).first() {
                Some(0) => break at += 1,
                Some(n) => at += 1 + *n as u64,
                None => return false,
            }
        }
    }
}
/// The chunks of its pictures, where the tables behind the heads say that they lie.
fn exr(r: &Reader) -> Option<bool> {
    let h = r.read_some(0, 8);
    let flags = u32::from_le_bytes(h.get(4..8)?.try_into().ok()?);
    let (tiled, many, deep) = (flags & 0x200 != 0, flags & 0x1000 != 0, flags & 0x800 != 0);
    let d = r.read_some(8, 1 << 20);
    let mut at = 0usize;
    let mut count = 0u64;
    loop {
        if many && d.get(at) == Some(&0) {
            at += 1;
            break;
        }
        // a head: names, kinds, sizes and values, to an empty name
        let (mut chunks, mut window, mut lines, mut tile) = (None, None, 1u64, None);
        while d.get(at) != Some(&0) {
            let text = |at: usize| -> Option<(&[u8], usize)> {
                let n = d.get(at..)?.iter().take(256).position(|b| *b == 0)?;
                Some((&d[at..at + n], at + n + 1))
            };
            let Some((name, next)) = text(at) else { return Some(false) };
            let Some((_, next)) = text(next) else { return Some(false) };
            let Some(n) = d.get(next..next + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize) else { return Some(false) };
            let Some(v) = d.get(next + 4..(next + 4).checked_add(n)?) else { return Some(false) };
            let int = |k: usize| v.get(k * 4..k * 4 + 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i64);
            match name {
                b"chunkCount" => chunks = int(0),
                b"dataWindow" => window = Some((int(2)? - int(0)? + 1, int(3)? - int(1)? + 1)),
                // (lines that are coded together, by the kind of compression)
                b"compression" => lines = *[1u64, 1, 1, 16, 32, 16, 32, 32, 32, 256].get(*v.first()? as usize)?,
                b"tiles" => tile = Some((int(0)?, int(1)?, *v.get(8)?)),
                _ => {}
            }
            at = next + 4 + n;
        }
        at += 1;
        let own = match (chunks, window) {
            (Some(n), _) if many => n,
            (_, Some((w, h))) if w > 0 && h > 0 => match tile {
                Some((tw, th, 0 | 16)) if tiled && tw > 0 && th > 0 => (w as u64).div_ceil(tw as u64).checked_mul((h as u64).div_ceil(th as u64))? as i64,
                // (pictures of several sizes)
                Some(_) if tiled => return None,
                _ => (h as u64).div_ceil(lines) as i64,
            },
            _ => return None,
        };
        count = count.checked_add(u64::try_from(own).ok()?)?;
        if !many {
            break;
        }
    }
    if count == 0 || count > 1 << 22 || deep {
        return None;
    }
    let table = r.read_some(8 + at as u64, count as usize * 8);
    if (table.len() as u64) < count * 8 {
        return Some(false);
    }
    let of: Vec<u64> = table.chunks_exact(8).map(|b| u64::from_le_bytes(b.try_into().expect("eight"))).collect();
    let last = *of.iter().max()?;
    let head = if many { 4 } else { 0 } + if tiled { 16 } else { 4 };
    let Some(n) = r.read_some(last.checked_add(head)?, 4).get(..4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64) else { return Some(false) };
    Some(!of.contains(&0) && last + head + 4 + n <= r.len)
}
/// A header without a word of what it is: as many points as it says, or the foot that newer ones have.
fn tga(r: &Reader) -> Option<bool> {
    let h = r.read_some(0, 18);
    let le = |a: usize| h.get(a..a + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u64);
    let (w, hi, bytes) = (le(12)?, le(14)?, (*h.get(16)? as u64).div_ceil(8));
    if w * hi * bytes == 0 || bytes > 4 {
        return None;
    }
    let colours = if h[1] == 1 { le(5)? * (h[7] as u64).div_ceil(8) } else { 0 };
    let first = 18 + h[0] as u64 + colours;
    match h[2] {
        1..=3 => Some(first + w * hi * bytes <= r.len),
        9..=11 => {
            let mut p = crate::Peek::new(r, 1 << 16);
            let (mut at, mut left) = (first, w * hi);
            while left > 0 {
                let Some(b) = p.get(at, 1).first().copied() else { return Some(false) };
                let n = (b & 0x7f) as u64 + 1;
                at += 1 + if b & 0x80 != 0 { bytes } else { n * bytes };
                left = left.saturating_sub(n)
            }
            Some(at <= r.len)
        }
        _ => None,
    }
}
/// Frames that say how long they are: the last one of those that follow each other is there, or it is not.
fn adts(r: &Reader) -> Option<bool> {
    let n = r.len.min(1 << 16);
    let d = r.read_some(r.len - n, n as usize);
    let frame = |i: usize| -> Option<usize> {
        let h = d.get(i..i + 7)?;
        let n = (h[3] as usize & 3) << 11 | (h[4] as usize) << 3 | h[5] as usize >> 5;
        (h[0] == 0xff && h[1] & 0xf6 == 0xf0 && n >= 7).then_some(n)
    };
    // (a chain of at least four that begins in what is looked at)
    let starts = |i: usize| {
        let mut at = i;
        for _ in 0..4 {
            at += frame(at)?;
        }
        Some(at)
    };
    let mut at = (0..d.len()).find_map(starts)?;
    while let Some(n) = frame(at) {
        at += n
    }
    // (what is behind the last one: less than a head, or a tag)
    (at > d.len() || at < d.len() && d.len() - at < 7).then_some(false)
}
/// The end of its code stream, the last thing that is in it.
fn jpeg2000(r: &Reader, raw: bool) -> Option<bool> {
    let ends = |at: u64| at >= 2 && r.read_some(at - 2, 2) == [0xff, 0xd9];
    if raw {
        return Some(ends(r.len));
    }
    let mut at = 0u64;
    let mut code = false;
    while at + 8 <= r.len {
        let h = r.read_some(at, 16);
        let n = match u32::from_be_bytes(h.get(..4)?.try_into().ok()?) as u64 {
            0 => r.len - at,
            1 => u64::from_be_bytes(h.get(8..16)?.try_into().ok()?),
            n => n,
        };
        if n < 8 || at.checked_add(n).is_none_or(|e| e > r.len) {
            return Some(false);
        }
        if h.get(4..8) == Some(b"jp2c") {
            code = ends(at + n);
            if !code {
                return Some(false);
            }
        }
        at += n
    }
    Some(code)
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
fn tiff(r: &Reader, small: bool, pieces: &mut Vec<(u64, u64)>) -> Option<bool> {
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
        if [&strips, &tiles, &preview].iter().any(|(from, len)| from.iter().zip(len).any(|(a, n)| a + n > r.len)) {
            return Some(false);
        }
        pieces.extend([strips, tiles, preview].into_iter().flat_map(|(from, len)| from.into_iter().zip(len)));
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
    /// A picture of four by thirty-two, sixteen lines or four by sixteen points a chunk.
    fn exr_of(tiled: bool) -> Vec<u8> {
        let mut d = vec![0x76, 0x2f, 0x31, 1, 2, if tiled { 2 } else { 0 }, 0, 0];
        let mut put = |name: &str, kind: &str, v: &[u8]| {
            d.extend([name.as_bytes(), &[0], kind.as_bytes(), &[0]].concat());
            d.extend((v.len() as u32).to_le_bytes());
            d.extend(v)
        };
        put("compression", "compression", &[3]);
        put("dataWindow", "box2i", &[0i32, 0, 3, 31].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>());
        if tiled {
            put("tiles", "tiledesc", &[4, 0, 0, 0, 16, 0, 0, 0, 0])
        }
        d.push(0);
        let head = if tiled { 16 } else { 4 };
        let from = d.len() as u64 + 16;
        let second = from + head as u64 + 4 + 30;
        d.extend([from, second].iter().flat_map(|x| x.to_le_bytes()));
        for n in [30u32, 25] {
            d.extend(vec![0u8; head]);
            d.extend(n.to_le_bytes());
            d.extend(vec![6u8; n as usize])
        }
        d
    }
    /// Room that was taken and not written to: a movie whose pictures are noughts, sound that may be silence.
    #[test]
    fn what_was_not_written_yet() {
        let mut d = vec![7u8; 200_000];
        let p = file("w1.bin", &d);
        assert_eq!(written(&p, false), Some(true));
        d[100_000..].fill(0);
        let p = file("w2.wav", &d);
        assert_eq!((written(&p, false), written(&p, true)), (None, None));
        let _ = (std::fs::remove_file(p), std::fs::remove_file(file("w1.bin", &d)));
    }
    /// A camera RAW whose room is there and whose last strip is noughts was not written yet; written to its end, it was.
    #[test]
    fn a_raw_whose_pixels_are_not_there_yet() {
        let mut tif = b"II*\0\x08\0\0\0\x02\0".to_vec();
        for (tag, v) in [(273u16, 100u32), (279, 400_000)] {
            tif.extend(tag.to_le_bytes());
            tif.extend(4u16.to_le_bytes());
            tif.extend(1u32.to_le_bytes());
            tif.extend(v.to_le_bytes())
        }
        tif.extend([0; 4]);
        tif.resize(100, 0);
        tif.extend((0..400_000u32).map(|i| (i % 251) as u8 | 1));
        let mut room = tif.clone();
        room[250_000..].fill(0);
        let (p, q) = (file("r1.dng", &tif), file("r2.dng", &room));
        assert_eq!((written(&p, false), written(&q, false), whole(&q)), (Some(true), Some(false), Some(true)));
        let _ = (std::fs::remove_file(p), std::fs::remove_file(q));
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
        let orf = [&b"IIRO"[..], &tif[4..]].concat();
        let mut raf = [&b"FUJIFILMCCD-RAW "[..], &[7; 68]].concat();
        [120u32, 30, 150, 20, 170, 50].iter().for_each(|v| raf.extend(v.to_be_bytes()));
        raf.resize(220, 9);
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
            ("orf", orf),
            ("raf", raf),
            ("caf", [&b"caff\0\x01\0\0desc"[..], &32u64.to_be_bytes(), &[1; 32], b"data", &40u64.to_be_bytes(), &[5; 40]].concat()),
            ("gif", [&b"GIF89a\x04\0\x04\0\x80\0\0"[..], &[1; 6], &[0x21, 0xf9, 4, 0, 1, 0, 0, 0], &[0x2c, 0, 0, 0, 0, 4, 0, 4, 0, 0, 2, 3, 9, 9, 9, 2, 7, 7, 0], &[0x3b]].concat()),
            ("exr", exr_of(false)),
            ("tiled.exr", exr_of(true)),
            ("a.tga", [&[0u8, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 3, 0, 24, 0][..], &[8; 36]].concat()),
            ("b.tga", [&[0u8, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 3, 0, 24, 0][..], &[0x85, 1, 2, 3, 0x05], &[9; 18]].concat()),
            ("jp2", [&[0u8, 0, 0, 12, b'j', b'P', b' ', b' ', 13, 10, 0x87, 10][..], &bx(b"ftyp", 12), &bx(b"jp2h", 20), &[0, 0, 0, 0, b'j', b'p', b'2', b'c', 0xff, 0x4f, 0xff, 0x51, 1, 2, 3, 0xff, 0xd9]].concat()),
            ("j2k", [&[0xff, 0x4f, 0xff, 0x51][..], &[3; 30], &[0xff, 0xd9]].concat()),
            ("mpg", [&[0, 0, 1, 0xba][..], &[0x44; 40], &[0, 0, 1, 0xb9]].concat()),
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
        assert_eq!(whole(&file("ts", &[0x47; 188 * 4 - 20])), Some(false), "a packet that is not there to its end");
        // pages: the last one, one that is not the last, one that is cut
        let page = |kind: u8, n: u8| [&b"OggS\0"[..], &[kind], &[0; 20], &[1, n], &vec![7u8; n as usize]].concat();
        let d = [page(2, 30), page(0, 200), page(4, 100)].concat();
        for n in 0..=d.len() {
            let w = whole(&file("ogg", &d[..n]));
            let joint = n == 58 || n == 58 + 228;
            assert_eq!(w, if n == d.len() { Some(true) } else if joint { None } else { Some(false) }, "ogg: {n}");
        }
        // frames of sound that say how long they are
        let frame = |n: usize| { let mut f = vec![0xff, 0xf1, 0x50, 0x80 | (n >> 11) as u8, (n >> 3) as u8, (n << 5) as u8 | 0x1f, 0xfc]; f.resize(n, 5); f };
        let d: Vec<u8> = (0..8).flat_map(|k| frame(100 + k)).collect();
        assert!(ends_with_a_piece(&file("aac", &d)) && !ends_with_a_piece(&file("aac", &d[..d.len() - 50])) && ends_with_a_piece(&file("ts", &[0x47; 188 * 4])) && !ends_with_a_piece(&file("ps", &[0, 0, 1, 0xba, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18])));
        assert_eq!((whole(&file("aac", &d)), whole(&file("aac", &d[..d.len() - 50])), whole(&file("aac", &d[..d.len() - 104])), whole(&file("aac", &d[..d.len() - 107]))), (None, Some(false), Some(false), None));
        assert_eq!(whole(&file("frag", &[bx(b"ftyp", 8), bx(b"moov", 30), bx(b"moof", 8), bx(b"mdat", 50)].concat())), None);
    }
}
