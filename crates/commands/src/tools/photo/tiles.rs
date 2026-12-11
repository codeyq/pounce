//! A photo in pieces: nine pictures that are one when they lie side by side.
use super::*;

/// How many pieces a photo is at the most.
const MOST: u32 = 36;
/// How many photos at once.
const PHOTOS: usize = 50;

/// How a photo of so many pixels is cut: the part that is used (left, top, width, height), and the size of a piece. `shape`: of a piece, width to height; `long`: the longer side of all
/// of them together.
pub fn cut(w: u32, h: u32, across: u32, down: u32, shape: f64, long: Option<f64>) -> ([f64; 4], [u32; 2]) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let all = across as f64 * shape / down as f64;
    let (pw, ph) = if w / h > all { (h * all, h) } else { (w, w / all) };
    // (nothing becomes larger than it is)
    let k = long.map_or(1.0, |l| (l / pw.max(ph)).min(1.0));
    let tw = (pw * k / across as f64).floor().max(1.0);
    let th = (tw / shape).round().clamp(1.0, (ph * k / down as f64).ceil().max(1.0));
    ([(w - pw) / 2.0, (h - ph) / 2.0, pw, ph], [tw as u32, th as u32])
}
pub(super) fn tiles(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let list: Vec<Photo> = photos(&p, a)?.into_iter().filter(|x| x.1.enabled).collect();
    ensure!(!list.is_empty(), "there is no photo in it, or every one is rejected");
    ensure!(list.len() <= PHOTOS, "{PHOTOS} photos are cut into pieces at once at the most; these are {}", list.len());
    let folder = abs_path(a.need("folder")?);
    let of = |k: &str| a.i64(k).unwrap_or(3) as u32;
    let (across, down) = (of("columns"), of("rows"));
    ensure!(across * down >= 2 && across * down <= MOST, "{across} by {down} are {} pieces: from 2 to {MOST}", across * down);
    let t = a.str("shape").unwrap_or("1:1");
    let Some(collage::Shape::Of(shape)) = collage::shape(t) else { bail!("shape: '{t}' is none: that of a piece, 1:1, 4:5, 3:4") };
    let long = match a.get("within") {
        Some(v) => Some(v["long"].as_f64().filter(|n| (64.0..=16384.0).contains(n)).context("within: {long: 3240}, the longer side of all pieces together, from 64 to 16384")?),
        None => None,
    };
    // every name, before anything is written
    let mut names: Vec<Vec<PathBuf>> = vec![];
    for x in &list {
        let m = p.media.get(&x.1.media).with_context(|| format!("media:{}", x.1.media))?;
        let stem = std::path::Path::new(&m.name).file_stem().map_or(m.name.clone(), |s| s.to_string_lossy().into_owned());
        // (two photos of one name, of two cards)
        let twice = names.iter().flatten().any(|f| f.file_name().is_some_and(|n| n == format!("{stem}_1.jpg").as_str()));
        let stem = if twice { format!("{stem}-{}", x.1.id) } else { stem };
        let v: Vec<PathBuf> = (1..=across * down).map(|i| folder.join(format!("{stem}_{i}.jpg"))).collect();
        v.iter().try_for_each(|f| crate::files::may_put(app, a, f))?;
        names.push(v)
    }
    let made = all_of(c, list.len(), "cutting photos into pieces", &|i| {
        let x = &list[i];
        let m = p.media.get(&x.1.media).context("media")?;
        let [w, h] = Lies::of(&x.0, &x.1, m).pixels();
        let (_, [tw, th]) = cut(w, h, across, down, shape, long);
        let (tw_all, th_all) = ((tw * across) as f64, (th * down) as f64);
        // as it is, or as large as it has to be for all of the pieces
        let k = long.map_or(1.0, |_| (tw_all / w as f64).max(th_all / h as f64).min(1.0));
        let img = proof::small(app, &p, &x.0, &x.1, m, (w as f64 * k + 0.5, h as f64 * k + 0.5), "srgb")?;
        let off = [(img.w as f64 - tw_all).max(0.0) / 2.0, (img.h as f64 - th_all).max(0.0) / 2.0].map(|v| v.round() as u32);
        let mut files = vec![];
        for (n, f) in names[i].iter().enumerate() {
            let (col, row) = (n as u32 % across, n as u32 / across);
            let px = (0..th).flat_map(|y| (0..tw).map(move |x| (x, y))).map(|(x, y)| {
                let (x, y) = ((off[0] + col * tw + x).min(img.w - 1), (off[1] + row * th + y).min(img.h - 1));
                img.px[y as usize * img.w as usize + x as usize]
            });
            let one = pn_media::Image { w: tw, h: th, px: px.collect(), color_space: "srgb".into() };
            let bytes = pn_media::encode_image(&one, ImageFormat::Jpeg, a.f64("quality").unwrap_or(0.92) as f32)?;
            files.push((f.clone(), bytes))
        }
        Ok((files, [tw, th]))
    })?;
    let mut out = vec![];
    for (x, (files, size)) in list.iter().zip(made) {
        crate::makers::photos_of(&p, [(&*x.0, &*x.1)].into_iter(), || files.iter().try_for_each(|(f, b)| crate::files::put(app, a, f, b)))?;
        out.push(json!({"clip": cid(x.1.id), "files": files.iter().map(|f| &f.0).collect::<Vec<_>>(), "size": size}))
    }
    Ok(json!({"photos": out, "folder": folder, "columns": across, "rows": down}).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pieces_lie_side_by_side() {
        // a landscape of 6000 x 4000: the middle of it, nine squares
        assert_eq!(cut(6000, 4000, 3, 3, 1.0, None), ([1000.0, 0.0, 4000.0, 4000.0], [1333, 1333]));
        assert_eq!(cut(6000, 4000, 3, 1, 1.0, None), ([0.0, 1000.0, 6000.0, 2000.0], [2000, 2000]));
        assert_eq!(cut(6000, 4000, 3, 3, 1.0, Some(3240.0)).1, [1080, 1080]);
        // an upright one, pieces that are upright; nothing grows
        assert_eq!(cut(4000, 6000, 3, 3, 0.8, None).1, [1333, 1666]);
        assert_eq!(cut(300, 300, 3, 3, 1.0, Some(9000.0)).1, [100, 100]);
        for (w, h) in [(1, 1), (7, 3), (6001, 4003), (333, 9999)] {
            for (x, y) in [(3, 3), (1, 2), (6, 6), (2, 1)] {
                for shape in [1.0, 0.8, 1.5] {
                    let ([l, t, pw, ph], [tw, th]) = cut(w, h, x, y, shape, None);
                    assert!(l >= -1e-9 && t >= -1e-9 && l + pw <= w as f64 + 1e-6 && t + ph <= h as f64 + 1e-6);
                    assert!(tw >= 1 && th >= 1);
                }
            }
        }
    }
}
