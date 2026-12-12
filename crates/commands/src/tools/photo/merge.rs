//! One photo of many: exposures become one that has all the light, a burst one that has less noise, neighbours a panorama. The result is a DNG of linear light beside
//! them, which is developed like any camera RAW, and stands at the head of their set.
use super::*;
use pn_media::{Dng, Light};
use pn_model::Develop;
use pn_vision::alike;
use pn_vision::merge::kind::{self, Kind, One};
use pn_vision::merge::{focus, many, pano, stack};
use rayon::prelude::*;
use std::sync::Arc;

pub(super) const KINDS: &[&str] = &["hdr", "panorama", "hdr_panorama", "focus", "noise", "star_trails", "long_exposure", "without_people"];
pub(super) const PROJECTIONS: &[&str] = &["perspective", "cylindrical", "spherical"];
pub(super) const EDGES: &[&str] = &pano::Edges::ALL;
/// Longest side of the pictures that say what belongs together.
const SIDE: u32 = 900;
/// How the name of the file ends, after that of the photo that the others agree with.
fn ending(k: Kind) -> &'static str {
    match k {
        Kind::Hdr => "HDR",
        Kind::Panorama => "Pano",
        Kind::HdrPanorama => "HDR-Pano",
        Kind::Focus => "Focus",
        Kind::Noise => "Stack",
        Kind::Trails => "Trails",
        Kind::Long => "Long",
        Kind::Empty => "Empty",
    }
}
/// Photos that become one, or one that becomes another.
pub(super) struct Plan1 {
    pub photos: Vec<Photo>,
    kind: Kind,
    each: usize,
    /// How the name of the file ends.
    end: &'static str,
}
impl Plan1 {
    fn new(photos: Vec<Photo>, kind: Kind, each: usize) -> Plan1 {
        Plan1 { photos, kind, each, end: ending(kind) }
    }
    /// One photo without its noise.
    pub fn of_one(x: Photo) -> Plan1 {
        Plan1 { photos: vec![x], kind: Kind::Noise, each: 1, end: "NR" }
    }
    /// One with more pixels.
    pub fn larger(x: Photo) -> Plan1 {
        Plan1 { end: "2x", ..Plan1::of_one(x) }
    }
}
pub(super) fn item(p: &Project, x: &Photo) -> Result<Arc<MediaItem>> {
    let m = p.media.get(&x.1.media).cloned().with_context(|| format!("media:{}", x.1.media))?;
    ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
    Ok(m)
}
fn one(m: &MediaItem) -> Result<One> {
    let img = pn_media::preview(std::path::Path::new(&m.path), SIDE)?;
    let number = |k: &str| sets::number(m, k);
    Ok(One { time: m.info.meta.get("date").and_then(|d| pn_engine::lapse::seconds(d)), camera: sets::camera(m), exposure: sets::exposure(m), iso: number("iso"), look: kind::small(&img) })
}
fn by_time(p: &Project, list: &mut [Photo]) {
    list.sort_by_cached_key(|x| {
        let m = p.media.get(&x.1.media);
        let t = m.and_then(|m| m.info.meta.get("date")).and_then(|d| pn_engine::lapse::seconds(d));
        (t.is_none(), t, m.map(|m| m.name.clone()), x.1.id)
    })
}
/// What was merged of others: its file says so. (An enlarged picture is one as this program exports it, with a name of its own.)
pub fn made(m: &MediaItem) -> bool {
    m.info.meta.get("encoder").is_some_and(|e| e == pn_media::MERGED || e == "Pounce" && m.path.ends_with(".tif") && m.path.contains("-2x"))
}
/// A finished picture that becomes larger stays one: its white is white, and its colours are those that it has.
fn stays(f: &Plan1, like: &MediaItem) -> bool {
    f.end == "2x" && !like.is_raw_photo()
}
/// Light of a picture in the codes of its colour space.
fn codes(l: &Light, space: &str) -> pn_media::Image {
    let s = pn_color::space(space);
    let m = pn_color::Gamut::Rec2020.to(s.gamut).0.map(|v| v as f32);
    let px = l.px.par_iter().map(|p| {
        let [r, g, b] = p.map(|v| v.to_f32());
        let c = [0, 3, 6].map(|k| s.tf.encode((m[k] * r + m[k + 1] * g + m[k + 2] * b).clamp(0.0, 1.0) as f64) as f32);
        [c[0], c[1], c[2], 1.0]
    });
    pn_media::Image { w: l.w as u32, h: l.h as u32, px: px.collect(), color_space: space.into() }
}
/// Stops of light that the camera let in, of camera RAW that was not merged of others.
pub fn stops(m: &MediaItem) -> Option<f64> {
    if m.is_raw_photo() && !made(m) { sets::exposure(m) } else { None }
}
/// Photographs that differ as a camera brackets its exposures, by their stops: none twice, and none as a cloud makes them. 0: they do not.
pub fn bracketed(e: &[f64]) -> usize {
    let apart = |i: usize| e.iter().enumerate().all(|(j, x)| i == j || (x - e[i]).abs() > 0.6);
    if (2..=9).contains(&e.len()) && (0..e.len()).all(apart) { e.len() } else { 0 }
}
/// What is merged into what: what was asked for, or what the photos themselves say.
fn plan(p: &Project, c: &Ctx, a: &Args) -> Result<Vec<Plan1>> {
    let mut list = photos(p, a)?;
    ensure!(list.len() > 1, "it takes two photos to merge them");
    ensure!(list.iter().all(|x| x.0.id == list[0].0.id), "the photos are in several albums: merge those of one album at a time");
    by_time(p, &mut list);
    if a.get("ids").is_none() {
        list.retain(|x| p.media.get(&x.1.media).is_some_and(|m| !made(m)))
    }
    if let Some(k) = a.str("kind") {
        let kind = Kind::of(k).filter(|_| KINDS.contains(&k)).with_context(|| format!("kind '{k}' is none of {}", KINDS.join(", ")))?;
        ensure!(a.get("ids").is_some(), "kind: of which photos? ids names them; without kind, what belongs together is found in the album");
        let each = if kind == Kind::HdrPanorama { series(p, &list)? } else { 1 };
        return Ok(vec![Plan1::new(list, kind, each)]);
    }
    (c.progress)(0.0, "comparing");
    let seen: Vec<One> = list.par_iter().map(|x| { ensure!(!(c.cancelled)(), "cancelled; nothing was made"); one(&*item(p, x)?) }).collect::<Result<_>>()?;
    let found: Vec<Plan1> = kind::find(&seen).into_iter().filter(|t| KINDS.contains(&t.kind.id())).map(|t| Plan1::new(list[t.from..t.to].to_vec(), t.kind, t.each)).collect();
    ensure!(!found.is_empty(), "nothing here is meant to be one photo: exposures of one view, views that overlap, a view that is sharp elsewhere each time, a burst in little light. kind ({}) says what the named ones are to become", KINDS.join(", "));
    ensure!(a.get("ids").is_none() || found.len() == 1 && found[0].photos.len() == list.len(), "these photos are {} pictures ({}); name those of one, or say kind", found.len(), found.iter().map(|f| format!("{} {}", f.photos.len(), f.kind.id())).collect::<Vec<_>>().join(", "));
    Ok(found)
}
/// How many exposures each view of a panorama has: they begin again with every one.
fn series(p: &Project, list: &[Photo]) -> Result<usize> {
    let e: Vec<f64> = list.iter().map(|x| sets::exposure(&*item(p, x)?).with_context(|| format!("'{}' does not say how it was exposed", x.1.name))).collect::<Result<_>>()?;
    let same = |n: usize| e.len().is_multiple_of(n) && e.chunks(n).all(|c| c.iter().zip(&e).all(|(a, b)| (a - b).abs() < 0.2)) && e[..n].windows(2).any(|w| (w[0] - w[1]).abs() > 0.3);
    (2..=e.len() / 2).find(|n| same(*n)).with_context(|| format!("these {} photos are no series of exposures, taken again for each view", e.len()))
}
/// The photo that the others are laid on.
fn reference(p: &Project, f: &Plan1) -> Result<usize> {
    let shots: Vec<alike::Shot> = f.photos.iter().map(|x| Ok(alike::Shot { exposure: sets::exposure(&*item(p, x)?), ..Default::default() })).collect::<Result<_>>()?;
    Ok(match f.kind {
        Kind::Noise | Kind::Panorama | Kind::Trails | Kind::Long | Kind::Empty => f.photos.len() / 2,
        Kind::Focus => 0,
        // of the view in the middle
        Kind::HdrPanorama => { let v = f.photos.len() / f.each / 2 * f.each; v + alike::middle(&shots[v..v + f.each]) }
        Kind::Hdr => alike::middle(&shots),
    })
}
/// Light as the sensor held it, all in the white balance of one. `bare`: without the noise reduction that each would get by itself.
fn light(m: &MediaItem, white: Option<(f32, f32)>, bare: bool) -> Result<Light> {
    let d = m.decode.raw;
    let d = Develop { noise: if bare { Some(0) } else { d.noise }, lens: d.lens, kelvin: white.map_or(0, |w| w.0 as u16), tint: white.map_or(0, |w| (w.1 * 10.0) as i16), ..Default::default() };
    let l = pn_media::light(std::path::Path::new(&m.path), &d).with_context(|| format!("'{}'", m.name))?;
    Ok(turned(l, m.decode.turn))
}
/// Light with all of its noise, and neither sharpened.
pub(super) fn bare(m: &MediaItem) -> Result<Light> {
    let d = Develop { noise: Some(0), sharpness: Some(0), lens: m.decode.raw.lens, ..Default::default() };
    Ok(turned(pn_media::light(std::path::Path::new(&m.path), &d).with_context(|| format!("'{}'", m.name))?, m.decode.turn))
}
/// As it was turned by hand.
pub(super) fn turned(l: Light, turn: u16) -> Light {
    let (w, h) = (l.w, l.h);
    let (nw, at): (usize, Box<dyn Fn(usize, usize) -> usize + Sync>) = match turn % 360 {
        90 => (h, Box::new(move |x, y| (h - 1 - x) * w + y)),
        180 => (w, Box::new(move |x, y| (h - 1 - y) * w + w - 1 - x)),
        270 => (h, Box::new(move |x, y| x * w + w - 1 - y)),
        _ => return l,
    };
    let px = (0..w * h).into_par_iter().map(|i| l.px[at(i % nw, i / nw)]).collect();
    Light { w: nw, h: w * h / nw, px, ..l }
}
pub(super) struct Made {
    pub light: Light,
    /// The photo that it looks like.
    pub of: usize,
    pub told: Value,
    pub preview: pn_media::Image,
}
/// As the camera showed light: of the photo that the others agree with.
pub(super) fn shown(l: &Light, m: &MediaItem, like: &Light) -> pn_media::Image {
    let i = pn_media::preview(std::path::Path::new(&m.path), 1200).ok().filter(|_| m.decode.turn == 0);
    pn_media::at_a_glance(l, i.as_ref().map(|i| (like, i)))
}
/// `white`: the white balance that it gets, where it is one of several.
fn stacked(p: &Project, c: &Ctx, f: &Plan1, white: Option<(f32, f32)>, done: &dyn Fn(f64, &str)) -> Result<Made> {
    let of = reference(p, f)?;
    let items: Vec<Arc<MediaItem>> = f.photos.iter().map(|x| item(p, x)).collect::<Result<_>>()?;
    let stops: Vec<Option<f64>> = items.iter().map(|m| sets::exposure(m)).collect();
    if f.kind == Kind::Hdr {
        // the curve of a camera lies between its JPEG and the light
        let bent = items.iter().find(|m| !m.is_raw_photo());
        ensure!(bent.is_none(), "'{}' is no camera RAW: how much light its values are is not known, and exposures of it cannot be added", bent.map_or("", |m| m.name.as_str()));
        ensure!(stops.iter().all(Option::is_some), "'{}' does not say how it was exposed (time, aperture, ISO)", items[stops.iter().position(Option::is_none).unwrap_or(0)].name);
    }
    let gain = |i: usize| (stops[of].unwrap_or(0.0) - stops[i].unwrap_or(0.0)).exp2() as f32;
    // from the middle to the darkest, then to the brightest: each is compared with one that is like it
    let mut order: Vec<usize> = (0..items.len()).filter(|i| *i != of).collect();
    order.sort_by(|x, y| { let k = |i: &usize| { let g = gain(*i).log2(); (g < -0.01, (g.abs() * 100.0) as i64, i.abs_diff(of)) }; k(x).cmp(&k(y)) });
    done(0.0, "developing");
    let first = light(&items[of], white, true)?;
    let mut job = stack::Job::new(&first);
    let (mut rows, mut out) = (vec![], vec![]);
    for (n, i) in order.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled; nothing was made");
        done((n + 1) as f64 / (items.len() + 1) as f64, &items[*i].name);
        let l = light(&items[*i], Some((first.kelvin, first.tint)), true)?;
        match job.add(&l, gain(*i)) {
            Ok(t) => rows.push(json!({"clip": cid(f.photos[*i].1.id), "stops": round(-t.gain.log2() as f64, 2), "moved_pixels": round(t.moved, 1), "left_out": round(t.added.moved as f64, 3)})),
            Err(e) => out.push(json!({"clip": cid(f.photos[*i].1.id), "why": e})),
        }
    }
    ensure!(!rows.is_empty(), "none of these photos shows what '{}' shows: nothing was merged", items[of].name);
    let lost = job.lost();
    let light = job.light();
    let preview = shown(&light, &items[of], &first);
    let mut told = json!({"laid_on": cid(f.photos[of].1.id), "photos": rows});
    if !out.is_empty() {
        told["not_merged"] = json!(out)
    }
    if lost > 0.0005 {
        told["full_in_all"] = json!(round(lost as f64, 4))
    }
    Ok(Made { light, of, told, preview })
}
/// How bright a photo is made to be like another one: of camera RAW its exposure says it.
fn gains(items: &[Arc<MediaItem>], of: usize) -> Vec<f32> {
    let e: Vec<Option<f64>> = items.iter().map(|m| sets::exposure(m).filter(|_| m.is_raw_photo())).collect();
    e.iter().map(|x| x.zip(e[of]).map_or(1.0, |(x, o)| (o - x).exp2() as f32)).collect()
}
fn focused(p: &Project, c: &Ctx, f: &Plan1, done: &dyn Fn(f64, &str)) -> Result<Made> {
    let items: Vec<Arc<MediaItem>> = f.photos.iter().map(|x| item(p, x)).collect::<Result<_>>()?;
    let gain = gains(&items, 0);
    done(0.0, &items[0].name);
    let first = light(&items[0], None, false)?;
    let white = (first.kelvin, first.tint);
    let like = first.clone();
    let mut job = focus::Focus::new(first);
    let (mut rows, mut out) = (vec![], vec![]);
    for (i, m) in items.iter().enumerate().skip(1) {
        ensure!(!(c.cancelled)(), "cancelled; nothing was made");
        done(i as f64 / items.len() as f64, &m.name);
        match job.add(&light(m, Some(white), false)?, gain[i]) {
            Ok(t) => rows.push(json!({"clip": cid(f.photos[i].1.id), "taken": round(t.taken as f64, 3), "larger": round(t.scale, 4)})),
            Err(e) => out.push(json!({"clip": cid(f.photos[i].1.id), "why": e})),
        }
    }
    ensure!(!rows.is_empty(), "none of these photos shows what '{}' shows: nothing was merged", items[0].name);
    let light = job.light();
    let preview = shown(&light, &items[0], &like);
    let mut told = json!({"laid_on": cid(f.photos[0].1.id), "photos": rows});
    if !out.is_empty() {
        told["not_merged"] = json!(out)
    }
    Ok(Made { light, of: 0, told, preview })
}
/// Lines of stars, a long exposure, a place without people.
fn of_many(p: &Project, c: &Ctx, f: &Plan1, way: many::Way, done: &dyn Fn(f64, &str)) -> Result<Made> {
    let items: Vec<Arc<MediaItem>> = f.photos.iter().map(|x| item(p, x)).collect::<Result<_>>()?;
    ensure!(way != many::Way::Often || items.len() > 2, "it takes three photos to tell who walked through them");
    let of = reference(p, f)?;
    let gain = gains(&items, of);
    done(0.0, &items[of].name);
    let first = light(&items[of], None, true)?;
    let white = (first.kelvin, first.tint);
    let like = first.clone();
    let mut job = many::Many::new(way, first);
    let (mut rows, mut out) = (vec![], vec![]);
    for (n, (i, m)) in items.iter().enumerate().filter(|x| x.0 != of).enumerate() {
        ensure!(!(c.cancelled)(), "cancelled; nothing was made");
        done((n + 1) as f64 / items.len() as f64, &m.name);
        match job.add(&light(m, Some(white), true)?, gain[i]) {
            Ok(t) => rows.push(json!({"clip": cid(f.photos[i].1.id), "stops": round(-t.gain.log2() as f64, 2), "moved_pixels": round(t.moved, 1)})),
            Err(e) => out.push(json!({"clip": cid(f.photos[i].1.id), "why": e})),
        }
    }
    ensure!(!rows.is_empty(), "none of these photos shows what '{}' shows: nothing was merged", items[of].name);
    let light = job.light();
    let preview = shown(&light, &items[of], &like);
    let mut told = json!({"laid_on": cid(f.photos[of].1.id), "photos": rows});
    if !out.is_empty() {
        told["not_merged"] = json!(out)
    }
    Ok(Made { light, of, told, preview })
}
/// Photographs that are held in memory until they are laid into the panorama take no more than this; others are developed twice.
const HELD: usize = 5 << 30;
fn wide(p: &Project, c: &Ctx, a: &Args, f: &Plan1, done: &dyn Fn(f64, &str)) -> Result<Made> {
    let projection = a.str("projection").map(|v| pano::Projection::of(v).with_context(|| format!("projection '{v}' is none of {}", PROJECTIONS.join(", ")))).transpose()?;
    let edges = a.str("edges").map_or(Some(pano::Edges::Crop), pano::Edges::of).with_context(|| format!("edges is one of {}", EDGES.join(", ")))?;
    let of = reference(p, f)?;
    // the photo of each view that the other exposures of it are laid on
    let views: Vec<Plan1> = f.photos.chunks(f.each).map(|v| Plan1::new(v.to_vec(), Kind::Hdr, 1)).collect();
    let heads: Vec<usize> = views.iter().map(|v| if f.each > 1 { reference(p, v) } else { Ok(0) }).collect::<Result<_>>()?;
    let items: Vec<Arc<MediaItem>> = views.iter().zip(&heads).map(|(v, h)| item(p, &v.photos[*h])).collect::<Result<_>>()?;
    let (me, n) = (of / f.each, views.len());
    let gain = gains(&items, me);
    let white = { let k = pn_media::light(std::path::Path::new(&items[me].path), &Develop { reduce: 16, ..Default::default() }).with_context(|| format!("'{}'", items[me].name))?; (k.kelvin, k.tint) };
    let one = |i: usize, at: f64| -> Result<Light> {
        ensure!(!(c.cancelled)(), "cancelled; nothing was made");
        done(at, &items[i].name);
        if f.each > 1 { Ok(stacked(p, c, &views[i], Some(white), &|_, _| {})?.light) } else { light(&items[i], Some(white), false) }
    };
    let (mut small, mut held, mut size): (Vec<pano::Small>, Vec<Option<Light>>, usize) = Default::default();
    for i in 0..n {
        let l = one(i, i as f64 * 0.6 / n as f64)?;
        small.push(pano::Small::of(&l));
        size += l.px.len() * 6;
        held.push((size <= HELD).then_some(l))
    }
    // (of the longer side; a photo that stands upright is as wide as its shorter one)
    let (tall, across) = held.iter().flatten().next().map_or((1, 1), |l| (l.w.max(l.h), l.w));
    let focal = pn_media::focal(std::path::Path::new(&items[me].path)).map(|f| f * tall as f64 / across as f64);
    let cameras = pano::cameras(&small, &gain, focal).map_err(|e| anyhow!("{e}: no panorama was made"))?;
    let out: Vec<String> = (0..n).filter(|i| cameras.turns[*i].is_none()).flat_map(|i| views[i].photos.iter().map(|x| cid(x.1.id))).collect();
    let (focal, off) = (cameras.focal, cameras.left);
    let mut job = pano::Pano::new(&small, &gain, cameras, projection, edges).map_err(|e| anyhow!("{e}"))?;
    let mut like = None;
    for i in 0..n {
        let l = match held[i].take() {
            Some(l) => l,
            None => one(i, 0.6 + i as f64 * 0.4 / n as f64)?,
        };
        done(0.6 + i as f64 * 0.4 / n as f64, &items[i].name);
        job.add(i, &l, gain[i]);
        if i == me {
            like = Some(l)
        }
    }
    let like = like.context("no photo")?;
    let light = job.light(&like);
    let preview = shown(&light, &items[me], &like);
    let mut told = json!({"projection": job.projection.id(), "edges": EDGES[[pano::Edges::Crop, pano::Edges::Fill, pano::Edges::Leave].iter().position(|e| *e == edges).unwrap_or(0)],
        "degrees": [round(job.wide, 1), round(job.high, 1)], "focal_mm_of_full_frame": round(focal * 36.0, 1), "pixels_off": round(off, 2), "views": n});
    if job.reduced > 1.0 {
        told["smaller_than_the_photos"] = json!(round(job.reduced, 2))
    }
    if !out.is_empty() {
        told["not_merged"] = json!(out)
    }
    Ok(Made { light, of, told, preview })
}
pub(super) fn merge(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let found = plan(&p0, c, a)?;
    let pano = found.iter().any(|f| matches!(f.kind, Kind::Panorama | Kind::HdrPanorama));
    ensure!(pano || a.get("projection").is_none() && a.get("edges").is_none(), "projection and edges are of panoramas");
    each(app, c, a, &p0, &found, "Merge photos", &|f, done| match f.kind {
        Kind::Hdr | Kind::Noise => stacked(&p0, c, f, None, done),
        Kind::Focus => focused(&p0, c, f, done),
        Kind::Trails => of_many(&p0, c, f, many::Way::Brightest, done),
        Kind::Long => of_many(&p0, c, f, many::Way::Mean, done),
        Kind::Empty => of_many(&p0, c, f, many::Way::Often, done),
        Kind::Panorama | Kind::HdrPanorama => wide(&p0, c, a, f, done),
    })
}
/// Says how much of something is done, and what is looked at.
pub(super) type Told<'a> = &'a dyn Fn(f64, &str);
/// Makes a file of each, and puts it at the head of the set that it is made of.
pub(super) fn each(app: &App, c: &Ctx, a: &Args, p0: &Project, found: &[Plan1], label: &str, make: &dyn Fn(&Plan1, Told) -> Result<Made>) -> Result<Out> {
    let what = |f: &Plan1| match f.end { "NR" => "denoise", "2x" => "enlarge", _ => f.kind.id() };
    if app.rehearsing(a) {
        let rows: Vec<Value> = found.iter().map(|f| json!({"kind": what(f), "photos": f.photos.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>()})).collect();
        return Ok(json!({"dry_run": true, "merges": rows}).into());
    }
    let mut taken = std::collections::HashSet::new();
    let names: Vec<PathBuf> = found.iter().map(|f| name(p0, a, f, &mut taken)).collect::<Result<_>>()?;
    for f in &names {
        crate::files::may_put(app, a, f)?
    }
    let mut rows = vec![];
    let mut last = json!({});
    for (n, (f, file)) in found.iter().zip(&names).enumerate() {
        let done = |x: f64, what: &str| (c.progress)((n as f64 + x * 0.9) / found.len() as f64, what);
        let m = make(f, &done)?;
        ensure!(!(c.cancelled)(), "cancelled; {n} of {} were made", found.len());
        done(1.0, "writing");
        let like = item(p0, &f.photos[m.of])?;
        let says = pn_media::says(std::path::Path::new(&like.path)).unwrap_or_default();
        let size = [m.light.w, m.light.h];
        let new = !file.exists();
        let picture = stays(f, &like);
        if picture {
            let said = pn_media::Said { from: Some(PathBuf::from(&like.path)), place: true, ..Default::default() };
            let b = pn_media::encode_said(codes(&m.light, &like.info.color_space), pn_media::ImageFormat::Tiff16, 1.0, Some(&said), None)?;
            crate::makers::made_of(p0, f.photos.iter().map(|x| &*x.1), || crate::files::put_by(app, a, file, |write| write(&b)))?
        } else {
            let d = Dng { says, what: format!("{} of {} photos", f.end, f.photos.len()), preview: Some(m.preview) };
            crate::makers::made_of(p0, f.photos.iter().map(|x| &*x.1), || crate::files::put_by(app, a, file, |write| pn_media::dng_to(&m.light, &d, write)))?
        }
        // (one of a hundred megapixels is a gigabyte, and the new photo is developed next)
        drop(m.light);
        names::note(p0, &f.photos[reference(p0, f)?], file);
        crate::files::remember(app, file);
        // (what was made of finished pictures begins as they look: nobody developed them)
        let there = pn_engine::import::item(file).with_context(|| format!("{} cannot be read again", file.display())).and_then(|mut i| {
            if picture {
                i.color_space_override = like.color_space_override.clone()
            }
            let begins = if picture || like.is_raw_photo() { None } else { as_before(app, p0, f, m.of, &i) };
            app.mutate(a, label, |p| {
                let made = put(p, f, m.of, i.clone())?;
                if let Some(e) = &begins {
                    sets::labelled(p, f.photos[m.of].0.id, made.0, sets::START, |n| e.like.put(n))?
                }
                Ok(made)
            })
        });
        // (what is in no album is nobody's photo)
        let (made, info) = there.inspect_err(|_| if new { let _ = std::fs::remove_file(file); })?;
        parts::find(app, c, &[(f.photos[m.of].0.id, made.0)]);
        let mut o = json!({"kind": what(f), "clip": cid(made.0), "media": mid(made.1), "group": format!("group:{}", made.2), "path": file, "size": size});
        o.as_object_mut().into_iter().for_each(|o| o.extend(m.told.as_object().cloned().unwrap_or_default()));
        crate::partial::tell(&o);
        rows.push(o);
        last = info
    }
    Ok(with(last, json!({"merged": rows})).into())
}
/// What makes a new photo look like the picture in its file.
fn as_before(app: &App, p0: &Project, f: &Plan1, of: usize, new: &MediaItem) -> Option<like::Fitted> {
    let mut p = p0.clone();
    let made = put(&mut p, f, of, new.clone()).ok()?;
    let s = p.seq(f.photos[of].0.id)?.clone();
    let x = (s.clone(), s.video.iter().flat_map(|t| &t.clips).find(|c| c.id == made.0)?.clone());
    let m = p.media.get(&made.1)?.clone();
    sets::begins(app, &p, &x, &m).map_err(|e| logw!("photo", "{e:#}")).ok()
}
/// Beside the photo that the others agree with, or in `folder`.
fn name(p: &Project, a: &Args, f: &Plan1, taken: &mut std::collections::HashSet<PathBuf>) -> Result<PathBuf> {
    let x = &f.photos[reference(p, f)?];
    let m = item(p, x)?;
    let path = PathBuf::from(&m.path);
    let dir = match a.str("folder") {
        Some(d) => abs_path(d),
        None => path.parent().context("the photo is in no folder")?.to_path_buf(),
    };
    ensure!(dir.is_dir(), "there is no folder {}", dir.display());
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // (what is replaced was made of this photo, and not of another one of its name)
    let again = a.bool("overwrite") == Some(true);
    let kind = if stays(f, &m) { "tif" } else { "dng" };
    let free = |f: &PathBuf| !taken.contains(f) && (!f.exists() || again && !names::of_another(p, x, f));
    let f = (1..1000).map(|n| dir.join(if n == 1 { format!("{stem}-{}.{kind}", f.end) } else { format!("{stem}-{}-{n}.{kind}", f.end) })).find(free).context("no free name")?;
    taken.insert(f.clone());
    Ok(f)
}
/// The new photo at the head of its set: the photos that it is made of, and the light and colour that they have.
fn put(p: &mut Project, f: &Plan1, of: usize, new: MediaItem) -> Result<(Id, Id, Id)> {
    let (s, like) = &f.photos[of];
    let album = s.id;
    let old = p.media.get(&like.media).cloned().with_context(|| format!("media:{}", like.media))?;
    let path = new.path.clone();
    let media = match p.media.values().find(|m| m.path == path).map(|m| m.id) {
        // (it was merged again)
        Some(m) => m,
        None => {
            let id = p.new_id();
            let m = MediaItem { id, bin: old.bin, keywords: old.keywords.clone(), ..new };
            p.media.insert(id, Arc::new(m));
            id
        }
    };
    let s = p.seq(album).cloned().context("album")?;
    let ids: Vec<Id> = f.photos.iter().map(|x| x.1.id).collect();
    let set: Vec<&ClipRef> = s.video.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id) || like.group != 0 && c.group == like.group).collect();
    let at = set.iter().map(|c| c.start).min().context("the photos are not in the album any more")?;
    let track = s.video.iter().find(|t| t.clips.iter().any(|c| c.id == like.id)).map(|t| t.id);
    let spec = ed::SourceSpec { media, src_in: Some(Time::ZERO), src_out: Some(LONG), want_audio: false, ..Default::default() };
    let before: std::collections::HashSet<Id> = s.video.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
    ed::place(p, album, &spec, ed::PlaceMode::Insert, at, track, None, None)?;
    let clip = p.seq(album).and_then(|s| s.video.iter().flat_map(|t| &t.clips).find(|c| !before.contains(&c.id)).map(|c| c.id)).context("nothing was placed")?;
    let same = !matches!(f.kind, Kind::Panorama | Kind::HdrPanorama);
    copy::like(p, album, like.id, clip, same)?;
    let group = if like.group != 0 {
        if same {
            copy::paint_too(p, like.group, like.media, media)
        }
        ed::group_clips(p, album, &[clip], Some(like.group), "")?
    } else {
        let free: Vec<Id> = p.seq(album).into_iter().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).filter(|c| ids.contains(&c.id) && c.group == 0).map(|c| c.id).chain([clip]).collect();
        let g = ed::group_clips(p, album, &free, None, "")?;
        sets::shared(p, g)?;
        g
    };
    Ok((clip, media, group))
}
