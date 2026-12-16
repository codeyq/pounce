//! Outlines of CFF (Adobe Technical Note #5176, The Compact Font Format Specification, of 2003; its charstrings: Technical Note #5177, The Type 2
//! Charstring Format): read, measured, and the glyphs that a document uses written as a font of their own. A part keeps the charstrings of its glyphs
//! as they are, byte for byte, and every subroutine at its number (those that no glyph of it calls are left empty), so that nothing in a charstring
//! has to be written anew; its glyphs are numbered anew, and of a CID-keyed font each glyph is its own CID (Registry Adobe, Ordering Identity).
use crate::u16_at;
use std::collections::BTreeSet;

/// An INDEX (TN 5176 5): so many items, one after the other.
#[derive(Clone, Copy, Debug, Default)]
struct Index {
    count: usize,
    size: usize,
    offsets: usize,
    /// The byte before the first item: offsets count from it.
    base: usize,
    end: usize,
}
fn index(b: &[u8], at: usize) -> Option<Index> {
    let count = u16_at(b, at)?;
    if count == 0 {
        return Some(Index { end: at + 2, ..Default::default() });
    }
    let size = *b.get(at + 2)? as usize;
    if !(1..=4).contains(&size) {
        return None;
    }
    let i = Index { count, size, offsets: at + 3, base: at + 3 + (count + 1) * size - 1, end: 0 };
    let end = i.base + i.offset(b, count)?;
    (end <= b.len()).then_some(Index { end, ..i })
}
impl Index {
    fn offset(&self, b: &[u8], k: usize) -> Option<usize> {
        let o = self.offsets + k * self.size;
        Some(b.get(o..o + self.size)?.iter().fold(0, |a, x| a << 8 | *x as usize))
    }
    fn get<'a>(&self, b: &'a [u8], k: usize) -> Option<&'a [u8]> {
        if k >= self.count {
            return None;
        }
        b.get(self.base + self.offset(b, k)?..self.base + self.offset(b, k + 1)?)
    }
}
/// An INDEX of these items.
fn write_index(items: &[&[u8]]) -> Vec<u8> {
    if items.is_empty() {
        return vec![0, 0];
    }
    let last = items.iter().map(|i| i.len()).sum::<usize>() + 1;
    let size = if last < 1 << 8 { 1 } else if last < 1 << 16 { 2 } else if last < 1 << 24 { 3 } else { 4 };
    let mut o = (items.len() as u16).to_be_bytes().to_vec();
    o.push(size as u8);
    let mut at = 1usize;
    for k in 0..=items.len() {
        o.extend(&(at as u32).to_be_bytes()[4 - size..]);
        at += items.get(k).map_or(0, |i| i.len());
    }
    items.iter().for_each(|i| o.extend(*i));
    o
}

/// One entry of a DICT (TN 5176 4): its operator (an escaped one is 1200 and its second byte), its operands, where its bytes are.
#[derive(Clone, Debug)]
struct Entry {
    op: u16,
    args: Vec<f64>,
    raw: std::ops::Range<usize>,
}
fn dict(b: &[u8]) -> Option<Vec<Entry>> {
    let (mut out, mut args, mut from, mut i) = (vec![], vec![], 0, 0);
    while i < b.len() {
        let b0 = b[i];
        match b0 {
            0..=21 => {
                let op = if b0 == 12 {
                    i += 1;
                    1200 + *b.get(i)? as u16
                } else {
                    b0 as u16
                };
                i += 1;
                out.push(Entry { op, args: std::mem::take(&mut args), raw: from..i });
                from = i;
            }
            28 => {
                args.push(i16::from_be_bytes([*b.get(i + 1)?, *b.get(i + 2)?]) as f64);
                i += 3
            }
            29 => {
                args.push(i32::from_be_bytes(b.get(i + 1..i + 5)?.try_into().ok()?) as f64);
                i += 5
            }
            // a real number: a nibble for each of its characters (Table 5)
            30 => {
                let mut s = String::new();
                i += 1;
                'n: loop {
                    let x = *b.get(i)?;
                    i += 1;
                    for n in [x >> 4, x & 15] {
                        match n {
                            0..=9 => s.push((b'0' + n) as char),
                            0xa => s.push('.'),
                            0xb => s.push('E'),
                            0xc => s.push_str("E-"),
                            0xe => s.push('-'),
                            0xf => break 'n,
                            _ => return None,
                        }
                    }
                }
                args.push(s.parse().unwrap_or(0.0));
            }
            32..=246 => {
                args.push(b0 as f64 - 139.0);
                i += 1
            }
            247..=250 => {
                args.push((b0 as f64 - 247.0) * 256.0 + *b.get(i + 1)? as f64 + 108.0);
                i += 2
            }
            251..=254 => {
                args.push(-(b0 as f64 - 251.0) * 256.0 - *b.get(i + 1)? as f64 - 108.0);
                i += 2
            }
            _ => return None,
        }
    }
    Some(out)
}
/// An integer as five bytes (operand 29), so that a DICT is as long whatever its offsets are.
fn int(v: usize) -> [u8; 5] {
    let b = (v as i32).to_be_bytes();
    [29, b[0], b[1], b[2], b[3]]
}
fn op(o: u16) -> Vec<u8> {
    if o >= 1200 { vec![12, (o - 1200) as u8] } else { vec![o as u8] }
}

