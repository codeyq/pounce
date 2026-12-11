//! Several photos in one picture: side by side and below one another, so that as little as possible of them is cut off.
use super::*;
use rayon::prelude::*;

/// The most photos that go into one.
pub const MOST: usize = 30;
const FORMATS: &[&str] = &["jpg", "jpeg", "png", "tif", "tiff"];

/// Where each photo goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// Width to height.
    pub shape: f64,
    /// Left, top, width and height of each, of a page that is 1 wide.
    pub cells: Vec<[f64; 4]>,
}
/// What a page is to be like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Width to height.
    Of(f64),
    /// As the photos make it.
    Free,
    /// All below one another.
    Long,
}
/// "3:4", "long", "free".
pub fn shape(t: &str) -> Option<Shape> {
    match t.trim() {
        "free" => Some(Shape::Free),
        "long" => Some(Shape::Long),
        t => t.split_once(':').and_then(|(x, y)| Some(x.trim().parse::<f64>().ok()? / y.trim().parse::<f64>().ok()?)).filter(|r| (0.1..=10.0).contains(r)).map(Shape::Of),
    }
}
/// Rows of photos (how many each has), of the photos in their order.
fn rows(shapes: &[f64], split: &[usize]) -> (f64, f64) {
    // as high as a page that is 1 wide becomes, and how unlike their sizes are
    let (mut h, mut at, mut areas) = (0.0, 0, vec![]);
    for n in split {
        let row = &shapes[at..at + n];
        let high = 1.0 / row.iter().sum::<f64>();
        areas.extend(row.iter().map(|a| (a * high * high).ln()));
        (h, at) = (h + high, at + n)
    }
    let mean = areas.iter().sum::<f64>() / areas.len().max(1) as f64;
    let unlike = (areas.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / areas.len().max(1) as f64).sqrt();
    (1.0 / h, unlike)
}
/// Every way to divide photos into rows, or of many photos those that are even.
fn splits(n: usize) -> Vec<Vec<usize>> {
    if n <= 12 {
        return (0..1u32 << (n - 1)).map(|bits| {
            let mut v = vec![1];
            (0..n - 1).for_each(|i| if bits >> i & 1 == 1 { v.push(1) } else { *v.last_mut().unwrap_or(&mut 0) += 1 });
            v
        }).collect();
    }
    (1..=n).map(|k| (0..k).map(|i| n * (i + 1) / k - n * i / k).collect()).collect()
}
/// Lays photos of these shapes (width to height) on a page. `gap`: between them and around them, of the shorter side; `columns`: as a grid of so many.
pub fn arrange(shapes: &[f64], want: Shape, gap: f64, columns: Option<usize>) -> Page {
    let n = shapes.len();
    if n == 0 {
        return Page { shape: 1.0, cells: vec![] };
    }
    let turned: Vec<f64> = shapes.iter().map(|a| 1.0 / a).collect();
    // rows below one another, or columns beside one another
    let (split, upright) = match (want, columns) {
        (Shape::Long, _) => (vec![1; n], false),
        (_, Some(c)) => ((0..n).step_by(c.max(1)).map(|i| c.max(1).min(n - i)).collect(), false),
        (want, None) => {
            let cost = |(shape, unlike): (f64, f64)| match want {
                Shape::Of(r) => (shape / r).ln().abs() * 2.0 + unlike * 0.35,
                _ => unlike + shape.ln().abs() * 0.15,
            };
            let all = splits(n);
            let mut best = (f64::MAX, vec![n], false);
            for s in all {
                let (a, unlike) = rows(shapes, &s);
                let (b, unlike_b) = rows(&turned, &s);
                for (c, up) in [(cost((a, unlike)), false), (cost((1.0 / b, unlike_b)) + 1e-9, true)] {
                    if c < best.0 {
                        best = (c, s.clone(), up)
                    }
                }
            }
            (best.1, best.2)
        }
    };
    let of = if upright { &turned } else { shapes };
    // (a grid has photos of one size)
    let even = columns.is_some() && want != Shape::Long;
    let high = |row: &[f64]| if even { match want { Shape::Of(_) => 1.0, _ => 1.0 / split[0] as f64 } } else { 1.0 / row.iter().sum::<f64>() };
    let mut at = 0;
    let parts: Vec<&[f64]> = split.iter().map(|n| { let r = &of[at..at + n]; at += n; r }).collect();
    let natural: f64 = parts.iter().map(|r| high(r)).sum();
    // the page: w along a row, h across the rows
    let (w, h) = match want {
        Shape::Of(r) => if upright { (1.0 / r, 1.0) } else { (1.0, 1.0 / r) },
        _ => if upright { (1.0 / natural, 1.0) } else { (1.0, natural) },
    };
    let gap = gap * w.min(h).min(1.0);
    let room = (h - gap * (parts.len() + 1) as f64).max(h * 0.1);
    let mut cells = vec![];
    let mut y = gap;
    for r in &parts {
        let rh = room * high(r) / natural;
        let wide = (w - gap * (r.len() + 1) as f64).max(w * 0.1);
        let sum: f64 = if even { r.len() as f64 } else { r.iter().sum() };
        let mut x = gap;
        for a in r.iter() {
            let cw = wide * if even { 1.0 } else { *a } / sum;
            cells.push(if upright { [y, x, rh, cw] } else { [x, y, cw, rh] });
            x += cw + gap
        }
        y += rh + gap
    }
    Page { shape: if upright { h / w } else { w / h }, cells: if upright { cells.iter().map(|c| c.map(|v| v / h)).collect() } else { cells } }
}
/// How much of a photo of this shape is cut off in a place: 0..1.
pub fn cut(photo: f64, cell: [f64; 4]) -> f64 {
    let c = cell[2] / cell[3];
    1.0 - (photo / c).min(c / photo)
}
pub(super) fn collage(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let list: Vec<Photo> = photos(&p, a)?.into_iter().filter(|x| x.1.enabled).collect();
    ensure!(!list.is_empty(), "there is no photo in it, or every one is rejected");
    ensure!(list.len() <= MOST, "a collage is of {MOST} photos at the most; these are {}", list.len());
    let path = crate::files::ended(abs_path(a.need("path")?), FORMATS);
    crate::files::may_put(app, a, &path)?;
    let t = a.str("shape").unwrap_or("3:4");
    let want = shape(t).with_context(|| format!("shape: '{t}' is none: 3:4, 1:1, 4:5, 9:16, 16:9, long (all below one another) or free (as the photos make it)"))?;
    let gap = a.f64("gap").unwrap_or(1.2);
    let round = a.f64("round").unwrap_or(0.0);
    let long = match a.get("within") {
        Some(v) => v["long"].as_f64().filter(|n| (64.0..=16384.0).contains(n)).context("within: a collage has {long: 3000}, its longer side, from 64 to 16384")?,
        None => 3000.0,
    };
    let ground = document::GROUNDS.iter().find(|g| Some(g.0) == a.str("background")).map_or([1.0; 4], |g| [g.1[0] as f32 / 255.0, g.1[1] as f32 / 255.0, g.1[2] as f32 / 255.0, 1.0]);
    let m = |x: &Photo| p.media.get(&x.1.media).cloned().with_context(|| format!("media:{}", x.1.media));
    let shapes: Vec<f64> = list.iter().map(|x| { let [w, h] = Lies::of(&x.0, &x.1, &*m(x)?).pixels(); Ok(w as f64 / h.max(1) as f64) }).collect::<Result<_>>()?;
    let page = arrange(&shapes, want, gap / 100.0, a.i64("columns").map(|n| n as usize));
    // (a long one is as wide as the longer side of the others)
    let w = if want == Shape::Long { (long / 2.0).min(16384.0 * page.shape) } else if page.shape >= 1.0 { long } else { long * page.shape };
    let (w, h) = ((w.round() as u32).max(16), ((w / page.shape).round() as u32).max(16));
    let cells: Vec<[u32; 4]> = page.cells.iter().map(|r| {
        let [x0, y0, x1, y1] = [r[0], r[1], r[0] + r[2], r[1] + r[3]].map(|v| (v * w as f64).round() as u32);
        [x0.min(w - 1), y0.min(h - 1), x1.clamp(x0 + 1, w), y1.clamp(y0 + 1, h)]
    }).collect();
    let pictures = all_of(c, list.len(), "putting photos together", &|i| {
        let (x, r) = (&list[i], cells[i]);
        let (cw, ch) = ((r[2] - r[0]) as f64, (r[3] - r[1]) as f64);
        // as large as it has to be to fill its place
        let k = (cw / shapes[i]).max(ch);
        proof::small(app, &p, &x.0, &x.1, &*m(x)?, ((k * shapes[i]).ceil() + 1.0, k.ceil() + 1.0), "srgb")
    })?;
    let mut px = vec![ground; w as usize * h as usize];
    let radius = (round / 100.0 * w.min(h) as f64) as f32;
    for (i, r) in pictures.iter().zip(&cells) {
        let (cw, ch) = (r[2] - r[0], r[3] - r[1]);
        let k = (i.w as f64 / cw as f64).min(i.h as f64 / ch as f64);
        let off = ((i.w as f64 - cw as f64 * k) / 2.0, (i.h as f64 - ch as f64 * k) / 2.0);
        // (one that fits to the pixel is taken as it is)
        let exact = (k - 1.0).abs() < 2.0 / cw.max(ch) as f64;
        let at = |x: usize, y: usize| i.px[y.min(i.h as usize - 1) * i.w as usize + x.min(i.w as usize - 1)];
        let rr = radius.min(cw.min(ch) as f32 / 2.0);
        px.par_chunks_mut(w as usize).enumerate().skip(r[1] as usize).take(ch as usize).for_each(|(y, row)| {
            let y = y as u32 - r[1];
            for x in 0..cw {
                let v = if exact {
                    at(x as usize + off.0.round().max(0.0) as usize, y as usize + off.1.round().max(0.0) as usize)
                } else {
                    let (u, v) = ((off.0 + (x as f64 + 0.5) * k - 0.5).max(0.0), (off.1 + (y as f64 + 0.5) * k - 0.5).max(0.0));
                    let ((x, y), (fx, fy)) = ((u as usize, v as usize), (u.fract() as f32, v.fract() as f32));
                    let (a, b, c, d) = (at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1));
                    std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
                };
                let o = &mut row[(r[0] + x) as usize];
                let cover = if rr > 0.0 {
                    let (hw, hh) = (cw as f32 / 2.0, ch as f32 / 2.0);
                    let (dx, dy) = ((x as f32 + 0.5 - hw).abs() - hw + rr, (y as f32 + 0.5 - hh).abs() - hh + rr);
                    (0.5 - ((dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - rr)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                (0..3).for_each(|c| o[c] = v[c] * cover + o[c] * (1.0 - cover))
            }
        })
    }
    let i = pn_media::Image { w, h, px, color_space: "srgb".into() };
    let f = match path.extension().and_then(|e| e.to_str()).unwrap_or("") { "png" => ImageFormat::Png8, "tif" | "tiff" => ImageFormat::Tiff16, _ => ImageFormat::Jpeg };
    let bytes = pn_media::encode_image(&i, f, a.f64("quality").unwrap_or(0.92) as f32)?;
    crate::makers::photos_of(&p, list.iter().map(|x| (&*x.0, &*x.1)), || crate::files::put(app, a, &path, &bytes))?;
    crate::files::remember(app, &path);
    let off = shapes.iter().zip(&page.cells).map(|(s, c)| cut(*s, *c)).fold(0.0, f64::max);
    Ok(json!({"path": path, "photos": list.len(), "size": [w, h], "bytes": bytes.len(), "cut_off": super::round(off, 3)}).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    const L: f64 = 1.5;
    const P: f64 = 1.0 / 1.5;
    fn checked(shapes: &[f64], want: Shape, gap: f64, columns: Option<usize>) -> Page {
        let p = arrange(shapes, want, gap, columns);
        assert_eq!(p.cells.len(), shapes.len());
        if let Shape::Of(r) = want {
            assert!((p.shape - r).abs() < 1e-9, "{} for {r}", p.shape)
        }
        let h = 1.0 / p.shape;
        for (i, c) in p.cells.iter().enumerate() {
            assert!(c[0] >= -1e-9 && c[1] >= -1e-9 && c[2] > 0.0 && c[3] > 0.0 && c[0] + c[2] <= 1.0 + 1e-9 && c[1] + c[3] <= h + 1e-9, "{c:?} in 1 x {h} ({shapes:?} {want:?} {columns:?})");
            for d in &p.cells[..i] {
                let apart = c[0] >= d[0] + d[2] - 1e-9 || d[0] >= c[0] + c[2] - 1e-9 || c[1] >= d[1] + d[3] - 1e-9 || d[1] >= c[1] + c[3] - 1e-9;
                assert!(apart, "{c:?} lies on {d:?}")
            }
        }
        // all of the page is used: what is not photo is gap
        if gap == 0.0 {
            let sum: f64 = p.cells.iter().map(|c| c[2] * c[3]).sum();
            assert!((sum - h).abs() < 1e-6, "{sum} of {h}")
        }
        p
    }
    #[test]
    fn photos_lie_side_by_side() {
        for n in 1..=MOST {
            for seed in 0..6u64 {
                let shapes: Vec<f64> = (0..n as u64).map(|i| [L, P, 1.0, 16.0 / 9.0, 0.75, 4.0 / 3.0][((i * 7 + seed * 13 + i * i * seed) % 6) as usize]).collect();
                for want in [Shape::Of(0.75), Shape::Of(1.0), Shape::Of(0.5625), Shape::Of(16.0 / 9.0), Shape::Free, Shape::Long] {
                    for gap in [0.0, 0.012] {
                        checked(&shapes, want, gap, None);
                        checked(&shapes, want, gap, Some(3));
                    }
                }
            }
        }
    }
    /// Where they fit, little is cut off; where nothing is asked, nothing is.
    #[test]
    fn little_is_cut_off() {
        let most = |shapes: &[f64], want: Shape| { let p = checked(shapes, want, 0.0, None); shapes.iter().zip(&p.cells).map(|(s, c)| cut(*s, *c)).fold(0.0, f64::max) };
        assert!(most(&[L, L], Shape::Of(0.75)) < 1e-9, "two that lie, below one another");
        assert!(most(&[P, P], Shape::Of(4.0 / 3.0)) < 1e-9, "two that stand, side by side");
        assert!(most(&[L, P, P], Shape::Of(1.0)) < 0.25);
        assert!(most(&[L, L, L, P, P, L], Shape::Of(0.75)) < 0.25);
        for s in [&[L, P, L][..], &[L; 7], &[P, 1.0, L, L, P]] {
            assert!(most(s, Shape::Free) < 1e-9 && most(s, Shape::Long) < 1e-9)
        }
        // nine in a grid of three are squares
        let p = checked(&[L; 9], Shape::Of(1.0), 0.0, Some(3));
        assert!(p.cells.iter().all(|c| (c[2] - 1.0 / 3.0).abs() < 1e-9 && (c[3] - 1.0 / 3.0).abs() < 1e-9));
        assert_eq!((shape("3:4"), shape("long"), shape("free"), shape("wide")), (Some(Shape::Of(0.75)), Some(Shape::Long), Some(Shape::Free), None));
    }
}
