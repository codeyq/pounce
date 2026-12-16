//! Letters of every language on paper: a book, a contact sheet and a list as PDF are read back without the code that wrote them (objects by the
//! cross-reference table, fonts by their dictionaries, the codes of every line by the CMap of its font, the glyphs by the font program that the
//! file embeds, the letters by its ToUnicode CMap: ISO 32000-1 9.7, 9.10; ISO/IEC 14496-22 5.3), and every letter is in a font that draws it.
use pn_interchange::report::sheet::{self, Pixels, Sheet, Tile};
use pn_interchange::report::{Kind, Table, col};
use std::collections::HashMap;
use std::sync::Arc;

/// A PDF read back: its objects (dictionary, stream).
struct Pdf {
    objects: HashMap<usize, (String, Vec<u8>)>,
    pages: Vec<usize>,
}
fn find(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    h.get(from..)?.windows(n.len()).position(|w| w == n).map(|i| i + from)
}
fn after<'a>(d: &'a str, key: &str) -> Option<&'a str> {
    d.find(key).map(|i| d[i + key.len()..].trim_start())
}
fn number(d: &str, key: &str) -> Option<usize> {
    after(d, key)?.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}
impl Pdf {
    fn read(b: &[u8]) -> Pdf {
        let sx = (0..b.len() - 10).rev().find(|i| b[*i..].starts_with(b"startxref\n")).expect("startxref");
        let start: usize = std::str::from_utf8(&b[sx + 10..]).unwrap().lines().next().unwrap().parse().unwrap();
        let x = std::str::from_utf8(&b[start..]).unwrap();
        let mut lines = x.lines();
        assert_eq!(lines.next(), Some("xref"));
        let n: usize = lines.next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
        let at: Vec<usize> = (0..n).map(|_| lines.next().unwrap()[..10].parse().unwrap()).collect();
        let mut objects = HashMap::new();
        for i in 1..n {
            let o = at[i];
            let head = find(b, b"\n", o).unwrap() + 1;
            assert!(b[o..head].starts_with(format!("{i} 0 obj").as_bytes()));
            let end = find(b, b"\nendobj\n", head).unwrap();
            match find(b, b">>\nstream\n", head).filter(|k| *k < end) {
                Some(k) => {
                    let d = String::from_utf8_lossy(&b[head..k + 2]).to_string();
                    let len = number(&d, "/Length ").unwrap();
                    objects.insert(i, (d, b[k + 10..k + 10 + len].to_vec()));
                }
                None => drop(objects.insert(i, (String::from_utf8_lossy(&b[head..end]).to_string(), vec![]))),
            }
        }
        let kids = &objects[&2].0;
        let kids = &kids[kids.find("/Kids [").unwrap() + 7..];
        let pages = kids[..kids.find(']').unwrap()].split(" 0 R").filter_map(|p| p.split_whitespace().last()?.parse().ok()).collect();
        Pdf { objects, pages }
    }
    fn dict(&self, n: usize) -> &str {
        &self.objects[&n].0
    }
    fn stream(&self, n: usize) -> &[u8] {
        &self.objects[&n].1
    }
}
/// A font as the file has it.
struct Font {
    /// BaseFont.
    name: String,
    /// Of a standard font of every reader: none of these.
    codes: Option<Codes>,
}
struct Codes {
    /// The collection of characters of the CIDFont ("Adobe-Identity").
    collection: String,
    cid: HashMap<Vec<u8>, usize>,
    unicode: HashMap<Vec<u8>, String>,
    /// The outline of every glyph by its CID: the glyph description of TrueType (CIDToGIDMap /Identity), the charstring of CFF (by its charset).
    outlines: Vec<Vec<u8>>,
    cff: bool,
    /// Advances in thousandths, by CID (W, else DW).
    widths: HashMap<usize, f64>,
    default_width: f64,
    /// Units of the font program to an em.
    upem: f64,
}
impl Codes {
    /// Whether the glyph of a CID draws anything.
    fn draws(&self, cid: usize) -> bool {
        self.outlines.get(cid).is_some_and(|o| if self.cff { draws(o) } else { !o.is_empty() })
    }
    fn width(&self, cid: usize) -> f64 {
        self.widths.get(&cid).copied().unwrap_or(self.default_width)
    }
}
fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}
/// Pairs of `<code> value` between `begin` and `end` (begincidchar, beginbfchar).
fn pairs(cmap: &str, begin: &str, end: &str) -> Vec<(Vec<u8>, String)> {
    let mut out = vec![];
    for part in cmap.split(begin).skip(1) {
        for l in part.split(end).next().unwrap().lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() == 2 && t[0].starts_with('<') {
                out.push((hex(t[0].trim_matches(['<', '>'])), t[1].to_string()));
            }
        }
    }
    out
}
fn u16_at(b: &[u8], i: usize) -> usize {
    u16::from_be_bytes([b[i], b[i + 1]]) as usize
}
fn u32_at(b: &[u8], i: usize) -> usize {
    u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
/// A table of an sfnt font program.
fn table<'a>(b: &'a [u8], tag: &[u8]) -> &'a [u8] {
    let n = u16_at(b, 4);
    (0..n).map(|i| 12 + 16 * i).find(|e| &b[*e..*e + 4] == tag).map(|e| &b[u32_at(b, e + 8)..u32_at(b, e + 8) + u32_at(b, e + 12)]).unwrap()
}
/// The outlines of a TrueType font program, glyph by glyph.
fn outlines(b: &[u8]) -> Vec<Vec<u8>> {
    let (head, maxp, loca, glyf) = (table(b, b"head"), table(b, b"maxp"), table(b, b"loca"), table(b, b"glyf"));
    let long = u16_at(head, 50) == 1;
    let at = |g: usize| if long { u32_at(loca, 4 * g) } else { 2 * u16_at(loca, 2 * g) };
    (0..u16_at(maxp, 4)).map(|g| glyf[at(g)..at(g + 1)].to_vec()).collect()
}
/// The box of a TrueType glyph (xMin, yMin, xMax, yMax), in units of its font.
fn glyph_box(d: &[u8]) -> [f64; 4] {
    [2, 4, 6, 8].map(|i| i16::from_be_bytes([d[i], d[i + 1]]) as f64)
}
/// The items of a CFF INDEX, and where it ends (Adobe TN 5176 5).
fn cff_index(b: &[u8], at: usize) -> (Vec<Vec<u8>>, usize) {
    let n = u16_at(b, at);
    if n == 0 {
        return (vec![], at + 2);
    }
    let size = b[at + 2] as usize;
    let off = |k: usize| b[at + 3 + k * size..at + 3 + (k + 1) * size].iter().fold(0, |a, x| a << 8 | *x as usize);
    let base = at + 3 + (n + 1) * size - 1;
    ((0..n).map(|k| b[base + off(k)..base + off(k + 1)].to_vec()).collect(), base + off(n))
}
/// The operands of the operators of a CFF DICT (TN 5176 4) that are integers.
fn cff_dict(d: &[u8]) -> HashMap<u16, Vec<i64>> {
    let (mut out, mut args, mut i) = (HashMap::new(), vec![], 0);
    while i < d.len() {
        let b0 = d[i];
        match b0 {
            0..=21 => {
                let op = if b0 == 12 { i += 1; 1200 + d[i] as u16 } else { b0 as u16 };
                out.insert(op, std::mem::take(&mut args));
                i += 1
            }
            28 => (args.push(i16::from_be_bytes([d[i + 1], d[i + 2]]) as i64), i += 3).1,
            29 => (args.push(i32::from_be_bytes(d[i + 1..i + 5].try_into().unwrap()) as i64), i += 5).1,
            30 => {
                i += 1;
                while d[i] & 15 != 15 && d[i] >> 4 != 15 {
                    i += 1
                }
                args.push(0);
                i += 1
            }
            32..=246 => (args.push(b0 as i64 - 139), i += 1).1,
            247..=250 => (args.push((b0 as i64 - 247) * 256 + d[i + 1] as i64 + 108), i += 2).1,
            _ => (args.push(-(b0 as i64 - 251) * 256 - d[i + 1] as i64 - 108), i += 2).1,
        }
    }
    out
}
/// The charstrings of a CFF font program by CID: of a CID-keyed one through its charset, of another by glyph number.
fn cff_outlines(b: &[u8]) -> Vec<Vec<u8>> {
    let (_, names_end) = cff_index(b, b[2] as usize);
    let (tops, _) = cff_index(b, names_end);
    let top = cff_dict(&tops[0]);
    let (chars, _) = cff_index(b, top[&17][0] as usize);
    if !top.contains_key(&1230) {
        return chars;
    }
    let at = top[&15][0] as usize;
    let mut cids = vec![0usize];
    let mut i = at + 1;
    while cids.len() < chars.len() {
        match b[at] {
            0 => (cids.push(u16_at(b, i)), i += 2).1,
            f => {
                let first = u16_at(b, i);
                let left = if f == 2 { u16_at(b, i + 2) } else { b[i + 2] as usize };
                cids.extend(first..=first + left);
                i += if f == 2 { 4 } else { 3 }
            }
        }
    }
    let mut out = vec![vec![]; cids.iter().max().unwrap() + 1];
    for (g, c) in cids.iter().enumerate() {
        out[*c] = chars[g].clone();
    }
    out
}
/// Whether a Type 2 charstring draws (TN 5177): a path or a subroutine before its end.
fn draws(cs: &[u8]) -> bool {
    let (mut i, mut n, mut stems) = (0usize, 0usize, 0usize);
    while i < cs.len() {
        match cs[i] {
            28 => (i += 3, n += 1).1,
            32..=246 => (i += 1, n += 1).1,
            247..=254 => (i += 2, n += 1).1,
            255 => (i += 5, n += 1).1,
            1 | 3 | 18 | 23 => (stems += n / 2, n = 0, i += 1).2,
            19 | 20 => {
                stems += n / 2;
                n = 0;
                i += 1 + stems.div_ceil(8)
            }
            4..=8 | 10 | 21 | 22 | 24..=27 | 29..=31 => return true,
            12 => return matches!(cs.get(i + 1), Some(34..=37)),
            _ => return false,
        }
    }
    false
}
fn ref_after(d: &str, key: &str) -> usize {
    number(d, key).unwrap_or_else(|| panic!("{key} in {d}"))
}
/// Of a W array of single widths ([first [w w ...] ...]): the width of each CID.
fn widths(w: &str) -> HashMap<usize, f64> {
    let mut out = HashMap::new();
    let t: Vec<&str> = w.split(['[', ']']).collect();
    let mut k = 1;
    while k + 1 < t.len() {
        if let Ok(first) = t[k].trim().parse::<usize>() {
            for (i, x) in t[k + 1].split_whitespace().enumerate() {
                out.insert(first + i, x.parse().unwrap());
            }
        }
        k += 2
    }
    out
}
fn font(pdf: &Pdf, n: usize) -> Font {
    let d = pdf.dict(n);
    let name = after(d, "/BaseFont /").unwrap().split_whitespace().next().unwrap().to_string();
    if d.contains("/Subtype /Type1") {
        return Font { name, codes: None };
    }
    assert!(d.contains("/Subtype /Type0"), "{d}");
    let cmap = String::from_utf8_lossy(pdf.stream(ref_after(d, "/Encoding "))).to_string();
    let cid: HashMap<Vec<u8>, usize> = pairs(&cmap, "begincidchar", "endcidchar").into_iter().map(|(k, v)| (k, v.parse().unwrap())).collect();
    let to = String::from_utf8_lossy(pdf.stream(ref_after(d, "/ToUnicode "))).to_string();
    let unicode = pairs(&to, "beginbfchar", "endbfchar").into_iter().map(|(k, v)| (k, String::from_utf16(&hex(v.trim_matches(['<', '>'])).chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap())).collect();
    let c = pdf.dict(ref_after(d, "/DescendantFonts ["));
    let collection = format!("{}-{}", after(c, "/Registry (").unwrap().split(')').next().unwrap(), after(c, "/Ordering (").unwrap().split(')').next().unwrap());
    let fd = pdf.dict(ref_after(c, "/FontDescriptor "));
    let w = &c[c.find("/W [").unwrap() + 3..];
    let widths = widths(&w[..w.find("]]").unwrap() + 2]);
    let default_width = number(c, "/DW ").unwrap_or(1000) as f64;
    // TrueType through CIDToGIDMap /Identity; CFF (CIDFontType0C) through its charset
    let (outlines, cff, upem) = if c.contains("/Subtype /CIDFontType2") {
        assert!(c.contains("/CIDToGIDMap /Identity"), "{c}");
        let program = pdf.stream(ref_after(fd, "/FontFile2 "));
        (outlines(program), false, u16_at(table(program, b"head"), 18) as f64)
    } else {
        assert!(c.contains("/Subtype /CIDFontType0") && !c.contains("CIDToGIDMap"), "{c}");
        let f = ref_after(fd, "/FontFile3 ");
        assert!(pdf.dict(f).contains("/Subtype /CIDFontType0C"), "{}", pdf.dict(f));
        (cff_outlines(pdf.stream(f)), true, 1000.0)
    };
    Font { name, codes: Some(Codes { collection, cid, unicode, outlines, cff, widths, default_width, upem }) }
}
/// Helvetica in thousandths, from space to tilde (Adobe's metrics of the standard fonts, which every reader has).
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667,
    778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
const HELVETICA_BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667,
    778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];
