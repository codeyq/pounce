//! Photographs on paper: one to a page, or many on a contact sheet, as PDF pages with margins, in the colours of a printer where its profile is named.
use super::*;
use pn_interchange::report::sheet::{self, Pixels, Sheet, Tile};
use std::sync::Arc;

/// Papers in millimetres.
pub const PAPERS: &[(&str, f64, f64)] = &[("21x21", 210.0, 210.0), ("a4", 210.0, 297.0), ("a3", 297.0, 420.0), ("a5", 148.0, 210.0), ("a6", 105.0, 148.0), ("letter", 215.9, 279.4), ("10x15", 100.0, 150.0), ("13x18", 130.0, 180.0), ("20x30", 200.0, 300.0)];
/// Points to a millimetre.
const MM: f64 = 72.0 / 25.4;

/// The page in points: as its photos lie, unless its size was said in numbers.
fn paper(a: &Args, lying: bool) -> Result<[f64; 2]> {
    let name = a.str("paper").unwrap_or("a4");
    let size = || { let (w, h) = name.split_once('x')?; Some([w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?]) };
    if let (None, Some(v)) = (page(name, lying), size()) {
        ensure!(v.iter().all(|x| (20.0..=2000.0).contains(x)), "paper: {name} mm is no paper; from 20 to 2000 mm");
        return Ok(v.map(|x| x * MM));
    }
    page(name, lying).with_context(|| format!("paper: '{name}' is none of {}, and no size in mm (210x297)", PAPERS.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")))
}
/// How a page will be, in points from its lower left corner: its size, and where photos of these shapes (as wide as they are high) lie on the first one.
/// `book`: the cover of a book, its title.
pub fn placed(paper: &str, margin: f64, (cols, rows): (usize, usize), names: bool, shapes: &[f32], book: Option<&str>) -> Option<([f64; 2], Vec<[f64; 4]>)> {
    let p = page(paper, book.is_none() && cols * rows == 1 && shapes.iter().filter(|s| **s > 1.0).count() * 2 > shapes.len())?;
    let tile = |s: &f32| Tile { picture: Pixels { width: (s * 1000.0) as u32, height: 1000, ..Default::default() }, label: if names { vec![String::new()] } else { vec![] }, below: None, alone: false };
    let n = if book.is_some() { 1 } else { cols * rows };
    let s = Sheet { cols, rows, paper: p, margin: margin * MM, tiles: shapes.iter().take(n).map(tile).collect(), book: book.is_some(), title: book.unwrap_or("").into(), ..Default::default() };
    Some((p, sheet::places(&s)))
}
/// How many pages a book of photos of these shapes (as wide as they are high) has, of which those that are `alone` have a page of their own.
pub fn book_pages(shapes: &[f32], alone: &[bool]) -> usize {
    let tile = |(s, a): (&f32, &bool)| Tile { picture: Pixels { width: (s * 1000.0) as u32, height: 1000, ..Default::default() }, alone: *a, ..Default::default() };
    let s = Sheet { paper: [595.0, 595.0], tiles: shapes.iter().zip(alone).map(tile).collect(), book: true, ..Default::default() };
    if s.tiles.is_empty() { 0 } else { sheet::pages(&s) }
}
/// A paper by its name, in points.
fn page(name: &str, lying: bool) -> Option<[f64; 2]> {
    let p = PAPERS.iter().find(|p| p.0 == name)?;
    Some(if lying { [p.2 * MM, p.1 * MM] } else { [p.1 * MM, p.2 * MM] })
}
pub(super) fn print(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let list: Vec<Photo> = photos(&p, a)?.into_iter().filter(|x| x.1.enabled).collect();
    ensure!(!list.is_empty(), "there is no photo in it, or every one is rejected");
    let path = crate::files::ended(abs_path(a.need("path")?), &["pdf"]);
    crate::files::may_put(app, a, &path)?;
    let book = a.bool("book") == Some(true);
    let [cols, rows] = if book { [1, 1] } else { ["columns", "rows"].map(|k| a.i64(k).unwrap_or(1) as usize) };
    ensure!(!book || a.get("columns").is_none() && a.get("rows").is_none(), "a book has one or two photos on a page by itself: columns and rows are of contact sheets");
    ensure!(!book || a.bool("names") != Some(true), "a book has the title of each photo below it: names are of contact sheets and of photos one on a page");
    let many = cols * rows > 1;
    let margin = a.f64("margin").unwrap_or(10.0);
    let dpi = a.f64("dpi").unwrap_or(300.0);
    let names = a.bool("names").unwrap_or(many) && !book;
    let m = |x: &Photo| p.media.get(&x.1.media).cloned().with_context(|| format!("media:{}", x.1.media));
    let sizes: Vec<[u32; 2]> = list.iter().map(|x| Ok(Lies::of(&x.0, &x.1, &*m(x)?).pixels())).collect::<Result<_>>()?;
    // the page lies as most of its photos do, when there is one on it; sheets stand
    let lying = !many && !book && sizes.iter().filter(|s| s[0] > s[1]).count() * 2 > sizes.len();
    let page = if book && a.get("paper").is_none() { [210.0 * MM, 210.0 * MM] } else { paper(a, lying)? };
    ensure!(page[0] > 2.0 * margin * MM + 20.0 && page[1] > 2.0 * margin * MM + 20.0, "margin: {margin} mm leave nothing of the paper");
    let icc = a.str("profile").map(proof::icc).transpose()?;
    let space = match a.str("space") {
        Some(s) => {
            ensure!(icc.is_none(), "space or profile, not both");
            let d = pn_color::find_space(s).with_context(|| format!("there is no colour space '{s}'"))?;
            ensure!(d.cat == pn_color::Category::Display && pn_media::icc_profile(d.id).is_some(), "space: {} has no profile that a printer knows", d.id);
            d.id
        }
        // (as wide as paper can be)
        None => if icc.is_some() { "adobe-rgb" } else { "srgb" },
    };
    let own = match &icc {
        Some(i) => Some(Arc::new(i.clone())),
        None => pn_media::icc_profile(space).map(Arc::new),
    };
    // as many pixels as the place of a photo has room for
    let room = [(page[0] - 2.0 * margin * MM) / cols as f64, (page[1] - 2.0 * margin * MM) / rows as f64].map(|v| (v / 72.0 * dpi).ceil());
    let tiles = all_of(c, list.len(), "printing", &|i| {
        let x = &list[i];
        let item = m(x)?;
        let mut pic = proof::small(app, &p, &x.0, &x.1, &item, (room[0], room[1]), space)?;
        // (ink spreads)
        if a.str("sharpen") != Some("off") {
            out::finish(app, &p, &mut pic, &x.0, &x.1, &Args::new(json!({"sharpen": a.str("sharpen").unwrap_or("paper"), "sharpness": a.f64("sharpness").unwrap_or(50.0)}))?)?
        }
        let (inks, bytes): (u8, Vec<u8>) = match &icc {
            Some(icc) => {
                let (n, v) = pn_media::to_profile(&pic, icc, a.bool("perceptual") == Some(true))?;
                (n as u8, v.iter().map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8).collect())
            }
            None => (3, pic.px.iter().flat_map(|p| [0, 1, 2].map(|c| (p[c].clamp(0.0, 1.0) * 255.0).round() as u8)).collect()),
        };
        let picture = Pixels { width: pic.w, height: pic.h, zlib: Arc::new(pn_media::zlib(&bytes)), profile: own.clone(), inks };
        // (in a book the title of a photo is said below it, and one with four stars or more has a page of its own)
        let label = if names { vec![item.name.clone()] } else if book { Some(item.field("title").trim().to_string()).filter(|t| !t.is_empty()).into_iter().collect() } else { vec![] };
        Ok(Tile { picture, label, below: None, alone: book && item.rating >= 4 })
    })?;
    // a book is called as its album (a smart one too), else as that of its first photo, unless it is told otherwise
    let title = a.str("title").map(str::to_string).or_else(|| book.then(|| super::album_name(&p, a).unwrap_or_else(|| list[0].0.name.clone()))).unwrap_or_default();
    let s = Sheet { title, cols, rows, paper: page, margin: margin * MM, tiles, book, language: a.str("language").unwrap_or_default().into(), ..Default::default() };
    let pages = sheet::pages(&s);
    let bytes = sheet::write(&s)?;
    // (letters that no font of this Mac has are said, here and in the warnings)
    let left: String = pn_interchange::report::unprintable().into_iter().collect();
    if !left.is_empty() {
        crate::value::warn(crate::value::left_out(&left.chars().collect::<Vec<_>>()))
    }
    crate::makers::photos_of(&p, list.iter().map(|x| (&*x.0, &*x.1)), || crate::files::put(app, a, &path, &bytes))?;
    let mm = page.map(|v| round(v / MM, 1));
    let mut o = json!({"path": path, "photos": list.len(), "pages": pages, "paper_mm": mm, "bytes": bytes.len()});
    if !left.is_empty() {
        o["left_out"] = json!(left)
    }
    Ok(o.into())
}
