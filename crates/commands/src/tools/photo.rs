//! `photo`: photographs in albums, developed by the same nodes as film, at the size of their files, and written with what is to be known of them.
//!
//! An album is a timeline of photographs (`Sequence::album`): one clip each, so that grades, versions, stills, the lightbox and undo are those of films.
use super::*;
use pn_engine::query::{Around, Query};
use pn_media::{ImageFormat, Said};
use pn_model::edit as ed;
use pn_model::schemas::{self, cv};
use pn_render::{Plan, Quality, RenderOpts};
use std::path::PathBuf;

const FORMATS: &[&str] = &["jpeg", "png", "png8", "tiff", "tiff8", "heic", "exr"];
/// Shapes of a crop. The ones that stand upright are those of a photograph that does.
const SHAPES: &[(&str, f64)] = &[("1:1", 1.0), ("5:4", 1.25), ("4:3", 4.0 / 3.0), ("7:5", 1.4), ("3:2", 1.5), ("16:10", 1.6), ("16:9", 16.0 / 9.0), ("2:1", 2.0), ("2.39:1", 2.39)];

pub(super) fn tools() -> Vec<ToolDef> {
    vec![D { name: "photo", title: "Photos", zh: "照片", core: false, ro: false, destr: false, idem: false, ops: &["album", "list", "get", "edit", "tag", "export"],
        desc: "Photographs. op=album(name | album, ids, take_out?, size?) makes an album of photos (media:7), adds to one, or takes photos out of it; an album is a timeline in which every photo is a clip: grade, grade_node, still, frame_sheet(op=lightbox, timeline) work on it as on film, at the size of the file ; list(album?, text?, limit?) photos of an album, or of the pool, by the search of the pool (rating:>=3 label:orange cam:zf keyword) ; get(ids) ; edit(ids, values) of photos of an album (clip:12, or media:7 where an album has it): crop [x, y, width, height] in shares of the photo, aspect (1:1, 4:3, 3:2, 16:9, ..., original: the largest crop of that shape in the middle of what is there), straighten (degrees clockwise, -45 to 45, the crop stays inside), flip_h, flip_v, turn (0, 90, 180, 270 clockwise, of the file), raw_* (development of camera RAW), and every parameter of a node (exposure, temp, tint, contrast, saturation, shadows, highlights, ...) of the first corrector ; tag(ids, rating?, color? (label), flags?, add?, remove?, notes?) ; export(ids | album, folder, format jpeg|png|tiff|heic|exr, within {long|short|width|height|percent|megapixels}, quality?, space?, name?: {name} {n} {date} {rating} {camera}, metadata all|camera|none, location?, artist?, copyright?, overwrite?) writes each at the size of its file or smaller, with its rating and keywords.",
        schema: || obj(json!({"name": st("album: of a new one; export: names of the files, e.g. {name}_{n}."), "album": st("timeline:<id> or the name of an album."), "ids": strs("media:7 or clip:12."), "take_out": boolean("album: the photos are taken out of it."), "remove": strs("tag: keywords that go."), "size": nums("album: width and height of its frame."), "within": free("export: no larger than {long: 2048}, {short}, {width, height}, {percent} or {megapixels}."), "values": free("edit: crop, aspect, straighten, flip_h, flip_v, turn, raw_*, parameters of a node."), "text": st("Search."), "limit": int("At most so many (default 200)."), "rating": int("-1 (rejected) to 5."), "color": st("tag: label colour."), "flags": strs("Colours."), "add": strs("tag: keywords that come."), "notes": st("tag: what is written below it."), "folder": st("export: where they go."), "format": en(FORMATS, "export (default jpeg)."), "quality": num("export: 0..1 (default 0.92)."), "space": st("export: colour space (srgb, display-p3, adobe-rgb, ...; default that of the project)."), "metadata": en(&["all", "camera", "none"], "export (default all)."), "location": boolean("export: where it was taken goes along (default false)."), "artist": st("export: who made them."), "copyright": st("export."), "overwrite": boolean("export: replace files that are there.")})), run }.into()]
}
/// How the names of files of a format end.
pub(crate) fn ending(format: &str) -> &str {
    match format {
        "jpeg" => "jpg",
        "png8" => "png",
        "tiff" | "tiff8" => "tif",
        o => o,
    }
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "album" => album(app, a),
        "list" => list(app, a),
        "get" => get(app, a),
        "edit" => edit(app, a),
        "tag" => tag(app, a),
        _ => export(app, c, a),
    }
}
fn still(p: &Project, id: Id) -> Result<std::sync::Arc<MediaItem>> {
    let m = p.media.get(&id).with_context(|| format!("media:{id} is not in this project"))?;
    ensure!(m.info.is_still(), "'{}' (media:{id}) is no photo", m.name);
    Ok(m.clone())
}
fn albums(p: &Project) -> impl Iterator<Item = &SequenceRef> {
    p.sequences.values().filter(|s| s.album)
}
fn named(p: &Project, a: &Args) -> Result<Option<SequenceRef>> {
    let Some(v) = a.str("album") else { return Ok(None) };
    let id = v.strip_prefix("timeline:").unwrap_or(v).parse::<Id>().ok();
    let found: Vec<&SequenceRef> = albums(p).filter(|s| Some(s.id) == id || s.name == v).collect();
    match found[..] {
        [s] => Ok(Some(s.clone())),
        [] => {
            let all: Vec<String> = albums(p).map(|s| format!("'{}' (timeline:{})", s.name, s.id)).collect();
            bail!("there is no album '{v}'. {}", if all.is_empty() { "None was made yet: photo(op=album, name, ids)".into() } else { format!("Albums: {}", all.join(", ")) })
        }
        _ => bail!("{} albums are named '{v}'; name one by its id", found.len()),
    }
}
fn round(v: f64, n: i32) -> f64 {
    let k = 10f64.powi(n);
    (v * k).round() / k
}
/// A photo of an album: the album, the clip.
type Photo = (SequenceRef, ClipRef);
/// The photos of an album: its stills. What lies above one of them (a watermark, a title, an adjustment) is seen with it and is none by itself.
fn of_album(p: &Project, s: &Sequence) -> Vec<ClipRef> {
    let still = |c: &&ClipRef| c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| m.info.is_still());
    let mut out: Vec<ClipRef> = vec![];
    for t in &s.video {
        let here: Vec<ClipRef> = t.clips.iter().filter(still).filter(|c| !out.iter().any(|o| o.start < c.end() && c.start < o.end())).cloned().collect();
        out.extend(here)
    }
    out.sort_by_key(|c| c.start);
    out
}
/// When an album shows a photo: in its middle, as the lightbox has it (a fade or a transition at its ends is none of its look).
fn moment(s: &Sequence, c: &Clip) -> Time {
    crate::tiles::middle(s, c)
}
fn photos(p: &Project, a: &Args) -> Result<Vec<Photo>> {
    let of = named(p, a)?;
    let mut out: Vec<Photo> = vec![];
    if a.get("ids").is_none() {
        let s = of.context("ids or album is required")?;
        return Ok(of_album(p, &s).into_iter().map(|c| (s.clone(), c)).collect());
    }
    let all = || albums(p).filter(|s| of.as_ref().is_none_or(|o| o.id == s.id));
    for v in a.strings("ids") {
        let (kind, n) = v.split_once(':').unwrap_or(("media", v.as_str()));
        let n: Id = n.parse().ok().with_context(|| format!("ids: '{v}' is no photo (media:7, clip:12)"))?;
        let hit: Vec<Photo> = all().flat_map(|s| s.video.iter().flat_map(|t| &t.clips).map(move |c| (s.clone(), c.clone()))).filter(|(_, c)| if kind == "clip" { c.id == n } else { c.media == n }).collect();
        match hit.len() {
            1 => {
                ensure!(p.media.get(&hit[0].1.media).is_some_and(|m| m.info.is_still()), "{v} '{}' is no photo", hit[0].1.name);
                out.extend(hit)
            }
            0 if kind == "clip" => bail!("clip:{n} is in no album"),
            0 => bail!("media:{n} is in no album: photo(op=album, name, ids) makes one"),
            _ => bail!("media:{n} is in {} albums: name one with album, or the clip ({})", hit.len(), hit.iter().map(|h| cid(h.1.id)).collect::<Vec<_>>().join(", ")),
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ albums
/// How long a photo lies in its album.
const LONG: Time = Time::SECOND;
fn album(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let there = named(&p0, a)?;
    ensure!(there.is_some() || a.str("name").is_some_and(|n| !n.trim().is_empty()), "name (of a new album) or album is required");
    let take = a.bool("take_out") == Some(true);
    if let (Some(s), true) = (&there, take) {
        let gone = photos(&p0, a)?;
        ensure!(a.get("ids").is_some(), "ids: which photos are taken out (timeline(op=delete) takes the album itself)");
        let (_, info) = app.mutate(a, "Take photos out", |p| {
            // (what lies above those behind it goes with them)
            let ids: Vec<Id> = gone.iter().map(|g| g.1.id).collect();
            ed::remove_clips(p, s.id, &ids, true, false)
        })?;
        return Ok(with(info, json!({"album": format!("timeline:{}", s.id), "removed": gone.len()})).into());
    }
    let ids: Vec<Id> = a.ids("ids", "media")?;
    ensure!(there.is_some() || !ids.is_empty() || a.get("ids").is_none(), "ids is an empty list");
    let items: Vec<_> = ids.iter().map(|i| still(&p0, *i)).collect::<Result<_>>()?;
    let has = |s: &SequenceRef, m: Id| s.video.iter().flat_map(|t| &t.clips).any(|c| c.media == m);
    let mut seen = std::collections::HashSet::new();
    let new: Vec<_> = items.iter().filter(|m| seen.insert(m.id) && there.as_ref().is_none_or(|s| !has(s, m.id))).cloned().collect();
    let size = frame(a, &items)?;
    let (id, info) = app.mutate(a, if there.is_some() { "Add to album" } else { "New album" }, |p| {
        let id = match &there {
            Some(s) => {
                // what is in it follows the size, as everywhere
                if let (Some((w, h)), true) = (size, a.get("size").is_some()) {
                    ed::resize(p, s.id, w, h)?
                }
                s.id
            }
            None => {
                let (id, track) = (p.new_id(), p.new_id());
                let (w, h) = size.unwrap_or((3240, 2160));
                let t = Track { id: track, kind: TrackKind::Video, name: String::new(), ..Default::default() };
                let s = Sequence { id, name: a.str("name").unwrap_or("").trim().into(), rate: p.default_rate, width: w, height: h, album: true, video: vec![std::sync::Arc::new(t)], ..Default::default() };
                p.sequences.insert(id, std::sync::Arc::new(s));
                id
            }
        };
        for m in &new {
            let at = p.seq(id).map_or(Time::ZERO, |s| s.duration());
            let spec = ed::SourceSpec { media: m.id, src_in: Some(Time::ZERO), src_out: Some(LONG), want_audio: false, ..Default::default() };
            let track = p.seq(id).and_then(|s| s.video.first()).map(|t| t.id);
            ed::place(p, id, &spec, ed::PlaceMode::Append, at, track, None, None)?;
        }
        Ok(id)
    })?;
    let p = app.project();
    // (rehearsed, there is none yet)
    let Some(s) = p.seq(id).cloned() else { return Ok(with(info, json!({"album": format!("timeline:{id}"), "photos": new.len()})).into()) };
    let clips: Vec<Value> = s.video.iter().flat_map(|t| &t.clips).filter(|c| new.iter().any(|m| m.id == c.media)).map(|c| json!({"clip": cid(c.id), "media": mid(c.media)})).collect();
    Ok(with(info, json!({"album": format!("timeline:{id}"), "name": s.name, "size": [s.width, s.height], "photos": of_album(&p, &s).len(), "added": clips, "were_there": items.len() - new.len()})).into())
}
/// The frame of an album: the shape that all of its photos have, or a square for upright and lying ones; 2160 lines.
fn frame(a: &Args, items: &[std::sync::Arc<MediaItem>]) -> Result<Option<(u32, u32)>> {
    if a.get("size").is_some() {
        let v: Vec<f64> = a.list("size").iter().filter_map(Value::as_f64).collect();
        ensure!(v.len() == 2 && v.iter().all(|x| (16.0..=16384.0).contains(x)), "size: [width, height] of the frame of the album, 16 to 16384");
        return Ok(Some((v[0] as u32, v[1] as u32)));
    }
    let shapes: Vec<(u32, u32)> = items.iter().filter_map(|m| m.info.video.first()).map(|v| (v.width, v.height)).filter(|s| s.0 > 0 && s.1 > 0).collect();
    let Some(first) = shapes.first() else { return Ok(None) };
    let of = |s: &(u32, u32)| s.0 as f64 / s.1 as f64;
    if shapes.iter().all(|s| (of(s) / of(first) - 1.0).abs() < 0.005) {
        // as its pixels have it, so that one of them is a whole number of those of the frame
        let k = (2160.0 / first.1.min(first.0) as f64).min(1.0);
        let even = |x: u32| (((x as f64 * k) / 2.0).round() as u32 * 2).max(16);
        return Ok(Some((even(first.0), even(first.1))));
    }
    Ok(Some((2160, 2160)))
}
fn about(p: &Project, m: &MediaItem) -> Value {
    let v = m.info.video.first();
    let mut o = json!({"media": mid(m.id), "name": m.name, "rating": m.rating, "label": m.label, "keywords": m.keywords, "size": v.map(|v| json!([v.width, v.height]))});
    for (k, f) in [("date", "date"), ("camera", "camera.model"), ("lens", "lens")] {
        if let Some(x) = m.info.meta.get(f) {
            o[k] = json!(x)
        }
    }
    let of: Vec<Value> = albums(p).flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| c.media == m.id).map(move |c| json!({"album": format!("timeline:{}", s.id), "name": s.name, "clip": cid(c.id)}))).collect();
    if !of.is_empty() {
        o["in"] = json!(of)
    }
    o
}
fn list(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let q = Query::parse(a.str("text").unwrap_or(""));
    let used = pn_model::use_counts(&p);
    let bins: std::collections::HashMap<Id, &str> = p.bins.iter().map(|b| (b.id, b.name.as_str())).collect();
    let around = |m: &MediaItem| Around { used: used.get(&m.id).copied().unwrap_or(0) as usize, bin: bins.get(&m.bin).copied().unwrap_or(""), offline: m.offline, ..Default::default() };
    let most = a.i64("limit").unwrap_or(200) as usize;
    let of = named(&p, a)?;
    let ids: Vec<Id> = match &of {
        Some(s) => of_album(&p, s).iter().map(|c| c.media).collect(),
        None => p.media.values().filter(|m| m.info.is_still()).map(|m| m.id).collect(),
    };
    let hit: Vec<&std::sync::Arc<MediaItem>> = ids.iter().filter_map(|i| p.media.get(i)).filter(|m| q.is_empty() || q.matches(m, &around(m))).collect();
    let rows: Vec<Value> = hit.iter().take(most).map(|m| about(&p, m)).collect();
    let all: Vec<Value> = albums(&p).map(|s| json!({"album": format!("timeline:{}", s.id), "name": s.name, "photos": of_album(&p, s).len()})).collect();
    Ok(json!({"photos": rows, "found": hit.len(), "of": ids.len(), "albums": all}).into())
}
fn get(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let rows: Vec<Value> = photos(&p, a)?
        .iter()
        .map(|(s, c)| {
            let m = p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
            let mut o = about(&p, m);
            let l = Lies::of(s, c, m);
            o["clip"] = json!(cid(c.id));
            o["crop"] = json!(l.crop.map(|x| round(x, 5)));
            o["straighten"] = json!(round(l.turn, 3));
            o["flip_h"] = json!(l.flip.0);
            o["flip_v"] = json!(l.flip.1);
            o["exported_at"] = json!(l.pixels());
            o["graded"] = json!(crate::strip::graded(c));
            Ok(o)
        })
        .collect::<Result<_>>()?;
    Ok(json!({"photos": rows}).into())
}

// ------------------------------------------------------------------ where a photo lies
/// How a photo lies in the frame of its album, and what of it is left.
struct Lies {
    /// Size of the photo in pixels, and of one of them in the frame (they are square, unless the photo is stretched).
    size: (f64, f64),
    scale: (f64, f64),
    frame: (f64, f64),
    /// What is left, in shares of the photo that is not turned.
    crop: [f64; 4],
    /// Degrees clockwise.
    turn: f64,
    flip: (bool, bool),
}
impl Lies {
    fn of(s: &Sequence, c: &Clip, m: &MediaItem) -> Lies {
        let v = m.info.video.first();
        let size = v.map_or((1.0, 1.0), |v| (v.width.max(1) as f64, v.height.max(1) as f64));
        let frame = (s.width.max(1) as f64, s.height.max(1) as f64);
        let sc = schemas::clip_video();
        let t = c.local_time(moment(s, c));
        let (w, h) = pn_render::fitted(c, t, size.0, size.1, s);
        let cut = c.video.get(sc, cv::CROP, t).map(|x| x as f64);
        let flip = (c.video.b(sc, cv::FLIP_H, t), c.video.b(sc, cv::FLIP_V, t));
        // (a crop that does not stay is of the picture before it is mirrored)
        let mirrored = !c.video.b(sc, cv::CROP_STAYS, t);
        let [l, r, u, d] = cut;
        let (l, r) = if mirrored && flip.0 { (r, l) } else { (l, r) };
        let (u, d) = if mirrored && flip.1 { (d, u) } else { (u, d) };
        let crop = [l / w, u / h, 1.0 - (l + r) / w, 1.0 - (u + d) / h];
        Lies { size, scale: (w / size.0, h / size.1), frame, crop, turn: c.video.f(sc, cv::ROTATION, t) as f64, flip }
    }
    /// The frame of the album in pixels of the file: as many as lie evenly about the middle of the photo, so that each pixel of the file is one of it.
    fn whole(&self) -> (u32, u32) {
        let even = |frame: f64, scale: f64, n: f64| (n + 2.0 * ((frame / scale - n) * 0.5).round()).max(if n % 2.0 == 1.0 { 1.0 } else { 2.0 }) as u32;
        (even(self.frame.0, self.scale.0, self.size.0), even(self.frame.1, self.scale.1, self.size.1))
    }
    /// What is left of it in that frame: left, top, right, bottom (what lies beyond the frame is not seen).
    fn window(&self) -> [u32; 4] {
        let (w, h) = self.whole();
        let axis = |full: u32, n: f64, at: f64, len: f64| -> (u32, u32) {
            let a = (full as f64 - n) * 0.5 + (at * n).round();
            let b = a + (len * n).round().max(1.0);
            let a = a.clamp(0.0, full as f64 - 1.0);
            (a as u32, b.clamp(a + 1.0, full as f64) as u32)
        };
        let ((x0, x1), (y0, y1)) = (axis(w, self.size.0, self.crop[0], self.crop[2]), axis(h, self.size.1, self.crop[1], self.crop[3]));
        [x0, y0, x1, y1]
    }
    /// Pixels of the file that are left.
    fn pixels(&self) -> [u32; 2] {
        let [x0, y0, x1, y1] = self.window();
        [x1 - x0, y1 - y0]
    }
    /// The photo is turned on its side by so many quarters: what was left of it is what is left, wherever it lies now.
    fn turned(&self, quarters: u16) -> [f64; 4] {
        let [x, y, w, h] = self.crop;
        // (mirrored one way it turns the other way round)
        match if self.flip.0 != self.flip.1 { (4 - quarters % 4) % 4 } else { quarters % 4 } {
            1 => [1.0 - y - h, x, h, w],
            2 => [1.0 - x - w, 1.0 - y - h, w, h],
            3 => [y, 1.0 - x - w, h, w],
            _ => [x, y, w, h],
        }
    }
    /// Writes what is left of it.
    fn set_crop(&self, c: &mut Clip, r: [f64; 4]) -> Result<()> {
        let (sc, w, h) = (schemas::clip_video(), self.size.0 * self.scale.0, self.size.1 * self.scale.1);
        let cut = [r[0] * w, (1.0 - r[0] - r[2]) * w, r[1] * h, (1.0 - r[1] - r[3]) * h].map(|x| if x < 1e-4 { 0.0 } else { x as f32 });
        c.video.set(sc, "crop", cut, None)?;
        // it lies on the frame while the photo turns below it
        c.video.set_f(sc, "crop_stays", (cut != [0.0; 4]) as u8 as f32)
    }
    /// All of a rectangle lies on the photo that is turned about its middle.
    fn holds(&self, r: [f64; 4], turn: f64) -> bool {
        let (c, s) = (turn.to_radians().cos(), turn.to_radians().sin());
        let half = (self.size.0 * 0.5, self.size.1 * 0.5);
        [(r[0], r[1]), (r[0] + r[2], r[1]), (r[0], r[1] + r[3]), (r[0] + r[2], r[1] + r[3])].iter().all(|(x, y)| {
            let (u, v) = ((x - 0.5) * self.size.0, (y - 0.5) * self.size.1);
            // back to where it was before it was turned
            let (a, b) = (u * c + v * s, -u * s + v * c);
            a.abs() <= half.0 + 1e-3 && b.abs() <= half.1 + 1e-3
        })
    }
    /// The largest rectangle of a shape about a place that lies on it. `most`: no larger than that (shares of the width).
    fn largest(&self, shape: f64, turn: f64, about: (f64, f64)) -> [f64; 4] {
        let of = |w: f64| {
            let h = w * self.size.0 / shape / self.size.1;
            [about.0 - w * 0.5, about.1 - h * 0.5, w, h]
        };
        let inside = |r: [f64; 4]| r[0] >= -1e-9 && r[1] >= -1e-9 && r[0] + r[2] <= 1.0 + 1e-9 && r[1] + r[3] <= 1.0 + 1e-9 && self.holds(r, turn);
        let (mut lo, mut hi) = (0.0, 1.0);
        if inside(of(1.0)) {
            return of(1.0);
        }
        for _ in 0..40 {
            let m = (lo + hi) * 0.5;
            if inside(of(m)) { lo = m } else { hi = m }
        }
        // whole pixels, so that nothing is made up at its border
        let w = (lo * self.size.0 + 1e-6).floor().max(1.0) / self.size.0;
        of(w)
    }
}
/// A shape by its name: for a photo that stands upright it stands upright, unless it is said which way ("9:16").
fn shape(v: &str, l: &Lies) -> Result<f64> {
    let own = l.size.0 / l.size.1;
    if v == "original" {
        return Ok(own);
    }
    let (a, b) = v.split_once([':', '/', 'x']).with_context(|| format!("aspect: '{v}' is no shape: original, {}", SHAPES.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")))?;
    let n = |x: &str| x.trim().parse::<f64>().ok().filter(|x| *x > 0.0 && *x < 100.0);
    let (a, b) = (n(a).with_context(|| format!("aspect: '{v}' is no shape"))?, n(b).with_context(|| format!("aspect: '{v}' is no shape"))?);
    let k = a / b;
    Ok(if own < 1.0 && k > 1.0 && SHAPES.iter().any(|s| s.0 == v) { 1.0 / k } else { k })
}
fn edit(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    let v = a.get("values").and_then(Value::as_object).context("values is required: {exposure: 0.5, crop: [0, 0, 1, 1]}")?;
    ensure!(!v.is_empty(), "values is empty");
    let nodes = schemas::node();
    let geometry = ["crop", "aspect", "straighten", "flip_h", "flip_v", "turn"];
    for k in v.keys() {
        let known = geometry.contains(&k.as_str()) || decode::is_raw(k) || nodes.def(k).is_some();
        ensure!(known, "values: a photo has no '{k}'. Did you mean {}?", nearest(k, geometry.iter().copied().chain(nodes.defs.iter().map(|d| d.id))).join(", "));
    }
    let number = |k: &str| -> Result<Option<f64>> {
        match v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(x) => x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().parse().ok())).map(Some).with_context(|| format!("{k}: {x} is no number")),
        }
    };
    let turn = number("straighten")?;
    if let Some(t) = turn {
        ensure!((-45.0..=45.0).contains(&t), "straighten {t} is outside of -45..45 degrees; turn (0, 90, 180, 270) turns a photo on its side");
    }
    let side = number("turn")?;
    if let Some(t) = side {
        ensure!([0.0, 90.0, 180.0, 270.0].contains(&t), "turn {t}: 0, 90, 180 or 270 degrees clockwise")
    }
    let mut elsewhere: Vec<(Id, Id)> = vec![];
    let (_, info) = app.mutate(a, "Develop", |p| {
        elsewhere.clear();
        // the file itself lies on its side: wherever it is seen. What is left of it is the same part of it, in every album that has it
        if let Some(t) = side {
            let mut seen = std::collections::HashSet::new();
            for m in list.iter().map(|x| x.1.media).filter(|m| seen.insert(*m)) {
                let was = p.media.get(&m).cloned().with_context(|| format!("media:{m}"))?;
                p.media_mut(m)?.set_turn(t as u16);
                elsewhere.extend(crops_go(p, m, &was)?.into_iter().filter(|x| !list.iter().any(|l| (l.0.id, l.1.id) == *x)))
            }
        }
        for (s, c0) in &list {
            for (k, x) in v.iter().filter(|(k, _)| decode::is_raw(k)) {
                let m = p.media_mut(c0.media)?;
                crate::applies::check_media(m, k)?;
                decode::set_json(m, k, x)?
            }
            let m = p.media.get(&c0.media).cloned().with_context(|| format!("media:{}", c0.media))?;
            let sc = schemas::clip_video();
            let of = p.seq(s.id).cloned().context("album")?;
            let c = p.clip_mut(s.id, c0.id)?;
            let was = Lies::of(&of, c, &m);
            let angle = turn.unwrap_or(was.turn);
            let whole = |r: [f64; 4]| (r[2] - 1.0).abs() < 1e-6 && (r[3] - 1.0).abs() < 1e-6;
            let mut crop = None;
            if let Some(x) = v.get("crop") {
                let r: Vec<f64> = x.as_array().context("crop: [x, y, width, height] in shares of the photo")?.iter().filter_map(Value::as_f64).collect();
                let r: [f64; 4] = r.try_into().map_err(|_| anyhow!("crop: [x, y, width, height] in shares of the photo"))?;
                ensure!(r[2] > 0.0 && r[3] > 0.0 && r[0] >= -1e-9 && r[1] >= -1e-9 && r[0] + r[2] <= 1.0 + 1e-6 && r[1] + r[3] <= 1.0 + 1e-6, "crop {x} reaches beyond the photo: x, y, width and height are shares of it from its top left");
                ensure!(was.holds(r, angle), "crop {x}: a corner of it is not on '{}', which is turned by {angle} degrees; aspect finds the largest that is", m.name);
                crop = Some(r)
            }
            if let Some(x) = v.get("aspect") {
                ensure!(crop.is_none(), "crop or aspect, not both");
                let k = shape(x.as_str().context("aspect: a shape like 3:2, or original")?, &was)?;
                let about = if whole(was.crop) { (0.5, 0.5) } else { (was.crop[0] + was.crop[2] * 0.5, was.crop[1] + was.crop[3] * 0.5) };
                let about = if was.holds([about.0, about.1, 0.0, 0.0], angle) { about } else { (0.5, 0.5) };
                crop = Some(was.largest(k, angle, about))
            } else if crop.is_none() && (turn.is_some() || side.is_some()) {
                // what is left has no corners without a photo: of the shape it had, no larger than it was
                let r = was.crop;
                let k = r[2] * was.size.0 / (r[3] * was.size.1);
                let full = whole(r) || (was.turn != 0.0 && (was.largest(was.size.0 / was.size.1, was.turn, (0.5, 0.5))[2] - r[2]).abs() < 2.0 / was.size.0);
                let k = if full { was.size.0 / was.size.1 } else { k };
                let about = if full { (0.5, 0.5) } else { (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5) };
                let most = was.largest(k, angle, about);
                crop = Some(if !full && was.holds(r, angle) { r } else { most })
            }
            if let Some(r) = crop {
                was.set_crop(c, r)?
            }
            if let Some(t) = turn {
                c.video.set_f(sc, "rotation", t as f32)?
            }
            for k in ["flip_h", "flip_v"] {
                if let Some(x) = v.get(k) {
                    c.video.set_json(sc, k, x, None)?
                }
            }
            let own: Vec<(&String, &Value)> = v.iter().filter(|(k, _)| !geometry.contains(&k.as_str()) && !decode::is_raw(k)).collect();
            if !own.is_empty() {
                ed::mutate_grade(p, s.id, c0.id, |g| {
                    let n = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).context("the grade has no corrector")?;
                    for (k, x) in &own {
                        n.params.set_json(nodes, k, x, None)?
                    }
                    Ok(())
                })?;
            }
        }
        Ok(())
    })?;
    let p = app.project();
    let row = |s: Id, c: Id| {
        let s = p.seq(s)?;
        let c = s.clip(c)?;
        let l = Lies::of(s, c, p.media.get(&c.media)?);
        Some(json!({"clip": cid(c.id), "media": mid(c.media), "crop": l.crop.map(|x| round(x, 5)), "straighten": round(l.turn, 3), "exported_at": l.pixels()}))
    };
    let mut o = json!({"photos": list.iter().filter_map(|(s, c)| row(s.id, c.id)).collect::<Vec<_>>()});
    let others: Vec<Value> = elsewhere.iter().filter_map(|(s, c)| row(*s, *c)).collect();
    if !others.is_empty() {
        o["turned_in_other_albums"] = json!(others)
    }
    Ok(with(info, o).into())
}
/// The file of a photo was turned on its side: its crops in albums go with the part of it that they were on. Returns where it lies in albums (album, clip).
pub(super) fn crops_go(p: &mut Project, media: Id, was: &MediaItem) -> Result<Vec<(Id, Id)>> {
    let now = p.media.get(&media).cloned().with_context(|| format!("media:{media}"))?;
    let quarters = (now.decode.turn / 90 + 4 - was.decode.turn / 90 % 4) % 4;
    if quarters == 0 || !was.info.is_still() {
        return Ok(vec![]);
    }
    let mine: Vec<(SequenceRef, ClipRef)> = albums(p).flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media && c.media == media).map(|c| (s.clone(), c.clone()))).collect();
    let mut out = vec![];
    for (s, c) in mine {
        out.push((s.id, c.id));
        let l = Lies::of(&s, &c, was);
        if l.crop != [0.0, 0.0, 1.0, 1.0] {
            let r = l.turned(quarters);
            Lies::of(&s, &c, &now).set_crop(p.clip_mut(s.id, c.id)?, r)?
        }
    }
    Ok(out)
}
/// Media that are meant, photos of albums or of the pool.
fn media(p: &Project, a: &Args) -> Result<Vec<Id>> {
    let mut out: Vec<Id> = vec![];
    if a.get("ids").is_none() {
        out = photos(p, a)?.iter().map(|x| x.1.media).collect();
    }
    for v in a.strings("ids") {
        let id = match v.split_once(':') {
            Some(("clip", n)) => {
                let n: Id = n.parse().ok().with_context(|| format!("ids: '{v}'"))?;
                p.sequences.values().find_map(|s| s.clip(n)).map(|c| c.media).with_context(|| format!("{v} is not in this project"))?
            }
            _ => v.trim_start_matches("media:").parse().ok().with_context(|| format!("ids: '{v}' is no photo (media:7, clip:12)"))?,
        };
        still(p, id)?;
        if !out.contains(&id) {
            out.push(id)
        }
    }
    ensure!(!out.is_empty(), "ids (or album) is required");
    Ok(out)
}
fn tag(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let ids = media(&p0, a)?;
    let mut v = serde_json::Map::new();
    // (label is the name of the undo step)
    for (k, to) in [("rating", "rating"), ("color", "label"), ("notes", "notes"), ("flags", "flags")] {
        if let Some(x) = a.get(k) {
            v.insert(to.into(), x.clone());
        }
    }
    let (add, remove) = (a.strings("add"), a.strings("remove"));
    ensure!(!v.is_empty() || !add.is_empty() || !remove.is_empty(), "nothing to write: rating, color, flags, notes, add or remove (keywords)");
    let (_, info) = app.mutate(a, "Tag photos", |p| {
        for id in &ids {
            let m = p.media_mut(*id)?;
            for (k, x) in &v {
                super::media::set_one(m, k, x)?
            }
            m.keywords.retain(|k| !remove.contains(k));
            for k in add.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
                if !m.keywords.iter().any(|x| x == k) {
                    m.keywords.push(k.into())
                }
            }
        }
        Ok(())
    })?;
    let p = app.project();
    let rows: Vec<Value> = ids.iter().filter_map(|i| p.media.get(i)).map(|m| json!({"media": mid(m.id), "rating": m.rating, "label": m.label, "keywords": m.keywords})).collect();
    Ok(with(info, json!({"photos": rows})).into())
}