/// A piece of text as one text object has it: in one font, from (x, y), as wide as the advances of its glyphs.
#[derive(Debug, Clone)]
struct Run {
    font: String,
    size: f64,
    x: f64,
    y: f64,
    /// The letters of each code, and its CID (of a standard font none).
    units: Vec<(String, Option<usize>)>,
    /// Of each code: the outline that the font program has for it, its advance in points.
    outlines: Vec<Vec<u8>>,
    advances: Vec<f64>,
    upem: f64,
    width: f64,
}
/// A line as the paper has it: its letters in the order in which they stand, where it begins and ends, and its runs.
#[derive(Debug)]
struct Line {
    y: f64,
    x: f64,
    right: f64,
    text: String,
    /// The letters of each code, in the order of the paper.
    units: Vec<String>,
    fonts: Vec<String>,
    runs: Vec<Run>,
}
/// Every line of every page; a letter that is not drawn by the font that it is written in is a fault.
fn lines(pdf: &Pdf) -> (Vec<Vec<Line>>, Vec<String>) {
    let (pages, faults) = runs(pdf);
    let pages = pages
        .into_iter()
        .map(|p| {
            // runs of one line, one after the other
            let mut merged: Vec<Line> = vec![];
            for r in p {
                let text: String = r.units.iter().map(|u| u.0.as_str()).collect();
                match merged.last_mut().filter(|m| (m.y - r.y).abs() < 0.01) {
                    Some(m) => {
                        m.text += &text;
                        m.units.extend(r.units.iter().map(|u| u.0.clone()));
                        m.fonts.push(r.font.clone());
                        (m.x, m.right) = (m.x.min(r.x), m.right.max(r.x + r.width));
                        m.runs.push(r)
                    }
                    None => merged.push(Line { y: r.y, x: r.x, right: r.x + r.width, text, units: r.units.iter().map(|u| u.0.clone()).collect(), fonts: vec![r.font.clone()], runs: vec![r] }),
                }
            }
            merged
        })
        .collect();
    (pages, faults)
}
/// Every run of every page, as it was written.
fn runs(pdf: &Pdf) -> (Vec<Vec<Run>>, Vec<String>) {
    let mut faults = vec![];
    let mut pages = vec![];
    for p in &pdf.pages {
        let d = pdf.dict(*p);
        let res = &d[d.find("/Font << ").unwrap() + 9..];
        let t: Vec<&str> = res[..res.find(">>").unwrap()].split_whitespace().collect();
        let fonts: HashMap<String, Font> = t.chunks(4).map(|c| (c[0].trim_start_matches('/').to_string(), font(pdf, c[1].parse().unwrap()))).collect();
        let content = String::from_utf8_lossy(pdf.stream(ref_after(d, "/Contents "))).to_string();
        let mut out = vec![];
        for l in content.lines().filter(|l| l.starts_with("BT /") && l.ends_with(" Tj ET")) {
            let t: Vec<&str> = l.split_whitespace().collect();
            let (name, size, x, y): (&str, f64, f64, f64) = (t[1].trim_start_matches('/'), t[2].parse().unwrap(), t[4].parse().unwrap(), t[5].parse().unwrap());
            let f = &fonts[name];
            let (mut units, mut outlines, mut advances) = (vec![], vec![], vec![]);
            let mut width = 0.0;
            match &f.codes {
                None => {
                    let (a, z) = (l.find("Td (").unwrap() + 4, l.rfind(") Tj").unwrap());
                    let s = l[a..z].replace("\\(", "(").replace("\\)", ")").replace("\\\\", "\\");
                    if !s.chars().all(|c| (' '..='~').contains(&c)) || !["Helvetica", "Helvetica-Bold"].contains(&f.name.as_str()) {
                        faults.push(format!("'{s}' in the standard font {}", f.name))
                    }
                    let w = if f.name == "Helvetica" { &HELVETICA } else { &HELVETICA_BOLD };
                    advances.extend(s.chars().map(|c| w[c as usize - 32] as f64 * size / 1000.0));
                    width = advances.iter().sum();
                    units.extend(s.chars().map(|c| (c.to_string(), None)));
                    outlines.extend(s.chars().map(|_| vec![]));
                }
                Some(c) => {
                    if c.collection != "Adobe-Identity" {
                        faults.push(format!("{} is of {}", f.name, c.collection))
                    }
                    let h = hex(l[l.find("Td <").unwrap() + 4..l.find("> Tj").unwrap()].trim());
                    let mut i = 0;
                    while i < h.len() {
                        // (two bytes, or four of a pair of surrogates)
                        let n = if (0xD8..=0xDB).contains(&h[i]) { 4 } else { 2 };
                        let code = h[i..i + n].to_vec();
                        i += n;
                        let Some(g) = c.cid.get(&code) else {
                            faults.push(format!("{code:02X?} has no glyph in {}", f.name));
                            continue;
                        };
                        let u = c.unicode.get(&code).cloned().unwrap_or_default();
                        if !c.draws(*g) && !u.chars().all(char::is_whitespace) {
                            faults.push(format!("'{u}' is no outline in {}", f.name));
                        }
                        width += c.width(*g) * size / 1000.0;
                        advances.push(c.width(*g) * size / 1000.0);
                        outlines.push(c.outlines.get(*g).cloned().unwrap_or_default());
                        units.push((u, Some(*g)));
                    }
                }
            };
            let upem = f.codes.as_ref().map_or(1000.0, |c| c.upem);
            out.push(Run { font: f.name.clone(), size, x, y, units, outlines, advances, upem, width })
        }
        pages.push(out)
    }
    (pages, faults)
}
/// Where the pictures of each page lie: x, y, width, height.
fn pictures(pdf: &Pdf) -> Vec<Vec<[f64; 4]>> {
    pdf.pages
        .iter()
        .map(|p| {
            let content = String::from_utf8_lossy(pdf.stream(ref_after(pdf.dict(*p), "/Contents "))).to_string();
            content
                .lines()
                .filter(|l| l.starts_with("q ") && l.ends_with(" Do Q"))
                .map(|l| {
                    let t: Vec<f64> = l.split_whitespace().skip(1).take(6).map(|x| x.parse().unwrap()).collect();
                    [t[4], t[5], t[0], t[3]]
                })
                .collect()
        })
        .collect()
}
fn px(w: u32, h: u32) -> Pixels {
    Pixels { width: w, height: h, zlib: Arc::new(vec![0x78, 0x9c, 3, 0, 0, 0, 0, 1]), profile: None, inks: 0 }
}
/// Titles in the seven languages of the window and in others; Arabic and Hebrew are written from the right.
const TITLES: [(&str, bool); 13] = [
    ("Summer by the sea", false),
    ("夏天的海，两只猫", false),
    ("Grüße aus München", false),
    ("Año nuevo en España, ¿qué tal?", false),
    ("Été à Nice, Ça va, œuvre", false),
    ("東京の春、さくらとカメラ", false),
    ("서울의 봄", false),
    ("Søren Ødegård Æble", false),
    ("Привет, Москва", false),
    ("Καλημέρα Αθήνα", false),
    ("Łódź, Kraków, Ostrava ů", false),
    ("مرحبا بالعالم", true),
    ("שלום עולם", true),
];
/// What is read back is what was written: from the right, read from the right.
fn read_as(line: &Line, from_right: bool) -> String {
    if from_right { line.units.iter().rev().map(String::as_str).collect() } else { line.text.clone() }
}
fn keep(name: &str, b: &[u8]) {
    if let Some(d) = std::env::var_os("PAPER_LETTERS_KEEP") {
        std::fs::write(std::path::Path::new(&d).join(name), b).unwrap();
    }
}
/// A book whose cover title and the titles of whose photos are in every language: each comes back whole, every letter in a font that draws it.
#[test]
fn every_language_in_a_book() {
    for (title, right) in TITLES {
        let tiles = vec![Tile { picture: px(300, 200), label: vec![title.into()], ..Default::default() }, Tile { picture: px(200, 300), label: vec![title.into()], ..Default::default() }];
        let s = Sheet { title: title.into(), paper: [595.0, 595.0], margin: 28.0, tiles, book: true, ..Default::default() };
        let b = sheet::write(&s).unwrap();
        keep(&format!("book-{}.pdf", title.split_whitespace().next().unwrap()), &b);
        let (pages, faults) = lines(&Pdf::read(&b));
        assert!(faults.is_empty(), "{title}: {faults:#?}");
        let cover: Vec<String> = pages[0].iter().map(|l| read_as(l, right)).collect();
        assert_eq!(cover, [title, title], "{title}: {:?}", pages[0]);
        assert!(pages[1].iter().any(|l| read_as(l, right) == title), "{title}: {:?}", pages[1]);
        assert!(pn_interchange::report::unprintable().is_empty(), "{title}");
    }
}
/// A letter that no font of this Mac draws (a picture of an emoji) is left out and said; the rest of the line is there.
#[test]
fn what_cannot_be_printed_is_said() {
    let _ = pn_interchange::report::unprintable();
    let s = Sheet { title: "Party 🎉 time".into(), tiles: vec![Tile { picture: px(300, 200), label: vec!["Cake 🎂".into()], ..Default::default() }], book: true, ..Default::default() };
    let b = sheet::write(&s).unwrap();
    let (pages, faults) = lines(&Pdf::read(&b));
    assert!(faults.is_empty(), "{faults:#?}");
    let said: Vec<&str> = pages[0].iter().map(|l| l.text.as_str()).collect();
    assert_eq!(said, ["Party  time", "Cake "]);
    assert_eq!(pn_interchange::report::unprintable(), ['🎂', '🎉']);
    assert!(pn_interchange::report::unprintable().is_empty(), "said once");
}
/// Contact sheets and lists write their letters the same way: names of files and cells in every language.
#[test]
fn sheets_and_lists_too() {
    let tiles = TITLES.iter().map(|(t, _)| Tile { picture: px(320, 180), label: vec![t.to_string(), "00:00:01:00".into()], ..Default::default() }).collect();
    let s = Sheet { title: "Λίστα · 清单 · 목록".into(), about: vec!["Ünïcödé".into()], cols: 3, tiles, ..Default::default() };
    let b = sheet::write(&s).unwrap();
    keep("sheet.pdf", &b);
    let (pages, faults) = lines(&Pdf::read(&b));
    assert!(faults.is_empty(), "{faults:#?}");
    let all: Vec<String> = pages.iter().flatten().map(|l| l.text.clone()).collect();
    assert!(all.contains(&"Λίστα · 清单 · 목록".to_string()) && all.contains(&"Ünïcödé".to_string()), "{all:?}");
    for (t, right) in TITLES {
        assert!(pages.iter().flatten().any(|l| read_as(l, right) == t), "{t}: {all:?}");
    }
    let t = Table {
        title: "Médias · 素材 · 미디어".into(),
        about: vec!["Привет".into()],
        columns: vec![col("name", "Name", "名称", 20), col("note", "Note", "备注", 30)],
        rows: TITLES.iter().map(|(t, _)| vec![t.to_string(), "Ελληνικά".into()]).collect(),
        ..Default::default()
    };
    let b = t.write(Kind::Pdf, false, Default::default()).unwrap();
    keep("list.pdf", &b);
    let (pages, faults) = lines(&Pdf::read(&b));
    assert!(faults.is_empty(), "{faults:#?}");
    let all: Vec<String> = pages.iter().flatten().map(|l| l.text.clone()).collect();
    for (t, right) in TITLES {
        assert!(pages.iter().flatten().any(|l| read_as(l, right).starts_with(t) || read_as(l, right).ends_with(t)), "{t}: {all:?}");
    }
    assert!(all[0] == "Médias · 素材 · 미디어" && all.iter().any(|l| l == "Привет"), "{all:?}");
}
/// A long title of a book is on lines within its margins, and a long title of a photo is below it whole: broken at words, not cut.
#[test]
fn long_titles_are_broken_into_lines() {
    let long = "A walk along the river from the old mill to the bridge and back again in the rain, Grüße";
    let tiles = vec![Tile { picture: px(300, 200), ..Default::default() }, Tile { picture: px(200, 300), label: vec![long.into()], ..Default::default() }, Tile { picture: px(200, 300), ..Default::default() }];
    let s = Sheet { title: long.into(), paper: [595.0, 595.0], margin: 28.0, tiles, book: true, ..Default::default() };
    let b = sheet::write(&s).unwrap();
    let (pages, faults) = lines(&Pdf::read(&b));
    assert!(faults.is_empty(), "{faults:#?}");
    let cover: Vec<&str> = pages[0].iter().map(|l| l.text.as_str()).collect();
    assert!(cover.len() > 1 && cover.join(" ") == long, "{cover:?}");
    assert!(pages[0].iter().all(|l| l.x >= 28.0), "{:?}", pages[0]);
    let caption: Vec<&str> = pages[1].iter().filter(|l| l.text != "1").map(|l| l.text.as_str()).collect();
    assert!(caption.len() > 1 && caption.join(" ") == long, "{caption:?}");
}