/// A font DICT and its Private DICT, with the local subroutines (TN 5176 15, 19).
#[derive(Clone, Debug)]
struct Private {
    /// Of a CID-keyed font: the entries of its font DICT, and their bytes.
    font: Option<(Vec<Entry>, Vec<u8>)>,
    entries: Vec<Entry>,
    bytes: Vec<u8>,
    subrs: Option<Index>,
}
fn private(b: &[u8], args: &[f64], font: Option<(Vec<Entry>, Vec<u8>)>) -> Option<Private> {
    let (size, at) = (*args.first()? as usize, *args.get(1)? as usize);
    let bytes = b.get(at..at + size)?.to_vec();
    let entries = dict(&bytes)?;
    let subrs = match entries.iter().find(|e| e.op == 19) {
        Some(e) => Some(index(b, at + *e.args.first()? as usize)?),
        None => None,
    };
    Some(Private { font, entries, bytes, subrs })
}
/// The bias of the numbers of subroutines (TN 5177 4.7).
fn bias(n: usize) -> i64 {
    if n < 1240 { 107 } else if n < 33900 { 1131 } else { 32768 }
}

/// A CFF font (the table "CFF " of an OpenType font, or a font program of its own).
#[derive(Debug)]
pub struct Cff<'a> {
    b: &'a [u8],
    names: Index,
    top: Vec<Entry>,
    top_bytes: &'a [u8],
    strings: Index,
    globals: Index,
    chars: Index,
    /// One for each font DICT of a CID-keyed font; of another, one.
    privates: Vec<Private>,
    fdselect: Option<usize>,
    charset: usize,
}
impl<'a> Cff<'a> {
    pub fn read(b: &'a [u8]) -> Option<Cff<'a>> {
        let names = index(b, *b.get(2)? as usize)?;
        let tops = index(b, names.end)?;
        let strings = index(b, tops.end)?;
        let globals = index(b, strings.end)?;
        let top_bytes = tops.get(b, 0)?;
        let top = dict(top_bytes)?;
        let find = |o: u16| top.iter().find(|e| e.op == o).map(|e| e.args.clone());
        let chars = index(b, *find(17)?.first()? as usize)?;
        let charset = find(15).and_then(|a| a.first().copied()).unwrap_or(0.0) as usize;
        let (privates, fdselect) = if find(1230).is_some() {
            let fds = index(b, *find(1236)?.first()? as usize)?;
            let privates = (0..fds.count)
                .map(|k| {
                    let bytes = fds.get(b, k)?.to_vec();
                    let d = dict(&bytes)?;
                    let p = d.iter().find(|e| e.op == 18)?.args.clone();
                    private(b, &p, Some((d, bytes)))
                })
                .collect::<Option<Vec<_>>>()?;
            (privates, Some(*find(1237)?.first()? as usize))
        } else {
            (vec![private(b, &find(18)?, None)?], None)
        };
        Some(Cff { b, names, top, top_bytes, strings, globals, chars, privates, fdselect, charset })
    }
    pub fn glyphs(&self) -> usize {
        self.chars.count
    }
    /// Its glyphs are chosen by CIDs (its top DICT has ROS).
    pub fn cid_keyed(&self) -> bool {
        self.fdselect.is_some()
    }
    /// The charstring of a glyph, as it is.
    pub fn charstring(&self, g: u16) -> Option<&'a [u8]> {
        self.chars.get(self.b, g as usize)
    }
    /// The font DICT of a glyph (FDSelect formats 0 and 3: TN 5176 19).
    fn fd(&self, g: u16) -> usize {
        let Some(at) = self.fdselect else { return 0 };
        let b = self.b;
        let g = g as usize;
        let fd = match b.get(at) {
            Some(0) => b.get(at + 1 + g).map(|x| *x as usize),
            Some(3) => {
                let n = u16_at(b, at + 1).unwrap_or(0);
                (0..n).take_while(|k| u16_at(b, at + 3 + 3 * k).is_some_and(|first| first <= g)).last().and_then(|k| b.get(at + 3 + 3 * k + 2)).map(|x| *x as usize)
            }
            _ => None,
        };
        fd.unwrap_or(0).min(self.privates.len().saturating_sub(1))
    }
    /// The names (SIDs) of the glyphs of a font that is not CID-keyed, or the CIDs of one that is (charset: TN 5176 13).
    fn ids(&self) -> Option<Vec<u16>> {
        let n = self.glyphs();
        let mut out = vec![0u16];
        if self.charset <= 2 {
            // (the ISOAdobe charset of the names 1 to 228; the other two of experts are not had here)
            return (self.charset == 0 && n <= 229).then(|| (0..n as u16).collect());
        }
        let b = self.b;
        let at = self.charset;
        match b.get(at)? {
            0 => (1..n).try_for_each(|k| u16_at(b, at + 1 + 2 * (k - 1)).map(|v| out.push(v as u16)))?,
            f @ (1 | 2) => {
                let wide = *f == 2;
                let mut i = at + 1;
                while out.len() < n {
                    let first = u16_at(b, i)?;
                    let left = if wide { u16_at(b, i + 2)? } else { *b.get(i + 2)? as usize };
                    i += if wide { 4 } else { 3 };
                    out.extend((0..=left).map(|k| (first + k) as u16));
                }
                out.truncate(n);
            }
            _ => return None,
        }
        Some(out)
    }
    /// Walks the charstring of a glyph: the subroutines that it calls, and the box of its points.
    fn walk(&self, g: u16) -> Option<Walk> {
        let p = &self.privates[self.fd(g)];
        let mut w = Walk { local: p.subrs, ..Default::default() };
        w.run(self, self.charstring(g)?, 0)?;
        Some(w)
    }
    /// The box of the outline of a glyph (of its points and the points that pull its curves: as large as the outline or a little larger), in units
    /// of the font; none of a glyph that draws nothing.
    pub fn bounds(&self, g: u16) -> Option<[f64; 4]> {
        self.walk(g)?.bounds
    }
    /// A font of these glyphs alone (their numbers in this one, the first of them .notdef), numbered anew in this order.
    pub fn subset(&self, order: &[u16]) -> Option<Vec<u8>> {
        self.part(order, true)
    }
    /// The same font with the outlines of these glyphs alone: every glyph keeps its number (and its name or CID), the others draw nothing. None
    /// where a charstring of one of them cannot be followed to its end (then it is not known what it needs).
    pub fn thinned(&self, keep: &BTreeSet<u16>) -> Option<Vec<u8>> {
        let keep: Vec<u16> = keep.iter().copied().filter(|g| (*g as usize) < self.glyphs()).collect();
        self.part(&keep, false)
    }
    /// The bytes of a table that is pointed at (charset, Encoding, FDSelect), as long as it is (TN 5176 12, 13, 19).
    fn table_at(&self, op: u16) -> Option<&'a [u8]> {
        let b = self.b;
        let at = *self.top.iter().find(|e| e.op == op)?.args.first()? as usize;
        let n = self.glyphs();
        let len = match op {
            15 => match *b.get(at)? {
                0 => 1 + 2 * n.saturating_sub(1),
                f @ (1 | 2) => {
                    let (mut i, mut got) = (at + 1, 1);
                    while got < n {
                        got += 1 + if f == 2 { u16_at(b, i + 2)? } else { *b.get(i + 2)? as usize };
                        i += if f == 2 { 4 } else { 3 };
                    }
                    i - at
                }
                _ => return None,
            },
            16 => {
                let f = *b.get(at)?;
                let n = *b.get(at + 1)? as usize;
                let base = match f & 0x7f {
                    0 => 2 + n,
                    1 => 2 + 2 * n,
                    _ => return None,
                };
                base + if f & 0x80 != 0 { 1 + 3 * *b.get(at + base)? as usize } else { 0 }
            }
            _ => match *b.get(at)? {
                0 => 1 + n,
                3 => 5 + 3 * u16_at(b, at + 1)?,
                _ => return None,
            },
        };
        b.get(at..at + len)
    }
    /// A part of the font: `kept` numbered anew in this order (`anew`), or every glyph in its place and those that are not kept empty.
    fn part(&self, kept: &[u16], anew: bool) -> Option<Vec<u8>> {
        let b = self.b;
        let order: Vec<u16> = if anew { kept.to_vec() } else { (0..self.glyphs() as u16).collect() };
        let n = order.len();
        let fds: Vec<usize> = order.iter().map(|g| self.fd(*g)).collect();
        // the subroutines that the glyphs call; where a charstring cannot be followed, all of them (of a font in place, none: it is refused)
        let mut globals = BTreeSet::new();
        let mut locals: Vec<Option<BTreeSet<usize>>> = vec![Some(BTreeSet::new()); self.privates.len()];
        let mut every = false;
        for g in kept {
            match self.walk(*g) {
                Some(w) => {
                    globals.extend(w.globals);
                    if let Some(l) = locals[self.fd(*g)].as_mut() {
                        l.extend(w.locals)
                    }
                }
                None if anew => every = true,
                None => return None,
            }
        }
        let subrs = |x: &Index, used: Option<&BTreeSet<usize>>| -> Vec<u8> {
            let items: Vec<&[u8]> = (0..x.count).map(|k| if every || used.is_none_or(|u| u.contains(&k)) { x.get(b, k).unwrap_or(&[11]) } else { &[11] }).collect();
            write_index(&items)
        };
        let names = b.get(*b.get(2)? as usize..self.names.end)?.to_vec();
        let cid = self.cid_keyed();
        // the strings, and of a CID-keyed font the name of its new ordering
        let mut strings: Vec<&[u8]> = (0..self.strings.count).map(|k| self.strings.get(b, k).unwrap_or(&[])).collect();
        let identity = 391 + strings.len();
        if cid && anew {
            strings.push(b"Identity");
        }
        let strings = write_index(&strings);
        let globals = subrs(&self.globals, Some(&globals));
        // (of a font in place: as they were; a charset or Encoding that is one of those that are known by their numbers stays so)
        let (charset_known, encoding_known) = (self.charset <= 2, self.top.iter().find(|e| e.op == 16).is_none_or(|e| e.args.first().is_some_and(|x| *x <= 1.0)));
        let encoding = if anew || encoding_known { vec![] } else { self.table_at(16)?.to_vec() };
        let charset = if !anew {
            if charset_known { vec![] } else { self.table_at(15)?.to_vec() }
        } else if cid {
            // each glyph is its own CID
            if n > 1 { [vec![2], 1u16.to_be_bytes().to_vec(), (n as u16 - 2).to_be_bytes().to_vec()].concat() } else { vec![0] }
        } else {
            let ids = self.ids()?;
            let mut c = vec![0u8];
            order.iter().skip(1).for_each(|g| c.extend(ids.get(*g as usize).copied().unwrap_or(0).to_be_bytes()));
            c
        };
        // FDSelect of format 3: a range for each run of glyphs of one font DICT
        let fdselect = if !anew && cid { Some(self.table_at(1237)?.to_vec()) } else { None };
        let fdselect = fdselect.or_else(|| cid.then(|| {
            let mut ranges: Vec<(u16, u8)> = vec![];
            for (k, fd) in fds.iter().enumerate() {
                if ranges.last().is_none_or(|r| r.1 as usize != *fd) {
                    ranges.push((k as u16, *fd as u8))
                }
            }
            let mut s = vec![3u8];
            s.extend((ranges.len() as u16).to_be_bytes());
            ranges.iter().for_each(|r| {
                s.extend(r.0.to_be_bytes());
                s.push(r.1)
            });
            s.extend((n as u16).to_be_bytes());
            s
        }));
        // (a glyph that is not kept ends at once)
        let keep: BTreeSet<u16> = kept.iter().copied().collect();
        let chars: Vec<&[u8]> = order.iter().map(|g| if keep.contains(g) { self.charstring(*g).unwrap_or(&[14]) } else { &[14] }).collect();
        let chars = write_index(&chars);
        // each Private DICT with its subroutines right after it
        let privates: Vec<Vec<u8>> = self
            .privates
            .iter()
            .zip(&locals)
            .map(|(p, used)| {
                let write = |subrs_at: usize| -> Vec<u8> {
                    let mut d = vec![];
                    for e in &p.entries {
                        if e.op == 19 {
                            d.extend(int(subrs_at));
                            d.extend(op(19));
                        } else {
                            d.extend(&p.bytes[e.raw.clone()]);
                        }
                    }
                    d
                };
                let size = write(0).len();
                let mut d = write(size);
                if let Some(x) = &p.subrs {
                    d.extend(subrs(x, used.as_ref()));
                }
                d
            })
            .collect();
        // the length of each Private DICT without its subroutines
        let dict_len = |p: &Private| p.entries.iter().map(|e| if e.op == 19 { 6 } else { e.raw.len() }).sum::<usize>();
        // the font DICTs, where their Private DICTs are
        let fonts = |at: &[usize]| -> Vec<u8> {
            let dicts: Vec<Vec<u8>> = self
                .privates
                .iter()
                .zip(at)
                .map(|(p, at)| {
                    let mut d = vec![];
                    let (entries, bytes) = p.font.as_ref().map_or((&[][..], &[][..]), |f| (&f.0[..], &f.1[..]));
                    for e in entries {
                        if e.op == 18 {
                            d.extend(int(dict_len(p)));
                            d.extend(int(*at));
                            d.extend(op(18));
                        } else {
                            d.extend(&bytes[e.raw.clone()]);
                        }
                    }
                    d
                })
                .collect();
            write_index(&dicts.iter().map(Vec::as_slice).collect::<Vec<_>>())
        };
        // the top DICT, where everything is
        let top = |encoding_at: usize, charset_at: usize, fdselect_at: usize, chars_at: usize, fds_at: usize, private_at: usize| -> Vec<u8> {
            let mut d = vec![];
            let mut charset_said = false;
            for e in &self.top {
                match e.op {
                    // (names that say it is the same font are not of a part, nor is an encoding of names of a part numbered anew)
                    13 | 14 | 1235 => {}
                    16 if anew => {}
                    16 if !encoding_known => {
                        d.extend(int(encoding_at));
                        d.extend(op(16))
                    }
                    // (of a font in place: its ordering, its count of CIDs and a charset known by its number as they were)
                    15 | 1230 | 1234 if !anew && (e.op != 15 || charset_known) => {
                        d.extend(&self.top_bytes[e.raw.clone()]);
                        charset_said |= e.op == 15
                    }
                    15 => {
                        d.extend(int(charset_at));
                        d.extend(op(15));
                        charset_said = true
                    }
                    17 => {
                        d.extend(int(chars_at));
                        d.extend(op(17))
                    }
                    18 if !cid => {
                        d.extend(int(dict_len(&self.privates[0])));
                        d.extend(int(private_at));
                        d.extend(op(18))
                    }
                    1230 => {
                        d.extend(int(*e.args.first().unwrap_or(&0.0) as usize));
                        d.extend(int(identity));
                        d.extend(int(0));
                        d.extend(op(1230))
                    }
                    1234 => {
                        d.extend(int(n));
                        d.extend(op(1234))
                    }
                    1236 => {
                        d.extend(int(fds_at));
                        d.extend(op(1236))
                    }
                    1237 => {
                        d.extend(int(fdselect_at));
                        d.extend(op(1237))
                    }
                    _ => d.extend(&self.top_bytes[e.raw.clone()]),
                }
            }
            if !charset_said && anew {
                d.extend(int(charset_at));
                d.extend(op(15));
            }
            write_index(&[&d])
        };
        // where each part lies: the lengths do not depend on the offsets
        let head = [1u8, 0, 4, 4];
        let at_top = head.len() + names.len();
        let at_strings = at_top + top(0, 0, 0, 0, 0, 0).len();
        let at_encoding = at_strings + strings.len() + globals.len();
        let at_charset = at_encoding + encoding.len();
        let at_fdselect = at_charset + charset.len();
        let at_chars = at_fdselect + fdselect.as_ref().map_or(0, Vec::len);
        let at_fds = at_chars + chars.len();
        let at_privates = at_fds + if cid { fonts(&vec![0; privates.len()]).len() } else { 0 };
        let mut private_at = vec![];
        let mut at = at_privates;
        for p in &privates {
            private_at.push(at);
            at += p.len();
        }
        let mut o = head.to_vec();
        o.extend(names);
        o.extend(top(at_encoding, at_charset, at_fdselect, at_chars, at_fds, private_at[0]));
        o.extend(strings);
        o.extend(globals);
        o.extend(encoding);
        o.extend(charset);
        o.extend(fdselect.unwrap_or_default());
        o.extend(chars);
        if cid {
            o.extend(fonts(&private_at));
        }
        privates.iter().for_each(|p| o.extend(p));
        Some(o)
    }
}

