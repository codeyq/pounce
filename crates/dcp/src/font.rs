//! The font of a cinema's subtitles (ST 428-7 5.11: OpenType, ISO/IEC 14496-22): a file of its own made of the tables of an installed one, of which
//! a large one keeps the letters that are used (ST 429-2 8.5.2: not larger than 10 MB). What its maker does not let be embedded is not.
use std::collections::{BTreeMap, BTreeSet};

/// The tables that a font needs to be drawn with (ISO/IEC 14496-22 clause 5), and those that place its letters.
pub const TABLES: [&[u8; 4]; 19] = [
    b"head", b"hhea", b"maxp", b"hmtx", b"OS/2", b"name", b"cmap", b"post", b"glyf", b"loca", b"cvt ", b"fpgm", b"prep", b"CFF ", b"GDEF", b"GSUB", b"GPOS",
    b"kern", b"gasp",
];
/// ST 429-2 8.5.2.
pub const LARGEST: usize = 10_000_000;
type Tables = [([u8; 4], Vec<u8>)];

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize)
}
fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}
fn table<'a>(t: &'a Tables, tag: &[u8; 4]) -> Option<&'a [u8]> {
    t.iter().find(|x| x.0 == *tag).map(|x| x.1.as_slice())
}
/// Why a font is not put into a package, in words that follow its name; None: it may be (OS/2 fsType: ISO/IEC 14496-22 5.1.9).
pub fn refused(t: &Tables) -> Option<&'static str> {
    let kind = table(t, b"OS/2").and_then(|b| u16_at(b, 8)).unwrap_or(0);
    match () {
        _ if kind & 0x000f == 0x0002 => Some("does not allow to be embedded"),
        _ if kind & 0x0200 != 0 => Some("allows to embed its pictures alone"),
        _ if table(t, b"glyf").is_none() && table(t, b"CFF ").is_none() => Some("has no outlines of TrueType or CFF"),
        _ => None,
    }
}
/// The tables of a font file (the first font of a collection).
pub fn read(b: &[u8]) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    let at = if b.get(..4)? == b"ttcf" { u32_at(b, 12)? } else { 0 };
    (0..u16_at(b, at + 4)?)
        .map(|i| {
            let e = at + 12 + 16 * i;
            let (from, n) = (u32_at(b, e + 8)?, u32_at(b, e + 12)?);
            Some((b.get(e..e + 4)?.try_into().ok()?, b.get(from..from.checked_add(n)?)?.to_vec()))
        })
        .collect()
}
/// The glyph of a character (cmap formats 4 and 12).
fn glyph(cmap: &[u8], c: u32) -> Option<usize> {
    let n = u16_at(cmap, 2)?;
    let mut best = None;
    for i in 0..n {
        let (p, e, at) = (u16_at(cmap, 4 + 8 * i)?, u16_at(cmap, 6 + 8 * i)?, u32_at(cmap, 8 + 8 * i)?);
        let format = u16_at(cmap, at)?;
        let unicode = p == 0 && e != 5 || p == 3 && matches!(e, 1 | 10);
        if unicode && (format == 12 || format == 4 && best.is_none()) {
            best = Some((at, format));
        }
    }
    let (at, format) = best?;
    if format == 12 {
        let groups = u32_at(cmap, at + 12)?;
        for g in 0..groups {
            let e = at + 16 + 12 * g;
            let (a, b) = (u32_at(cmap, e)?, u32_at(cmap, e + 4)?);
            if (a..=b).contains(&(c as usize)) {
                return Some(u32_at(cmap, e + 8)? + c as usize - a);
            }
        }
        return None;
    }
    let c = usize::try_from(c).ok().filter(|c| *c < 0xffff)?;
    let segs = u16_at(cmap, at + 6)? / 2;
    for s in 0..segs {
        let end = u16_at(cmap, at + 14 + 2 * s)?;
        if c > end {
            continue;
        }
        let of = |k: usize| at + 16 + 2 * segs * k + 2 * s;
        let start = u16_at(cmap, of(1))?;
        if c < start {
            return None;
        }
        let (delta, range) = (u16_at(cmap, of(2))?, u16_at(cmap, of(3))?);
        if range == 0 {
            return Some((c + delta) & 0xffff).filter(|g| *g > 0);
        }
        let g = u16_at(cmap, of(3) + range + 2 * (c - start))?;
        return (g > 0).then_some((g + delta) & 0xffff);
    }
    None
}
/// The characters of a text that a font does not have (spaces and controls are in every one).
pub fn missing(t: &Tables, used: &BTreeSet<char>) -> Vec<char> {
    let cmap = table(t, b"cmap").unwrap_or(&[]);
    used.iter().filter(|c| !c.is_whitespace() && !c.is_control() && glyph(cmap, **c as u32).is_none_or(|g| g == 0)).copied().collect()
}
/// The file of a font. One that is larger than `LARGEST` keeps the outlines of the characters that are used, and none of the tables that put others in
/// their place.
pub fn file(t: &Tables, used: &BTreeSet<char>) -> Result<Vec<u8>, String> {
    if let Some(why) = refused(t) {
        return Err(why.into());
    }
    let own: Vec<([u8; 4], Vec<u8>)> = t.iter().filter(|x| TABLES.contains(&&x.0)).cloned().collect();
    if own.iter().map(|x| x.1.len()).sum::<usize>() <= LARGEST {
        return Ok(write(own));
    }
    if table(t, b"OS/2").and_then(|b| u16_at(b, 8)).unwrap_or(0) & 0x0100 != 0 {
        return Err("is larger than 10 MB and allows no part of it to be embedded".into());
    }
    let small = fewer(&own, used).ok_or("is larger than 10 MB, and letters cannot be taken out of it")?;
    let n: usize = small.iter().map(|x| x.1.len()).sum();
    if n > LARGEST { Err("is larger than 10 MB".into()) } else { Ok(write(small)) }
}
/// The same font with the outlines of what is used alone (glyf and loca: ISO/IEC 14496-22 5.3): every glyph keeps its number.
fn fewer(t: &Tables, used: &BTreeSet<char>) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    let (glyf, loca, head, maxp, cmap) = (table(t, b"glyf")?, table(t, b"loca")?, table(t, b"head")?, table(t, b"maxp")?, table(t, b"cmap")?);
    let (n, long) = (u16_at(maxp, 4)?, u16_at(head, 50)? == 1);
    let at = |g: usize| if long { u32_at(loca, 4 * g) } else { u16_at(loca, 2 * g).map(|x| 2 * x) };
    // (the first four glyphs, and what the others are put together of)
    let mut keep: BTreeSet<usize> = (0..4.min(n)).collect();
    keep.extend(used.iter().filter_map(|c| glyph(cmap, *c as u32)).filter(|g| *g < n));
    let mut todo: Vec<usize> = keep.iter().copied().collect();
    while let Some(g) = todo.pop() {
        let (a, b) = (at(g)?, at(g + 1)?);
        let d = glyf.get(a..b)?;
        if d.len() < 10 || i16::from_be_bytes([d[0], d[1]]) >= 0 {
            continue;
        }
        let mut i = 10;
        loop {
            let (flags, part) = (u16_at(d, i)?, u16_at(d, i + 2)?);
            if part < n && keep.insert(part) {
                todo.push(part);
            }
            i += 4 + if flags & 1 != 0 { 4 } else { 2 };
            i += if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
            if flags & 0x20 == 0 {
                break;
            }
        }
    }
    let (mut g2, mut l2) = (vec![], vec![]);
    for g in 0..n {
        l2.extend((g2.len() as u32).to_be_bytes());
        if keep.contains(&g) {
            g2.extend(glyf.get(at(g)?..at(g + 1)?)?);
            g2.resize(g2.len().next_multiple_of(4), 0);
        }
    }
    l2.extend((g2.len() as u32).to_be_bytes());
    let mut h2 = head.to_vec();
    h2.get_mut(50..52)?.copy_from_slice(&[0, 1]);
    Some(
        t.iter()
            .filter(|x| !matches!(&x.0, b"GSUB" | b"GPOS" | b"GDEF" | b"kern"))
            .map(|x| {
                let d = match &x.0 {
                    b"glyf" => g2.clone(),
                    b"loca" => l2.clone(),
                    b"head" => h2.clone(),
                    _ => x.1.clone(),
                };
                (x.0, d)
            })
            .collect(),
    )
}
fn sum(b: &[u8]) -> u32 {
    b.chunks(4).fold(0u32, |a, c| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        a.wrapping_add(u32::from_be_bytes(w))
    })
}
/// An sfnt file (ISO/IEC 14496-22 4.5): the directory in the order of the tags, its checksums, that of the whole in head.
fn write(tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let mut t: BTreeMap<[u8; 4], Vec<u8>> = tables.into_iter().collect();
    if let Some(h) = t.get_mut(b"head").and_then(|h| h.get_mut(8..12)) {
        h.fill(0);
    }
    let n = t.len().max(1) as u16;
    let log = n.ilog2() as u16;
    let mut o = if t.contains_key(b"CFF ") { b"OTTO".to_vec() } else { vec![0, 1, 0, 0] };
    for v in [n, 16 << log, log, 16 * n - (16 << log)] {
        o.extend(v.to_be_bytes());
    }
    let mut at = 12 + 16 * t.len();
    for (tag, d) in &t {
        o.extend(tag);
        for v in [sum(d), at as u32, d.len() as u32] {
            o.extend(v.to_be_bytes());
        }
        at += d.len().next_multiple_of(4);
    }
    let mut head = None;
    for (tag, d) in &t {
        if tag == b"head" {
            head = Some(o.len());
        }
        o.extend(d);
        o.resize(o.len().next_multiple_of(4), 0);
    }
    if let Some(h) = head {
        let all = 0xb1b0_afbau32.wrapping_sub(sum(&o));
        o[h + 8..h + 12].copy_from_slice(&all.to_be_bytes());
    }
    o
}
#[cfg(test)]
mod tests {
    use super::*;
    fn chars(s: &str) -> BTreeSet<char> {
        s.chars().collect()
    }
    /// STIX Two Text of macOS (SIL Open Font License) read, written again and read: the same tables, sound checksums; it has Latin letters and no Han.
    #[test]
    fn a_font_is_written_again() {
        let Ok(b) = std::fs::read("/System/Library/Fonts/Supplemental/STIXTwoText.ttf") else { return eprintln!("SKIPPED: no STIX Two Text") };
        let t = read(&b).unwrap();
        assert_eq!(missing(&t, &chars("Aé ﬁ\n中")), vec!['中']);
        let f = file(&t, &chars("Aé")).unwrap();
        assert_eq!(sum(&f), 0xb1b0_afba, "the checksum of the whole");
        let again = read(&f).unwrap();
        for (tag, d) in again.iter().filter(|x| x.0 != *b"head") {
            assert_eq!(Some(d.as_slice()), table(&t, tag), "{}", String::from_utf8_lossy(tag));
        }
        assert!(missing(&again, &chars("Aé")).is_empty());
    }
    /// A font of 55 MB (Heiti SC of macOS) keeps the letters that are used, and those that they are made of; each where it was.
    #[test]
    fn a_large_font_keeps_what_is_used() {
        let Ok(b) = std::fs::read("/System/Library/Fonts/STHeiti Light.ttc") else { return eprintln!("SKIPPED: no Heiti SC") };
        let t = read(&b).unwrap();
        let f = file(&t, &chars("字幕 ok")).unwrap();
        assert!(f.len() < 3_000_000, "{}", f.len());
        let again = read(&f).unwrap();
        let outline = |t: &Tables, c: char| {
            let g = glyph(table(t, b"cmap").unwrap(), c as u32).unwrap();
            let (loca, long) = (table(t, b"loca").unwrap(), u16_at(table(t, b"head").unwrap(), 50) == Some(1));
            let at = |g: usize| if long { u32_at(loca, 4 * g).unwrap() } else { 2 * u16_at(loca, 2 * g).unwrap() };
            table(t, b"glyf").unwrap()[at(g)..at(g + 1)].to_vec()
        };
        for c in ['字', '幕', 'o', 'k'] {
            let (a, b) = (outline(&t, c), outline(&again, c));
            assert!(!a.is_empty() && b.starts_with(&a), "{c}");
        }
        assert!(outline(&again, '猫').is_empty(), "what is not used");
    }
    /// Letters that are put together of others, which are put together of others, keep all of them (ISO/IEC 14496-22 5.3.3.2); every glyph has its number.
    #[test]
    fn parts_of_parts_stay() {
        // 5 = 6 moved; 6 = 7 moved; 7 and 8 are drawn
        let part = |g: u8| vec![0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, g, 1, 1];
        let drawn = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 9, 9];
        let glyphs = [vec![], vec![], vec![], vec![], vec![], part(6), part(7), drawn.clone(), drawn.clone()];
        let (mut glyf, mut loca) = (vec![], vec![]);
        for g in &glyphs {
            loca.extend((glyf.len() as u32).to_be_bytes());
            glyf.extend(g);
        }
        loca.extend((glyf.len() as u32).to_be_bytes());
        let (mut head, mut maxp) = (vec![0u8; 54], vec![0u8; 6]);
        (head[51], maxp[5]) = (1, 9);
        let mut cmap: Vec<u8> = vec![0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12, 0, 12, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0, 0, 0, 0, 1];
        for v in ['A' as u32, 'A' as u32, 5] {
            cmap.extend(v.to_be_bytes());
        }
        let t = vec![(*b"glyf", glyf), (*b"loca", loca), (*b"head", head), (*b"maxp", maxp), (*b"cmap", cmap)];
        let small = fewer(&t, &chars("A")).unwrap();
        let loca = table(&small, b"loca").unwrap();
        let has: Vec<bool> = (0..9).map(|g| u32_at(loca, 4 * g + 4) > u32_at(loca, 4 * g)).collect();
        assert_eq!(has, [false, false, false, false, false, true, true, true, false]);
    }
    /// What its maker does not let be embedded is refused, and what has no outlines.
    #[test]
    fn what_may_not_be_embedded_is_not() {
        let with = |kind: u8, outlines: bool| {
            let mut os2 = vec![0; 78];
            os2[9] = kind;
            let mut t = vec![(*b"OS/2", os2)];
            if outlines {
                t.push((*b"glyf", vec![0; 4]));
            }
            refused(&t)
        };
        assert_eq!(with(2, true), Some("does not allow to be embedded"));
        assert_eq!((with(0, true), with(4, true), with(8, true)), (None, None, None));
        assert!(with(0, false).is_some_and(|w| w.contains("outlines")));
    }
}
