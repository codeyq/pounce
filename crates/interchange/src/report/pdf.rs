//! A list as PDF pages (A4, upright or across): every row is there, long cells wrap, the heading is on every page, stills stand beside their
//! rows. Western text in Helvetica, everything else in the Song typeface that PDF readers bring along; no font is embedded.
use super::{Column, Table};
use pn_base::*;

pub(super) const SIZE: f64 = 8.0;
const LEAD: f64 = 10.5;
const MARGIN: f64 = 36.0;
const PAD: f64 = 3.0;
const PICTURE: f64 = 92.0;

/// Widths of Helvetica in thousandths, from space to tilde.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667,
    778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];
fn width(c: char) -> f64 {
    match c {
        ' '..='~' => HELVETICA[c as usize - 32] as f64 / 1000.0,
        _ => 1.0,
    }
}
pub(super) fn measure(s: &str) -> f64 {
    s.chars().map(width).sum::<f64>() * SIZE
}
/// Lines that fit into a width: at spaces where there are some, inside long words otherwise.
fn wrap(s: &str, w: f64) -> Vec<String> {
    let mut out = vec![];
    for para in s.split('\n') {
        let (mut line, mut len, mut space) = (String::new(), 0.0, None);
        for c in para.chars().filter(|c| !c.is_control() || *c == '\t') {
            let c = if c == '\t' { ' ' } else { c };
            let cw = width(c) * SIZE;
            if len + cw > w && !line.is_empty() {
                let rest = match space {
                    Some(i) if c != ' ' => line.split_off(i),
                    _ => String::new(),
                };
                out.push(line.trim_end().to_string());
                line = rest.trim_start().to_string();
                len = measure(&line);
                space = None;
                if c == ' ' {
                    continue;
                }
            }
            line.push(c);
            len += cw;
            // a break after a space, after a path separator, after anything that is not Latin
            if c == ' ' || c == '/' || c == '-' || !c.is_ascii() {
                space = Some(line.len());
            }
        }
        out.push(line.trim_end().to_string());
    }
    out
}
/// Text operators for one line at (x, y): runs of two fonts.
fn show(o: &mut String, x: f64, y: f64, s: &str, bold: bool) {
    show_as(o, x, y, s, bold, SIZE)
}
pub(super) fn show_as(o: &mut String, x: f64, y: f64, s: &str, bold: bool, size: f64) {
    let mut x = x;
    let mut rest = s;
    while let Some(first) = rest.chars().next() {
        let latin = |c: char| (' '..='~').contains(&c);
        let end = rest.find(|c: char| latin(c) != latin(first)).unwrap_or(rest.len());
        let run = &rest[..end];
        if latin(first) {
            let esc = run.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
            *o += &format!("BT /{} {size} Tf {x:.2} {y:.2} Td ({esc}) Tj ET\n", if bold { "F2" } else { "F1" });
        } else {
            let hex: String = run.encode_utf16().map(|u| format!("{u:04X}")).collect();
            *o += &format!("BT /F3 {size} Tf {x:.2} {y:.2} Td <{hex}> Tj ET\n");
        }
        x += measure(run) * size / SIZE;
        rest = &rest[end..];
    }
}
struct Page {
    text: String,
    pictures: Vec<usize>,
}
pub(super) fn write(t: &Table, zh: bool) -> Result<Vec<u8>> {
    let pictures = t.pictures.iter().any(Option::is_some);
    let weight: u32 = t.columns.iter().map(|c| c.width.max(1)).sum::<u32>() + if pictures { 24 } else { 0 };
    // wide lists lie across
    let (pw, ph) = if weight > 110 { (841.89, 595.28) } else { (595.28, 841.89) };
    let room = pw - 2.0 * MARGIN - if pictures { PICTURE + PAD * 2.0 } else { 0.0 };
    let total: u32 = t.columns.iter().map(|c| c.width.max(1)).sum::<u32>().max(1);
    let widths: Vec<f64> = t.columns.iter().map(|c| room * c.width.max(1) as f64 / total as f64).collect();
    let left = MARGIN + if pictures { PICTURE + PAD * 2.0 } else { 0.0 };
    let mut pages: Vec<Page> = vec![];
    let mut y = 0.0;
    let begin = |pages: &mut Vec<Page>| -> f64 {
        let mut o = String::new();
        let mut y = ph - MARGIN - SIZE;
        if pages.is_empty() {
            o += "BT /F2 14 Tf ";
            let latin = t.title.chars().all(|c| (' '..='~').contains(&c));
            o += &if latin {
                format!("{MARGIN:.2} {:.2} Td ({}) Tj ET\n", y - 4.0, t.title.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)"))
            } else {
                format!("ET BT /F3 14 Tf {MARGIN:.2} {:.2} Td <{}> Tj ET\n", y - 4.0, t.title.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>())
            };
            y -= 22.0;
            for a in &t.about {
                for l in wrap(a, pw - 2.0 * MARGIN) {
                    show(&mut o, MARGIN, y, &l, false);
                    y -= LEAD;
                }
            }
            y -= 4.0;
        }
        let mut x = left;
        for (c, w) in t.columns.iter().zip(&widths) {
            let h = heading(c, zh);
            let h = fit(h, w - PAD * 2.0);
            let at = if c.right { x + w - PAD - measure(&h) } else { x + PAD };
            show(&mut o, at, y, &h, true);
            x += w;
        }
        y -= 4.0;
        o += &format!("0.5 w {MARGIN:.2} {y:.2} m {:.2} {y:.2} l S\n", pw - MARGIN);
        pages.push(Page { text: o, pictures: vec![] });
        y
    };
    y = if pages.is_empty() { begin(&mut pages) } else { y };
    let bottom = MARGIN + LEAD;
    for (i, r) in t.rows.iter().enumerate() {
        let cells: Vec<Vec<String>> = r.iter().zip(&widths).map(|(c, w)| wrap(c, w - PAD * 2.0)).collect();
        let lines = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let pic = t.pictures.get(i).and_then(Option::as_ref);
        let pic_h = pic.map_or(0.0, |p| PICTURE * p.height as f64 / p.width.max(1) as f64);
        let mut from = 0;
        // a row that is longer than a page goes on on the next one
        while from < lines {
            let need = (LEAD * (lines - from) as f64).max(if from == 0 { pic_h } else { 0.0 }) + PAD * 2.0;
            let whole = ph - 2.0 * MARGIN - 60.0;
            if y - need.min(whole) < bottom {
                y = begin(&mut pages);
            }
            let fits = (((y - bottom) / LEAD).floor() as usize).max(1).min(lines - from);
            let page = pages.last_mut().context("no page")?;
            let top = y;
            if let (Some(p), 0) = (pic, from) {
                page.pictures.push(i);
                page.text += &format!("q {PICTURE:.2} 0 0 {pic_h:.2} {MARGIN:.2} {:.2} cm /I{i} Do Q\n", top - PAD - pic_h);
                let _ = p;
            }
            let mut x = left;
            for ((c, w), cell) in t.columns.iter().zip(&widths).zip(&cells) {
                for (k, l) in cell.iter().skip(from).take(fits).enumerate() {
                    let at = if c.right { x + w - PAD - measure(l) } else { x + PAD };
                    show(&mut page.text, at, top - PAD - SIZE - LEAD * k as f64, l, false);
                }
                x += w;
            }
            y = top - (LEAD * fits as f64).max(if from == 0 { pic_h } else { 0.0 }) - PAD * 2.0;
            from += fits;
            page.text += &format!("0.25 w 0.8 G {MARGIN:.2} {y:.2} m {:.2} {y:.2} l S 0 G\n", pw - MARGIN);
        }
    }
    let n = pages.len();
    for (i, p) in pages.iter_mut().enumerate() {
        let s = format!("{} / {n}", i + 1);
        show(&mut p.text, pw - MARGIN - measure(&s), MARGIN - 12.0, &s, false);
    }
    Ok(file(t, &pages, (pw, ph)))
}
fn heading(c: &Column, zh: bool) -> &str {
    if zh { c.zh } else { c.en }
}
pub(super) fn fit(s: &str, w: f64) -> String {
    let mut o = s.to_string();
    while measure(&o) > w && !o.is_empty() {
        o.pop();
    }
    o
}
/// Helvetica, the same in bold, and the Song typeface.
pub(super) fn fonts(add: &mut dyn FnMut(Vec<u8>) -> usize) -> [usize; 3] {
    let f1 = add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
    let f2 = add(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
    let d = add(b"<< /Type /FontDescriptor /FontName /STSong-Light /Flags 6 /FontBBox [-25 -254 1000 880] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 880 /StemV 93 >>".to_vec());
    let c = add(format!("<< /Type /Font /Subtype /CIDFontType0 /BaseFont /STSong-Light /CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 4 >> /FontDescriptor {d} 0 R /DW 1000 >>").into_bytes());
    let f3 = add(format!("<< /Type /Font /Subtype /Type0 /BaseFont /STSong-Light-UniGB-UTF16-H /Encoding /UniGB-UTF16-H /DescendantFonts [{c} 0 R] >>").into_bytes());
    [f1, f2, f3]
}
fn file(t: &Table, pages: &[Page], (pw, ph): (f64, f64)) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = vec![];
    let mut add = |b: Vec<u8>| -> usize {
        objects.push(b);
        objects.len()
    };
    // 1 catalogue, 2 pages: filled in at the end
    add(vec![]);
    add(vec![]);
    let [f1, f2, f3] = fonts(&mut add);
    let mut kids = vec![];
    for p in pages {
        let images: String = p
            .pictures
            .iter()
            .filter_map(|i| {
                let x = t.pictures.get(*i)?.as_ref()?;
                let mut b = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", x.width, x.height, x.jpeg.len()).into_bytes();
                b.extend(x.jpeg.iter());
                b.extend(b"\nendstream");
                Some(format!("/I{i} {} 0 R ", add(b)))
            })
            .collect();
        let mut b = format!("<< /Length {} >>\nstream\n", p.text.len()).into_bytes();
        b.extend(p.text.as_bytes());
        b.extend(b"endstream");
        let s = add(b);
        kids.push(add(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Contents {s} 0 R /Resources << /Font << /F1 {f1} 0 R /F2 {f2} 0 R /F3 {f3} 0 R >> /XObject << {images}>> >> >>").into_bytes()));
    }
    written(objects, &kids)
}
/// The file: the first object is the catalogue, the second the list of pages.
pub(super) fn written(mut objects: Vec<Vec<u8>>, kids: &[usize]) -> Vec<u8> {
    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objects[1] = format!("<< /Type /Pages /Count {} /Kids [{}] >>", kids.len(), kids.iter().map(|k| format!("{k} 0 R")).collect::<Vec<_>>().join(" ")).into_bytes();
    // no date, no author: the same list gives the same bytes
    let mut out = b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut at = vec![];
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    at.iter().for_each(|a| out.extend(format!("{a:010} 00000 n \n").into_bytes()));
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1).into_bytes());
    out
}
/// The text of a PDF that `write` made, page by page: what a reader would find.
pub fn text_of(b: &[u8]) -> Vec<String> {
    let s: String = b.iter().map(|c| *c as char).collect();
    let mut pages = vec![];
    for part in s.split("stream\n").skip(1) {
        let body = part.split("endstream").next().unwrap_or("");
        if !body.contains(" Tj ET") {
            continue;
        }
        let mut o = String::new();
        for l in body.lines().filter(|l| l.ends_with("Tj ET")) {
            if let Some(h) = l.find("Td <").and_then(|i| l[i + 4..].split('>').next()) {
                let u: Vec<u16> = h.as_bytes().chunks(4).filter_map(|c| u16::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
                o += &String::from_utf16_lossy(&u);
            } else if let (Some(a), Some(z)) = (l.find("Td ("), l.rfind(") Tj")) {
                o += &l[a + 4..z].replace("\\(", "(").replace("\\)", ")").replace("\\\\", "\\");
            }
            o.push('\n');
        }
        pages.push(o);
    }
    pages
}
#[cfg(test)]
mod tests {
    use super::super::{col, num};
    use super::*;
    fn table(n: usize) -> Table {
        Table {
            title: "长 list".into(),
            about: vec!["about".into()],
            columns: vec![num("n", "#", "编号", 4), col("name", "Name", "名称", 20), col("note", "Note", "备注", 30)],
            rows: (0..n).map(|i| vec![format!("row{i}"), format!("name (x) \\ {i} 片段"), "a long note that goes over several lines because it is long ".repeat(i % 4)]).collect(),
            pictures: vec![],
            ale: None,
        }
    }
    #[test]
    fn every_row_is_on_a_page() {
        let t = table(300);
        let b = write(&t, true).unwrap();
        let p = text_of(&b);
        assert!(p.len() > 5, "{}", p.len());
        let all: String = p.concat();
        for i in 0..300 {
            assert!(all.contains(&format!("row{i}\n")), "row {i}");
        }
        // the heading is on every page, the number of the page too
        assert!(p.iter().enumerate().all(|(i, t)| t.contains("编号") && t.contains(&format!("{} / {}", i + 1, p.len()))));
        assert_eq!(b, write(&t, true).unwrap(), "the same bytes");
        assert!(b.starts_with(b"%PDF-1.5") && b.ends_with(b"%%EOF\n"));
    }
    #[test]
    fn rows_longer_than_a_page() {
        let mut t = table(2);
        t.rows[0][2] = (0..3000).map(|i| format!("word{i} ")).collect();
        let all: String = text_of(&write(&t, false).unwrap()).concat();
        for i in [0, 1500, 2999] {
            assert!(all.contains(&format!("word{i}")), "{i}");
        }
        assert!(all.contains("row1"));
        assert!(write(&table(0), false).is_ok());
        // a cell without a place to break
        let w = wrap(&"x".repeat(500), 50.0);
        assert_eq!(w.concat().len(), 500);
        assert!(w.iter().all(|l| measure(l) <= 50.0));
    }
    #[test]
    fn pictures_stand_beside_their_rows() {
        let mut t = table(12);
        let p = super::super::Picture { jpeg: std::sync::Arc::new(vec![0xFF, 0xD8, 0xFF, 0xD9]), width: 160, height: 90 };
        t.pictures = (0..12).map(|i| (i % 2 == 0).then(|| p.clone())).collect();
        let s: String = write(&t, false).unwrap().iter().map(|c| *c as char).collect();
        assert_eq!(s.matches("/DCTDecode").count(), 6);
        assert_eq!(s.matches(" Do Q").count(), 6);
    }
}