// ------------------------------------------------------------------ fonts of this Mac, read here without the code of the product

/// The tables of a font of this Mac, by its PostScript name.
fn mac_font(file: &str, ps: &str) -> Option<HashMap<[u8; 4], Vec<u8>>> {
    let b = std::fs::read(file).ok()?;
    let starts: Vec<usize> = if &b[..4] == b"ttcf" { (0..u32_at(&b, 8)).map(|i| u32_at(&b, 12 + 4 * i)).collect() } else { vec![0] };
    for s in starts {
        let t: HashMap<[u8; 4], Vec<u8>> = (0..u16_at(&b, s + 4))
            .map(|i| {
                let e = s + 12 + 16 * i;
                (b[e..e + 4].try_into().unwrap(), b[u32_at(&b, e + 8)..u32_at(&b, e + 8) + u32_at(&b, e + 12)].to_vec())
            })
            .collect();
        let name = &t[b"name"];
        let found = (0..u16_at(name, 2)).map(|i| 6 + 12 * i).find(|r| u16_at(name, r + 6) == 6).map(|r| {
            let at = u16_at(name, 4) + u16_at(name, r + 10);
            let bytes = &name[at..at + u16_at(name, r + 8)];
            if u16_at(name, r) == 1 { bytes.iter().map(|c| *c as char).collect::<String>() } else { String::from_utf16_lossy(&bytes.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()) }
        });
        if found.as_deref() == Some(ps) {
            return Some(t);
        }
    }
    None
}
/// The glyph of a character by the cmap of a font (a subtable of Unicode of format 12 or 4).
fn mac_glyph(t: &HashMap<[u8; 4], Vec<u8>>, c: char) -> usize {
    let cmap = &t[b"cmap"];
    let c = c as usize;
    let subs: Vec<usize> = (0..u16_at(cmap, 2)).filter(|i| matches!((u16_at(cmap, 4 + 8 * i), u16_at(cmap, 6 + 8 * i)), (0, _) | (3, 1 | 10))).map(|i| u32_at(cmap, 8 + 8 * i)).collect();
    if let Some(at) = subs.iter().find(|at| u16_at(cmap, **at) == 12) {
        for g in 0..u32_at(cmap, at + 12) {
            let e = at + 16 + 12 * g;
            if (u32_at(cmap, e)..=u32_at(cmap, e + 4)).contains(&c) {
                return u32_at(cmap, e + 8) + c - u32_at(cmap, e);
            }
        }
        return 0;
    }
    let at = *subs.iter().find(|at| u16_at(cmap, **at) == 4).unwrap();
    let segs = u16_at(cmap, at + 6) / 2;
    let s = (0..segs).find(|s| c <= u16_at(cmap, at + 14 + 2 * s)).unwrap();
    let of = |k: usize| at + 16 + 2 * segs * k + 2 * s;
    let (start, delta, range) = (u16_at(cmap, of(1)), u16_at(cmap, of(2)), u16_at(cmap, of(3)));
    if c < start {
        return 0;
    }
    if range == 0 { (c + delta) & 0xffff } else { (u16_at(cmap, of(3) + range + 2 * (c - start)) + delta) & 0xffff }
}
/// The outline of a character in a font of this Mac: its glyph description of TrueType, or its charstring of CFF.
fn mac_outline(file: &str, ps: &str, c: char) -> Vec<u8> {
    let t = mac_font(file, ps).unwrap_or_else(|| panic!("{ps}"));
    let g = mac_glyph(&t, c);
    if let Some(cff) = t.get(b"CFF ") {
        let (_, names_end) = cff_index(cff, cff[2] as usize);
        let (tops, _) = cff_index(cff, names_end);
        return cff_index(cff, cff_dict(&tops[0])[&17][0] as usize).0[g].clone();
    }
    let long = u16_at(&t[b"head"], 50) == 1;
    let (loca, glyf) = (&t[b"loca"], &t[b"glyf"]);
    let at = |g: usize| if long { u32_at(loca, 4 * g) } else { 2 * u16_at(loca, 2 * g) };
    glyf[at(g)..at(g + 1)].to_vec()
}
const HIRAGINO_W3: (&str, &str) = ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", "HiraginoSans-W3");
const HIRAGINO_W6: (&str, &str) = ("/System/Library/Fonts/ヒラギノ角ゴシック W6.ttc", "HiraginoSans-W6");
const HEITI: (&str, &str) = ("/System/Library/Fonts/STHeiti Light.ttc", "STHeitiSC-Light");
const HEITI_MEDIUM: (&str, &str) = ("/System/Library/Fonts/STHeiti Medium.ttc", "STHeitiSC-Medium");
const GOTHIC: (&str, &str) = ("/System/Library/Fonts/AppleSDGothicNeo.ttc", "AppleSDGothicNeo-Regular");
const GOTHIC_BOLD: (&str, &str) = ("/System/Library/Fonts/AppleSDGothicNeo.ttc", "AppleSDGothicNeo-Bold");
/// The outline of a letter as a run of the paper has it, and the font of the run.
fn on_paper(pages: &[Vec<Line>], c: char) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    for r in pages.iter().flatten().flat_map(|l| &l.runs) {
        for (u, o) in r.units.iter().zip(&r.outlines) {
            if u.0 == c.to_string() {
                out.push((r.font.clone(), o.clone()))
            }
        }
    }
    out
}
/// The font of a run: its CIDFont without the six letters of its part (ISO 32000-1 9.6.4), without the name of the CMap (9.7.6.1).
fn face(name: &str) -> &str {
    let name = name.split_once('+').map_or(name, |x| x.1);
    name.split_once("-Pounce-").map_or(name, |x| x.0)
}

