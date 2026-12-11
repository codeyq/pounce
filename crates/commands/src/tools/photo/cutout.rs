//! What is in a photo, cut out: a PNG that is transparent around it.
use super::*;
use pn_vision::frames::Picture;
use pn_vision::portrait;
use rayon::prelude::*;

/// What is in it is looked for at this size; it is cut out at that of the photo, up to the second.
const LOOKED: f64 = 1600.0;
const LONG: f64 = 6000.0;

pub(super) fn cutout(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let list: Vec<Photo> = photos(&p, a)?.into_iter().filter(|x| x.1.enabled).collect();
    ensure!(!list.is_empty(), "there is no photo in it, or every one is rejected");
    ensure!(list.len() <= 50, "50 photos at once at the most; these are {}", list.len());
    let folder = abs_path(a.need("folder")?);
    let mut names: Vec<PathBuf> = vec![];
    for x in &list {
        let m = p.media.get(&x.1.media).with_context(|| format!("media:{}", x.1.media))?;
        let stem = std::path::Path::new(&m.name).file_stem().map_or(m.name.clone(), |s| s.to_string_lossy().into_owned());
        let one = folder.join(format!("{stem}_cutout.png"));
        // (two photos of one name, of two cards)
        let one = if names.contains(&one) { folder.join(format!("{stem}-{}_cutout.png", x.1.id)) } else { one };
        crate::files::may_put(app, a, &one)?;
        names.push(one)
    }
    let mut out = vec![];
    for (n, (x, f)) in list.iter().zip(&names).enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        (c.progress)(n as f64 / list.len() as f64, "cutting out");
        let m = p.media.get(&x.1.media).context("media")?;
        let (i, cut) = pn_gpu::autorelease(|| -> Result<_> {
            let small = proof::small(app, &p, &x.0, &x.1, m, (LOOKED, LOOKED), "srgb")?;
            let rgb: Vec<u8> = small.px.iter().flat_map(|p| [p[0], p[1], p[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
            let cut = portrait::cut_out(&Picture::from_rgb(small.w, small.h, &rgb))?.with_context(|| format!("nothing stands out of '{}'", m.name))?;
            Ok((proof::small(app, &p, &x.0, &x.1, m, (LONG, LONG), "srgb")?, cut))
        })?;
        // around it a little room
        let [l, t, r, b] = cut.around;
        let pad = 0.02 * i.w.max(i.h) as f32;
        let x0 = (l * i.w as f32 - pad).max(0.0) as u32;
        let y0 = (t * i.h as f32 - pad).max(0.0) as u32;
        let x1 = ((r * i.w as f32 + pad).ceil() as u32).min(i.w);
        let y1 = ((b * i.h as f32 + pad).ceil() as u32).min(i.h);
        let (w, h) = (x1 - x0, y1 - y0);
        let mut px = vec![[0f32; 4]; (w * h) as usize];
        px.par_chunks_mut(w as usize).enumerate().for_each(|(y, row)| {
            for (x, o) in row.iter_mut().enumerate() {
                let (u, v) = (x0 as usize + x, y0 as usize + y);
                let s = i.px[v * i.w as usize + u];
                let (k, a) = cut.at([(u as f32 + 0.5) / i.w as f32, (v as f32 + 0.5) / i.h as f32], [s[0], s[1], s[2]]);
                *o = [k[0], k[1], k[2], a]
            }
        });
        let bytes = pn_media::encode_image(&pn_media::Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0)?;
        crate::makers::photos_of(&p, [(&*x.0, &*x.1)].into_iter(), || crate::files::put(app, a, f, &bytes))?;
        out.push(json!({"clip": cid(x.1.id), "path": f, "size": [w, h], "of": if cut.people { "people" } else { "things" }}))
    }
    Ok(json!({"photos": out, "folder": folder}).into())
}
