//! Font files of the OpenType format (ISO/IEC 14496-22): their tables, of a file or of one font of a collection; the glyph of a character; a part of
//! the outlines of TrueType (glyf, clause 5.3) and of CFF (`cff`: Adobe Technical Notes 5176 and 5177) that keeps the glyphs that are used; where a
//! mark stands on its letter (`gpos`); and the file written again (clause 4.5). Whoever embeds a font (the subtitles of a cinema's package, the
//! letters of a PDF) takes it from here, as far as its maker allows (OS/2 fsType, clause 5.1.9: `Permits`).
#![forbid(unsafe_code)]
pub mod cff;
pub mod gpos;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::os::unix::fs::FileExt;

/// The name of a table.
pub type Tag = [u8; 4];

pub fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]) as usize)
}
pub fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}
pub fn i16_at(b: &[u8], i: usize) -> Option<i16> {
    Some(i16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]))
}

/// Where the fonts of a file begin: one, or each of a collection (clause 4.6).
fn starts(head: &[u8], at: &dyn Fn(u64, usize) -> Option<Vec<u8>>) -> Option<Vec<u64>> {
    if head.get(..4)? != b"ttcf" {
        return Some(vec![0]);
    }
    let n = u32_at(head, 8)?.min(256);
    let o = at(12, 4 * n)?;
    Some((0..n).filter_map(|i| u32_at(&o, 4 * i).map(|x| x as u64)).collect())
}
/// The tables of the font of a file, of the first one of a collection.
pub fn tables(b: &[u8]) -> Option<Vec<(Tag, Vec<u8>)>> {
    let at = if b.get(..4)? == b"ttcf" { u32_at(b, 12)? } else { 0 };
    (0..u16_at(b, at + 4)?)
        .map(|i| {
            let e = at + 12 + 16 * i;
            let (from, n) = (u32_at(b, e + 8)?, u32_at(b, e + 12)?);
            Some((b.get(e..e + 4)?.try_into().ok()?, b.get(from..from.checked_add(n)?)?.to_vec()))
        })
        .collect()
}
/// One font of a file on this Mac, found by its PostScript name: its tables are read from the file when they are asked for (a font of Chinese or
/// Korean has tens of megabytes, of which a document uses little).
pub struct OnDisk {
    file: std::fs::File,
    /// How long the file is: no table is read beyond it, whatever its directory says (a damaged font asks for no more than it has).
    len: u64,
    place: HashMap<Tag, (u64, usize)>,
}
impl OnDisk {
    pub fn open(path: &str, ps: &str) -> Option<OnDisk> {
        let file = std::fs::File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        let at = |o: u64, n: usize| -> Option<Vec<u8>> {
            if o.checked_add(n as u64)? > len {
                return None;
            }
            let mut b = vec![0; n];
            file.read_exact_at(&mut b, o).ok()?;
            Some(b)
        };
        for s in starts(&at(0, 12)?, &at)? {
            let n = u16_at(&at(s, 12)?, 4)?;
            let dir = at(s + 12, 16 * n)?;
            let place: HashMap<Tag, (u64, usize)> = (0..n).filter_map(|i| Some((dir[16 * i..16 * i + 4].try_into().ok()?, (u32_at(&dir, 16 * i + 8)? as u64, u32_at(&dir, 16 * i + 12)?)))).collect();
            let name = place.get(b"name").and_then(|(o, n)| at(*o, *n));
            if name.as_deref().and_then(ps_name).as_deref() == Some(ps) {
                return Some(OnDisk { file, len, place });
            }
        }
        None
    }
    pub fn has(&self, t: &Tag) -> bool {
        self.place.contains_key(t)
    }
    pub fn table(&self, t: &Tag) -> Option<Vec<u8>> {
        let (o, n) = self.place.get(t)?;
        self.read(*o, *n)
    }
    /// Where a table begins in the file, and how long it is.
    pub fn place(&self, t: &Tag) -> Option<(u64, usize)> {
        self.place.get(t).copied()
    }
    pub fn read(&self, at: u64, n: usize) -> Option<Vec<u8>> {
        if at.checked_add(n as u64)? > self.len {
            return None;
        }
        let mut b = vec![0; n];
        self.file.read_exact_at(&mut b, at).ok()?;
        Some(b)
    }
}
/// The PostScript name of a font (name 6, clause 5.1.6).
pub fn ps_name(b: &[u8]) -> Option<String> {
    let (n, strings) = (u16_at(b, 2)?, u16_at(b, 4)?);
    for i in 0..n {
        let r = 6 + 12 * i;
        let (p, id, len, o) = (u16_at(b, r)?, u16_at(b, r + 6)?, u16_at(b, r + 8)?, u16_at(b, r + 10)?);
        if id != 6 {
            continue;
        }
        let s = b.get(strings + o..strings + o + len)?;
        return Some(if p == 0 || p == 3 { String::from_utf16_lossy(&s.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect::<Vec<_>>()) } else { s.iter().map(|c| *c as char).collect() });
    }
    None
}