/// Han characters take the forms of the language of their words: Japanese ones where the words have kana or the window is Japanese, Korean ones
/// where they have Hangul or the window is Korean, else Chinese ones. Of 直 and 骨, whose forms differ, the paper has the outline of the font of
/// that language, plain below a photo and strong on the cover; a line of kanji alone that a Japanese title was broken into stays Japanese; lists
/// alike.
#[test]
fn han_in_the_forms_of_its_language() {
    if mac_font(HIRAGINO_W3.0, HIRAGINO_W3.1).is_none() || mac_font(GOTHIC.0, GOTHIC.1).is_none() {
        return eprintln!("SKIPPED: no Hiragino Sans or Apple SD Gothic Neo");
    }
    let cases = [
        ("骨と直", "", (HIRAGINO_W3, HIRAGINO_W6)),
        ("直骨", "ja", (HIRAGINO_W3, HIRAGINO_W6)),
        ("直骨", "ja-JP", (HIRAGINO_W3, HIRAGINO_W6)),
        ("直骨", "", (HEITI, HEITI_MEDIUM)),
        ("直骨", "zh-CN", (HEITI, HEITI_MEDIUM)),
        ("直骨 さくら", "zh-CN", (HIRAGINO_W3, HIRAGINO_W6)),
        ("直骨", "ko", (GOTHIC, GOTHIC_BOLD)),
        ("서울 直骨", "", (GOTHIC, GOTHIC_BOLD)),
    ];
    for (title, language, (plain, strong)) in cases {
        let tiles = vec![Tile { picture: px(300, 200), label: vec![title.into()], ..Default::default() }];
        let s = Sheet { title: title.into(), paper: [595.0, 595.0], margin: 28.0, tiles, book: true, language: language.into(), ..Default::default() };
        let b = sheet::write(&s).unwrap();
        keep(&format!("han-{title}-{language}.pdf"), &b);
        let (pages, faults) = lines(&Pdf::read(&b));
        assert!(faults.is_empty(), "{title} {language}: {faults:#?}");
        for c in ['直', '骨'] {
            let found = on_paper(&pages, c);
            assert_eq!(found.len(), 2, "{title} {language}: {c} below the photo and on the cover");
            // (the cover is written first)
            for (k, (font, outline)) in found.iter().enumerate() {
                let (file, ps) = if k == 0 { strong } else { plain };
                assert_eq!(face(font), ps, "{title} {language}: {c}");
                assert_eq!(*outline, mac_outline(file, ps, c), "{title} {language}: {c} as {ps} draws it");
            }
        }
    }
    // the forms differ: what Japanese has is not what Chinese has
    assert_ne!(mac_outline(HIRAGINO_W3.0, HIRAGINO_W3.1, '直'), mac_outline(HEITI.0, HEITI.1, '直'));
    // a Japanese title on three lines, two of them kanji alone
    let title = format!("さくら {}", "直骨".repeat(36));
    let s = Sheet { title: title.clone(), paper: [595.0, 595.0], margin: 28.0, tiles: vec![Tile { picture: px(300, 200), ..Default::default() }], book: true, ..Default::default() };
    let (pages, faults) = lines(&Pdf::read(&sheet::write(&s).unwrap()));
    assert!(faults.is_empty(), "{faults:#?}");
    assert!(pages[0].len() == 3 && pages[0][1..].iter().all(|l| !l.text.contains('さ')), "{:?}", pages[0].iter().map(|l| &l.text).collect::<Vec<_>>());
    assert!(pages[0].iter().all(|l| l.fonts.iter().all(|f| face(f) == HIRAGINO_W6.1)), "{:?}", pages[0].iter().map(|l| &l.fonts).collect::<Vec<_>>());
    // a list for people of Japanese
    for (language, ps) in [("ja", HIRAGINO_W3.1), ("", HEITI.1)] {
        let t = Table { title: "List".into(), columns: vec![col("name", "Name", "名称", 20)], rows: vec![vec!["直骨".into()]], language: language.into(), ..Default::default() };
        let (pages, _) = lines(&Pdf::read(&t.write(Kind::Pdf, false, Default::default()).unwrap()));
        assert_eq!(on_paper(&pages, '直').iter().map(|x| face(&x.0).to_string()).collect::<Vec<_>>(), [ps], "{language}");
    }
}
/// Korean is written in a Korean font that has a strong face: the title of the cover in Apple SD Gothic Neo Bold, its outlines those of the bold
/// face; the title of a photo in the plain one.
#[test]
fn korean_has_its_bold() {
    if mac_font(GOTHIC_BOLD.0, GOTHIC_BOLD.1).is_none() {
        return eprintln!("SKIPPED: no Apple SD Gothic Neo");
    }
    let tiles = vec![Tile { picture: px(300, 200), label: vec!["서울의 봄".into()], ..Default::default() }];
    let s = Sheet { title: "서울의 봄".into(), paper: [595.0, 595.0], margin: 28.0, tiles, book: true, ..Default::default() };
    let (pages, faults) = lines(&Pdf::read(&sheet::write(&s).unwrap()));
    assert!(faults.is_empty(), "{faults:#?}");
    let found = on_paper(&pages, '서');
    assert_eq!(found.iter().map(|x| face(&x.0)).collect::<Vec<_>>(), [GOTHIC_BOLD.1, GOTHIC.1]);
    assert_eq!(found[0].1, mac_outline(GOTHIC_BOLD.0, GOTHIC_BOLD.1, '서'));
    assert_ne!(found[0].1, mac_outline(GOTHIC.0, GOTHIC.1, '서'), "bold is not the plain face");
    assert_eq!(found[1].1, mac_outline(GOTHIC.0, GOTHIC.1, '서'));
    assert!(pages[0].iter().all(|l| l.fonts.len() == 1 && l.text == "서울의 봄"), "{:?}", pages[0]);
}
/// A line whose first letter with a direction is written from the right (UAX #9 P2, P3) stands at the right of its room: titles below photos in
/// a book and on a contact sheet, at the right end of their photo; the title of a sheet and of a list at the right margin; a cell of a list at
/// the right of its column. Others stand at the left.
#[test]
fn lines_from_the_right_stand_at_the_right() {
    let near = |a: f64, b: f64| (a - b).abs() < 0.6;
    let (hebrew, arabic, latin) = ("שלום עולם", "مرحبا بالعالم", "Summer by the sea");
    // a book: two beside each other, each with its title
    let t = |l: &str| Tile { picture: px(200, 300), label: vec![l.into()], ..Default::default() };
    let s = Sheet { title: hebrew.into(), paper: [595.0, 595.0], margin: 28.0, tiles: vec![t(latin), t(hebrew), t(arabic), t(latin), t(hebrew)], book: true, ..Default::default() };
    let pdf = Pdf::read(&sheet::write(&s).unwrap());
    let (pages, faults) = lines(&pdf);
    assert!(faults.is_empty(), "{faults:#?}");
    // (the title of the cover stands in the middle)
    assert!(near(pages[0][0].x + pages[0][0].right, 595.0), "{:?}", pages[0][0]);
    let pics = pictures(&pdf);
    // the lines below a picture: their words, where they begin and end
    let below = |runs: &[Run], r: &[f64; 4]| -> Vec<(String, f64, f64)> {
        let mut out: Vec<(f64, String, f64, f64)> = vec![];
        for x in runs.iter().filter(|x| x.y < r[1] && x.y > r[1] - 40.0 && x.x >= r[0] - 0.6 && x.x <= r[0] + r[2] + 0.6) {
            let t: String = x.units.iter().map(|u| u.0.as_str()).collect();
            match out.iter_mut().find(|o| (o.0 - x.y).abs() < 0.01) {
                Some(o) => {
                    o.1 += &t;
                    (o.2, o.3) = (o.2.min(x.x), o.3.max(x.x + x.width))
                }
                None => out.push((x.y, t, x.x, x.x + x.width)),
            }
        }
        out.into_iter().map(|o| (o.1, o.2, o.3)).collect()
    };
    let (all, _) = runs(&pdf);
    let mut seen = 0;
    for (n, p) in all.iter().enumerate().skip(1) {
        for r in &pics[n] {
            for (text, left, right) in below(p, r).into_iter().filter(|l| l.0.chars().count() > 3) {
                if text == latin {
                    assert!(near(left, r[0]), "{text} at the left of {r:?}: {left}");
                } else {
                    assert!(near(right, r[0] + r[2]) && left > r[0] + 1.0, "{text} at the right of {r:?}: {left} to {right}");
                }
                seen += 1
            }
        }
    }
    assert_eq!(seen, 4);
    // a contact sheet: its title, and the names below the pictures
    let tiles = [hebrew, latin, arabic].iter().map(|l| Tile { picture: px(320, 180), label: vec![l.to_string(), "00:00:01:00".into()], ..Default::default() }).collect();
    let s = Sheet { title: arabic.into(), about: vec![hebrew.into(), latin.into()], cols: 3, tiles, ..Default::default() };
    let pdf = Pdf::read(&sheet::write(&s).unwrap());
    let (pages, _) = lines(&pdf);
    let (pics, page, all) = (&pictures(&pdf)[0], &pages[0], &runs(&pdf).0[0]);
    let right = page.iter().find(|l| l.text.contains('1') && l.text.contains('/')).unwrap().right;
    for l in &page[..3] {
        if l.text == latin { assert!(near(l.x, 36.0), "{l:?}") } else { assert!(near(l.right, right), "{} ends at {} not {right}", l.text, l.right) }
    }
    for r in pics {
        let lines = below(all, r);
        assert_eq!(lines.len(), 2, "{r:?}");
        let (name, time) = (&lines[0], &lines[1]);
        assert!(near(time.1, r[0]), "{time:?}");
        if name.0 == latin { assert!(near(name.1, r[0])) } else { assert!(near(name.2, r[0] + r[2]), "{} ends at {} not {}", name.0, name.2, r[0] + r[2]) }
    }
    // a list: its title at the right margin, a cell at the right of its column
    let t = Table { title: hebrew.into(), columns: vec![col("name", "Name", "名称", 20), col("note", "Note", "备注", 20)], rows: vec![vec![hebrew.into(), "a".into()], vec![latin.into(), "b".into()]], ..Default::default() };
    let (pages, _) = lines(&Pdf::read(&t.write(Kind::Pdf, false, Default::default()).unwrap()));
    let p = &pages[0];
    let note = p.iter().find(|l| l.text.starts_with("Name")).unwrap().runs.iter().find(|r| r.units[0].0 == "N" && r.x > 100.0).unwrap().x;
    assert!(near(p[0].right, 595.28 - 36.0), "{:?}", p[0]);
    let cell = |s: &str| p.iter().flat_map(|l| &l.runs).find(|r| r.size < 10.0 && r.units.iter().map(|u| u.0.as_str()).collect::<String>().contains(s)).unwrap().clone();
    let (h, l) = (cell("םולש"), cell("Summer"));
    assert!(near(h.x + h.width, note - 6.0) && near(l.x, 39.0), "{h:?} {l:?} {note}");
}
/// Marks typed after their letters: composed into the letter that has them (one glyph, read back as one letter); where there is none, the mark
/// stands over the middle of its letter, above a capital, below a descender, and of Hebrew within its letter as the font places it.
#[test]
fn marks_typed_after_their_letters() {
    let s = Sheet { title: "Cafe\u{301} Mu\u{308}nchen \u{212B}ngstro\u{308}m".into(), tiles: vec![Tile { picture: px(300, 200), label: vec!["X\u{304}ox\u{304}q\u{323}".into()], ..Default::default() }], book: true, ..Default::default() };
    let b = sheet::write(&s).unwrap();
    keep("marks.pdf", &b);
    let (pages, faults) = runs(&Pdf::read(&b));
    assert!(faults.is_empty(), "{faults:#?}");
    let said: Vec<String> = lines(&Pdf::read(&b)).0[0].iter().map(|l| l.text.clone()).collect();
    assert!(said.contains(&"Café München Ångström".to_string()), "{said:?}");
    let cover = pages[0].iter().find(|r| r.units.iter().any(|u| u.0 == "é")).unwrap();
    assert!(["é", "ü", "Å", "ö"].iter().all(|c| cover.units.iter().any(|u| u.0 == *c)), "one letter each: {:?}", cover.units);
    // the marks that no letter has: each a run of its own after the run of its letter
    let caption: Vec<&Run> = pages[0].iter().filter(|r| r.y < cover.y - 1.0 || r.y > cover.y + 1.0).filter(|r| r.size < 10.0).collect();
    let mut marks = 0;
    for (k, r) in caption.iter().enumerate() {
        let Some((mark, _)) = r.units.first().filter(|u| r.units.len() == 1 && "\u{304}\u{323}".contains(u.0.as_str())) else { continue };
        let before = caption[..k].iter().rev().find(|x| x.units.len() > 1 || !"\u{304}\u{323}".contains(x.units[0].0.as_str())).unwrap();
        let i = before.units.len() - 1;
        let x0 = before.x + before.advances[..i].iter().sum::<f64>();
        let scale = |b: [f64; 4], k: f64, x: f64, y: f64| [x + b[0] * k, y + b[1] * k, x + b[2] * k, y + b[3] * k];
        let letter = scale(glyph_box(&before.outlines[i]), before.size / before.upem, x0, before.y);
        let m = scale(glyph_box(&r.outlines[0]), r.size / r.upem, r.x, r.y);
        assert!(((m[0] + m[2]) / 2.0 - (letter[0] + letter[2]) / 2.0).abs() < 0.3, "{mark:?} over the middle of {:?}: {m:?} {letter:?}", before.units[i]);
        if mark == "\u{304}" { assert!(m[1] >= letter[3] - 0.05, "{mark:?} above {:?}: {m:?} {letter:?}", before.units[i]) } else { assert!(m[3] <= letter[1] + 0.05, "{mark:?} below {:?}", before.units[i]) }
        marks += 1
    }
    assert_eq!(marks, 3, "{caption:#?}");
    // Hebrew points stand within their letters (Arial Hebrew says where)
    let s = Sheet { title: "\u{5E9}\u{5B8}\u{5C1}\u{5DC}\u{5D5}\u{5B9}\u{5DD}".into(), tiles: vec![Tile { picture: px(300, 200), ..Default::default() }], book: true, ..Default::default() };
    let (pages, faults) = runs(&Pdf::read(&sheet::write(&s).unwrap()));
    assert!(faults.is_empty(), "{faults:#?}");
    let all = &pages[0];
    let mut points = 0;
    for (k, r) in all.iter().enumerate().filter(|(_, r)| r.units.len() == 1 && ('\u{5B0}'..='\u{5C7}').contains(&r.units[0].0.chars().next().unwrap())) {
        let before = all[..k].iter().rev().find(|x| !('\u{5B0}'..='\u{5C7}').contains(&x.units.last().unwrap().0.chars().next().unwrap())).unwrap();
        let i = before.units.len() - 1;
        let x0 = before.x + before.advances[..i].iter().sum::<f64>();
        let m = glyph_box(&r.outlines[0]).map(|v| v * r.size / r.upem);
        let middle = r.x + (m[0] + m[2]) / 2.0;
        assert!(middle > x0 && middle < x0 + before.advances[i], "{:?} within {:?}: {middle} not in {x0}..{}", r.units[0], before.units[i], x0 + before.advances[i]);
        points += 1
    }
    assert_eq!(points, 3);
}
