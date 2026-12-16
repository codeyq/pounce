//! Letters on paper. A line of ASCII is written in Helvetica, which every reader of PDF has (ISO 32000-1 9.6.2.2); any other line, its letters
//! composed first (Normalization Form C: `nfc`), in a font of this Mac that has all of them (the first of `order` that does, else letter by letter),
//! embedded as a part of its outlines (TrueType, ISO/IEC 14496-22 5.3, or CFF, Adobe Technical Note 5176: `pn_sfnt`) in a Type 0 font (ISO 32000-1
//! 9.7): the codes of its letters are their UTF-16 (an embedded CMap, 9.7.5.3, that gives each one its glyph, and a ToUnicode CMap, 9.10.3). Han
//! characters are written in the forms of their language (`Han`). A mark that has no letter of its own with it stands on its letter where the font
//! says (GPOS), else over or under the middle of it. A font is embedded only as far as its maker allows it (OS/2 fsType, ISO/IEC 14496-22 5.1.9:
//! a part of it; the licence of macOS lets its fonts be embedded so). Letters that no font has (pictures of emoji have no outlines) are left out and
//! said: `missing`.
use super::{bidi, nfc};
use pn_sfnt::{Cmap, Glyf, OnDisk, Permits, Tag, u16_at};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

/// Widths of Helvetica in thousandths, from space to tilde (Adobe's metrics of the standard fonts; the Helvetica.ttc of macOS has the same).
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667,
    778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
/// The same of Helvetica-Bold.
const HELVETICA_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667,
    778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];
/// A font of macOS: its file and its PostScript name, plain and strong.
type Pair = [(&'static str, &'static str); 2];
const LATIN: Pair = [("/System/Library/Fonts/Helvetica.ttc", "Helvetica"), ("/System/Library/Fonts/Helvetica.ttc", "Helvetica-Bold")];
const CHINESE: Pair = [("/System/Library/Fonts/STHeiti Light.ttc", "STHeitiSC-Light"), ("/System/Library/Fonts/STHeiti Medium.ttc", "STHeitiSC-Medium")];
const JAPANESE: Pair = [("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", "HiraginoSans-W3"), ("/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc", "HiraginoSans-W6")];
const KOREAN: Pair = [("/System/Library/Fonts/AppleSDGothicNeo.ttc", "AppleSDGothicNeo-Regular"), ("/System/Library/Fonts/AppleSDGothicNeo.ttc", "AppleSDGothicNeo-Bold")];
const ARABIC: Pair = [("/System/Library/Fonts/GeezaPro.ttc", "GeezaPro"), ("/System/Library/Fonts/GeezaPro.ttc", "GeezaPro-Bold")];
const HEBREW: Pair = [("/System/Library/Fonts/ArialHB.ttc", "ArialHebrew"), ("/System/Library/Fonts/ArialHB.ttc", "ArialHebrew-Bold")];
const REST: Pair = [("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "ArialUnicodeMS"), ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "ArialUnicodeMS")];
/// Fonts in the order in which they are tried: Latin, Greek and Cyrillic; the Han characters in the forms of the language; Arabic; Hebrew; the other
/// two of Chinese, Japanese and Korean; the rest.
fn order(han: Han) -> [Pair; 7] {
    match han {
        Han::Chinese => [LATIN, CHINESE, ARABIC, HEBREW, KOREAN, JAPANESE, REST],
        Han::Japanese => [LATIN, JAPANESE, ARABIC, HEBREW, KOREAN, CHINESE, REST],
        Han::Korean => [LATIN, KOREAN, ARABIC, HEBREW, JAPANESE, CHINESE, REST],
    }
}
/// The forms that Han characters take (one code point has a Chinese, a Japanese and a Korean form: Unicode Standard 18.1): those of the language
/// of the words, Japanese where they have kana, Korean where they have Hangul, else those of the language that the document is written for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Han {
    #[default]
    Chinese,
    Japanese,
    Korean,
}
impl Han {
    /// Of a language ("ja", "ja-JP", "ko", "zh-CN"); Chinese of any other.
    pub fn of(language: &str) -> Han {
        match language.trim().to_ascii_lowercase().split(['-', '_']).next() {
            Some("ja") => Han::Japanese,
            Some("ko") => Han::Korean,
            _ => Han::Chinese,
        }
    }
}
fn kana(c: char) -> bool {
    matches!(c as u32, 0x3041..=0x309F | 0x30A0..=0x30FA | 0x30FC..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9D | 0x1B000..=0x1B16F)
}
fn hangul(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x3131..=0x318E | 0xA960..=0xA97F | 0xAC00..=0xD7A3 | 0xD7B0..=0xD7FF | 0xFFA0..=0xFFDC)
}
/// Words to be written, and the forms that their Han characters take.
pub trait Words {
    fn text(&self) -> &str;
    fn han(&self, f: &Fonts) -> Han;
}
impl Words for str {
    fn text(&self) -> &str {
        self
    }
    fn han(&self, f: &Fonts) -> Han {
        f.han_of(self)
    }
}
impl Words for String {
    fn text(&self) -> &str {
        self
    }
    fn han(&self, f: &Fonts) -> Han {
        f.han_of(self)
    }
}
/// A line of a paragraph that was broken or shortened: its Han characters take the forms of the paragraph (a line of kanji of a Japanese title is
/// Japanese).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    han: Han,
}
impl Line {
    /// Other words of the paragraph of this line.
    pub fn of(&self, text: String) -> Line {
        Line { text, han: self.han }
    }
}
impl Words for Line {
    fn text(&self) -> &str {
        &self.text
    }
    fn han(&self, _: &Fonts) -> Han {
        self.han
    }
}
impl std::ops::Deref for Line {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}
impl std::borrow::Borrow<str> for Line {
    fn borrow(&self) -> &str {
        &self.text
    }
}