// ------------------------------------------------------------------ export
/// What a photo is made smaller to; never larger than it is.
fn sized(a: &Args, w: u32, h: u32) -> Result<(u32, u32)> {
    let Some(v) = a.get("within") else { return Ok((w, h)) };
    let o = v.as_object().context("within: {long: 2048}, {short}, {width, height}, {percent} or {megapixels}")?;
    let n = |k: &str| -> Result<Option<f64>> { o.get(k).map(|x| x.as_f64().filter(|x| *x > 0.0).with_context(|| format!("within.{k}: {x}"))).transpose() };
    if let Some(k) = o.keys().find(|k| !["long", "short", "width", "height", "percent", "megapixels"].contains(&k.as_str())) {
        bail!("within has no '{k}': long, short, width, height, percent, megapixels")
    }
    let (fw, fh) = (w as f64, h as f64);
    let mut k = f64::MAX;
    let mut take = |x: Option<f64>, of: f64| if let Some(x) = x { k = k.min(x / of) };
    take(n("long")?, fw.max(fh));
    take(n("short")?, fw.min(fh));
    take(n("width")?, fw);
    take(n("height")?, fh);
    take(n("percent")?, 100.0);
    if let Some(m) = n("megapixels")? {
        k = k.min((m * 1e6 / (fw * fh)).sqrt())
    }
    ensure!(k < f64::MAX, "within is empty: long, short, width, height, percent or megapixels");
    let k = k.min(1.0);
    Ok((((fw * k).round() as u32).max(1), ((fh * k).round() as u32).max(1)))
}
/// Smaller by the mean of what each pixel covers, in light.
fn smaller(i: &pn_media::Image, w: u32, h: u32) -> pn_media::Image {
    if (w, h) == (i.w, i.h) {
        return i.clone();
    }
    use rayon::prelude::*;
    let tf = pn_color::space(&i.color_space).tf;
    let light: Vec<[f32; 4]> = i.px.par_iter().map(|p| [tf.decode(p[0] as f64) as f32, tf.decode(p[1] as f64) as f32, tf.decode(p[2] as f64) as f32, p[3]]).collect();
    // how much of each pixel of a row lies in one that is made
    let cover = |n: u32, of: u32| -> Vec<Vec<(usize, f32)>> {
        let k = of as f64 / n as f64;
        (0..n)
            .map(|x| {
                let (a, b) = (x as f64 * k, (x + 1) as f64 * k);
                (a.floor() as usize..(b.ceil() as usize).min(of as usize)).map(|j| (j, (((j + 1) as f64).min(b) - (j as f64).max(a)) as f32 / k as f32)).filter(|c| c.1 > 0.0).collect()
            })
            .collect()
    };
    let (xs, ys) = (cover(w, i.w), cover(h, i.h));
    let iw = i.w as usize;
    let px: Vec<[f32; 4]> = ys
        .par_iter()
        .flat_map_iter(|rows| {
            let mut row = vec![[0f32; 4]; iw];
            for (j, k) in rows {
                for (o, p) in row.iter_mut().zip(&light[j * iw..(j + 1) * iw]) {
                    (0..4).for_each(|c| o[c] += p[c] * k)
                }
            }
            xs.iter()
                .map(move |c| {
                    let mut o = [0f32; 4];
                    for (j, k) in c {
                        (0..4).for_each(|c| o[c] += row[*j][c] * k)
                    }
                    [tf.encode(o[0] as f64) as f32, tf.encode(o[1] as f64) as f32, tf.encode(o[2] as f64) as f32, o[3]]
                })
                .collect::<Vec<_>>()
        })
        .collect();
    pn_media::Image { w, h, px, color_space: i.color_space.clone() }
}
/// A picture of an album that its photo is cut out of can be made.
fn fits(l: &Lies, name: &str) -> Result<()> {
    let (w, h) = l.whole();
    ensure!(w <= 16384 && h <= 16384, "'{name}' needs a frame of {w}x{h} pixels in this album, more than the 16384 a picture can have on a side: give the album a frame of its shape (photo op=album, album, size)");
    Ok(())
}
/// A photo as it is seen in its album, at the size of its file: with what lies over it and with the effects of its track and of the album.
pub(super) fn developed(app: &App, s: &SequenceRef, c: &Clip, m: &MediaItem, space: Option<&str>) -> Result<(pn_media::Image, Vec<String>)> {
    let l = Lies::of(s, c, m);
    fits(&l, &m.name)?;
    let (w, h) = l.whole();
    let t = moment(s, c);
    // the album with a frame in which each pixel of the file is one: nothing is sampled again unless something asks for it
    let mut p = Project::clone(&app.project());
    let natural = s.scaling_of(c, c.local_time(t)) == 3;
    ed::resize(&mut p, s.id, w, h)?;
    let k = p.clip_mut(s.id, c.id)?;
    if natural {
        // (it has its own size already; its frame is a pixel larger or smaller at the most)
        k.video = c.video.clone()
    }
    // what is cut off is cut off between pixels: the renderer would soften an edge that lies inside of one
    let [x0, y0, x1, y1] = l.window().map(|x| x as usize);
    let (ox, oy) = ((w as f64 - l.size.0) * 0.5, (h as f64 - l.size.1) * 0.5);
    let cut = [x0 as f64 - ox, ox + l.size.0 - x1 as f64, y0 as f64 - oy, oy + l.size.1 - y1 as f64].map(|x| x.max(0.0) as f32);
    if l.crop != [0.0, 0.0, 1.0, 1.0] {
        k.video.set(schemas::clip_video(), "crop", cut, None)?;
        k.video.set_f(schemas::clip_video(), "crop_stays", 1.0)?
    }
    let o = RenderOpts { quality: Quality::High, exact: true, output: space.map(str::to_string), ..RenderOpts::new(w, h) };
    let p = std::sync::Arc::new(p);
    let s = p.seq(s.id).context("album")?;
    let pic = app.engine.picture_in(&Plan::build(&p, s, t, &o), pn_gpu::fmt::RGBA32F)?;
    ensure!(pic.lacks.is_empty(), "'{}' cannot be read: {}", m.name, pic.lacks[0].text);
    let i = pic.image;
    let px = (y0..y1).flat_map(|y| i.px[y * i.w as usize + x0..y * i.w as usize + x1].iter().copied()).collect();
    Ok((pn_media::Image { w: (x1 - x0) as u32, h: (y1 - y0) as u32, px, color_space: i.color_space.clone() }, pic.info.warnings.iter().map(|w| w.to_string()).collect()))
}
fn export(app: &App, ctx: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let (list, off): (Vec<Photo>, Vec<Photo>) = photos(&p, a)?.into_iter().partition(|(s, c)| c.enabled && { let solo = s.video.iter().any(|t| t.solo); s.video.iter().any(|t| !t.muted && (t.solo || !solo) && t.clips.iter().any(|x| x.id == c.id)) });
    // what is switched off there is not seen, and not written
    ensure!(a.get("ids").is_none() || off.is_empty(), "{} '{}' is switched off in its album: nothing is seen of it", cid(off[0].1.id), off[0].1.name);
    ensure!(!list.is_empty(), "{}", if off.is_empty() { "there is no photo in it" } else { "every photo of it is switched off" });
    let folder = abs_path(a.need("folder")?);
    ensure!(!folder.is_file(), "folder: {} is a file; a folder is needed", folder.display());
    let format = a.str("format").unwrap_or("jpeg");
    let ext = ending(format);
    let f = match format {
        "jpeg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png16,
        "png8" => ImageFormat::Png8,
        "tiff" => ImageFormat::Tiff16,
        "tiff8" => ImageFormat::Tiff8,
        "heic" => ImageFormat::Heic,
        "exr" => ImageFormat::Exr,
        o => bail!("format '{o}' is none of {}", FORMATS.join(", ")),
    };
    let quality = a.f64("quality").unwrap_or(0.92);
    ensure!((0.0..=1.0).contains(&quality), "quality {quality} is outside of 0..1");
    ensure!(a.get("quality").is_none() || matches!(format, "jpeg" | "heic"), "quality is of jpeg and heic: the other formats lose nothing");
    let space = match a.str("space") {
        Some(s) => {
            let d = pn_color::find_space(s).with_context(|| format!("there is no colour space '{s}'"))?;
            ensure!(d.cat == pn_color::Category::Display || format == "exr", "space: {} is none of a display; exr takes it", d.id);
            Some(d.id)
        }
        None => None,
    };
    let metadata = a.str("metadata").unwrap_or("all");
    let pattern = a.str("name").unwrap_or("{name}");
    ensure!(!pattern.contains(['/', '\0']), "name: {pattern} is no name of a file");
    let (mut names, mut taken): (Vec<PathBuf>, std::collections::HashSet<String>) = Default::default();
    for (n, (of, c)) in list.iter().enumerate() {
        let m = p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?;
        ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
        ensure!(std::path::Path::new(&m.path).is_file(), "'{}' is not where it was ({}); relink it with media_relink", m.name, m.path);
        fits(&Lies::of(of, c, m), &m.name)?;
        let stem = m.name.rsplit_once('.').map_or(m.name.as_str(), |x| x.0);
        let meta = |k: &str| m.info.meta.get(k).cloned().unwrap_or_default();
        let mut s = pattern.replace("{name}", stem).replace("{n}", &format!("{:04}", n + 1)).replace("{rating}", &m.rating.to_string()).replace("{camera}", &meta("camera.model")).replace("{date}", meta("date").split(['T', ' ']).next().unwrap_or("").replace(':', "-").as_str());
        ensure!(!s.contains('{'), "name: '{pattern}' has a word that is not known: {{name}}, {{n}}, {{date}}, {{rating}}, {{camera}}");
        s = s.replace(['/', ':', '\0'], "-");
        // two of one name are told apart, and two names that are one for the disk
        let mut path = format!("{s}.{ext}");
        let mut k = 2;
        while !taken.insert(pn_base::sys::folded(&path)) {
            path = format!("{s}_{k}.{ext}");
            k += 1
        }
        names.push(folder.join(path))
    }
    let over = a.bool("overwrite") == Some(true);
    for f in &names {
        ensure!(over || !f.exists(), "{} is there already; overwrite=true replaces it", f.display());
        // a photo is never written over the one that it is made of
        ensure!(!p.media.values().any(|m| std::path::Path::new(&m.path) == f), "{} is media of this project and is not written over", f.display());
    }
    for f in &names {
        crate::files::may_put(app, a, f)?
    }
    sized(a, 1000, 1000)?;
    std::fs::create_dir_all(&folder).with_context(|| format!("cannot make {}", folder.display()))?;
    let mut rows = vec![];
    for (n, ((s, c), file)) in list.iter().zip(&names).enumerate() {
        ensure!(!(ctx.cancelled)(), "cancelled after {n} of {} photos; those are written", list.len());
        (ctx.progress)(n as f64 / list.len() as f64, &format!("developing {}", c.name));
        let m = p.media.get(&c.media).context("media")?;
        let (i, mut warnings) = developed(app, s, c, m, space)?;
        let (w, h) = sized(a, i.w, i.h)?;
        let i = smaller(&i, w, h);
        let bytes = if metadata == "none" || format == "exr" {
            pn_media::encode_image(&i, f, quality as f32)?
        } else {
            let said = match metadata {
                "camera" => Said { from: Some(PathBuf::from(&m.path)), place: a.bool("location") == Some(true), ..Default::default() },
                _ => Said {
                    from: Some(PathBuf::from(&m.path)),
                    place: a.bool("location") == Some(true),
                    title: String::new(),
                    caption: m.notes.clone(),
                    artist: a.str("artist").unwrap_or("").into(),
                    copyright: a.str("copyright").unwrap_or("").into(),
                    keywords: m.keywords.clone(),
                    rating: Some(m.rating),
                },
            };
            pn_media::encode_said(&i, f, quality as f32, &said)?
        };
        if format == "exr" && metadata != "none" {
            warnings.push("exr holds no metadata of photographs".into())
        }
        crate::files::put(app, a, file, &bytes)?;
        let mut o = json!({"clip": cid(c.id), "media": mid(m.id), "path": file, "size": [w, h], "bytes": bytes.len()});
        if !warnings.is_empty() {
            o["warnings"] = json!(warnings)
        }
        crate::partial::tell(&o);
        rows.push(o)
    }
    let mut o = json!({"photos": rows, "folder": folder, "format": format});
    if !off.is_empty() {
        o["switched_off"] = json!(off.iter().map(|x| json!({"clip": cid(x.1.id), "name": x.1.name})).collect::<Vec<_>>())
    }
    Ok(o.into())
}