/// What the maker of a font lets be done with it in a document (OS/2 fsType, clause 5.1.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permits(pub u16);
impl Permits {
    /// Of the OS/2 table, where there is one (none: anything).
    pub fn of(os2: Option<&[u8]>) -> Permits {
        Permits(os2.and_then(|b| u16_at(b, 8)).unwrap_or(0) as u16)
    }
    /// It may not be embedded at all (Restricted License embedding).
    pub fn none(self) -> bool {
        self.0 & 0x000f == 0x0002
    }
    /// Only its bitmaps may be embedded, none of its outlines.
    pub fn bitmaps_only(self) -> bool {
        self.0 & 0x0200 != 0
    }
    /// It may be embedded whole and only so: no part of it alone.
    pub fn whole_only(self) -> bool {
        self.0 & 0x0100 != 0
    }
    /// A part of its outlines may be embedded.
    pub fn subset(self) -> bool {
        !self.none() && !self.bitmaps_only() && !self.whole_only()
    }
}

/// The subtable of Unicode of a cmap (clause 5.2.1): format 12 where there is one, else the first of format 4.
#[derive(Clone, Debug)]
pub struct Cmap {
    b: Vec<u8>,
    format: usize,
}
impl Cmap {
    pub fn of(cmap: &[u8]) -> Option<Cmap> {
        let mut best = None;
        for i in 0..u16_at(cmap, 2)? {
            let (p, e, at) = (u16_at(cmap, 4 + 8 * i)?, u16_at(cmap, 6 + 8 * i)?, u32_at(cmap, 8 + 8 * i)?);
            let format = u16_at(cmap, at)?;
            let unicode = p == 0 && e != 5 || p == 3 && matches!(e, 1 | 10);
            if unicode && (format == 12 || format == 4 && best.is_none()) {
                best = Some((at, format));
            }
        }
        let (at, format) = best?;
        let len = if format == 12 { u32_at(cmap, at + 4)? } else { u16_at(cmap, at + 2)? };
        Some(Cmap { b: cmap.get(at..at + len)?.to_vec(), format })
    }
    /// The glyph of a character as the table has it (0 or a number beyond the glyphs of the font where it is wrong); none where it has not.
    pub fn glyph(&self, c: u32) -> Option<usize> {
        let (b, c) = (&self.b, c as usize);
        if self.format == 12 {
            // (groups are in order)
            let (mut lo, mut hi) = (0, u32_at(b, 12)?);
            while lo < hi {
                let m = (lo + hi) / 2;
                let (a, z) = (u32_at(b, 16 + 12 * m)?, u32_at(b, 20 + 12 * m)?);
                if c < a {
                    hi = m
                } else if c > z {
                    lo = m + 1
                } else {
                    return Some(u32_at(b, 24 + 12 * m)? + c - a);
                }
            }
            return None;
        }
        if c >= 0xffff {
            return None;
        }
        let segs = u16_at(b, 6)? / 2;
        let s = (0..segs).find(|s| u16_at(b, 14 + 2 * s).is_some_and(|end| c <= end))?;
        let of = |k: usize| 16 + 2 * segs * k + 2 * s;
        let start = u16_at(b, of(1))?;
        if c < start {
            return None;
        }
        let (delta, range) = (u16_at(b, of(2))?, u16_at(b, of(3))?);
        if range == 0 {
            return Some((c + delta) & 0xffff).filter(|g| *g > 0);
        }
        let g = u16_at(b, of(3) + range + 2 * (c - start))?;
        (g > 0).then_some((g + delta) & 0xffff)
    }
}
/// A cmap of one subtable of format 4 (clause 5.2.1.3.3), a segment for each letter: of the letters of the BMP, by their new glyphs.
pub fn cmap4(letters: &[(u16, u16)]) -> Vec<u8> {
    let mut l: Vec<(u16, u16)> = letters.to_vec();
    l.sort();
    l.push((0xffff, 0));
    let segs = l.len() as u16;
    let log = segs.ilog2() as u16;
    let range = 2 * (1u16 << log);
    let mut s: Vec<u8> = vec![];
    for v in [4u16, 16 + 8 * segs, 0, 2 * segs, range, log, 2 * segs - range] {
        s.extend(v.to_be_bytes())
    }
    l.iter().for_each(|x| s.extend(x.0.to_be_bytes()));
    s.extend([0, 0]);
    l.iter().for_each(|x| s.extend(x.0.to_be_bytes()));
    l.iter().for_each(|x| s.extend(if x.0 == 0xffff { 1u16 } else { x.1.wrapping_sub(x.0) }.to_be_bytes()));
    l.iter().for_each(|_| s.extend([0, 0]));
    let mut o: Vec<u8> = vec![0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12];
    o.extend(s);
    o
}