/// The outlines of a font: TrueType ones read from the file glyph by glyph, or CFF.
enum Outlines {
    TrueType { file: OnDisk, loca: Vec<u8>, long: bool, glyf: u64 },
    Cff(Vec<u8>),
}
/// A font of a file, as much of it as is needed to measure, to choose and to place letters; TrueType outlines are read when they are embedded.
pub(super) struct Face {
    ps: String,
    upem: f64,
    cmap: Cmap,
    hmtx: Vec<u8>,
    metrics: usize,
    glyphs: usize,
    outlines: Outlines,
    gpos: Option<Vec<u8>>,
    /// head, hhea, maxp, OS/2, name, cvt, fpgm, prep and post as they are.
    tables: BTreeMap<Tag, Vec<u8>>,
}
impl Face {
    fn read(file: &str, ps: &str) -> Option<Face> {
        let f = OnDisk::open(file, ps)?;
        // (only what its maker lets be embedded, and as a part of it)
        if !Permits::of(f.table(b"OS/2").as_deref()).subset() {
            return None;
        }
        let cmap = Cmap::of(&f.table(b"cmap")?)?;
        let (h, hh, mx) = (f.table(b"head")?, f.table(b"hhea")?, f.table(b"maxp")?);
        let mut tables = BTreeMap::new();
        for t in [b"OS/2", b"name", b"cvt ", b"fpgm", b"prep"] {
            if let Some(d) = f.table(t) {
                tables.insert(*t, d);
            }
        }
        // (the names of glyphs are not needed: version 3 of post)
        let mut post = f.table(b"post").and_then(|p| p.get(..32).map(<[u8]>::to_vec)).unwrap_or_else(|| vec![0; 32]);
        post[..4].copy_from_slice(&[0, 3, 0, 0]);
        tables.insert(*b"post", post);
        let (hmtx, gpos) = (f.table(b"hmtx")?, f.table(b"GPOS"));
        let (upem, metrics, glyphs, long) = (u16_at(&h, 18)?.max(16) as f64, u16_at(&hh, 34)?, u16_at(&mx, 4)?, u16_at(&h, 50)? == 1);
        tables.insert(*b"head", h);
        tables.insert(*b"hhea", hh);
        tables.insert(*b"maxp", mx);
        let outlines = if f.has(b"glyf") {
            Outlines::TrueType { loca: f.table(b"loca")?, long, glyf: f.place(b"glyf")?.0, file: f }
        } else {
            Outlines::Cff(f.table(b"CFF ")?)
        };
        Some(Face { ps: ps.into(), upem, cmap, hmtx, metrics, glyphs, outlines, gpos, tables })
    }
    /// The glyph of a character; none for one that it has not.
    fn glyph(&self, c: char) -> Option<u16> {
        self.cmap.glyph(c as u32).filter(|g| *g > 0 && *g < self.glyphs).map(|g| g as u16)
    }
    /// In ems.
    fn advance(&self, g: u16) -> f64 {
        pn_sfnt::metric(&self.hmtx, self.metrics, g).0 as f64 / self.upem
    }
    /// The description of a TrueType glyph.
    fn outline(&self, g: u16) -> Vec<u8> {
        let Outlines::TrueType { file, loca, long, glyf } = &self.outlines else { return vec![] };
        let at = |g: usize| if *long { pn_sfnt::u32_at(loca, 4 * g) } else { u16_at(loca, 2 * g).map(|x| 2 * x) };
        let (Some(a), Some(z)) = (at(g as usize), at(g as usize + 1)) else { return vec![] };
        file.read(glyf + a as u64, z.saturating_sub(a)).unwrap_or_default()
    }
    /// The box of a glyph, in ems; none of one that draws nothing.
    fn bounds(&self, g: u16) -> Option<[f64; 4]> {
        let b = match &self.outlines {
            Outlines::TrueType { .. } => pn_sfnt::glyf_box(&self.outline(g)),
            Outlines::Cff(b) => pn_sfnt::cff::Cff::read(b)?.bounds(g),
        }?;
        Some(b.map(|v| v / self.upem))
    }
    fn number(&self, t: &[u8; 4], at: usize) -> f64 {
        let v = self.tables.get(t).and_then(|b| u16_at(b, at)).unwrap_or(0) as i16;
        v as f64 * 1000.0 / self.upem
    }
}
/// The fonts of this Mac, read once.
fn face(file: &str, ps: &str) -> Option<Arc<Face>> {
    static ALL: OnceLock<Mutex<HashMap<String, Option<Arc<Face>>>>> = OnceLock::new();
    let mut all = ALL.get_or_init(Default::default).lock().ok()?;
    all.entry(ps.to_string()).or_insert_with(|| Face::read(file, ps).map(Arc::new)).clone()
}
/// `rest`: with the font of the rest, which has letters of every script and no strong face.
fn faces(bold: bool, han: Han, rest: bool) -> impl Iterator<Item = Arc<Face>> {
    order(han).into_iter().filter(move |f| rest || *f != REST).filter_map(move |f| face(f[bold as usize].0, f[bold as usize].1))
}

