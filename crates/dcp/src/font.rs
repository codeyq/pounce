//! The font of a cinema's subtitles (ST 428-7 5.11: OpenType, ISO/IEC 14496-22, whose outlines are TrueType, clause 5.3, or CFF, clause 5.4; the
//! resource of a timed text track file is application/x-font-opentype, ST 429-5 Table A.6): a file of its own made of the tables of an installed one,
//! of which a large one keeps the letters that are used, of either kind of outlines (ST 429-2 8.5.2: not larger than 10 MB). What its maker does not
//! let be embedded is not.
use std::collections::BTreeSet;

/// The tables that a font needs to be drawn with (ISO/IEC 14496-22 clause 5), and those that place its letters.
pub const TABLES: [&[u8; 4]; 19] = [
    b"head", b"hhea", b"maxp", b"hmtx", b"OS/2", b"name", b"cmap", b"post", b"glyf", b"loca", b"cvt ", b"fpgm", b"prep", b"CFF ", b"GDEF", b"GSUB", b"GPOS",
    b"kern", b"gasp",
];
/// ST 429-2 8.5.2.
pub const LARGEST: usize = 10_000_000;
type Tables = [([u8; 4], Vec<u8>)];

use pn_sfnt::{Glyf, Permits, u16_at, u32_at};
fn table<'a>(t: &'a Tables, tag: &[u8; 4]) -> Option<&'a [u8]> {
    t.iter().find(|x| x.0 == *tag).map(|x| x.1.as_slice())
}
/// Why a font is not put into a package, in words that follow its name; None: it may be (OS/2 fsType: ISO/IEC 14496-22 5.1.9).
pub fn refused(t: &Tables) -> Option<&'static str> {
    let may = Permits::of(table(t, b"OS/2"));
    match () {
        _ if may.none() => Some("does not allow to be embedded"),
        _ if may.bitmaps_only() => Some("allows to embed its pictures alone"),
        _ if table(t, b"glyf").is_none() && table(t, b"CFF ").is_none() => Some("has no outlines of TrueType or CFF"),
        _ => None,
    }
}
/// The tables of a font file (the first font of a collection).
pub fn read(b: &[u8]) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    pn_sfnt::tables(b)
}
/// The glyph of a character (cmap formats 4 and 12).
fn glyph(cmap: &[u8], c: u32) -> Option<usize> {
    pn_sfnt::Cmap::of(cmap)?.glyph(c)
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
    if Permits::of(table(t, b"OS/2")).whole_only() {
        return Err("is larger than 10 MB and allows no part of it to be embedded".into());
    }
    let small = fewer(&own, used).ok_or("is larger than 10 MB, and letters cannot be taken out of it")?;
    let n: usize = small.iter().map(|x| x.1.len()).sum();
    if n > LARGEST { Err("is larger than 10 MB".into()) } else { Ok(write(small)) }
}
/// The same font with the outlines of what is used alone (glyf and loca: ISO/IEC 14496-22 5.3; or CFF): every glyph keeps its number.
fn fewer(t: &Tables, used: &BTreeSet<char>) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    if table(t, b"glyf").is_none() {
        return fewer_cff(t, used);
    }
    let (glyf, loca, head, maxp, cmap) = (table(t, b"glyf")?, table(t, b"loca")?, table(t, b"head")?, table(t, b"maxp")?, table(t, b"cmap")?);
    let (n, long) = (u16_at(maxp, 4)?, u16_at(head, 50)? == 1);
    let at = |g: usize| if long { u32_at(loca, 4 * g) } else { u16_at(loca, 2 * g).map(|x| 2 * x) };
    let g = Glyf { count: n, outline: &|g| glyf.get(at(g as usize)?..at(g as usize + 1)?).map(<[u8]>::to_vec) };
    // (the first four glyphs, and what the others are put together of)
    let cmap = pn_sfnt::Cmap::of(cmap)?;
    let first: BTreeSet<u16> = (0..4.min(n) as u16).chain(used.iter().filter_map(|c| cmap.glyph(*c as u32)).filter(|g| *g < n).map(|g| g as u16)).collect();
    let keep = pn_sfnt::with_parts(first, &g)?;
    let (g2, l2) = pn_sfnt::glyf_loca(&keep, &g, false)?;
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
/// The same of CFF outlines (Adobe Technical Note 5176): the charstrings of the glyphs that are used (and of the first four) as they were, every
/// other one empty, each glyph with its number and its name or CID; none of the tables that put other glyphs in their place.
fn fewer_cff(t: &Tables, used: &BTreeSet<char>) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    let (cff, cmap) = (pn_sfnt::cff::Cff::read(table(t, b"CFF ")?)?, pn_sfnt::Cmap::of(table(t, b"cmap")?)?);
    let n = cff.glyphs();
    let keep: BTreeSet<u16> = (0..4.min(n) as u16).chain(used.iter().filter_map(|c| cmap.glyph(*c as u32)).filter(|g| *g < n).map(|g| g as u16)).collect();
    let thin = cff.thinned(&keep)?;
    Some(t.iter().filter(|x| !matches!(&x.0, b"GSUB" | b"GPOS" | b"GDEF" | b"kern")).map(|x| (x.0, if &x.0 == b"CFF " { thin.clone() } else { x.1.clone() })).collect())
}
/// An sfnt file (ISO/IEC 14496-22 4.5): the directory in the order of the tags, its checksums, that of the whole in head.
fn write(tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    pn_sfnt::write(tables)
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
        assert_eq!(pn_sfnt::checksum(&f), 0xb1b0_afba, "the checksum of the whole");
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
    /// A CFF font of more than 10 MB (Hiragino Sans GB of macOS) keeps the outlines of the letters that are used and of the first four glyphs, each
    /// where it was; every other glyph is empty; it is an OpenType font of CFF outlines with sound checksums, far smaller.
    #[test]
    fn a_large_cff_font_keeps_what_is_used() {
        let Ok(b) = std::fs::read("/System/Library/Fonts/Hiragino Sans GB.ttc") else { return eprintln!("SKIPPED: no Hiragino Sans GB") };
        let t = read(&b).unwrap();
        assert!(t.iter().filter(|x| TABLES.contains(&&x.0)).map(|x| x.1.len()).sum::<usize>() > LARGEST && table(&t, b"glyf").is_none());
        let f = file(&t, &chars("字幕 ok")).unwrap();
        assert!(f.len() < 3_000_000 && &f[..4] == b"OTTO" && pn_sfnt::checksum(&f) == 0xb1b0_afba, "{}", f.len());
        let again = read(&f).unwrap();
        assert!(missing(&again, &chars("字幕 ok")).is_empty() && table(&again, b"GSUB").is_none());
        let (a, z) = (pn_sfnt::cff::Cff::read(table(&t, b"CFF ").unwrap()).unwrap(), pn_sfnt::cff::Cff::read(table(&again, b"CFF ").unwrap()).unwrap());
        let g = |t: &Tables, c: char| glyph(table(t, b"cmap").unwrap(), c as u32).unwrap() as u16;
        assert_eq!(z.glyphs(), a.glyphs());
        for c in ['字', '幕', 'o', 'k'] {
            assert_eq!((g(&again, c), z.charstring(g(&again, c))), (g(&t, c), a.charstring(g(&t, c))), "{c}");
        }
        assert_eq!(z.charstring(g(&t, '猫')), Some(&[14u8][..]), "what is not used draws nothing");
        assert_eq!(table(&again, b"hmtx"), table(&t, b"hmtx"), "every glyph keeps its advance");
    }
    /// The bytes of a part: every glyph where it was, those that are kept as they were and filled to four bytes, long offsets, and none of the
    /// tables that put other glyphs in their place.
    #[test]
    fn the_bytes_of_a_part() {
        // 4 is made of 5, whose description has an odd length; 6 is not used
        let composite = vec![0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 5, 1, 1];
        let odd: Vec<u8> = (1..=13).collect();
        let glyphs = [vec![7u8; 12], vec![], vec![], vec![], composite.clone(), odd.clone(), vec![5u8; 8]];
        let (mut glyf, mut loca) = (vec![], vec![]);
        for g in &glyphs {
            loca.extend((glyf.len() as u32).to_be_bytes());
            glyf.extend(g);
        }
        loca.extend((glyf.len() as u32).to_be_bytes());
        let (mut head, mut maxp) = (vec![0u8; 54], vec![0u8; 6]);
        (head[51], maxp[5]) = (1, 7);
        let mut cmap: Vec<u8> = vec![0, 0, 0, 1, 0, 3, 0, 10, 0, 0, 0, 12, 0, 12, 0, 0, 0, 0, 0, 28, 0, 0, 0, 0, 0, 0, 0, 1];
        for v in ['B' as u32, 'B' as u32, 4] {
            cmap.extend(v.to_be_bytes());
        }
        let t = vec![(*b"glyf", glyf), (*b"loca", loca), (*b"head", head), (*b"maxp", maxp), (*b"cmap", cmap), (*b"GSUB", vec![1, 2]), (*b"kern", vec![3])];
        let small = fewer(&t, &chars("B")).unwrap();
        let want: Vec<u8> = [vec![7u8; 12], composite, odd, vec![0, 0, 0]].concat();
        assert_eq!(table(&small, b"glyf"), Some(&want[..]));
        let loca: Vec<u32> = table(&small, b"loca").unwrap().chunks(4).map(|c| u32::from_be_bytes(c.try_into().unwrap())).collect();
        assert_eq!(loca, [0, 12, 12, 12, 12, 28, 44, 44]);
        assert_eq!((table(&small, b"head").map(|h| h[51]), table(&small, b"GSUB"), table(&small, b"kern")), (Some(1), None, None));
        let f = write(small);
        assert_eq!((&f[..4], pn_sfnt::checksum(&f)), (&[0u8, 1, 0, 0][..], 0xb1b0_afba));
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