/// What a walk through a charstring finds (TN 5177 4): the subroutines that it calls, the box of its points.
#[derive(Default)]
struct Walk {
    local: Option<Index>,
    stack: Vec<f64>,
    stems: usize,
    x: f64,
    y: f64,
    bounds: Option<[f64; 4]>,
    globals: BTreeSet<usize>,
    locals: BTreeSet<usize>,
    store: Vec<f64>,
}
impl Walk {
    fn to(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
        let (x, y) = (self.x, self.y);
        let b = self.bounds.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    fn curve(&mut self, d: [f64; 6]) {
        self.to(d[0], d[1]);
        self.to(d[2], d[3]);
        self.to(d[4], d[5]);
    }
    /// Curves that begin and end across or along (hvcurveto, vhcurveto).
    fn turns(&mut self, mut across: bool) {
        let s = std::mem::take(&mut self.stack);
        let mut i = 0;
        while i + 4 <= s.len() {
            let last = s.len() - i == 5;
            let f = if last { s[i + 4] } else { 0.0 };
            if across {
                self.curve([s[i], 0.0, s[i + 1], s[i + 2], f, s[i + 3]]);
            } else {
                self.curve([0.0, s[i], s[i + 1], s[i + 2], s[i + 3], f]);
            }
            i += 4 + last as usize;
            across = !across;
        }
    }
    /// Runs a charstring or a subroutine: Some(true) where the glyph ended in it.
    fn run(&mut self, cff: &Cff, code: &[u8], depth: usize) -> Option<bool> {
        // (TN 5177 4.7: ten levels at the most)
        if depth > 10 {
            return None;
        }
        let mut i = 0;
        while i < code.len() {
            let b0 = code[i];
            let arg = |k: usize| code.get(i + k).map(|x| *x as f64);
            match b0 {
                28 => {
                    self.stack.push(i16::from_be_bytes([*code.get(i + 1)?, *code.get(i + 2)?]) as f64);
                    i += 3;
                    continue;
                }
                32..=246 => {
                    self.stack.push(b0 as f64 - 139.0);
                    i += 1;
                    continue;
                }
                247..=250 => {
                    self.stack.push((b0 as f64 - 247.0) * 256.0 + arg(1)? + 108.0);
                    i += 2;
                    continue;
                }
                251..=254 => {
                    self.stack.push(-(b0 as f64 - 251.0) * 256.0 - arg(1)? - 108.0);
                    i += 2;
                    continue;
                }
                255 => {
                    self.stack.push(i32::from_be_bytes(code.get(i + 1..i + 5)?.try_into().ok()?) as f64 / 65536.0);
                    i += 5;
                    continue;
                }
                _ => {}
            }
            i += 1;
            let s = &mut self.stack;
            let n = s.len();
            match b0 {
                // stems, and the hints that say which of them hold: a bit for each stem
                1 | 3 | 18 | 23 => {
                    self.stems += n / 2;
                    s.clear()
                }
                19 | 20 => {
                    self.stems += n / 2;
                    s.clear();
                    i += self.stems.div_ceil(8);
                }
                21 => {
                    let (dx, dy) = (*s.get(n.wrapping_sub(2))?, *s.get(n.wrapping_sub(1))?);
                    s.clear();
                    self.to(dx, dy)
                }
                22 => {
                    let dx = *s.last()?;
                    s.clear();
                    self.to(dx, 0.0)
                }
                4 => {
                    let dy = *s.last()?;
                    s.clear();
                    self.to(0.0, dy)
                }
                5 => {
                    let v = std::mem::take(s);
                    v.chunks_exact(2).for_each(|p| self.to(p[0], p[1]))
                }
                6 | 7 => {
                    let v = std::mem::take(s);
                    for (k, d) in v.iter().enumerate() {
                        if (k % 2 == 0) == (b0 == 6) { self.to(*d, 0.0) } else { self.to(0.0, *d) }
                    }
                }
                8 => {
                    let v = std::mem::take(s);
                    v.chunks_exact(6).for_each(|c| self.curve([c[0], c[1], c[2], c[3], c[4], c[5]]))
                }
                24 => {
                    let v = std::mem::take(s);
                    let curves = v.len().saturating_sub(2) / 6;
                    v.chunks_exact(6).take(curves).for_each(|c| self.curve([c[0], c[1], c[2], c[3], c[4], c[5]]));
                    if let [x, y] = v[curves * 6..] {
                        self.to(x, y)
                    }
                }
                25 => {
                    let v = std::mem::take(s);
                    let lines = v.len().saturating_sub(6) / 2;
                    v.chunks_exact(2).take(lines).for_each(|p| self.to(p[0], p[1]));
                    if let [a, b, c, d, e, f] = v[lines * 2..] {
                        self.curve([a, b, c, d, e, f])
                    }
                }
                // along, or across, with a first move the other way where the count is odd
                26 | 27 => {
                    let v = std::mem::take(s);
                    let mut first = if v.len() % 2 == 1 { v[0] } else { 0.0 };
                    for c in v[v.len() % 2..].chunks_exact(4) {
                        if b0 == 27 { self.curve([c[0], first, c[1], c[2], c[3], 0.0]) } else { self.curve([first, c[0], c[1], c[2], 0.0, c[3]]) }
                        first = 0.0
                    }
                }
                30 => self.turns(false),
                31 => self.turns(true),
                10 | 29 => {
                    let k = s.pop()? as i64;
                    let x = if b0 == 10 { self.local? } else { cff.globals };
                    let k = usize::try_from(k + bias(x.count)).ok()?;
                    let sub = x.get(cff.b, k)?;
                    if b0 == 10 { self.locals.insert(k) } else { self.globals.insert(k) };
                    if self.run(cff, sub, depth + 1)? {
                        return Some(true);
                    }
                }
                11 => return Some(false),
                // (with four arguments, the accented letter of seac: not of these fonts)
                14 => return if n >= 4 { None } else { Some(true) },
                12 => {
                    let b1 = *code.get(i)?;
                    i += 1;
                    let v = std::mem::take(&mut self.stack);
                    match (b1, v.len()) {
                        // flex: two curves
                        (35, 13) => {
                            self.curve([v[0], v[1], v[2], v[3], v[4], v[5]]);
                            self.curve([v[6], v[7], v[8], v[9], v[10], v[11]])
                        }
                        (34, 7) => {
                            self.curve([v[0], 0.0, v[1], v[2], v[3], 0.0]);
                            self.curve([v[4], 0.0, v[5], -v[2], v[6], 0.0])
                        }
                        (36, 9) => {
                            self.curve([v[0], v[1], v[2], v[3], v[4], 0.0]);
                            self.curve([v[5], 0.0, v[6], v[7], v[8], -(v[1] + v[3] + v[7])])
                        }
                        (37, 11) => {
                            let (dx, dy) = (v[0] + v[2] + v[4] + v[6] + v[8], v[1] + v[3] + v[5] + v[7] + v[9]);
                            let last = if dx.abs() > dy.abs() { (v[10], -dy) } else { (-dx, v[10]) };
                            self.curve([v[0], v[1], v[2], v[3], v[4], v[5]]);
                            self.curve([v[6], v[7], v[8], v[9], last.0, last.1])
                        }
                        _ => {
                            // the arithmetic of TN 5177 4.5 and 4.6
                            let mut s = v;
                            let r = arithmetic(b1, &mut s, &mut self.store)?;
                            s.extend(r);
                            self.stack = s;
                        }
                    }
                }
                _ => return None,
            }
        }
        Some(false)
    }
}

/// An operator of arithmetic or of the stack (TN 5177 4.5, 4.6): what it puts back on the stack.
fn arithmetic(op: u8, s: &mut Vec<f64>, store: &mut Vec<f64>) -> Option<Vec<f64>> {
    let pop = |s: &mut Vec<f64>| s.pop();
    Some(match op {
        3 => {
            let (a, b) = (pop(s)?, pop(s)?);
            vec![(a != 0.0 && b != 0.0) as u8 as f64]
        }
        4 => {
            let (a, b) = (pop(s)?, pop(s)?);
            vec![(a != 0.0 || b != 0.0) as u8 as f64]
        }
        5 => vec![(pop(s)? == 0.0) as u8 as f64],
        9 => vec![pop(s)?.abs()],
        10 => vec![pop(s)? + pop(s)?],
        11 => {
            let b = pop(s)?;
            vec![pop(s)? - b]
        }
        12 => {
            let (b, a) = (pop(s)?, pop(s)?);
            vec![if b == 0.0 { 0.0 } else { a / b }]
        }
        14 => vec![-pop(s)?],
        15 => vec![(pop(s)? == pop(s)?) as u8 as f64],
        18 => {
            pop(s)?;
            vec![]
        }
        20 => {
            let (k, v) = (pop(s)? as usize, pop(s)?);
            if k < 32 {
                store.resize(32, 0.0);
                store[k] = v
            }
            vec![]
        }
        21 => vec![store.get(pop(s)? as usize).copied().unwrap_or(0.0)],
        22 => {
            let (v2, v1, s2, s1) = (pop(s)?, pop(s)?, pop(s)?, pop(s)?);
            vec![if v1 <= v2 { s1 } else { s2 }]
        }
        // (random: any number above 0 and not above 1)
        23 => vec![0.5],
        24 => vec![pop(s)? * pop(s)?],
        26 => vec![pop(s)?.abs().sqrt()],
        27 => {
            let a = pop(s)?;
            vec![a, a]
        }
        28 => {
            let (b, a) = (pop(s)?, pop(s)?);
            vec![b, a]
        }
        29 => {
            let k = pop(s)?;
            let at = if k < 0.0 { s.len().checked_sub(1)? } else { s.len().checked_sub(1 + k as usize)? };
            vec![s[at]]
        }
        30 => {
            let (j, n) = (pop(s)? as i64, pop(s)? as usize);
            let from = s.len().checked_sub(n)?;
            if n > 0 {
                s[from..].rotate_right(j.rem_euclid(n as i64) as usize)
            }
            vec![]
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The CFF of a font of this Mac, by its PostScript name.
    fn font(file: &str, ps: &str) -> Option<(Vec<u8>, crate::Cmap)> {
        let f = crate::OnDisk::open(file, ps)?;
        Some((f.table(b"CFF ")?, crate::Cmap::of(&f.table(b"cmap")?)?))
    }
    const HIRAGINO: &str = "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc";
    /// INDEX and DICT as they are written are read back.
    #[test]
    fn indexes_and_dicts() {
        let items: Vec<Vec<u8>> = (0..300).map(|k| vec![k as u8; k % 7]).collect();
        let w = write_index(&items.iter().map(Vec::as_slice).collect::<Vec<_>>());
        let x = index(&w, 0).unwrap();
        assert_eq!((x.count, x.end), (300, w.len()));
        assert!((0..300).all(|k| x.get(&w, k) == Some(&items[k][..])));
        assert_eq!(index(&write_index(&[]), 0).unwrap().count, 0);
        let d = dict(&[0x8b, 0xf7, 0x00, 0x1c, 0x01, 0x00, 0x1e, 0xe2, 0xa2, 0x5f, 0x0c, 0x07, 0x1d, 0, 0, 0, 5, 17]).unwrap();
        assert_eq!(d.iter().map(|e| (e.op, e.args.clone())).collect::<Vec<_>>(), [(1207, vec![0.0, 108.0, 256.0, -2.25]), (17, vec![5.0])]);
    }
    /// A part of Hiragino Sans (CID-keyed): the charstrings of its glyphs as they were, CID by new glyph, every subroutine that they call where it was,
    /// each glyph in the font DICT that it had; and the part is far smaller than the font.
    #[test]
    fn a_part_of_a_cid_keyed_font() {
        let Some((b, cmap)) = font(HIRAGINO, "HiraginoSans-W3") else { return eprintln!("SKIPPED: no Hiragino Sans") };
        let cff = Cff::read(&b).unwrap();
        assert!(cff.cid_keyed());
        let order: Vec<u16> = [0].into_iter().chain("直骨あA".chars().map(|c| cmap.glyph(c as u32).unwrap() as u16)).collect();
        let part = cff.subset(&order).unwrap();
        assert!(part.len() < b.len() / 10, "{} of {}", part.len(), b.len());
        let p = Cff::read(&part).unwrap();
        assert_eq!(p.glyphs(), 5);
        assert_eq!(p.ids().unwrap_or_default(), [0, 1, 2, 3, 4], "each glyph is its own CID");
        for (k, g) in order.iter().enumerate() {
            assert_eq!(p.charstring(k as u16), cff.charstring(*g), "{k}");
            let (a, z) = (cff.walk(*g).unwrap(), p.walk(k as u16).unwrap());
            assert_eq!((a.bounds, &a.globals, &a.locals), (z.bounds, &z.globals, &z.locals), "{k}: the same subroutines and the same outline");
            // the font DICT of the glyph is the one that it had (by its name), with the same Private DICT
            let name = |c: &Cff, g: u16| c.privates[c.fd(g)].font.as_ref().and_then(|f| f.0.iter().find(|e| e.op == 1238).map(|e| e.args.clone()));
            assert_eq!(name(&p, k as u16), name(&cff, *g), "{k}");
            assert_eq!(p.privates[p.fd(k as u16)].entries.len(), cff.privates[cff.fd(*g)].entries.len());
        }
        let ros = p.top.iter().find(|e| e.op == 1230).unwrap();
        assert_eq!(p.strings.get(&part, ros.args[1] as usize - 391), Some(&b"Identity"[..]));
        // a kanji is larger than a kana, both stand on the line of the font
        let (k, a) = (p.bounds(1).unwrap(), p.bounds(3).unwrap());
        assert!(k[2] - k[0] > 600.0 && a[3] < k[3] + 50.0 && k[1] > -200.0, "{k:?} {a:?}");
    }
    /// Hiragino Sans GB calls subroutines: a part keeps each that its glyphs call, as it was and at its number, and empties the others.
    #[test]
    fn a_part_keeps_the_subroutines_that_it_calls() {
        let Some((b, cmap)) = font("/System/Library/Fonts/Hiragino Sans GB.ttc", "HiraginoSansGB-W3") else { return eprintln!("SKIPPED: no Hiragino Sans GB") };
        let cff = Cff::read(&b).unwrap();
        let order: Vec<u16> = [0].into_iter().chain("中文字幕骨直".chars().map(|c| cmap.glyph(c as u32).unwrap() as u16)).collect();
        let part = cff.subset(&order).unwrap();
        let p = Cff::read(&part).unwrap();
        let mut called = BTreeSet::new();
        for (k, g) in order.iter().enumerate() {
            let (a, z) = (cff.walk(*g).unwrap(), p.walk(k as u16).unwrap());
            assert_eq!((a.bounds, &a.globals, &a.locals), (z.bounds, &z.globals, &z.locals), "{k}");
            called.extend(a.globals);
        }
        assert!(!called.is_empty(), "the glyphs call subroutines");
        assert_eq!(p.globals.count, cff.globals.count, "every one at its number");
        for k in 0..cff.globals.count {
            let (a, z) = (cff.globals.get(&b, k).unwrap(), p.globals.get(&part, k).unwrap());
            if called.contains(&k) { assert_eq!(a, z, "{k}") } else { assert_eq!(z, [11], "{k}") }
        }
        assert!(part.len() < b.len() / 50, "{} of {}", part.len(), b.len());
    }
    /// A font thinned in place, CID-keyed or not, with subroutines or without: every glyph where it was with its name or CID and its font DICT,
    /// those that are kept drawn as they were, the others empty; its encoding, ordering and count of CIDs as they were.
    #[test]
    fn a_font_thinned_in_place() {
        let mut seen = 0;
        for (file, ps, text) in [
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", "HiraginoSansGB-W3", "中文字幕骨直"),
            ("/System/Library/Fonts/AppleSDGothicNeo.ttc", "AppleSDGothicNeo-Regular", "서울의봄"),
            ("/System/Library/Fonts/Supplemental/STIXGeneral.otf", "STIXGeneral-Regular", "Grüße ∑"),
        ] {
            let Some((b, cmap)) = font(file, ps) else { continue };
            seen += 1;
            let cff = Cff::read(&b).unwrap();
            let keep: BTreeSet<u16> = [0, 1, 2, 3].into_iter().chain(text.chars().filter_map(|c| cmap.glyph(c as u32)).map(|g| g as u16)).collect();
            let thin = cff.thinned(&keep).unwrap();
            let t = Cff::read(&thin).unwrap();
            assert_eq!((t.glyphs(), t.cid_keyed(), t.ids()), (cff.glyphs(), cff.cid_keyed(), cff.ids()), "{ps}");
            for g in 0..cff.glyphs() as u16 {
                assert_eq!(t.fd(g), cff.fd(g), "{ps} {g}");
                if keep.contains(&g) {
                    assert_eq!(t.charstring(g), cff.charstring(g), "{ps} {g}");
                    let (a, z) = (cff.walk(g).unwrap(), t.walk(g).unwrap());
                    assert_eq!((a.bounds, a.globals, a.locals), (z.bounds, z.globals, z.locals), "{ps} {g}");
                } else {
                    assert_eq!(t.charstring(g), Some(&[14u8][..]), "{ps} {g}");
                }
            }
            for op in [16, 1230, 1234] {
                let arg = |c: &Cff, k: usize| c.top.iter().find(|e| e.op == op).map(|e| e.args.get(k).copied());
                if op == 16 {
                    assert_eq!(t.table_at(16).filter(|_| arg(&cff, 0).flatten() > Some(1.0)), cff.table_at(16).filter(|_| arg(&cff, 0).flatten() > Some(1.0)), "{ps}");
                } else {
                    assert_eq!((arg(&t, 0), arg(&t, 1), arg(&t, 2)), (arg(&cff, 0), arg(&cff, 1), arg(&cff, 2)), "{ps} {op}");
                }
            }
            assert!(thin.len() < b.len() / 3, "{ps}: {} of {}", thin.len(), b.len());
        }
        assert!(seen > 0, "no font to thin");
    }
    /// Apple SD Gothic Neo, whichever way it is keyed: the part keeps its glyphs and their outlines.
    #[test]
    fn a_part_of_a_korean_font() {
        let Some((b, cmap)) = font("/System/Library/Fonts/AppleSDGothicNeo.ttc", "AppleSDGothicNeo-Bold") else { return eprintln!("SKIPPED: no Apple SD Gothic Neo") };
        let cff = Cff::read(&b).unwrap();
        let order: Vec<u16> = [0].into_iter().chain("서울의 봄".chars().filter(|c| *c != ' ').map(|c| cmap.glyph(c as u32).unwrap() as u16)).collect();
        let part = cff.subset(&order).unwrap();
        let p = Cff::read(&part).unwrap();
        for (k, g) in order.iter().enumerate() {
            assert_eq!(p.charstring(k as u16), cff.charstring(*g));
            assert_eq!(p.bounds(k as u16), cff.bounds(*g), "{k}");
        }
        assert!(part.len() < 200_000, "{}", part.len());
    }
    /// Every glyph of the fonts that letters of a PDF are written in can be followed to its end (no seac, no unknown operator).
    #[test]
    fn every_glyph_can_be_followed() {
        for (file, ps) in [(HIRAGINO, "HiraginoSans-W3"), ("/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc", "HiraginoSans-W6"), ("/System/Library/Fonts/AppleSDGothicNeo.ttc", "AppleSDGothicNeo-Regular")] {
            let Some((b, _)) = font(file, ps) else { continue };
            let cff = Cff::read(&b).unwrap();
            let bad: Vec<u16> = (0..cff.glyphs() as u16).filter(|g| cff.walk(*g).is_none()).collect();
            assert!(bad.is_empty(), "{ps}: {} of {}: {:?}", bad.len(), cff.glyphs(), &bad[..bad.len().min(10)]);
        }
    }
}