/// A run of letters in one font, in the order in which they stand.
struct Run {
    /// None: Helvetica of the reader.
    face: Option<Arc<Face>>,
    text: Vec<char>,
    /// Of each letter: None where it stands after the one before it; of a mark on a letter, where it stands from the beginning of the run (in ems,
    /// across and up).
    at: Vec<Option<(f64, f64)>>,
    /// In ems.
    width: f64,
}
/// Characters that are not seen: controls, joiners, marks of direction and of variants.
fn unseen(c: char) -> bool {
    c.is_control() || matches!(c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFE00..=0xFE0F | 0xFEFF | 0xE0100..=0xE01EF)
}
fn ascii(c: char) -> bool {
    (' '..='~').contains(&c)
}
/// Where the marks of a run stand: on the letter before them as the font says (GPOS mark, and mkmk on the mark before), else over or under the
/// middle of it, above or below what is there already; and how wide the run is.
fn placed(f: &Face, text: &[char]) -> (Vec<Option<(f64, f64)>>, f64) {
    let (mut at, mut pen) = (vec![], 0.0);
    // the letter that marks stand on: its glyph and where it begins; its box, how high and how low its marks reach and the mark before, once a
    // mark stands on it (a line without marks is not measured more)
    let mut base: Option<(u16, f64)> = None;
    let mut on: Option<(Option<[f64; 4]>, f64, f64, Option<(u16, f64, f64)>)> = None;
    let gap = 0.04;
    for c in text {
        let Some(g) = f.glyph(*c) else {
            at.push(None);
            continue;
        };
        let class = nfc::class(*c);
        match base.filter(|_| class != 0) {
            Some((b, x0)) => {
                let (bb, top, low, before) = on.get_or_insert_with(|| {
                    let bb = f.bounds(b);
                    (bb, bb.map_or(0.0, |b| b[3]), bb.map_or(0.0, |b| b[1]), None)
                });
                let em = |v: (i32, i32)| (v.0 as f64 / f.upem, v.1 as f64 / f.upem);
                let gpos = f.gpos.as_deref();
                let said = before
                    .and_then(|(m, mx, my)| gpos.and_then(|p| pn_sfnt::gpos::attach(p, m, g, true)).map(|v| (mx + em(v).0, my + em(v).1)))
                    .or_else(|| gpos.and_then(|p| pn_sfnt::gpos::attach(p, b, g, false)).map(|v| (x0 + em(v).0, em(v).1)));
                let mb = f.bounds(g);
                let (x, y) = said.unwrap_or_else(|| {
                    let middle = bb.map_or(f.advance(b) / 2.0, |b| (b[0] + b[2]) / 2.0);
                    let x = x0 + middle - mb.map_or(0.0, |m| (m[0] + m[2]) / 2.0);
                    let y = match (class, mb) {
                        (214 | 216 | 228 | 230 | 232 | 234, Some(m)) => (*top + gap - m[1]).max(0.0),
                        (202 | 218 | 220 | 222 | 233, Some(m)) => (*low - gap - m[3]).min(0.0),
                        _ => 0.0,
                    };
                    (x, y)
                });
                // (what the next mark stands above or below)
                if let Some(m) = mb {
                    if m[1] + y >= 0.0 { *top = top.max(m[3] + y) } else { *low = low.min(m[1] + y) }
                }
                *before = Some((g, x, y));
                at.push(Some((x, y)));
            }
            None => {
                (base, on) = (Some((g, pen)), None);
                at.push(None);
                pen += f.advance(g);
            }
        }
    }
    (at, pen)
}
/// What one document writes: the forms of its Han characters, the fonts that it embeds, in the order of their first use, and the letters that are
/// used of each.
#[derive(Default)]
pub(super) struct Fonts {
    han: Han,
    used: Vec<(Arc<Face>, BTreeMap<char, u16>)>,
    missing: BTreeSet<char>,
}
impl Fonts {
    /// Of a document for people of this language (that of the window: "ja", "ko", "zh-CN" ...).
    pub fn of_language(language: &str) -> Fonts {
        Fonts { han: Han::of(language), ..Fonts::default() }
    }
    /// The forms of the Han characters of these words.
    pub fn han_of(&self, s: &str) -> Han {
        if s.chars().any(kana) {
            Han::Japanese
        } else if s.chars().any(hangul) {
            Han::Korean
        } else {
            self.han
        }
    }
    /// Letters of a line in the order in which they are read, as they are composed.
    fn letters(s: &str) -> Vec<char> {
        let s: Vec<char> = s.chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !unseen(*c)).collect();
        nfc::composed(&s)
    }
    /// Whether a line is written from the right (UAX #9 P2, P3: its first letter that has a direction is of a script written so).
    pub fn from_right<W: Words + ?Sized>(&self, s: &W) -> bool {
        bidi::from_right(&Fonts::letters(s.text()))
    }
    /// A line in runs of fonts that have its letters, in the order of the paper.
    fn runs(&mut self, s: &str, bold: bool, han: Han) -> Vec<Run> {
        let s = Fonts::letters(s);
        if s.iter().all(|c| ascii(*c)) {
            let w = if bold { &HELVETICA_BOLD } else { &HELVETICA };
            let width = s.iter().map(|c| w[*c as usize - 32] as f64).sum::<f64>() / 1000.0;
            return if s.is_empty() { vec![] } else { vec![Run { face: None, at: vec![None; s.len()], text: s, width }] };
        }
        let s = bidi::visual(&s);
        // a form that a font has not is written as the letter that it is a form of
        let in_face = |f: &Face, c: char| -> Option<Vec<char>> {
            if f.glyph(c).is_some() {
                return Some(vec![c]);
            }
            let p = bidi::plain(c);
            (p != [c] && p.iter().all(|x| f.glyph(*x).is_some())).then_some(p)
        };
        let run = |f: &Arc<Face>, text: Vec<char>| {
            let (at, width) = placed(f, &text);
            Run { face: Some(f.clone()), text, at, width }
        };
        // one font for the whole line, where one of a script has all of it
        if let Some(f) = faces(bold, han, false).find(|f| s.iter().all(|c| in_face(f, *c).is_some())) {
            let text: Vec<char> = s.iter().flat_map(|c| in_face(&f, *c).unwrap_or_default()).collect();
            return vec![run(&f, text)];
        }
        // else letter by letter, each in the first font that has it: what has no direction of its own, and a mark, stays in the font before it
        let mut out: Vec<(Arc<Face>, Vec<char>)> = vec![];
        for c in s {
            let neutral = !c.is_alphabetic() || nfc::class(c) != 0;
            let here = out.last().map(|r| r.0.clone()).filter(|f| neutral && in_face(f, c).is_some());
            let Some(f) = here.or_else(|| faces(bold, han, true).find(|f| in_face(f, c).is_some())) else {
                self.missing.insert(c);
                continue;
            };
            let cs = in_face(&f, c).unwrap_or_default();
            match out.last_mut() {
                Some(r) if Arc::ptr_eq(&r.0, &f) => r.1.extend(cs),
                _ => out.push((f, cs)),
            }
        }
        out.into_iter().map(|(f, text)| run(&f, text)).collect()
    }
    /// How wide a line is, in points.
    pub fn measure<W: Words + ?Sized>(&mut self, s: &W, bold: bool, size: f64) -> f64 {
        let han = s.han(self);
        self.runs(s.text(), bold, han).iter().map(|r| r.width).sum::<f64>() * size
    }
    /// A line within a width from x: at its left, or at its right where it is written from the right.
    pub fn show_in<W: Words + ?Sized>(&mut self, o: &mut String, x: f64, y: f64, w: f64, s: &W, bold: bool, size: f64) {
        let x = if self.from_right(s) { x + w - self.measure(s, bold, size) } else { x };
        self.show(o, x, y, s, bold, size)
    }
    /// Text operators for one line at (x, y), its left end: each run in its font, a mark that stands on a letter where it stands.
    pub fn show<W: Words + ?Sized>(&mut self, o: &mut String, x: f64, y: f64, s: &W, bold: bool, size: f64) {
        let han = s.han(self);
        let mut x = x;
        for r in self.runs(s.text(), bold, han) {
            match &r.face {
                None => {
                    let t: String = r.text.iter().collect();
                    let esc = t.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
                    *o += &format!("BT /{} {size} Tf {x:.2} {y:.2} Td ({esc}) Tj ET\n", if bold { "F2" } else { "F1" });
                }
                Some(f) => {
                    let k = match self.used.iter().position(|u| Arc::ptr_eq(&u.0, f)) {
                        Some(k) => k,
                        None => {
                            self.used.push((f.clone(), BTreeMap::new()));
                            self.used.len() - 1
                        }
                    };
                    // letters one after the other as one piece; each mark that is placed as one of its own
                    let (mut hex, mut from, mut pen) = (String::new(), x, x);
                    let piece = |o: &mut String, hex: &mut String, at: f64, y: f64| {
                        if !hex.is_empty() {
                            *o += &format!("BT /F{} {size} Tf {at:.2} {y:.2} Td <{}> Tj ET\n", k + 3, std::mem::take(hex));
                        }
                    };
                    for (c, at) in r.text.iter().zip(&r.at) {
                        let Some(g) = f.glyph(*c) else { continue };
                        self.used[k].1.insert(*c, g);
                        let code: String = c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("{u:04X}")).collect();
                        match at {
                            None => {
                                if hex.is_empty() {
                                    from = pen
                                }
                                hex += &code;
                                pen += f.advance(g) * size
                            }
                            Some((dx, dy)) => {
                                piece(o, &mut hex, from, y);
                                piece(o, &mut code.clone(), x + dx * size, y + dy * size)
                            }
                        }
                    }
                    piece(o, &mut hex, from, y);
                }
            }
            x += r.width * size
        }
    }
    /// Lines that fit into a width: broken at spaces, after a slash or a hyphen, between Chinese and Japanese letters; inside a word that is longer
    /// than a line (never between a letter and its mark).
    pub fn wrap<W: Words + ?Sized>(&mut self, s: &W, bold: bool, size: f64, w: f64) -> Vec<Line> {
        let han = s.han(self);
        let l = |text: String| Line { text, han };
        let mut out = vec![];
        for para in s.text().split('\n') {
            let mut line = String::new();
            for piece in pieces(para) {
                let tried = format!("{line}{piece}");
                if line.is_empty() || self.measure(&l(tried.trim_end().into()), bold, size) <= w {
                    line = tried;
                } else {
                    out.push(l(line.trim_end().to_string()));
                    line = piece.trim_start().to_string();
                }
                // a word that is longer than a line is broken where it has to be
                while self.measure(&l(line.trim_end().into()), bold, size) > w && line.chars().count() > 1 {
                    let cs: Vec<char> = line.chars().collect();
                    let mut n = 1;
                    while n < cs.len() && self.measure(&l(cs[..n + 1].iter().collect()), bold, size) <= w {
                        n += 1
                    }
                    while n < cs.len() && nfc::class(cs[n]) != 0 {
                        n += 1
                    }
                    out.push(l(cs[..n].iter().collect::<String>().trim_end().to_string()));
                    line = cs[n..].iter().collect::<String>().trim_start().to_string();
                }
            }
            out.push(l(line.trim_end().to_string()));
        }
        out
    }
    /// A line that fits into a width: what is longer ends at a word with an ellipsis (inside a word only where the first one is too long).
    pub fn fit<W: Words + ?Sized>(&mut self, s: &W, bold: bool, size: f64, w: f64) -> Line {
        let han = s.han(self);
        let l = |text: String| Line { text, han };
        let s = s.text();
        if self.measure(&l(s.into()), bold, size) <= w {
            return l(s.into());
        }
        let mut words = String::new();
        let mut best = None;
        for piece in pieces(s) {
            words += &piece;
            let t = l(format!("{}…", words.trim_end()));
            if self.measure(&t, bold, size) > w {
                break;
            }
            best = Some(t)
        }
        best.unwrap_or_else(|| {
            let cs: Vec<char> = s.chars().collect();
            let mut t = l(String::new());
            for n in (0..cs.len()).rev().filter(|n| cs.get(*n).is_none_or(|c| nfc::class(*c) == 0)) {
                t = l(format!("{}…", cs[..n].iter().collect::<String>().trim_end()));
                if self.measure(&t, bold, size) <= w {
                    break;
                }
            }
            if self.measure(&t, bold, size) <= w { t } else { l(String::new()) }
        })
    }
    /// The fonts as objects of the file; what a page names them by.
    pub fn objects(&self, add: &mut dyn FnMut(Vec<u8>) -> usize) -> String {
        let f1 = add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
        let f2 = add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
        let mut names = format!("/F1 {f1} 0 R /F2 {f2} 0 R");
        for (k, (face, used)) in self.used.iter().enumerate() {
            let id = embed(face, used, add);
            names += &format!(" /F{} {id} 0 R", k + 3);
        }
        names
    }
}
/// Where a line may be broken: after spaces, a slash or a hyphen, and around Chinese and Japanese letters.
fn pieces(s: &str) -> Vec<String> {
    let cjk = |c: char| matches!(c as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF);
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    let mut after = false;
    for c in s.chars() {
        let space = c == ' ' || c == '\t';
        if !cur.is_empty() && (after && !space || cjk(c) && !space) {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(c);
        after = space || c == '/' || c == '-' || cjk(c);
    }
    if !cur.is_empty() {
        out.push(cur)
    }
    out
}
/// Six capital letters that name a subset (ISO 32000-1 9.6.4): of the font and of its glyphs.
fn tag(ps: &str, glyphs: &[u16]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in ps.bytes().chain(glyphs.iter().flat_map(|g| g.to_be_bytes())) {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect()
}
/// The program of a part of a font: the glyphs that are used (and of TrueType those that they are made of), numbered anew in their order; the
/// stream of it and how a font descriptor names it (ISO 32000-1 9.9: FontFile2 of TrueType, FontFile3 of CFF as CIDFontType0C).
fn program(face: &Face, used: &BTreeMap<char, u16>) -> (Vec<u16>, Vec<u8>, &'static str) {
    let keep: BTreeSet<u16> = std::iter::once(0).chain(used.values().copied()).collect();
    if let Outlines::Cff(b) = &face.outlines {
        let order: Vec<u16> = keep.into_iter().collect();
        let cff = pn_sfnt::cff::Cff::read(b).and_then(|c| c.subset(&order)).unwrap_or_default();
        let mut s = format!("<< /Subtype /CIDFontType0C /Length {} >>\nstream\n", cff.len()).into_bytes();
        s.extend(&cff);
        s.extend(b"\nendstream");
        return (order, s, "FontFile3");
    }
    let outline = |g: u16| Some(face.outline(g));
    let g = Glyf { count: face.glyphs, outline: &outline };
    let keep = pn_sfnt::with_parts(keep.clone(), &g).unwrap_or(keep);
    let order: Vec<u16> = keep.iter().copied().collect();
    let new: HashMap<u16, u16> = order.iter().enumerate().map(|(i, g)| (*g, i as u16)).collect();
    let (glyf, loca) = pn_sfnt::glyf_loca(&keep, &g, true).unwrap_or_default();
    let mut t = face.tables.clone();
    let n = (order.len() as u16).to_be_bytes();
    let mut put = |tag: &[u8; 4], at: usize, v: &[u8]| {
        if let Some(b) = t.get_mut(tag).and_then(|b| b.get_mut(at..at + v.len())) {
            b.copy_from_slice(v)
        }
    };
    put(b"head", 50, &[0, 1]);
    put(b"hhea", 34, &n);
    put(b"maxp", 4, &n);
    t.insert(*b"glyf", glyf);
    t.insert(*b"loca", loca);
    t.insert(*b"hmtx", pn_sfnt::hmtx(&face.hmtx, face.metrics, &order));
    // a cmap of the letters of the BMP, as some readers want one
    let bmp: Vec<(u16, u16)> = used.iter().filter(|(c, _)| (**c as u32) < 0xffff).map(|(c, g)| (*c as u32 as u16, new[g])).collect();
    t.insert(*b"cmap", pn_sfnt::cmap4(&bmp));
    let file = pn_sfnt::write(t);
    let mut s = format!("<< /Length {} /Length1 {} >>\nstream\n", file.len(), file.len()).into_bytes();
    s.extend(&file);
    s.extend(b"\nendstream");
    (order, s, "FontFile2")
}
/// The objects of one embedded font: its program, a part of it, and the CMaps of its codes.
fn embed(face: &Face, used: &BTreeMap<char, u16>, add: &mut dyn FnMut(Vec<u8>) -> usize) -> usize {
    let (order, stream, key) = program(face, used);
    let new: HashMap<u16, u16> = order.iter().enumerate().map(|(i, g)| (*g, i as u16)).collect();
    let name = format!("{}+{}", tag(&face.ps, &order), face.ps);
    let file = add(stream);
    let bbox = [36, 38, 40, 42].map(|at| face.number(b"head", at).round());
    let (ascent, descent) = (face.number(b"hhea", 4).round(), face.number(b"hhea", 6).round());
    let cap = face.tables.get(b"OS/2").filter(|b| u16_at(b, 0).unwrap_or(0) >= 2 && b.len() >= 90).map_or(ascent, |_| face.number(b"OS/2", 88).round());
    let d = add(format!("<< /Type /FontDescriptor /FontName /{name} /Flags 32 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {ascent} /Descent {descent} /CapHeight {cap} /StemV 80 /{key} {file} 0 R >>", bbox[0], bbox[1], bbox[2], bbox[3]).into_bytes());
    let widths: Vec<String> = order.iter().skip(1).map(|g| format!("{}", (face.advance(*g) * 1000.0).round())).collect();
    // (the CID of a glyph is its number in the part: through CIDToGIDMap of TrueType, through the charset of the CFF)
    let kind = if key == "FontFile3" { "/CIDFontType0" } else { "/CIDFontType2" };
    let map = if key == "FontFile3" { "" } else { " /CIDToGIDMap /Identity" };
    let cid = add(format!("<< /Type /Font /Subtype {kind} /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {d} 0 R /DW 1000 /W [1 [{}]]{map} >>", widths.join(" ")).into_bytes());
    let codes: Vec<(String, u16, char)> = used.iter().map(|(c, g)| (c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("{u:04X}")).collect(), new[g], *c)).collect();
    let cmap_name = format!("Pounce-UTF16-{}", tag(&face.ps, &order));
    let space = "3 begincodespacerange\n<0000> <D7FF>\n<D800DC00> <DBFFDFFF>\n<E000> <FFFF>\nendcodespacerange\n";
    let mut e = format!("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> def\n/CMapName /{cmap_name} def\n/CMapType 1 def\n{space}");
    for part in codes.chunks(100) {
        e += &format!("{} begincidchar\n", part.len());
        part.iter().for_each(|(h, g, _)| e += &format!("<{h}> {g}\n"));
        e += "endcidchar\n";
    }
    e += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    let enc = add(format!("<< /Type /CMap /CMapName /{cmap_name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /Length {} >>\nstream\n{e}endstream", e.len()).into_bytes());
    let mut u = format!("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n{space}");
    for part in codes.chunks(100) {
        u += &format!("{} beginbfchar\n", part.len());
        // (a form of an Arabic letter is the letter, lam and alef as one are both)
        part.iter().for_each(|(h, _, c)| u += &format!("<{h}> <{}>\n", bidi::plain(*c).iter().flat_map(|x| x.encode_utf16(&mut [0; 2]).to_vec()).map(|x| format!("{x:04X}")).collect::<String>()));
        u += "endbfchar\n";
    }
    u += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    let to = add(format!("<< /Length {} >>\nstream\n{u}endstream", u.len()).into_bytes());
    add(format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name}-{cmap_name} /Encoding {enc} 0 R /DescendantFonts [{cid} 0 R] /ToUnicode {to} 0 R >>").into_bytes())
}
thread_local!(static MISSING: std::cell::RefCell<BTreeSet<char>> = const { std::cell::RefCell::new(BTreeSet::new()) });
impl Fonts {
    /// What was written left letters out: they are told to whoever asks `unprintable` on this thread.
    pub fn tell(&self) {
        MISSING.with(|m| m.borrow_mut().extend(&self.missing))
    }
}
/// Letters that PDF files written on this thread since it was last asked left out, as no font of this Mac has them.
pub fn unprintable() -> Vec<char> {
    MISSING.with(|m| std::mem::take(&mut *m.borrow_mut()).into_iter().collect())
}