/// The advance and the left side bearing of a glyph (hmtx, clause 5.2.4), in units of the font.
pub fn metric(hmtx: &[u8], metrics: usize, g: u16) -> (u16, i16) {
    let i = (g as usize).min(metrics.saturating_sub(1));
    let adv = u16_at(hmtx, 4 * i).unwrap_or(0) as u16;
    let lsb = if (g as usize) < metrics { i16_at(hmtx, 4 * g as usize + 2) } else { i16_at(hmtx, 4 * metrics + 2 * (g as usize - metrics)) };
    (adv, lsb.unwrap_or(0))
}
/// hmtx of these glyphs (their old numbers, in the new order), each with its own advance.
pub fn hmtx(hmtx: &[u8], metrics: usize, order: &[u16]) -> Vec<u8> {
    order.iter().flat_map(|g| {
        let (a, l) = metric(hmtx, metrics, *g);
        [a.to_be_bytes(), l.to_be_bytes()].concat()
    }).collect()
}

/// The glyphs of a TrueType font as they are asked for: how many it has, and the description of one (glyf, clause 5.3.3); none where it cannot be read.
pub struct Glyf<'a> {
    pub count: usize,
    pub outline: &'a dyn Fn(u16) -> Option<Vec<u8>>,
}
/// The glyphs that a composite one is put together of (clause 5.3.3.2), each numbered anew as `each` says.
pub fn parts(d: &[u8], each: &mut dyn FnMut(u16) -> u16) -> Vec<u8> {
    let mut d = d.to_vec();
    if d.len() < 10 || i16::from_be_bytes([d[0], d[1]]) >= 0 {
        return d;
    }
    let mut at = 10;
    while let (Some(flags), Some(part)) = (u16_at(&d, at), u16_at(&d, at + 2)) {
        let n = each(part as u16);
        d[at + 2..at + 4].copy_from_slice(&n.to_be_bytes());
        at += 4 + if flags & 1 != 0 { 4 } else { 2 };
        at += if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
        if flags & 0x20 == 0 {
            break;
        }
    }
    d
}
/// These glyphs and every one that a composite one of them is put together of, however deep.
pub fn with_parts(mut keep: BTreeSet<u16>, g: &Glyf) -> Option<BTreeSet<u16>> {
    keep.retain(|x| (*x as usize) < g.count);
    let mut todo: Vec<u16> = keep.iter().copied().collect();
    while let Some(x) = todo.pop() {
        parts(&(g.outline)(x)?, &mut |p| {
            if (p as usize) < g.count && keep.insert(p) {
                todo.push(p)
            }
            p
        });
    }
    Some(keep)
}
/// glyf and loca (long offsets) of the glyphs that are kept: each where it was and every other one empty, or (`renumber`) one after the other in their
/// order, the parts of a composite glyph by their new numbers.
pub fn glyf_loca(keep: &BTreeSet<u16>, g: &Glyf, renumber: bool) -> Option<(Vec<u8>, Vec<u8>)> {
    let new: HashMap<u16, u16> = keep.iter().enumerate().map(|(i, x)| (*x, i as u16)).collect();
    let (mut glyf, mut loca) = (vec![], vec![]);
    let all: Vec<u16> = if renumber { keep.iter().copied().collect() } else { (0..g.count as u16).collect() };
    for x in all {
        loca.extend((glyf.len() as u32).to_be_bytes());
        if keep.contains(&x) {
            let d = (g.outline)(x)?;
            glyf.extend(if renumber { parts(&d, &mut |p| new.get(&p).copied().unwrap_or(0)) } else { d });
            glyf.resize(glyf.len().next_multiple_of(4), 0);
        }
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    Some((glyf, loca))
}
/// The box of a TrueType glyph (xMin, yMin, xMax, yMax: clause 5.3.3), none of one without outline.
pub fn glyf_box(d: &[u8]) -> Option<[f64; 4]> {
    if d.len() < 10 {
        return None;
    }
    Some([2, 4, 6, 8].map(|i| i16_at(d, i).unwrap_or(0) as f64))
}

fn sum(b: &[u8]) -> u32 {
    b.chunks(4).fold(0u32, |a, c| {
        let mut w = [0u8; 4];
        w[..c.len()].copy_from_slice(c);
        a.wrapping_add(u32::from_be_bytes(w))
    })
}
/// The sum of a whole file, which head makes 0xB1B0AFBA (clause 5.2.2).
pub fn checksum(b: &[u8]) -> u32 {
    sum(b)
}
/// A font file (clause 4.5): the directory in the order of the tags, its checksums, that of the whole in head; of CFF outlines, "OTTO".
pub fn write(tables: impl IntoIterator<Item = (Tag, Vec<u8>)>) -> Vec<u8> {
    let mut t: BTreeMap<Tag, Vec<u8>> = tables.into_iter().collect();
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
    /// Letters that are put together of others, which are put together of others, keep all of them; each in its place, or numbered anew with its
    /// parts by their new numbers.
    #[test]
    fn parts_of_parts_stay() {
        // 5 = 6 moved; 6 = 7 moved; 7 and 8 are drawn
        let part = |g: u8| vec![0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, g, 1, 1];
        let drawn = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 9, 9];
        let glyphs = [vec![], vec![], vec![], vec![], vec![], part(6), part(7), drawn.clone(), drawn.clone()];
        let g = Glyf { count: 9, outline: &|x| glyphs.get(x as usize).cloned() };
        let keep = with_parts([0, 5].into(), &g).unwrap();
        assert_eq!(keep.iter().copied().collect::<Vec<_>>(), [0, 5, 6, 7]);
        let (glyf, loca) = glyf_loca(&keep, &g, true).unwrap();
        assert_eq!(loca.len(), 4 * 5);
        // the new 1 (old 5) is made of the new 2 (old 6), which is made of the new 3
        let at = |k: usize| u32_at(&loca, 4 * k).unwrap();
        assert_eq!((u16_at(&glyf[at(1)..at(2)], 12), u16_at(&glyf[at(2)..at(3)], 12)), (Some(2), Some(3)));
        let (glyf, loca) = glyf_loca(&keep, &g, false).unwrap();
        assert_eq!((loca.len(), u16_at(&glyf[u32_at(&loca, 20).unwrap()..], 12)), (4 * 10, Some(6)), "in their places, as they were");
        // a glyph that cannot be read spoils the part
        assert!(with_parts([3, 9].into(), &Glyf { count: 9, outline: &|x| (x != 3).then(Vec::new) }).is_none());
    }
    /// The maker's words: none, pictures alone, the whole only; editable, printable and installable fonts may be embedded in part.
    #[test]
    fn what_a_maker_permits() {
        for (v, part) in [(0x0000, true), (0x0002, false), (0x0004, true), (0x0008, true), (0x0108, false), (0x0208, false), (0x0302, false)] {
            assert_eq!(Permits(v).subset(), part, "{v:#06x}");
        }
        assert!(Permits(0x0002).none() && !Permits(0x0004).none() && Permits(0x0204).bitmaps_only() && Permits(0x0104).whole_only());
        assert_eq!(Permits::of(None), Permits(0));
    }
    /// A cmap of format 4 that is written is read back, each letter with its glyph, and nothing else.
    #[test]
    fn a_cmap_is_read_as_it_was_written() {
        let t = cmap4(&[(0x41, 3), (0x4E2D, 7), (0xE9, 1)]);
        let c = Cmap::of(&t).unwrap();
        assert_eq!([0x41, 0x4E2D, 0xE9, 0x42, 0x1F600].map(|x| c.glyph(x)), [Some(3), Some(7), Some(1), None, None]);
    }
}
