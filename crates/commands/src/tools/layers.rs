//! `edit op=split_layers`: a layered picture (Photoshop, TIFF) that lies on the timeline as it looks becomes its layers, one above the other.
use super::*;
use pn_model::edit as ed;

/// Photoshop's blend modes by their four letters (Adobe Photoshop File Formats Specification, "Layer records"); None: what has no counterpart here.
fn blend(k: &str) -> Option<&'static str> {
    Some(match k {
        "norm" | "pass" => "normal",
        "dark" => "darken",
        "mul" => "multiply",
        "idiv" => "color_burn",
        "lbrn" => "linear_burn",
        "lite" => "lighten",
        "scrn" => "screen",
        "div" => "color_dodge",
        "lddg" => "add",
        "over" => "overlay",
        "sLit" => "soft_light",
        "hLit" => "hard_light",
        "vLit" => "vivid_light",
        "lLit" => "linear_light",
        "pLit" => "pin_light",
        "diff" => "difference",
        "smud" => "exclusion",
        "fsub" => "subtract",
        "fdiv" => "divide",
        "hue" => "hue",
        "sat" => "saturation",
        "colr" => "color",
        "lum" => "luminosity",
        _ => return None,
    })
}
/// How far the layers of a document, as they would lie on a timeline (each item of the pool, its mode, its opacity, shown), are from its flattened picture: ΔE
/// (CIE 1976) of every pixel of a picture of the document (a side of 2048 at the most), and its size.
fn apart(app: &App, p: &Project, flat: &MediaItem, layers: &[(std::result::Result<Id, MediaItem>, &'static str, f32, bool)], rate: FrameRate) -> Result<(Vec<f64>, u32, u32)> {
    let v = flat.info.video.first().context("no picture")?;
    let k = (2048.0 / v.width.max(v.height).max(1) as f64).min(1.0);
    let (w, h) = (((v.width as f64 * k).round() as u32).max(2) & !1, ((v.height as f64 * k).round() as u32).max(2) & !1);
    let mut q = Project::clone(p);
    let one = |q: &mut Project, list: Vec<Clip>| -> Id {
        let id = q.new_id();
        let video = list.into_iter().map(|c| std::sync::Arc::new(Track { id: c.id + 1_000_000_000, kind: TrackKind::Video, clips: vec![std::sync::Arc::new(c)], ..Default::default() })).collect();
        q.sequences.insert(id, std::sync::Arc::new(Sequence { id, rate, width: w, height: h, video, ..Default::default() }));
        id
    };
    let plain = |id: Id, media: Id| Clip { id, kind: ClipKind::Media, media, start: Time::ZERO, dur: rate.frame_dur(), enabled: true, ..Default::default() };
    let a = one(&mut q, vec![plain(1, flat.id)]);
    let sc = schemas::clip_video();
    let mut list = vec![];
    for (n, (item, mode, share, shown)) in layers.iter().enumerate() {
        let media = match item {
            Ok(id) => *id,
            Err(m) => q.add_media(m.clone()),
        };
        let mut x = plain(2 + n as Id, media);
        x.enabled = *shown;
        x.video.set_json(sc, "blend", &json!(mode), None)?;
        x.video.set_json(sc, "opacity", &json!(share * 100.0), None)?;
        list.push(x)
    }
    let b = one(&mut q, list);
    let q = std::sync::Arc::new(q);
    let o = pn_render::RenderOpts { output: Some("srgb".into()), quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(w, h) };
    let pic = |id: Id| -> Result<pn_media::Image> {
        let s = q.seq(id).context("timeline")?;
        Ok(app.engine.picture(&pn_render::Plan::build(&q, s, Time::ZERO, &o))?.image)
    };
    Ok((crate::difference::each(&pic(a)?, &pic(b)?), w, h))
}
/// Within what a split keeps to: 2 at the most, 0.5 in the mean, 0.2 % of the pixels beyond 1.
fn alike(mean: f64, most: f64, beyond: f64) -> bool {
    most <= 2.0 && mean <= 0.5 && beyond <= 0.002
}
pub(super) fn split(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let id = match a.get("clip") {
        Some(_) => a.clip("clip", app, seq)?,
        None => {
            let v = a.need_clips("clips", app, seq)?;
            ensure!(v.len() == 1, "split_layers takes one clip, not {}", v.len());
            v[0]
        }
    };
    let p0 = app.project();
    let (track, _, k) = seq.find(id).context("clip")?;
    ensure!(track.kind == TrackKind::Video, "clip:{id} is no picture");
    ensure!(!seq.fixed(track), "{} is locked", seq.track_label(track.id));
    let m = p0.media.get(&k.media).filter(|_| k.kind == ClipKind::Media).with_context(|| format!("clip:{id} is no picture of a file"))?.clone();
    ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
    ensure!(m.info.meta.contains_key("layers") || m.decode.part > 0, "'{}' has no layers: Photoshop documents and TIFF files of Photoshop have", m.name);
    ensure!(m.decode.part == 0, "clip:{id} is one layer of '{}' already", m.name);
    let path = std::path::PathBuf::from(&m.path);
    let layers = pn_media::layers_kept(&path)?;
    ensure!(!layers.is_empty(), "'{}' has no layers with pixels", m.name);
    // every layer as an item of the pool: one that is there already is used again
    let mut items: Vec<std::result::Result<Id, MediaItem>> = vec![];
    for (i, l) in layers.iter().enumerate() {
        let part = (i + 1) as u16;
        items.push(match p0.media.values().find(|x| x.path == m.path && x.decode.part == part && x.limit.is_none()) {
            Some(x) => Ok(x.id),
            None => {
                let mut x = MediaItem { id: 0, name: format!("{} · {}", m.name, l.name), decode: pn_model::Decode { part, ..m.decode }, mark_in: None, mark_out: None, grades: vec![], default_grade: String::new(), mattes: vec![], synced: vec![], proxy_path: String::new(), ..MediaItem::clone(&m) };
                x.info = pn_engine::import::facts(&x, &path)?;
                Err(x)
            }
        });
    }
    let mut notes: Vec<String> = vec![];
    // what of the document a layer of a timeline cannot keep, layer by layer
    let mut lost: Vec<Vec<String>> = layers.iter().map(|l| l.lost.clone()).collect();
    for (l, lost) in layers.iter().zip(&mut lost) {
        let key = l.blend.trim();
        if blend(key).is_none() && !lost.iter().any(|x| x.starts_with("its mode")) {
            lost.push(format!("its mode '{key}': it is normal now"))
        }
    }
    // the layers over each other against the flattened picture, over nothing (black), before anything is changed: what is another picture there is said of the
    // layers that show in it; where none does, the document is not split
    let as_laid: Vec<_> = layers.iter().zip(&items).map(|(l, x)| (x.clone(), blend(l.blend.trim()).unwrap_or("normal"), l.opacity / 100.0, l.visible)).collect();
    let mut gap = None;
    match apart(app, &p0, &m, &as_laid, seq.rate) {
        Ok((d, w, h)) => {
            let n = d.len().max(1) as f64;
            let (mean, most, beyond) = (d.iter().sum::<f64>() / n, d.iter().fold(0.0f64, |m, x| m.max(*x)), d.iter().filter(|x| **x > 1.0).count() as f64 / n);
            gap = Some((mean, most, beyond));
            if !alike(mean, most, beyond) {
                let far = if most > 1.0 { 1.0 } else { 0.5 };
                let marked = d.iter().filter(|x| **x > far).count().max(1);
                let df: Vec<f32> = d.iter().map(|x| *x as f32).collect();
                let (each, none) = pn_media::layers_blame(&path, w, h, &df, far as f32)?;
                // (layer styles and artboards draw beyond the pixels of their layers, over what lies below)
                let drawn_beyond: Vec<String> = layers.iter().zip(&lost).filter(|(_, x)| x.iter().any(|x| x.contains("layer style") || x.contains("artboard"))).map(|(l, _)| l.name.clone()).collect();
                ensure!(
                    none * 2 <= marked as u32 || !drawn_beyond.is_empty(),
                    "'{}' is not split: its flattened picture is another one than its layers over each other on {:.1} % of it (ΔE {mean:.2} in the mean, {most:.1} at the most), and mostly where no layer shows (what makes it so is not read: a layer style of a group, the colour of an artboard, ...). It stays one picture",
                    m.name,
                    beyond * 100.0
                );
                // where no layer shows: what styles and artboards draw beyond their layers
                if none as usize * 100 >= marked {
                    for (_, lost) in layers.iter().zip(&mut lost).filter(|(l, _)| drawn_beyond.contains(&l.name)) {
                        lost.push(format!("what it draws beyond its own pixels (a layer style, an artboard): where no layer shows, {:.1} % of the document is another picture than the flattened one", none as f64 * 100.0 / d.len().max(1) as f64))
                    }
                }
                let top = each.iter().map(|x| x.0).max().unwrap_or(0);
                for (((count, worst, shows), lost), l) in each.iter().zip(&mut lost).zip(&layers) {
                    if *count == 0 || (*count as usize * 100 < marked && *count < top) {
                        continue;
                    }
                    // (by what it is said to lose; or by what it keeps nearly; or by what is drawn over it)
                    let why = match () {
                        _ if !lost.is_empty() => String::new(),
                        _ if !l.kept.is_empty() => format!(", of what it keeps ({}) not all the same", l.kept.join(", ")),
                        _ if blend(l.blend.trim()).is_some_and(|b| b != "normal") => format!(", by its mode '{}', which is mixed otherwise", l.blend.trim()),
                        _ if drawn_beyond.iter().any(|b| *b != l.name) => format!(", by the layer styles over it ('{}')", drawn_beyond.iter().filter(|b| **b != l.name).cloned().collect::<Vec<_>>().join("', '")),
                        _ => ", by something of the document that is not read".into(),
                    };
                    lost.push(format!("how it looks over what lies below{why}: another picture than the flattened one on {:.1} % of it, ΔE {worst:.1} at the most", *count as f64 * 100.0 / (*shows).max(1) as f64))
                }
            }
        }
        Err(e) => notes.push(format!("how far the layers are from the flattened picture is not known: {e:#}")),
    }
    for (l, lost) in layers.iter().zip(&lost) {
        if !lost.is_empty() {
            notes.push(format!("layer '{}': {} {} not kept", l.name, lost.join(", "), if lost.len() == 1 { "is" } else { "are" }))
        }
    }
    if k.grade.is_some() || !k.fx.is_empty() {
        notes.push("the grade and the effects of the clip are on every layer now, each by itself".into())
    }
    let sc = schemas::clip_video();
    let (made, info) = app.mutate(a, "Split layers", |p| {
        let mut media: Vec<Id> = vec![];
        for x in &items {
            media.push(match x {
                Ok(id) => *id,
                Err(m) => p.add_media(m.clone()),
            })
        }
        let (start, end) = (k.start, k.end());
        let at = |p: &Project, t: Id| p.seq(seq.id).and_then(|s| s.video.iter().position(|x| x.id == t));
        let mut made: Vec<(Id, Id)> = vec![];
        let mut below = track.id;
        let link = if k.link != 0 { k.link } else { p.new_id() };
        for (i, (l, m)) in layers.iter().zip(&media).enumerate() {
            let on = if i == 0 {
                track.id
            } else {
                // the next track above, where there is room on it; else a new one between
                let n = at(p, below).context("track")? + 1;
                let s = p.seq(seq.id).context("timeline")?;
                let free = s.video.get(n).filter(|t| !s.fixed(t) && !t.clips.iter().any(|c| c.start < end && c.end() > start)).map(|t| t.id);
                match free {
                    Some(t) => t,
                    None => ed::add_track(p, seq.id, TrackKind::Video, Some(n), "")?,
                }
            };
            let mut c = Clip::clone(k);
            if i > 0 {
                ed::fresh_ids(p, &mut c)
            }
            let new = c.id;
            (c.media, c.name, c.link, c.takes) = (*m, l.name.clone(), link, vec![]);
            c.enabled = k.enabled && l.visible;
            let mode = blend(l.blend.trim()).unwrap_or("normal");
            if i > 0 || mode != "normal" {
                c.video.set_json(sc, "blend", &json!(mode), None)?
            }
            let share = l.opacity / 100.0;
            if share < 0.9999 {
                c.video.map_values(sc, "opacity", c.key_origin, &|_, v| [v[0] * share, v[1], v[2], v[3]]);
            }
            let t = p.track_mut(seq.id, on)?;
            if i == 0 {
                let j = t.clips.iter().position(|x| x.id == id).context("clip")?;
                t.clips[j] = std::sync::Arc::new(c)
            } else {
                let j = t.clips.partition_point(|x| x.start < c.start);
                t.clips.insert(j, std::sync::Arc::new(c))
            }
            made.push((new, on));
            below = on;
        }
        Ok(made)
    })?;
    let p = app.project();
    let s = p.seq(seq.id).context("timeline")?;
    let rows: Vec<Value> = made
        .iter()
        .zip(&layers)
        .zip(&lost)
        .map(|(((c, t), l), lost)| {
            let mut r = json!({"clip": cid(*c), "track": s.track_label(*t), "name": l.name, "blend": l.blend.trim(), "opacity": l.opacity, "visible": l.visible});
            if !l.kept.is_empty() {
                r["kept"] = json!(l.kept)
            }
            if !lost.is_empty() {
                r["not_kept"] = json!(lost)
            }
            r
        })
        .collect();
    let mut o = with(info, json!({"layers": rows}));
    // (as large as the document, a side of 2048 at the most)
    if let Some((mean, most, beyond)) = gap {
        o["apart"] = json!({"mean": (mean * 100.0).round() / 100.0, "most": (most * 100.0).round() / 100.0, "beyond_1": format!("{:.2} %", beyond * 100.0)});
        if !alike(mean, most, beyond) {
            notes.push(format!("the layers over each other are another picture than the flattened one: ΔE {mean:.2} in the mean, {most:.1} at the most, {:.2} % of the pixels beyond 1", beyond * 100.0))
        }
    }
    if !notes.is_empty() {
        o["warnings"] = json!(notes)
    }
    Ok(o.into())
}
