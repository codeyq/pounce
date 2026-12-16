//! Contact sheets as PDF pages: pictures in rows with their labels, and what stands below each. The code values of the pictures are in the file as
//! they are, with the profile of their colour space.
use super::fonts::{Fonts, Line};
use super::pdf::{SIZE, written};
use pn_base::*;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub title: String,
    /// Lines below the title.
    pub about: Vec<String>,
    pub cols: usize,
    /// Rows on a page; 0 = as many as have room. With a number of them every picture is as large as its place on the page.
    pub rows: usize,
    /// The page in points, and what is left white around it; 0 = A4 as the pictures stand, and half an inch. Without a title there is nothing else on the page.
    pub paper: [f64; 2],
    pub margin: f64,
    pub tiles: Vec<Tile>,
    /// Pages of a book: the first picture with the title on the cover, then each that is `alone` on a page, the others two to a page, the numbers of the pages
    /// below them.
    pub book: bool,
    /// The language of the people it is for ("ja", "ko", "zh-CN" ...: that of the window): the forms of Han characters in words that do not say
    /// their language by kana or Hangul.
    pub language: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tile {
    pub picture: Pixels,
    /// Lines below the picture, the first one strong.
    pub label: Vec<String>,
    /// Below the label.
    pub below: Option<Pixels>,
    /// Of a book: on a page by itself.
    pub alone: bool,
}
/// Eight bits of R, G and B, or of each of so many `inks` (one or four), row by row, as a zlib stream.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub zlib: Arc<Vec<u8>>,
    /// 0 = R, G and B.
    pub inks: u8,
    /// ICC profile of the values; none: device RGB.
    pub profile: Option<Arc<Vec<u8>>>,
}
const MARGIN: f64 = 36.0;
const GAP: f64 = 10.0;
const LEAD: f64 = 10.5;
const LONG: f64 = 841.89;
const SHORT: f64 = 595.28;
/// Where one tile lies on its page, from the lower left: the box of the picture, of its label and of what is below.
struct Place {
    page: usize,
    picture: [f64; 4],
    /// Where the first line of its label stands: the left end of its room, the line, how wide the room is (a line that is written from the right
    /// stands at its right end).
    label: [f64; 3],
    below: [f64; 4],
    /// The lines of its label, as they are written.
    lines: Vec<Line>,
}
struct Layout {
    page: [f64; 2],
    places: Vec<Place>,
    pages: usize,
    margin: f64,
    /// The lines of the title, where each stands, and how large, where it is not at the top of the first page.
    title: Option<(Vec<([f64; 2], Line)>, f64)>,
}
/// Lines of a label that fit into a width: the first strong where it is so.
fn fitted(f: &mut Fonts, label: &[String], strong: bool, w: f64) -> Vec<Line> {
    label.iter().enumerate().map(|(k, l)| f.fit(l, k == 0 && strong, SIZE, w)).collect()
}
fn layout(s: &Sheet, f: &mut Fonts) -> Layout {
    if s.book {
        return book(s, f);
    }
    if s.rows > 0 {
        return placed(s, f);
    }
    let cols = s.cols.max(1);
    let shape = |p: &Pixels| p.height as f64 / p.width.max(1) as f64;
    // the tallest one decides: every tile has the same room
    let tall = s.tiles.iter().map(|t| shape(&t.picture)).fold(0.0, f64::max);
    let under = s.tiles.iter().filter_map(|t| t.below.as_ref()).map(shape).fold(0.0, f64::max);
    let lines = s.tiles.iter().map(|t| t.label.len()).max().unwrap_or(0) as f64 * LEAD;
    let page = if tall * s.tiles.len().div_ceil(cols) as f64 > cols as f64 * 1.2 || tall > 1.0 { [SHORT, LONG] } else { [LONG, SHORT] };
    let first = MARGIN + 26.0 + LEAD * s.about.len() as f64;
    let room = page[0] - 2.0 * MARGIN - GAP * (cols - 1) as f64;
    let block = |w: f64| w * (tall + under) + lines + 3.0 * 4.0;
    // one tile is not taller than a page
    let mut w = room / cols as f64;
    let high = page[1] - first - MARGIN;
    if block(w) > high {
        w = ((high - lines - 12.0) / (tall + under).max(1e-6)).max(1.0)
    }
    let left = MARGIN + (page[0] - 2.0 * MARGIN - w * cols as f64 - GAP * (cols - 1) as f64) / 2.0;
    let (mut n, mut y, mut places) = (0, page[1] - first, vec![]);
    for (r, row) in s.tiles.chunks(cols).enumerate() {
        if r > 0 && y - block(w) < MARGIN {
            n += 1;
            y = page[1] - MARGIN
        }
        for (c, t) in row.iter().enumerate() {
            let x = left + c as f64 * (w + GAP);
            let cell = w * tall;
            // as wide as its room; one that is less tall than its neighbours stands in the middle
            let k = w / t.picture.width.max(1) as f64;
            let (pw, ph) = (t.picture.width as f64 * k, t.picture.height as f64 * k);
            let top = y - cell;
            let text = top - 4.0 - SIZE;
            let b = t.below.as_ref().map_or(0.0, |b| w * shape(b));
            places.push(Place {
                page: n,
                picture: [x + (w - pw) / 2.0, top + (cell - ph) / 2.0, pw, ph],
                label: [x, text, w],
                below: [x, top - 8.0 - lines - b, w, b],
                lines: fitted(f, &t.label, true, w),
            })
        }
        y -= block(w) + GAP
    }
    Layout { page, places, pages: n + 1, margin: MARGIN, title: None }
}
/// How large the title of a book is, and on how many lines it is made smaller to stand.
const COVER: f64 = 18.0;
const COVER_LINES: usize = 3;
/// Lines of the title of a photo in a book, at the most: a longer one ends with an ellipsis.
const CAPTION: usize = 6;
/// A photo in the middle of a box, as large as it fits with `n` lines of its title below it; its title in lines as wide as it is.
fn one(f: &mut Fonts, t: &Tile, b: [f64; 4], page: usize, n: usize) -> Place {
    let words = if n == 0 { 0.0 } else { n as f64 * LEAD + 4.0 };
    let room = (b[3] - words).max(1.0);
    let k = (b[2] / t.picture.width.max(1) as f64).min(room / t.picture.height.max(1) as f64);
    let (pw, ph) = (t.picture.width as f64 * k, t.picture.height as f64 * k);
    let low = b[1] + (b[3] - ph - words) / 2.0 + words;
    let mut lines: Vec<Line> = t.label.iter().flat_map(|l| f.wrap(l, false, SIZE, pw)).filter(|l| !l.is_empty()).collect();
    if lines.len() > CAPTION {
        let rest = lines[CAPTION - 1].of(lines[CAPTION - 1..].join(" "));
        lines.truncate(CAPTION - 1);
        lines.push(f.fit(&rest, false, SIZE, pw))
    }
    Place { page, picture: [b[0] + (b[2] - pw) / 2.0, low, pw, ph], label: [b[0] + (b[2] - pw) / 2.0, low - 4.0 - SIZE, pw], below: [b[0], low, b[2], 0.0], lines }
}
/// Photos side by side (or one alone) in their boxes, with as much room below each for its title as the longest needs: they stand on one line.
fn level(f: &mut Fonts, all: &[(&Tile, [f64; 4])], page: usize) -> Vec<Place> {
    let mut n = all.iter().any(|(t, _)| t.label.iter().any(|l| !l.trim().is_empty())) as usize;
    loop {
        let p: Vec<Place> = all.iter().map(|(t, b)| one(f, t, *b, page, n)).collect();
        let need = p.iter().map(|p| p.lines.len()).max().unwrap_or(0);
        if need <= n || n >= CAPTION {
            return p;
        }
        n = need
    }
}
/// A cover, then pages of one or two: two that lie are one above the other, else beside each other, as high as each other.
fn book(s: &Sheet, f: &mut Fonts) -> Layout {
    let page = if s.paper[0] > 0.0 { s.paper } else { [SHORT, SHORT] };
    let m = s.margin.max(0.0);
    let shape = |t: &Tile| t.picture.width.max(1) as f64 / t.picture.height.max(1) as f64;
    // (room for the number of the page below)
    let (x0, y0, w, h) = (m, m + 14.0, page[0] - 2.0 * m, page[1] - 2.0 * m - 14.0);
    let mut places = vec![];
    let mut title = None;
    let (mut i, mut n) = (0, 0);
    while i < s.tiles.len() {
        let t = &s.tiles[i];
        if i == 0 {
            // the cover: the photo, and the title below it, on lines within the margins, smaller where it would need more than three
            let mut size = COVER;
            let mut lines = if s.title.is_empty() { vec![] } else { f.wrap(&s.title, true, size, w) };
            while lines.len() > COVER_LINES && size > SIZE {
                size -= 1.0;
                lines = f.wrap(&s.title, true, size, w)
            }
            let head = if lines.is_empty() { 0.0 } else { size * (1.2 * lines.len() as f64 + 1.3) };
            let p = level(f, &[(t, [x0, y0 + head, w, h - head])], 0).remove(0);
            let first = p.label[1] - LEAD * p.lines.len() as f64 - size * 1.2;
            let at: Vec<([f64; 2], Line)> = lines.into_iter().enumerate().map(|(k, l)| ([(page[0] - f.measure(&l, true, size)) / 2.0, first - size * 1.2 * k as f64], l)).collect();
            title = (!at.is_empty()).then_some((at, size));
            places.push(p);
            (i, n) = (1, 1);
            continue;
        }
        let next = s.tiles.get(i + 1).filter(|u| !t.alone && !u.alone);
        match next {
            None => {
                places.extend(level(f, &[(t, [x0, y0, w, h])], n));
                i += 1
            }
            Some(u) => {
                if shape(t) > 1.0 && shape(u) > 1.0 {
                    let half = (h - GAP) / 2.0;
                    places.extend(level(f, &[(t, [x0, y0 + half + GAP, w, half])], n));
                    places.extend(level(f, &[(u, [x0, y0, w, half])], n));
                } else {
                    // as high as each other: their widths share the page as their shapes do
                    let k = (w - GAP) / (shape(t) + shape(u));
                    let (a, b) = (shape(t) * k, shape(u) * k);
                    places.extend(level(f, &[(t, [x0, y0, a, h]), (u, [x0 + a + GAP, y0, b, h])], n));
                }
                i += 2
            }
        }
        n += 1
    }
    Layout { page, places, pages: n.max(1), margin: m, title }
}
/// How many pages it has.
pub fn pages(s: &Sheet) -> usize {
    layout(s, &mut Fonts::of_language(&s.language)).pages
}
/// So many on a page: each in the middle of its place, as large as it fits.
fn placed(s: &Sheet, f: &mut Fonts) -> Layout {
    let page = if s.paper[0] > 0.0 { s.paper } else { [SHORT, LONG] };
    let (cols, rows, m) = (s.cols.max(1), s.rows, s.margin.max(0.0));
    let head = if s.title.is_empty() { 0.0 } else { 26.0 + LEAD * s.about.len() as f64 };
    let lines = s.tiles.iter().map(|t| t.label.len()).max().unwrap_or(0) as f64 * LEAD + if s.tiles.iter().any(|t| !t.label.is_empty()) { 4.0 } else { 0.0 };
    let gap = if cols * rows > 1 { GAP } else { 0.0 };
    let (w, h) = ((page[0] - 2.0 * m - gap * (cols - 1) as f64) / cols as f64, (page[1] - 2.0 * m - head - gap * (rows - 1) as f64) / rows as f64);
    let places = s.tiles.iter().enumerate().map(|(i, t)| {
        let at = i % (cols * rows);
        let (x, top) = (m + (at % cols) as f64 * (w + gap), page[1] - m - head - (at / cols) as f64 * (h + gap));
        let room = (h - lines).max(1.0);
        let k = (w / t.picture.width.max(1) as f64).min(room / t.picture.height.max(1) as f64);
        let (pw, ph) = (t.picture.width as f64 * k, t.picture.height as f64 * k);
        let low = top - room + (room - ph) / 2.0;
        Place { page: i / (cols * rows), picture: [x + (w - pw) / 2.0, low, pw, ph], label: [x + (w - pw) / 2.0, low - 4.0 - SIZE, pw], below: [x, low, w, 0.0], lines: fitted(f, &t.label, true, w) }
    });
    let places: Vec<Place> = places.collect();
    Layout { page, pages: s.tiles.len().div_ceil(cols * rows), places, margin: m, title: None }
}
/// Where the pictures of the first page lie, in points from its lower left corner.
pub fn places(s: &Sheet) -> Vec<[f64; 4]> {
    layout(s, &mut Fonts::of_language(&s.language)).places.into_iter().filter(|p| p.page == 0).map(|p| p.picture).collect()
}
fn device(inks: u8) -> (u8, &'static str) {
    match inks {
        1 => (1, "/DeviceGray"),
        4 => (4, "/DeviceCMYK"),
        _ => (3, "/DeviceRGB"),
    }
}
pub fn write(s: &Sheet) -> Result<Vec<u8>> {
    ensure!(!s.tiles.is_empty(), "a sheet without pictures");
    let f = &mut Fonts::of_language(&s.language);
    let l = layout(s, f);
    let mut objects: Vec<Vec<u8>> = vec![];
    let mut add = |b: Vec<u8>| -> usize {
        objects.push(b);
        objects.len()
    };
    // 1 catalogue, 2 pages: filled in at the end
    add(vec![]);
    add(vec![]);
    let mut profiles: Vec<(Arc<Vec<u8>>, usize)> = vec![];
    let mut object = |p: &Pixels, add: &mut dyn FnMut(Vec<u8>) -> usize| -> usize {
        let space = match &p.profile {
            None => device(p.inks).1.to_string(),
            Some(icc) => {
                let known = profiles.iter().find(|x| x.0 == *icc).map(|x| x.1);
                let id = known.unwrap_or_else(|| {
                    let (n, as_) = device(p.inks);
                    let mut b = format!("<< /N {n} /Alternate {as_} /Length {} >>\nstream\n", icc.len()).into_bytes();
                    b.extend(icc.iter());
                    b.extend(b"\nendstream");
                    let id = add(b);
                    profiles.push((icc.clone(), id));
                    id
                });
                format!("[/ICCBased {id} 0 R]")
            }
        };
        let mut b = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {space} /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", p.width, p.height, p.zlib.len()).into_bytes();
        b.extend(p.zlib.iter());
        b.extend(b"\nendstream");
        add(b)
    };
    let mut pages = vec![];
    for n in 0..l.pages {
        let (mut o, mut images) = (String::new(), String::new());
        let bare = s.title.is_empty() && s.rows > 0;
        if let Some((lines, size)) = l.title.as_ref().filter(|_| n == 0) {
            for (at, line) in lines {
                f.show(&mut o, at[0], at[1], line, true, *size)
            }
        } else if n == 0 && !bare && !s.book {
            let (y, w) = (l.page[1] - l.margin - SIZE, l.page[0] - 2.0 * l.margin);
            let title = f.fit(&s.title, true, 14.0, w);
            f.show_in(&mut o, l.margin, y - 4.0, w, &title, true, 14.0);
            for (i, a) in s.about.iter().enumerate() {
                let a = f.fit(a, false, SIZE, w);
                f.show_in(&mut o, l.margin, y - 22.0 - LEAD * i as f64, w, &a, false, SIZE)
            }
        }
        for (i, (t, p)) in s.tiles.iter().zip(&l.places).enumerate().filter(|x| x.1.1.page == n) {
            for (name, px, r) in [("P", Some(&t.picture), p.picture), ("B", t.below.as_ref(), p.below)] {
                let Some(px) = px else { continue };
                images += &format!("/{name}{i} {} 0 R ", object(px, &mut add));
                o += &format!("q {:.4} 0 0 {:.4} {:.4} {:.4} cm /{name}{i} Do Q\n", r[2], r[3], r[0], r[1])
            }
            for (k, line) in p.lines.iter().enumerate() {
                // (of a book the title of a photo is said, not shown off)
                f.show_in(&mut o, p.label[0], p.label[1] - LEAD * k as f64, p.label[2], line, k == 0 && !s.book, SIZE)
            }
        }
        let foot = format!("{} / {}", n + 1, l.pages);
        if s.book && n > 0 {
            // (the cover has none; the pages count from the first after it)
            let number = n.to_string();
            let w = f.measure(&number, false, SIZE);
            f.show(&mut o, (l.page[0] - w) / 2.0, l.margin, &number, false, SIZE)
        } else if !bare && !s.book {
            let w = f.measure(&foot, false, SIZE);
            f.show(&mut o, l.page[0] - l.margin - w, l.margin - 12.0, &foot, false, SIZE)
        }
        pages.push((o, images));
    }
    // (the fonts when every letter that they are used for is known)
    let fonts = f.objects(&mut add);
    let mut kids = vec![];
    for (o, images) in pages {
        let mut b = format!("<< /Length {} >>\nstream\n", o.len()).into_bytes();
        b.extend(o.as_bytes());
        b.extend(b"endstream");
        let c = add(b);
        kids.push(add(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Contents {c} 0 R /Resources << /Font << {fonts} >> /XObject << {images}>> >> >>", l.page[0], l.page[1]).into_bytes()));
    }
    f.tell();
    Ok(written(objects, &kids))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn px(w: u32, h: u32) -> Pixels {
        Pixels { width: w, height: h, zlib: Arc::new(vec![0x78, 0x9c, w as u8, h as u8]), profile: Some(Arc::new(vec![1, 2, 3])), inks: 0 }
    }
    fn sheet(n: usize, cols: usize, below: bool, shape: (u32, u32)) -> Sheet {
        let t = |i: usize| Tile {
            picture: px(shape.0, shape.1),
            label: vec![format!("{} 00:00:0{i}:00", i + 1), format!("V1 片段 (x) {i}")],
            below: below.then(|| px(160, 36)),
            alone: false,
        };
        Sheet { title: "长 film".into(), about: vec!["24 frames".into()], cols, tiles: (0..n).map(t).collect(), ..Default::default() }
    }
    /// A photo fills what its margins leave of the paper, and stands in the middle of it.
    #[test]
    fn so_many_on_a_page() {
        for (cols, rows, n, label) in [(1, 1, 3, false), (3, 4, 30, true), (2, 1, 5, true)] {
            let t = |i: usize| Tile { picture: if i % 2 == 0 { px(300, 200) } else { px(200, 300) }, label: if label { vec![format!("{i}")] } else { vec![] }, below: None, alone: false };
            let s = Sheet { cols, rows, paper: [400.0, 600.0], margin: 20.0, tiles: (0..n).map(t).collect(), ..Default::default() };
            let l = layout(&s, &mut Fonts::default());
            assert_eq!((l.pages, l.places.len(), l.page), (n.div_ceil(cols * rows), n, [400.0, 600.0]));
            for (i, p) in l.places.iter().enumerate() {
                let [x, y, w, h] = p.picture;
                let low = if label { p.label[1] } else { y };
                assert!(x >= 19.99 && x + w <= 380.01 && low >= 19.0 && y + h <= 580.01, "{i}: {:?}", p.picture);
                let next = l.places.iter().skip(i + 1).filter(|q| q.page == p.page);
                next.for_each(|q| assert!(q.picture[0] >= x + w || q.picture[1] + q.picture[3] <= low));
            }
            let one = &l.places[0].picture;
            assert!(cols > 1 || (one[2] - 360.0).abs() < 0.01 && (one[1] + one[3] / 2.0 - 300.0).abs() < 0.01, "{one:?}");
            let b = write(&s).unwrap();
            let said: Vec<String> = super::super::pdf::text_of(&b).iter().flat_map(|p| p.lines()).map(str::to_string).collect();
            assert_eq!(said, (0..if label { n } else { 0 }).map(|i| i.to_string()).collect::<Vec<_>>(), "nothing else is on the paper");
        }
    }
    /// A book: the first on the cover above the title, one that is alone on a page of its own, two that lie one above the other, the others beside each other;
    /// everything inside its margins, and the numbers of the pages from the first after the cover.
    #[test]
    fn the_pages_of_a_book() {
        let t = |w: u32, h: u32, alone: bool, label: &str| Tile { picture: px(w, h), label: if label.is_empty() { vec![] } else { vec![label.into()] }, alone, ..Default::default() };
        let tiles = vec![t(300, 200, false, ""), t(300, 200, true, "Dunes"), t(300, 200, false, ""), t(300, 200, false, ""), t(200, 300, false, "x"), t(200, 300, false, ""), t(300, 200, false, "")];
        let s = Sheet { title: "Summer".into(), paper: [600.0, 600.0], margin: 30.0, tiles, book: true, ..Default::default() };
        let l = layout(&s, &mut Fonts::default());
        assert_eq!((l.pages, l.places.iter().map(|p| p.page).collect::<Vec<_>>()), (5, vec![0, 1, 2, 2, 3, 3, 4]));
        for p in &l.places {
            let [x, y, w, h] = p.picture;
            assert!(x >= 29.99 && x + w <= 570.01 && y >= 30.0 && y + h <= 570.01, "{:?}", p.picture);
        }
        // one above the other, then beside each other, as high as each other
        let (a, b) = (&l.places[2].picture, &l.places[3].picture);
        assert!(a[1] >= b[1] + b[3], "{a:?} {b:?}");
        let (c, d) = (&l.places[4].picture, &l.places[5].picture);
        assert!(c[0] + c[2] <= d[0] && (c[3] - d[3]).abs() < 1e-6, "{c:?} {d:?}");
        let (lines, _) = l.title.unwrap();
        assert!(lines[0].0[1] < l.places[0].picture[1], "the title is below the cover");
        let said: Vec<String> = super::super::pdf::text_of(&write(&s).unwrap()).iter().flat_map(|p| p.lines().map(str::to_string).collect::<Vec<_>>()).collect();
        assert_eq!(said, ["Summer", "Dunes", "1", "2", "x", "3", "4"].map(String::from).to_vec());
    }
    #[test]
    fn every_tile_is_inside_of_its_page_and_beside_the_others() {
        for shape in [(320, 180), (180, 320), (200, 200), (320, 134), (2000, 100)] {
            for (n, cols) in [(1, 1), (2, 2), (5, 2), (12, 4), (13, 3), (97, 6), (240, 8), (3, 12)] {
                for below in [false, true] {
                    let s = sheet(n, cols, below, shape);
                    let l = layout(&s, &mut Fonts::default());
                    let say = format!("{shape:?} {n} tiles, {cols} columns, below {below}");
                    let mut boxes: Vec<(usize, [f64; 4])> = vec![];
                    for (t, p) in s.tiles.iter().zip(&l.places) {
                        // as wide as high as the picture is
                        assert!((p.picture[3] / p.picture[2] - shape.1 as f64 / shape.0 as f64).abs() < 1e-9, "{say}");
                        let low = if t.below.is_some() { p.below[1] } else { p.label[1] - LEAD };
                        let b = [p.picture[0], low, p.picture[0] + p.picture[2], p.picture[1] + p.picture[3]];
                        assert!(
                            b[0] >= MARGIN - 1e-6
                                && b[1] >= MARGIN - 4.0
                                && b[2] <= l.page[0] - MARGIN + 1e-6
                                && b[3] <= l.page[1] - MARGIN + 1e-6,
                            "{say}: {b:?} on {:?}",
                            l.page
                        );
                        // the label is below the picture, what is below it below the label
                        assert!(
                            p.label[1] + SIZE <= p.picture[1] + 1e-6
                                && (t.below.is_none() || p.below[1] + p.below[3] <= p.label[1] - LEAD * (t.label.len() - 1) as f64),
                            "{say}"
                        );
                        for (n, o) in &boxes {
                            assert!(
                                *n != p.page || b[0] >= o[2] - 1e-6 || o[0] >= b[2] - 1e-6 || b[1] >= o[3] - 1e-6 || o[1] >= b[3] - 1e-6,
                                "{say}: {b:?} and {o:?}"
                            );
                        }
                        boxes.push((p.page, b));
                    }
                    assert!(l.pages == boxes.last().unwrap().0 + 1);
                }
            }
        }
    }
    /// Every one is whole, in the middle of the room that the tallest one needs.
    #[test]
    fn pictures_of_several_shapes() {
        let mut s = sheet(6, 3, true, (320, 180));
        s.tiles[1].picture = px(180, 320);
        s.tiles[5].picture = px(100, 100);
        let l = layout(&s, &mut Fonts::default());
        let w = l.places[0].below[2];
        for (t, p) in s.tiles.iter().zip(&l.places) {
            let [x, y, pw, ph] = p.picture;
            assert!(pw <= w + 1e-9 && ph <= w * 320.0 / 180.0 + 1e-9, "{pw}x{ph} in {w}");
            assert!((ph / pw - t.picture.height as f64 / t.picture.width as f64).abs() < 1e-9);
            assert!((x + pw / 2.0 - (p.label[0] + w / 2.0)).abs() < 1e-9 && y > p.label[1]);
        }
        // the wide ones are as wide as their room, the tall one as tall
        assert!((l.places[0].picture[2] - w).abs() < 1e-9 && (l.places[1].picture[3] - w * 320.0 / 180.0).abs() < 1e-9);
    }
    #[test]
    fn every_tile_is_written_with_its_label() {
        let s = sheet(30, 4, true, (320, 180));
        let b = write(&s).unwrap();
        assert_eq!(b, write(&s).unwrap(), "the same bytes");
        let t: String = b.iter().map(|c| *c as char).collect();
        assert_eq!((t.matches("/FlateDecode").count(), t.matches(" Do Q").count(), t.matches("/N 3 /Alternate").count()), (60, 60, 1));
        let p = super::super::pdf::text_of(&b);
        assert!(p.len() > 1 && p[0].contains("长") && p[0].contains(&format!("1 / {}", p.len())), "{p:?}");
        let all = p.concat();
        assert!((0..30).all(|i| all.contains(&format!("{} 00:00:0{i}:00\n", i + 1))), "{all}");
        assert!(write(&Sheet::default()).is_err());
    }
}
