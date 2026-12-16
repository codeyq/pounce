//! Where a mark stands on the letter before it, as a font says it (GPOS, ISO/IEC 14496-22 6.3.3: lookups of type 4, MarkBasePos, of the feature
//! "mark", and of type 6, MarkMarkPos, of "mkmk"; type 9 extends either). Of each the first format: anchors of a mark and of what it stands on.
use crate::{i16_at, u16_at, u32_at};

/// The place of a glyph in a coverage table (formats 1 and 2), none where it is not covered.
fn coverage(b: &[u8], at: usize, g: u16) -> Option<usize> {
    let g = g as usize;
    match u16_at(b, at)? {
        1 => {
            let n = u16_at(b, at + 2)?;
            let (mut lo, mut hi) = (0, n);
            while lo < hi {
                let m = (lo + hi) / 2;
                let x = u16_at(b, at + 4 + 2 * m)?;
                if x == g {
                    return Some(m);
                }
                if x < g { lo = m + 1 } else { hi = m }
            }
            None
        }
        2 => {
            let n = u16_at(b, at + 2)?;
            (0..n).find_map(|k| {
                let r = at + 4 + 6 * k;
                let (a, z, first) = (u16_at(b, r)?, u16_at(b, r + 2)?, u16_at(b, r + 4)?);
                (a <= g && g <= z).then(|| first + g - a)
            })
        }
        _ => None,
    }
}
/// The point of an anchor (formats 1 to 3: the first two numbers), in units of the font.
fn anchor(b: &[u8], at: usize) -> Option<(i32, i32)> {
    matches!(u16_at(b, at)?, 1..=3).then_some(())?;
    Some((i16_at(b, at + 2)? as i32, i16_at(b, at + 4)? as i32))
}
/// The lookups of the features of these tags, by their places in the table, with their types and subtables (an extension as what it extends).
fn lookups(b: &[u8], tag: &[u8; 4]) -> Vec<(u16, usize)> {
    let mut out = vec![];
    let (Some(features), Some(list)) = (u16_at(b, 6), u16_at(b, 8)) else { return out };
    let mut indices: Vec<usize> = vec![];
    for k in 0..u16_at(b, features).unwrap_or(0) {
        let r = features + 2 + 6 * k;
        if b.get(r..r + 4) != Some(&tag[..]) {
            continue;
        }
        let Some(f) = u16_at(b, r + 4).map(|o| features + o) else { continue };
        for i in 0..u16_at(b, f + 2).unwrap_or(0) {
            if let Some(x) = u16_at(b, f + 4 + 2 * i).filter(|x| !indices.contains(x)) {
                indices.push(x)
            }
        }
    }
    indices.sort();
    for x in indices {
        let Some(l) = u16_at(b, list + 2 + 2 * x).map(|o| list + o) else { continue };
        let kind = u16_at(b, l).unwrap_or(0) as u16;
        for s in 0..u16_at(b, l + 4).unwrap_or(0) {
            let Some(at) = u16_at(b, l + 6 + 2 * s).map(|o| l + o) else { continue };
            if kind == 9 {
                if let (Some(1), Some(k), Some(o)) = (u16_at(b, at), u16_at(b, at + 2), u32_at(b, at + 4)) {
                    out.push((k as u16, at + o))
                }
            } else {
                out.push((kind, at))
            }
        }
    }
    out
}
/// How far the origin of a mark stands from that of the glyph that it is on (`on_mark`: another mark before it), in units of the font: the anchor of
/// that glyph for the class of the mark less that of the mark. None where the font says nothing of the two.
pub fn attach(gpos: &[u8], base: u16, mark: u16, on_mark: bool) -> Option<(i32, i32)> {
    let (tag, kind) = if on_mark { (b"mkmk", 6) } else { (b"mark", 4) };
    lookups(gpos, tag).into_iter().filter(|l| l.0 == kind).find_map(|(_, at)| {
        let b = gpos;
        if u16_at(b, at)? != 1 {
            return None;
        }
        let (marks, bases, classes, mark_array, base_array) = (u16_at(b, at + 2)?, u16_at(b, at + 4)?, u16_at(b, at + 6)?, u16_at(b, at + 8)?, u16_at(b, at + 10)?);
        let m = coverage(b, at + marks, mark)?;
        let k = coverage(b, at + bases, base)?;
        let ma = at + mark_array;
        let class = u16_at(b, ma + 2 + 4 * m)?;
        let mark_anchor = anchor(b, ma + u16_at(b, ma + 4 + 4 * m)?)?;
        let ba = at + base_array;
        let o = u16_at(b, ba + 2 + 2 * (k * classes + class))?;
        let base_anchor = (o != 0).then(|| anchor(b, ba + o)).flatten()?;
        Some((base_anchor.0 - mark_anchor.0, base_anchor.1 - mark_anchor.1))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Arial Hebrew says where qamats stands under each letter: under the middle of a wide one, further right under a wide one than under a narrow one.
    #[test]
    fn a_mark_on_its_letter() {
        let Some(f) = crate::OnDisk::open("/System/Library/Fonts/ArialHB.ttc", "ArialHebrew") else { return eprintln!("SKIPPED: no Arial Hebrew") };
        let (gpos, cmap) = (f.table(b"GPOS").unwrap(), crate::Cmap::of(&f.table(b"cmap").unwrap()).unwrap());
        let g = |c: char| cmap.glyph(c as u32).unwrap() as u16;
        let (shin, vav, qamats) = (g('ש'), g('ו'), g('\u{05B8}'));
        let (a, b) = (attach(&gpos, shin, qamats, false).unwrap(), attach(&gpos, vav, qamats, false).unwrap());
        assert!(a.0 > b.0, "{a:?} {b:?}");
        assert_eq!(attach(&gpos, qamats, shin, false), None, "a letter is no mark");
    }
    /// Coverage of both formats.
    #[test]
    fn coverages() {
        let one = [0, 1, 0, 3, 0, 4, 0, 9, 0, 20];
        assert_eq!([4, 9, 20, 5].map(|g| coverage(&one, 0, g)), [Some(0), Some(1), Some(2), None]);
        let two = [0, 2, 0, 2, 0, 10, 0, 12, 0, 0, 0, 30, 0, 30, 0, 3];
        assert_eq!([10, 12, 30, 13].map(|g| coverage(&two, 0, g)), [Some(0), Some(2), Some(3), None]);
    }
}
